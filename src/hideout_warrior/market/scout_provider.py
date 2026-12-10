"""poe2scout SnapshotPairs provider for display names, categories, icons & prices."""

from __future__ import annotations

import time
from typing import Any
from urllib.parse import quote

import requests

from hideout_warrior import __version__
from hideout_warrior.api import Poe2ScoutClient
from hideout_warrior.market.ggg_provider import CORE_METADATA_NAMES
from hideout_warrior.market.models import MarketPair, MarketSnapshot


def _slugify(name: str) -> str:
    return "-".join(name.strip().lower().split())


def normalize_icon_url(raw_url: Any) -> str | None:
    """Fix double-slash CDN URLs returned by poe2scout."""
    if not raw_url:
        return None
    url = str(raw_url).strip()
    if not url:
        return None
    return url.replace(".com//", ".com/")


class Poe2ScoutProvider:
    """Fetches PoE 2 currency names, categories, icons, and SnapshotPairs from poe2scout."""

    SNAPSHOT_PAIRS_URL = "https://api.poe2scout.com/poe2/Leagues/{league}/SnapshotPairs"

    def __init__(
        self,
        client: Poe2ScoutClient | None = None,
        timeout: float = 10.0,
        cache_ttl_seconds: float = 300.0,
    ) -> None:
        self.client = client or Poe2ScoutClient(timeout=timeout)
        self.timeout = timeout
        self.cache_ttl_seconds = cache_ttl_seconds
        self._pairs_cache: dict[str, tuple[float, list[dict[str, Any]]]] = {}
        self._headers = {
            "User-Agent": (
                f"HideoutWarrior/{__version__} "
                "(https://github.com/mayjic/hideout-warrior)"
            ),
            "Accept": "application/json",
        }

    def fetch_raw_snapshot_pairs(
        self, league: str, force_refresh: bool = False
    ) -> list[dict[str, Any]]:
        """Fetch raw SnapshotPairs entries for `league` with in-memory TTL cache."""
        key = league.strip().lower() or "standard"
        now = time.monotonic()
        cached = self._pairs_cache.get(key)
        if not force_refresh and cached and (now - cached[0]) < self.cache_ttl_seconds:
            return list(cached[1])

        encoded = quote(league.strip() or "Standard")
        url = self.SNAPSHOT_PAIRS_URL.format(league=encoded)
        try:
            resp = requests.get(url, headers=self._headers, timeout=self.timeout)
            resp.raise_for_status()
            payload = resp.json()
            if isinstance(payload, list):
                rows = [x for x in payload if isinstance(x, dict)]
                self._pairs_cache[key] = (now, rows)
                return rows
        except requests.RequestException:
            pass
        return list(cached[1]) if cached else []

    def build_name_map(self, league: str) -> dict[str, tuple[str, str]]:
        """Map BaseItemTypeId, tail slug, ApiId, and lowercase Text -> (Text, CategoryApiId)."""
        mapping: dict[str, tuple[str, str]] = dict(CORE_METADATA_NAMES)
        mapping.update(
            {
                "exalted": ("Exalted Orb", "currency"),
                "divine": ("Divine Orb", "currency"),
                "chaos": ("Chaos Orb", "currency"),
            }
        )

        for row in self.fetch_raw_snapshot_pairs(league):
            for key_name in ("CurrencyOne", "CurrencyTwo"):
                cur = row.get(key_name)
                if not isinstance(cur, dict):
                    continue
                text = str(cur.get("Text") or "").strip()
                cat = str(cur.get("CategoryApiId") or "currency").strip()
                api_id = str(cur.get("ApiId") or "").strip().lower()
                base_type = str(cur.get("BaseItemTypeId") or "").strip().lower()
                if not text:
                    continue
                val = (text, cat)
                mapping[text.lower()] = val
                mapping[_slugify(text)] = val
                if api_id:
                    mapping[api_id] = val
                if base_type:
                    mapping[base_type] = val
                    tail = base_type.split("/")[-1]
                    mapping[tail] = val
        return mapping

    def build_icon_map(self, league: str) -> dict[str, str]:
        """Map BaseItemTypeId, tail slug, ApiId, and lowercase Text -> IconUrl."""
        icons: dict[str, str] = {}
        for row in self.fetch_raw_snapshot_pairs(league):
            for key_name in ("CurrencyOne", "CurrencyTwo"):
                cur = row.get(key_name)
                if not isinstance(cur, dict):
                    continue
                icon_url = normalize_icon_url(cur.get("IconUrl"))
                if not icon_url:
                    continue
                text = str(cur.get("Text") or "").strip().lower()
                api_id = str(cur.get("ApiId") or "").strip().lower()
                base_type = str(cur.get("BaseItemTypeId") or "").strip().lower()
                if text:
                    icons[text] = icon_url
                    icons[_slugify(text)] = icon_url
                if api_id:
                    icons[api_id] = icon_url
                if base_type:
                    icons[base_type] = icon_url
                    icons[base_type.split("/")[-1]] = icon_url
        return icons

    def fetch_snapshot(self, league: str) -> MarketSnapshot:
        """Build a normalized MarketSnapshot from poe2scout /SnapshotPairs."""
        div_ex, _ = self.client.get_divine_rate(league)
        chaos_ex, _ = self.client.get_chaos_rate(league)
        rows = self.fetch_raw_snapshot_pairs(league)

        pairs: list[MarketPair] = []
        item_prices: dict[str, float] = {
            "exalted": 1.0,
            "divine": div_ex,
            "chaos": chaos_ex,
            "metadata/items/currency/currencyaddmodtorare": 1.0,
            "metadata/items/currency/currencymodvalues": div_ex,
            "metadata/items/currency/currencyrerollrare": chaos_ex,
        }
        item_icons = self.build_icon_map(league)

        for row in rows:
            c1 = row.get("CurrencyOne")
            c2 = row.get("CurrencyTwo")
            d1 = row.get("CurrencyOneData")
            d2 = row.get("CurrencyTwoData")
            if not all(isinstance(x, dict) for x in (c1, c2, d1, d2)):
                continue

            vol1 = float(d1.get("VolumeTraded") or 0)
            vol2 = float(d2.get("VolumeTraded") or 0)
            rel1 = float(d1.get("RelativePrice") or 0)
            rel2 = float(d2.get("RelativePrice") or 0)

            for cur, rel in ((c1, rel1), (c2, rel2)):
                if rel > 0:
                    bt = str(cur.get("BaseItemTypeId") or "").strip().lower()
                    aid = str(cur.get("ApiId") or "").strip().lower()
                    txt = str(cur.get("Text") or "").strip().lower()
                    if bt:
                        item_prices[bt] = rel
                        item_prices[bt.split("/")[-1]] = rel
                    if aid:
                        item_prices[aid] = rel
                    if txt:
                        item_prices[txt] = rel

            if vol1 <= 0 or vol2 <= 0:
                continue

            c1_api = str(c1.get("ApiId") or "").lower()
            c2_api = str(c2.get("ApiId") or "").lower()
            if c1_api in ("exalted", "divine", "chaos") and c2_api not in ("exalted",):
                q_cur, b_cur, vol_q, vol_b = c1, c2, vol1, vol2
            else:
                b_cur, q_cur, vol_b, vol_q = c1, c2, vol1, vol2

            base_id = str(b_cur.get("BaseItemTypeId") or b_cur.get("ApiId") or "").strip().lower()
            quote_id = str(q_cur.get("BaseItemTypeId") or q_cur.get("ApiId") or "").strip().lower()
            base_name = str(b_cur.get("Text") or base_id).strip()
            quote_name = str(q_cur.get("Text") or quote_id).strip()
            cat = str(b_cur.get("CategoryApiId") or "currency").strip()

            vwap = vol_q / vol_b
            pairs.append(
                MarketPair(
                    base_id=base_id,
                    quote_id=quote_id,
                    base_name=base_name,
                    quote_name=quote_name,
                    category=cat,
                    volume_base=vol_b,
                    volume_quote=vol_q,
                    vwap_rate=vwap,
                    low_rate=vwap,
                    high_rate=vwap,
                    source="poe2scout",
                )
            )

        return MarketSnapshot(
            timestamp=int(time.time()),
            league=league,
            source="poe2scout",
            divine_to_exalt=div_ex,
            chaos_to_exalt=chaos_ex,
            pairs=pairs,
            item_prices_exalt=item_prices,
            item_icons=item_icons,
        )
