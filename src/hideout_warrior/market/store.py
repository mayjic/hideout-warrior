"""SQLite persistence for multi-hour market snapshots, live config, and watchlists."""

from __future__ import annotations

import json
import sqlite3
import time
from contextlib import contextmanager
from dataclasses import asdict
from pathlib import Path
from typing import Iterator

from hideout_warrior.market.models import (
    BotConfig,
    MarketPair,
    MarketSnapshot,
    WatchItem,
)


class MarketStore:
    """Thread-safe lightweight SQLite store at data/market.db."""

    def __init__(self, db_path: Path | str = Path("data/market.db")) -> None:
        self.db_path = Path(db_path)
        self.db_path.parent.mkdir(parents=True, exist_ok=True)
        self._init_schema()

    @contextmanager
    def _connect(self) -> Iterator[sqlite3.Connection]:
        conn = sqlite3.connect(str(self.db_path), timeout=15.0)
        conn.row_factory = sqlite3.Row
        try:
            with conn:
                yield conn
        finally:
            conn.close()

    def _init_schema(self) -> None:
        with self._connect() as conn:
            conn.executescript(
                """
                CREATE TABLE IF NOT EXISTS hourly_meta (
                    hour_ts INTEGER NOT NULL,
                    league TEXT NOT NULL,
                    source TEXT NOT NULL,
                    div_to_exalt REAL NOT NULL,
                    chaos_to_exalt REAL NOT NULL,
                    item_prices_json TEXT NOT NULL DEFAULT '{}',
                    PRIMARY KEY (hour_ts, league, source)
                );

                CREATE TABLE IF NOT EXISTS hourly_pairs (
                    hour_ts INTEGER NOT NULL,
                    league TEXT NOT NULL,
                    source TEXT NOT NULL,
                    base_id TEXT NOT NULL,
                    quote_id TEXT NOT NULL,
                    base_name TEXT NOT NULL,
                    quote_name TEXT NOT NULL,
                    category TEXT NOT NULL,
                    volume_base REAL NOT NULL,
                    volume_quote REAL NOT NULL,
                    vwap_rate REAL NOT NULL,
                    low_rate REAL NOT NULL,
                    high_rate REAL NOT NULL,
                    drift_pct REAL,
                    lowest_stock_base REAL NOT NULL DEFAULT 0.0,
                    lowest_stock_quote REAL NOT NULL DEFAULT 0.0,
                    highest_stock_base REAL NOT NULL DEFAULT 0.0,
                    highest_stock_quote REAL NOT NULL DEFAULT 0.0,
                    PRIMARY KEY (hour_ts, league, source, base_id, quote_id)
                );

                CREATE INDEX IF NOT EXISTS idx_pairs_league_ts
                    ON hourly_pairs (league, hour_ts);

                CREATE TABLE IF NOT EXISTS bot_config (
                    key TEXT PRIMARY KEY,
                    value_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS watchlist (
                    guild_id INTEGER NOT NULL,
                    item_key TEXT NOT NULL,
                    display_name TEXT NOT NULL,
                    min_roi_pct REAL NOT NULL DEFAULT 3.0,
                    PRIMARY KEY (guild_id, item_key)
                );

                CREATE TABLE IF NOT EXISTS app_emojis (
                    item_key TEXT PRIMARY KEY,
                    emoji_markup TEXT NOT NULL,
                    emoji_name TEXT NOT NULL
                );
                """
            )
            existing_cols = {
                row["name"]
                for row in conn.execute("PRAGMA table_info(hourly_pairs)").fetchall()
            }
            for col in (
                "lowest_stock_base",
                "lowest_stock_quote",
                "highest_stock_base",
                "highest_stock_quote",
            ):
                if col not in existing_cols:
                    conn.execute(
                        f"ALTER TABLE hourly_pairs ADD COLUMN {col} REAL NOT NULL DEFAULT 0.0"
                    )

    def save_snapshot(self, snapshot: MarketSnapshot) -> None:
        """Persist a MarketSnapshot (idempotent per hour_ts, league, source)."""
        league_key = snapshot.league.strip()
        with self._connect() as conn:
            conn.execute(
                """
                INSERT OR REPLACE INTO hourly_meta
                (hour_ts, league, source, div_to_exalt, chaos_to_exalt, item_prices_json)
                VALUES (?, ?, ?, ?, ?, ?)
                """,
                (
                    int(snapshot.timestamp),
                    league_key,
                    snapshot.source,
                    float(snapshot.divine_to_exalt),
                    float(snapshot.chaos_to_exalt),
                    json.dumps(snapshot.item_prices_exalt),
                ),
            )
            conn.executemany(
                """
                INSERT OR REPLACE INTO hourly_pairs
                (hour_ts, league, source, base_id, quote_id, base_name, quote_name,
                 category, volume_base, volume_quote, vwap_rate, low_rate, high_rate, drift_pct,
                 lowest_stock_base, lowest_stock_quote, highest_stock_base, highest_stock_quote)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                [
                    (
                        int(snapshot.timestamp),
                        league_key,
                        snapshot.source,
                        p.base_id,
                        p.quote_id,
                        p.base_name,
                        p.quote_name,
                        p.category,
                        float(p.volume_base),
                        float(p.volume_quote),
                        float(p.vwap_rate),
                        float(p.low_rate),
                        float(p.high_rate),
                        p.drift_pct,
                        float(p.lowest_stock_base),
                        float(p.lowest_stock_quote),
                        float(p.highest_stock_base),
                        float(p.highest_stock_quote),
                    )
                    for p in snapshot.pairs
                ],
            )

    def get_recent_snapshots(
        self,
        league: str,
        limit_hours: int = 72,
        source: str | None = None,
    ) -> list[MarketSnapshot]:
        """Return chronological (oldest -> newest) snapshots stored for `league`."""
        with self._connect() as conn:
            if source:
                meta_rows = conn.execute(
                    """
                    SELECT * FROM hourly_meta
                    WHERE LOWER(league) = LOWER(?) AND LOWER(source) = LOWER(?)
                    ORDER BY hour_ts DESC
                    LIMIT ?
                    """,
                    (league.strip(), source.strip(), limit_hours),
                ).fetchall()
            else:
                meta_rows = conn.execute(
                    """
                    SELECT * FROM hourly_meta
                    WHERE LOWER(league) = LOWER(?)
                    ORDER BY hour_ts DESC
                    LIMIT ?
                    """,
                    (league.strip(), limit_hours),
                ).fetchall()

            if not meta_rows:
                return []

            snapshots: list[MarketSnapshot] = []
            for m in reversed(meta_rows):
                pair_rows = conn.execute(
                    """
                    SELECT * FROM hourly_pairs
                    WHERE hour_ts = ? AND LOWER(league) = LOWER(?) AND LOWER(source) = LOWER(?)
                    """,
                    (m["hour_ts"], m["league"], m["source"]),
                ).fetchall()
                pairs = [
                    MarketPair(
                        base_id=r["base_id"],
                        quote_id=r["quote_id"],
                        base_name=r["base_name"],
                        quote_name=r["quote_name"],
                        category=r["category"],
                        volume_base=r["volume_base"],
                        volume_quote=r["volume_quote"],
                        vwap_rate=r["vwap_rate"],
                        low_rate=r["low_rate"],
                        high_rate=r["high_rate"],
                        source=r["source"],
                        drift_pct=r["drift_pct"],
                        lowest_stock_base=float(r["lowest_stock_base"] or 0.0),
                        lowest_stock_quote=float(r["lowest_stock_quote"] or 0.0),
                        highest_stock_base=float(r["highest_stock_base"] or 0.0),
                        highest_stock_quote=float(r["highest_stock_quote"] or 0.0),
                    )
                    for r in pair_rows
                ]
                try:
                    prices = json.loads(m["item_prices_json"])
                    if not isinstance(prices, dict):
                        prices = {}
                except ValueError:
                    prices = {}

                snapshots.append(
                    MarketSnapshot(
                        timestamp=int(m["hour_ts"]),
                        league=m["league"],
                        source=m["source"],
                        divine_to_exalt=float(m["div_to_exalt"]),
                        chaos_to_exalt=float(m["chaos_to_exalt"]),
                        pairs=pairs,
                        item_prices_exalt={str(k): float(v) for k, v in prices.items()},
                    )
                )
            return snapshots

    def get_item_price_series(
        self, league: str, item_id: str, limit_hours: int = 72
    ) -> list[float]:
        """Extract chronological Exalt prices for `item_id` across stored snapshots."""
        key = item_id.strip().lower()
        series: list[float] = []
        for snap in self.get_recent_snapshots(league=league, limit_hours=limit_hours):
            val = snap.item_prices_exalt.get(key)
            if val and val > 0:
                series.append(float(val))
        return series

    def prune_old_hours(self, keep_days: int = 14) -> int:
        """Delete hourly rows older than `keep_days` and return deleted meta count."""
        cutoff = int(time.time()) - max(1, keep_days) * 86400
        with self._connect() as conn:
            conn.execute("DELETE FROM hourly_pairs WHERE hour_ts < ?", (cutoff,))
            cur = conn.execute("DELETE FROM hourly_meta WHERE hour_ts < ?", (cutoff,))
            return int(cur.rowcount)

    def get_config(self) -> BotConfig:
        """Load BotConfig from SQLite, falling back to dataclass defaults."""
        cfg = BotConfig()
        data = asdict(cfg)
        with self._connect() as conn:
            rows = conn.execute("SELECT key, value_json FROM bot_config").fetchall()
            for r in rows:
                k = r["key"]
                if k in data:
                    try:
                        data[k] = json.loads(r["value_json"])
                    except ValueError:
                        continue
        return BotConfig(**data)

    def update_config(self, **kwargs) -> BotConfig:
        """Update one or more BotConfig fields live and return the saved config."""
        cfg = self.get_config()
        valid_fields = set(asdict(cfg).keys())
        with self._connect() as conn:
            for k, v in kwargs.items():
                if k not in valid_fields:
                    continue
                setattr(cfg, k, v)
                conn.execute(
                    "INSERT OR REPLACE INTO bot_config (key, value_json) VALUES (?, ?)",
                    (k, json.dumps(v)),
                )
        return cfg

    def add_watch(
        self,
        guild_id: int,
        item_key: str,
        display_name: str,
        min_roi_pct: float = 3.0,
    ) -> WatchItem:
        """Subscribe a guild to hourly alerts for a specific currency/item."""
        clean_key = item_key.strip().lower()
        with self._connect() as conn:
            conn.execute(
                """
                INSERT OR REPLACE INTO watchlist
                (guild_id, item_key, display_name, min_roi_pct)
                VALUES (?, ?, ?, ?)
                """,
                (int(guild_id), clean_key, display_name.strip(), float(min_roi_pct)),
            )
        return WatchItem(
            guild_id=int(guild_id),
            item_key=clean_key,
            display_name=display_name.strip(),
            min_roi_pct=float(min_roi_pct),
        )

    def remove_watch(self, guild_id: int, item_key: str) -> bool:
        """Unsubscribe a guild from an item; returns True if removed."""
        clean_key = item_key.strip().lower()
        with self._connect() as conn:
            cur = conn.execute(
                "DELETE FROM watchlist WHERE guild_id = ? AND (item_key = ? OR LOWER(display_name) = ?)",
                (int(guild_id), clean_key, clean_key),
            )
            return cur.rowcount > 0

    def list_watchlist(self, guild_id: int) -> list[WatchItem]:
        """List all watched items for a guild."""
        with self._connect() as conn:
            rows = conn.execute(
                "SELECT guild_id, item_key, display_name, min_roi_pct FROM watchlist WHERE guild_id = ? ORDER BY display_name",
                (int(guild_id),),
            ).fetchall()
        return [
            WatchItem(
                guild_id=int(r["guild_id"]),
                item_key=r["item_key"],
                display_name=r["display_name"],
                min_roi_pct=float(r["min_roi_pct"]),
            )
            for r in rows
        ]

    def save_emoji(self, item_key: str, emoji_markup: str, emoji_name: str) -> None:
        """Persist Discord Application Emoji markup for an item key."""
        with self._connect() as conn:
            conn.execute(
                """
                INSERT OR REPLACE INTO app_emojis (item_key, emoji_markup, emoji_name)
                VALUES (?, ?, ?)
                """,
                (item_key.strip().lower(), emoji_markup.strip(), emoji_name.strip()),
            )

    def get_emoji_map(self) -> dict[str, str]:
        """Return {lowercase_item_key: '<:name:id>'} from SQLite."""
        with self._connect() as conn:
            rows = conn.execute(
                "SELECT item_key, emoji_markup FROM app_emojis"
            ).fetchall()
        return {str(r["item_key"]): str(r["emoji_markup"]) for r in rows}
