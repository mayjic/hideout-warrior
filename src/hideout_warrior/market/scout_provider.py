"""Multi-category poe2scout provider for intra-hour prices and history."""

from __future__ import annotations

import time
from typing import Any
from urllib.parse import quote_plus

import requests

from hideout_warrior import __version__
from hideout_warrior.api import Poe2ScoutClient
from hideout_warrior.market.models import MarketPair, MarketSnapshot

DEFAULT_CATEGORIES = (
    "currency",
    "omens",
    "essences",
    "catalysts",
    "soulcores",
    "delirium",
    "breach",
    "expedition",
    "ritual",
    "ultimatum",
    "fragments",
    "runes",
)


def _slugify(name: str) -> str:
    return "-".join(name.strip().lower().split())


class Poe2ScoutProvider:
    """Fetches all PoE 2 exchange categories and priceLogs from poe2scout."""

    CATEGORY_ENDPOINTS = (
        "https://api.poe2scout.com/items/currency/{category}?league={league}",
        "https://poe2scout.com/api/items/currency/{category}?league={league}",
    )

    def __init__(
        self,
        client: Poe2ScoutClient | None = None,
        categories: tuple[str, ...] = DEFAULT_CATEGORIES,
        timeout: float = 8.0,
    ) -> None:
        self.client = client or Poe2ScoutClient(timeout=timeout)
        self.categories = categories
        self.timeout = timeout
        self._headers = {
            "User-Agent": (
                f"HideoutWarrior/{__version__} "
                "(https://github.com/mayjic/hideout-warrior)"
            ),
            "Accept": "application/json",
        }

    def _fetch_category(self, category: str, league: str) -> list[dict[str, Any]]:
        encoded = quote_plus(league.strip() or "Standard")
        for template in self.CATEGORY_ENDPOINTS:
            url = template.format(category=category, league=encoded)
            try:
                resp = requests.get(url, headers=self._headers, timeout=self.timeout)
                resp.raise_for_status()
                payload = resp.json()
                items = (
                    payload.get("items", [])
                    if isinstance(payload, dict)
                    else payload
                )
                if isinstance(items, list):
                    return [x for x in items if isinstance(x, dict)]
            except requests.RequestException:
                continue
        return []

    @staticmethod
    def _extract_history(item: dict[str, Any]) -> list[float]:
        logs = item.get("priceLogs")
        if not isinstance(logs, list):
            return []
        out: list[float] = []
        for entry in logs:
            if not isinstance(entry, dict):
                continue
            raw = entry.get("price") or entry.get("value") or entry.get("currentPrice")
            if raw is None:
                continue
            try:
                val = float(raw)
                if val > 0:
                    out.append(val)
            except (TypeError, ValueError):
                continue
        return out

    def fetch_all_items(self, league: str) -> list[dict[str, Any]]:
        """Fetch normalized item dicts across all configured poe2scout categories."""
        collected: list[dict[str, Any]] = []
        seen_names: set[str] = set()
        for category in self.categories:
            for raw in self._fetch_category(category, league):
                name = str(raw.get("text") or raw.get("name") or "").strip()
                if not name or name.lower() in seen_names:
                    continue
                price_raw = (
                    raw.get("currentPrice")
                    or raw.get("exaltValue")
                    or raw.get("chaosValue")
                )
                if price_raw is None:
                    continue
                try:
                    price = float(price_raw)
                except (TypeError, ValueError):
                    continue
                if price <= 0:
                    continue

                vol_raw = raw.get("volume") or raw.get("volumeTraded") or 0
                try:
                    vol = max(0.0, float(vol_raw))
                except (TypeError, ValueError):
                    vol = 0.0

                api_id = str(raw.get("apiId") or _slugify(name)).strip().lower()
                seen_names.add(name.lower())
                collected.append(
                    {
                        "id": api_id,
                        "slug": _slugify(name),
                        "name": name,
                        "category": category,
                        "price_exalt": price,
                        "volume_base": vol,
                        "history": self._extract_history(raw),
                    }
                )
        return collected

    def build_name_map(self, league: str) -> dict[str, tuple[str, str]]:
        """Map slug/apiId/name keys -> (display_name, category)."""
        mapping: dict[str, tuple[str, str]] = {
            "exalted": ("Exalted Orb", "currency"),
            "exalted-orb": ("Exalted Orb", "currency"),
            "divine": ("Divine Orb", "currency"),
            "divine-orb": ("Divine Orb", "currency"),
            "chaos": ("Chaos Orb", "currency"),
            "chaos-orb": ("Chaos Orb", "currency"),
        }
        for item in self.fetch_all_items(league):
            pair = (item["name"], item["category"])
            mapping[item["id"]] = pair
            mapping[item["slug"]] = pair
            mapping[item["name"].lower()] = pair
        return mapping

    def fetch_snapshot(self, league: str) -> MarketSnapshot:
        """Build a standalone MarketSnapshot using poe2scout intra-hour data."""
        div_ex, _ = self.client.get_divine_rate(league)
        chaos_ex, _ = self.client.get_chaos_rate(league)
        items = self.fetch_all_items(league)

        pairs: list[MarketPair] = []
        item_prices: dict[str, float] = {
            "exalted": 1.0,
            "divine": div_ex,
            "chaos": chaos_ex,
        }
        item_history: dict[str, list[float]] = {}

        for item in items:
            slug = item["id"]
            price_ex = item["price_exalt"]
            item_prices[slug] = price_ex
            item_prices[item["slug"]] = price_ex
            if item["history"]:
                item_history[slug] = item["history"]
                item_history[item["slug"]] = item["history"]

            vol_base = item["volume_base"] if item["volume_base"] > 0 else 100.0
            vol_ex = vol_base * price_ex

            # Synthetic Exalt pair using slight history spread bounds if available
            hist = item["history"][-6:] if item["history"] else [price_ex]
            low_ex = min(min(hist), price_ex)
            high_ex = max(max(hist), price_ex)

            if slug not in ("exalted", "exalted-orb"):
                pairs.append(
                    MarketPair(
                        base_id=slug,
                        quote_id="exalted",
                        base_name=item["name"],
                        quote_name="Exalted Orb",
                        category=item["category"],
                        volume_base=vol_base,
                        volume_quote=vol_ex,
                        vwap_rate=price_ex,
                        low_rate=low_ex,
                        high_rate=high_ex,
                        source="poe2scout",
                    )
                )

            if div_ex > 0 and slug not in ("divine", "divine-orb"):
                rate_div = price_ex / div_ex
                pairs.append(
                    MarketPair(
                        base_id=slug,
                        quote_id="divine",
                        base_name=item["name"],
                        quote_name="Divine Orb",
                        category=item["category"],
                        volume_base=vol_base,
                        volume_quote=vol_ex / div_ex,
                        vwap_rate=rate_div,
                        low_rate=low_ex / div_ex,
                        high_rate=high_ex / div_ex,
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
            item_history_exalt=item_history,
        )
