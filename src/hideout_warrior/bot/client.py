"""Discord bot client with live-edited board, icon sync, and :02 hourly poller."""

from __future__ import annotations

import asyncio
import io
import logging
from datetime import datetime, timezone
from typing import Literal

import discord
from discord import app_commands
from discord.ext import tasks

from hideout_warrior.bot.board_renderer import render_market_board_png
from hideout_warrior.bot.embeds import (
    build_config_embed,
    build_item_embed,
    build_live_board_embed,
    build_status_embed,
)
from hideout_warrior.bot.icons import IconManager
from hideout_warrior.bot.views import LiveBoardView
from hideout_warrior.market.ggg_provider import current_completed_hour_ts
from hideout_warrior.market.hybrid_provider import HybridProvider
from hideout_warrior.market.models import BotConfig, MarketSnapshot
from hideout_warrior.market.scanner import MarketScanner
from hideout_warrior.market.store import MarketStore

log = logging.getLogger("hideout_warrior.bot")

SourceChoice = Literal["hybrid", "ggg", "poe2scout"]
ModeChoice = Literal["both", "spread", "vwap"]


class HideoutWarriorBot(discord.Client):
    """Always-on PoE 2 Currency Exchange Discord bot and live market board."""

    def __init__(
        self,
        store: MarketStore | None = None,
        provider: HybridProvider | None = None,
        scanner: MarketScanner | None = None,
        icon_manager: IconManager | None = None,
        guild_id: int | None = None,
        web_dashboard_url: str | None = None,
        sync_emojis_on_init: bool = True,
    ) -> None:
        intents = discord.Intents.default()
        super().__init__(intents=intents)
        self.tree = app_commands.CommandTree(self)
        self.store = store or MarketStore()
        self.provider = provider or HybridProvider()
        self.scanner = scanner or MarketScanner()
        self.icon_manager = icon_manager or IconManager()
        self.guild_id = guild_id
        self.web_dashboard_url = web_dashboard_url
        self.sync_emojis_on_init = sync_emojis_on_init
        self._startup_sync_started = False
        self._register_commands()

    def _effective_web_url(self, cfg: BotConfig) -> str | None:
        return cfg.web_dashboard_url or self.web_dashboard_url

    async def setup_hook(self) -> None:
        # Register persistent button handlers across restarts
        self.add_view(LiveBoardView(self, web_url=None))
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
        if not self._startup_sync_started:
            self._startup_sync_started = True
            asyncio.create_task(self._startup_icon_and_emoji_sync())

    async def _startup_icon_and_emoji_sync(self) -> None:
        """Cache PoE 2 currency PNG icons and optionally sync Discord App Emojis."""
        try:
            cfg = self.store.get_config()
            icon_map = await asyncio.to_thread(
                self.provider.scout.build_icon_map, cfg.league
            )
            if not icon_map:
                return
            await asyncio.to_thread(self.icon_manager.prefetch_icons, icon_map, 60)
            if self.sync_emojis_on_init:
                count = await self.icon_manager.sync_application_emojis(
                    self, self.store, icon_map, max_count=40
                )
                log.info("Startup icon/emoji sync ready (%d app emojis).", count)
        except Exception as exc:
            log.warning("Startup icon/emoji sync skipped: %s", exc)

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

    async def update_live_board(
        self,
        channel: discord.abc.Messageable,
        snap: MarketSnapshot,
        prior: list[MarketSnapshot],
        cfg: BotConfig,
        strict_gates: bool = True,
    ) -> discord.Message | None:
        """Render the gilded PNG board and edit the single dashboard message in place."""
        opps = self.scanner.find_top_opportunities(
            snapshot=snap,
            history_snapshots=prior,
            cfg=cfg,
            mode="both",
            strict_alert_gates=strict_gates,
            limit=8,
        )
        highlights = self.scanner.compute_market_highlights(snap, prior)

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
                    strict_alert_gates=strict_gates,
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

        png_bytes = await asyncio.to_thread(
            render_market_board_png,
            opps,
            highlights,
            cfg.league,
            snap.source,
            cfg.budget_div,
            self.icon_manager,
            snap.timestamp,
        )
        embed = build_live_board_embed(
            highlights=highlights,
            league=cfg.league,
            source=snap.source,
            budget_div=cfg.budget_div,
            hour_ts=snap.timestamp,
            opp_count=len(opps),
            watched_hits=watched_hits,  # type: ignore[arg-type]
        )
        view = LiveBoardView(self, web_url=self._effective_web_url(cfg))
        file = discord.File(io.BytesIO(png_bytes), filename="market_board.png")

        # Try editing existing dashboard message ID first
        if cfg.dashboard_message_id and hasattr(channel, "fetch_message"):
            try:
                existing_msg = await channel.fetch_message(cfg.dashboard_message_id)
                await existing_msg.edit(
                    embed=embed, attachments=[file], view=view
                )
                return existing_msg
            except (discord.NotFound, discord.HTTPException):
                file = discord.File(io.BytesIO(png_bytes), filename="market_board.png")

        # Quiet hour on first run (no message posted yet): stay silent
        if strict_gates and not opps and not watched_hits:
            return None

        sent = await channel.send(embed=embed, file=file, view=view)
        self.store.update_config(dashboard_message_id=int(sent.id))
        return sent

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
            history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
            prior = [h for h in history if h.timestamp < snap.timestamp]
            opps = self.scanner.find_top_opportunities(
                snapshot=snap,
                history_snapshots=prior,
                cfg=cfg,
                mode=mode,
                max_steps=steps,
                budget_div=eff_budget,
                strict_alert_gates=False,
                limit=8,
            )
            highlights = self.scanner.compute_market_highlights(snap, prior)
            png = await asyncio.to_thread(
                render_market_board_png,
                opps,
                highlights,
                cfg.league,
                eff_source,
                eff_budget,
                self.icon_manager,
                snap.timestamp,
            )
            embed = build_live_board_embed(
                highlights=highlights,
                league=cfg.league,
                source=eff_source,
                budget_div=eff_budget,
                hour_ts=snap.timestamp,
                opp_count=len(opps),
                title_prefix="Top Promising Flips",
            )
            file = discord.File(io.BytesIO(png), filename="market_board.png")
            await interaction.followup.send(embed=embed, file=file)

        @self.tree.command(name="board", description="Post or refresh the live-edited board in the alert channel")
        async def cmd_board(interaction: discord.Interaction) -> None:
            await interaction.response.defer(ephemeral=True, thinking=True)
            cfg = self.store.get_config()
            if not cfg.alert_channel_id:
                await interaction.followup.send(
                    "Set an alert channel first with `/config channel:#flip-alerts`.",
                    ephemeral=True,
                )
                return

            channel = self.get_channel(cfg.alert_channel_id)
            if channel is None:
                channel = await self.fetch_channel(cfg.alert_channel_id)

            snap = await asyncio.to_thread(
                self.provider.get_snapshot, cfg.source, cfg.league
            )
            if cfg.source in ("hybrid", "ggg"):
                self.store.save_snapshot(snap)
            history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
            prior = [h for h in history if h.timestamp < snap.timestamp]
            msg = await self.update_live_board(
                channel, snap, prior, cfg, strict_gates=False
            )
            if msg:
                await interaction.followup.send(
                    f"Live board updated in <#{cfg.alert_channel_id}>.", ephemeral=True
                )
            else:
                await interaction.followup.send(
                    "Could not post live board.", ephemeral=True
                )

        @self.tree.command(name="sync_emojis", description="Download PoE 2 icons and sync Discord Application Emojis")
        async def cmd_sync_emojis(interaction: discord.Interaction) -> None:
            await interaction.response.defer(ephemeral=True, thinking=True)
            cfg = self.store.get_config()
            icon_map = await asyncio.to_thread(
                self.provider.scout.build_icon_map, cfg.league
            )
            count = await self.icon_manager.sync_application_emojis(
                self, self.store, icon_map, max_count=40
            )
            await interaction.followup.send(
                f"Synced `{count}` PoE 2 currency Application Emojis.", ephemeral=True
            )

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
            emoji_map = self.store.get_emoji_map()
            await interaction.followup.send(
                embed=build_item_embed(info, cfg.league, mode="check", emoji_map=emoji_map)
            )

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
            emoji_map = self.store.get_emoji_map()
            await interaction.followup.send(
                embed=build_item_embed(info, cfg.league, mode="compare", emoji_map=emoji_map)
            )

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
            prior = [h for h in history if h.timestamp < snap.timestamp]
            opps = self.scanner.find_arb_opportunities(
                snapshot=snap,
                history_snapshots=prior,
                cfg=cfg,
                start_currency=currency,
                max_steps=steps,
                pricing_mode="vwap",
                budget_div=eff_budget,
            )
            opps.sort(key=lambda o: o.est_profit_div, reverse=True)
            highlights = self.scanner.compute_market_highlights(snap, prior)
            png = await asyncio.to_thread(
                render_market_board_png,
                opps[:8],
                highlights,
                cfg.league,
                eff_source,
                eff_budget,
                self.icon_manager,
                snap.timestamp,
            )
            embed = build_live_board_embed(
                highlights=highlights,
                league=cfg.league,
                source=eff_source,
                budget_div=eff_budget,
                hour_ts=snap.timestamp,
                opp_count=len(opps[:8]),
                title_prefix=f"Arbitrage Paths ({currency.title()})",
            )
            file = discord.File(io.BytesIO(png), filename="market_board.png")
            await interaction.followup.send(embed=embed, file=file)

        @self.tree.command(name="watch", description="Subscribe to alerts for a specific currency/item")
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

        @self.tree.command(name="unwatch", description="Remove an item from your watchlist")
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
            budget="Default bankroll in Divines (0 = General per-1-Div mode)",
            league="PoE 2 league name",
            source="Default data source",
            min_roi="Minimum ROI % for alerts",
            min_persistence="Minimum profitable hours required (out of 4)",
            max_steps="Default max arbitrage hops (2 to 5)",
            channel="Channel for the live-edited market board",
            web_url="Optional Tailscale Web GUI URL (e.g. http://100.x.y.z:8080)",
        )
        async def cmd_config(
            interaction: discord.Interaction,
            budget: app_commands.Range[float, 0.0, 100000.0] | None = None,
            league: str | None = None,
            source: SourceChoice | None = None,
            min_roi: app_commands.Range[float, 0.1, 200.0] | None = None,
            min_persistence: app_commands.Range[int, 1, 4] | None = None,
            max_steps: app_commands.Range[int, 2, 5] | None = None,
            channel: discord.TextChannel | None = None,
            web_url: str | None = None,
        ) -> None:
            updates = {}
            if budget is not None:
                updates["budget_div"] = float(budget) if budget > 0 else None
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
                updates["dashboard_message_id"] = None
            if web_url is not None:
                cleaned_url = web_url.strip()
                updates["web_dashboard_url"] = cleaned_url if cleaned_url else None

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
            emoji_map = self.store.get_emoji_map()
            embed = build_status_embed(
                cfg, latest_ts, len(history), div_ex, chaos_ex, emoji_map=emoji_map
            )
            await interaction.followup.send(embed=embed)

    @tasks.loop(seconds=60)
    async def hourly_poller(self) -> None:
        """Poll GGG CDN at :02 past each UTC hour and edit the live board in place."""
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
        await self.update_live_board(
            channel, snap, prior, cfg, strict_gates=True
        )

    @hourly_poller.before_loop
    async def _before_poller(self) -> None:
        await self.wait_until_ready()
