"""Invariant tests for the single-source-of-truth whole-integer execution solver."""

from hideout_warrior.execution import simulate_route_execution, solve_integer_spread


def _assert_all_steps_strictly_integers(plan) -> None:
    for step in plan.steps:
        assert isinstance(step.have_qty, int) and step.have_qty >= 1
        assert isinstance(step.want_qty, int) and step.want_qty >= 1


def test_ancient_jawbone_1_div_budget_shows_minimum_profitable_bundle() -> None:
    legs = [
        {"have_name": "Divine Orb", "want_name": "Ancient Jawbone", "effective_ratio": 0.7690},
        {"have_name": "Ancient Jawbone", "want_name": "Divine Orb", "effective_ratio": 1.522},
    ]
    plan = simulate_route_execution(
        legs=legs,
        budget_amount=1.0,
        budget_currency="divine",
    )
    assert plan.executable is False
    assert plan.warning is not None
    assert "Minimum profitable bundle" in plan.warning
    _assert_all_steps_strictly_integers(plan)
    # 1 unit @ 1.3004 -> ceil=2 Div, floor(1*1.522)=1 Div (not profitable).
    # 2 units @ 1.3004 -> ceil=3 Div, floor(2*1.522)=3 Div (not profitable).
    # 3 units @ 1.3004 -> ceil=4 Div, floor(3*1.522)=4 Div (not profitable).
    # 4 units @ 1.3004 -> ceil=6 Div, floor(4*1.522)=6 Div (not profitable).
    # 5 units @ 1.3004 -> ceil=7 Div, floor(5*1.522)=7 Div (not profitable).
    # 6 units @ 1.3004 -> ceil=8 Div, floor(6*1.522)=9 Div (PROFITABLE!).
    assert plan.steps[0].have_qty == 8
    assert plan.steps[0].want_qty == 6
    assert plan.steps[1].want_qty == 9


def test_ancient_jawbone_20_div_budget_is_executable_and_profitable() -> None:
    legs = [
        {"have_name": "Divine Orb", "want_name": "Ancient Jawbone", "effective_ratio": 0.7690},
        {"have_name": "Ancient Jawbone", "want_name": "Divine Orb", "effective_ratio": 1.522},
    ]
    plan = simulate_route_execution(
        legs=legs,
        budget_amount=20.0,
        budget_currency="divine",
    )
    assert plan.executable is True
    assert plan.warning is None
    assert plan.deployed_quote_int <= 20
    assert plan.net_profit_quote_int > 0
    _assert_all_steps_strictly_integers(plan)


def test_step0_auto_convert_chaos_to_exalt() -> None:
    legs = [
        {"have_name": "Exalted Orb", "want_name": "Liquid Despair", "effective_ratio": 0.05634},
        {"have_name": "Liquid Despair", "want_name": "Exalted Orb", "effective_ratio": 20.95},
    ]
    plan = simulate_route_execution(
        legs=legs,
        budget_amount=8.0,
        budget_currency="chaos",
        divine_to_exalt=120.0,
        chaos_to_exalt=20.0,
        bridge_info={"rate": 20.0, "source": "Live OCR", "avg_24h": 19.5},
    )
    assert plan.executable is True
    assert plan.steps[0].kind == "convert"
    assert plan.steps[0].have_qty == 8
    assert plan.steps[0].want_qty == 160
    assert plan.net_profit_quote_int > 0
    _assert_all_steps_strictly_integers(plan)


def test_rounding_wiping_out_profit_is_never_marked_executable() -> None:
    solved = solve_integer_spread(1.30, 1.52, max_quote_int=2)
    assert solved["executable"] is False
