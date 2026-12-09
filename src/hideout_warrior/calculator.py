"""Spread, ROI, and Exalt/Divine profit calculator (Gold excluded)."""

from __future__ import annotations

from hideout_warrior.models import FlipAnalysis, OrderBook


def analyze_order_book(
    book: OrderBook,
    quote_currency: str,
    divine_to_exalt: float,
    budget: float,
    budget_currency: str,
    quote_value_exalt: float | None = None,
    chaos_to_exalt: float | None = None,
    want_name: str = "",
    have_name: str = "",
) -> FlipAnalysis | None:
    """Compute spread, ROI %, and projected Exalt/Divine profit from an OrderBook."""
    best_ask = book.best_ask
    best_bid = book.best_bid
    if best_ask is None or best_bid is None:
        return None

    buy_price = best_bid.unit_price
    sell_price = best_ask.unit_price
    if buy_price <= 0 or sell_price <= 0:
        return None

    rate = divine_to_exalt if divine_to_exalt > 0 else 100.0
    chaos_rate = chaos_to_exalt if (chaos_to_exalt and chaos_to_exalt > 0) else 4.0
    quote = quote_currency.lower()
    b_cur = budget_currency.lower()

    spread_quote = sell_price - buy_price
    roi_pct = (spread_quote / buy_price) * 100.0

    if quote_value_exalt is not None and quote_value_exalt > 0:
        q_exalt = float(quote_value_exalt)
    elif quote == "divine":
        q_exalt = rate
    elif quote == "chaos":
        q_exalt = chaos_rate
    else:
        q_exalt = 1.0

    profit_per_unit_exalt = spread_quote * q_exalt
    profit_per_unit_divine = profit_per_unit_exalt / rate

    if b_cur == "divine":
        budget_unit_exalt = rate
    elif b_cur == "chaos":
        budget_unit_exalt = chaos_rate
    else:
        budget_unit_exalt = 1.0

    budget_in_quote = (budget * budget_unit_exalt) / q_exalt
    budget_units = budget_in_quote / buy_price
    budget_profit_quote = budget_units * spread_quote
    budget_profit_exalt = budget_units * profit_per_unit_exalt
    budget_profit_divine = budget_units * profit_per_unit_divine

    supply_stock = book.top_available_stock
    demand_stock = book.top_competing_stock
    if supply_stock > 0:
        demand_supply_ratio = demand_stock / supply_stock
    else:
        demand_supply_ratio = float(demand_stock) if demand_stock > 0 else 0.0

    return FlipAnalysis(
        buy_price_quote=buy_price,
        sell_price_quote=sell_price,
        spread_quote=spread_quote,
        roi_pct=roi_pct,
        profit_per_unit_exalt=profit_per_unit_exalt,
        profit_per_unit_divine=profit_per_unit_divine,
        budget_units=budget_units,
        budget_profit_exalt=budget_profit_exalt,
        budget_profit_divine=budget_profit_divine,
        supply_stock=supply_stock,
        demand_stock=demand_stock,
        demand_supply_ratio=demand_supply_ratio,
        divine_to_exalt_rate=rate,
        quote_currency=quote,
        want_name=want_name,
        have_name=have_name,
        quote_value_exalt=q_exalt,
        budget_profit_quote=budget_profit_quote,
    )
