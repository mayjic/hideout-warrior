"""Hybrid multi-source market provider combining GGG CDN and poe2scout."""

from __future__ import annotations

from dataclasses import replace

import requests

from hideout_warrior.market.ggg_provider import GGGCdnProvider
from hideout_warrior.market.models import MarketPair, MarketSnapshot
from hideout_warrior.market.scout_provider import Poe2ScoutProvider


class HybridProvider:
    """Unified provider supporting 'hybrid', 'ggg', and 'poe2scout' sources."""

    VALID_SOURCES = ("hybrid", "ggg", "poe2scout")

    def __init__(
        self,
        ggg_provider: GGGCdnProvider | None = None,
        scout_provider: Poe2ScoutProvider | None = None,
    ) -> None:
        self.ggg = ggg_provider or GGGCdnProvider()
        self.scout = scout_provider or Poe2ScoutProvider()

    def get_snapshot(
        self,
        source: str,
        league: str,
        hour_ts: int | None = None,
    ) -> MarketSnapshot:
        """Fetch a normalized MarketSnapshot using the requested source."""
        mode = source.strip().lower()
        if mode not in self.VALID_SOURCES:
            mode = "hybrid"

        if mode == "poe2scout":
            return self.scout.fetch_snapshot(league)

        if mode == "ggg":
            name_map = self._safe_name_map(league)
            snap = self.ggg.fetch_latest_snapshot(
                league=league, hour_ts=hour_ts, name_map=name_map
            )
            snap.item_icons = self._safe_icon_map(league)
            return snap

        # Hybrid: GGG official hourly data enriched with poe2scout metadata, icons & drift
        scout_snap = self._safe_scout_snapshot(league)
        name_map = self._safe_name_map(league)

        ggg_snap: MarketSnapshot | None = None
        try:
            ggg_snap = self.ggg.fetch_latest_snapshot(
                league=league, hour_ts=hour_ts, name_map=name_map
            )
        except requests.RequestException:
            ggg_snap = None

        if ggg_snap is None or not ggg_snap.pairs:
            if scout_snap is not None:
                return scout_snap
            raise RuntimeError("Both GGG CDN and poe2scout failed to return data.")

        if scout_snap is None:
            ggg_snap.item_icons = self._safe_icon_map(league)
            return ggg_snap

        return self.merge_snapshots(ggg_snap, scout_snap)

    def _safe_scout_snapshot(self, league: str) -> MarketSnapshot | None:
        try:
            snap = self.scout.fetch_snapshot(league)
            return snap if snap.pairs else None
        except Exception:
            return None

    def _safe_name_map(self, league: str) -> dict[str, tuple[str, str]]:
        try:
            return self.scout.build_name_map(league)
        except Exception:
            return {}

    def _safe_icon_map(self, league: str) -> dict[str, str]:
        try:
            return self.scout.build_icon_map(league)
        except Exception:
            return {}

    @staticmethod
    def merge_snapshots(
        ggg_snap: MarketSnapshot, scout_snap: MarketSnapshot
    ) -> MarketSnapshot:
        """Overlay poe2scout display names, icons, history, and intra-hour drift onto GGG."""
        scout_prices = scout_snap.item_prices_exalt
        merged_pairs: list[MarketPair] = []

        ggg_div_ex = ggg_snap.divine_to_exalt if ggg_snap.divine_to_exalt > 0 else 100.0
        scout_div_ex = scout_snap.divine_to_exalt if scout_snap.divine_to_exalt > 0 else ggg_div_ex

        for pair in ggg_snap.pairs:
            ggg_ex = ggg_snap.item_prices_exalt.get(pair.base_id)
            scout_ex = (
                scout_prices.get(pair.base_id)
                or scout_prices.get(pair.base_id.split("/")[-1])
                or scout_prices.get(pair.base_name.lower())
            )
            drift_pct: float | None = None
            if ggg_ex and ggg_ex > 0 and scout_ex and scout_ex > 0:
                ggg_div = ggg_ex / ggg_div_ex
                scout_div = scout_ex / scout_div_ex
                if ggg_div > 0:
                    drift_pct = ((scout_div - ggg_div) / ggg_div) * 100.0

            merged_pairs.append(
                replace(pair, source="hybrid", drift_pct=drift_pct)
            )

        merged_prices = dict(scout_prices)
        merged_prices.update(ggg_snap.item_prices_exalt)
        merged_icons = dict(ggg_snap.item_icons)
        merged_icons.update(scout_snap.item_icons)

        return MarketSnapshot(
            timestamp=ggg_snap.timestamp,
            league=ggg_snap.league,
            source="hybrid",
            divine_to_exalt=ggg_snap.divine_to_exalt,
            chaos_to_exalt=ggg_snap.chaos_to_exalt,
            pairs=merged_pairs,
            item_prices_exalt=merged_prices,
            item_history_exalt=dict(scout_snap.item_history_exalt),
            item_icons=merged_icons,
        )
