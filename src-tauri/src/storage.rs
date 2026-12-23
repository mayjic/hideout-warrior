use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

pub const CURRENT_SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DataPaths {
    pub root: PathBuf,
    pub db_path: PathBuf,
    pub secrets_path: PathBuf,
    pub backups_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub debug_snapshots_dir: PathBuf,
    pub icons_cache_dir: PathBuf,
    pub is_portable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub file_name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_ms: i64,
}

impl DataPaths {
    /// Resolves data directory:
    /// 1. Explicit `portable_override` (e.g. from `--data-dir <path>`).
    /// 2. `portable.flag` next to the running executable -> `<exe_dir>/data`.
    /// 3. Default OS application data directory (`%APPDATA%\HideoutWarrior` on Windows).
    pub fn resolve(portable_override: Option<&str>) -> Result<Self, String> {
        if let Some(raw) = portable_override {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Self::for_root(PathBuf::from(trimmed), true);
            }
        }

        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                if exe_dir.join("portable.flag").exists() {
                    return Self::for_root(exe_dir.join("data"), true);
                }
            }
        }

        let default_root = if let Some(appdata) = std::env::var_os("APPDATA") {
            PathBuf::from(appdata).join("HideoutWarrior")
        } else if let Some(home) = std::env::var_os("HOME") {
            PathBuf::from(home).join(".config").join("HideoutWarrior")
        } else {
            PathBuf::from("data")
        };

        Self::for_root(default_root, false)
    }

    /// Initializes a `DataPaths` layout rooted at `root` and ensures all subdirectories exist.
    pub fn for_root(root: PathBuf, is_portable: bool) -> Result<Self, String> {
        let backups_dir = root.join("backups");
        let logs_dir = root.join("logs");
        let debug_snapshots_dir = root.join("debug_snapshots");
        let icons_cache_dir = root.join("icons_cache");

        for dir in [
            &root,
            &backups_dir,
            &logs_dir,
            &debug_snapshots_dir,
            &icons_cache_dir,
        ] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Failed to create directory '{}': {}", dir.display(), e))?;
        }

        Ok(Self {
            db_path: root.join("ledger.db"),
            secrets_path: root.join("secrets.bin"),
            root,
            backups_dir,
            logs_dir,
            debug_snapshots_dir,
            icons_cache_dir,
            is_portable,
        })
    }

    pub fn list_backups(&self) -> Vec<BackupInfo> {
        let Ok(entries) = fs::read_dir(&self.backups_dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            out.push(BackupInfo {
                file_name: entry.file_name().to_string_lossy().to_string(),
                path: path.to_string_lossy().to_string(),
                size_bytes: meta.len(),
                modified_ms,
            });
        }
        out.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RectOverride {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub league: String,
    pub server_mode: String,
    pub hub_url: String,
    pub hub_port: u16,
    pub bind_tailscale: bool,
    pub allow_browser_ai_chat: bool,
    pub hud_linger_secs: u64,
    pub hud_sticky: bool,
    pub calibration_delay_secs: u64,
    pub capture_display_id: String,
    pub flip_strategy: String,
    pub budget_amount: f64,
    pub budget_currency: String,
    pub gold_cap: Option<u64>,
    #[serde(default = "default_max_hops")]
    pub max_hops: u32,
    /// Minutes a bridge quote stays fresh (`0 <= age < ttl * 60_000`).
    #[serde(default = "default_bridge_proof_ttl_minutes")]
    pub bridge_proof_ttl_minutes: u32,
    pub auto_anchor: bool,
    pub exchange_auto_wake: bool,
    pub beta_enabled: bool,
    pub prerelease_channel: bool,
    pub discord_mode: String,
    pub discord_channel_id: String,
    pub discord_message_id: String,
    pub discord_interval_mins: u32,
    pub discord_quiet_start_hour: Option<u8>,
    pub discord_quiet_end_hour: Option<u8>,
    pub ai_protocol: String,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_tool_mode: String,
    pub mcp_enabled: bool,
    pub exchange_box: Option<RectOverride>,
    pub alt_box: Option<RectOverride>,
    pub want_box: Option<RectOverride>,
    pub have_box: Option<RectOverride>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            league: "Conquerors of Wraeclast".to_string(),
            server_mode: "standalone".to_string(),
            hub_url: String::new(),
            hub_port: 8765,
            bind_tailscale: false,
            allow_browser_ai_chat: false,
            hud_linger_secs: 12,
            hud_sticky: true,
            calibration_delay_secs: 3,
            capture_display_id: String::new(),
            flip_strategy: "fast_undercut".to_string(),
            budget_amount: 100.0,
            budget_currency: "exalted".to_string(),
            gold_cap: None,
            max_hops: 3,
            bridge_proof_ttl_minutes: 5,
            auto_anchor: true,
            exchange_auto_wake: false,
            beta_enabled: false,
            prerelease_channel: false,
            discord_mode: "off".to_string(),
            discord_channel_id: String::new(),
            discord_message_id: String::new(),
            discord_interval_mins: 60,
            discord_quiet_start_hour: None,
            discord_quiet_end_hour: None,
            ai_protocol: "openai".to_string(),
            ai_base_url: String::new(),
            ai_model: String::new(),
            ai_tool_mode: "auto".to_string(),
            mcp_enabled: false,
            exchange_box: None,
            alt_box: None,
            want_box: None,
            have_box: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketSnapshotInput {
    pub pair_id: String,
    pub base_asset: String,
    pub quote_asset: String,
    pub vwap_rate: f64,
    pub low_rate: f64,
    pub high_rate: f64,
    pub hourly_volume_div: f64,
    pub spread_pct: f64,
    pub payload_json: String,
    pub captured_at: i64,
}

fn default_max_hops() -> u32 {
    3
}

fn default_bridge_proof_ttl_minutes() -> u32 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairHistoryPoint {
    pub pair_id: String,
    pub vwap_rate: f64,
    pub low_rate: f64,
    pub high_rate: f64,
    pub hourly_volume_div: f64,
    pub spread_pct: f64,
    pub captured_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WalletBalanceRow {
    pub asset_id: String,
    pub display_name: String,
    pub free_qty: f64,
    pub locked_qty: f64,
    pub avg_cost_ex: f64,
    pub total_cost_ex: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntryRow {
    pub id: String,
    pub timestamp_ms: i64,
    pub kind: String,
    pub spent_asset: String,
    pub spent_qty: f64,
    pub received_asset: String,
    pub received_qty: f64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IconHashRow {
    pub asset_id: String,
    pub display_name: String,
    pub phash_hex: String,
    pub icon_url: Option<String>,
    pub updated_at: i64,
}

pub struct Database {
    conn: Connection,
    db_path: PathBuf,
    backups_dir: PathBuf,
}

impl Database {
    pub fn open(db_path: &Path, backups_dir: &Path) -> Result<Self, String> {
        Self::open_with_target_version(db_path, backups_dir, CURRENT_SCHEMA_VERSION)
    }

    pub fn open_with_target_version(
        db_path: &Path,
        backups_dir: &Path,
        target_version: i32,
    ) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create database parent dir '{}': {}",
                    parent.display(),
                    e
                )
            })?;
        }
        fs::create_dir_all(backups_dir).map_err(|e| {
            format!(
                "Failed to create backups dir '{}': {}",
                backups_dir.display(),
                e
            )
        })?;

        let existed_non_empty = db_path
            .metadata()
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false);

        let mut conn = Connection::open(db_path)
            .map_err(|e| format!("Failed to open SQLite DB '{}': {}", db_path.display(), e))?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| format!("Failed to configure SQLite PRAGMAs: {}", e))?;

        let db_version: i32 = conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .map_err(|e| format!("Failed to read SQLite user_version: {}", e))?;

        if db_version > target_version {
            return Err(format!(
                "Database schema v{} is newer than this executable (v{}). Please upgrade Hideout Warrior.",
                db_version, target_version
            ));
        }

        if db_version < target_version {
            if existed_non_empty {
                let ts = Utc::now().format("%Y%m%d-%H%M%S");
                let backup_name = format!("ledger-v{}-{}.db", db_version, ts);
                let backup_path = backups_dir.join(backup_name);
                // Flush WAL frames into the main DB file before copying so backup is self-contained.
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
                fs::copy(db_path, &backup_path).map_err(|e| {
                    format!(
                        "Failed to create pre-migration backup '{}': {}",
                        backup_path.display(),
                        e
                    )
                })?;
                tracing::info!(
                    old_version = db_version,
                    target_version,
                    backup = %backup_path.display(),
                    "Created pre-migration SQLite backup"
                );
            }

            Self::apply_migrations(&mut conn, db_version, target_version)?;
        }

        Ok(Self {
            conn,
            db_path: db_path.to_path_buf(),
            backups_dir: backups_dir.to_path_buf(),
        })
    }

    fn apply_migrations(
        conn: &mut Connection,
        from_version: i32,
        target_version: i32,
    ) -> Result<(), String> {
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin migration transaction: {}", e))?;

        if from_version < 1 && target_version >= 1 {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS kv_config (
                    key TEXT PRIMARY KEY,
                    value_json TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS market_snapshots (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    league TEXT NOT NULL,
                    source TEXT NOT NULL,
                    pair_id TEXT NOT NULL,
                    base_asset TEXT NOT NULL,
                    quote_asset TEXT NOT NULL,
                    vwap_rate REAL NOT NULL,
                    low_rate REAL NOT NULL,
                    high_rate REAL NOT NULL,
                    hourly_volume_div REAL NOT NULL,
                    spread_pct REAL NOT NULL,
                    payload_json TEXT NOT NULL,
                    captured_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_market_snapshots_pair_time
                    ON market_snapshots(league, pair_id, captured_at DESC);
                CREATE INDEX IF NOT EXISTS idx_market_snapshots_source_time
                    ON market_snapshots(league, source, captured_at DESC);

                CREATE TABLE IF NOT EXISTS live_order_books (
                    id TEXT PRIMARY KEY,
                    pair_key TEXT NOT NULL,
                    want_asset TEXT NOT NULL,
                    have_asset TEXT NOT NULL,
                    payload_json TEXT NOT NULL,
                    captured_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_live_order_books_time
                    ON live_order_books(captured_at DESC);

                CREATE TABLE IF NOT EXISTS wallet_balances (
                    asset_id TEXT PRIMARY KEY,
                    display_name TEXT NOT NULL,
                    free_qty REAL NOT NULL,
                    locked_qty REAL NOT NULL,
                    avg_cost_ex REAL NOT NULL,
                    total_cost_ex REAL NOT NULL,
                    updated_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS journal_entries (
                    id TEXT PRIMARY KEY,
                    timestamp_ms INTEGER NOT NULL,
                    kind TEXT NOT NULL,
                    spent_asset TEXT NOT NULL,
                    spent_qty REAL NOT NULL,
                    received_asset TEXT NOT NULL,
                    received_qty REAL NOT NULL,
                    note TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_journal_entries_time
                    ON journal_entries(timestamp_ms DESC);

                CREATE TABLE IF NOT EXISTS icon_hashes (
                    asset_id TEXT PRIMARY KEY,
                    display_name TEXT NOT NULL,
                    phash_hex TEXT NOT NULL,
                    icon_url TEXT,
                    updated_at INTEGER NOT NULL
                );",
            )
            .map_err(|e| format!("Failed to apply v1 schema migration: {}", e))?;
        }

        tx.execute_batch(&format!("PRAGMA user_version = {};", target_version))
            .map_err(|e| format!("Failed to update user_version: {}", e))?;

        tx.commit()
            .map_err(|e| format!("Failed to commit schema migration: {}", e))?;
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i32, String> {
        self.conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .map_err(|e| format!("Failed to query user_version: {}", e))
    }

    pub fn journal_mode(&self) -> Result<String, String> {
        self.conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
            .map_err(|e| format!("Failed to query journal_mode: {}", e))
    }

    pub fn create_backup(&self, label: &str) -> Result<PathBuf, String> {
        let version = self.schema_version()?;
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let sanitized: String = label
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let file_name = if sanitized.is_empty() {
            format!("ledger-v{}-{}.db", version, ts)
        } else {
            format!("ledger-v{}-{}-{}.db", version, sanitized, ts)
        };
        let target = self.backups_dir.join(file_name);
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        fs::copy(&self.db_path, &target)
            .map_err(|e| format!("Failed to backup DB to '{}': {}", target.display(), e))?;
        Ok(target)
    }

    pub fn get_kv(&self, key: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT value_json FROM kv_config WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to read kv_config '{}': {}", key, e))
    }

    pub fn set_kv(&self, key: &str, value_json: &str) -> Result<(), String> {
        let now = Utc::now().timestamp_millis();
        self.conn
            .execute(
                "INSERT INTO kv_config (key, value_json, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![key, value_json, now],
            )
            .map_err(|e| format!("Failed to write kv_config '{}': {}", key, e))?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<AppConfig, String> {
        match self.get_kv("app_config")? {
            Some(raw) => serde_json::from_str::<AppConfig>(&raw)
                .map_err(|e| format!("Failed to parse saved AppConfig: {}", e)),
            None => Ok(AppConfig::default()),
        }
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), String> {
        let json = serde_json::to_string(config)
            .map_err(|e| format!("Failed to serialize AppConfig: {}", e))?;
        self.set_kv("app_config", &json)
    }

    pub fn insert_market_snapshots(
        &mut self,
        league: &str,
        source: &str,
        rows: &[MarketSnapshotInput],
    ) -> Result<usize, String> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("Failed to start market_snapshots tx: {}", e))?;
        let mut count = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO market_snapshots (
                        league, source, pair_id, base_asset, quote_asset,
                        vwap_rate, low_rate, high_rate, hourly_volume_div,
                        spread_pct, payload_json, captured_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                )
                .map_err(|e| format!("Failed to prepare market_snapshots insert: {}", e))?;
            for row in rows {
                stmt.execute(params![
                    league,
                    source,
                    row.pair_id,
                    row.base_asset,
                    row.quote_asset,
                    row.vwap_rate,
                    row.low_rate,
                    row.high_rate,
                    row.hourly_volume_div,
                    row.spread_pct,
                    row.payload_json,
                    row.captured_at
                ])
                .map_err(|e| format!("Failed to insert market snapshot: {}", e))?;
                count += 1;
            }
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit market_snapshots tx: {}", e))?;
        Ok(count)
    }

    pub fn load_latest_market_snapshots(
        &self,
        league: &str,
        source: Option<&str>,
    ) -> Result<Vec<(String, i64)>, String> {
        if let Some(src) = source {
            let latest_ts: Option<i64> = self
                .conn
                .query_row(
                    "SELECT MAX(captured_at) FROM market_snapshots WHERE league = ?1 AND source = ?2",
                    params![league, src],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to query latest snapshot time: {}", e))?
                .flatten();

            let Some(ts) = latest_ts else {
                return Ok(Vec::new());
            };

            let mut stmt = self
                .conn
                .prepare(
                    "SELECT payload_json, captured_at FROM market_snapshots
                     WHERE league = ?1 AND source = ?2 AND captured_at = ?3
                     ORDER BY hourly_volume_div DESC",
                )
                .map_err(|e| format!("Failed to prepare latest market_snapshots query: {}", e))?;
            let rows = stmt
                .query_map(params![league, src, ts], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })
                .map_err(|e| format!("Failed to read market_snapshots: {}", e))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| format!("Row read error: {}", e))?);
            }
            Ok(out)
        } else {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT m.payload_json, m.captured_at
                     FROM market_snapshots m
                     INNER JOIN (
                         SELECT pair_id, MAX(captured_at) AS max_ts
                         FROM market_snapshots
                         WHERE league = ?1
                         GROUP BY pair_id
                     ) latest ON m.pair_id = latest.pair_id AND m.captured_at = latest.max_ts
                     WHERE m.league = ?1
                     ORDER BY m.hourly_volume_div DESC",
                )
                .map_err(|e| format!("Failed to prepare combined market_snapshots query: {}", e))?;
            let rows = stmt
                .query_map(params![league], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })
                .map_err(|e| format!("Failed to read combined market_snapshots: {}", e))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| format!("Row read error: {}", e))?);
            }
            Ok(out)
        }
    }

    pub fn load_pair_history(
        &self,
        league: &str,
        pair_id: &str,
        since_ms: i64,
    ) -> Result<Vec<PairHistoryPoint>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT pair_id, vwap_rate, low_rate, high_rate, hourly_volume_div, spread_pct, captured_at
                 FROM market_snapshots
                 WHERE league = ?1 AND pair_id = ?2 AND captured_at >= ?3
                 ORDER BY captured_at ASC",
            )
            .map_err(|e| format!("Failed to prepare pair history query: {}", e))?;
        let rows = stmt
            .query_map(params![league, pair_id, since_ms], |row| {
                Ok(PairHistoryPoint {
                    pair_id: row.get(0)?,
                    vwap_rate: row.get(1)?,
                    low_rate: row.get(2)?,
                    high_rate: row.get(3)?,
                    hourly_volume_div: row.get(4)?,
                    spread_pct: row.get(5)?,
                    captured_at: row.get(6)?,
                })
            })
            .map_err(|e| format!("Failed to read pair history: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Pair history row error: {}", e))?);
        }
        Ok(out)
    }

    pub fn upsert_live_order_book(
        &self,
        id: &str,
        pair_key: &str,
        want_asset: &str,
        have_asset: &str,
        payload_json: &str,
        captured_at: i64,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO live_order_books (id, pair_key, want_asset, have_asset, payload_json, captured_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                    pair_key = excluded.pair_key,
                    want_asset = excluded.want_asset,
                    have_asset = excluded.have_asset,
                    payload_json = excluded.payload_json,
                    captured_at = excluded.captured_at",
                params![id, pair_key, want_asset, have_asset, payload_json, captured_at],
            )
            .map_err(|e| format!("Failed to upsert live_order_book '{}': {}", id, e))?;
        Ok(())
    }

    pub fn list_live_order_books(&self, limit: usize) -> Result<Vec<serde_json::Value>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT payload_json FROM live_order_books ORDER BY captured_at DESC LIMIT ?1")
            .map_err(|e| format!("Failed to prepare live_order_books query: {}", e))?;
        let rows = stmt
            .query_map(params![limit as i64], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Failed to read live_order_books: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row.map_err(|e| format!("live_order_books row error: {}", e))?;
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                out.push(val);
            }
        }
        Ok(out)
    }

    pub fn save_wallet_balances(&mut self, balances: &[WalletBalanceRow]) -> Result<(), String> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("Failed to start wallet_balances tx: {}", e))?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO wallet_balances (asset_id, display_name, free_qty, locked_qty, avg_cost_ex, total_cost_ex, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(asset_id) DO UPDATE SET
                        display_name = excluded.display_name,
                        free_qty = excluded.free_qty,
                        locked_qty = excluded.locked_qty,
                        avg_cost_ex = excluded.avg_cost_ex,
                        total_cost_ex = excluded.total_cost_ex,
                        updated_at = excluded.updated_at",
                )
                .map_err(|e| format!("Failed to prepare wallet_balances upsert: {}", e))?;
            for b in balances {
                stmt.execute(params![
                    b.asset_id,
                    b.display_name,
                    b.free_qty,
                    b.locked_qty,
                    b.avg_cost_ex,
                    b.total_cost_ex,
                    b.updated_at
                ])
                .map_err(|e| format!("Failed to save wallet balance '{}': {}", b.asset_id, e))?;
            }
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit wallet_balances tx: {}", e))?;
        Ok(())
    }

    pub fn delete_wallet_balance(&self, asset_id: &str) -> Result<(), String> {
        self.conn
            .execute(
                "DELETE FROM wallet_balances WHERE asset_id = ?1",
                params![asset_id],
            )
            .map_err(|e| format!("Failed to delete wallet balance '{}': {}", asset_id, e))?;
        Ok(())
    }

    pub fn clear_ledger_all(&mut self) -> Result<(), String> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("Failed to start clear_ledger_all tx: {}", e))?;
        tx.execute("DELETE FROM wallet_balances", [])
            .map_err(|e| format!("Failed clearing wallet_balances: {}", e))?;
        tx.execute("DELETE FROM journal_entries", [])
            .map_err(|e| format!("Failed clearing journal_entries: {}", e))?;
        tx.commit()
            .map_err(|e| format!("Failed committing clear_ledger_all tx: {}", e))?;
        Ok(())
    }

    pub fn load_wallet_balances(&self) -> Result<Vec<WalletBalanceRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT asset_id, display_name, free_qty, locked_qty, avg_cost_ex, total_cost_ex, updated_at
                 FROM wallet_balances ORDER BY total_cost_ex DESC, asset_id ASC",
            )
            .map_err(|e| format!("Failed to prepare wallet_balances query: {}", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(WalletBalanceRow {
                    asset_id: row.get(0)?,
                    display_name: row.get(1)?,
                    free_qty: row.get(2)?,
                    locked_qty: row.get(3)?,
                    avg_cost_ex: row.get(4)?,
                    total_cost_ex: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })
            .map_err(|e| format!("Failed to read wallet_balances: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("wallet_balances row error: {}", e))?);
        }
        Ok(out)
    }

    pub fn insert_journal_entry(&self, entry: &JournalEntryRow) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO journal_entries (
                    id, timestamp_ms, kind, spent_asset, spent_qty, received_asset, received_qty, note
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    entry.id,
                    entry.timestamp_ms,
                    entry.kind,
                    entry.spent_asset,
                    entry.spent_qty,
                    entry.received_asset,
                    entry.received_qty,
                    entry.note
                ],
            )
            .map_err(|e| format!("Failed to insert journal_entry '{}': {}", entry.id, e))?;
        Ok(())
    }

    pub fn load_journal_entries(&self, limit: usize) -> Result<Vec<JournalEntryRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, timestamp_ms, kind, spent_asset, spent_qty, received_asset, received_qty, note
                 FROM journal_entries ORDER BY timestamp_ms DESC LIMIT ?1",
            )
            .map_err(|e| format!("Failed to prepare journal_entries query: {}", e))?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(JournalEntryRow {
                    id: row.get(0)?,
                    timestamp_ms: row.get(1)?,
                    kind: row.get(2)?,
                    spent_asset: row.get(3)?,
                    spent_qty: row.get(4)?,
                    received_asset: row.get(5)?,
                    received_qty: row.get(6)?,
                    note: row.get(7)?,
                })
            })
            .map_err(|e| format!("Failed to read journal_entries: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("journal_entries row error: {}", e))?);
        }
        Ok(out)
    }

    pub fn upsert_icon_hash(&self, row: &IconHashRow) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO icon_hashes (asset_id, display_name, phash_hex, icon_url, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(asset_id) DO UPDATE SET
                    display_name = excluded.display_name,
                    phash_hex = excluded.phash_hex,
                    icon_url = excluded.icon_url,
                    updated_at = excluded.updated_at",
                params![
                    row.asset_id,
                    row.display_name,
                    row.phash_hex,
                    row.icon_url,
                    row.updated_at
                ],
            )
            .map_err(|e| format!("Failed to upsert icon_hash '{}': {}", row.asset_id, e))?;
        Ok(())
    }

    pub fn load_icon_hashes(&self) -> Result<Vec<IconHashRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT asset_id, display_name, phash_hex, icon_url, updated_at
                 FROM icon_hashes ORDER BY asset_id ASC",
            )
            .map_err(|e| format!("Failed to prepare icon_hashes query: {}", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(IconHashRow {
                    asset_id: row.get(0)?,
                    display_name: row.get(1)?,
                    phash_hex: row.get(2)?,
                    icon_url: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            })
            .map_err(|e| format!("Failed to read icon_hashes: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("icon_hashes row error: {}", e))?);
        }
        Ok(out)
    }
}

/// Configures daily rotating log files in `logs_dir`.
/// Keep the returned `WorkerGuard` alive for the lifetime of the process.
pub fn init_logging(logs_dir: &Path) -> Option<WorkerGuard> {
    if fs::create_dir_all(logs_dir).is_err() {
        return None;
    }
    let file_appender = tracing_appender::rolling::daily(logs_dir, "hideout-warrior.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,hideout_warrior=debug"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(non_blocking)
        .with_ansi(false)
        .try_init();

    Some(guard)
}

/// Pure-Rust FIPS 180-4 SHA-256 digest (no external crypto crate required).
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&val.to_be_bytes());
    }
    out
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_encode(&sha256_bytes(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hw-storage-{}-{}", label, Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_data_paths_and_db_migration_wal() {
        let root = temp_dir("wal");
        let paths = DataPaths::for_root(root.clone(), true).unwrap();
        assert!(paths.backups_dir.is_dir());
        assert!(paths.logs_dir.is_dir());
        assert!(paths.debug_snapshots_dir.is_dir());
        assert!(paths.icons_cache_dir.is_dir());

        let db = Database::open(&paths.db_path, &paths.backups_dir).unwrap();
        assert_eq!(db.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
        assert_eq!(db.journal_mode().unwrap().to_lowercase(), "wal");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_db_downgrade_guard_rejects_newer_schema() {
        let root = temp_dir("downgrade");
        let paths = DataPaths::for_root(root.clone(), true).unwrap();
        {
            let db =
                Database::open_with_target_version(&paths.db_path, &paths.backups_dir, 2).unwrap();
            assert_eq!(db.schema_version().unwrap(), 2);
        }

        let err = Database::open(&paths.db_path, &paths.backups_dir)
            .err()
            .expect("Expected downgrade guard error");
        assert!(err.contains("Database schema v2 is newer than this executable (v1)"));
        assert!(err.contains("Please upgrade Hideout Warrior."));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_auto_backup_created_before_migration() {
        let root = temp_dir("backup");
        let paths = DataPaths::for_root(root.clone(), true).unwrap();
        {
            let db = Database::open(&paths.db_path, &paths.backups_dir).unwrap();
            db.save_config(&AppConfig::default()).unwrap();
        }
        assert!(paths.list_backups().is_empty());

        // Simulate upgrading existing v1 DB to v2 -> must create a backup file first.
        let db = Database::open_with_target_version(&paths.db_path, &paths.backups_dir, 2).unwrap();
        assert_eq!(db.schema_version().unwrap(), 2);
        let backups = paths.list_backups();
        assert_eq!(backups.len(), 1);
        assert!(backups[0].file_name.starts_with("ledger-v1-"));
        assert!(backups[0].file_name.ends_with(".db"));
        assert!(backups[0].size_bytes > 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_config_roundtrip() {
        let root = temp_dir("cfg");
        let paths = DataPaths::for_root(root.clone(), true).unwrap();
        let db = Database::open(&paths.db_path, &paths.backups_dir).unwrap();

        let mut cfg = AppConfig::default();
        cfg.league = "Dawn of the Hunt".to_string();
        cfg.server_mode = "remote_hub".to_string();
        cfg.hub_url = "http://100.80.10.5:8765".to_string();
        cfg.bind_tailscale = true;
        cfg.allow_browser_ai_chat = true;
        cfg.hud_linger_secs = 20;
        cfg.discord_mode = "webhook".to_string();
        cfg.discord_quiet_start_hour = Some(23);
        cfg.discord_quiet_end_hour = Some(7);
        cfg.ai_protocol = "anthropic".to_string();
        cfg.ai_model = "claude-sonnet-4".to_string();
        cfg.exchange_box = Some(RectOverride {
            x: 100,
            y: 50,
            w: 1040,
            h: 1154,
        });

        db.save_config(&cfg).unwrap();
        let loaded = db.load_config().unwrap();
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
