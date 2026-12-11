"""Keyless poe2scout API client for live Divine, Chaos, and currency rates."""

from __future__ import annotations

import time
from dataclasses import dataclass
from typing import Any
from urllib.parse import quote_plus

import requests

from hideout_warrior import __version__
from hideout_warrior.parser import clean_currency_label


@dataclass(frozen=True)
class LeagueRate:
    """League name and its live Divine/Chaos prices."""

    name: str
    divine_price: float
    chaos_divine_price: float | None = None

    @property
    def chaos_price_exalt(self) -> float | None:
        """Value of 1 Chaos Orb in Exalted Orbs."""
        if self.chaos_divine_price and self.chaos_divine_price > 0:
            return self.divine_price / self.chaos_divine_price
        return None


class Poe2ScoutClient:
    """Fetches public PoE 2 league & currency rates from poe2scout (no API key)."""

    ENDPOINTS = (
        "https://api.poe2scout.com/poe2/Leagues",
        "https://api.poe2scout.com/leagues",
        "https://poe2scout.com/api/leagues",
    )
    CURRENCY_ENDPOINTS = (
        "https://api.poe2scout.com/poe2/Leagues/{league}/SnapshotPairs",
        "https://api.poe2scout.com/items/currency/currency?league={league}",
        "https://poe2scout.com/api/items/currency/currency?league={league}",
    )

    def __init__(self, cache_ttl_seconds: float = 300.0, timeout: float = 8.0) -> None:
        self.cache_ttl_seconds = cache_ttl_seconds
        self.timeout = timeout
        self._cached_leagues: list[LeagueRate] = []
        self._last_fetch_ts: float = 0.0
        self._currency_cache: dict[str, tuple[float, dict[str, float]]] = {}
        self._headers = {
            "User-Agent": (
                f"HideoutWarrior/{__version__} "
                "(https://github.com/mayjic/hideout-warrior)"
            ),
            "Accept": "application/json",
        }

    @staticmethod
    def _parse_leagues(payload: Any) -> list[LeagueRate]:
        if not isinstance(payload, list):
            return []
        rates: list[LeagueRate] = []
        for item in payload:
            if not isinstance(item, dict):
                continue
            name = (
                item.get("Value")
                or item.get("value")
                or item.get("Name")
                or item.get("name")
                or item.get("id")
            )
            raw_price = (
                item.get("DivinePrice")
                or item.get("divinePrice")
                or item.get("divine_price")
                or item.get("exaltPerDivine")
            )
            if not name or raw_price is None:
                continue
            try:
                price = float(raw_price)
            except (TypeError, ValueError):
                continue

            raw_chaos_div = (
                item.get("ChaosDivinePrice")
                or item.get("chaosDivinePrice")
                or item.get("chaos_divine_price")
            )
            chaos_div: float | None = None
            if raw_chaos_div is not None:
                try:
                    parsed_cd = float(raw_chaos_div)
                    if parsed_cd > 0:
                        chaos_div = parsed_cd
                except (TypeError, ValueError):
                    chaos_div = None

            if price > 0:
                rates.append(
                    LeagueRate(
                        name=str(name),
                        divine_price=price,
                        chaos_divine_price=chaos_div,
                    )
                )
        return rates

    @staticmethod
    def _parse_currency_prices(payload: Any) -> dict[str, float]:
        items = payload.get("items", []) if isinstance(payload, dict) else payload
        if not isinstance(items, list):
            return {}
        prices: dict[str, float] = {}
        for item in items:
            if not isinstance(item, dict):
                continue
            # poe2scout /SnapshotPairs format
            if "CurrencyOne" in item and "CurrencyTwo" in item:
                for cur_key, data_key in (
                    ("CurrencyOne", "CurrencyOneData"),
                    ("CurrencyTwo", "CurrencyTwoData"),
                ):
                    cur_obj = item.get(cur_key)
                    data_obj = item.get(data_key)
                    if not isinstance(cur_obj, dict) or not isinstance(data_obj, dict):
                        continue
                    cur_name = str(cur_obj.get("Text") or cur_obj.get("Name") or "").strip()
                    rel = data_obj.get("RelativePrice")
                    try:
                        val = float(rel) if rel is not None else 0.0
                    except (TypeError, ValueError):
                        val = 0.0
                    if cur_name and val > 0:
                        prices[cur_name.lower()] = val
                continue

            # Legacy /items/currency format
            name = item.get("Text") or item.get("text") or item.get("name")
            raw_val = (
                item.get("CurrentPrice")
                or item.get("currentPrice")
                or item.get("exaltValue")
                or item.get("chaosValue")
            )
            if not name or raw_val is None:
                continue
            try:
                val = float(raw_val)
            except (TypeError, ValueError):
                continue
            if val > 0:
                prices[str(name).strip().lower()] = val
        return prices

    def fetch_leagues(self, force_refresh: bool = False) -> list[LeagueRate]:
        """Return cached or freshly fetched league rates from poe2scout."""
        now = time.monotonic()
        if (
            not force_refresh
            and self._cached_leagues
            and (now - self._last_fetch_ts) < self.cache_ttl_seconds
        ):
            return list(self._cached_leagues)

        for url in self.ENDPOINTS:
            try:
                resp = requests.get(url, headers=self._headers, timeout=self.timeout)
                resp.raise_for_status()
                parsed = self._parse_leagues(resp.json())
                if parsed:
                    self._cached_leagues = parsed
                    self._last_fetch_ts = now
                    return list(parsed)
            except requests.RequestException:
                continue

        return list(self._cached_leagues)

    def fetch_currency_prices(
        self, league: str, force_refresh: bool = False
    ) -> dict[str, float]:
        """Return cached or freshly fetched {lowercase_name: exalt_price} map."""
        key = league.strip().lower() or "standard"
        now = time.monotonic()
        cached = self._currency_cache.get(key)
        if not force_refresh and cached and (now - cached[0]) < self.cache_ttl_seconds:
            return dict(cached[1])

        encoded_league = quote_plus(league.strip() or "Standard")
        for template in self.CURRENCY_ENDPOINTS:
            url = template.format(league=encoded_league)
            try:
                resp = requests.get(url, headers=self._headers, timeout=self.timeout)
                resp.raise_for_status()
                parsed = self._parse_currency_prices(resp.json())
                if parsed:
                    self._currency_cache[key] = (now, parsed)
                    return dict(parsed)
            except requests.RequestException:
                continue

        return dict(cached[1]) if cached else {}

    def _find_league(
        self, league: str, force_refresh: bool = False
    ) -> LeagueRate | None:
        leagues = self.fetch_leagues(force_refresh=force_refresh)
        target = league.strip().lower()
        for entry in leagues:
            if entry.name.lower() == target:
                return entry
        return leagues[0] if leagues else None

    def get_divine_rate(
        self,
        league: str,
        manual_override: float | None = None,
        fallback: float = 100.0,
        force_refresh: bool = False,
    ) -> tuple[float, str]:
        """Resolve (divine_to_exalt_rate, source_label)."""
        if manual_override is not None and manual_override > 0:
            return float(manual_override), "Manual"

        entry = self._find_league(league, force_refresh=force_refresh)
        if entry is not None:
            return entry.divine_price, f"poe2scout ({entry.name})"

        return float(fallback), "Fallback"

    def get_chaos_rate(
        self,
        league: str,
        manual_override: float | None = None,
        fallback: float = 4.0,
        force_refresh: bool = False,
    ) -> tuple[float, str]:
        """Resolve (chaos_to_exalt_rate, source_label)."""
        if manual_override is not None and manual_override > 0:
            return float(manual_override), "Manual"

        entry = self._find_league(league, force_refresh=force_refresh)
        if entry is not None and entry.chaos_price_exalt is not None:
            return entry.chaos_price_exalt, f"poe2scout ({entry.name})"

        prices = self.fetch_currency_prices(league, force_refresh=force_refresh)
        if "chaos orb" in prices:
            return prices["chaos orb"], f"poe2scout ({league})"

        return float(fallback), "Fallback"

    def resolve_currency_exalt_value(
        self,
        currency_name: str,
        league: str,
        manual_divine_rate: float | None = None,
        manual_chaos_rate: float | None = None,
    ) -> tuple[float, float, str]:
        """Resolve (unit_value_in_exalts, divine_to_exalt_rate, display_name)."""
        div_rate, _ = self.get_divine_rate(league, manual_override=manual_divine_rate)
        cleaned = clean_currency_label(currency_name)
        norm = cleaned.lower()

        if norm in ("exalt", "exalted", "exalted orb"):
            return 1.0, div_rate, "Exalted Orb"
        if norm in ("divine", "divine orb"):
            return div_rate, div_rate, "Divine Orb"
        if norm in ("chaos", "chaos orb"):
            chaos_rate, _ = self.get_chaos_rate(
                league, manual_override=manual_chaos_rate
            )
            return chaos_rate, div_rate, "Chaos Orb"

        prices = self.fetch_currency_prices(league)
        if norm in prices:
            return prices[norm], div_rate, cleaned
        for k, val in prices.items():
            if norm and (norm in k or k in norm):
                return val, div_rate, cleaned

        return 1.0, div_rate, cleaned or "Unknown"
