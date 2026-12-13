"""Unit tests for predefined flip strategies, thin-wall skipping, and whole-unit sizing."""

import pytest

from hideout_warrior.models import OrderBook, TradeTier
from hideout_warrior.strategy import build_trade_plan


def test_chaos_divine_reversed_orientation_skips_thin_sell_wall() -> None:
    # Exact log values from Chaos Orb / Divine Orb live scan
    book = OrderBook(
        available=[
            TradeTier(5.10, 1.0, 2091, bbox=(10, 40, 290, 62)),
            TradeTier(5.0, 1.0, 95),
            TradeTier(4.51, 1.0, 1100),
            TradeTier(4.10, 1.0, 557637, is_tail=True),
        ],
        competing=[
            TradeTier(5.20, 1.0, 75, bbox=(10, 240, 290, 262)),
            TradeTier(6.0, 1.0, 4399, bbox=(10, 268, 290, 290)),
            TradeTier(6.50, 1.0, 33572, is_tail=True),
        ],
    )

    plan = build_trade_plan(
        book=book,
        strategy="fast_undercut",
        want_name="Chaos Orb",
        have_name="Divine Orb ★",
        divine_to_exalt=110.0,
        chaos_to_exalt=21.5,
        budget=50.0,
        budget_currency="divine",
        auto_skip_thin_walls=True,
    )
    assert plan is not None
    assert plan.reversed_orientation is True
    assert plan.item_name == "Divine Orb"
    assert plan.quote_name == "Chaos Orb"
    assert plan.skipped_thin_sell_tier is not None
    assert plan.skipped_thin_sell_tier.stock == 75
    assert plan.sell_tier.stock == 4399
    assert plan.recommended_buy_price == pytest.approx(5.15, abs=0.01)
    assert plan.recommended_sell_price == pytest.approx(5.95, abs=0.01)
    assert plan.verdict == "FLIP"
    assert "Swap pair" in plan.step1_text
    assert "On THIS screen" in plan.step2_text

    match_plan = build_trade_plan(
        book=book,
        strategy="match_top",
        want_name="Chaos Orb",
        have_name="Divine Orb",
        divine_to_exalt=110.0,
        chaos_to_exalt=21.5,
        budget=50.0,
        budget_currency="divine",
        auto_skip_thin_walls=True,
    )
    assert match_plan is not None
    assert match_plan.recommended_buy_price == pytest.approx(5.10, abs=0.01)
    assert match_plan.recommended_sell_price == pytest.approx(6.00, abs=0.01)


def test_astrids_creativity_50_div_whole_unit_strategies() -> None:
    # Exact live book values from Images 2 & 3 (Want: Astrid's Creativity, Have: Divine Orb)
    book = OrderBook(
        available=[
            TradeTier(1.0, 25.0, 3),
            TradeTier(1.0, 27.80, 5),
            TradeTier(1.0, 28.0, 5),
        ],
        competing=[
            TradeTier(1.0, 17.0, 17),
            TradeTier(1.0, 13.0, 754),
            TradeTier(1.0, 11.0, 11),
        ],
    )

    fast = build_trade_plan(
        book=book,
        strategy="fast_undercut",
        want_name="Astrid's Creativity",
        have_name="Divine Orb",
        divine_to_exalt=110.0,
        budget=50.0,
        budget_currency="divine",
    )
    assert fast is not None
    assert fast.reversed_orientation is False
    assert fast.recommended_buy_price == pytest.approx(18.0, abs=0.01)
    assert fast.recommended_sell_price == pytest.approx(24.0, abs=0.01)
    assert fast.whole_units == 2
    assert fast.deployed_quote == pytest.approx(36.0, abs=0.01)
    assert fast.reserve_quote == pytest.approx(14.0, abs=0.01)
    assert fast.budget_profit_quote == pytest.approx(12.0, abs=0.01)
    assert fast.verdict == "FLIP"

    patient = build_trade_plan(
        book=book,
        strategy="patient_wall",
        want_name="Astrid's Creativity",
        have_name="Divine Orb",
        divine_to_exalt=110.0,
        budget=50.0,
        budget_currency="divine",
    )
    assert patient is not None
    assert patient.skipped_thin_buy_tier is not None
    assert patient.skipped_thin_buy_tier.stock == 17
    assert patient.buy_tier.stock == 754
    assert patient.recommended_buy_price == pytest.approx(14.0, abs=0.01)
    assert patient.recommended_sell_price == pytest.approx(24.0, abs=0.01)
    assert patient.whole_units == 3
    assert patient.deployed_quote == pytest.approx(42.0, abs=0.01)
    assert patient.reserve_quote == pytest.approx(8.0, abs=0.01)
    assert patient.budget_profit_quote == pytest.approx(30.0, abs=0.01)


def test_falling_knife_marks_avoid_verdict() -> None:
    book = OrderBook(
        available=[TradeTier(1.0, 19.0, 19)],
        competing=[TradeTier(1.0, 14.0, 100)],
    )
    plan = build_trade_plan(
        book=book,
        strategy="fast_undercut",
        want_name="Reaver Catalyst",
        have_name="158 Chaos Orb",
        divine_to_exalt=110.0,
        chaos_to_exalt=21.5,
        budget=50.0,
        budget_currency="divine",
        trend_info={"slope_24h_pct": -14.2, "trend_winrate_pct": 24.0, "hourly_vol_div": 38.0},
    )
    assert plan is not None
    assert plan.quote_name == "Chaos Orb"
    assert plan.verdict == "AVOID"
    assert "Falling knife" in plan.verdict_reason


def test_cross_currency_alt_hop_populated_from_trend_info() -> None:
    book = OrderBook(
        available=[TradeTier(1.0, 25.0, 10)],
        competing=[TradeTier(1.0, 18.0, 20)],
    )
    plan = build_trade_plan(
        book=book,
        strategy="fast_undercut",
        want_name="Astrid's Creativity",
        have_name="Divine Orb",
        divine_to_exalt=110.0,
        budget=50.0,
        budget_currency="divine",
        trend_info={
            "slope_24h_pct": 1.5,
            "trend_winrate_pct": 85.0,
            "hourly_vol_div": 260.0,
            "cheapest_quote": ("Exalted Orb", 2100.0),
            "richest_quote": ("Divine Orb", 2280.0),
            "cross_spread_pct": 8.57,
        },
    )
    assert plan is not None
    assert plan.alt_hop_roi_pct == pytest.approx(8.57, abs=0.01)
    assert plan.alt_hop_text is not None
    assert "Exalted Orb -> Sell in Divine Orb (+8.6%)" in plan.alt_hop_text


def test_step0_auto_converter_and_whole_integer_steps() -> None:
    book = OrderBook(
        available=[TradeTier(1.0, 21.3, 50)],
        competing=[TradeTier(1.0, 17.7, 50)],
    )
    plan = build_trade_plan(
        book=book,
        strategy="fast_undercut",
        want_name="Liquid Despair",
        have_name="Exalted Orb",
        divine_to_exalt=120.0,
        chaos_to_exalt=20.0,
        budget=8.0,
        budget_currency="chaos",
        bridge_info={"rate": 20.0, "source": "Live OCR", "avg_24h": 19.5},
    )
    assert plan is not None
    assert plan.step0_text is not None
    assert "8 Chaos Orb -> Want: 160 Exalted Orb" in plan.step0_text
    assert "Live OCR, 24h avg 1:19.5" in plan.step0_text
    assert plan.whole_units >= 1
    assert plan.deployed_quote == float(int(plan.deployed_quote))
    assert plan.gross_return_quote == float(int(plan.gross_return_quote))
