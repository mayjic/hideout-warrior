"""CLI entrypoint for the Hideout Warrior Discord bot service."""

from __future__ import annotations

import argparse
import logging
import os
import sys

from dotenv import load_dotenv

from hideout_warrior import __version__


def _run_self_test() -> int:
    """Headless smoke test for bot, providers, SQLite store, scanner, and embeds."""
    import tempfile
    from pathlib import Path

    from hideout_warrior.bot.embeds import build_hourly_alert_embed, build_top_embed
    from hideout_warrior.market.models import BotConfig, MarketPair, MarketSnapshot
    from hideout_warrior.market.scanner import MarketScanner
    from hideout_warrior.market.store import MarketStore

    with tempfile.TemporaryDirectory() as tmp:
        store = MarketStore(Path(tmp) / "test.db")
        cfg = store.update_config(budget_div=25.0)
        snap = MarketSnapshot(
            timestamp=1700000000,
            league="Standard",
            source="hybrid",
            divine_to_exalt=110.0,
            chaos_to_exalt=4.0,
            pairs=[
                MarketPair(
                    base_id="greater-chaos",
                    quote_id="exalted",
                    base_name="Greater Chaos Orb",
                    quote_name="Exalted Orb",
                    category="currency",
                    volume_base=1000.0,
                    volume_quote=7500.0,
                    vwap_rate=7.5,
                    low_rate=7.0,
                    high_rate=8.0,
                    source="hybrid",
                )
            ],
            item_prices_exalt={"greater-chaos": 7.5},
        )
        store.save_snapshot(snap)
        opps = MarketScanner().find_top_opportunities(snap, [], cfg)
        assert opps, "Expected at least one opportunity in self-test"
        _ = build_top_embed(opps, "Standard", "hybrid", cfg.budget_div)
        assert build_hourly_alert_embed([], [], "Standard", 1700000000, 25.0) is None

    print(f"Hideout Warrior Bot v{__version__} self-test OK")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="hideout-warrior-bot")
    parser.add_argument(
        "--self-test", action="store_true", help="Run headless bot/scanner self-test and exit"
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

    from hideout_warrior.bot.client import HideoutWarriorBot

    bot = HideoutWarriorBot(guild_id=guild_id)
    logging.getLogger("hideout_warrior.bot").info(
        "Backfilling recent completed GGG hourly digests..."
    )
    loaded = bot.backfill_history(hours=6)
    logging.getLogger("hideout_warrior.bot").info(
        "Startup backfill ready (%d hours available).", loaded
    )
    bot.run(token, log_handler=None)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
