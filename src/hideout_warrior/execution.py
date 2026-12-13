"""Single-source-of-truth whole-integer execution solver for WebUI, OCR, and Discord."""

from __future__ import annotations

import math
from dataclasses import asdict, dataclass, field
from typing import Any

ANCHOR_DISPLAY: dict[str, str] = {
    "exalt": "Exalted Orb",
    "divine": "Divine Orb",
    "chaos": "Chaos Orb",
}


def canonical_anchor(name: str) -> str | None:
    low = (name or "").strip().lower()
    if not low:
        return None
    if "divine" in low or low in ("div", "d"):
        return "divine"
    if "chaos" in low or low == "c":
        return "chaos"
    if "exalt" in low or low == "ex":
        return "exalt"
    return None


def anchor_exalt_value(anchor: str, div_rate: float, chaos_rate: float) -> float:
    if anchor == "divine":
        return div_rate if div_rate > 0 else 100.0
    if anchor == "chaos":
        return chaos_rate if chaos_rate > 0 else 4.0
    return 1.0


@dataclass(frozen=True)
class ExecutionStep:
    step: int
    kind: str  # "convert" | "trade"
    have_name: str
    want_name: str
    have_qty: int
    want_qty: int
    rate: float
    source: str = "HOURLY EST"
    note: str = ""

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass(frozen=True)
class ExecutionPlan:
    steps: list[ExecutionStep] = field(default_factory=list)
    executable: bool = True
    warning: str | None = None
    start_currency: str = ""
    start_budget_int: int = 0
    deployed_quote_int: int = 0
    gross_return_quote_int: int = 0
    net_profit_quote_int: int = 0
    net_roi_pct: float = 0.0
    whole_units: int = 0

    def to_dict(self) -> dict[str, Any]:
        d = asdict(self)
        d["steps"] = [s.to_dict() for s in self.steps]
        return d


def solve_integer_spread(
    buy_price_per_item: float,
    sell_price_per_item: float,
    max_quote_int: int,
) -> dict[str, Any]:
    """Find the best whole-integer item bundle within `max_quote_int` where sell > buy.

    If no profitable integer bundle fits inside `max_quote_int`, returns `executable=False`
    along with the smallest profitable integer bundle (`min_units`, `min_buy_quote`,
    `min_sell_quote`) so the UI never displays impossible fractional quantities.
    """
    if buy_price_per_item <= 0 or sell_price_per_item <= 0:
        return {
            "executable": False,
            "units": 0,
            "buy_quote": 1,
            "sell_quote": 1,
            "min_units": 1,
            "min_buy_quote": 1,
            "min_sell_quote": 1,
        }

    # Find smallest profitable integer bundle (1..50 units) for minimum-needed guidance
    min_units = 1
    min_buy_quote = max(1, int(math.ceil(buy_price_per_item - 1e-9)))
    min_sell_quote = max(1, int(math.floor(sell_price_per_item + 1e-9)))
    if sell_price_per_item > buy_price_per_item:
        for u in range(1, 51):
            bq = max(1, int(math.ceil(u * buy_price_per_item - 1e-9)))
            sq = max(1, int(math.floor(u * sell_price_per_item + 1e-9)))
            if sq > bq:
                min_units = u
                min_buy_quote = bq
                min_sell_quote = sq
                break

    if max_quote_int >= min_buy_quote and sell_price_per_item > buy_price_per_item:
        max_u = max(1, int(math.floor(max_quote_int / buy_price_per_item + 1e-9)))
        lo_u = max(1, max_u - 200)
        for u in range(max_u, lo_u - 1, -1):
            bq = max(1, int(math.ceil(u * buy_price_per_item - 1e-9)))
            if bq > max_quote_int:
                continue
            sq = max(1, int(math.floor(u * sell_price_per_item + 1e-9)))
            if sq > bq:
                return {
                    "executable": True,
                    "units": u,
                    "buy_quote": bq,
                    "sell_quote": sq,
                    "min_units": min_units,
                    "min_buy_quote": min_buy_quote,
                    "min_sell_quote": min_sell_quote,
                }

    return {
        "executable": False,
        "units": 0,
        "buy_quote": min_buy_quote,
        "sell_quote": min_sell_quote,
        "min_units": min_units,
        "min_buy_quote": min_buy_quote,
        "min_sell_quote": min_sell_quote,
    }


def simulate_route_execution(
    legs: list[dict[str, Any]],
    budget_amount: float,
    budget_currency: str,
    divine_to_exalt: float = 100.0,
    chaos_to_exalt: float = 4.0,
    bridge_info: dict[str, Any] | None = None,
) -> ExecutionPlan:
    """Compute strictly whole-integer execution steps (plus Step 0 auto-convert if needed)."""
    if not legs:
        return ExecutionPlan(
            executable=False,
            warning="No route legs provided.",
            start_currency=ANCHOR_DISPLAY.get(canonical_anchor(budget_currency) or "", budget_currency),
            start_budget_int=max(1, int(math.floor(max(0.0, budget_amount)))),
        )

    div_rate = divine_to_exalt if divine_to_exalt > 0 else 100.0
    chaos_rate = chaos_to_exalt if chaos_to_exalt > 0 else 4.0

    budget_int = max(1, int(math.floor(max(0.0, float(budget_amount)) + 1e-9)))
    budget_anchor = canonical_anchor(budget_currency) or "exalt"
    first_have = str(legs[0].get("have_name") or "")
    start_anchor = canonical_anchor(first_have)

    steps: list[ExecutionStep] = []
    start_quote_int = budget_int

    if start_anchor and start_anchor != budget_anchor:
        raw_rate: float | None = None
        if bridge_info and isinstance(bridge_info.get("rate"), (int, float)):
            r = float(bridge_info["rate"])
            if r > 0:
                raw_rate = r
        if raw_rate is None:
            raw_rate = anchor_exalt_value(budget_anchor, div_rate, chaos_rate) / max(
                1e-9, anchor_exalt_value(start_anchor, div_rate, chaos_rate)
            )
        src = str(bridge_info.get("source") or "Snapshot") if bridge_info else "Snapshot"
        avg_24h = (
            float(bridge_info["avg_24h"])
            if bridge_info and isinstance(bridge_info.get("avg_24h"), (int, float))
            else None
        )
        converted_int = max(0, int(math.floor(budget_int * raw_rate + 1e-9)))
        start_quote_int = converted_int
        note = f"24h avg 1:{avg_24h:.2f}" if avg_24h and avg_24h > 0 else ""
        steps.append(
            ExecutionStep(
                step=0,
                kind="convert",
                have_name=ANCHOR_DISPLAY.get(budget_anchor, budget_currency),
                want_name=first_have or ANCHOR_DISPLAY.get(start_anchor, start_anchor),
                have_qty=budget_int,
                want_qty=max(1, converted_int),
                rate=round(raw_rate, 4),
                source=src,
                note=note,
            )
        )

    # Case 1: 2-leg spread (Quote -> Item -> Quote)
    if (
        len(legs) == 2
        and str(legs[0].get("have_name", "")).strip().lower()
        == str(legs[1].get("want_name", "")).strip().lower()
    ):
        leg0, leg1 = legs[0], legs[1]
        r0 = float(leg0.get("effective_ratio") or 0.0)
        r1 = float(leg1.get("effective_ratio") or 0.0)
        buy_price = (1.0 / r0) if r0 > 0 else 0.0
        sell_price = r1 if r1 > 0 else 0.0
        solved = solve_integer_spread(buy_price, sell_price, start_quote_int)

        src0 = str(leg0.get("source") or "HOURLY EST")
        src1 = str(leg1.get("source") or "HOURLY EST")
        if src0 == "LIVE" and leg0.get("live_submitted_by"):
            src0 = f"LIVE ({leg0['live_submitted_by']})"
        if src1 == "LIVE" and leg1.get("live_submitted_by"):
            src1 = f"LIVE ({leg1['live_submitted_by']})"

        units_disp = solved["units"] if solved["executable"] else solved["min_units"]
        buy_q = solved["buy_quote"]
        sell_q = solved["sell_quote"]

        steps.append(
            ExecutionStep(
                step=1,
                kind="trade",
                have_name=str(leg0.get("have_name") or ""),
                want_name=str(leg0.get("want_name") or ""),
                have_qty=buy_q,
                want_qty=units_disp,
                rate=round(r0, 5),
                source=src0,
                note=f"Fill {float(leg0.get('fillable_pct', 100.0)):.0f}%",
            )
        )
        steps.append(
            ExecutionStep(
                step=2,
                kind="trade",
                have_name=str(leg1.get("have_name") or ""),
                want_name=str(leg1.get("want_name") or ""),
                have_qty=units_disp,
                want_qty=sell_q,
                rate=round(r1, 5),
                source=src1,
                note=f"Fill {float(leg1.get('fillable_pct', 100.0)):.0f}%",
            )
        )

        if solved["executable"]:
            net_q = sell_q - buy_q
            roi = (net_q / buy_q) * 100.0 if buy_q > 0 else 0.0
            return ExecutionPlan(
                steps=steps,
                executable=True,
                warning=None,
                start_currency=first_have,
                start_budget_int=start_quote_int,
                deployed_quote_int=buy_q,
                gross_return_quote_int=sell_q,
                net_profit_quote_int=net_q,
                net_roi_pct=round(roi, 2),
                whole_units=units_disp,
            )

        warning = (
            f"At {start_quote_int} {first_have}, integer rounding yields no profitable trade. "
            f"Minimum profitable bundle: {solved['min_buy_quote']} {first_have} -> "
            f"{solved['min_units']} {leg0.get('want_name')} -> {solved['min_sell_quote']} {first_have}."
        )
        return ExecutionPlan(
            steps=steps,
            executable=False,
            warning=warning,
            start_currency=first_have,
            start_budget_int=start_quote_int,
            deployed_quote_int=0,
            gross_return_quote_int=0,
            net_profit_quote_int=0,
            net_roi_pct=0.0,
            whole_units=0,
        )

    # Case 2: Multi-hop cycle (>2 legs)
    running = start_quote_int
    executable = running >= 1
    for idx, leg in enumerate(legs, start=1):
        ratio = float(leg.get("effective_ratio") or 0.0)
        have_q = max(1, running)
        want_q = max(1, int(math.floor(have_q * ratio + 1e-9)))
        if running < 1 or int(math.floor(have_q * ratio + 1e-9)) < 1:
            executable = False
        src = str(leg.get("source") or "HOURLY EST")
        steps.append(
            ExecutionStep(
                step=idx,
                kind="trade",
                have_name=str(leg.get("have_name") or ""),
                want_name=str(leg.get("want_name") or ""),
                have_qty=have_q,
                want_qty=want_q,
                rate=round(ratio, 5),
                source=src,
                note=f"Fill {float(leg.get('fillable_pct', 100.0)):.0f}%",
            )
        )
        running = int(math.floor(have_q * ratio + 1e-9))

    net_q = (running - start_quote_int) if executable else 0
    if executable and net_q <= 0:
        executable = False

    warning = (
        None
        if executable
        else f"Budget of {start_quote_int} {first_have} is too small for whole-integer multi-hop execution."
    )
    roi = (net_q / start_quote_int) * 100.0 if executable and start_quote_int > 0 else 0.0
    return ExecutionPlan(
        steps=steps,
        executable=executable,
        warning=warning,
        start_currency=first_have,
        start_budget_int=start_quote_int,
        deployed_quote_int=start_quote_int if executable else 0,
        gross_return_quote_int=running if executable else 0,
        net_profit_quote_int=net_q,
        net_roi_pct=round(roi, 2),
        whole_units=running if executable else 0,
    )
