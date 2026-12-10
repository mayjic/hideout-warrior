"""Promising flips engine: spread flips, bounded DFS arbitrage, persistence, & Trend Winrate."""

from __future__ import annotations

from dataclasses import dataclass
from statistics import pstdev

from hideout_warrior.market.ggg_provider import _is_anchor
from hideout_warrior.market.models import (
    BotConfig,
    MarketPair,
    MarketSnapshot,
    Opportunity,
)


def compute_trend_winrate(
    price_series: list[float],
    spread_pct: float,
    hourly_vol_div: float,
) -> tuple[float, float]:
    """Estimate automated Trend Winrate % and 24h slope % from recent price history."""
    clean = [float(p) for p in price_series if p and p > 0]
    if len(clean) < 2:
        base = min(72.0, 50.0 + max(0.0, spread_pct) * 1.5)
        if hourly_vol_div < 10.0:
            base = min(base, 58.0)
        return round(max(5.0, min(99.0, base)), 1), 0.0

    recent = clean[-72:]
    cushion = max(0.005, (max(0.0, spread_pct) / 100.0) * 0.75)

    wins = 0
    total = 0
    for i in range(len(recent) - 1):
        horizon = recent[i + 1 : min(len(recent), i + 4)]
        if not horizon:
            continue
        total += 1
        if max(horizon) >= recent[i] * (1.0 - cushion):
            wins += 1
    backtest_rate = (wins / total) * 100.0 if total > 0 else 55.0

    step_returns = [
        abs(recent[i + 1] - recent[i]) / recent[i] * 100.0
        for i in range(len(recent) - 1)
    ]
    vol_pct = (
        pstdev(step_returns)
        if len(step_returns) > 1
        else (step_returns[0] if step_returns else 1.0)
    )
    cushion_ratio = max(0.0, spread_pct) / max(0.5, vol_pct)
    cushion_bonus = min(12.0, max(-10.0, (cushion_ratio - 1.0) * 4.0))

    window_24 = recent[-24:]
    slope_24h = (
        ((window_24[-1] - window_24[0]) / window_24[0]) * 100.0
        if len(window_24) >= 2
        else 0.0
    )
    slope_adj = 0.0
    if slope_24h < -5.0:
        slope_adj = max(-35.0, (slope_24h + 5.0) * 1.5)
    elif slope_24h > 0.0:
        slope_adj = min(6.0, slope_24h * 0.3)

    score = backtest_rate + cushion_bonus + slope_adj
    if hourly_vol_div < 10.0:
        score = min(score, 60.0)

    return round(max(5.0, min(99.0, score)), 1), round(slope_24h, 2)


@dataclass(frozen=True)
class _DirectedEdge:
    src: str
    dst: str
    src_name: str
    dst_name: str
    rate: float
    vol_div: float
    drift_pct: float | None
    pair_key: tuple[str, str]


class MarketScanner:
    """Finds and ranks promising spread flips and multi-hop arbitrage cycles."""

    SPREAD_DISCOUNT = 0.60
    MAX_HIGH_LOW_RATIO = 2.5
    MIN_PAIR_TRADES = 10.0
    DEFAULT_RANKING_ANCHOR_DIV = 20.0

    @staticmethod
    def _pair_volume_div(pair: MarketPair, snap: MarketSnapshot) -> float:
        div_ex = snap.divine_to_exalt if snap.divine_to_exalt > 0 else 100.0
        if _is_anchor(pair.quote_id, "divine"):
            return pair.volume_quote
        if _is_anchor(pair.base_id, "divine"):
            return pair.volume_base
        if _is_anchor(pair.quote_id, "exalt"):
            return pair.volume_quote / div_ex
        if _is_anchor(pair.quote_id, "chaos"):
            return (pair.volume_quote * snap.chaos_to_exalt) / div_ex

        base_ex = snap.item_prices_exalt.get(pair.base_id)
        if base_ex and base_ex > 0:
            return (pair.volume_base * base_ex) / div_ex
        quote_ex = snap.item_prices_exalt.get(pair.quote_id)
        if quote_ex and quote_ex > 0:
            return (pair.volume_quote * quote_ex) / div_ex
        return 0.0

    @staticmethod
    def _resolve_node_id(snapshot: MarketSnapshot, query: str) -> str | None:
        q = query.strip().lower()
        all_nodes: dict[str, str] = {}
        for p in snapshot.pairs:
            all_nodes[p.base_id] = p.base_name.lower()
            all_nodes[p.quote_id] = p.quote_name.lower()

        if q in ("div", "divine", "divine orb"):
            for nid in all_nodes:
                if _is_anchor(nid, "divine"):
                    return nid
        if q in ("ex", "exalt", "exalted", "exalted orb"):
            for nid in all_nodes:
                if _is_anchor(nid, "exalt"):
                    return nid
        if q in ("chaos", "chaos orb"):
            for nid in all_nodes:
                if _is_anchor(nid, "chaos"):
                    return nid

        if q in all_nodes:
            return q
        for node_id, name_low in all_nodes.items():
            if q == name_low:
                return node_id
        for node_id, name_low in all_nodes.items():
            if q in node_id or q in name_low:
                return node_id
        return None

    def _clamped_bounds(self, pair: MarketPair) -> tuple[float, float] | None:
        """Return outlier-clamped (eff_low, eff_high) around VWAP, or None if invalid."""
        if (
            pair.low_rate <= 0
            or pair.vwap_rate <= 0
            or pair.high_rate <= pair.low_rate
            or pair.volume_base < self.MIN_PAIR_TRADES
        ):
            return None
        if (pair.high_rate / pair.low_rate) > self.MAX_HIGH_LOW_RATIO:
            return None

        eff_low = max(pair.low_rate, pair.vwap_rate * 0.85)
        eff_high = min(pair.high_rate, pair.vwap_rate * 1.15)
        if eff_high <= eff_low:
            return None
        return eff_low, eff_high

    def _raw_spread_roi(self, pair: MarketPair) -> float:
        bounds = self._clamped_bounds(pair)
        if bounds is None:
            return 0.0
        eff_low, eff_high = bounds
        eff_spread = (eff_high - eff_low) * self.SPREAD_DISCOUNT
        roi = (eff_spread / eff_low) * 100.0
        return roi if roi <= 35.0 else 0.0

    def _build_edges(
        self,
        snap: MarketSnapshot,
        pricing_mode: str,
        min_vol_div: float,
    ) -> dict[str, list[_DirectedEdge]]:
        adj: dict[str, list[_DirectedEdge]] = {}
        for p in snap.pairs:
            if p.vwap_rate <= 0:
                continue
            vol_div = self._pair_volume_div(p, snap)
            if vol_div < min_vol_div:
                continue

            if pricing_mode == "passive_limit":
                bounds = self._clamped_bounds(p)
                if bounds is None:
                    continue
                eff_low, eff_high = bounds
                fwd_rate = p.vwap_rate + self.SPREAD_DISCOUNT * max(0.0, eff_high - p.vwap_rate)
                buy_rate = max(1e-9, p.vwap_rate - self.SPREAD_DISCOUNT * max(0.0, p.vwap_rate - eff_low))
                rev_rate = 1.0 / buy_rate
            else:
                fwd_rate = p.vwap_rate
                rev_rate = 1.0 / p.vwap_rate

            e_fwd = _DirectedEdge(
                src=p.base_id,
                dst=p.quote_id,
                src_name=p.base_name,
                dst_name=p.quote_name,
                rate=fwd_rate,
                vol_div=vol_div,
                drift_pct=p.drift_pct,
                pair_key=(p.base_id, p.quote_id),
            )
            e_rev = _DirectedEdge(
                src=p.quote_id,
                dst=p.base_id,
                src_name=p.quote_name,
                dst_name=p.base_name,
                rate=rev_rate,
                vol_div=vol_div,
                drift_pct=p.drift_pct,
                pair_key=(p.base_id, p.quote_id),
            )
            adj.setdefault(p.base_id, []).append(e_fwd)
            adj.setdefault(p.quote_id, []).append(e_rev)
        return adj

    def _pair_history_series(
        self,
        pair: MarketPair,
        current_snap: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
    ) -> tuple[list[float], list[float]]:
        """Return (historical_rois, historical_prices_exalt) for `pair`."""
        rois: list[float] = []
        for h_snap in history_snapshots:
            found_roi = 0.0
            for hp in h_snap.pairs:
                if (hp.base_id == pair.base_id and hp.quote_id == pair.quote_id) or (
                    hp.base_id == pair.quote_id and hp.quote_id == pair.base_id
                ):
                    found_roi = self._raw_spread_roi(hp)
                    break
            rois.append(found_roi)

        prices = list(current_snap.item_history_exalt.get(pair.base_id, []))
        if not prices:
            for h_snap in history_snapshots:
                val = h_snap.item_prices_exalt.get(pair.base_id)
                if val and val > 0:
                    prices.append(val)
        cur_val = current_snap.item_prices_exalt.get(pair.base_id)
        if cur_val and cur_val > 0:
            prices.append(cur_val)
        return rois, prices

    def _persistence_stats(
        self,
        current_roi: float,
        prior_rois: list[float],
        window: int,
    ) -> tuple[int, int, str]:
        """Compute (hits, window_size, spread_trend)."""
        recent_prior = prior_rois[-(max(0, window - 1)) :] if window > 1 else []
        series = recent_prior + [current_roi]
        hits = sum(1 for r in series if r > 0.5)
        actual_win = max(1, len(series))

        if len(recent_prior) == 0:
            trend = "Stable"
        else:
            avg_prior = sum(recent_prior) / len(recent_prior)
            if avg_prior <= 0:
                trend = "Widening" if current_roi > 0 else "Stable"
            elif current_roi >= avg_prior * 1.15:
                trend = "Widening"
            elif current_roi <= avg_prior * 0.75:
                trend = "Closing"
            else:
                trend = "Stable"
        return hits, actual_win, trend

    def find_spread_opportunities(
        self,
        snapshot: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
        cfg: BotConfig,
        budget_div: float | None = None,
    ) -> list[Opportunity]:
        """Find 2-step intra-pair passive limit spread flips."""
        eff_budget = budget_div if budget_div is not None else cfg.budget_div
        div_ex = snapshot.divine_to_exalt if snapshot.divine_to_exalt > 0 else 100.0
        results: list[Opportunity] = []

        for p in snapshot.pairs:
            vol_div = self._pair_volume_div(p, snapshot)
            if vol_div < cfg.min_hourly_vol_div:
                continue
            bounds = self._clamped_bounds(p)
            if bounds is None:
                continue
            roi_pct = self._raw_spread_roi(p)
            if roi_pct <= 0.1:
                continue

            max_safe_cap = cfg.volume_alpha * vol_div
            if eff_budget is not None and eff_budget > 0:
                cap_div = min(eff_budget, max_safe_cap)
                est_profit_div = cap_div * (roi_pct / 100.0)
            else:
                cap_div = max_safe_cap
                est_profit_div = min(self.DEFAULT_RANKING_ANCHOR_DIV, max_safe_cap) * (
                    roi_pct / 100.0
                )

            est_profit_ex = est_profit_div * div_ex
            profit_per_div = roi_pct / 100.0
            profit_per_div_ex = profit_per_div * div_ex

            prior_rois, price_series = self._pair_history_series(
                p, snapshot, history_snapshots
            )
            hits, win, trend = self._persistence_stats(
                roi_pct, prior_rois, cfg.persistence_window
            )
            winrate, slope_24h = compute_trend_winrate(price_series, roi_pct, vol_div)
            signals = self._compute_signals(
                item_id=p.base_id,
                quote_id=p.quote_id,
                current_vol_div=vol_div,
                snapshot=snapshot,
                history_snapshots=history_snapshots,
                persistence_hits=hits,
                slope_24h=slope_24h,
                drift_pct=p.drift_pct,
                price_series=price_series,
            )

            drift_warn = None
            if p.drift_pct is not None and abs(p.drift_pct) >= 3.0:
                drift_warn = f"Mid-hour drift {p.drift_pct:+.1f}% on poe2scout"

            eff_low, eff_high = bounds
            eff_sell = eff_low + (eff_high - eff_low) * self.SPREAD_DISCOUNT
            results.append(
                Opportunity(
                    kind="spread",
                    pricing_mode="passive_limit",
                    path=[p.quote_name, p.base_name, p.quote_name],
                    leg_summaries=[
                        f"Buy {p.base_name} ~{eff_low:.3g} -> Sell ~{eff_sell:.3g} {p.quote_name} ({vol_div:.0f} Div/hr)"
                    ],
                    roi_pct=round(roi_pct, 2),
                    deployable_cap_div=round(cap_div, 2),
                    est_profit_div=round(est_profit_div, 3),
                    est_profit_exalt=round(est_profit_ex, 1),
                    bottleneck_vol_div=round(vol_div, 1),
                    persistence_hits=hits,
                    persistence_window=win,
                    spread_trend=trend,
                    trend_winrate_pct=winrate,
                    drift_warning=drift_warn,
                    source=snapshot.source,
                    primary_item_key=p.base_id,
                    max_safe_cap_div=round(max_safe_cap, 2),
                    profit_per_div=round(profit_per_div, 4),
                    profit_per_div_exalt=round(profit_per_div_ex, 1),
                    signals=signals,
                    primary_icon_url=self._lookup_icon(snapshot, p.base_id, p.base_name),
                    quote_icon_url=self._lookup_icon(snapshot, p.quote_id, p.quote_name),
                )
            )
        return results

    def _find_cycles_in_snapshot(
        self,
        snap: MarketSnapshot,
        start_id: str,
        max_steps: int,
        pricing_mode: str,
        min_vol_div: float,
        hop_hurdle_pct: float,
    ) -> list[tuple[list[_DirectedEdge], float]]:
        """Run bounded simple-cycle DFS returning (edges, net_roi_pct)."""
        adj = self._build_edges(snap, pricing_mode=pricing_mode, min_vol_div=min_vol_div)
        if start_id not in adj:
            return []

        cycles: list[tuple[list[_DirectedEdge], float]] = []
        max_k = max(2, min(5, max_steps))

        def dfs(curr: str, visited: set[str], path: list[_DirectedEdge], prod: float) -> None:
            if len(path) >= max_k:
                return
            for edge in adj.get(curr, []):
                next_prod = prod * edge.rate
                if edge.dst == start_id:
                    steps = len(path) + 1
                    if steps == 2 and pricing_mode == "vwap":
                        continue
                    roi_pct = (next_prod - 1.0) * 100.0
                    required = max(0, steps - 2) * hop_hurdle_pct
                    if required < roi_pct <= 50.0:
                        cycles.append((list(path) + [edge], roi_pct))
                elif edge.dst not in visited and len(path) + 1 < max_k:
                    visited.add(edge.dst)
                    path.append(edge)
                    dfs(edge.dst, visited, path, next_prod)
                    path.pop()
                    visited.remove(edge.dst)

        dfs(start_id, {start_id}, [], 1.0)
        return cycles

    def find_arb_opportunities(
        self,
        snapshot: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
        cfg: BotConfig,
        start_currency: str = "divine",
        max_steps: int | None = None,
        pricing_mode: str = "vwap",
        budget_div: float | None = None,
    ) -> list[Opportunity]:
        """Find bounded simple-cycle arbitrage paths starting at `start_currency`."""
        start_id = self._resolve_node_id(snapshot, start_currency)
        if not start_id:
            return []

        steps_cap = max_steps if max_steps is not None else cfg.max_steps
        eff_budget = budget_div if budget_div is not None else cfg.budget_div
        div_ex = snapshot.divine_to_exalt if snapshot.divine_to_exalt > 0 else 100.0

        cycles = self._find_cycles_in_snapshot(
            snap=snapshot,
            start_id=start_id,
            max_steps=steps_cap,
            pricing_mode=pricing_mode,
            min_vol_div=cfg.min_hourly_vol_div,
            hop_hurdle_pct=cfg.hop_hurdle_pct,
        )

        prior_cycle_maps: list[dict[tuple[str, ...], float]] = []
        for h_snap in history_snapshots[-(max(0, cfg.persistence_window - 1)) :]:
            h_start = self._resolve_node_id(h_snap, start_currency)
            if not h_start:
                continue
            h_map: dict[tuple[str, ...], float] = {}
            for edges, roi in self._find_cycles_in_snapshot(
                snap=h_snap,
                start_id=h_start,
                max_steps=steps_cap,
                pricing_mode=pricing_mode,
                min_vol_div=cfg.min_hourly_vol_div * 0.5,
                hop_hurdle_pct=0.0,
            ):
                sig = tuple([edges[0].src] + [e.dst for e in edges])
                h_map[sig] = roi
            prior_cycle_maps.append(h_map)

        results: list[Opportunity] = []
        for edges, roi_pct in cycles:
            bottleneck_vol = min(e.vol_div for e in edges)
            max_safe_cap = cfg.volume_alpha * bottleneck_vol
            if eff_budget is not None and eff_budget > 0:
                cap_div = min(eff_budget, max_safe_cap)
                est_profit_div = cap_div * (roi_pct / 100.0)
            else:
                cap_div = max_safe_cap
                est_profit_div = min(self.DEFAULT_RANKING_ANCHOR_DIV, max_safe_cap) * (
                    roi_pct / 100.0
                )

            est_profit_ex = est_profit_div * div_ex
            profit_per_div = roi_pct / 100.0
            profit_per_div_ex = profit_per_div * div_ex

            sig = tuple([edges[0].src] + [e.dst for e in edges])
            prior_rois = [m.get(sig, 0.0) for m in prior_cycle_maps]
            hits, win, trend = self._persistence_stats(
                roi_pct, prior_rois, cfg.persistence_window
            )

            primary_id = edges[0].dst
            series = list(snapshot.item_history_exalt.get(primary_id, []))
            if not series:
                for h_snap in history_snapshots:
                    v = h_snap.item_prices_exalt.get(primary_id)
                    if v and v > 0:
                        series.append(v)
            winrate, slope_24h = compute_trend_winrate(series, roi_pct, bottleneck_vol)
            worst_drift = min(
                (e.drift_pct for e in edges if e.drift_pct is not None),
                default=None,
            )
            signals = self._compute_signals(
                item_id=primary_id,
                quote_id=edges[0].src,
                current_vol_div=bottleneck_vol,
                snapshot=snapshot,
                history_snapshots=history_snapshots,
                persistence_hits=hits,
                slope_24h=slope_24h,
                drift_pct=worst_drift,
                price_series=series,
            )

            drift_msgs = [
                f"{e.dst_name} {e.drift_pct:+.1f}%"
                for e in edges
                if e.drift_pct is not None and abs(e.drift_pct) >= 3.0
            ]
            drift_warn = f"Drift: {', '.join(drift_msgs)}" if drift_msgs else None

            path_names = [edges[0].src_name] + [e.dst_name for e in edges]
            legs = [
                f"{e.src_name} -> {e.dst_name} (@{e.rate:.4g}, {e.vol_div:.0f} Div/hr)"
                for e in edges
            ]
            results.append(
                Opportunity(
                    kind="arb",
                    pricing_mode=pricing_mode,
                    path=path_names,
                    leg_summaries=legs,
                    roi_pct=round(roi_pct, 2),
                    deployable_cap_div=round(cap_div, 2),
                    est_profit_div=round(est_profit_div, 3),
                    est_profit_exalt=round(est_profit_ex, 1),
                    bottleneck_vol_div=round(bottleneck_vol, 1),
                    persistence_hits=hits,
                    persistence_window=win,
                    spread_trend=trend,
                    trend_winrate_pct=winrate,
                    drift_warning=drift_warn,
                    source=snapshot.source,
                    primary_item_key=primary_id,
                    max_safe_cap_div=round(max_safe_cap, 2),
                    profit_per_div=round(profit_per_div, 4),
                    profit_per_div_exalt=round(profit_per_div_ex, 1),
                    signals=signals,
                    primary_icon_url=self._lookup_icon(snapshot, primary_id, edges[0].dst_name),
                    quote_icon_url=self._lookup_icon(snapshot, edges[0].src, edges[0].src_name),
                )
            )
        return results

    def find_top_opportunities(
        self,
        snapshot: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
        cfg: BotConfig,
        mode: str = "both",
        max_steps: int | None = None,
        budget_div: float | None = None,
        strict_alert_gates: bool = False,
        limit: int = 10,
    ) -> list[Opportunity]:
        """Combine, filter, deduplicate, and rank promising flips."""
        candidates: list[Opportunity] = []
        mode_low = mode.strip().lower()

        if mode_low in ("both", "spread"):
            candidates.extend(
                self.find_spread_opportunities(
                    snapshot=snapshot,
                    history_snapshots=history_snapshots,
                    cfg=cfg,
                    budget_div=budget_div,
                )
            )
        if mode_low in ("both", "vwap"):
            candidates.extend(
                self.find_arb_opportunities(
                    snapshot=snapshot,
                    history_snapshots=history_snapshots,
                    cfg=cfg,
                    start_currency="divine",
                    max_steps=max_steps,
                    pricing_mode="vwap",
                    budget_div=budget_div,
                )
            )
        if mode_low in ("both", "spread"):
            steps_eff = max_steps if max_steps is not None else cfg.max_steps
            if steps_eff >= 3:
                candidates.extend(
                    [
                        opp
                        for opp in self.find_arb_opportunities(
                            snapshot=snapshot,
                            history_snapshots=history_snapshots,
                            cfg=cfg,
                            start_currency="divine",
                            max_steps=steps_eff,
                            pricing_mode="passive_limit",
                            budget_div=budget_div,
                        )
                        if len(opp.path) >= 4
                    ]
                )

        filtered: list[Opportunity] = []
        for opp in candidates:
            if opp.roi_pct < cfg.min_roi_pct:
                continue
            if strict_alert_gates:
                req_hits = min(cfg.min_persistence_hits, opp.persistence_window)
                if opp.persistence_hits < req_hits:
                    continue
                if opp.spread_trend == "Closing":
                    continue
            filtered.append(opp)

        filtered.sort(key=lambda o: (o.est_profit_div, o.roi_pct), reverse=True)
        seen: set[tuple[tuple[str, ...], str]] = set()
        unique: list[Opportunity] = []
        for opp in filtered:
            key = (tuple(opp.path), opp.pricing_mode)
            if key not in seen:
                seen.add(key)
                unique.append(opp)
                if len(unique) >= limit:
                    break
        return unique

    def inspect_item(
        self,
        snapshot: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
        query: str,
        cfg: BotConfig,
    ) -> dict | None:
        """Return cross-quote prices, volume, spread, 24h slope, & Trend Winrate for an item."""
        node_id = self._resolve_node_id(snapshot, query)
        if not node_id:
            return None

        matching_pairs = [
            p for p in snapshot.pairs if p.base_id == node_id or p.quote_id == node_id
        ]
        if not matching_pairs:
            return None

        display_name = ""
        category = "currency"
        quote_prices_exalt: dict[str, float] = {}
        total_vol_div = 0.0
        best_roi = 0.0
        drift_pct: float | None = None

        for p in matching_pairs:
            vol_div = self._pair_volume_div(p, snapshot)
            total_vol_div += vol_div
            best_roi = max(best_roi, self._raw_spread_roi(p))
            if p.base_id == node_id:
                display_name = p.base_name
                category = p.category
                if p.drift_pct is not None:
                    drift_pct = p.drift_pct
                q_ex = self._quote_unit_exalt(p.quote_id, snapshot)
                if q_ex > 0:
                    quote_prices_exalt[p.quote_name] = p.vwap_rate * q_ex
            else:
                display_name = p.quote_name
                b_ex = self._quote_unit_exalt(p.base_id, snapshot)
                if b_ex > 0 and p.vwap_rate > 0:
                    quote_prices_exalt[p.base_name] = b_ex / p.vwap_rate

        series = list(snapshot.item_history_exalt.get(node_id, []))
        if not series:
            for h_snap in history_snapshots:
                val = h_snap.item_prices_exalt.get(node_id)
                if val and val > 0:
                    series.append(val)
        cur_ex = snapshot.item_prices_exalt.get(node_id)
        if cur_ex and cur_ex > 0:
            series.append(cur_ex)

        winrate, slope_24h = compute_trend_winrate(series, best_roi, total_vol_div)

        cheapest_quote = None
        richest_quote = None
        cross_spread_pct = 0.0
        if len(quote_prices_exalt) >= 2:
            ordered = sorted(quote_prices_exalt.items(), key=lambda kv: kv[1])
            cheapest_quote = ordered[0]
            richest_quote = ordered[-1]
            if cheapest_quote[1] > 0:
                cross_spread_pct = (
                    (richest_quote[1] - cheapest_quote[1]) / cheapest_quote[1]
                ) * 100.0

        return {
            "item_id": node_id,
            "name": display_name or node_id.title(),
            "category": category,
            "source": snapshot.source,
            "divine_to_exalt": snapshot.divine_to_exalt,
            "chaos_to_exalt": snapshot.chaos_to_exalt,
            "exalt_value": cur_ex
            or (
                sum(quote_prices_exalt.values()) / len(quote_prices_exalt)
                if quote_prices_exalt
                else 0.0
            ),
            "quote_prices_exalt": quote_prices_exalt,
            "cheapest_quote": cheapest_quote,
            "richest_quote": richest_quote,
            "cross_spread_pct": round(cross_spread_pct, 2),
            "best_spread_roi_pct": round(best_roi, 2),
            "hourly_vol_div": round(total_vol_div, 1),
            "slope_24h_pct": slope_24h,
            "trend_winrate_pct": winrate,
            "drift_pct": drift_pct,
        }

    @staticmethod
    def _quote_unit_exalt(quote_id: str, snap: MarketSnapshot) -> float:
        if _is_anchor(quote_id, "exalt"):
            return 1.0
        if _is_anchor(quote_id, "divine"):
            return snap.divine_to_exalt
        if _is_anchor(quote_id, "chaos"):
            return snap.chaos_to_exalt
        return snap.item_prices_exalt.get(quote_id.lower(), 0.0)

    @staticmethod
    def _lookup_icon(snap: MarketSnapshot, item_id: str, display_name: str) -> str | None:
        icons = snap.item_icons
        if not icons:
            return None
        for key in (
            item_id.lower(),
            item_id.lower().split("/")[-1],
            display_name.lower(),
            "-".join(display_name.lower().split()),
        ):
            if key in icons:
                return icons[key]
        return None

    def _compute_signals(
        self,
        item_id: str,
        quote_id: str,
        current_vol_div: float,
        snapshot: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
        persistence_hits: int,
        slope_24h: float,
        drift_pct: float | None,
        price_series: list[float],
    ) -> list[str]:
        """Compute Surge, Drying, Spike, Dump, and Persist signal tags."""
        signals: list[str] = []
        prior_vols: list[float] = []
        for h_snap in history_snapshots[-24:]:
            for hp in h_snap.pairs:
                if (hp.base_id == item_id and hp.quote_id == quote_id) or (
                    hp.base_id == quote_id and hp.quote_id == item_id
                ):
                    v = self._pair_volume_div(hp, h_snap)
                    if v > 0:
                        prior_vols.append(v)
                    break

        if prior_vols:
            avg_vol = sum(prior_vols) / len(prior_vols)
            if avg_vol > 0:
                if current_vol_div >= avg_vol * 2.0:
                    signals.append("Surge")
                elif current_vol_div <= avg_vol * 0.5:
                    signals.append("Drying")

        if len(price_series) >= 2 and price_series[-2] > 0:
            last_change_pct = ((price_series[-1] - price_series[-2]) / price_series[-2]) * 100.0
            if last_change_pct >= 8.0:
                signals.append("Spike")

        if slope_24h <= -8.0 or (drift_pct is not None and drift_pct <= -5.0):
            signals.append("Dump")

        if persistence_hits >= 3:
            signals.append("Persist")
        return signals

    def compute_market_highlights(
        self,
        snapshot: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
    ) -> dict:
        """Compute Market Pulse, Hottest Liquidity, and Dumping Watch summaries."""
        vol_by_pair: list[tuple[str, float]] = []
        dumping: list[tuple[str, float]] = []
        seen_names: set[str] = set()

        for p in snapshot.pairs:
            vol_div = self._pair_volume_div(p, snapshot)
            if vol_div <= 0:
                continue
            label = f"{p.base_name}/{p.quote_name}"
            vol_by_pair.append((label, round(vol_div, 1)))

            if p.base_name not in seen_names and vol_div >= 10.0:
                seen_names.add(p.base_name)
                series = [
                    h.item_prices_exalt[p.base_id]
                    for h in history_snapshots[-24:]
                    if p.base_id in h.item_prices_exalt and h.item_prices_exalt[p.base_id] > 0
                ]
                cur = snapshot.item_prices_exalt.get(p.base_id)
                if cur and cur > 0:
                    series.append(cur)
                drop = 0.0
                if len(series) >= 2 and series[0] > 0:
                    drop = ((series[-1] - series[0]) / series[0]) * 100.0
                elif p.drift_pct is not None:
                    drop = p.drift_pct
                if drop <= -5.0:
                    dumping.append((p.base_name, round(drop, 1)))

        vol_by_pair.sort(key=lambda kv: kv[1], reverse=True)
        dumping.sort(key=lambda kv: kv[1])
        return {
            "divine_to_exalt": round(snapshot.divine_to_exalt, 1),
            "chaos_to_exalt": round(snapshot.chaos_to_exalt, 1),
            "hottest_liquidity": vol_by_pair[:3],
            "dumping_watch": dumping[:3],
        }
