"""Official GGG PoE 2 Currency Exchange hourly CDN provider."""

from __future__ import annotations

import re
import time
from typing import Any

import requests

from hideout_warrior import __version__
from hideout_warrior.market.models import MarketPair, MarketSnapshot

CORE_METADATA_NAMES: dict[str, tuple[str, str]] = {
    "currencymodvalues": ("Divine Orb", "currency"),
    "currencyaddmodtorare": ("Exalted Orb", "currency"),
    "currencyaddmodtorare2": ("Greater Exalted Orb", "currency"),
    "currencyaddmodtorare3": ("Perfect Exalted Orb", "currency"),
    "currencyrerollrare": ("Chaos Orb", "currency"),
    "currencyrerollrare2": ("Greater Chaos Orb", "currency"),
    "currencyrerollrare3": ("Perfect Chaos Orb", "currency"),
    "currencyduplicate": ("Mirror of Kalandra", "currency"),
    "currencyremovemod": ("Orb of Annulment", "currency"),
    "currencyupgradetorare": ("Orb of Alchemy", "currency"),
    "currencycorrupt": ("Vaal Orb", "currency"),
    "currencyupgrademagictorare": ("Regal Orb", "currency"),
    "currencygemquality": ("Gemcutter's Prism", "currency"),
    "currencyjewellerorb": ("Lesser Jeweller's Orb", "currency"),
    "currencyjewellerorb2": ("Greater Jeweller's Orb", "currency"),
    "currencyjewellerorb3": ("Perfect Jeweller's Orb", "currency"),
    "currencyupgradetomagic": ("Orb of Transmutation", "currency"),
    "currencyaddmodtomagic": ("Orb of Augmentation", "currency"),
    "currencyquality": ("Armourer's Scrap", "currency"),
    "currencyweaponquality": ("Blacksmith's Whetstone", "currency"),
    "currencyflaskquality": ("Glassblower's Bauble", "currency"),
}


def _clean_slug_name(raw_id: str) -> str:
    tail = raw_id.strip().split("/")[-1]
    # Insert spaces on CamelCase / digits if we fall back to slug formatting
    spaced = re.sub(r"([a-z])([A-Z0-9])", r"\1 \2", tail)
    return spaced.replace("-", " ").replace("_", " ").strip().title()


def _tail_key(raw_id: str) -> str:
    return raw_id.strip().split("/")[-1].lower()


def _is_anchor(slug: str, target: str) -> bool:
    low = slug.strip().lower()
    tail = _tail_key(low)
    if target == "exalt":
        return low in ("exalt", "exalted", "exalted-orb") or tail == "currencyaddmodtorare"
    if target == "divine":
        return low in ("divine", "divine-orb") or tail == "currencymodvalues"
    if target == "chaos":
        return low in ("chaos", "chaos-orb") or tail == "currencyrerollrare"
    return False


def _anchor_rank(slug: str) -> int:
    if _is_anchor(slug, "exalt"):
        return 3
    if _is_anchor(slug, "chaos"):
        return 2
    if _is_anchor(slug, "divine"):
        return 1
    return 0


def current_completed_hour_ts(now: float | None = None) -> int:
    """Return the Unix timestamp of the most recently completed UTC hour boundary."""
    ts = int(now if now is not None else time.time())
    return (ts // 3600) * 3600 - 3600


class GGGCdnProvider:
    """Fetches hourly PoE 2 Currency Exchange digests from web.poecdn.com."""

    BASE_URL = "https://web.poecdn.com/api/currency-exchange/poe2"

    def __init__(self, timeout: float = 12.0, max_cache_hours: int = 48) -> None:
        self.timeout = timeout
        self._max_cache_hours = max(1, max_cache_hours)
        self._digest_cache: dict[int, dict[str, Any]] = {}
        self._headers = {
            "User-Agent": (
                f"HideoutWarrior/{__version__} "
                "(https://github.com/mayjic/hideout-warrior)"
            ),
            "Accept": "application/json",
        }

    def fetch_digest_raw(self, hour_ts: int | None = None) -> dict[str, Any]:
        """Fetch raw JSON digest for a specific hourly timestamp (or latest head)."""
        if hour_ts is not None and hour_ts in self._digest_cache:
            return self._digest_cache[hour_ts]

        url = f"{self.BASE_URL}/{hour_ts}" if hour_ts is not None else self.BASE_URL
        resp = requests.get(url, headers=self._headers, timeout=self.timeout)
        if resp.status_code == 429:
            raw_retry = resp.headers.get("Retry-After", "2")
            try:
                delay = float(raw_retry)
            except (TypeError, ValueError):
                delay = 2.0
            time.sleep(min(max(delay, 0.5), 15.0))
            resp = requests.get(url, headers=self._headers, timeout=self.timeout)
        resp.raise_for_status()
        data = resp.json()
        if not isinstance(data, dict):
            return {}
        if hour_ts is not None and data:
            self._digest_cache[hour_ts] = data
            while len(self._digest_cache) > self._max_cache_hours:
                oldest = next(iter(self._digest_cache))
                self._digest_cache.pop(oldest, None)
        return data

    @staticmethod
    def _ratio_value(ratio_dict: Any, base_id: str, quote_id: str) -> float | None:
        if not isinstance(ratio_dict, dict):
            return None
        try:
            b = float(ratio_dict.get(base_id, 0) or 0)
            q = float(ratio_dict.get(quote_id, 0) or 0)
        except (TypeError, ValueError):
            return None
        if b <= 0 or q <= 0:
            return None
        return q / b

    @staticmethod
    def _resolve_display(
        raw_id: str, lookup: dict[str, tuple[str, str]]
    ) -> tuple[str, str]:
        full_low = raw_id.strip().lower()
        tail = _tail_key(raw_id)
        for key in (full_low, tail):
            if key in lookup:
                return lookup[key]
        if tail in CORE_METADATA_NAMES:
            return CORE_METADATA_NAMES[tail]
        return _clean_slug_name(raw_id), "currency"

    @classmethod
    def parse_digest(
        cls,
        payload: dict[str, Any],
        league: str,
        hour_ts: int,
        name_map: dict[str, tuple[str, str]] | None = None,
    ) -> MarketSnapshot:
        """Parse GGG hourly digest JSON into a normalized MarketSnapshot."""
        markets = payload.get("markets")
        if not isinstance(markets, list):
            markets = []

        target_league = league.strip().lower()
        filtered = [
            m
            for m in markets
            if isinstance(m, dict)
            and str(m.get("league", "")).strip().lower() == target_league
        ]
        if not filtered and markets and all(not m.get("league") for m in markets if isinstance(m, dict)):
            filtered = [m for m in markets if isinstance(m, dict)]

        pairs: list[MarketPair] = []
        lookup = name_map or {}

        for entry in filtered:
            market_id = str(entry.get("market_id", "")).strip()
            if "|" not in market_id:
                continue
            id_a, id_b = [part.strip() for part in market_id.split("|", 1)]
            if not id_a or not id_b:
                continue

            # Orient pair so higher-priority quote anchor sits on quote_id
            if _anchor_rank(id_a) > _anchor_rank(id_b):
                quote_id, base_id = id_a, id_b
            else:
                base_id, quote_id = id_a, id_b

            vol = entry.get("volume_traded")
            if not isinstance(vol, dict):
                continue
            try:
                vol_base = float(vol.get(base_id, 0) or 0)
                vol_quote = float(vol.get(quote_id, 0) or 0)
            except (TypeError, ValueError):
                continue
            if vol_base <= 0 or vol_quote <= 0:
                continue

            vwap_rate = vol_quote / vol_base
            r_low = cls._ratio_value(entry.get("lowest_ratio"), base_id, quote_id)
            r_high = cls._ratio_value(entry.get("highest_ratio"), base_id, quote_id)
            candidates = [r for r in (r_low, r_high, vwap_rate) if r is not None and r > 0]
            low_rate = min(candidates)
            high_rate = max(candidates)

            base_name, category = cls._resolve_display(base_id, lookup)
            quote_name, _ = cls._resolve_display(quote_id, lookup)

            low_stock = entry.get("lowest_stock") if isinstance(entry.get("lowest_stock"), dict) else {}
            high_stock = entry.get("highest_stock") if isinstance(entry.get("highest_stock"), dict) else {}
            try:
                ls_base = float(low_stock.get(base_id, 0) or 0)
                ls_quote = float(low_stock.get(quote_id, 0) or 0)
                hs_base = float(high_stock.get(base_id, 0) or 0)
                hs_quote = float(high_stock.get(quote_id, 0) or 0)
            except (TypeError, ValueError):
                ls_base = ls_quote = hs_base = hs_quote = 0.0

            pairs.append(
                MarketPair(
                    base_id=base_id.lower(),
                    quote_id=quote_id.lower(),
                    base_name=base_name,
                    quote_name=quote_name,
                    category=category,
                    volume_base=vol_base,
                    volume_quote=vol_quote,
                    vwap_rate=vwap_rate,
                    low_rate=low_rate,
                    high_rate=high_rate,
                    source="ggg",
                    lowest_stock_base=ls_base,
                    lowest_stock_quote=ls_quote,
                    highest_stock_base=hs_base,
                    highest_stock_quote=hs_quote,
                )
            )

        div_ex, chaos_ex, item_prices = cls._derive_exalt_prices(pairs)
        return MarketSnapshot(
            timestamp=hour_ts,
            league=league,
            source="ggg",
            divine_to_exalt=div_ex,
            chaos_to_exalt=chaos_ex,
            pairs=pairs,
            item_prices_exalt=item_prices,
        )

    @staticmethod
    def _derive_exalt_prices(
        pairs: list[MarketPair],
    ) -> tuple[float, float, dict[str, float]]:
        """Derive Divine/Exalt, Chaos/Exalt, and per-item Exalt prices from pairs."""
        prices: dict[str, float] = {}
        div_ex = 100.0
        chaos_ex = 4.0

        # Pass 1: direct pairs with Exalt
        for p in pairs:
            if _is_anchor(p.quote_id, "exalt"):
                prices[p.base_id] = p.vwap_rate
                prices[p.quote_id] = 1.0
                if _is_anchor(p.base_id, "divine"):
                    div_ex = p.vwap_rate
                elif _is_anchor(p.base_id, "chaos"):
                    chaos_ex = p.vwap_rate
            elif _is_anchor(p.base_id, "exalt") and p.vwap_rate > 0:
                inv = 1.0 / p.vwap_rate
                prices[p.quote_id] = inv
                prices[p.base_id] = 1.0
                if _is_anchor(p.quote_id, "divine"):
                    div_ex = inv
                elif _is_anchor(p.quote_id, "chaos"):
                    chaos_ex = inv

        # Pass 2: derive items quoted in Divine or Chaos
        for p in pairs:
            if p.base_id not in prices:
                if _is_anchor(p.quote_id, "divine"):
                    prices[p.base_id] = p.vwap_rate * div_ex
                elif _is_anchor(p.quote_id, "chaos"):
                    prices[p.base_id] = p.vwap_rate * chaos_ex

        return div_ex, chaos_ex, prices

    def fetch_latest_snapshot(
        self,
        league: str,
        hour_ts: int | None = None,
        name_map: dict[str, tuple[str, str]] | None = None,
    ) -> MarketSnapshot:
        """Fetch and parse the latest (or specified) completed hourly snapshot."""
        target_ts = hour_ts if hour_ts is not None else current_completed_hour_ts()
        payload = self.fetch_digest_raw(target_ts)
        return self.parse_digest(
            payload=payload,
            league=league,
            hour_ts=target_ts,
            name_map=name_map,
        )

    def fetch_recent_hours(
        self,
        league: str,
        hours: int = 6,
        name_map: dict[str, tuple[str, str]] | None = None,
        end_hour_ts: int | None = None,
    ) -> list[MarketSnapshot]:
        """Fetch up to `hours` completed hourly snapshots (oldest to newest)."""
        latest = end_hour_ts if end_hour_ts is not None else current_completed_hour_ts()
        snapshots: list[MarketSnapshot] = []
        for offset in range(hours - 1, -1, -1):
            ts = latest - offset * 3600
            already_cached = ts in self._digest_cache
            try:
                snap = self.fetch_latest_snapshot(
                    league=league, hour_ts=ts, name_map=name_map
                )
                if snap.pairs:
                    snapshots.append(snap)
            except requests.RequestException:
                pass
            if not already_cached and offset > 0:
                time.sleep(0.15)
        return snapshots
