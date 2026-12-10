"""CLI entrypoint running both the Discord bot and local Tailscale Web GUI."""

from __future__ import annotations

import argparse
import asyncio
import logging
import os
import sys

from dotenv import load_dotenv

from hideout_warrior import __version__


def _run_self_test() -> int:
    """Headless smoke test for bot, store, scanner, PNG board, embeds, and FastAPI."""
    import tempfile
    from pathlib import Path

    from hideout_warrior.bot.board_renderer import render_market_board_png
    from hideout_warrior.bot.embeds import build_hourly_alert_embed, build_live_board_embed
    from hideout_warrior.bot.icons import IconManager
    from hideout_warrior.market.models import MarketPair, MarketSnapshot
    from hideout_warrior.market.scanner import MarketScanner
    from hideout_warrior.market.store import MarketStore
    from hideout_warrior.web.server import create_web_app

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        store = MarketStore(tmp_path / "test.db")
        cfg = store.update_config(budget_div=None)
        snap = MarketSnapshot(
            timestamp=1700000000,
            league="Standard",
            source="hybrid",
            divine_to_exalt=1200.0,
            chaos_to_exalt=200.0,
            pairs=[
                MarketPair(
                    base_id="greater-chaos",
                    quote_id="exalted",
                    base_name="Greater Chaos Orb",
                    quote_name="Exalted Orb",
                    category="currency",
                    volume_base=1000.0,
                    volume_quote=75000.0,
                    vwap_rate=75.0,
                    low_rate=70.0,
                    high_rate=80.0,
                    source="hybrid",
                )
            ],
            item_prices_exalt={"greater-chaos": 75.0},
        )
        store.save_snapshot(snap)
        scanner = MarketScanner()
        opps = scanner.find_top_opportunities(snap, [], cfg)
        assert opps, "Expected at least one opportunity in self-test"
        highlights = scanner.compute_market_highlights(snap, [])

        icons = IconManager(tmp_path / "icons")
        png = render_market_board_png(opps, highlights, "Standard", "hybrid", None, icons, snap.timestamp)
        assert png.startswith(b"\x89PNG"), "Board renderer did not output PNG"

        _ = build_live_board_embed(highlights, "Standard", "hybrid", None, snap.timestamp, len(opps))
        assert build_hourly_alert_embed([], [], "Standard", 1700000000, None) is None

        app = create_web_app(store=store, provider=None, scanner=scanner, icon_manager=icons)
        route_paths = {getattr(r, "path", "") for r in app.routes}
        assert "/" in route_paths and "/api/board" in route_paths

    print(f"Hideout Warrior Bot + Web GUI v{__version__} self-test OK")
    return 0


async def _run_services(
    token: str,
    guild_id: int | None,
    web_host: str,
    web_port: int,
    web_url: str | None,
    sync_emojis: bool,
) -> None:
    import uvicorn

    from hideout_warrior.bot.client import HideoutWarriorBot
    from hideout_warrior.web.server import create_web_app

    bot = HideoutWarriorBot(
        guild_id=guild_id,
        web_dashboard_url=web_url,
        sync_emojis_on_init=sync_emojis,
    )
    log = logging.getLogger("hideout_warrior.bot")
    log.info("Backfilling recent completed GGG hourly digests...")
    loaded = await asyncio.to_thread(bot.backfill_history, 6)
    log.info("Startup backfill ready (%d hours available).", loaded)

    web_app = create_web_app(
        store=bot.store,
        provider=bot.provider,
        scanner=bot.scanner,
        icon_manager=bot.icon_manager,
    )
    uv_config = uvicorn.Config(
        web_app,
        host=web_host,
        port=web_port,
        log_level="warning",
    )
    server = uvicorn.Server(uv_config)
    log.info("Starting local Web GUI on http://%s:%d", web_host, web_port)

    async with bot:
        await asyncio.gather(
            bot.start(token),
            server.serve(),
        )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="hideout-warrior-bot")
    parser.add_argument(
        "--self-test", action="store_true", help="Run headless bot/web self-test and exit"
    )
    args = parser.parse_args(argv)

    if args.self_test:
        return _run_self_test()

    logging.basicConfig(
        level=logging.INFO,
        format="%(asctime)s [%(levelname)s] %(name)s: %(message)s",
    )
    load_dotenv()

    token = os.getenv("DISCORD_BOT_TOKEN", "").strip()
    if not token:
        print(
            "ERROR: DISCORD_BOT_TOKEN is not set. Add it to your .env file.",
            file=sys.stderr,
        )
        return 1

    raw_guild = os.getenv("DISCORD_GUILD_ID", "").strip()
    guild_id = int(raw_guild) if raw_guild.isdigit() else None
    web_host = os.getenv("WEB_HOST", "0.0.0.0").strip() or "0.0.0.0"
    try:
        web_port = int(os.getenv("WEB_PORT", "8080").strip() or "8080")
    except ValueError:
        web_port = 8080
    web_url = os.getenv("WEB_DASHBOARD_URL", "").strip() or None
    sync_emojis = os.getenv("SYNC_APP_EMOJIS", "true").strip().lower() in ("1", "true", "yes")

    asyncio.run(
        _run_services(
            token=token,
            guild_id=guild_id,
            web_host=web_host,
            web_port=web_port,
            web_url=web_url,
            sync_emojis=sync_emojis,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
