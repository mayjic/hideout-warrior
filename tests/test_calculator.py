"""Unit tests for spread & Exalt/Divine profit calculator."""

import pytest

from hideout_warrior.calculator import analyze_order_book
from hideout_warrior.models import OrderBook, TradeTier


def test_analyze_order_book_exalt_quote():
    book = OrderBook(
        available=[TradeTier(1, 108.80, 20)],
        competing=[TradeTier(1, 108.50, 434)],
    )
    res = analyze_order_book(
        book=book,
        quote_currency="exalt",
        divine_to_exalt=108.80,
        budget=108.50,
        budget_currency="exalt",
    )
    assert res is not None
    assert res.buy_price_quote == pytest.approx(108.50)
    assert res.sell_price_quote == pytest.approx(108.80)
    assert res.spread_quote == pytest.approx(0.30)
    assert res.profit_per_unit_exalt == pytest.approx(0.30)
    assert res.profit_per_unit_divine == pytest.approx(0.30 / 108.80)
    assert res.budget_units == pytest.approx(1.0)
    assert res.budget_profit_exalt == pytest.approx(0.30)
    assert res.supply_stock == 20
    assert res.demand_stock == 434
    assert res.demand_supply_ratio == pytest.approx(434 / 20)


def test_analyze_order_book_divine_quote_with_divine_budget():
    book = OrderBook(
        available=[TradeTier(1, 2.5, 15)],
        competing=[TradeTier(1, 2.0, 30)],
    )
    res = analyze_order_book(
        book=book,
        quote_currency="divine",
        divine_to_exalt=120.0,
        budget=10.0,
        budget_currency="divine",
    )
    assert res is not None
    assert res.spread_quote == pytest.approx(0.5)
    assert res.roi_pct == pytest.approx(25.0)
    assert res.profit_per_unit_divine == pytest.approx(0.5)
    assert res.profit_per_unit_exalt == pytest.approx(60.0)
    assert res.budget_units == pytest.approx(5.0)
    assert res.budget_profit_divine == pytest.approx(2.5)
    assert res.budget_profit_exalt == pytest.approx(300.0)


def test_analyze_order_book_chaos_quote_custom_value():
    book = OrderBook(
        available=[TradeTier(1, 10.0, 15)],
        competing=[TradeTier(1, 8.5, 40)],
    )
    res = analyze_order_book(
        book=book,
        quote_currency="chaos",
        divine_to_exalt=120.0,
        budget=85.0,
        budget_currency="chaos",
        quote_value_exalt=4.0,
        chaos_to_exalt=4.0,
        want_name="Item X",
        have_name="Chaos Orb",
    )
    assert res is not None
    assert res.spread_quote == pytest.approx(1.5)
    assert res.profit_per_unit_exalt == pytest.approx(6.0)
    assert res.profit_per_unit_divine == pytest.approx(0.05)
    assert res.budget_units == pytest.approx(10.0)
    assert res.budget_profit_quote == pytest.approx(15.0)
    assert res.budget_profit_exalt == pytest.approx(60.0)
    assert res.budget_profit_divine == pytest.approx(0.5)
    assert res.want_name == "Item X"
    assert res.have_name == "Chaos Orb"
