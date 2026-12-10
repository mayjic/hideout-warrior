"""Persistent Discord buttons and ephemeral query modals for read-only #flip-alerts."""

from __future__ import annotations

import asyncio
import io
from typing import TYPE_CHECKING

import discord

from hideout_warrior.bot.board_renderer import render_market_board_png
from hideout_warrior.bot.embeds import build_item_embed, build_live_board_embed

if TYPE_CHECKING:
    from hideout_warrior.bot.client import HideoutWarriorBot


class BudgetCalcModal(discord.ui.Modal, title="Personal Budget Calculator"):
    """Modal prompting for budget, mode, and source -> ephemeral PNG reply."""

    budget_input = discord.ui.TextInput(
        label="Budget in Divines (blank = General 1 Div)",
        placeholder="e.g. 25",
        required=False,
        max_length=16,
    )
    mode_input = discord.ui.TextInput(
        label="Mode (both, spread, or vwap)",
        default="both",
        required=False,
        max_length=12,
    )
    source_input = discord.ui.TextInput(
        label="Source (hybrid, ggg, or poe2scout)",
        default="hybrid",
        required=False,
        max_length=16,
    )

    def __init__(self, bot: "HideoutWarriorBot") -> None:
        super().__init__()
        self.bot = bot

    async def on_submit(self, interaction: discord.Interaction) -> None:
        await interaction.response.defer(ephemeral=True, thinking=True)
        cfg = self.bot.store.get_config()

        raw_b = self.budget_input.value.strip()
        try:
            budget = float(raw_b) if raw_b else None
            if budget is not None and budget <= 0:
                budget = None
        except ValueError:
            budget = None

        mode = self.mode_input.value.strip().lower()
        if mode not in ("both", "spread", "vwap"):
            mode = "both"

        source = self.source_input.value.strip().lower()
        if source not in ("hybrid", "ggg", "poe2scout"):
            source = cfg.source

        snap = await asyncio.to_thread(
            self.bot.provider.get_snapshot, source, cfg.league
        )
        history = self.bot.store.get_recent_snapshots(cfg.league, limit_hours=72)
        prior = [h for h in history if h.timestamp < snap.timestamp]
        opps = self.bot.scanner.find_top_opportunities(
            snapshot=snap,
            history_snapshots=prior,
            cfg=cfg,
            mode=mode,
            budget_div=budget,
            strict_alert_gates=False,
            limit=8,
        )
        highlights = self.bot.scanner.compute_market_highlights(snap, prior)
        png = await asyncio.to_thread(
            render_market_board_png,
            opps,
            highlights,
            cfg.league,
            source,
            budget,
            self.bot.icon_manager,
            snap.timestamp,
        )
        embed = build_live_board_embed(
            highlights=highlights,
            league=cfg.league,
            source=source,
            budget_div=budget,
            hour_ts=snap.timestamp,
            opp_count=len(opps),
        )
        file = discord.File(io.BytesIO(png), filename="market_board.png")
        await interaction.followup.send(embed=embed, file=file, ephemeral=True)


class CheckItemModal(discord.ui.Modal, title="Check Item Prices & Winrate"):
    """Modal prompting for an item name -> ephemeral item breakdown embed."""

    item_input = discord.ui.TextInput(
        label="Currency or Item Name",
        placeholder="e.g. Omen of Amelioration, Chaos Orb",
        required=True,
        max_length=80,
    )
    source_input = discord.ui.TextInput(
        label="Source (hybrid, ggg, or poe2scout)",
        default="hybrid",
        required=False,
        max_length=16,
    )

    def __init__(self, bot: "HideoutWarriorBot") -> None:
        super().__init__()
        self.bot = bot

    async def on_submit(self, interaction: discord.Interaction) -> None:
        await interaction.response.defer(ephemeral=True, thinking=True)
        cfg = self.bot.store.get_config()
        source = self.source_input.value.strip().lower()
        if source not in ("hybrid", "ggg", "poe2scout"):
            source = cfg.source

        snap = await asyncio.to_thread(
            self.bot.provider.get_snapshot, source, cfg.league
        )
        history = self.bot.store.get_recent_snapshots(cfg.league, limit_hours=72)
        info = self.bot.scanner.inspect_item(
            snap, history, self.item_input.value.strip(), cfg
        )
        if not info:
            await interaction.followup.send(
                f"Could not find `{self.item_input.value.strip()}` in `{source}`.",
                ephemeral=True,
            )
            return

        emoji_map = self.bot.store.get_emoji_map()
        embed = build_item_embed(info, cfg.league, mode="check", emoji_map=emoji_map)
        await interaction.followup.send(embed=embed, ephemeral=True)


class ArbFinderModal(discord.ui.Modal, title="Multi-Hop Arbitrage Finder"):
    """Modal prompting for start currency, hops, & budget -> ephemeral PNG reply."""

    currency_input = discord.ui.TextInput(
        label="Starting Currency",
        default="divine",
        required=True,
        max_length=40,
    )
    steps_input = discord.ui.TextInput(
        label="Max Hops (2 to 5)",
        default="3",
        required=False,
        max_length=4,
    )
    budget_input = discord.ui.TextInput(
        label="Budget in Divines (blank = General 1 Div)",
        placeholder="e.g. 20",
        required=False,
        max_length=16,
    )

    def __init__(self, bot: "HideoutWarriorBot") -> None:
        super().__init__()
        self.bot = bot

    async def on_submit(self, interaction: discord.Interaction) -> None:
        await interaction.response.defer(ephemeral=True, thinking=True)
        cfg = self.bot.store.get_config()
        try:
            steps = max(2, min(5, int(self.steps_input.value.strip() or "3")))
        except ValueError:
            steps = cfg.max_steps

        raw_b = self.budget_input.value.strip()
        try:
            budget = float(raw_b) if raw_b else None
            if budget is not None and budget <= 0:
                budget = None
        except ValueError:
            budget = None

        snap = await asyncio.to_thread(
            self.bot.provider.get_snapshot, cfg.source, cfg.league
        )
        history = self.bot.store.get_recent_snapshots(cfg.league, limit_hours=72)
        prior = [h for h in history if h.timestamp < snap.timestamp]
        opps = self.bot.scanner.find_arb_opportunities(
            snapshot=snap,
            history_snapshots=prior,
            cfg=cfg,
            start_currency=self.currency_input.value.strip() or "divine",
            max_steps=steps,
            pricing_mode="vwap",
            budget_div=budget,
        )
        opps.sort(key=lambda o: o.est_profit_div, reverse=True)
        highlights = self.bot.scanner.compute_market_highlights(snap, prior)
        png = await asyncio.to_thread(
            render_market_board_png,
            opps[:8],
            highlights,
            cfg.league,
            cfg.source,
            budget,
            self.bot.icon_manager,
            snap.timestamp,
        )
        embed = build_live_board_embed(
            highlights=highlights,
            league=cfg.league,
            source=cfg.source,
            budget_div=budget,
            hour_ts=snap.timestamp,
            opp_count=len(opps[:8]),
            title_prefix=f"Arbitrage ({self.currency_input.value.strip().title()})",
        )
        file = discord.File(io.BytesIO(png), filename="market_board.png")
        await interaction.followup.send(embed=embed, file=file, ephemeral=True)


class LiveBoardView(discord.ui.View):
    """Persistent action bar attached to the live-edited #flip-alerts board."""

    def __init__(
        self, bot: "HideoutWarriorBot", web_url: str | None = None
    ) -> None:
        super().__init__(timeout=None)
        self.bot = bot
        if web_url and web_url.strip().startswith(("http://", "https://")):
            self.add_item(
                discord.ui.Button(
                    label="Open Market Desk",
                    style=discord.ButtonStyle.link,
                    url=web_url.strip(),
                    emoji="🌐",
                )
            )

    @discord.ui.button(
        label="Budget Calc",
        style=discord.ButtonStyle.primary,
        custom_id="hw:budget_calc",
        emoji="💰",
    )
    async def budget_calc_btn(
        self, interaction: discord.Interaction, button: discord.ui.Button
    ) -> None:
        await interaction.response.send_modal(BudgetCalcModal(self.bot))

    @discord.ui.button(
        label="Check Item",
        style=discord.ButtonStyle.secondary,
        custom_id="hw:check_item",
        emoji="🔍",
    )
    async def check_item_btn(
        self, interaction: discord.Interaction, button: discord.ui.Button
    ) -> None:
        await interaction.response.send_modal(CheckItemModal(self.bot))

    @discord.ui.button(
        label="Arb Finder",
        style=discord.ButtonStyle.secondary,
        custom_id="hw:arb_finder",
        emoji="🔄",
    )
    async def arb_finder_btn(
        self, interaction: discord.Interaction, button: discord.ui.Button
    ) -> None:
        await interaction.response.send_modal(ArbFinderModal(self.bot))
