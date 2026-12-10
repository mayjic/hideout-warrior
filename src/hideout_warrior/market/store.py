"""SQLite persistence for multi-hour market snapshots, live config, and watchlists."""

from __future__ import annotations

import hashlib
import json
import sqlite3
import time
from contextlib import contextmanager
from dataclasses import asdict
from pathlib import Path
from typing import Any, Iterator

PROFILE_COLORS = [
    "#4ade80",
    "#38bdf8",
    "#fbbf24",
    "#f472b6",
    "#a78bfa",
    "#fb923c",
    "#2dd4bf",
    "#f87171",
]

from hideout_warrior.market.models import (
    BotConfig,
    FlipClaim,
    LiveOrderBook,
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
            conn.execute("PRAGMA journal_mode = WAL")
            conn.execute("PRAGMA synchronous = NORMAL")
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

                CREATE TABLE IF NOT EXISTS live_order_books (
                    league TEXT NOT NULL,
                    have_id TEXT NOT NULL,
                    want_id TEXT NOT NULL,
                    have_name TEXT NOT NULL DEFAULT '',
                    want_name TEXT NOT NULL DEFAULT '',
                    tiers_json TEXT NOT NULL,
                    best_ratio REAL NOT NULL,
                    total_visible_stock REAL NOT NULL,
                    captured_at INTEGER NOT NULL,
                    submitted_by TEXT NOT NULL,
                    quarantined INTEGER NOT NULL DEFAULT 0,
                    quarantine_reason TEXT,
                    PRIMARY KEY (league, have_id, want_id)
                );

                CREATE TABLE IF NOT EXISTS flip_claims (
                    opportunity_id TEXT PRIMARY KEY,
                    claimed_by TEXT NOT NULL,
                    claimed_at INTEGER NOT NULL,
                    expires_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS user_profiles (
                    client_key TEXT PRIMARY KEY,
                    display_name TEXT NOT NULL,
                    color TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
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

    def upsert_live_order_book(self, book: LiveOrderBook) -> LiveOrderBook:
        """Insert or update a crowdsourced live OCR order book for (league, have_id, want_id)."""
        league_key = book.league.strip() or "Standard"
        have_id = book.have_id.strip().lower()
        want_id = book.want_id.strip().lower()
        with self._connect() as conn:
            conn.execute(
                """
                INSERT OR REPLACE INTO live_order_books
                (league, have_id, want_id, have_name, want_name, tiers_json,
                 best_ratio, total_visible_stock, captured_at, submitted_by,
                 quarantined, quarantine_reason)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    league_key,
                    have_id,
                    want_id,
                    book.have_name.strip(),
                    book.want_name.strip(),
                    json.dumps(book.tiers),
                    float(book.best_ratio),
                    float(book.total_visible_stock),
                    int(book.captured_at),
                    book.submitted_by.strip() or "Trader",
                    1 if book.quarantined else 0,
                    book.quarantine_reason,
                ),
            )
        return LiveOrderBook(
            league=league_key,
            have_id=have_id,
            want_id=want_id,
            have_name=book.have_name.strip(),
            want_name=book.want_name.strip(),
            tiers=list(book.tiers),
            best_ratio=float(book.best_ratio),
            total_visible_stock=float(book.total_visible_stock),
            captured_at=int(book.captured_at),
            submitted_by=book.submitted_by.strip() or "Trader",
            quarantined=bool(book.quarantined),
            quarantine_reason=book.quarantine_reason,
        )

    def get_live_order_books(
        self, league: str, include_quarantined: bool = True
    ) -> list[LiveOrderBook]:
        """Return live OCR order books for `league`, newest first."""
        q = (
            "SELECT * FROM live_order_books WHERE LOWER(league) = LOWER(?)"
            if include_quarantined
            else "SELECT * FROM live_order_books WHERE LOWER(league) = LOWER(?) AND quarantined = 0"
        )
        q += " ORDER BY captured_at DESC"
        with self._connect() as conn:
            rows = conn.execute(q, (league.strip() or "Standard",)).fetchall()
        books: list[LiveOrderBook] = []
        for r in rows:
            try:
                tiers = json.loads(r["tiers_json"])
                if not isinstance(tiers, list):
                    tiers = []
            except ValueError:
                tiers = []
            books.append(
                LiveOrderBook(
                    league=str(r["league"]),
                    have_id=str(r["have_id"]),
                    want_id=str(r["want_id"]),
                    have_name=str(r["have_name"] or r["have_id"]),
                    want_name=str(r["want_name"] or r["want_id"]),
                    tiers=tiers,
                    best_ratio=float(r["best_ratio"]),
                    total_visible_stock=float(r["total_visible_stock"]),
                    captured_at=int(r["captured_at"]),
                    submitted_by=str(r["submitted_by"]),
                    quarantined=bool(r["quarantined"]),
                    quarantine_reason=r["quarantine_reason"],
                )
            )
        return books

    def delete_live_order_book(
        self, league: str, have_id: str, want_id: str
    ) -> bool:
        """Delete a live order book entry; returns True if a row was removed."""
        with self._connect() as conn:
            cur = conn.execute(
                """
                DELETE FROM live_order_books
                WHERE LOWER(league) = LOWER(?)
                  AND LOWER(have_id) = LOWER(?)
                  AND LOWER(want_id) = LOWER(?)
                """,
                (league.strip() or "Standard", have_id.strip(), want_id.strip()),
            )
            return cur.rowcount > 0

    def get_active_claims(self, now_ts: int | None = None) -> list[FlipClaim]:
        """Return non-expired Tailscale flip claims, pruning expired rows."""
        now = int(now_ts if now_ts is not None else time.time())
        with self._connect() as conn:
            conn.execute("DELETE FROM flip_claims WHERE expires_at <= ?", (now,))
            rows = conn.execute(
                "SELECT opportunity_id, claimed_by, claimed_at, expires_at FROM flip_claims ORDER BY claimed_at DESC"
            ).fetchall()
        return [
            FlipClaim(
                opportunity_id=str(r["opportunity_id"]),
                claimed_by=str(r["claimed_by"]),
                claimed_at=int(r["claimed_at"]),
                expires_at=int(r["expires_at"]),
            )
            for r in rows
        ]

    def toggle_claim(
        self,
        opportunity_id: str,
        user_name: str,
        ttl_seconds: int = 900,
        now_ts: int | None = None,
    ) -> dict:
        """Toggle a 15-minute soft lock for `opportunity_id`."""
        now = int(now_ts if now_ts is not None else time.time())
        opp_id = opportunity_id.strip()
        claimer = user_name.strip() or "Trader"
        with self._connect() as conn:
            conn.execute("DELETE FROM flip_claims WHERE expires_at <= ?", (now,))
            existing = conn.execute(
                "SELECT * FROM flip_claims WHERE opportunity_id = ?",
                (opp_id,),
            ).fetchone()
            if existing is not None:
                conn.execute(
                    "DELETE FROM flip_claims WHERE opportunity_id = ?",
                    (opp_id,),
                )
                claimed = False
                claim = None
            else:
                expires_at = now + max(60, int(ttl_seconds))
                conn.execute(
                    """
                    INSERT OR REPLACE INTO flip_claims
                    (opportunity_id, claimed_by, claimed_at, expires_at)
                    VALUES (?, ?, ?, ?)
                    """,
                    (opp_id, claimer, now, expires_at),
                )
                claimed = True
                claim = FlipClaim(
                    opportunity_id=opp_id,
                    claimed_by=claimer,
                    claimed_at=now,
                    expires_at=expires_at,
                )
        return {
            "claimed": claimed,
            "claim": claim,
            "claims": self.get_active_claims(now_ts=now),
        }

    @staticmethod
    def _default_profile_color(client_key: str) -> str:
        digest = hashlib.sha1(client_key.encode("utf-8", errors="ignore")).digest()
        return PROFILE_COLORS[digest[0] % len(PROFILE_COLORS)]

    def get_or_create_profile(
        self, client_key: str, default_name: str = "Trader"
    ) -> dict[str, Any]:
        """Load or deterministically create a persistent trader profile for `client_key`."""
        key = client_key.strip() or "local"
        fallback_name = default_name.strip() or "Trader"
        now = int(time.time())
        with self._connect() as conn:
            row = conn.execute(
                "SELECT client_key, display_name, color, updated_at FROM user_profiles WHERE client_key = ?",
                (key,),
            ).fetchone()
            if row is not None:
                return {
                    "client_key": str(row["client_key"]),
                    "display_name": str(row["display_name"]),
                    "color": str(row["color"]),
                    "updated_at": int(row["updated_at"]),
                }
            color = self._default_profile_color(key)
            conn.execute(
                """
                INSERT INTO user_profiles (client_key, display_name, color, updated_at)
                VALUES (?, ?, ?, ?)
                """,
                (key, fallback_name, color, now),
            )
        return {
            "client_key": key,
            "display_name": fallback_name,
            "color": color,
            "updated_at": now,
        }

    def update_profile(
        self, client_key: str, display_name: str, color: str | None = None
    ) -> dict[str, Any]:
        """Update display name and optional color badge for `client_key`."""
        key = client_key.strip() or "local"
        clean_name = display_name.strip()[:28] or "Trader"
        now = int(time.time())
        existing = self.get_or_create_profile(key, default_name=clean_name)
        chosen_color = (
            color.strip()
            if (color and color.strip() in PROFILE_COLORS)
            else existing["color"]
        )
        with self._connect() as conn:
            conn.execute(
                """
                INSERT OR REPLACE INTO user_profiles (client_key, display_name, color, updated_at)
                VALUES (?, ?, ?, ?)
                """,
                (key, clean_name, chosen_color, now),
            )
        return {
            "client_key": key,
            "display_name": clean_name,
            "color": chosen_color,
            "updated_at": now,
        }

    def get_profile_color_map(self) -> dict[str, str]:
        """Return {lowercase_display_name: hex_color} for coloring claim pills."""
        with self._connect() as conn:
            rows = conn.execute(
                "SELECT display_name, color FROM user_profiles ORDER BY updated_at ASC"
            ).fetchall()
        return {str(r["display_name"]).strip().lower(): str(r["color"]) for r in rows}

    def get_pair_history(
        self,
        league: str,
        item_a: str,
        item_b: str,
        limit_hours: int = 168,
    ) -> list[dict]:
        """Return chronological rate + volume points for `item_a -> item_b`."""
        a_low = item_a.strip().lower()
        b_low = item_b.strip().lower()
        if not a_low or not b_low:
            return []

        with self._connect() as conn:
            rows = conn.execute(
                """
                SELECT p.hour_ts, p.base_id, p.quote_id, p.base_name, p.quote_name,
                       p.volume_base, p.volume_quote, p.vwap_rate, p.low_rate, p.high_rate,
                       m.div_to_exalt, m.chaos_to_exalt, m.item_prices_json
                FROM hourly_pairs p
                JOIN hourly_meta m
                  ON m.hour_ts = p.hour_ts
                 AND LOWER(m.league) = LOWER(p.league)
                 AND LOWER(m.source) = LOWER(p.source)
                WHERE LOWER(p.league) = LOWER(?)
                  AND (
                    ((LOWER(p.base_id) = ? OR LOWER(p.base_name) = ?)
                     AND (LOWER(p.quote_id) = ? OR LOWER(p.quote_name) = ?))
                    OR
                    ((LOWER(p.base_id) = ? OR LOWER(p.base_name) = ?)
                     AND (LOWER(p.quote_id) = ? OR LOWER(p.quote_name) = ?))
                  )
                ORDER BY p.hour_ts DESC
                LIMIT ?
                """,
                (
                    league.strip() or "Standard",
                    a_low,
                    a_low,
                    b_low,
                    b_low,
                    b_low,
                    b_low,
                    a_low,
                    a_low,
                    max(1, int(limit_hours)),
                ),
            ).fetchall()

        points: list[dict] = []
        seen_ts: set[int] = set()
        for r in reversed(rows):
            ts = int(r["hour_ts"])
            if ts in seen_ts:
                continue
            seen_ts.add(ts)
            vwap = float(r["vwap_rate"] or 0.0)
            low = float(r["low_rate"] or 0.0)
            high = float(r["high_rate"] or 0.0)
            if vwap <= 0:
                continue

            base_match = (
                str(r["base_id"]).lower() == a_low
                or str(r["base_name"]).lower() == a_low
            )
            if base_match:
                rate, rate_low, rate_high = vwap, low, high
            else:
                rate = 1.0 / vwap
                rate_low = (1.0 / high) if high > 0 else rate
                rate_high = (1.0 / low) if low > 0 else rate

            div_ex = float(r["div_to_exalt"] or 100.0)
            try:
                prices = json.loads(r["item_prices_json"] or "{}")
            except ValueError:
                prices = {}
            base_id = str(r["base_id"]).lower()
            quote_id = str(r["quote_id"]).lower()
            vol_div = 0.0
            if "divine" in quote_id:
                vol_div = float(r["volume_quote"] or 0.0)
            elif "divine" in base_id:
                vol_div = float(r["volume_base"] or 0.0)
            elif base_id in prices and div_ex > 0:
                vol_div = (float(r["volume_base"] or 0.0) * float(prices[base_id])) / div_ex
            elif "exalt" in quote_id and div_ex > 0:
                vol_div = float(r["volume_quote"] or 0.0) / div_ex

            points.append(
                {
                    "time": ts,
                    "rate": round(rate, 6),
                    "low": round(rate_low, 6),
                    "high": round(rate_high, 6),
                    "volume_div": round(vol_div, 2),
                }
            )
        return points
