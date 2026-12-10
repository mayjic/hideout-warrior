"""Unit tests for bottleneck clamping, bounded DFS arbitrage, persistence, & Trend Winrate."""

import pytest

from hideout_warrior.market.models import BotConfig, MarketPair, MarketSnapshot
from hideout_warrior.market.scanner import MarketScanner, compute_trend_winrate


def _make_pair(
    base_id: str,
    quote_id: str,
    vol_quote: float,
    vwap: float,
    low: float,
    high: float,
    base_name: str = "",
    quote_name: str = "",
) -> MarketPair:
    return MarketPair(
        base_id=base_id,
        quote_id=quote_id,
        base_name=base_name or base_id.title(),
        quote_name=quote_name or quote_id.title(),
        category="currency",
        volume_base=vol_quote / vwap,
        volume_quote=vol_quote,
        vwap_rate=vwap,
        low_rate=low,
        high_rate=high,
        source="hybrid",
    )


def test_bottleneck_clamping_sinks_illiquid_high_pct_trap():
    # Trap: 200% spread, tiny volume (12 Div/hr -> cap 1.2 Div)
    # Liquid: 10% spread, huge volume (1000 Div/hr -> cap 20 Div)
    snap = MarketSnapshot(
        timestamp=1700010800,
        league="Standard",
        source="hybrid",
        divine_to_exalt=100.0,
        chaos_to_exalt=4.0,
        pairs=[
            _make_pair("thin-omen", "divine", 12.0, 1.0, 0.75, 1.35),
            _make_pair("liquid-orb", "divine", 1000.0, 1.0, 0.90, 1.10),
        ],
    )
    cfg = BotConfig(budget_div=20.0, volume_alpha=0.10, min_roi_pct=3.0)
    opps = MarketScanner().find_top_opportunities(snap, [], cfg, mode="spread")
    assert len(opps) == 2
    assert opps[0].path[1] == "Liquid-Orb"
    assert opps[0].deployable_cap_div == pytest.approx(20.0)
    assert opps[1].deployable_cap_div == pytest.approx(1.2)


def test_bounded_dfs_finds_3_step_arb_and_enforces_hurdle():
    # Cycle: Divine -> Exalted (100) -> Omen (1/10 = 0.1) -> Divine (0.115) => 1.15 (+15% ROI)
    snap = MarketSnapshot(
        timestamp=1700010800,
        league="Standard",
        source="hybrid",
        divine_to_exalt=100.0,
        chaos_to_exalt=4.0,
        pairs=[
            _make_pair("divine", "exalted", 50000.0, 100.0, 99.0, 101.0, "Divine Orb", "Exalted Orb"),
            _make_pair("omen", "exalted", 20000.0, 10.0, 10.0, 10.0, "Omen", "Exalted Orb"),
            _make_pair("omen", "divine", 200.0, 0.115, 0.115, 0.115, "Omen", "Divine Orb"),
        ],
        item_prices_exalt={"divine": 100.0, "exalted": 1.0, "omen": 10.0},
    )
    cfg = BotConfig(budget_div=20.0, max_steps=3, hop_hurdle_pct=1.5, min_roi_pct=3.0)
    opps = MarketScanner().find_arb_opportunities(
        snap, [], cfg, start_currency="divine", max_steps=3, pricing_mode="vwap"
    )
    assert len(opps) >= 1
    best = max(opps, key=lambda o: o.roi_pct)
    assert best.roi_pct == pytest.approx(15.0, abs=0.2)
    assert best.path[0] == "Divine Orb"
    assert best.path[-1] == "Divine Orb"
    assert len(best.path) == 4  # 3 hops


def test_persistence_gate_filters_one_hour_fluke_and_closing_spread():
    pair_stable = _make_pair("stable-orb", "divine", 500.0, 1.0, 0.9, 1.1)
    pair_fluke = _make_pair("fluke-orb", "divine", 500.0, 1.0, 0.8, 1.3)
    pair_closing = _make_pair("closing-orb", "divine", 500.0, 1.0, 0.94, 1.06)

    hist = [
        MarketSnapshot(
            timestamp=1700000000 + i * 3600,
            league="Standard",
            source="hybrid",
            divine_to_exalt=100.0,
            chaos_to_exalt=4.0,
            pairs=[
                pair_stable,
                _make_pair("closing-orb", "divine", 500.0, 1.0, 0.85, 1.25),
            ],
        )
        for i in range(3)
    ]
    current = MarketSnapshot(
        timestamp=1700010800,
        league="Standard",
        source="hybrid",
        divine_to_exalt=100.0,
        chaos_to_exalt=4.0,
        pairs=[pair_stable, pair_fluke, pair_closing],
    )
    cfg = BotConfig(min_persistence_hits=3, persistence_window=4, min_roi_pct=3.0)
    opps = MarketScanner().find_top_opportunities(
        current, hist, cfg, mode="spread", strict_alert_gates=True
    )
    names = [o.path[1] for o in opps]
    assert "Stable-Orb" in names
    assert "Fluke-Orb" not in names
    assert "Closing-Orb" not in names


def test_trend_winrate_rewards_steady_cushion_and_penalizes_dump():
    steady = [100.0, 100.5, 101.0, 100.8, 101.2, 101.5, 102.0]
    dumping = [100.0, 95.0, 90.0, 84.0, 78.0, 72.0, 68.0]

    win_steady, slope_up = compute_trend_winrate(steady, spread_pct=8.0, hourly_vol_div=200.0)
    win_dump, slope_down = compute_trend_winrate(dumping, spread_pct=4.0, hourly_vol_div=200.0)

    assert slope_up > 0
    assert slope_down < -20.0
    assert win_steady >= 75.0
    assert win_dump < 55.0


def test_fat_finger_outlier_is_rejected():
    # Single-hour extreme ratio (0.5 to 100.0 with VWAP 15.0) must be rejected
    snap = MarketSnapshot(
        timestamp=1700010800,
        league="Standard",
        source="ggg",
        divine_to_exalt=1200.0,
        chaos_to_exalt=200.0,
        pairs=[
            _make_pair("catalyst", "divine", 407.0, 15.0, 0.5, 100.0),
        ],
    )
    cfg = BotConfig(budget_div=None, min_roi_pct=3.0)
    opps = MarketScanner().find_top_opportunities(snap, [], cfg, mode="spread")
    assert opps == []


def test_signals_surge_drying_and_highlights():
    hist = [
        MarketSnapshot(
            timestamp=1700000000 + i * 3600,
            league="Standard",
            source="hybrid",
            divine_to_exalt=1200.0,
            chaos_to_exalt=200.0,
            pairs=[
                _make_pair("surge-orb", "divine", 100.0, 1.0, 0.9, 1.1, "Surge Orb", "Divine Orb"),
                _make_pair("dry-orb", "divine", 400.0, 1.0, 0.9, 1.1, "Dry Orb", "Divine Orb"),
            ],
            item_prices_exalt={"surge-orb": 1200.0, "dry-orb": 1200.0},
        )
        for i in range(3)
    ]
    current = MarketSnapshot(
        timestamp=1700010800,
        league="Standard",
        source="hybrid",
        divine_to_exalt=1200.0,
        chaos_to_exalt=200.0,
        pairs=[
            _make_pair("surge-orb", "divine", 300.0, 1.0, 0.9, 1.1, "Surge Orb", "Divine Orb"),
            _make_pair("dry-orb", "divine", 100.0, 1.0, 0.9, 1.1, "Dry Orb", "Divine Orb"),
        ],
        item_prices_exalt={"surge-orb": 1200.0, "dry-orb": 1000.0},
    )
    scanner = MarketScanner()
    opps = scanner.find_top_opportunities(current, hist, BotConfig(min_roi_pct=3.0), mode="spread")
    by_name = {o.path[1]: o for o in opps}
    assert "Surge" in by_name["Surge Orb"].signals
    assert "Persist" in by_name["Surge Orb"].signals
    assert "Drying" in by_name["Dry Orb"].signals
    assert "Dump" in by_name["Dry Orb"].signals

    hl = scanner.compute_market_highlights(current, hist)
    assert hl["hottest_liquidity"][0][0].startswith("Surge Orb")
    assert hl["dumping_watch"][0][0] == "Dry Orb"
    assert len(by_name["Surge Orb"].sparkline) == 4


def test_lowest_stock_rejects_one_sided_books_and_differentiates_rois():
    one_sided = MarketPair(
        base_id="troll-gem",
        quote_id="divine",
        base_name="Troll Gem",
        quote_name="Divine Orb",
        category="gems",
        volume_base=25.0,
        volume_quote=25.0,
        vwap_rate=1.0,
        low_rate=0.9,
        high_rate=1.2,
        source="ggg",
        lowest_stock_base=10.0,
        lowest_stock_quote=0.0,  # zero Divine bids during hour -> troll/one-sided
        highest_stock_base=20.0,
        highest_stock_quote=5.0,
    )
    pair_a = MarketPair(
        base_id="orb-a",
        quote_id="divine",
        base_name="Orb A",
        quote_name="Divine Orb",
        category="currency",
        volume_base=200.0,
        volume_quote=200.0,
        vwap_rate=1.0,
        low_rate=0.92,
        high_rate=1.08,
        source="ggg",
        lowest_stock_base=50.0,
        lowest_stock_quote=50.0,
        highest_stock_base=100.0,
        highest_stock_quote=100.0,
    )
    pair_b = MarketPair(
        base_id="orb-b",
        quote_id="divine",
        base_name="Orb B",
        quote_name="Divine Orb",
        category="currency",
        volume_base=200.0,
        volume_quote=200.0,
        vwap_rate=1.0,
        low_rate=0.84,
        high_rate=1.16,
        source="ggg",
        lowest_stock_base=50.0,
        lowest_stock_quote=50.0,
        highest_stock_base=100.0,
        highest_stock_quote=100.0,
    )
    snap = MarketSnapshot(
        timestamp=1700010800,
        league="Standard",
        source="ggg",
        divine_to_exalt=1000.0,
        chaos_to_exalt=100.0,
        pairs=[one_sided, pair_a, pair_b],
    )
    opps = MarketScanner().find_top_opportunities(
        snap, [], BotConfig(min_roi_pct=3.0), mode="spread"
    )
    names = [o.path[1] for o in opps]
    assert "Troll Gem" not in names
    assert "Orb A" in names and "Orb B" in names
    rois = {o.path[1]: o.roi_pct for o in opps}
    assert rois["Orb B"] > rois["Orb A"]
