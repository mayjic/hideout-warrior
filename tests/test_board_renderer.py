"""Unit tests for the gilded PNG market board renderer and icon sanitizer."""

import io

from PIL import Image

from hideout_warrior.bot.board_renderer import (
    render_market_board_png,
    render_scout_board_png,
)
from hideout_warrior.bot.icons import IconManager, sanitize_emoji_name
from hideout_warrior.market.models import Opportunity


def test_sanitize_emoji_name():
    assert sanitize_emoji_name("Divine Orb") == "poe2_divine_orb"
    assert sanitize_emoji_name("Metadata/Items/Currency/CurrencyModValues") == "poe2_currencymodvalues"
    assert len(sanitize_emoji_name("very-long-currency-name-that-exceeds-discord-limit")) <= 32


def test_render_market_board_png_with_rows_and_empty(tmp_path):
    icons = IconManager(tmp_path / "icons")
    opp = Opportunity(
        kind="spread",
        pricing_mode="passive_limit",
        path=["Exalted Orb", "Greater Chaos Orb", "Exalted Orb"],
        leg_summaries=["Buy Greater Chaos Orb ~70 -> Sell ~76 Exalted Orb (500 Div/hr)"],
        roi_pct=7.14,
        deployable_cap_div=50.0,
        est_profit_div=1.43,
        est_profit_exalt=1716.0,
        bottleneck_vol_div=500.0,
        persistence_hits=4,
        persistence_window=4,
        spread_trend="Stable",
        trend_winrate_pct=86.0,
        drift_warning=None,
        source="hybrid",
        primary_item_key="greater-chaos-orb",
        max_safe_cap_div=50.0,
        profit_per_div=0.0714,
        profit_per_div_exalt=85.7,
        signals=["Surge", "Persist"],
        sparkline=[1.0, 1.02, 1.05, 1.08],
    )
    arb_opp = Opportunity(
        kind="arb",
        pricing_mode="vwap",
        path=[
            "Divine Orb",
            "Exalted Orb",
            "Omen of Sinistral Erasure",
            "Divine Orb",
        ],
        leg_summaries=["3-hop cycle via Exalted Orb and Omen of Sinistral Erasure"],
        roi_pct=4.85,
        deployable_cap_div=30.0,
        est_profit_div=0.97,
        est_profit_exalt=1164.0,
        bottleneck_vol_div=300.0,
        persistence_hits=3,
        persistence_window=4,
        spread_trend="Widening",
        trend_winrate_pct=78.0,
        drift_warning=None,
        source="ggg",
        primary_item_key="omen-of-sinistral-erasure",
        max_safe_cap_div=30.0,
        profit_per_div=0.0485,
        profit_per_div_exalt=58.2,
        signals=["Persist"],
        sparkline=[1.01, 1.03, 1.04, 1.05],
    )
    highlights = {
        "divine_to_exalt": 1200.0,
        "chaos_to_exalt": 200.0,
        "div_ex_series": [1150.0, 1180.0, 1200.0, 1220.0],
        "hottest_liquidity": [("Divine Orb/Exalted Orb", 5000.0)],
        "dumping_watch": [("Volatile Omen", -12.4)],
    }

    png_bytes = render_market_board_png(
        opportunities=[opp],
        highlights=highlights,
        league="Standard",
        source="ggg",
        budget_div=None,
        icon_manager=icons,
        hour_ts=1734001200,
        max_rows=10,
        vwap_opportunities=[arb_opp],
    )
    assert png_bytes.startswith(b"\x89PNG")
    assert len(png_bytes) > 5000
    img = Image.open(io.BytesIO(png_bytes))
    assert img.width == 820
    assert img.height > 300

    scout_bytes = render_scout_board_png(
        opportunities=[arb_opp],
        highlights=highlights,
        league="Standard",
        budget_div=None,
        icon_manager=icons,
        hour_ts=1734001200,
        max_rows=6,
    )
    assert scout_bytes.startswith(b"\x89PNG")
    assert len(scout_bytes) > 5000
    scout_img = Image.open(io.BytesIO(scout_bytes))
    assert scout_img.width == 820
    assert scout_img.height > 250

    empty_png = render_market_board_png(
        opportunities=[],
        highlights=highlights,
        league="Standard",
        source="ggg",
        budget_div=20.0,
        icon_manager=icons,
        hour_ts=1734001200,
        vwap_opportunities=[],
    )
    assert empty_png.startswith(b"\x89PNG")
    empty_img = Image.open(io.BytesIO(empty_png))
    assert empty_img.width == 820
