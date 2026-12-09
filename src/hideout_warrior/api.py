"""Keyless poe2scout API client for live Divine : Exalt conversion rates."""

from __future__ import annotations

import time
from dataclasses import dataclass
from typing import Any

import requests

from hideout_warrior import __version__


@dataclass(frozen=True)
class LeagueRate:
    """League name and its live Divine Orb price in Exalted Orbs."""

    name: str
    divine_price: float


class Poe2ScoutClient:
    """Fetches public PoE 2 league Divine/Exalt rates from poe2scout (no API key)."""

    ENDPOINTS = (
        "https://api.poe2scout.com/leagues",
        "https://poe2scout.com/api/leagues",
    )

    def __init__(self, cache_ttl_seconds: float = 300.0, timeout: float = 8.0) -> None:
        self.cache_ttl_seconds = cache_ttl_seconds
        self.timeout = timeout
        self._cached_leagues: list[LeagueRate] = []
        self._last_fetch_ts: float = 0.0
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
            name = item.get("value") or item.get("name") or item.get("id")
            raw_price = (
                item.get("divinePrice")
                or item.get("divine_price")
                or item.get("exaltPerDivine")
            )
            if not name or raw_price is None:
                continue
            try:
                price = float(raw_price)
            except (TypeError, ValueError):
                continue
            if price > 0:
                rates.append(LeagueRate(name=str(name), divine_price=price))
        return rates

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

        leagues = self.fetch_leagues(force_refresh=force_refresh)
        target = league.strip().lower()
        for entry in leagues:
            if entry.name.lower() == target:
                return entry.divine_price, f"poe2scout ({entry.name})"

        if leagues:
            return leagues[0].divine_price, f"poe2scout ({leagues[0].name})"

        return float(fallback), "Fallback"
