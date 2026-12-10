"""Official GGG PoE 2 Currency Exchange hourly CDN provider."""

from __future__ import annotations

import time
from typing import Any

import requests

from hideout_warrior import __version__
from hideout_warrior.market.models import MarketPair, MarketSnapshot

ANCHOR_PRIORITY = {
    "exalted": 3,
    "exalt": 3,
    "chaos": 2,
    "divine": 1,
}


def _clean_slug_name(raw_id: str) -> str:
    tail = raw_id.strip().split("/")[-1]
    return tail.replace("-", " ").replace("_", " ").title()


def _is_anchor(slug: str, target: str) -> bool:
    low = slug.lower()
    if target == "exalt":
        return low in ("exalt", "exalted", "exalted-orb") or low.endswith("currencyaddmodtorare")
    if target == "divine":
        return low in ("divine", "divine-orb") or low.endswith("currencymodvalues")
    if target == "chaos":
        return low in ("chaos", "chaos-orb") or low.endswith("currencyrerollrare")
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

    def __init__(self, timeout: float = 12.0) -> None:
        self.timeout = timeout
        self._headers = {
            "User-Agent": (
                f"HideoutWarrior/{__version__} "
                "(https://github.com/mayjic/hideout-warrior)"
            ),
            "Accept": "application/json",
        }

    def fetch_digest_raw(self, hour_ts: int | None = None) -> dict[str, Any]:
        """Fetch raw JSON digest for a specific hourly timestamp (or latest head)."""
        url = f"{self.BASE_URL}/{hour_ts}" if hour_ts is not None else self.BASE_URL
        resp = requests.get(url, headers=self._headers, timeout=self.timeout)
        resp.raise_for_status()
        data = resp.json()
        return data if isinstance(data, dict) else {}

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
        # If league string wasn't matched (e.g., payload omits league), parse all valid entries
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

            base_info = lookup.get(base_id.lower())
            quote_info = lookup.get(quote_id.lower())
            base_name = base_info[0] if base_info else _clean_slug_name(base_id)
            category = base_info[1] if base_info else "currency"
            quote_name = quote_info[0] if quote_info else _clean_slug_name(quote_id)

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
            try:
                snap = self.fetch_latest_snapshot(
                    league=league, hour_ts=ts, name_map=name_map
                )
                if snap.pairs:
                    snapshots.append(snap)
            except requests.RequestException:
                continue
        return snapshots
