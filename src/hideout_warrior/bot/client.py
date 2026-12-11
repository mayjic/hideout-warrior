"""Discord bot client with live-edited board, icon sync, and :02 hourly poller."""

from __future__ import annotations

import asyncio
import io
import logging
import time
from datetime import datetime, timezone
from typing import Literal

import discord
from discord import app_commands
from discord.ext import tasks

from hideout_warrior.bot.board_renderer import (
    render_market_board_png,
    render_scout_board_png,
)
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

    async def _edit_or_send_board(
        self,
        channel: discord.abc.Messageable,
        config_field: str,
        existing_msg_id: int | None,
        embed: discord.Embed,
        png_bytes: bytes,
        filename: str,
        view: discord.ui.View | None,
        allow_post: bool,
    ) -> discord.Message | None:
        file = discord.File(io.BytesIO(png_bytes), filename=filename)
        if existing_msg_id and hasattr(channel, "fetch_message"):
            try:
                existing_msg = await channel.fetch_message(existing_msg_id)
                if view is not None:
                    await existing_msg.edit(embed=embed, attachments=[file], view=view)
                else:
                    await existing_msg.edit(embed=embed, attachments=[file], view=None)
                return existing_msg
            except (discord.NotFound, discord.HTTPException):
                file = discord.File(io.BytesIO(png_bytes), filename=filename)

        if not allow_post:
            return None

        sent = (
            await channel.send(embed=embed, file=file, view=view)
            if view is not None
            else await channel.send(embed=embed, file=file)
        )
        self.store.update_config(**{config_field: int(sent.id)})
        return sent

    async def update_live_boards(
        self,
        channel: discord.abc.Messageable,
        ggg_snap: MarketSnapshot,
        scout_snap: MarketSnapshot | None,
        prior: list[MarketSnapshot],
        cfg: BotConfig,
        strict_gates: bool = True,
    ) -> tuple[discord.Message | None, discord.Message | None]:
        """Update Board 1 (GGG Official Limit & VWAP) & Board 2 (poe2scout Pulse & Fact-Checker)."""
        now_ts = int(time.time())
        raw_books = self.store.get_live_order_books(
            cfg.league, include_quarantined=True
        )
        active_claims = self.store.get_active_claims(now_ts=now_ts)
        color_map = self.store.get_profile_color_map()
        claims_map = {
            c.opportunity_id: {
                "claimed_by": c.claimed_by,
                "color": color_map.get(c.claimed_by.lower(), "#f4d78b"),
            }
            for c in active_claims
        }

        ggg_spread_opps = self.scanner.find_top_opportunities(
            snapshot=ggg_snap,
            history_snapshots=prior,
            cfg=cfg,
            mode="spread",
            strict_alert_gates=strict_gates,
            limit=cfg.board_rows,
            live_books=raw_books,
            now_ts=now_ts,
        )
        ggg_vwap_opps = self.scanner.find_top_opportunities(
            snapshot=ggg_snap,
            history_snapshots=prior,
            cfg=cfg,
            mode="vwap",
            strict_alert_gates=strict_gates,
            limit=4,
            live_books=raw_books,
            now_ts=now_ts,
        )
        highlights = self.scanner.compute_market_highlights(ggg_snap, prior)

        # Evaluate guild watchlist items against GGG snapshot
        guild_id = getattr(getattr(channel, "guild", None), "id", 0)
        watched_hits: list[tuple[str, object]] = []
        if guild_id:
            watchlist = self.store.list_watchlist(guild_id)
            if watchlist:
                all_opps = self.scanner.find_top_opportunities(
                    snapshot=ggg_snap,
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

        # Board 1: GGG Official Safe Limit Flips & VWAP Cycles
        ggg_png = await asyncio.to_thread(
            render_market_board_png,
            ggg_spread_opps,
            highlights,
            cfg.league,
            ggg_snap.source,
            cfg.budget_div,
            self.icon_manager,
            ggg_snap.timestamp,
            cfg.board_rows,
            vwap_opportunities=ggg_vwap_opps,
            live_books=raw_books,
            claims=claims_map,
        )
        ggg_embed = build_live_board_embed(
            highlights=highlights,
            league=cfg.league,
            source=ggg_snap.source,
            budget_div=cfg.budget_div,
            hour_ts=ggg_snap.timestamp,
            opp_count=len(ggg_spread_opps) + len(ggg_vwap_opps),
            watched_hits=watched_hits,  # type: ignore[arg-type]
            title_prefix="Board 1 — GGG Official (Limit & VWAP)",
            image_filename="ggg_board.png",
            footer_text="Hourly GGG digest (two-sided Limit flips & VWAP cycles). Verify live Alt depth before posting.",
        )
        allow_ggg = (not strict_gates) or bool(
            ggg_spread_opps or ggg_vwap_opps or watched_hits
        )
        msg1 = await self._edit_or_send_board(
            channel=channel,
            config_field="dashboard_message_id",
            existing_msg_id=cfg.dashboard_message_id,
            embed=ggg_embed,
            png_bytes=ggg_png,
            filename="ggg_board.png",
            view=None,
            allow_post=allow_ggg,
        )

        # Board 2: poe2scout Intra-Hour VWAP Cycles & Market Pulse + persistent buttons
        scout_opps = []
        scout_ts = ggg_snap.timestamp
        if scout_snap is not None and scout_snap.pairs:
            scout_ts = scout_snap.timestamp
            scout_opps = self.scanner.find_top_opportunities(
                snapshot=scout_snap,
                history_snapshots=prior,
                cfg=cfg,
                mode="vwap",
                strict_alert_gates=False,
                limit=min(6, cfg.board_rows),
                live_books=raw_books,
                now_ts=now_ts,
            )
            scout_hl = dict(highlights)
            scout_hl["divine_to_exalt"] = round(scout_snap.divine_to_exalt, 1)
            scout_hl["chaos_to_exalt"] = round(scout_snap.chaos_to_exalt, 1)
        else:
            scout_hl = highlights

        stale_wanted = self.scanner.compute_stale_wanted_legs(
            ggg_spread_opps + ggg_vwap_opps + scout_opps, limit=4
        )
        scout_png = await asyncio.to_thread(
            render_scout_board_png,
            scout_opps,
            scout_hl,
            cfg.league,
            cfg.budget_div,
            self.icon_manager,
            scout_ts,
            min(6, cfg.board_rows),
            live_books=raw_books,
            stale_wanted_legs=stale_wanted,
            claims=claims_map,
        )
        scout_embed = build_live_board_embed(
            highlights=scout_hl,
            league=cfg.league,
            source="poe2scout",
            budget_div=cfg.budget_div,
            hour_ts=scout_ts,
            opp_count=len(scout_opps),
            title_prefix="Board 2 — poe2scout Pulse & Live Fact-Checker",
            image_filename="scout_board.png",
        )
        view = LiveBoardView(self, web_url=self._effective_web_url(cfg))
        msg2 = await self._edit_or_send_board(
            channel=channel,
            config_field="scout_board_message_id",
            existing_msg_id=cfg.scout_board_message_id,
            embed=scout_embed,
            png_bytes=scout_png,
            filename="scout_board.png",
            view=view,
            allow_post=True,
        )
        return msg1, msg2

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
                limit=cfg.board_rows,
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
                cfg.board_rows,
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

        @self.tree.command(name="board", description="Post or refresh both live-edited boards (GGG & poe2scout) in the alert channel")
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

            ggg_snap = await asyncio.to_thread(
                self.provider.get_snapshot, "ggg", cfg.league
            )
            if ggg_snap.pairs:
                self.store.save_snapshot(ggg_snap)
            scout_snap = await asyncio.to_thread(
                self.provider._safe_scout_snapshot, cfg.league
            )
            history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
            prior = [h for h in history if h.timestamp < ggg_snap.timestamp]
            msg1, msg2 = await self.update_live_boards(
                channel, ggg_snap, scout_snap, prior, cfg, strict_gates=False
            )
            if msg1 or msg2:
                await interaction.followup.send(
                    f"Live boards updated in <#{cfg.alert_channel_id}>.", ephemeral=True
                )
            else:
                await interaction.followup.send(
                    "Could not post live boards.", ephemeral=True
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
            rows="Rows shown on the live PNG board (5 to 15)",
            channel="Channel for the live-edited market boards",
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
            rows: app_commands.Range[int, 5, 15] | None = None,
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
            if rows is not None:
                updates["board_rows"] = int(rows)
            if channel is not None:
                updates["alert_channel_id"] = int(channel.id)
                updates["dashboard_message_id"] = None
                updates["scout_board_message_id"] = None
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
            ggg_snap = await asyncio.to_thread(
                self.provider.get_snapshot, "ggg", cfg.league, target_hour
            )
        except Exception as exc:
            log.warning("Hourly poll failed for %s: %s", target_hour, exc)
            return

        if not ggg_snap.pairs:
            return

        self.store.save_snapshot(ggg_snap)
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

        scout_snap = await asyncio.to_thread(
            self.provider._safe_scout_snapshot, cfg.league
        )
        history = self.store.get_recent_snapshots(cfg.league, limit_hours=72)
        prior = [h for h in history if h.timestamp < ggg_snap.timestamp]
        await self.update_live_boards(
            channel, ggg_snap, scout_snap, prior, cfg, strict_gates=True
        )

    @hourly_poller.before_loop
    async def _before_poller(self) -> None:
        await self.wait_until_ready()
