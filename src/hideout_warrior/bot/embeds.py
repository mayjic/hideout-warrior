"""Gilded-gold Discord embed formatters for Hideout Warrior bot responses."""

from __future__ import annotations

from datetime import datetime, timezone
from typing import Any

import discord

from hideout_warrior.market.models import BotConfig, Opportunity

GOLD_COLOR = 0xC8A96E
PROFIT_COLOR = 0x4ADE80
WARN_COLOR = 0xFBBF24
MUTED_COLOR = 0x8A6D3B


def _format_opp_line(idx: int, opp: Opportunity) -> tuple[str, str]:
    path_str = " -> ".join(opp.path)
    tag = "Passive Limit" if opp.pricing_mode == "passive_limit" else "VWAP"
    name = f"{idx}. {path_str} [{tag}]"

    lines = [
        f"• **Est. Profit:** `+{opp.est_profit_div:.2f} Div` (`+{opp.est_profit_exalt:.1f} Ex`)  |  **ROI:** `+{opp.roi_pct:.2f}%`",
        f"• **Cap:** `{opp.deployable_cap_div:.1f} Div` (Bottleneck `{opp.bottleneck_vol_div:.0f} Div/hr`)",
        f"• **Persistence:** `{opp.persistence_hits}/{opp.persistence_window} hrs` ({opp.spread_trend})  |  **Winrate:** `{opp.trend_winrate_pct:.0f}%`",
    ]
    if opp.leg_summaries:
        lines.append(f"• **Legs:** {opp.leg_summaries[0][:140]}")
    if opp.drift_warning:
        lines.append(f"⚠️ *{opp.drift_warning}*")
    return name[:256], "\n".join(lines)[:1024]


def build_top_embed(
    opportunities: list[Opportunity],
    league: str,
    source: str,
    budget_div: float,
    title_prefix: str = "Top Promising Flips",
) -> discord.Embed:
    """Build Discord embed for /top or /arb results."""
    embed = discord.Embed(
        title=f"{title_prefix} — {league}",
        description=f"Source: `{source}` | Budget: `{budget_div:g} Div`",
        color=PROFIT_COLOR if opportunities else MUTED_COLOR,
        timestamp=datetime.now(timezone.utc),
    )
    if not opportunities:
        embed.add_field(
            name="No Qualifying Opportunities",
            value="No flips met the minimum ROI and liquidity filters right now.",
            inline=False,
        )
        return embed

    for idx, opp in enumerate(opportunities[:8], start=1):
        fname, fval = _format_opp_line(idx, opp)
        embed.add_field(name=fname, value=fval, inline=False)

    embed.set_footer(text="Verify live Alt order-book depth in Hideout Warrior before posting.")
    return embed


def build_hourly_alert_embed(
    opportunities: list[Opportunity],
    watched_hits: list[tuple[str, Opportunity]],
    league: str,
    hour_ts: int,
    budget_div: float,
) -> discord.Embed | None:
    """Build hourly alert embed; returns None on quiet hours (no qualifying flips)."""
    if not opportunities and not watched_hits:
        return None

    hour_str = datetime.fromtimestamp(hour_ts, tz=timezone.utc).strftime("%H:%M UTC")
    embed = discord.Embed(
        title=f"Hideout Warrior — Hourly Flips ({hour_str})",
        description=f"League: `{league}` | Budget: `{budget_div:g} Div` | Validated by Persistence & Winrate",
        color=GOLD_COLOR,
        timestamp=datetime.now(timezone.utc),
    )

    for idx, opp in enumerate(opportunities[:5], start=1):
        fname, fval = _format_opp_line(idx, opp)
        embed.add_field(name=fname, value=fval, inline=False)

    if watched_hits:
        watch_lines = [
            f"• **{label}:** `+{opp.est_profit_div:.2f} Div` (`+{opp.roi_pct:.2f}%`) | `{opp.persistence_hits}/{opp.persistence_window} hrs` | Winrate `{opp.trend_winrate_pct:.0f}%`"
            for label, opp in watched_hits[:5]
        ]
        embed.add_field(
            name="Watched Item Alerts",
            value="\n".join(watch_lines)[:1024],
            inline=False,
        )

    embed.set_footer(text="Verify top picks in Alva with live Alt OCR before locking currency.")
    return embed


def build_item_embed(info: dict[str, Any], league: str, mode: str = "check") -> discord.Embed:
    """Build Discord embed for /check or /compare."""
    title = (
        f"Cross-Quote Compare: {info['name']}"
        if mode == "compare"
        else f"Market Check: {info['name']}"
    )
    div_ex = info["divine_to_exalt"] or 100.0
    ex_val = info["exalt_value"]
    div_val = ex_val / div_ex if div_ex > 0 else 0.0

    embed = discord.Embed(
        title=title,
        description=f"League: `{league}` | Category: `{info['category']}` | Source: `{info['source']}`",
        color=GOLD_COLOR,
        timestamp=datetime.now(timezone.utc),
    )
    embed.add_field(
        name="Anchor Valuation",
        value=f"`{ex_val:.2f} Ex` (`{div_val:.4f} Div`)",
        inline=True,
    )
    embed.add_field(
        name="Hourly Volume & Spread",
        value=f"`{info['hourly_vol_div']:.1f} Div/hr` | Best Spread `+{info['best_spread_roi_pct']:.2f}%`",
        inline=True,
    )
    embed.add_field(
        name="Trend & Winrate",
        value=f"24h Trend `{info['slope_24h_pct']:+.2f}%` | **Winrate `{info['trend_winrate_pct']:.0f}%`**",
        inline=True,
    )

    quote_prices: dict[str, float] = info.get("quote_prices_exalt", {})
    if quote_prices:
        lines = [
            f"• **{q_name}:** `{val:.2f} Ex` (`{val / div_ex:.4f} Div`)"
            for q_name, val in sorted(quote_prices.items(), key=lambda kv: kv[1])
        ]
        if info.get("cheapest_quote") and info.get("richest_quote") and info["cross_spread_pct"] > 0:
            cheap_name, _ = info["cheapest_quote"]
            rich_name, _ = info["richest_quote"]
            lines.append(
                f"**Best Buy:** `{cheap_name}` -> **Best Sell:** `{rich_name}` (`+{info['cross_spread_pct']:.2f}%` cross-quote)"
            )
        embed.add_field(
            name="Implied Price by Quote Currency",
            value="\n".join(lines)[:1024],
            inline=False,
        )

    if info.get("drift_pct") is not None and abs(info["drift_pct"]) >= 3.0:
        embed.add_field(
            name="Intra-Hour Drift Warning",
            value=f"⚠️ `poe2scout` moved `{info['drift_pct']:+.1f}%` since the last GGG hour.",
            inline=False,
        )
    return embed


def build_config_embed(cfg: BotConfig) -> discord.Embed:
    """Build Discord embed displaying active live bot settings."""
    ch = f"<#{cfg.alert_channel_id}>" if cfg.alert_channel_id else "`Not set`"
    embed = discord.Embed(
        title="Hideout Warrior — Live Bot Config",
        color=GOLD_COLOR,
        timestamp=datetime.now(timezone.utc),
    )
    embed.add_field(name="League", value=f"`{cfg.league}`", inline=True)
    embed.add_field(name="Budget", value=f"`{cfg.budget_div:g} Div`", inline=True)
    embed.add_field(name="Default Source", value=f"`{cfg.source}`", inline=True)
    embed.add_field(name="Min ROI %", value=f"`{cfg.min_roi_pct:.1f}%`", inline=True)
    embed.add_field(
        name="Persistence Gate",
        value=f"`{cfg.min_persistence_hits}/{cfg.persistence_window} hrs`",
        inline=True,
    )
    embed.add_field(name="Max Arb Hops", value=f"`{cfg.max_steps}`", inline=True)
    embed.add_field(name="Alert Channel", value=ch, inline=False)
    return embed


def build_status_embed(
    cfg: BotConfig,
    latest_hour_ts: int | None,
    stored_hours: int,
    div_ex: float,
    chaos_ex: float,
) -> discord.Embed:
    """Build Discord embed for /status."""
    hour_label = (
        datetime.fromtimestamp(latest_hour_ts, tz=timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
        if latest_hour_ts
        else "None stored yet"
    )
    embed = discord.Embed(
        title="Hideout Warrior — Service Status",
        color=GOLD_COLOR,
        timestamp=datetime.now(timezone.utc),
    )
    embed.add_field(name="Latest GGG Digest", value=f"`{hour_label}`", inline=True)
    embed.add_field(name="Stored History", value=f"`{stored_hours} hours`", inline=True)
    embed.add_field(name="Active Source", value=f"`{cfg.source}`", inline=True)
    embed.add_field(
        name="Anchor Rates",
        value=f"`1 Div = {div_ex:.2f} Ex`  |  `1 Chaos = {chaos_ex:.2f} Ex`",
        inline=False,
    )
    return embed
