"""Promising flips engine: POE2SCANNER-grade GGG math, bounded DFS arb, & Trend Winrate."""

from __future__ import annotations

import math
from dataclasses import dataclass
from statistics import pstdev
import time

from hideout_warrior.market.ggg_provider import _is_anchor
from hideout_warrior.market.models import (
    BotConfig,
    LiveOrderBook,
    MarketPair,
    MarketSnapshot,
    Opportunity,
    OpportunityLeg,
)


def _canonical_node_aliases(item_id: str, name: str = "") -> set[str]:
    aliases = {item_id.strip().lower(), item_id.strip().lower().split("/")[-1]}
    if name.strip():
        n = name.strip().lower()
        aliases.add(n)
        aliases.add("-".join(n.split()))
    for anchor in ("divine", "exalt", "chaos"):
        if _is_anchor(item_id, anchor) or (name and _is_anchor(name, anchor)):
            aliases.update({anchor, f"{anchor}-orb", f"{anchor}ed", f"{anchor}ed-orb"})
    return {a for a in aliases if a}


def get_live_book_ttl_seconds(have_id: str, want_id: str) -> int:
    """Return freshness TTL in seconds (5 min for bridge pairs, 15 min for target pairs)."""
    is_bridge_have = any(_is_anchor(have_id, a) for a in ("divine", "exalt", "chaos"))
    is_bridge_want = any(_is_anchor(want_id, a) for a in ("divine", "exalt", "chaos"))
    return 300 if (is_bridge_have and is_bridge_want) else 900


def validate_ocr_against_vwap(
    best_ratio: float,
    hourly_vwap: float | None,
    max_multiplier: float = 4.0,
) -> tuple[bool, str | None]:
    """Quarantine pushed OCR books whose best ratio diverges wildly from hourly VWAP."""
    if best_ratio <= 0 or not math.isfinite(best_ratio):
        return False, "Non-positive best_ratio"
    if hourly_vwap is None or hourly_vwap <= 0:
        return True, None
    ratio = max(best_ratio / hourly_vwap, hourly_vwap / best_ratio)
    if ratio > max(1.5, float(max_multiplier)):
        return (
            False,
            f"OCR ratio {best_ratio:.4g} diverges {ratio:.1f}x from hourly VWAP {hourly_vwap:.4g}",
        )
    return True, None


def walk_live_order_book(
    tiers: list[dict],
    target_have_amount: float,
    skip_thin_walls: bool = True,
) -> dict[str, float]:
    """Walk live order book tiers for `target_have_amount` and compute fill metrics."""
    valid: list[tuple[float, float, float]] = []
    for t in tiers:
        try:
            have_amt = float(t.get("have_amount", 0.0))
            want_amt = float(t.get("want_amount", 0.0))
            stock_want = float(t.get("stock_available", 0.0))
        except (TypeError, ValueError):
            continue
        if have_amt > 0 and want_amt > 0 and stock_want > 0:
            valid.append((want_amt / have_amt, stock_want, have_amt))

    if not valid:
        return {
            "best_ratio": 0.0,
            "instant_sweep_ratio": 0.0,
            "recommended_undercut_ratio": 0.0,
            "sweep_fillable_pct": 0.0,
            "tiers_consumed": 0.0,
            "have_spent": 0.0,
        }

    top_idx = 0
    if skip_thin_walls and len(valid) >= 2:
        while top_idx + 1 < len(valid):
            cur_stock = valid[top_idx][1]
            next_stock = valid[top_idx + 1][1]
            if cur_stock < 5.0 or cur_stock < 0.10 * next_stock:
                top_idx += 1
            else:
                break

    best_ratio = valid[top_idx][0]
    remaining_have = max(1e-6, float(target_have_amount))
    have_spent = 0.0
    want_received = 0.0
    tiers_consumed = 0

    for rate, stock_want, _ in valid:
        if remaining_have <= 1e-9:
            break
        tier_have_cap = stock_want / rate
        take_have = min(remaining_have, tier_have_cap)
        if take_have <= 0:
            continue
        have_spent += take_have
        want_received += take_have * rate
        remaining_have -= take_have
        tiers_consumed += 1

    sweep_ratio = (want_received / have_spent) if have_spent > 0 else best_ratio
    fillable_pct = min(100.0, (have_spent / max(1e-6, float(target_have_amount))) * 100.0)
    return {
        "best_ratio": best_ratio,
        "instant_sweep_ratio": sweep_ratio,
        "recommended_undercut_ratio": best_ratio,
        "sweep_fillable_pct": round(fillable_pct, 1),
        "tiers_consumed": float(tiers_consumed),
        "have_spent": have_spent,
    }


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
class _DirectedEdgeMetrics:
    raw_vwap: float
    conservative_vwap: float
    limit_ratio: float
    min_ratio: float
    max_ratio: float
    spread_factor: float
    two_sided_to: bool


@dataclass(frozen=True)
class _DirectedEdge:
    src: str
    dst: str
    src_name: str
    dst_name: str
    rate: float
    hourly_vwap: float
    vol_div: float
    drift_pct: float | None
    two_sided: bool
    pair_key: tuple[str, str]
    source_tag: str = "HOURLY"
    live_submitted_by: str | None = None
    live_age_seconds: int | None = None
    fillable_pct: float = 100.0


class MarketScanner:
    """Finds and ranks promising spread flips and multi-hop arbitrage cycles."""

    MIN_PAIR_TRADES = 10.0
    DEFAULT_RANKING_ANCHOR_DIV = 20.0

    @staticmethod
    def _has_stock_data(pair: MarketPair) -> bool:
        return (
            pair.source != "poe2scout"
            and (pair.highest_stock_base > 0 or pair.highest_stock_quote > 0)
        )

    @classmethod
    def _is_two_sided_pair(cls, pair: MarketPair) -> bool:
        if not cls._has_stock_data(pair):
            return True
        return pair.lowest_stock_base > 0 and pair.lowest_stock_quote > 0

    @classmethod
    def _directed_metrics(
        cls, pair: MarketPair, direction: str
    ) -> _DirectedEdgeMetrics | None:
        if pair.vwap_rate <= 0 or pair.low_rate <= 0 or pair.high_rate <= 0:
            return None

        has_stock = cls._has_stock_data(pair)
        if direction == "base_to_quote":
            raw_vwap = pair.vwap_rate
            min_ratio = min(pair.low_rate, raw_vwap)
            max_ratio = max(pair.high_rate, raw_vwap)
            low_stock_to = pair.lowest_stock_quote
        else:
            raw_vwap = 1.0 / pair.vwap_rate
            inv_high = 1.0 / pair.high_rate
            inv_low = 1.0 / pair.low_rate
            min_ratio = min(inv_high, raw_vwap)
            max_ratio = max(inv_low, raw_vwap)
            low_stock_to = pair.lowest_stock_base

        if min_ratio <= 0:
            return None

        spread_factor = max_ratio / min_ratio
        two_sided_to = (low_stock_to > 0) if has_stock else True

        # Conservative VWAP (anti-ask-skew & one-sided book protection)
        conservative_vwap = raw_vwap
        if spread_factor > 1.6:
            geom_mid = math.sqrt(min_ratio * max_ratio)
            if (not two_sided_to) or spread_factor > 2.5:
                conservative_vwap = min(raw_vwap, min_ratio * 1.1)
            else:
                conservative_vwap = min(raw_vwap, geom_mid)
        elif (not two_sided_to) and spread_factor > 1.2:
            conservative_vwap = min(raw_vwap, min_ratio * 1.1)

        # Passive Limit ratio (35% gap on tight/normal spreads; geom-mid cap on wide spreads)
        if spread_factor <= 2.0:
            capped_max = min(max_ratio, conservative_vwap * 1.25)
            if capped_max > conservative_vwap:
                limit_ratio = conservative_vwap + 0.35 * (capped_max - conservative_vwap)
            else:
                limit_ratio = conservative_vwap
        else:
            geom_mid = math.sqrt(min_ratio * max_ratio)
            limit_ratio = min(raw_vwap, geom_mid, conservative_vwap * 1.35)

        return _DirectedEdgeMetrics(
            raw_vwap=raw_vwap,
            conservative_vwap=conservative_vwap,
            limit_ratio=limit_ratio,
            min_ratio=min_ratio,
            max_ratio=max_ratio,
            spread_factor=spread_factor,
            two_sided_to=two_sided_to,
        )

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

    def _raw_spread_roi(self, pair: MarketPair) -> float:
        if (
            pair.low_rate <= 0
            or pair.vwap_rate <= 0
            or pair.high_rate <= pair.low_rate
            or pair.volume_base < self.MIN_PAIR_TRADES
        ):
            return 0.0
        if not self._is_two_sided_pair(pair):
            return 0.0

        m_sell = self._directed_metrics(pair, "base_to_quote")
        m_buy = self._directed_metrics(pair, "quote_to_base")
        if m_sell is None or m_buy is None:
            return 0.0
        if m_sell.spread_factor > 2.5:
            return 0.0

        round_trip = m_buy.limit_ratio * m_sell.limit_ratio
        roi = (round_trip - 1.0) * 100.0
        return roi if 0.1 < roi <= 35.0 else 0.0

    @staticmethod
    def _build_fresh_live_index(
        live_books: list[LiveOrderBook] | None,
        now_ts: int | None = None,
    ) -> dict[tuple[str, str], tuple[LiveOrderBook, int]]:
        if not live_books:
            return {}
        now = int(now_ts if now_ts is not None else time.time())
        idx: dict[tuple[str, str], tuple[LiveOrderBook, int]] = {}
        for book in live_books:
            if book.quarantined or not book.tiers or book.best_ratio <= 0:
                continue
            age = max(0, now - int(book.captured_at))
            ttl = get_live_book_ttl_seconds(book.have_id, book.want_id)
            if age > ttl:
                continue
            for ha in _canonical_node_aliases(book.have_id, book.have_name):
                for wa in _canonical_node_aliases(book.want_id, book.want_name):
                    existing = idx.get((ha, wa))
                    if existing is None or age < existing[1]:
                        idx[(ha, wa)] = (book, age)
        return idx

    @staticmethod
    def _lookup_live_edge(
        live_idx: dict[tuple[str, str], tuple[LiveOrderBook, int]],
        src_id: str,
        src_name: str,
        dst_id: str,
        dst_name: str,
    ) -> tuple[LiveOrderBook, int] | None:
        if not live_idx:
            return None
        for sa in _canonical_node_aliases(src_id, src_name):
            for da in _canonical_node_aliases(dst_id, dst_name):
                found = live_idx.get((sa, da))
                if found is not None:
                    return found
        return None

    def _build_edges(
        self,
        snap: MarketSnapshot,
        pricing_mode: str,
        min_vol_div: float,
        live_idx: dict[tuple[str, str], tuple[LiveOrderBook, int]] | None = None,
        budget_div: float | None = None,
        skip_thin_walls: bool = True,
    ) -> dict[str, list[_DirectedEdge]]:
        adj: dict[str, list[_DirectedEdge]] = {}
        seen_edges: set[tuple[str, str]] = set()
        eff_budget = budget_div if (budget_div and budget_div > 0) else 20.0

        for p in snap.pairs:
            if p.vwap_rate <= 0:
                continue
            vol_div = self._pair_volume_div(p, snap)

            m_fwd = self._directed_metrics(p, "base_to_quote")
            m_rev = self._directed_metrics(p, "quote_to_base")
            if m_fwd is None or m_rev is None:
                continue

            live_fwd = self._lookup_live_edge(
                live_idx or {}, p.base_id, p.base_name, p.quote_id, p.quote_name
            )
            live_rev = self._lookup_live_edge(
                live_idx or {}, p.quote_id, p.quote_name, p.base_id, p.base_name
            )

            for (src, dst, src_n, dst_n, metrics, live_hit) in (
                (p.base_id, p.quote_id, p.base_name, p.quote_name, m_fwd, live_fwd),
                (p.quote_id, p.base_id, p.quote_name, p.base_name, m_rev, live_rev),
            ):
                if live_hit is None:
                    if vol_div < min_vol_div:
                        continue
                    if pricing_mode == "passive_limit" and (
                        not self._is_two_sided_pair(p) or metrics.spread_factor > 2.5
                    ):
                        continue
                    rate = (
                        metrics.limit_ratio
                        if pricing_mode == "passive_limit"
                        else metrics.conservative_vwap
                    )
                    src_tag = "HOURLY"
                    sub_by = None
                    age_sec = None
                    fill_pct = 100.0
                    two_sided = metrics.two_sided_to
                else:
                    book, age_sec = live_hit
                    src_div = self._item_div_price(snap, src) or 1.0
                    target_have = max(1e-6, eff_budget / max(1e-9, src_div))
                    walk = walk_live_order_book(
                        book.tiers, target_have, skip_thin_walls=skip_thin_walls
                    )
                    rate = (
                        walk["instant_sweep_ratio"]
                        if pricing_mode == "vwap" and walk["instant_sweep_ratio"] > 0
                        else walk["best_ratio"]
                    )
                    src_tag = "LIVE"
                    sub_by = book.submitted_by
                    fill_pct = walk["sweep_fillable_pct"] if pricing_mode == "vwap" else 100.0
                    two_sided = True

                seen_edges.add((src, dst))
                adj.setdefault(src, []).append(
                    _DirectedEdge(
                        src=src,
                        dst=dst,
                        src_name=src_n,
                        dst_name=dst_n,
                        rate=rate,
                        hourly_vwap=metrics.raw_vwap,
                        vol_div=vol_div,
                        drift_pct=p.drift_pct,
                        two_sided=two_sided,
                        pair_key=(p.base_id, p.quote_id),
                        source_tag=src_tag,
                        live_submitted_by=sub_by,
                        live_age_seconds=age_sec,
                        fillable_pct=fill_pct,
                    )
                )

        # Inject fresh live books that didn't appear in hourly pairs
        for (book, age_sec) in (live_idx or {}).values():
            if (book.have_id, book.want_id) in seen_edges:
                continue
            seen_edges.add((book.have_id, book.want_id))
            want_div = self._item_div_price(snap, book.want_id) or 0.0
            implied_vol = max(min_vol_div, book.total_visible_stock * want_div)
            walk = walk_live_order_book(
                book.tiers, eff_budget, skip_thin_walls=skip_thin_walls
            )
            adj.setdefault(book.have_id, []).append(
                _DirectedEdge(
                    src=book.have_id,
                    dst=book.want_id,
                    src_name=book.have_name or book.have_id,
                    dst_name=book.want_name or book.want_id,
                    rate=walk["best_ratio"] if walk["best_ratio"] > 0 else book.best_ratio,
                    hourly_vwap=book.best_ratio,
                    vol_div=implied_vol,
                    drift_pct=None,
                    two_sided=True,
                    pair_key=(book.have_id, book.want_id),
                    source_tag="LIVE",
                    live_submitted_by=book.submitted_by,
                    live_age_seconds=age_sec,
                    fillable_pct=100.0,
                )
            )
        return adj

    @staticmethod
    def _item_div_price(snap: MarketSnapshot, item_id: str) -> float | None:
        div_ex = snap.divine_to_exalt if snap.divine_to_exalt > 0 else 100.0
        if _is_anchor(item_id, "divine"):
            return 1.0
        if _is_anchor(item_id, "exalt"):
            return 1.0 / div_ex
        if _is_anchor(item_id, "chaos"):
            return snap.chaos_to_exalt / div_ex

        ex_val = snap.item_prices_exalt.get(item_id)
        if ex_val and ex_val > 0:
            return ex_val / div_ex
        for p in snap.pairs:
            if p.base_id == item_id and p.vwap_rate > 0:
                if _is_anchor(p.quote_id, "divine"):
                    return p.vwap_rate
                if _is_anchor(p.quote_id, "exalt"):
                    return p.vwap_rate / div_ex
                if _is_anchor(p.quote_id, "chaos"):
                    return (p.vwap_rate * snap.chaos_to_exalt) / div_ex
        return None

    def _div_price_series(
        self,
        item_id: str,
        current_snap: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
    ) -> list[float]:
        """Build pure Divine-denominated price history (avoids Ex/Div anchor skew)."""
        series: list[float] = []
        for h_snap in history_snapshots:
            p_div = self._item_div_price(h_snap, item_id)
            if p_div and p_div > 0:
                series.append(p_div)
        cur_div = self._item_div_price(current_snap, item_id)
        if cur_div and cur_div > 0:
            series.append(cur_div)

        if len(series) < 2 and item_id in current_snap.item_history_exalt:
            div_ex = current_snap.divine_to_exalt if current_snap.divine_to_exalt > 0 else 100.0
            return [v / div_ex for v in current_snap.item_history_exalt[item_id] if v > 0]
        return series

    def _pair_history_series(
        self,
        pair: MarketPair,
        current_snap: MarketSnapshot,
        history_snapshots: list[MarketSnapshot],
    ) -> tuple[list[float], list[float]]:
        """Return (historical_rois, historical_div_prices) for `pair`."""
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

        prices = self._div_price_series(pair.base_id, current_snap, history_snapshots)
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
        live_books: list[LiveOrderBook] | None = None,
        strategy: str = "fast_undercut",
        now_ts: int | None = None,
        skip_thin_walls: bool = True,
    ) -> list[Opportunity]:
        """Find 2-step intra-pair passive limit spread flips."""
        eff_budget = budget_div if budget_div is not None else cfg.budget_div
        div_ex = snapshot.divine_to_exalt if snapshot.divine_to_exalt > 0 else 100.0
        live_idx = self._build_fresh_live_index(live_books, now_ts=now_ts)
        results: list[Opportunity] = []

        for p in snapshot.pairs:
            vol_div = self._pair_volume_div(p, snapshot)
            live_buy = self._lookup_live_edge(
                live_idx, p.quote_id, p.quote_name, p.base_id, p.base_name
            )
            live_sell = self._lookup_live_edge(
                live_idx, p.base_id, p.base_name, p.quote_id, p.quote_name
            )
            if vol_div < cfg.min_hourly_vol_div and not (live_buy or live_sell):
                continue

            m_sell = self._directed_metrics(p, "base_to_quote")
            m_buy = self._directed_metrics(p, "quote_to_base")
            if m_sell is None or m_buy is None:
                continue

            buy_rate = m_buy.limit_ratio
            sell_rate = m_sell.limit_ratio
            if strategy == "match_top":
                buy_rate = m_buy.conservative_vwap + 0.15 * max(0.0, m_buy.limit_ratio - m_buy.conservative_vwap)
                sell_rate = m_sell.conservative_vwap + 0.15 * max(0.0, m_sell.limit_ratio - m_sell.conservative_vwap)
            elif strategy == "patient_wall":
                buy_rate = m_buy.limit_ratio * 1.01
                sell_rate = m_sell.limit_ratio * 1.01
            elif strategy == "instant_sweep":
                buy_rate = m_buy.conservative_vwap
                sell_rate = m_sell.conservative_vwap

            buy_fill = 100.0
            sell_fill = 100.0
            if live_buy is not None:
                b_book, b_age = live_buy
                q_div = self._item_div_price(snapshot, p.quote_id) or 1.0
                walk_b = walk_live_order_book(
                    b_book.tiers,
                    max(1e-6, (eff_budget or self.DEFAULT_RANKING_ANCHOR_DIV) / max(1e-9, q_div)),
                    skip_thin_walls=skip_thin_walls,
                )
                buy_rate = (
                    walk_b["instant_sweep_ratio"]
                    if strategy == "instant_sweep" and walk_b["instant_sweep_ratio"] > 0
                    else (walk_b["best_ratio"] if walk_b["best_ratio"] > 0 else b_book.best_ratio)
                )
                buy_fill = walk_b["sweep_fillable_pct"] if strategy == "instant_sweep" else 100.0
            if live_sell is not None:
                s_book, s_age = live_sell
                b_div = self._item_div_price(snapshot, p.base_id) or 1.0
                walk_s = walk_live_order_book(
                    s_book.tiers,
                    max(1e-6, (eff_budget or self.DEFAULT_RANKING_ANCHOR_DIV) / max(1e-9, b_div)),
                    skip_thin_walls=skip_thin_walls,
                )
                sell_rate = (
                    walk_s["instant_sweep_ratio"]
                    if strategy == "instant_sweep" and walk_s["instant_sweep_ratio"] > 0
                    else (walk_s["best_ratio"] if walk_s["best_ratio"] > 0 else s_book.best_ratio)
                )
                sell_fill = walk_s["sweep_fillable_pct"] if strategy == "instant_sweep" else 100.0

            if not (live_buy or live_sell) and not self._is_two_sided_pair(p):
                continue
            if not (live_buy or live_sell) and m_sell.spread_factor > 2.5:
                continue

            roi_pct = (buy_rate * sell_rate - 1.0) * 100.0
            if not (0.1 < roi_pct <= 45.0):
                continue

            max_safe_cap = cfg.volume_alpha * max(vol_div, cfg.min_hourly_vol_div)
            if eff_budget is not None and eff_budget > 0:
                cap_div = min(eff_budget, max_safe_cap)
                est_profit_div = cap_div * (roi_pct / 100.0)
            else:
                cap_div = max_safe_cap
                est_profit_div = min(self.DEFAULT_RANKING_ANCHOR_DIV, max_safe_cap) * (
                    roi_pct / 100.0
                )

            base_div_price = self._item_div_price(snapshot, p.base_id)
            whole_valid = True
            min_budget_div = 0.0
            if base_div_price and base_div_price > 0:
                min_budget_div = base_div_price
                check_cap = eff_budget if (eff_budget and eff_budget > 0) else cap_div
                if check_cap < base_div_price - 1e-6:
                    whole_valid = False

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

            eff_buy_quote = (1.0 / buy_rate) if buy_rate > 0 else 0.0
            eff_sell_quote = sell_rate
            legs = [
                OpportunityLeg(
                    have_id=p.quote_id,
                    want_id=p.base_id,
                    have_name=p.quote_name,
                    want_name=p.base_name,
                    effective_ratio=round(buy_rate, 6),
                    hourly_vwap_ratio=round(m_buy.raw_vwap, 6),
                    hourly_volume_div=round(vol_div, 1),
                    source="LIVE" if live_buy else "HOURLY",
                    live_submitted_by=live_buy[0].submitted_by if live_buy else None,
                    live_age_seconds=live_buy[1] if live_buy else None,
                    fillable_pct=buy_fill,
                ),
                OpportunityLeg(
                    have_id=p.base_id,
                    want_id=p.quote_id,
                    have_name=p.base_name,
                    want_name=p.quote_name,
                    effective_ratio=round(sell_rate, 6),
                    hourly_vwap_ratio=round(m_sell.raw_vwap, 6),
                    hourly_volume_div=round(vol_div, 1),
                    source="LIVE" if live_sell else "HOURLY",
                    live_submitted_by=live_sell[0].submitted_by if live_sell else None,
                    live_age_seconds=live_sell[1] if live_sell else None,
                    fillable_pct=sell_fill,
                ),
            ]
            live_count = (1 if live_buy else 0) + (1 if live_sell else 0)
            results.append(
                Opportunity(
                    kind="spread",
                    pricing_mode="passive_limit",
                    path=[p.quote_name, p.base_name, p.quote_name],
                    leg_summaries=[
                        f"Buy {p.base_name} ~{eff_buy_quote:.3g} -> Sell ~{eff_sell_quote:.3g} {p.quote_name} ({vol_div:.0f} Div/hr)"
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
                    sparkline=price_series[-24:],
                    two_sided=self._is_two_sided_pair(p) or bool(live_buy or live_sell),
                    opportunity_id=f"spread:{p.quote_id}>{p.base_id}>{p.quote_id}",
                    steps=2,
                    legs=legs,
                    has_live_override=live_count > 0,
                    live_leg_count=live_count,
                    fillable_pct=min(buy_fill, sell_fill),
                    whole_units_valid=whole_valid,
                    min_budget_div=round(min_budget_div, 3),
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
        live_idx: dict[tuple[str, str], tuple[LiveOrderBook, int]] | None = None,
        budget_div: float | None = None,
        skip_thin_walls: bool = True,
    ) -> list[tuple[list[_DirectedEdge], float]]:
        """Run bounded simple-cycle DFS returning (edges, net_roi_pct)."""
        adj = self._build_edges(
            snap,
            pricing_mode=pricing_mode,
            min_vol_div=min_vol_div,
            live_idx=live_idx,
            budget_div=budget_div,
            skip_thin_walls=skip_thin_walls,
        )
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
        live_books: list[LiveOrderBook] | None = None,
        now_ts: int | None = None,
        skip_thin_walls: bool = True,
    ) -> list[Opportunity]:
        """Find bounded simple-cycle arbitrage paths starting at `start_currency`."""
        start_id = self._resolve_node_id(snapshot, start_currency)
        if not start_id:
            return []

        steps_cap = max_steps if max_steps is not None else cfg.max_steps
        eff_budget = budget_div if budget_div is not None else cfg.budget_div
        div_ex = snapshot.divine_to_exalt if snapshot.divine_to_exalt > 0 else 100.0
        live_idx = self._build_fresh_live_index(live_books, now_ts=now_ts)

        cycles = self._find_cycles_in_snapshot(
            snap=snapshot,
            start_id=start_id,
            max_steps=steps_cap,
            pricing_mode=pricing_mode,
            min_vol_div=cfg.min_hourly_vol_div,
            hop_hurdle_pct=cfg.hop_hurdle_pct,
            live_idx=live_idx,
            budget_div=eff_budget,
            skip_thin_walls=skip_thin_walls,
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

            whole_valid = True
            min_budget_div = 0.0
            check_cap = eff_budget if (eff_budget and eff_budget > 0) else cap_div
            curr_units = check_cap
            for e in edges:
                curr_units *= e.rate
                if curr_units < 1.0 - 1e-6:
                    whole_valid = False
                dst_div = self._item_div_price(snapshot, e.dst)
                if dst_div and dst_div > 0:
                    min_budget_div = max(min_budget_div, dst_div)

            est_profit_ex = est_profit_div * div_ex
            profit_per_div = roi_pct / 100.0
            profit_per_div_ex = profit_per_div * div_ex

            sig = tuple([edges[0].src] + [e.dst for e in edges])
            prior_rois = [m.get(sig, 0.0) for m in prior_cycle_maps]
            hits, win, trend = self._persistence_stats(
                roi_pct, prior_rois, cfg.persistence_window
            )

            primary_id = edges[0].dst
            series = self._div_price_series(primary_id, snapshot, history_snapshots)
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
            structured_legs = [
                OpportunityLeg(
                    have_id=e.src,
                    want_id=e.dst,
                    have_name=e.src_name,
                    want_name=e.dst_name,
                    effective_ratio=round(e.rate, 6),
                    hourly_vwap_ratio=round(e.hourly_vwap, 6),
                    hourly_volume_div=round(e.vol_div, 1),
                    source=e.source_tag,
                    live_submitted_by=e.live_submitted_by,
                    live_age_seconds=e.live_age_seconds,
                    fillable_pct=e.fillable_pct,
                )
                for e in edges
            ]
            live_count = sum(1 for e in edges if e.source_tag == "LIVE")
            min_fill = min((e.fillable_pct for e in edges), default=100.0)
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
                    sparkline=series[-24:],
                    two_sided=all(e.two_sided for e in edges),
                    opportunity_id=f"{pricing_mode}:{'>'.join(sig)}",
                    steps=len(edges),
                    legs=structured_legs,
                    has_live_override=live_count > 0,
                    live_leg_count=live_count,
                    fillable_pct=min_fill,
                    whole_units_valid=whole_valid,
                    min_budget_div=round(min_budget_div, 3),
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
        live_books: list[LiveOrderBook] | None = None,
        strategy: str = "fast_undercut",
        enforce_budget_check: bool = False,
        now_ts: int | None = None,
        skip_thin_walls: bool = True,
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
                    live_books=live_books,
                    strategy=strategy,
                    now_ts=now_ts,
                    skip_thin_walls=skip_thin_walls,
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
                    live_books=live_books,
                    now_ts=now_ts,
                    skip_thin_walls=skip_thin_walls,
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
                            live_books=live_books,
                            now_ts=now_ts,
                            skip_thin_walls=skip_thin_walls,
                        )
                        if len(opp.path) >= 4
                    ]
                )

        filtered: list[Opportunity] = []
        for opp in candidates:
            if opp.roi_pct < cfg.min_roi_pct:
                continue
            if enforce_budget_check:
                if not opp.whole_units_valid or opp.fillable_pct < 50.0:
                    continue
            if strict_alert_gates:
                req_hits = min(cfg.min_persistence_hits, opp.persistence_window)
                if opp.persistence_hits < req_hits:
                    continue
                if opp.spread_trend == "Closing":
                    continue
                if "Dump" in opp.signals:
                    continue
            filtered.append(opp)

        filtered.sort(
            key=lambda o: (
                o.est_profit_div
                * max(0.25, o.trend_winrate_pct / 100.0)
                * (1.0 + 0.15 * o.live_leg_count),
                o.roi_pct,
            ),
            reverse=True,
        )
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

    @staticmethod
    def compute_stale_wanted_legs(
        opportunities: list[Opportunity],
        limit: int = 12,
    ) -> list[dict]:
        """Collect high-value HOURLY legs from top opportunities for live OCR verification."""
        wanted: dict[tuple[str, str], dict] = {}
        for opp in opportunities:
            for leg in opp.legs:
                if leg.source == "LIVE":
                    continue
                key = (leg.have_id, leg.want_id)
                if key not in wanted:
                    wanted[key] = {
                        "have_id": leg.have_id,
                        "want_id": leg.want_id,
                        "have_name": leg.have_name,
                        "want_name": leg.want_name,
                        "best_opp_roi_pct": opp.roi_pct,
                        "best_opp_profit_div": opp.est_profit_div,
                        "hourly_volume_div": leg.hourly_volume_div,
                        "count": 1,
                    }
                else:
                    wanted[key]["count"] += 1
                    wanted[key]["best_opp_roi_pct"] = max(
                        wanted[key]["best_opp_roi_pct"], opp.roi_pct
                    )
                    wanted[key]["best_opp_profit_div"] = max(
                        wanted[key]["best_opp_profit_div"], opp.est_profit_div
                    )
        ranked = sorted(
            wanted.values(),
            key=lambda w: (w["best_opp_profit_div"], w["count"], w["best_opp_roi_pct"]),
            reverse=True,
        )
        return ranked[:limit]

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

        series = self._div_price_series(node_id, snapshot, history_snapshots)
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

        cur_ex = snapshot.item_prices_exalt.get(node_id)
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
            "sparkline": series[-24:],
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
                if current_vol_div >= avg_vol * 1.5:
                    signals.append("Surge")
                elif current_vol_div <= avg_vol * 0.5:
                    signals.append("Drying")

        # 72h Z-score spike check (falls back to single-step jump when <6 points)
        if len(price_series) >= 7:
            prior = price_series[:-1]
            mean = sum(prior) / len(prior)
            std = pstdev(prior)
            if std > 1e-12 and abs((price_series[-1] - mean) / std) >= 2.2:
                signals.append("Spike")
        elif len(price_series) >= 2 and price_series[-2] > 0:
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
        """Compute Market Pulse, Div/Ex series, Volume Surges, & true GGG Dumping Watch."""
        vol_by_pair: list[tuple[str, float]] = []
        surges: list[dict] = []
        dumping: list[tuple[str, float]] = []
        seen_names: set[str] = set()
        anchors = ("divine", "exalt", "chaos")

        prior_vols_by_pair: dict[tuple[str, str], list[float]] = {}
        for h_snap in history_snapshots[-24:]:
            for hp in h_snap.pairs:
                hv = self._pair_volume_div(hp, h_snap)
                if hv > 0:
                    prior_vols_by_pair.setdefault((hp.base_id, hp.quote_id), []).append(hv)

        for p in snapshot.pairs:
            vol_div = self._pair_volume_div(p, snapshot)
            if vol_div <= 0:
                continue
            label = f"{p.base_name}/{p.quote_name}"
            vol_by_pair.append((label, round(vol_div, 1)))

            is_anchor_pair = any(_is_anchor(p.base_id, a) for a in anchors) and any(
                _is_anchor(p.quote_id, a) for a in anchors
            )
            unit_price_div = self._item_div_price(snapshot, p.base_id) or 0.0
            is_whale_item = unit_price_div > 150.0
            if vol_div >= 15.0 and not is_anchor_pair and not is_whale_item:
                prior_list = prior_vols_by_pair.get((p.base_id, p.quote_id), [])
                avg_24h = (sum(prior_list) / len(prior_list)) if prior_list else 0.0
                surge_mult = round(vol_div / avg_24h, 2) if avg_24h > 0 else 1.0
                surges.append(
                    {
                        "label": label,
                        "item": p.base_name,
                        "surge_mult": surge_mult,
                        "vol_div": round(vol_div, 1),
                    }
                )

            if p.base_name not in seen_names and vol_div >= 10.0:
                seen_names.add(p.base_name)
                series = self._div_price_series(
                    p.base_id, snapshot, history_snapshots[-24:]
                )
                if len(series) >= 2 and series[0] > 0:
                    drop = ((series[-1] - series[0]) / series[0]) * 100.0
                    if -95.0 < drop <= -5.0:
                        dumping.append((p.base_name, round(drop, 1)))

        vol_by_pair.sort(key=lambda kv: kv[1], reverse=True)
        surges.sort(key=lambda s: (s["surge_mult"], s["vol_div"]), reverse=True)
        dumping.sort(key=lambda kv: kv[1])

        div_ex_series = [
            round(h.divine_to_exalt, 2)
            for h in history_snapshots[-48:]
            if h.divine_to_exalt > 0
        ]
        if snapshot.divine_to_exalt > 0:
            div_ex_series.append(round(snapshot.divine_to_exalt, 2))

        return {
            "divine_to_exalt": round(snapshot.divine_to_exalt, 1),
            "chaos_to_exalt": round(snapshot.chaos_to_exalt, 1),
            "div_ex_series": div_ex_series,
            "hottest_liquidity": vol_by_pair[:3],
            "volume_surges": surges[:5],
            "dumping_watch": dumping[:3],
        }
