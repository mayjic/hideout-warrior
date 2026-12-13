"""Shared predefined flip strategy engine for desktop OCR overlay and WebUI."""

from __future__ import annotations

import math

from hideout_warrior.models import OrderBook, TradePlan, TradeTier
from hideout_warrior.parser import clean_currency_label

STRATEGIES = ("fast_undercut", "match_top", "patient_wall", "instant_sweep")

STRATEGY_LABELS: dict[str, str] = {
    "fast_undercut": "Fast Undercut (Queue #1)",
    "match_top": "Match Top Book",
    "patient_wall": "Patient Wall-Beat",
    "instant_sweep": "Instant Sweep",
}

_FALLBACK_QUOTE_DISPLAY: dict[str, str] = {
    "exalt": "Exalted Orb",
    "divine": "Divine Orb",
    "chaos": "Chaos Orb",
}


def _canonical_anchor(name: str) -> str | None:
    low = name.strip().lower()
    if not low:
        return None
    if "divine" in low or low in ("div", "d"):
        return "divine"
    if "chaos" in low or low == "c":
        return "chaos"
    if "exalt" in low or low == "ex":
        return "exalt"
    return None


def _tier_price(tier: TradeTier, reversed_orientation: bool) -> float:
    if reversed_orientation:
        return (tier.left / tier.right) if tier.right > 0 else 0.0
    return (tier.right / tier.left) if tier.left > 0 else 0.0


def _pick_tick(price: float, spread: float) -> float:
    if spread <= 0:
        return 0.0
    if price >= 10.0 and spread >= 4.0:
        base = 1.0
    elif price >= 1.0 and spread >= 0.3:
        base = 0.05
    else:
        base = 0.01
    return min(base, max(0.01, spread * 0.15))


def _resolve_currency_exalt(
    name: str,
    div_rate: float,
    chaos_rate: float,
    override_exalt: float | None = None,
) -> float:
    low = name.strip().lower()
    if "divine" in low or low == "div":
        return div_rate
    if "chaos" in low:
        return chaos_rate
    if "exalt" in low:
        return 1.0
    if override_exalt is not None and override_exalt > 0:
        return float(override_exalt)
    return 1.0


def _fmt_num(val: float) -> str:
    if abs(val - round(val)) < 1e-6:
        return str(int(round(val)))
    return f"{val:.2f}".rstrip("0").rstrip(".")


def build_trade_plan(
    book: OrderBook,
    strategy: str = "fast_undercut",
    want_name: str = "",
    have_name: str = "",
    fallback_quote: str = "exalt",
    divine_to_exalt: float = 100.0,
    chaos_to_exalt: float = 4.0,
    quote_value_exalt: float | None = None,
    want_value_exalt: float | None = None,
    budget: float = 100.0,
    budget_currency: str = "exalt",
    auto_skip_thin_walls: bool = True,
    trend_info: dict | None = None,
    bridge_info: dict | None = None,
) -> TradePlan | None:
    """Build an actionable, whole-unit TradePlan from a parsed OrderBook and strategy."""
    avail_tiers = [t for t in book.available if not t.is_tail] or list(book.available)
    comp_tiers = [t for t in book.competing if not t.is_tail] or list(book.competing)
    if not avail_tiers or not comp_tiers:
        return None

    strat = strategy if strategy in STRATEGY_LABELS else "fast_undercut"
    strat_label = STRATEGY_LABELS[strat]

    best_avail = avail_tiers[0]
    best_comp = comp_tiers[0]
    reversed_orientation = (
        best_avail.left > best_avail.right and best_comp.left > best_comp.right
    )

    clean_want = clean_currency_label(want_name)
    clean_have = clean_currency_label(have_name)
    fallback_display = _FALLBACK_QUOTE_DISPLAY.get(
        fallback_quote.strip().lower(), "Exalted Orb"
    )

    if reversed_orientation:
        item_name = clean_have or "Item"
        quote_name = clean_want or fallback_display
        buy_section = "available"
        sell_section = "competing"
        buy_tiers = avail_tiers
        sell_tiers = comp_tiers
        active_quote_override = want_value_exalt
    else:
        item_name = clean_want or "Item"
        quote_name = clean_have or fallback_display
        buy_section = "competing"
        sell_section = "available"
        buy_tiers = comp_tiers
        sell_tiers = avail_tiers
        active_quote_override = quote_value_exalt

    buy_tier = buy_tiers[0]
    sell_tier = sell_tiers[0]
    skipped_thin_sell: TradeTier | None = None
    skipped_thin_buy: TradeTier | None = None

    if (
        auto_skip_thin_walls
        and strat != "instant_sweep"
        and len(sell_tiers) >= 2
        and sell_tiers[0].stock > 0
        and sell_tiers[0].stock < max(100, sell_tiers[1].stock * 0.08)
        and sell_tiers[1].stock >= sell_tiers[0].stock * 5
    ):
        skipped_thin_sell = sell_tiers[0]
        sell_tier = sell_tiers[1]

    if strat == "patient_wall" and len(buy_tiers) >= 2 and buy_tiers[0].stock > 0:
        for candidate in buy_tiers[1:4]:
            if candidate.stock >= buy_tiers[0].stock * 5:
                skipped_thin_buy = buy_tiers[0]
                buy_tier = candidate
                break

    if strat == "instant_sweep":
        # Instant sweep crosses the spread: pay top ask (sell_tiers[0]), hit top bid (buy_tiers[0])
        buy_section, sell_section = sell_section, buy_section
        buy_tier, sell_tier = sell_tiers[0], buy_tiers[0]
        skipped_thin_sell = None
        skipped_thin_buy = None

    raw_buy = _tier_price(buy_tier, reversed_orientation)
    raw_sell = _tier_price(sell_tier, reversed_orientation)
    if raw_buy <= 0 or raw_sell <= 0:
        return None

    raw_spread = raw_sell - raw_buy
    if strat in ("fast_undercut", "patient_wall") and raw_spread > 0:
        buy_tick = _pick_tick(raw_buy, raw_spread)
        sell_tick = _pick_tick(raw_sell, raw_spread)
        rec_buy = round(raw_buy + buy_tick, 4)
        rec_sell = round(raw_sell - sell_tick, 4)
    else:
        rec_buy = round(raw_buy, 4)
        rec_sell = round(raw_sell, 4)

    spread_quote = rec_sell - rec_buy
    roi_pct = (spread_quote / rec_buy) * 100.0 if rec_buy > 0 else 0.0

    div_rate = divine_to_exalt if divine_to_exalt > 0 else 100.0
    chaos_rate = chaos_to_exalt if chaos_to_exalt > 0 else 4.0
    quote_exalt = _resolve_currency_exalt(
        quote_name, div_rate, chaos_rate, active_quote_override
    )
    budget_unit_exalt = _resolve_currency_exalt(budget_currency, div_rate, chaos_rate)

    profit_per_unit_exalt = spread_quote * quote_exalt
    profit_per_unit_divine = profit_per_unit_exalt / div_rate

    budget_anchor = _canonical_anchor(budget_currency)
    quote_anchor = _canonical_anchor(quote_name)
    step0_text: str | None = None
    conversion_rate: float | None = None
    conversion_source: str | None = None
    conversion_avg_24h: float | None = None

    if budget_anchor and quote_anchor and budget_anchor != quote_anchor:
        raw_rate = None
        if bridge_info and isinstance(bridge_info.get("rate"), (int, float)):
            r = float(bridge_info["rate"])
            if r > 0:
                raw_rate = r
        if raw_rate is None:
            raw_rate = budget_unit_exalt / max(1e-9, quote_exalt)
        conversion_rate = round(raw_rate, 4)
        conversion_source = str(bridge_info.get("source") or "Snapshot") if bridge_info else "Snapshot"
        if bridge_info and isinstance(bridge_info.get("avg_24h"), (int, float)):
            a24 = float(bridge_info["avg_24h"])
            if a24 > 0:
                conversion_avg_24h = round(a24, 4)

        budget_int = max(1, int(math.floor(max(0.0, float(budget)) + 1e-9)))
        converted_quote_int = int(math.floor(budget_int * raw_rate + 1e-9))
        budget_in_quote = float(converted_quote_int)
        budget_display = _FALLBACK_QUOTE_DISPLAY.get(budget_anchor, budget_currency)
        hist_note = (
            f" [{conversion_source}, 24h avg 1:{_fmt_num(conversion_avg_24h)}]"
            if conversion_avg_24h
            else f" [{conversion_source}]"
        )
        step0_text = (
            f"Convert (Have: {budget_int} {budget_display} -> Want: {converted_quote_int} {quote_name}) "
            f"@ 1:{_fmt_num(raw_rate)}{hist_note}"
        )
    else:
        budget_in_quote = (max(0.0, float(budget)) * budget_unit_exalt) / max(
            1e-9, quote_exalt
        )

    whole_units = int(math.floor(budget_in_quote / rec_buy + 1e-9)) if rec_buy > 0 else 0
    if whole_units >= 1:
        raw_deployed = whole_units * rec_buy
        deployed_int = max(1, int(math.floor(raw_deployed + 1e-9)))
        if budget_in_quote >= 1.0:
            deployed_int = min(deployed_int, int(math.floor(budget_in_quote + 1e-9)))
        gross_int = max(1, int(round(whole_units * rec_sell)))
        deployed_quote = float(deployed_int)
        reserve_quote = max(0.0, budget_in_quote - deployed_quote)
        gross_return_quote = float(gross_int)
        budget_profit_quote = float(gross_int - deployed_int)
        dep_s = str(deployed_int)
        gross_s = str(gross_int)
    else:
        deployed_quote = 0.0
        reserve_quote = max(0.0, budget_in_quote)
        gross_return_quote = 0.0
        budget_profit_quote = 0.0
        min_buy_int = max(1, int(math.ceil(rec_buy)))
        min_sell_int = max(1, int(round(rec_sell)))
        dep_s = str(min_buy_int)
        gross_s = str(min_sell_int)

    budget_profit_exalt = budget_profit_quote * quote_exalt
    budget_profit_divine = budget_profit_exalt / div_rate

    buy_s = _fmt_num(rec_buy)
    sell_s = _fmt_num(rec_sell)
    units_disp = max(1, whole_units)

    if reversed_orientation:
        step1_text = (
            f"Swap pair (Want: {units_disp} {item_name}, Have: {dep_s} {quote_name}) @ {buy_s}"
        )
        step2_text = (
            f"On THIS screen (Want: {gross_s} {quote_name}, Have: {units_disp} {item_name}) @ {sell_s}"
        )
    else:
        step1_text = (
            f"On THIS screen (Want: {units_disp} {item_name}, Have: {dep_s} {quote_name}) @ {buy_s}"
        )
        step2_text = (
            f"Swap pair (Want: {gross_s} {quote_name}, Have: {units_disp} {item_name}) @ {sell_s}"
        )

    slope_24h = float(trend_info.get("slope_24h_pct", 0.0)) if trend_info else 0.0
    if trend_info and slope_24h <= -8.0:
        verdict = "AVOID"
        verdict_reason = f"Falling knife ({slope_24h:+.1f}% 24h)"
    elif spread_quote <= 0:
        verdict = "AVOID"
        verdict_reason = "Negative / zero spread"
    elif whole_units < 1:
        verdict = "NO_BUDGET"
        verdict_reason = f"Need >= {dep_s} {quote_name} for 1 whole unit"
    elif roi_pct < 1.5:
        verdict = "TIGHT"
        verdict_reason = f"Tight margin (+{roi_pct:.2f}%)"
    else:
        verdict = "FLIP"
        verdict_reason = f"+{roi_pct:.1f}% ({strat_label})"

    alt_hop_text: str | None = None
    alt_hop_roi_pct = 0.0
    if trend_info:
        try:
            cross_pct = float(trend_info.get("cross_spread_pct") or 0.0)
        except (TypeError, ValueError):
            cross_pct = 0.0
        cheapest = trend_info.get("cheapest_quote")
        richest = trend_info.get("richest_quote")
        if (
            cross_pct > 1.0
            and isinstance(cheapest, (list, tuple))
            and isinstance(richest, (list, tuple))
            and len(cheapest) >= 1
            and len(richest) >= 1
            and str(cheapest[0]).strip()
            and str(richest[0]).strip()
            and str(cheapest[0]).strip().lower() != str(richest[0]).strip().lower()
        ):
            alt_hop_roi_pct = round(cross_pct, 2)
            alt_hop_text = (
                f"Alt Hop: Buy {item_name} in {cheapest[0]} -> Sell in {richest[0]} (+{cross_pct:.1f}%)"
            )

    return TradePlan(
        strategy=strat,
        strategy_label=strat_label,
        item_name=item_name,
        quote_name=quote_name,
        reversed_orientation=reversed_orientation,
        buy_section=buy_section,
        sell_section=sell_section,
        buy_tier=buy_tier,
        sell_tier=sell_tier,
        skipped_thin_sell_tier=skipped_thin_sell,
        skipped_thin_buy_tier=skipped_thin_buy,
        recommended_buy_price=rec_buy,
        recommended_sell_price=rec_sell,
        spread_quote=spread_quote,
        roi_pct=roi_pct,
        profit_per_unit_exalt=profit_per_unit_exalt,
        profit_per_unit_divine=profit_per_unit_divine,
        whole_units=whole_units,
        deployed_quote=deployed_quote,
        reserve_quote=reserve_quote,
        gross_return_quote=gross_return_quote,
        budget_profit_quote=budget_profit_quote,
        budget_profit_exalt=budget_profit_exalt,
        budget_profit_divine=budget_profit_divine,
        step1_text=step1_text,
        step2_text=step2_text,
        verdict=verdict,
        verdict_reason=verdict_reason,
        alt_hop_text=alt_hop_text,
        alt_hop_roi_pct=alt_hop_roi_pct,
        step0_text=step0_text,
        conversion_rate=conversion_rate,
        conversion_source=conversion_source,
        conversion_avg_24h=conversion_avg_24h,
    )
