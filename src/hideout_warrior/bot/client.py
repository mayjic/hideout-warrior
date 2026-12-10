"""Discord bot client with slash commands and :02-past-the-hour poller."""

from __future__ import annotations

import asyncio
import logging
from datetime import datetime, timezone
from typing import Literal

import discord
from discord import app_commands
from discord.ext import tasks

from hideout_warrior.bot.embeds import (
    build_config_embed,
    build_hourly_alert_embed,
    build_item_embed,
    build_status_embed,
    build_top_embed,
)
from hideout_warrior.market.ggg_provider import current_completed_hour_ts
from hideout_warrior.market.hybrid_provider import HybridProvider
from hideout_warrior.market.scanner import MarketScanner
from hideout_warrior.market.store import MarketStore

log = logging.getLogger("hideout_warrior.bot")

SourceChoice = Literal["hybrid", "ggg", "poe2scout"]
ModeChoice = Literal["both", "spread", "vwap"]


class HideoutWarriorBot(discord.Client):
    """Always-on PoE 2 Currency Exchange Discord bot and hourly alert scheduler."""

    def __init__(
        self,
        store: MarketStore | None = None,
        provider: HybridProvider | None = None,
        scanner: MarketScanner | None = None,
        guild_id: int | None = None,
    ) -> None:
        intents = discord.Intents.default()
        super().__init__(intents=intents)
        self.tree = app_commands.CommandTree(self)
        self.store = store or MarketStore()
        self.provider = provider or HybridProvider()
        self.scanner = scanner or MarketScanner()
        self.guild_id = guild_id
        self._register_commands()

    async def setup_hook(self) -> None:
        if self.guild_id:
            guild = discord.Object(id=self.guild_id)
            self.tree.copy_global_to(guild=guild)
            await self.tree.sync(guild=guild)
        else:
            await self.tree.sync()
        if not self.hourly_poller.is_running():
            self.hourly_poller.start()

    async def on_ready(self) -> None:
        log.info("Logged in as %s (id=%s)", self.user, getattr(self.user, "id", "?"))

    def backfill_history(self, hours: int = 6) -> int:
        """Backfill recent GGG hourly blocks on startup if SQLite lacks history."""
        cfg = self.store.get_config()
        existing = self.store.get_recent_snapshots(cfg.league, limit_hours=hours)
        if len(existing) >= cfg.persistence_window:
            return len(existing)

        try:
            name_map = self.provider.scout.build_name_map(cfg.league)
        except Exception:
            name_map = {}

        snaps = self.provider.ggg.fetch_recent_hours(
            league=cfg.league, hours=hours, name_map=name_map
        )
        for snap in snaps:
            self.store.save_snapshot(snap)
        return len(snaps)

    def _register_commands(self) -> None:
        @self.tree.command(name="top", description="Show top promising Currency Exchange flips")
        @app_commands.describe(
            source="Data source (hybrid, ggg, or poe2scout)",
            mode="Pricing mode (both, spread, or vwap)",
            steps="Max arbitrage hops (2 to 5)",
            budget="Override budget in Divines",
        )
        async def cmd_top(
            interaction: discord.Interaction,
            source: SourceChoice | None = None,
            mode: ModeChoice = "both",
            steps: app_commands.Range[int, 2, 5] | None = None,
            budget: app_commands.Range[float, 0.1, 100000.0] | None = None,
        ) -> None:
            await interaction.response.defer(thinking=True)
            cfg = self.store.get_config()
            eff_source = source or cfg.source
            eff_budget = budget if budget is not None else cfg.budget_div
            snap = await asyncio.to_thread(
                self.provider.get_snapshot, eff_source, cfg.league
            )
            if eff_source in ("hybrid", "ggg"):
                self.store.save_snapshot(snap)
            history = self.store.get_recent_snapshots(
                cfg.league, limit_hours=72
            )
            opps = self.scanner.find_top_opportunities(
                snapshot=snap,
                history_snapshots=[h for h in history if h.timestamp < snap.timestamp],
                cfg=cfg,
                mode=mode,
                max_steps=steps,
                budget_div=eff_budget,
                strict_alert_gates=False,
                limit=8,
            )
            embed = build_top_embed(opps, cfg.league, eff_source, eff_budget)
            await interaction.followup.send(embed=embed)

        @self.tree.command(name="check", description="Inspect an item's rates, trend, and Winrate %")
        @app_commands.describe(item="Currency or item name", source="Data source")
        async def cmd_check(
            interaction: discord.Interaction,
            item: str,
            source: SourceChoice | None = None,
        ) -> None:
            await interaction.response.defer(thinking=True)
            cfg = self.store.get_config()
            eff_source = source or cfg.source
            snap = await asyncio.to_thread(
                self.provider.get_snapshot, eff_source, cfg.league
            )
            history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
            info = self.scanner.inspect_item(snap, history, item, cfg)
            if not info:
                await interaction.followup.send(f"Could not find `{item}` in `{eff_source}`.")
                return
            await interaction.followup.send(embed=build_item_embed(info, cfg.league, mode="check"))

        @self.tree.command(name="compare", description="Compare an item across Exalt, Chaos, and Divine quotes")
        @app_commands.describe(item="Currency or item name", source="Data source")
        async def cmd_compare(
            interaction: discord.Interaction,
            item: str,
            source: SourceChoice | None = None,
        ) -> None:
            await interaction.response.defer(thinking=True)
            cfg = self.store.get_config()
            eff_source = source or cfg.source
            snap = await asyncio.to_thread(
                self.provider.get_snapshot, eff_source, cfg.league
            )
            history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
            info = self.scanner.inspect_item(snap, history, item, cfg)
            if not info:
                await interaction.followup.send(f"Could not find `{item}` in `{eff_source}`.")
                return
            await interaction.followup.send(embed=build_item_embed(info, cfg.league, mode="compare"))

        @self.tree.command(name="arb", description="Find multi-hop arbitrage cycles starting from a currency")
        @app_commands.describe(
            currency="Starting currency (e.g. divine, exalt, chaos)",
            steps="Max hops (2 to 5)",
            budget="Budget in Divines",
            source="Data source",
        )
        async def cmd_arb(
            interaction: discord.Interaction,
            currency: str = "divine",
            steps: app_commands.Range[int, 2, 5] | None = None,
            budget: app_commands.Range[float, 0.1, 100000.0] | None = None,
            source: SourceChoice | None = None,
        ) -> None:
            await interaction.response.defer(thinking=True)
            cfg = self.store.get_config()
            eff_source = source or cfg.source
            eff_budget = budget if budget is not None else cfg.budget_div
            snap = await asyncio.to_thread(
                self.provider.get_snapshot, eff_source, cfg.league
            )
            history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
            opps = self.scanner.find_arb_opportunities(
                snapshot=snap,
                history_snapshots=[h for h in history if h.timestamp < snap.timestamp],
                cfg=cfg,
                start_currency=currency,
                max_steps=steps,
                pricing_mode="vwap",
                budget_div=eff_budget,
            )
            opps.sort(key=lambda o: o.est_profit_div, reverse=True)
            embed = build_top_embed(
                opps[:8],
                cfg.league,
                eff_source,
                eff_budget,
                title_prefix=f"Arbitrage Paths ({currency.title()})",
            )
            await interaction.followup.send(embed=embed)

        @self.tree.command(name="watch", description="Subscribe to hourly alerts for a specific currency/item")
        @app_commands.describe(item="Item name or slug", min_roi="Minimum ROI % to alert")
        async def cmd_watch(
            interaction: discord.Interaction,
            item: str,
            min_roi: app_commands.Range[float, 0.1, 200.0] = 3.0,
        ) -> None:
            if not interaction.guild_id:
                await interaction.response.send_message("Run inside a server channel.", ephemeral=True)
                return
            w = self.store.add_watch(
                guild_id=interaction.guild_id,
                item_key=item.strip().lower().replace(" ", "-"),
                display_name=item.strip().title(),
                min_roi_pct=float(min_roi),
            )
            await interaction.response.send_message(
                f"Watching **{w.display_name}** (min ROI `+{w.min_roi_pct:.1f}%`)."
            )

        @self.tree.command(name="unwatch", description="Remove an item from your hourly watchlist")
        @app_commands.describe(item="Item name or slug")
        async def cmd_unwatch(interaction: discord.Interaction, item: str) -> None:
            if not interaction.guild_id:
                await interaction.response.send_message("Run inside a server channel.", ephemeral=True)
                return
            removed = self.store.remove_watch(interaction.guild_id, item)
            msg = f"Removed **{item}** from watchlist." if removed else f"`{item}` was not on the watchlist."
            await interaction.response.send_message(msg)

        @self.tree.command(name="config", description="View or update live bot settings (no restart required)")
        @app_commands.describe(
            budget="Default bankroll in Divines",
            league="PoE 2 league name",
            source="Default data source",
            min_roi="Minimum ROI % for alerts",
            min_persistence="Minimum profitable hours required (out of 4)",
            max_steps="Default max arbitrage hops (2 to 5)",
            channel="Channel for hourly alerts",
        )
        async def cmd_config(
            interaction: discord.Interaction,
            budget: app_commands.Range[float, 0.1, 100000.0] | None = None,
            league: str | None = None,
            source: SourceChoice | None = None,
            min_roi: app_commands.Range[float, 0.1, 200.0] | None = None,
            min_persistence: app_commands.Range[int, 1, 4] | None = None,
            max_steps: app_commands.Range[int, 2, 5] | None = None,
            channel: discord.TextChannel | None = None,
        ) -> None:
            updates = {}
            if budget is not None:
                updates["budget_div"] = float(budget)
            if league is not None and league.strip():
                updates["league"] = league.strip()
            if source is not None:
                updates["source"] = source
            if min_roi is not None:
                updates["min_roi_pct"] = float(min_roi)
            if min_persistence is not None:
                updates["min_persistence_hits"] = int(min_persistence)
            if max_steps is not None:
                updates["max_steps"] = int(max_steps)
            if channel is not None:
                updates["alert_channel_id"] = int(channel.id)

            cfg = self.store.update_config(**updates) if updates else self.store.get_config()
            await interaction.response.send_message(embed=build_config_embed(cfg))

        @self.tree.command(name="status", description="Show latest GGG digest timestamp and live anchor rates")
        async def cmd_status(interaction: discord.Interaction) -> None:
            await interaction.response.defer(thinking=True)
            cfg = self.store.get_config()
            history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
            latest_ts = history[-1].timestamp if history else None
            div_ex = history[-1].divine_to_exalt if history else 100.0
            chaos_ex = history[-1].chaos_to_exalt if history else 4.0
            embed = build_status_embed(cfg, latest_ts, len(history), div_ex, chaos_ex)
            await interaction.followup.send(embed=embed)

    @tasks.loop(seconds=60)
    async def hourly_poller(self) -> None:
        """Poll GGG CDN at :02 past each UTC hour and alert only if flips qualify."""
        now_utc = datetime.now(timezone.utc)
        if now_utc.minute < 2:
            return

        target_hour = current_completed_hour_ts(now_utc.timestamp())
        cfg = self.store.get_config()
        if target_hour <= cfg.last_alerted_hour_ts:
            return

        try:
            snap = await asyncio.to_thread(
                self.provider.get_snapshot, cfg.source, cfg.league, target_hour
            )
        except Exception as exc:
            log.warning("Hourly poll failed for %s: %s", target_hour, exc)
            return

        if not snap.pairs:
            return

        self.store.save_snapshot(snap)
        self.store.prune_old_hours(keep_days=14)
        self.store.update_config(last_alerted_hour_ts=target_hour)

        if not cfg.alert_channel_id:
            return

        channel = self.get_channel(cfg.alert_channel_id)
        if channel is None:
            try:
                channel = await self.fetch_channel(cfg.alert_channel_id)
            except Exception:
                return

        history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
        prior = [h for h in history if h.timestamp < snap.timestamp]
        opps = self.scanner.find_top_opportunities(
            snapshot=snap,
            history_snapshots=prior,
            cfg=cfg,
            mode="both",
            strict_alert_gates=True,
            limit=5,
        )

        # Evaluate guild watchlist items
        guild_id = getattr(getattr(channel, "guild", None), "id", 0)
        watched_hits: list[tuple[str, object]] = []
        if guild_id:
            watchlist = self.store.list_watchlist(guild_id)
            if watchlist:
                all_opps = self.scanner.find_top_opportunities(
                    snapshot=snap,
                    history_snapshots=prior,
                    cfg=cfg,
                    mode="both",
                    strict_alert_gates=True,
                    limit=50,
                )
                for w in watchlist:
                    for opp in all_opps:
                        if opp.roi_pct >= w.min_roi_pct and (
                            w.item_key in opp.primary_item_key
                            or any(w.display_name.lower() in p.lower() for p in opp.path)
                        ):
                            watched_hits.append((w.display_name, opp))
                            break

        embed = build_hourly_alert_embed(
            opportunities=opps,
            watched_hits=watched_hits,  # type: ignore[arg-type]
            league=cfg.league,
            hour_ts=snap.timestamp,
            budget_div=cfg.budget_div,
        )
        # Quiet hour: stay silent when embed is None
        if embed is not None:
            await channel.send(embed=embed)

    @hourly_poller.before_loop
    async def _before_poller(self) -> None:
        await self.wait_until_ready()
