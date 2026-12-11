"""Unit tests for Discord bot embeds (including quiet-hour suppression)."""

from hideout_warrior.bot.embeds import (
    build_config_embed,
    build_hourly_alert_embed,
    build_item_embed,
    build_status_embed,
    build_top_embed,
)
from hideout_warrior.market.models import BotConfig, Opportunity


def test_quiet_hour_returns_none():
    embed = build_hourly_alert_embed([], [], "Standard", 1700010800, 20.0)
    assert embed is None


def test_embeds_render_cleanly():
    opp = Opportunity(
        kind="spread",
        pricing_mode="passive_limit",
        path=["Exalted Orb", "Greater Chaos Orb", "Exalted Orb"],
        leg_summaries=["Buy Greater Chaos Orb ~7 -> Sell ~7.5 Exalted Orb (500 Div/hr)"],
        roi_pct=7.14,
        deployable_cap_div=20.0,
        est_profit_div=1.43,
        est_profit_exalt=157.0,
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
        profit_per_div_exalt=7.85,
    )

    top_emb = build_top_embed([opp], "Standard", "hybrid", None)
    assert len(top_emb.fields) == 1
    assert "General View" in (top_emb.description or "")
    assert "Per 1 Div" in (top_emb.fields[0].value or "")

    top_budget_emb = build_top_embed([opp], "Standard", "hybrid", 20.0)
    assert "20 Div budget" in (top_budget_emb.fields[0].value or "")

    alert_emb = build_hourly_alert_embed(
        [opp], [("Greater Chaos Orb", opp)], "Standard", 1700010800, None
    )
    assert alert_emb is not None
    assert len(alert_emb.fields) == 2

    item_emb = build_item_embed(
        {
            "name": "Greater Chaos Orb",
            "category": "currency",
            "source": "hybrid",
            "divine_to_exalt": 110.0,
            "chaos_to_exalt": 4.0,
            "exalt_value": 7.5,
            "quote_prices_exalt": {"Exalted Orb": 7.5, "Divine Orb": 7.8},
            "cheapest_quote": ("Exalted Orb", 7.5),
            "richest_quote": ("Divine Orb", 7.8),
            "cross_spread_pct": 4.0,
            "best_spread_roi_pct": 7.14,
            "hourly_vol_div": 500.0,
            "slope_24h_pct": 1.8,
            "trend_winrate_pct": 86.0,
            "drift_pct": 4.2,
        },
        league="Standard",
        mode="compare",
    )
    assert "Compare" in (item_emb.title or "")

    cfg_emb = build_config_embed(BotConfig(alert_channel_id=987654321))
    assert len(cfg_emb.fields) >= 6

    st_emb = build_status_embed(BotConfig(), 1700010800, 6, 110.0, 4.0)
    assert len(st_emb.fields) >= 5
