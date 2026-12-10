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


def _emoji_prefix(name: str, emoji_map: dict[str, str] | None) -> str:
    if not emoji_map:
        return ""
    low = name.strip().lower()
    slug = "-".join(low.split())
    for k in (low, slug):
        if k in emoji_map:
            return f"{emoji_map[k]} "
    return ""


def _format_opp_line(
    idx: int, opp: Opportunity, budget_div: float | None = None
) -> tuple[str, str]:
    path_str = " -> ".join(opp.path)
    tag = "Passive Limit" if opp.pricing_mode == "passive_limit" else "VWAP"
    name = f"{idx}. {path_str} [{tag}]"

    per_div = opp.profit_per_div if opp.profit_per_div > 0 else (opp.roi_pct / 100.0)
    per_ex = opp.profit_per_div_exalt
    safe_cap = opp.max_safe_cap_div if opp.max_safe_cap_div > 0 else opp.deployable_cap_div

    lines = [
        f"• **ROI:** `+{opp.roi_pct:.2f}%`  |  **Per 1 Div:** `+{per_div:.3f} Div` (`+{per_ex:.1f} Ex`)",
        f"• **Max Safe Cap:** `Up to {safe_cap:.1f} Div/hr` (Bottleneck `{opp.bottleneck_vol_div:.0f} Div/hr`)",
        f"• **Persistence:** `{opp.persistence_hits}/{opp.persistence_window} hrs` ({opp.spread_trend})  |  **Winrate:** `{opp.trend_winrate_pct:.0f}%`",
    ]
    if budget_div is not None and budget_div > 0:
        lines.insert(
            1,
            f"• **Est. Profit ({budget_div:g} Div budget, cap `{opp.deployable_cap_div:.1f}`):** `+{opp.est_profit_div:.2f} Div` (`+{opp.est_profit_exalt:.1f} Ex`)",
        )
    if opp.signals:
        lines.append(f"• **Signals:** `{'` `'.join(opp.signals)}`")
    if opp.leg_summaries:
        lines.append(f"• **Legs:** {opp.leg_summaries[0][:140]}")
    if opp.drift_warning:
        lines.append(f"⚠️ *{opp.drift_warning}*")
    return name[:256], "\n".join(lines)[:1024]


def build_live_board_embed(
    highlights: dict[str, Any],
    league: str,
    source: str,
    budget_div: float | None,
    hour_ts: int | None,
    opp_count: int,
    watched_hits: list[tuple[str, Opportunity]] | None = None,
    title_prefix: str = "Hideout Warrior — Live Market Board",
    image_filename: str = "market_board.png",
    footer_text: str = "Use the buttons below for private queries, or verify top picks in Alva with live Alt OCR.",
) -> discord.Embed:
    """Compact gilded wrapper embed pairing with attached market_board.png."""
    ts_str = (
        datetime.fromtimestamp(hour_ts, tz=timezone.utc).strftime("%H:%M UTC")
        if hour_ts
        else "Live"
    )
    budget_lbl = (
        f"`{budget_div:g} Div` budget"
        if budget_div is not None and budget_div > 0
        else "General View (`per 1 Div`)"
    )
    embed = discord.Embed(
        title=f"{title_prefix} ({league})",
        description=(
            f"Source: `{source}` | {budget_lbl} | Updated: `{ts_str}` | "
            f"Qualifying Flips: `{opp_count}`"
        ),
        color=GOLD_COLOR if opp_count > 0 else MUTED_COLOR,
        timestamp=datetime.now(timezone.utc),
    )
    embed.set_image(url=f"attachment://{image_filename}")

    if watched_hits:
        watch_lines = [
            f"• **{label}:** `+{opp.roi_pct:.2f}%` (`+{opp.profit_per_div:.3f} Div/1 Div`) | `{opp.persistence_hits}/{opp.persistence_window} hrs` | Winrate `{opp.trend_winrate_pct:.0f}%`"
            for label, opp in watched_hits[:5]
        ]
        embed.add_field(
            name="Watched Item Alerts",
            value="\n".join(watch_lines)[:1024],
            inline=False,
        )

    embed.set_footer(text=footer_text)
    return embed


def build_top_embed(
    opportunities: list[Opportunity],
    league: str,
    source: str,
    budget_div: float | None = None,
    title_prefix: str = "Top Promising Flips",
) -> discord.Embed:
    """Build Discord embed for /top or /arb results."""
    mode_label = (
        f"Budget: `{budget_div:g} Div`"
        if budget_div is not None and budget_div > 0
        else "General View (per 1 Div)"
    )
    embed = discord.Embed(
        title=f"{title_prefix} — {league}",
        description=f"Source: `{source}` | {mode_label}",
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
        fname, fval = _format_opp_line(idx, opp, budget_div=budget_div)
        embed.add_field(name=fname, value=fval, inline=False)

    embed.set_footer(
        text="Verify live Alt order-book depth in Hideout Warrior before posting."
    )
    return embed


def build_hourly_alert_embed(
    opportunities: list[Opportunity],
    watched_hits: list[tuple[str, Opportunity]],
    league: str,
    hour_ts: int,
    budget_div: float | None = None,
) -> discord.Embed | None:
    """Build hourly alert embed; returns None on quiet hours (no qualifying flips)."""
    if not opportunities and not watched_hits:
        return None

    hour_str = datetime.fromtimestamp(hour_ts, tz=timezone.utc).strftime("%H:%M UTC")
    mode_label = (
        f"Budget: `{budget_div:g} Div`"
        if budget_div is not None and budget_div > 0
        else "General View (per 1 Div)"
    )
    embed = discord.Embed(
        title=f"Hideout Warrior — Hourly Flips ({hour_str})",
        description=f"League: `{league}` | {mode_label} | Validated by Persistence & Winrate",
        color=GOLD_COLOR,
        timestamp=datetime.now(timezone.utc),
    )

    for idx, opp in enumerate(opportunities[:5], start=1):
        fname, fval = _format_opp_line(idx, opp, budget_div=budget_div)
        embed.add_field(name=fname, value=fval, inline=False)

    if watched_hits:
        watch_lines = [
            f"• **{label}:** `+{opp.roi_pct:.2f}%` (`+{opp.profit_per_div:.3f} Div/1 Div`) | `{opp.persistence_hits}/{opp.persistence_window} hrs` | Winrate `{opp.trend_winrate_pct:.0f}%`"
            for label, opp in watched_hits[:5]
        ]
        embed.add_field(
            name="Watched Item Alerts",
            value="\n".join(watch_lines)[:1024],
            inline=False,
        )

    embed.set_footer(
        text="Verify top picks in Alva with live Alt OCR before locking currency."
    )
    return embed


def build_item_embed(
    info: dict[str, Any],
    league: str,
    mode: str = "check",
    emoji_map: dict[str, str] | None = None,
) -> discord.Embed:
    """Build Discord embed for /check or /compare."""
    em = _emoji_prefix(info["name"], emoji_map)
    title = (
        f"{em}Cross-Quote Compare: {info['name']}"
        if mode == "compare"
        else f"{em}Market Check: {info['name']}"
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
            f"• {_emoji_prefix(q_name, emoji_map)}**{q_name}:** `{val:.2f} Ex` (`{val / div_ex:.4f} Div`)"
            for q_name, val in sorted(quote_prices.items(), key=lambda kv: kv[1])
        ]
        if (
            info.get("cheapest_quote")
            and info.get("richest_quote")
            and info["cross_spread_pct"] > 0
        ):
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
    budget_lbl = (
        f"`{cfg.budget_div:g} Div`"
        if cfg.budget_div is not None and cfg.budget_div > 0
        else "`General (per 1 Div)`"
    )
    embed = discord.Embed(
        title="Hideout Warrior — Live Bot Config",
        color=GOLD_COLOR,
        timestamp=datetime.now(timezone.utc),
    )
    embed.add_field(name="League", value=f"`{cfg.league}`", inline=True)
    embed.add_field(name="Budget Mode", value=budget_lbl, inline=True)
    embed.add_field(name="Default Source", value=f"`{cfg.source}`", inline=True)
    embed.add_field(name="Min ROI %", value=f"`{cfg.min_roi_pct:.1f}%`", inline=True)
    embed.add_field(
        name="Persistence Gate",
        value=f"`{cfg.min_persistence_hits}/{cfg.persistence_window} hrs`",
        inline=True,
    )
    embed.add_field(name="Max Arb Hops", value=f"`{cfg.max_steps}`", inline=True)
    embed.add_field(name="Board Rows", value=f"`{cfg.board_rows}`", inline=True)
    embed.add_field(name="Alert Channel", value=ch, inline=True)
    embed.add_field(
        name="Web GUI URL",
        value=f"`{cfg.web_dashboard_url}`" if cfg.web_dashboard_url else "`Not set`",
        inline=True,
    )
    return embed


def build_status_embed(
    cfg: BotConfig,
    latest_hour_ts: int | None,
    stored_hours: int,
    div_ex: float,
    chaos_ex: float,
    emoji_map: dict[str, str] | None = None,
) -> discord.Embed:
    """Build Discord embed for /status."""
    hour_label = (
        datetime.fromtimestamp(latest_hour_ts, tz=timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
        if latest_hour_ts
        else "None stored yet"
    )
    d_em = _emoji_prefix("Divine Orb", emoji_map)
    c_em = _emoji_prefix("Chaos Orb", emoji_map)
    e_em = _emoji_prefix("Exalted Orb", emoji_map)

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
        value=f"{d_em}`1 Div = {div_ex:.2f}` {e_em}Ex  |  {c_em}`1 Chaos = {chaos_ex:.2f}` {e_em}Ex",
        inline=False,
    )
    embed.add_field(
        name="App Emojis Cached",
        value=f"`{len(emoji_map or {})}` items synced",
        inline=True,
    )
    return embed
