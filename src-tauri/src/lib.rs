pub mod ai_mcp;
pub mod capture;
pub mod currency_catalog_names;
pub mod discord_board;
pub mod exchange_parser;
pub mod icon_hash;
pub mod ledger;
pub mod market;
pub mod ocr_onnx;
pub mod secrets;
pub mod server;
pub mod solver;
pub mod storage;
pub mod updater;

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::Hasher;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use image::RgbImage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ai_mcp::{
    build_openrouter_pkce_auth, fetch_provider_models, generate_mcp_client_config,
    send_advisor_chat as send_ai_advisor_chat, test_provider_connection, AdvisorChatRequest,
    AdvisorChatResponse, ChatMessage, McpSnapshot,
};
use crate::capture::{
    capture_fullscreen_rgb, capture_region_rgb, find_poe2_client_bounds,
    focused_poe2_client_bounds, get_virtual_screen_bounds, is_alt_held,
    is_image_mostly_black, resolve_capture_target, save_debug_snapshot as save_debug_png,
    set_exclude_from_capture, set_window_bounds_topmost, show_window_topmost_noactivate,
    CaptureDisplay, ScreenRect,
};
use crate::discord_board::{
    build_board_embed, prefetch_board_icons, publish_board, render_market_board_png,
};
use crate::exchange_parser::{
    alt_tooltip_rect, anchor_from_image, find_exchange_panel, find_exchange_panel_in_header,
    has_alt_tooltip_overlap, has_exchange_panel_header, merge_wallet_scan_frames,
    parse_anchored_exchange_frame, scan_i_have_picker as scan_picker_from_image, slot_cell_rect,
    thumbnail_mean_abs_diff, top_have_rect, top_want_rect, viewport_thumbnail_luma, ObservedSlot,
    WalletSeedCandidate,
};
use crate::icon_hash::IconHashRegistry;
use crate::ledger::{LedgerEngine, WalletSummary};
use crate::market::{
    default_currency_catalog, default_leagues, CurrencyCatalogItem, LeagueInfo, MarketFetcher,
    MarketPair, SourceHealth,
};
use crate::ocr_onnx::{
    clean_currency_label, cleanup_currency_label, parse_order_book, resolve_models_dir, OcrEngine,
};
use crate::secrets::{SecretStatus, SecretStore, SecretUpdate};
use crate::server::{start_http_server, BoxFuture, ServiceBridge};
use crate::solver::{
    build_trade_plan, estimate_poe2_gold_fee, fill_bridge, simulate_route_execution,
    solve_live_book_pathways, FlipPathway, LiveOrderBook, RouteLegInput, TradePlan,
};
use crate::storage::{init_logging, AppConfig, DataPaths, Database, RectOverride};
use crate::updater::{check_github_release, cleanup_old_exe_on_boot, download_and_self_swap};

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

fn verify_sqlite_backup(path: &std::path::Path) -> Result<String, String> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("Failed to open backup '{}': {}", path.display(), e))?;
    let res: String = conn
        .query_row("PRAGMA quick_check;", [], |row| row.get(0))
        .map_err(|e| format!("Integrity check failed: {}", e))?;
    if res.eq_ignore_ascii_case("ok") {
        Ok(format!(
            "Backup {} verified OK",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("db")
        ))
    } else {
        Err(format!("Backup check returned: {}", res))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationStatePayload {
    pub active: bool,
    pub phase: String,
    pub remaining_sec: u64,
    pub target: Option<String>,
    pub background_data_url: Option<String>,
    pub origin_x: Option<i32>,
    pub origin_y: Option<i32>,
    pub screen_width: Option<i32>,
    pub screen_height: Option<i32>,
    pub is_black_frame: bool,
}

impl Default for CalibrationStatePayload {
    fn default() -> Self {
        Self {
            active: false,
            phase: "idle".to_string(),
            remaining_sec: 0,
            target: None,
            background_data_url: None,
            origin_x: None,
            origin_y: None,
            screen_width: None,
            screen_height: None,
            is_black_frame: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletScrollScanStatus {
    pub active: bool,
    pub phase: String,
    pub pages_captured: usize,
    pub pages_processed: usize,
    pub items_found: usize,
    pub message: String,
}

impl Default for WalletScrollScanStatus {
    fn default() -> Self {
        Self {
            active: false,
            phase: "idle".to_string(),
            pages_captured: 0,
            pages_processed: 0,
            items_found: 0,
            message: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPayload {
    pub visible: bool,
    pub alt_held: bool,
    pub alt_paused: bool,
    pub session_awake: bool,
    pub linger_secs: u64,
    pub sticky: bool,
    pub pinned_book: Option<LiveOrderBook>,
    pub pathways: Vec<FlipPathway>,
    pub trade_plan: Option<TradePlan>,
    pub wallet_scroll: Option<WalletScrollScanStatus>,
}

/// Session-only bridge state: never persisted, never restored.
#[derive(Debug, Clone, Default)]
pub struct WalletBridgeSession {
    selected: BTreeSet<String>,
    /// (funding asset, pinned input asset) awaiting an Alt proof.
    armed: Option<(String, String)>,
    /// Ordered funding asset -> pinned input, holding the verified quote.
    quotes: BTreeMap<(String, String), LiveOrderBook>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletBridgeArm {
    pub from_asset: String,
    pub to_asset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletBridgeRow {
    pub from_asset: String,
    pub from_name: String,
    pub to_asset: String,
    pub to_name: String,
    /// `"GGG_1H"` | `"SCOUT"` | `"LIVE"` | `null` when nothing executable exists.
    pub source: Option<String>,
    pub proof_at_ms: Option<i64>,
    pub budget_added: u64,
    pub baseline_profit: f64,
    pub funded_profit: f64,
    pub incremental_profit: f64,
    pub bridge_gold: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletBridgeSnapshot {
    pub selected_asset_ids: Vec<String>,
    pub armed: Option<WalletBridgeArm>,
    pub rows: Vec<WalletBridgeRow>,
}

pub struct AppState {
    pub paths: DataPaths,
    pub config: Mutex<AppConfig>,
    pub db: Mutex<Database>,
    pub secrets: Mutex<SecretStore>,
    pub icon_registry: Mutex<IconHashRegistry>,
    pub ledger: Mutex<LedgerEngine>,
    pub ocr: Mutex<Option<OcrEngine>>,
    pub market: MarketFetcher,
    market_refresh_lock: tokio::sync::Mutex<()>,
    pub opportunities: Mutex<Vec<MarketPair>>,
    pub source_health: Mutex<Vec<SourceHealth>>,
    pub available_leagues: Mutex<Vec<LeagueInfo>>,
    pub currency_catalog: Mutex<Vec<CurrencyCatalogItem>>,
    pub session_active: Mutex<bool>,
    exchange_auto_awake: AtomicBool,
    exchange_scan: Mutex<()>,
    pub pinned_book: Mutex<Option<LiveOrderBook>>,
    pub pathways: Mutex<Vec<FlipPathway>>,
    pub trade_plan: Mutex<Option<TradePlan>>,
    pub divine_to_exalt: Mutex<f64>,
    pub chaos_to_exalt: Mutex<f64>,
    pub scan_history: Mutex<Vec<LiveOrderBook>>,
    pub last_slots: Mutex<Vec<ObservedSlot>>,
    pub alt_tooltip_active: Mutex<bool>,
    pub calibration: Mutex<CalibrationStatePayload>,
    pub overlay_dismissed: Mutex<bool>,
    pub last_alt_scan_ms: Mutex<i64>,
    pub bridge_session: Mutex<WalletBridgeSession>,
    /// Shared mutation lock for scan commits, explicit pins and bridge actions. Never held across
    /// capture/OCR or async work.
    pub bridge_lock: Mutex<()>,
    /// (league, direct feed pairs) for bridge estimates; never reused across leagues.
    pub bridge_market: Mutex<(String, Vec<MarketPair>)>,
    pub wallet_scroll_active: Arc<AtomicBool>,
    pub wallet_scroll_status: Mutex<WalletScrollScanStatus>,
    pub wallet_scroll_results: Mutex<Vec<WalletSeedCandidate>>,
    pub dist_dir: Option<PathBuf>,
}

#[derive(Default)]
struct ExchangeAutoWake {
    candidate: Option<(ScreenRect, ScreenRect)>,
    awake: bool,
    last_seen: Option<u64>,
    last_scanned: Option<u64>,
}

impl ExchangeAutoWake {
    fn observe_header(&mut self, client: ScreenRect, panel: Option<ScreenRect>) {
        let candidate = panel.map(|panel| (client, panel));
        self.awake = candidate.is_some() && candidate == self.candidate;
        self.candidate = candidate;
    }

    fn capture_board(&mut self, client: ScreenRect) -> Option<(RgbImage, ScreenRect)> {
        if self
            .candidate
            .is_some_and(|(previous, _)| previous != client)
        {
            *self = Self::default();
        }
        if !self.awake {
            let header = ScreenRect::new(client.x, client.y, client.w, client.h / 4);
            let panel = capture_region_rgb(header)
                .ok()
                .and_then(|img| find_exchange_panel_in_header(&img, client.h));
            self.observe_header(client, panel);
            if !self.awake {
                return None;
            }
        }
        let (_, panel) = self.candidate?;
        let rect = ScreenRect::new(client.x + panel.x, client.y + panel.y, panel.w, panel.h);
        let img = capture_region_rgb(rect)
            .ok()
            .filter(has_exchange_panel_header);
        if img.is_none() {
            *self = Self::default();
        }
        img.map(|img| (img, ScreenRect::new(0, 0, panel.w, panel.h)))
    }

    fn needs_scan(&mut self, fingerprint: u64) -> bool {
        // Require the board to settle across two polls before committing slots.
        self.last_seen.replace(fingerprint) == Some(fingerprint)
            && self.last_scanned != Some(fingerprint)
    }
}

fn exchange_board_fingerprint(img: &RgbImage, anchor: ScreenRect) -> u64 {
    let mut hasher = DefaultHasher::new();
    let stride = img.width() as usize * 3;
    for index in 0..10 {
        let cell = slot_cell_rect(anchor, index).clamp_to(img.width(), img.height());
        for y in cell.y..(cell.y + cell.h) {
            let start = y as usize * stride + cell.x as usize * 3;
            let end = start + cell.w as usize * 3;
            hasher.write(&img.as_raw()[start..end]);
        }
    }
    hasher.finish()
}

fn try_load_ocr_engine() -> Option<OcrEngine> {
    #[cfg(feature = "embed-models")]
    if let Ok(eng) = OcrEngine::load_embedded() {
        return Some(eng);
    }
    if let Ok(dir) = resolve_models_dir("") {
        if let Ok(eng) = OcrEngine::load(&dir) {
            return Some(eng);
        }
    }
    None
}

fn to_screen_rect(r: &RectOverride) -> ScreenRect {
    ScreenRect::new(r.x, r.y, r.w, r.h)
}

fn to_rect_override(r: ScreenRect) -> RectOverride {
    RectOverride {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    }
}

fn validate_bridge_ttl(cfg: &AppConfig) -> Result<(), String> {
    if !(1..=60).contains(&cfg.bridge_proof_ttl_minutes) {
        return Err(
            "Bridge proof freshness must be a whole number of minutes between 1 and 60."
                .to_string(),
        );
    }
    Ok(())
}

fn book_pair_key(book: &LiveOrderBook) -> (String, String) {
    (
        book.have_asset.trim().to_ascii_lowercase(),
        book.want_asset.trim().to_ascii_lowercase(),
    )
}

fn order_book_usable(parsed: &crate::ocr_onnx::ParsedOrderBook) -> bool {
    parsed.available.iter().any(|t| {
        !t.is_tail
            && t.stock > 0
            && t.left > 0.0
            && t.right > 0.0
            && t.left.is_finite()
            && t.right.is_finite()
    })
}

/// OCRs one calibrated label box and returns its joined raw text (no correction applied).
fn ocr_label_text(engine: &mut OcrEngine, rect: Option<RectOverride>) -> Option<String> {
    let screen = to_screen_rect(&rect?);
    if !screen.is_valid() {
        return None;
    }
    let crop = capture_region_rgb(screen).ok()?;
    engine.scan_label(&crop)
}

/// ASCII case fold with punctuation and spacing removed; tier and shard words are kept.
fn normalize_identity_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn insert_identity(by_id: &mut BTreeMap<String, (String, String)>, id: &str, name: &str) {
    let id = id.trim();
    if id.is_empty() {
        return;
    }
    by_id
        .entry(id.to_ascii_lowercase())
        .or_insert_with(|| (id.to_string(), name.trim().to_string()));
}

fn better_bridge_candidate<'a>(
    current: Option<(f64, f64, &'a str)>,
    candidate: (f64, f64, &'a str),
) -> Option<(f64, f64, &'a str)> {
    match current {
        None => Some(candidate),
        Some(cur) => {
            if candidate.1 > cur.1 || (candidate.1 == cur.1 && candidate.2 < cur.2) {
                Some(candidate)
            } else {
                Some(cur)
            }
        }
    }
}

/// One direct market conversion `from_asset -> to_asset`: a directed GGG leg first, then a Scout
/// spread pair (reciprocal when the held asset is its quote). Multihop pairs are ignored.
fn direct_bridge_rate(
    market: &[MarketPair],
    from_asset: &str,
    to_asset: &str,
) -> Option<(f64, String)> {
    let mut ggg: Option<(f64, f64, &str)> = None;
    let mut scout: Option<(f64, f64, &str)> = None;
    for pair in market {
        if pair.kind != "spread" {
            continue;
        }
        let source = pair.source.to_ascii_uppercase();
        if source.contains("GGG") {
            for leg in &pair.legs {
                if !leg.have_asset.eq_ignore_ascii_case(from_asset)
                    || !leg.want_asset.eq_ignore_ascii_case(to_asset)
                {
                    continue;
                }
                let rate = leg.effective_ratio;
                if !rate.is_finite() || rate <= 0.0 {
                    continue;
                }
                ggg =
                    better_bridge_candidate(ggg, (rate, pair.hourly_volume_div, pair.id.as_str()));
            }
        } else if source.contains("SCOUT") {
            let rate = if pair.base_asset.eq_ignore_ascii_case(from_asset)
                && pair.quote_asset.eq_ignore_ascii_case(to_asset)
            {
                pair.vwap_rate
            } else if pair.base_asset.eq_ignore_ascii_case(to_asset)
                && pair.quote_asset.eq_ignore_ascii_case(from_asset)
            {
                if pair.vwap_rate > 0.0 {
                    1.0 / pair.vwap_rate
                } else {
                    0.0
                }
            } else {
                continue;
            };
            if !rate.is_finite() || rate <= 0.0 {
                continue;
            }
            scout =
                better_bridge_candidate(scout, (rate, pair.hourly_volume_div, pair.id.as_str()));
        }
    }
    ggg.map(|(rate, _, _)| (rate, "GGG_1H".to_string()))
        .or_else(|| scout.map(|(rate, _, _)| (rate, "SCOUT".to_string())))
}

fn rgb_to_jpeg_data_url(img: &RgbImage, quality: u8) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
    encoder
        .encode_image(img)
        .map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(format!("data:image/jpeg;base64,{}", BASE64.encode(&bytes)))
}

fn build_discord_preview_json(
    cfg: &AppConfig,
    opps: &[MarketPair],
    sources: &[SourceHealth],
) -> Value {
    let preview = build_board_embed(&cfg.league, opps, sources);
    let rows: Vec<Value> = opps
        .iter()
        .take(8)
        .map(|p| {
            json!({
                "pair": format!("{} / {}", p.base_name, p.quote_name),
                "spreadPct": p.spread_pct,
                "source": p.source,
                "volumeDiv": p.hourly_volume_div,
                "winratePct": p.winrate_pct,
            })
        })
        .collect();
    json!({
        "title": preview.title,
        "league": cfg.league,
        "updatedMs": Utc::now().timestamp_millis(),
        "messageId": cfg.discord_message_id,
        "channelId": cfg.discord_channel_id,
        "rows": rows,
        "footer": preview.footer,
    })
}

impl AppState {
    pub fn init(
        data_dir_override: Option<&str>,
        dist_dir: Option<PathBuf>,
    ) -> Result<Arc<Self>, String> {
        let paths = DataPaths::resolve(data_dir_override)?;
        let _guard = init_logging(&paths.logs_dir);
        let db = Database::open(&paths.db_path, &paths.backups_dir)?;
        let secrets = SecretStore::open_or_init(&paths.secrets_path)?;
        let cfg = db.load_config()?;

        // Hydrate icon registry from SQLite
        let mut reg = IconHashRegistry::new();
        if let Ok(rows) = db.load_icon_hashes() {
            for r in rows {
                reg.upsert(crate::icon_hash::IconHashEntry {
                    asset_id: r.asset_id,
                    display_name: r.display_name,
                    phash_hex: r.phash_hex,
                    icon_url: r.icon_url,
                });
            }
        }

        // Hydrate multi-asset ledger from SQLite
        let mut ledger = LedgerEngine::new();
        if let (Ok(bals), Ok(jrn)) = (db.load_wallet_balances(), db.load_journal_entries(200)) {
            let balances = bals
                .into_iter()
                .map(|b| crate::ledger::AssetBalance {
                    asset_id: b.asset_id,
                    display_name: b.display_name,
                    free_qty: b.free_qty,
                    locked_qty: b.locked_qty,
                    avg_cost_ex: b.avg_cost_ex,
                    total_cost_ex: b.total_cost_ex,
                })
                .collect();
            let journal = jrn
                .into_iter()
                .map(|j| crate::ledger::JournalEntry {
                    id: j.id,
                    timestamp_ms: j.timestamp_ms,
                    kind: j.kind,
                    spent_asset: if j.spent_asset.is_empty() {
                        None
                    } else {
                        Some(j.spent_asset)
                    },
                    spent_qty: j.spent_qty,
                    received_asset: if j.received_asset.is_empty() {
                        None
                    } else {
                        Some(j.received_asset)
                    },
                    received_qty: j.received_qty,
                    realized_pnl_ex: 0.0,
                    note: j.note,
                })
                .collect();
            ledger.restore_state(balances, journal, 0.0);
        }

        let ocr = try_load_ocr_engine();

        Ok(Arc::new(Self {
            paths,
            config: Mutex::new(cfg),
            db: Mutex::new(db),
            secrets: Mutex::new(secrets),
            icon_registry: Mutex::new(reg),
            ledger: Mutex::new(ledger),
            ocr: Mutex::new(ocr),
            market: MarketFetcher::new(),
            opportunities: Mutex::new(Vec::new()),
            source_health: Mutex::new(Vec::new()),
            available_leagues: Mutex::new(default_leagues()),
            currency_catalog: Mutex::new(default_currency_catalog()),
            session_active: Mutex::new(false),
            exchange_auto_awake: AtomicBool::new(false),
            exchange_scan: Mutex::new(()),
            pinned_book: Mutex::new(None),
            pathways: Mutex::new(Vec::new()),
            trade_plan: Mutex::new(None),
            divine_to_exalt: Mutex::new(150.0),
            chaos_to_exalt: Mutex::new(4.0),
            scan_history: Mutex::new(Vec::new()),
            last_slots: Mutex::new(Vec::new()),
            alt_tooltip_active: Mutex::new(false),
            calibration: Mutex::new(CalibrationStatePayload::default()),
            overlay_dismissed: Mutex::new(false),
            last_alt_scan_ms: Mutex::new(0),
            bridge_session: Mutex::new(WalletBridgeSession::default()),
            bridge_lock: Mutex::new(()),
            market_refresh_lock: tokio::sync::Mutex::new(()),
            bridge_market: Mutex::new((String::new(), Vec::new())),
            wallet_scroll_active: Arc::new(AtomicBool::new(false)),
            wallet_scroll_status: Mutex::new(WalletScrollScanStatus::default()),
            wallet_scroll_results: Mutex::new(Vec::new()),
            dist_dir,
        }))
    }

    pub fn persist_ledger_to_db(&self, summary: &WalletSummary) {
        let mut db = self.db.lock().unwrap();
        let now_ms = Utc::now().timestamp_millis();
        let rows: Vec<crate::storage::WalletBalanceRow> = summary
            .balances
            .iter()
            .map(|b| crate::storage::WalletBalanceRow {
                asset_id: b.asset_id.clone(),
                display_name: b.display_name.clone(),
                free_qty: b.free_qty,
                locked_qty: b.locked_qty,
                avg_cost_ex: b.avg_cost_ex,
                total_cost_ex: b.total_cost_ex,
                updated_at: now_ms,
            })
            .collect();
        let _ = db.save_wallet_balances(&rows);
        for j in summary.journal.iter().take(25) {
            let _ = db.insert_journal_entry(&crate::storage::JournalEntryRow {
                id: j.id.clone(),
                timestamp_ms: j.timestamp_ms,
                kind: j.kind.clone(),
                spent_asset: j.spent_asset.clone().unwrap_or_default(),
                spent_qty: j.spent_qty,
                received_asset: j.received_asset.clone().unwrap_or_default(),
                received_qty: j.received_qty,
                note: j.note.clone(),
            });
        }
    }

    pub fn build_snapshot_value(&self) -> Value {
        let cfg = self.config.lock().unwrap().clone();
        let sec = self.secrets.lock().unwrap().status();
        let db_guard = self.db.lock().unwrap();
        let db_size = std::fs::metadata(&self.paths.db_path)
            .map(|m| m.len())
            .unwrap_or(0);
        let backups: Vec<Value> = self
            .paths
            .list_backups()
            .into_iter()
            .map(|b| {
                json!({
                    "filename": b.file_name,
                    "sizeBytes": b.size_bytes,
                    "createdMs": b.modified_ms,
                })
            })
            .collect();
        let schema_version = db_guard.schema_version().unwrap_or(1);
        drop(db_guard);

        let wallet = self.ledger.lock().unwrap().summary();
        let pinned_book = self.pinned_book.lock().unwrap().clone();
        let pathways = self.pathways.lock().unwrap().clone();
        let trade_plan = self.trade_plan.lock().unwrap().clone();
        let divine_to_exalt = *self.divine_to_exalt.lock().unwrap();
        let chaos_to_exalt = *self.chaos_to_exalt.lock().unwrap();
        let scan_history = self.scan_history.lock().unwrap().clone();
        let active_slots = self.last_slots.lock().unwrap().clone();
        let alt_tooltip_active = *self.alt_tooltip_active.lock().unwrap();
        let mut opps = self.opportunities.lock().unwrap().clone();
        crate::market::enrich_pairs_with_budget(
            &mut opps, cfg.budget_amount, &cfg.budget_currency,
            divine_to_exalt, chaos_to_exalt, cfg.gold_cap, &wallet.balances,
        );
        let sources = self.source_health.lock().unwrap().clone();
        let leagues = self.available_leagues.lock().unwrap().clone();
        let catalog = self.currency_catalog.lock().unwrap().clone();
        let session_active = *self.session_active.lock().unwrap();
        let icon_hashes = self.icon_registry.lock().unwrap().entries().to_vec();
        let discord_preview = build_discord_preview_json(&cfg, &opps, &sources);
        let wallet_bridge = self.build_wallet_bridge_snapshot(Utc::now().timestamp_millis());
        let poe_bounds = find_poe2_client_bounds();
        let vb = get_virtual_screen_bounds();

        json!({
            "config": cfg,
            "secrets": {
                "hasDiscordToken": sec.has_discord_token,
                "hasDiscordWebhook": sec.has_discord_webhook,
                "hasAiApiKey": sec.has_ai_api_key,
                "mcpBearerTokenPreview": sec.mcp_bearer_token_preview,
                "hubAccessTokenPreview": sec.hub_access_token_preview,
            },
            "storage": {
                "isPortable": self.paths.is_portable,
                "dataDir": self.paths.root.to_string_lossy(),
                "logsDir": self.paths.logs_dir.to_string_lossy(),
                "dbPath": self.paths.db_path.to_string_lossy(),
                "schemaVersion": schema_version,
                "journalMode": "WAL",
                "dbSizeBytes": db_size,
                "backups": backups,
            },
            "runtime": {
                "version": CURRENT_VERSION,
                "singleInstanceActive": true,
                "pid": std::process::id(),
                "poe2Attached": poe_bounds.is_some(),
                "windowWidth": poe_bounds.map(|b| b.w).unwrap_or(vb.w),
                "windowHeight": poe_bounds.map(|b| b.h).unwrap_or(vb.h),
                "dpiScale": 1.0,
            },
            "pinnedBook": pinned_book,
            "pathways": pathways,
            "tradePlan": trade_plan,
            "walletBridge": wallet_bridge,
            "divineToExalt": divine_to_exalt,
            "chaosToExalt": chaos_to_exalt,
            "scanHistory": scan_history,
            "slots": active_slots,
            "altTooltipActive": alt_tooltip_active,
            "wallet": wallet,
            "opportunities": opps,
            "sourceHealth": sources,
            "availableLeagues": leagues,
            "currencyCatalog": catalog,
            "sessionActive": session_active,
            "discordPreview": discord_preview,
            "iconHashes": icon_hashes,
        })
    }

    pub fn build_mcp_snapshot(&self) -> McpSnapshot {
        let cfg = self.config.lock().unwrap().clone();
        let wallet = self.ledger.lock().unwrap().summary();
        let slots = self.last_slots.lock().unwrap().clone();
        let opps = self.opportunities.lock().unwrap().clone();
        let mut books = self.scan_history.lock().unwrap().clone();
        if let Some(pinned) = self.pinned_book.lock().unwrap().clone() {
            if !books.iter().any(|b| b.id == pinned.id) {
                books.insert(0, pinned);
            }
        }
        McpSnapshot {
            league: cfg.league,
            updated_at_ms: Utc::now().timestamp_millis(),
            live_order_books: books
                .into_iter()
                .filter_map(|b| serde_json::to_value(b).ok())
                .collect(),
            portfolio_ledger: serde_json::to_value(wallet).unwrap_or(Value::Null),
            active_exchange_slots: slots
                .into_iter()
                .filter_map(|s| serde_json::to_value(s).ok())
                .collect(),
            market_opportunities: opps
                .into_iter()
                .filter_map(|o| serde_json::to_value(o).ok())
                .collect(),
        }
    }

    pub fn build_overlay_payload(&self) -> OverlayPayload {
        let cfg = self.config.lock().unwrap().clone();
        let pinned = self.pinned_book.lock().unwrap().clone();
        let pathways = self.pathways.lock().unwrap().clone();
        let trade_plan = self.trade_plan.lock().unwrap().clone();
        let alt_paused = *self.alt_tooltip_active.lock().unwrap();
        let dismissed = *self.overlay_dismissed.lock().unwrap();
        let last_scan = *self.last_alt_scan_ms.lock().unwrap();
        let now_ms = Utc::now().timestamp_millis();
        let sticky = cfg.hud_sticky || cfg.hud_linger_secs == 0;
        let within_linger = sticky
            || (last_scan > 0 && (now_ms - last_scan) <= (cfg.hud_linger_secs as i64) * 1000);
        let scroll_status = self.wallet_scroll_status.lock().unwrap().clone();
        let wallet_scroll = if scroll_status.active || scroll_status.phase == "merging" {
            Some(scroll_status)
        } else {
            None
        };

        OverlayPayload {
            visible: !dismissed && pinned.is_some() && within_linger,
            alt_held: is_alt_held(),
            alt_paused,
            session_awake: if cfg.exchange_auto_wake {
                self.exchange_auto_awake.load(Ordering::Relaxed)
                    || (*self.session_active.lock().unwrap() && find_poe2_client_bounds().is_some())
            } else {
                find_poe2_client_bounds().is_some()
            },
            linger_secs: cfg.hud_linger_secs,
            sticky,
            pinned_book: pinned,
            pathways,
            trade_plan,
            wallet_scroll,
        }
    }

    pub fn recompute_pinned_trade_plan(&self) -> Option<TradePlan> {
        let book = self.pinned_book.lock().unwrap().clone()?;
        let cfg = self.config.lock().unwrap().clone();
        let div_ex = *self.divine_to_exalt.lock().unwrap();
        let chaos_ex = *self.chaos_to_exalt.lock().unwrap();
        let held_have = self
            .ledger
            .lock()
            .unwrap()
            .balance_of(&book.have_asset)
            .map(|b| b.free_qty)
            .filter(|q| *q > 0.0);
        let budget = held_have.unwrap_or(cfg.budget_amount);
        let budget_curr = if held_have.is_some() {
            book.have_asset.clone()
        } else {
            cfg.budget_currency.clone()
        };
        let slope = self.slope_for_book(&book);
        let plan = build_trade_plan(
            &book,
            &cfg.flip_strategy,
            budget,
            &budget_curr,
            div_ex,
            chaos_ex,
            slope,
            cfg.gold_cap,
        );
        *self.trade_plan.lock().unwrap() = plan.clone();
        plan
    }

    pub async fn refresh_leagues_internal(&self) -> Vec<LeagueInfo> {
        match self.market.fetch_leagues().await {
            Ok(leagues) if !leagues.is_empty() => {
                *self.available_leagues.lock().unwrap() = leagues.clone();
                leagues
            }
            _ => self.available_leagues.lock().unwrap().clone(),
        }
    }

    pub async fn refresh_market_internal(
        &self,
    ) -> Result<(Vec<MarketPair>, Vec<SourceHealth>), String> {
        let _refresh = self.market_refresh_lock.lock().await;
        let league = self.config.lock().unwrap().league.clone();
        let bundle = self.market.fetch_raw_bundles(&league).await;
        let balances = self.ledger.lock().unwrap().summary().balances;
        let mut res = {
            let mut db = self.db.lock().unwrap();
            self.market
                .finalize_refresh_for_wallet(&league, bundle, Some(&mut db), &balances)
        };
        let cfg = self.config.lock().unwrap();
        if cfg.league != league {
            return Err("League changed during market refresh".to_string());
        }
        if res.divine_to_exalt > 0.0 {
            *self.divine_to_exalt.lock().unwrap() = res.divine_to_exalt;
        }
        if res.chaos_to_exalt > 0.0 {
            *self.chaos_to_exalt.lock().unwrap() = res.chaos_to_exalt;
        }
        crate::market::enrich_pairs_with_budget(
            &mut res.pairs,
            cfg.budget_amount,
            &cfg.budget_currency,
            res.divine_to_exalt,
            res.chaos_to_exalt,
            cfg.gold_cap,
            &balances,
        );
        *self.opportunities.lock().unwrap() = res.pairs.clone();
        *self.source_health.lock().unwrap() = res.sources.clone();
        *self.bridge_market.lock().unwrap() = (league.clone(), res.bridge_market_pairs.clone());
        if !res.catalog_items.is_empty() {
            *self.currency_catalog.lock().unwrap() = res.catalog_items.clone();
        }
        {
            let mut ledger = self.ledger.lock().unwrap();
            if res.divine_to_exalt > 0.0 {
                ledger.set_ex_per_div(res.divine_to_exalt);
            }
            for item in &res.catalog_items {
                if item.price_ex > 0.0 {
                    ledger.set_asset_price_ex(&item.asset_id, item.price_ex);
                }
            }
        }
        Ok((res.pairs, res.sources))
    }

    pub fn build_pinned_market_book(&self, pair: &MarketPair) -> (LiveOrderBook, Vec<FlipPathway>) {
        let mut available = Vec::new();
        let mut competing = Vec::new();
        if pair.low_rate > 0.0 && pair.high_rate > 0.0 {
            let stock = (pair.hourly_volume_div.max(10.0) * 10.0).round() as i64;
            available.push(crate::ocr_onnx::TierPayload {
                left: 1.0,
                right: pair.high_rate,
                stock,
                is_tail: false,
                bbox: None,
            });
            competing.push(crate::ocr_onnx::TierPayload {
                left: 1.0,
                right: pair.low_rate,
                stock,
                is_tail: false,
                bbox: None,
            });
        }
        let book = LiveOrderBook {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp_ms: Utc::now().timestamp_millis(),
            want_asset: pair.base_asset.clone(),
            have_asset: pair.quote_asset.clone(),
            want_name: Some(pair.base_name.clone()),
            have_name: Some(pair.quote_name.clone()),
            want_icon_url: pair.base_icon_url.clone(),
            have_icon_url: pair.quote_icon_url.clone(),
            market_ratio: pair.vwap_rate,
            available,
            competing,
            is_live: false,
        };
        let held_have = self
            .ledger
            .lock()
            .unwrap()
            .balance_of(&book.have_asset)
            .map(|b| b.free_qty)
            .filter(|q| *q > 0.0)
            .unwrap_or(100.0);
        let pathways = solve_live_book_pathways(&book, held_have, Some(pair.vwap_rate));
        (book, pathways)
    }

    /// Capture, then routing. Capture and OCR happen before `bridge_lock`; only the commit is
    /// guarded, and `allow_proof` is true for the Alt edge alone.
    pub fn rescan_live_ratio_internal(&self, allow_proof: bool) -> Result<Value, String> {
        let cfg = self.config.lock().unwrap().clone();
        let armed_at_capture = self.bridge_session.lock().unwrap().armed.clone();
        let pin_pair_at_capture = self.pinned_book.lock().unwrap().as_ref().map(book_pair_key);

        // Use one frame for the book and both labels, including when a saved
        // calibration refers to a different client position or UI scale.
        let full_client = Some(capture_region_rgb(resolve_capture_target(
            &cfg.capture_display_id,
        )?)?);
        let panel = full_client.as_ref().and_then(|img| {
            let panel = find_exchange_panel(img)?;
            Some((img, panel))
        });
        let alt_override = cfg
            .alt_box
            .as_ref()
            .map(to_screen_rect)
            .filter(|r| r.is_valid());
        let auto = panel.filter(|(img, panel)| {
            (cfg.auto_anchor || alt_override.is_none()) && has_alt_tooltip_overlap(img, *panel)
        });
        let img = if let Some((full_img, panel)) = auto {
            alt_tooltip_rect(panel)
                .crop_from(full_img)
                .ok_or("The exchange tooltip is outside the capture.")?
        } else if let Some(rect) = alt_override {
            capture_region_rgb(rect)?
        } else {
            return Err(
                "Market Ratio tooltip not detected. Open Currency Exchange and hold Alt.".into(),
            );
        };

        let mut ocr_guard = self.ocr.lock().unwrap();
        if ocr_guard.is_none() {
            *ocr_guard = try_load_ocr_engine();
        }
        let eng = ocr_guard.as_mut().ok_or_else(|| {
            "ONNX OCR models not loaded (place models in models/ or build with embed-models)."
                .to_string()
        })?;
        let boxes = eng.scan_rgb(&img, 1.0)?;
        let parsed = parse_order_book(&boxes);
        let (want_raw, have_raw) = if let Some((full_img, panel)) = auto {
            let want = top_want_rect(panel)
                .crop_from(full_img)
                .and_then(|crop| eng.scan_label(&crop));
            let have = top_have_rect(panel)
                .crop_from(full_img)
                .and_then(|crop| eng.scan_label(&crop));
            (want, have)
        } else {
            let mut read_label =
                |calibration: Option<RectOverride>, roi: fn(ScreenRect) -> ScreenRect| {
                    if calibration.is_some() {
                        ocr_label_text(eng, calibration)
                    } else if let Some((img, panel)) = panel {
                        let crop = roi(panel).crop_from(img)?;
                        eng.scan_label(&crop)
                    } else {
                        None
                    }
                };
            (
                read_label(cfg.want_box, top_want_rect),
                read_label(cfg.have_box, top_have_rect),
            )
        };
        drop(ocr_guard);

        let _guard = self.bridge_lock.lock().unwrap();
        let armed_now = self.bridge_session.lock().unwrap().armed.clone();
        let pin_pair_now = self.pinned_book.lock().unwrap().as_ref().map(book_pair_key);
        if armed_now != armed_at_capture || pin_pair_now != pin_pair_at_capture {
            return Ok(self.live_update_value(Some(
                "Scan discarded: the live target changed during capture.".to_string(),
            )));
        }

        let usable = order_book_usable(&parsed);
        let now_ms = Utc::now().timestamp_millis();

        if allow_proof {
            if let Some((from, to)) = armed_at_capture {
                let same_pair = have_raw
                    .as_deref()
                    .map(|raw| self.identity_matches(&from, raw))
                    .unwrap_or(false)
                    && want_raw
                        .as_deref()
                        .map(|raw| self.identity_matches(&to, raw))
                        .unwrap_or(false);
                if same_pair && usable {
                    let proof = LiveOrderBook {
                        id: uuid::Uuid::new_v4().to_string(),
                        timestamp_ms: now_ms,
                        want_icon_url: self.asset_icon_url(&to),
                        have_icon_url: self.asset_icon_url(&from),
                        want_name: Some(self.asset_display_name(&to)),
                        have_name: Some(self.asset_display_name(&from)),
                        want_asset: to.clone(),
                        have_asset: from.clone(),
                        market_ratio: parsed
                            .available
                            .first()
                            .map(|t| if t.left > 0.0 { t.right / t.left } else { 0.0 })
                            .unwrap_or(0.0),
                        available: parsed.available,
                        competing: parsed.competing,
                        is_live: true,
                    };
                    {
                        let mut session = self.bridge_session.lock().unwrap();
                        session
                            .quotes
                            .insert((from.to_ascii_lowercase(), to.to_ascii_lowercase()), proof);
                        session.armed = None;
                    }
                    return Ok(self.live_update_value(Some("Bridge quote verified.".to_string())));
                }
                return Ok(self.live_update_value(Some(format!(
                    "Bridge proof not accepted. Read I Have: {:?}, I Want: {:?}; usable tiers: {}. Scan the requested pair or cancel.",
                    have_raw, want_raw, usable
                ))));
            }
        }

        let (Some(want), Some(have)) = (
            want_raw.as_deref().and_then(|raw| self.identify_asset(raw)),
            have_raw.as_deref().and_then(|raw| self.identify_asset(raw)),
        ) else {
            return Ok(self.live_update_value(Some(format!(
                "Scan ignored: I Have and I Want could not both be identified (read {:?} and {:?}).",
                have_raw, want_raw
            ))));
        };
        if !usable {
            return Ok(self.live_update_value(Some(format!(
                "Scan ignored: the Market Ratio has no usable trade tiers ({} OCR boxes, {} available, {} competing).",
                boxes.len(), parsed.available.len(), parsed.competing.len()
            ))));
        }

        let (want_asset, want_name) = want;
        let (have_asset, have_name) = have;
        let book = LiveOrderBook {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp_ms: now_ms,
            want_icon_url: self.asset_icon_url(&want_asset),
            have_icon_url: self.asset_icon_url(&have_asset),
            want_asset,
            have_asset,
            want_name: Some(want_name),
            have_name: Some(have_name),
            market_ratio: parsed
                .available
                .first()
                .map(|t| if t.left > 0.0 { t.right / t.left } else { 0.0 })
                .unwrap_or(0.0),
            available: parsed.available,
            competing: parsed.competing,
            is_live: true,
        };

        if pin_pair_now.is_none() || pin_pair_now.as_ref() == Some(&book_pair_key(&book)) {
            self.commit_pinned_book(book);
            return Ok(self.live_update_value(None));
        }

        {
            let mut hist = self.scan_history.lock().unwrap();
            hist.insert(0, book);
            hist.truncate(20);
        }
        Ok(self.live_update_value(Some(
            "Scan saved to history; pinned pair unchanged.".to_string(),
        )))
    }

    fn commit_pinned_book(&self, book: LiveOrderBook) {
        let held_have = self
            .ledger
            .lock()
            .unwrap()
            .balance_of(&book.have_asset)
            .map(|b| b.free_qty)
            .unwrap_or(100.0)
            .max(10.0);
        let pathways = solve_live_book_pathways(&book, held_have, None);
        *self.pinned_book.lock().unwrap() = Some(book.clone());
        *self.pathways.lock().unwrap() = pathways;
        *self.overlay_dismissed.lock().unwrap() = false;
        *self.last_alt_scan_ms.lock().unwrap() = book.timestamp_ms;
        self.recompute_pinned_trade_plan();
        let mut hist = self.scan_history.lock().unwrap();
        hist.insert(0, book);
        hist.truncate(20);
    }

    /// Shared live payload for events, Tauri commands and HTTP actions.
    pub fn live_update_value(&self, scan_message: Option<String>) -> Value {
        let pinned_book = self.pinned_book.lock().unwrap().clone();
        let pathways = self.pathways.lock().unwrap().clone();
        let trade_plan = self.trade_plan.lock().unwrap().clone();
        let scan_history = self.scan_history.lock().unwrap().clone();
        let wallet_bridge = self.build_wallet_bridge_snapshot(Utc::now().timestamp_millis());
        json!({
            "pinnedBook": pinned_book,
            "pathways": pathways,
            "tradePlan": trade_plan,
            "scanHistory": scan_history,
            "walletBridge": wallet_bridge,
            "scanMessage": scan_message,
        })
    }

    /// Explicit pin (Market Board / History). Caller holds `bridge_lock`.
    pub fn pin_book_internal(&self, book: LiveOrderBook, pathways: Vec<FlipPathway>) -> Value {
        let prev_pair = self.pinned_book.lock().unwrap().as_ref().map(book_pair_key);
        let next_pair = book_pair_key(&book);
        *self.pinned_book.lock().unwrap() = Some(book);
        *self.pathways.lock().unwrap() = pathways;
        if prev_pair.as_ref() != Some(&next_pair) {
            let mut session = self.bridge_session.lock().unwrap();
            session.armed = None;
            session.quotes.clear();
        }
        self.recompute_pinned_trade_plan();
        self.live_update_value(None)
    }

    /// League switch drops every session-only bridge artefact.
    pub fn clear_bridge_for_league(&self) {
        let mut session = self.bridge_session.lock().unwrap();
        session.selected.clear();
        session.armed = None;
        session.quotes.clear();
        *self.bridge_market.lock().unwrap() = (String::new(), Vec::new());
    }

    fn catalog_entry(&self, asset_id: &str) -> Option<CurrencyCatalogItem> {
        self.currency_catalog
            .lock()
            .unwrap()
            .iter()
            .find(|c| c.asset_id.eq_ignore_ascii_case(asset_id))
            .cloned()
    }

    fn asset_display_name(&self, asset_id: &str) -> String {
        if let Some(entry) = self.catalog_entry(asset_id) {
            return entry.display_name;
        }
        let ledger_name = self
            .ledger
            .lock()
            .unwrap()
            .balance_of(asset_id)
            .map(|b| b.display_name.clone())
            .filter(|n| !n.is_empty());
        ledger_name.unwrap_or_else(|| crate::market::humanize_asset_id(asset_id))
    }

    fn asset_icon_url(&self, asset_id: &str) -> Option<String> {
        if let Some(icon) = self.catalog_entry(asset_id).and_then(|c| c.icon_url) {
            return Some(icon);
        }
        self.opportunities.lock().unwrap().iter().find_map(|p| {
            if p.base_asset.eq_ignore_ascii_case(asset_id) {
                p.base_icon_url.clone()
            } else if p.quote_asset.eq_ignore_ascii_case(asset_id) {
                p.quote_icon_url.clone()
            } else {
                None
            }
        })
    }

    /// Catalog and market/ledger identities, one entry per case-insensitive asset id.
    fn identity_entries(&self) -> Vec<(String, String)> {
        let mut by_id: BTreeMap<String, (String, String)> = BTreeMap::new();
        {
            let catalog = self.currency_catalog.lock().unwrap();
            for c in catalog.iter() {
                insert_identity(&mut by_id, &c.asset_id, &c.display_name);
            }
        }
        {
            let ledger = self.ledger.lock().unwrap();
            for b in ledger.summary().balances.iter() {
                insert_identity(&mut by_id, &b.asset_id, &b.display_name);
            }
        }
        {
            let opps = self.opportunities.lock().unwrap();
            for p in opps.iter() {
                insert_identity(&mut by_id, &p.base_asset, &p.base_name);
                insert_identity(&mut by_id, &p.quote_asset, &p.quote_name);
            }
        }
        by_id.into_values().collect()
    }

    /// Stable identity for one OCR'd label: exact trimmed id, then a unique normalized full name,
    /// then the normalized underlying id. Ambiguity resolves to `None`, never to a guess.
    fn identify_asset(&self, raw_text: &str) -> Option<(String, String)> {
        let entries = self.identity_entries();
        let cleaned = clean_currency_label(raw_text);
        for probe in [raw_text.trim(), cleaned.trim()] {
            if probe.is_empty() {
                continue;
            }
            if let Some(hit) = entries
                .iter()
                .find(|(id, _)| id.eq_ignore_ascii_case(probe))
            {
                return Some(hit.clone());
            }
        }
        for probe in [cleaned.as_str(), raw_text] {
            let wanted = normalize_identity_name(probe);
            if wanted.is_empty() {
                continue;
            }
            let hits: Vec<&(String, String)> = entries
                .iter()
                .filter(|(_, name)| normalize_identity_name(name) == wanted)
                .collect();
            match hits.as_slice() {
                [only] => return Some((*only).clone()),
                [] => {}
                _ => return None,
            }
        }
        let wanted_id = normalize_identity_name(raw_text);
        if !wanted_id.is_empty() {
            let hits: Vec<&(String, String)> = entries
                .iter()
                .filter(|(id, _)| normalize_identity_name(id) == wanted_id)
                .collect();
            if let [only] = hits.as_slice() {
                return Some((*only).clone());
            }
        }
        None
    }

    /// Every accepted normalized label for one asset id (its stable id, display name and aliases).
    fn asset_alias_set(&self, asset_id: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let key = asset_id.trim();
        if key.is_empty() {
            return out;
        }
        out.insert(normalize_identity_name(key));
        for (id, name) in self.identity_entries() {
            if id.eq_ignore_ascii_case(key) {
                out.insert(normalize_identity_name(&id));
                out.insert(normalize_identity_name(&name));
            }
        }
        out.remove("");
        out
    }

    /// Proof matching runs on the pre-fuzzy label only: a fuzzy guess cannot authenticate a pair.
    fn identity_matches(&self, asset_id: &str, raw_text: &str) -> bool {
        let aliases = self.asset_alias_set(asset_id);
        if aliases.is_empty() {
            return false;
        }
        let label = normalize_identity_name(&cleanup_currency_label(raw_text));
        !label.is_empty() && aliases.contains(&label)
    }

    fn slope_for_book(&self, book: &LiveOrderBook) -> Option<f64> {
        self.opportunities
            .lock()
            .unwrap()
            .iter()
            .find(|o| {
                (o.base_asset == book.want_asset && o.quote_asset == book.have_asset)
                    || (o.base_asset == book.have_asset && o.quote_asset == book.want_asset)
            })
            .map(|o| o.slope_24h_pct)
    }

    /// One comparison row per selected funding asset. Never mutates the ledger, the pin or the
    /// main trade plan, and never blends several funding assets into one budget.
    pub fn build_wallet_bridge_snapshot(&self, now_ms: i64) -> WalletBridgeSnapshot {
        let session = self.bridge_session.lock().unwrap().clone();
        let pin = self.pinned_book.lock().unwrap().clone();
        let cfg = self.config.lock().unwrap().clone();
        let balances = self.ledger.lock().unwrap().summary().balances;
        let div_ex = *self.divine_to_exalt.lock().unwrap();
        let chaos_ex = *self.chaos_to_exalt.lock().unwrap();
        let market = {
            let guard = self.bridge_market.lock().unwrap();
            if guard.0 == cfg.league {
                guard.1.clone()
            } else {
                Vec::new()
            }
        };

        let selected_asset_ids: Vec<String> = session.selected.iter().cloned().collect();
        let armed = session
            .armed
            .clone()
            .map(|(from_asset, to_asset)| WalletBridgeArm {
                from_asset,
                to_asset,
            });
        let mut rows = Vec::new();
        let Some(pin) = pin else {
            return WalletBridgeSnapshot {
                selected_asset_ids,
                armed,
                rows,
            };
        };

        let ttl_ms = cfg.bridge_proof_ttl_minutes.clamp(1, 60) as i64 * 60_000;
        let input_free = balances
            .iter()
            .find(|b| b.asset_id.eq_ignore_ascii_case(&pin.have_asset))
            .map(|b| b.free_qty.floor().max(0.0))
            .unwrap_or(0.0);
        let slope = self.slope_for_book(&pin);
        let baseline_plan = build_trade_plan(
            &pin,
            &cfg.flip_strategy,
            input_free,
            &pin.have_asset,
            div_ex,
            chaos_ex,
            slope,
            cfg.gold_cap,
        );
        let round_trip_usable = baseline_plan.is_some();
        let to_name = pin
            .have_name
            .clone()
            .unwrap_or_else(|| self.asset_display_name(&pin.have_asset));

        for asset_id in selected_asset_ids.iter() {
            let balance = balances
                .iter()
                .find(|b| b.asset_id.eq_ignore_ascii_case(asset_id));
            let free = balance.map(|b| b.free_qty).unwrap_or(0.0);
            let mut row = WalletBridgeRow {
                from_asset: asset_id.clone(),
                from_name: balance
                    .map(|b| b.display_name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| self.asset_display_name(asset_id)),
                to_asset: pin.have_asset.clone(),
                to_name: to_name.clone(),
                source: None,
                proof_at_ms: None,
                budget_added: 0,
                baseline_profit: 0.0,
                funded_profit: 0.0,
                incremental_profit: 0.0,
                bridge_gold: 0,
                message: None,
            };

            let quote_key = (
                asset_id.to_ascii_lowercase(),
                pin.have_asset.to_ascii_lowercase(),
            );
            let quote = session.quotes.get(&quote_key).cloned();
            let fresh_proof = quote.as_ref().filter(|q| {
                let age = now_ms - q.timestamp_ms;
                age >= 0 && age < ttl_ms
            });
            let stale_proof = quote.as_ref().filter(|q| {
                let age = now_ms - q.timestamp_ms;
                age < 0 || age >= ttl_ms
            });

            let mut added = 0u64;
            let mut gold = 0u64;
            if let Some(proof) = fresh_proof {
                let (_spent, received) = fill_bridge(proof, free.floor().max(0.0) as u64);
                if received > 0 {
                    added = received;
                    gold = estimate_poe2_gold_fee(&pin.have_asset, received);
                    row.source = Some("LIVE".to_string());
                    row.proof_at_ms = Some(proof.timestamp_ms);
                } else {
                    row.message = Some("Live depth cannot fund this bridge.".to_string());
                }
            } else if let Some((rate, market_source)) =
                direct_bridge_rate(&market, asset_id, &pin.have_asset)
            {
                let converted = (free.floor().max(0.0) * rate).floor();
                if converted.is_finite() && converted >= 1.0 {
                    added = converted as u64;
                    row.source = Some(market_source);
                    if let Some(stale) = stale_proof {
                        let age_min = ((now_ms - stale.timestamp_ms).max(0) / 60_000) as i64;
                        row.message = Some(format!(
                            "Stale proof · {age_min}m ago; using market estimate."
                        ));
                    }
                } else {
                    row.message = Some("No executable bridge estimate.".to_string());
                }
            } else {
                row.message = Some("No executable bridge estimate.".to_string());
            }
            row.budget_added = added;

            if !round_trip_usable {
                row.message =
                    Some("Pin has no usable round-trip book; no profit comparison.".to_string());
            } else if row.source.is_some() {
                let baseline = baseline_plan
                    .as_ref()
                    .map(|p| p.budget_profit_quote)
                    .unwrap_or(0.0);
                let funded = build_trade_plan(
                    &pin,
                    &cfg.flip_strategy,
                    input_free + added as f64,
                    &pin.have_asset,
                    div_ex,
                    chaos_ex,
                    slope,
                    cfg.gold_cap,
                );
                let reversed = funded
                    .as_ref()
                    .map(|p| p.reversed_orientation)
                    .unwrap_or(false)
                    || baseline_plan
                        .as_ref()
                        .map(|p| p.reversed_orientation)
                        .unwrap_or(false);
                if reversed {
                    row.message = Some(
                        "Flip uses the other input. Scan and pin the reversed pair.".to_string(),
                    );
                } else if let Some(plan) = funded {
                    row.baseline_profit = baseline;
                    row.funded_profit = plan.budget_profit_quote;
                    let delta = plan.budget_profit_quote - baseline;
                    if delta > 0.0 {
                        row.incremental_profit = delta;
                        row.bridge_gold = gold;
                    } else {
                        row.message = Some("No improvement".to_string());
                    }
                }
            }
            rows.push(row);
        }

        WalletBridgeSnapshot {
            selected_asset_ids,
            armed,
            rows,
        }
    }

    /// `toggle` selects/deselects a free-balance asset, `arm` waits for an Alt proof of the
    /// selected funding asset → pinned input, `cancel` only clears the arm.
    pub fn set_wallet_bridge_internal(
        &self,
        action: &str,
        asset_id: Option<&str>,
    ) -> Result<Value, String> {
        let _guard = self.bridge_lock.lock().unwrap();
        let now_ms = Utc::now().timestamp_millis();
        match action {
            "toggle" => {
                let id = asset_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "toggle requires an assetId".to_string())?;
                let pin = self.pinned_book.lock().unwrap().clone().ok_or_else(|| {
                    "Pin a live target before selecting bridge funding.".to_string()
                })?;
                if id.eq_ignore_ascii_case(&pin.have_asset) {
                    return Err("The pinned input currency cannot fund its own bridge.".to_string());
                }
                let free = self
                    .ledger
                    .lock()
                    .unwrap()
                    .balance_of(id)
                    .map(|b| b.free_qty)
                    .unwrap_or(0.0);
                if free < 1.0 {
                    return Err(format!("{id} has no free whole unit to bridge."));
                }
                let mut session = self.bridge_session.lock().unwrap();
                let existing = session
                    .selected
                    .iter()
                    .find(|s| s.eq_ignore_ascii_case(id))
                    .cloned();
                match existing {
                    Some(existing) => {
                        session.selected.remove(&existing);
                        if session
                            .armed
                            .as_ref()
                            .is_some_and(|(from, _)| from.eq_ignore_ascii_case(&existing))
                        {
                            session.armed = None;
                        }
                    }
                    None => {
                        session.selected.insert(id.to_string());
                    }
                }
            }
            "arm" => {
                let pin =
                    self.pinned_book.lock().unwrap().clone().ok_or_else(|| {
                        "Pin a live target before arming a bridge proof.".to_string()
                    })?;
                let cfg = self.config.lock().unwrap().clone();
                let have_ok = cfg
                    .have_box
                    .as_ref()
                    .map(|r| to_screen_rect(r).is_valid())
                    .unwrap_or(false);
                let want_ok = cfg
                    .want_box
                    .as_ref()
                    .map(|r| to_screen_rect(r).is_valid())
                    .unwrap_or(false);
                if !(have_ok && want_ok) {
                    return Err(
                        "Calibrate the I Have and I Want boxes before arming a bridge proof."
                            .to_string(),
                    );
                }
                let snapshot = self.build_wallet_bridge_snapshot(now_ms);
                let from = match snapshot.selected_asset_ids.as_slice() {
                    [only] => only.clone(),
                    [] => return Err("Select one funding asset to verify a bridge.".to_string()),
                    _ => {
                        return Err(
                            "Select exactly one funding asset to verify a bridge.".to_string()
                        )
                    }
                };
                let eligible = snapshot
                    .rows
                    .iter()
                    .find(|r| r.from_asset.eq_ignore_ascii_case(&from))
                    .is_some_and(|r| r.source.is_some() || r.proof_at_ms.is_some());
                if !eligible {
                    return Err("No market estimate or prior proof for this bridge.".to_string());
                }
                let mut session = self.bridge_session.lock().unwrap();
                session.armed = Some((from, pin.have_asset.clone()));
            }
            "cancel" => {
                self.bridge_session.lock().unwrap().armed = None;
            }
            other => return Err(format!("Unknown wallet bridge action: {other}")),
        }
        Ok(self.live_update_value(None))
    }

    pub fn scan_exchange_slots_internal(
        &self,
    ) -> Result<(Vec<ObservedSlot>, bool, WalletSummary), String> {
        let _scan = self.exchange_scan.lock().unwrap();
        let cfg = self.config.lock().unwrap().clone();
        let calibration = cfg
            .exchange_box
            .as_ref()
            .map(to_screen_rect)
            .filter(|r| r.is_valid());
        let auto = if cfg.auto_anchor || calibration.is_none() {
            let img = capture_region_rgb(resolve_capture_target(&cfg.capture_display_id)?)?;
            find_exchange_panel(&img).map(|panel| (img, panel))
        } else {
            None
        };
        let (img, anchor) = if let Some(found) = auto {
            found
        } else if let Some(rect) = calibration {
            let img = capture_region_rgb(rect)?;
            let anchor = anchor_from_image(&img);
            (img, anchor)
        } else {
            return Err("Currency Exchange panel not detected.".into());
        };
        if !anchor.is_valid() || anchor != anchor.clamp_to(img.width(), img.height()) {
            return Err("The full Currency Exchange panel is not visible.".into());
        }
        self.apply_exchange_scan(&img, anchor, None)
    }

    fn apply_exchange_scan(
        &self,
        img: &RgbImage,
        anchor: ScreenRect,
        auto_client: Option<ScreenRect>,
    ) -> Result<(Vec<ObservedSlot>, bool, WalletSummary), String> {
        let reg = self.icon_registry.lock().unwrap();
        let mut ocr_guard = self.ocr.lock().unwrap();
        if auto_client.is_some() && ocr_guard.is_none() {
            return Err("OCR models are unavailable.".into());
        }
        let frame = parse_anchored_exchange_frame(img, anchor, &reg, ocr_guard.as_mut());
        drop(reg);
        drop(ocr_guard);

        if let Some(client) = auto_client {
            if frame.alt_tooltip_active
                || is_alt_held()
                || focused_poe2_client_bounds() != Some(client)
                || !self.config.lock().unwrap().exchange_auto_wake
                || *self.session_active.lock().unwrap()
                || self.wallet_scroll_active.load(Ordering::Relaxed)
            {
                return Err("Automatic exchange scan paused.".into());
            }
        }
        let mut ledger = self.ledger.lock().unwrap();
        let _delta = ledger.apply_frame(&frame, Utc::now().timestamp_millis());
        let wallet = ledger.summary();
        drop(ledger);

        self.persist_ledger_to_db(&wallet);
        *self.last_slots.lock().unwrap() = frame.slots.clone();
        *self.alt_tooltip_active.lock().unwrap() = frame.alt_tooltip_active;

        Ok((frame.slots, frame.alt_tooltip_active, wallet))
    }

    fn poll_exchange_auto_wake(
        &self,
        wake: &mut ExchangeAutoWake,
    ) -> Option<(Vec<ObservedSlot>, bool, WalletSummary)> {
        let Some(client) = focused_poe2_client_bounds() else {
            *wake = ExchangeAutoWake::default();
            return None;
        };
        let _scan = self.exchange_scan.try_lock().ok()?;
        let (img, anchor) = wake.capture_board(client)?;
        if has_alt_tooltip_overlap(&img, anchor) {
            wake.last_seen = None;
            return None;
        }
        let fingerprint = exchange_board_fingerprint(&img, anchor);
        if !wake.needs_scan(fingerprint) {
            return None;
        }
        let result = self.apply_exchange_scan(&img, anchor, Some(client)).ok()?;
        wake.last_scanned = Some(fingerprint);
        Some(result)
    }

    pub async fn render_board_previews_internal(&self) -> Result<(String, String), String> {
        let cfg = self.config.lock().unwrap().clone();
        let opps = self.opportunities.lock().unwrap().clone();
        let sources = self.source_health.lock().unwrap().clone();
        let div_ex = self.ledger.lock().unwrap().price_ex_of("divine").max(1.0);

        let ggg_pairs: Vec<MarketPair> = opps
            .iter()
            .filter(|p| p.source.to_uppercase().contains("GGG"))
            .cloned()
            .collect();
        let scout_pairs: Vec<MarketPair> = opps
            .iter()
            .filter(|p| p.source.to_uppercase().contains("SCOUT"))
            .cloned()
            .collect();

        let icons = prefetch_board_icons(&opps, &self.paths.icons_cache_dir).await;
        let ggg_png = render_market_board_png(
            "GGG OFFICIAL  •  LIMIT & VWAP",
            "Hourly Exchange Digest",
            &cfg.league,
            &ggg_pairs,
            &sources,
            div_ex,
            &icons,
        )?;
        let scout_png = render_market_board_png(
            "POE2SCOUT  •  INTRA-HOUR PULSE",
            "Live SnapshotPairs",
            &cfg.league,
            &scout_pairs,
            &sources,
            div_ex,
            &icons,
        )?;

        Ok((
            format!("data:image/png;base64,{}", BASE64.encode(&ggg_png)),
            format!("data:image/png;base64,{}", BASE64.encode(&scout_png)),
        ))
    }
}

impl ServiceBridge for AppState {
    fn health_json(&self) -> BoxFuture<'_, Value> {
        Box::pin(async {
            json!({
                "status": "ok",
                "version": CURRENT_VERSION,
                "mode": self.config.lock().unwrap().server_mode,
            })
        })
    }

    fn snapshot_json(&self) -> BoxFuture<'_, Value> {
        Box::pin(async { self.build_snapshot_value() })
    }

    fn mcp_snapshot(&self) -> BoxFuture<'_, McpSnapshot> {
        Box::pin(async { self.build_mcp_snapshot() })
    }

    fn market_opportunities(&self) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async {
            let opps = self.opportunities.lock().unwrap().clone();
            Ok(json!({ "opportunities": opps }))
        })
    }

    fn refresh_market(&self) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async {
            let (opps, health) = self.refresh_market_internal().await?;
            let catalog = self.currency_catalog.lock().unwrap().clone();
            Ok(json!({
                "opportunities": opps,
                "sourceHealth": health,
                "currencyCatalog": catalog
            }))
        })
    }

    fn get_live_books(&self) -> BoxFuture<'_, Result<Vec<Value>, String>> {
        Box::pin(async {
            let hist = self.scan_history.lock().unwrap().clone();
            Ok(hist
                .into_iter()
                .filter_map(|b| serde_json::to_value(b).ok())
                .collect())
        })
    }

    fn push_live_book(&self, book_val: Value) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async move {
            let book: LiveOrderBook = serde_json::from_value(book_val.clone())
                .map_err(|e| format!("Invalid LiveOrderBook payload: {e}"))?;
            // Remote pushes are history-only once a target is pinned: they never satisfy a bridge
            // proof and never replace the pin.
            let _guard = self.bridge_lock.lock().unwrap();
            if self.pinned_book.lock().unwrap().is_none() {
                let pathways = solve_live_book_pathways(&book, 100.0, None);
                *self.pinned_book.lock().unwrap() = Some(book.clone());
                *self.pathways.lock().unwrap() = pathways;
            }
            let mut hist = self.scan_history.lock().unwrap();
            hist.insert(0, book);
            hist.truncate(20);
            Ok(book_val)
        })
    }

    fn ai_chat(
        &self,
        req: AdvisorChatRequest,
    ) -> BoxFuture<'_, Result<AdvisorChatResponse, String>> {
        Box::pin(async move {
            let cfg = self.config.lock().unwrap().clone();
            let key = self
                .secrets
                .lock()
                .unwrap()
                .ai_api_key()
                .map(|s| s.to_string());
            let snap = self.build_mcp_snapshot();
            send_ai_advisor_chat(&cfg, key.as_deref(), &req, &snap).await
        })
    }

    fn is_browser_ai_chat_allowed(&self) -> bool {
        self.config.lock().unwrap().allow_browser_ai_chat
    }

    fn is_mcp_enabled(&self) -> bool {
        self.config.lock().unwrap().mcp_enabled
    }

    fn verify_mcp_token(&self, token: &str) -> bool {
        self.secrets.lock().unwrap().mcp_bearer_token() == token
    }

    fn verify_hub_token(&self, token: &str) -> bool {
        self.secrets.lock().unwrap().hub_access_token() == token
    }

    fn dist_dir(&self) -> Option<PathBuf> {
        self.dist_dir.clone()
    }

    fn api_action(&self, action: &str, body: Value) -> BoxFuture<'_, Result<Value, String>> {
        let action = action.to_string();
        Box::pin(async move {
            match action.as_str() {
                "live_rescan" => self.rescan_live_ratio_internal(false),
                "live_pin" => {
                    let book_id = body.get("bookId").and_then(|v| v.as_str()).unwrap_or("");
                    let found = self
                        .scan_history
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|b| b.id == book_id)
                        .cloned()
                        .ok_or_else(|| "Book not found".to_string())?;
                    let pathways = solve_live_book_pathways(&found, 100.0, None);
                    let guard = self.bridge_lock.lock().unwrap();
                    let payload = self.pin_book_internal(found, pathways);
                    drop(guard);
                    Ok(payload)
                }
                "market_pin" => {
                    let pair_id = body.get("pairId").and_then(|v| v.as_str()).unwrap_or("");
                    let pair = self
                        .opportunities
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|p| p.id == pair_id)
                        .cloned()
                        .ok_or_else(|| "Market pair not found".to_string())?;
                    let (book, pathways) = self.build_pinned_market_book(&pair);
                    let guard = self.bridge_lock.lock().unwrap();
                    let payload = self.pin_book_internal(book, pathways);
                    drop(guard);
                    Ok(payload)
                }
                "wallet_bridge" => {
                    let action = body.get("action").and_then(|v| v.as_str()).unwrap_or("");
                    let asset_id = body.get("assetId").and_then(|v| v.as_str());
                    self.set_wallet_bridge_internal(action, asset_id)
                }
                "exchange_scan" => {
                    let (slots, alt_active, wallet) = self.scan_exchange_slots_internal()?;
                    Ok(json!({ "slots": slots, "altTooltipActive": alt_active, "wallet": wallet }))
                }
                "wallet_scan_picker" => tokio::task::block_in_place(|| -> Result<Value, String> {
                    let target_rect =
                        resolve_capture_target(&self.config.lock().unwrap().capture_display_id)?;
                    let img = capture_region_rgb(target_rect)?;
                    if is_image_mostly_black(&img) {
                        return Err(
                            "Captured a black frame — switch PoE 2 to Windowed Fullscreen and try again."
                                .to_string(),
                        );
                    }
                    let reg = self.icon_registry.lock().unwrap();
                    let mut ocr_guard = self.ocr.lock().unwrap();
                    if ocr_guard.is_none() {
                        *ocr_guard = try_load_ocr_engine();
                    }
                    if ocr_guard.is_none() {
                        let reason = resolve_models_dir("")
                            .err()
                            .unwrap_or_else(|| "ONNX OCR engine failed to initialize".to_string());
                        return Err(format!("ONNX OCR models not loaded: {reason}"));
                    }
                    let candidates = scan_picker_from_image(&img, &reg, ocr_guard.as_mut());
                    Ok(serde_json::to_value(candidates).unwrap_or(json!([])))
                }),
                "wallet_seed" => {
                    let seeds_arr = body
                        .get("seeds")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let tuples: Vec<(String, String, f64)> = seeds_arr
                        .iter()
                        .filter_map(|item| {
                            Some((
                                item.get("assetId")?.as_str()?.to_string(),
                                item.get("displayName")?.as_str()?.to_string(),
                                item.get("freeQty")?.as_f64()?,
                            ))
                        })
                        .collect();
                    let summary = {
                        let mut ledger = self.ledger.lock().unwrap();
                        ledger.seed_wallet_balances(tuples);
                        ledger.summary()
                    };
                    self.persist_ledger_to_db(&summary);
                    Ok(serde_json::to_value(summary).unwrap_or(Value::Null))
                }
                "wallet_balance" => {
                    let asset_id = body.get("assetId").and_then(|v| v.as_str()).unwrap_or("");
                    let display_name = body
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let free_qty = body.get("freeQty").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let locked_qty = body.get("lockedQty").and_then(|v| v.as_f64());
                    let avg_cost_ex = body.get("avgCostEx").and_then(|v| v.as_f64());
                    let summary = {
                        let mut ledger = self.ledger.lock().unwrap();
                        ledger.set_balance_full(
                            asset_id,
                            display_name,
                            free_qty,
                            locked_qty,
                            avg_cost_ex,
                            Utc::now().timestamp_millis(),
                        );
                        ledger.summary()
                    };
                    self.persist_ledger_to_db(&summary);
                    Ok(serde_json::to_value(summary).unwrap_or(Value::Null))
                }
                "session_toggle" => {
                    let active = body
                        .get("active")
                        .and_then(|v| v.as_bool())
                        .unwrap_or_else(|| !*self.session_active.lock().unwrap());
                    *self.session_active.lock().unwrap() = active;
                    Ok(json!({ "sessionActive": active }))
                }
                "discord_post" => {
                    let cfg = self.config.lock().unwrap().clone();
                    let opps = self.opportunities.lock().unwrap().clone();
                    let sources = self.source_health.lock().unwrap().clone();
                    let secrets_clone = self.secrets.lock().unwrap().clone();
                    let div_ex = self.ledger.lock().unwrap().price_ex_of("divine").max(1.0);
                    let res = publish_board(
                        &cfg,
                        &secrets_clone,
                        &opps,
                        &sources,
                        div_ex,
                        &self.paths.icons_cache_dir,
                        true,
                    )
                    .await?;
                    if let Some(ref mid) = res.message_id {
                        let mut cfg_mut = self.config.lock().unwrap();
                        cfg_mut.discord_message_id = mid.clone();
                        let _ = self.db.lock().unwrap().save_config(&cfg_mut);
                    }
                    Ok(json!({
                        "messageId": res.message_id.unwrap_or_default(),
                        "status": if res.posted { "posted" } else { res.skipped_reason.as_deref().unwrap_or("skipped") }
                    }))
                }
                "discord_board_png" => {
                    let (ggg_url, scout_url) = self.render_board_previews_internal().await?;
                    Ok(json!({
                        "gggDataUrl": ggg_url,
                        "scoutDataUrl": scout_url,
                    }))
                }
                "diag_snapshot" => {
                    let label = body
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or("manual");
                    let img = capture_fullscreen_rgb()?;
                    let path = save_debug_png(&img, &self.paths.debug_snapshots_dir, label)?;
                    Ok(json!({ "path": path.to_string_lossy() }))
                }
                "save_config" => {
                    let next: AppConfig = serde_json::from_value(body)
                        .map_err(|e| format!("Invalid AppConfig: {e}"))?;
                    validate_bridge_ttl(&next)?;
                    let league_changed = next.league != self.config.lock().unwrap().league;
                    self.db.lock().unwrap().save_config(&next)?;
                    *self.config.lock().unwrap() = next.clone();
                    if league_changed {
                        self.clear_bridge_for_league();
                    }
                    let div_ex = *self.divine_to_exalt.lock().unwrap();
                    let chaos_ex = *self.chaos_to_exalt.lock().unwrap();
                    let balances = self.ledger.lock().unwrap().summary().balances;
                    crate::market::enrich_pairs_with_budget(
                        &mut self.opportunities.lock().unwrap(),
                        next.budget_amount,
                        &next.budget_currency,
                        div_ex,
                        chaos_ex,
                        next.gold_cap,
                        &balances,
                    );
                    self.recompute_pinned_trade_plan();
                    Ok(serde_json::to_value(next).unwrap_or(Value::Null))
                }
                "save_secret" => {
                    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
                    let value = body
                        .get("value")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let mut upd = SecretUpdate::default();
                    match key {
                        "discord_token" => upd.discord_token = Some(value),
                        "discord_webhook_url" => upd.discord_webhook_url = Some(value),
                        "ai_api_key" => upd.ai_api_key = Some(value),
                        _ => return Err(format!("Unsupported secret key '{key}'")),
                    }
                    let mut sec = self.secrets.lock().unwrap();
                    let st = sec.update(upd)?;
                    Ok(serde_json::to_value(st).unwrap_or(Value::Null))
                }
                "updates_check" => {
                    let pre = body
                        .get("includePrerelease")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let info = check_github_release(CURRENT_VERSION, pre).await?;
                    Ok(json!({
                        "currentVersion": info.current_version,
                        "latestVersion": info.latest_version,
                        "updateAvailable": info.has_update,
                        "isPrerelease": info.is_prerelease,
                        "releaseUrl": info.html_url,
                        "downloadUrl": info.download_url,
                        "expectedSha256": info.expected_sha256,
                        "releaseNotes": info.release_notes,
                    }))
                }
                "verify_backup" => {
                    let filename = body.get("filename").and_then(|v| v.as_str()).unwrap_or("");
                    let path = self.paths.backups_dir.join(filename);
                    let msg = verify_sqlite_backup(&path)?;
                    Ok(json!({ "ok": true, "message": msg }))
                }
                "ai_models" => {
                    let cfg = self.config.lock().unwrap().clone();
                    let key = self
                        .secrets
                        .lock()
                        .unwrap()
                        .ai_api_key()
                        .map(|s| s.to_string());
                    let models = fetch_provider_models(&cfg, key.as_deref()).await?;
                    let ids: Vec<String> = models.into_iter().map(|m| m.id).collect();
                    Ok(serde_json::to_value(ids).unwrap_or(json!([])))
                }
                "ai_test" => {
                    let cfg = self.config.lock().unwrap().clone();
                    let key = self
                        .secrets
                        .lock()
                        .unwrap()
                        .ai_api_key()
                        .map(|s| s.to_string());
                    let res = test_provider_connection(&cfg, key.as_deref()).await;
                    Ok(json!({
                        "ok": res.ok,
                        "latencyMs": res.latency_ms,
                        "message": res.message,
                    }))
                }
                "mcp_config" => {
                    let port = self.config.lock().unwrap().hub_port;
                    let token = self.secrets.lock().unwrap().mcp_bearer_token().to_string();
                    let cfg_json = generate_mcp_client_config(port, &token);
                    Ok(json!({ "configJson": cfg_json }))
                }
                "market_leagues" => {
                    let leagues = self.refresh_leagues_internal().await;
                    Ok(serde_json::to_value(leagues).unwrap_or(json!([])))
                }
                "market_simulate" => {
                    let legs: Vec<RouteLegInput> =
                        serde_json::from_value(body.get("legs").cloned().unwrap_or(json!([])))
                            .map_err(|e| format!("Invalid legs: {e}"))?;
                    let budget_amount = body
                        .get("budgetAmount")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(100.0);
                    let budget_currency = body
                        .get("budgetCurrency")
                        .and_then(|v| v.as_str())
                        .unwrap_or("exalted");
                    let div_ex = *self.divine_to_exalt.lock().unwrap();
                    let chaos_ex = *self.chaos_to_exalt.lock().unwrap();
                    let plan = simulate_route_execution(
                        &legs,
                        budget_amount,
                        budget_currency,
                        div_ex,
                        chaos_ex,
                        self.config.lock().unwrap().gold_cap,
                    );
                    Ok(serde_json::to_value(plan).unwrap_or(Value::Null))
                }
                "market_history" => {
                    let pair_id = body.get("pairId").and_then(|v| v.as_str()).unwrap_or("");
                    let league = self.config.lock().unwrap().league.clone();
                    let since_ms = Utc::now().timestamp_millis() - 48 * 3600 * 1000;
                    let pts = self
                        .db
                        .lock()
                        .unwrap()
                        .load_pair_history(&league, pair_id, since_ms)?;
                    Ok(serde_json::to_value(pts).unwrap_or(json!([])))
                }
                "live_recompute" => {
                    if let Some(strat) = body.get("strategy").and_then(|v| v.as_str()) {
                        let mut cfg = self.config.lock().unwrap();
                        cfg.flip_strategy = strat.to_string();
                        let _ = self.db.lock().unwrap().save_config(&cfg);
                    }
                    let plan = self.recompute_pinned_trade_plan();
                    let pathways = self.pathways.lock().unwrap().clone();
                    Ok(json!({ "tradePlan": plan, "pathways": pathways }))
                }
                "wallet_log_trade" => {
                    let spent_asset = body
                        .get("spentAsset")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let spent_name = body
                        .get("spentName")
                        .and_then(|v| v.as_str())
                        .unwrap_or(spent_asset);
                    let spent_qty = body.get("spentQty").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let received_asset = body
                        .get("receivedAsset")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let received_name = body
                        .get("receivedName")
                        .and_then(|v| v.as_str())
                        .unwrap_or(received_asset);
                    let received_qty = body
                        .get("receivedQty")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let note = body
                        .get("note")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Manual Live Pathway trade");
                    let summary = {
                        let mut ledger = self.ledger.lock().unwrap();
                        ledger.record_manual_trade(
                            spent_asset,
                            spent_name,
                            spent_qty,
                            received_asset,
                            received_name,
                            received_qty,
                            note,
                            Utc::now().timestamp_millis(),
                        );
                        ledger.summary()
                    };
                    self.persist_ledger_to_db(&summary);
                    Ok(serde_json::to_value(summary).unwrap_or(Value::Null))
                }
                _ => Err(format!("Unknown action '{action}'")),
            }
        })
    }
}

// ---- Tauri IPC Commands (matching src/lib/api.ts 1-to-1) ----

#[tauri::command]
fn get_app_snapshot(state: State<'_, Arc<AppState>>) -> Value {
    state.build_snapshot_value()
}

#[tauri::command]
fn rescan_live_ratio(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let payload = state.rescan_live_ratio_internal(false)?;
    let _ = app.emit("live-scan-update", &payload);
    let ov_payload = state.build_overlay_payload();
    sync_overlay_window(&app, state.inner(), &ov_payload);
    let _ = app.emit("overlay-update", ov_payload);
    Ok(payload)
}

#[tauri::command]
fn pin_live_book(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    book_id: String,
) -> Result<Value, String> {
    let found = state
        .scan_history
        .lock()
        .unwrap()
        .iter()
        .find(|b| b.id == book_id)
        .cloned()
        .ok_or_else(|| "Live book not found".to_string())?;
    let pathways = solve_live_book_pathways(&found, 100.0, None);
    let guard = state.bridge_lock.lock().unwrap();
    let payload = state.pin_book_internal(found, pathways);
    drop(guard);
    let _ = app.emit("live-scan-update", &payload);
    let ov_payload = state.build_overlay_payload();
    sync_overlay_window(&app, state.inner(), &ov_payload);
    let _ = app.emit("overlay-update", ov_payload);
    Ok(payload)
}

#[tauri::command]
fn pin_market_pair(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    pair_id: String,
) -> Result<Value, String> {
    let pair = state
        .opportunities
        .lock()
        .unwrap()
        .iter()
        .find(|p| p.id == pair_id)
        .cloned()
        .ok_or_else(|| "Market pair not found".to_string())?;
    let (book, pathways) = state.build_pinned_market_book(&pair);
    let guard = state.bridge_lock.lock().unwrap();
    let payload = state.pin_book_internal(book, pathways);
    drop(guard);
    let _ = app.emit("live-scan-update", &payload);
    let ov_payload = state.build_overlay_payload();
    sync_overlay_window(&app, state.inner(), &ov_payload);
    let _ = app.emit("overlay-update", ov_payload);
    Ok(payload)
}

#[tauri::command]
fn set_wallet_bridge(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    action: String,
    asset_id: Option<String>,
) -> Result<Value, String> {
    let payload = state.set_wallet_bridge_internal(&action, asset_id.as_deref())?;
    let _ = app.emit("live-scan-update", &payload);
    Ok(payload)
}

#[tauri::command]
fn scan_exchange_slots(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let (slots, alt_active, wallet) = state.scan_exchange_slots_internal()?;
    let payload = json!({ "slots": slots, "altTooltipActive": alt_active, "wallet": wallet });
    let _ = app.emit("ledger-update", &payload);
    Ok(payload)
}

#[tauri::command]
async fn scan_i_have_picker(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<WalletSeedCandidate>, String> {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.minimize();
    }
    tokio::time::sleep(Duration::from_millis(80)).await;

    let target_rect = resolve_capture_target(&state.config.lock().unwrap().capture_display_id)?;
    let capture_res = tokio::task::spawn_blocking(move || capture_region_rgb(target_rect))
        .await
        .map_err(|e| format!("Capture task failed: {e}"))
        .and_then(|inner| inner);

    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }

    let img = capture_res?;
    if is_image_mostly_black(&img) {
        return Err(
            "Captured a black frame — switch PoE 2 to Windowed Fullscreen and try again."
                .to_string(),
        );
    }

    let state_bg = Arc::clone(state.inner());
    tokio::task::spawn_blocking(move || -> Result<Vec<WalletSeedCandidate>, String> {
        let reg = state_bg.icon_registry.lock().unwrap();
        let mut ocr_guard = state_bg.ocr.lock().unwrap();
        if ocr_guard.is_none() {
            *ocr_guard = try_load_ocr_engine();
        }
        if ocr_guard.is_none() {
            let reason = resolve_models_dir("")
                .err()
                .unwrap_or_else(|| "ONNX OCR engine failed to initialize".to_string());
            return Err(format!("ONNX OCR models not loaded: {reason}"));
        }
        Ok(scan_picker_from_image(&img, &reg, ocr_guard.as_mut()))
    })
    .await
    .map_err(|e| format!("OCR task failed: {e}"))?
}

fn start_wallet_scroll_scan_internal(
    app: AppHandle,
    state: Arc<AppState>,
    minimize_main: bool,
) -> WalletScrollScanStatus {
    if state.wallet_scroll_active.swap(true, Ordering::SeqCst) {
        return state.wallet_scroll_status.lock().unwrap().clone();
    }

    if minimize_main {
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.minimize();
        }
    }

    state.wallet_scroll_results.lock().unwrap().clear();
    let initial = WalletScrollScanStatus {
        active: true,
        phase: "capturing".to_string(),
        pages_captured: 0,
        pages_processed: 0,
        items_found: 0,
        message: "Scroll slowly through I Have — press F7 when done".to_string(),
    };
    *state.wallet_scroll_status.lock().unwrap() = initial.clone();
    let ov_init = state.build_overlay_payload();
    sync_overlay_window(&app, &state, &ov_init);
    let _ = app.emit("wallet-scroll-update", &initial);
    let _ = app.emit("overlay-update", ov_init);

    let (tx, rx) = mpsc::channel::<RgbImage>();

    // Background OCR worker thread: processes each captured scroll keyframe while player keeps scrolling.
    let app_ocr = app.clone();
    let state_ocr = Arc::clone(&state);
    std::thread::spawn(move || {
        let mut frames: Vec<Vec<WalletSeedCandidate>> = Vec::new();
        while let Ok(img) = rx.recv() {
            let cards = {
                let reg = state_ocr.icon_registry.lock().unwrap();
                let mut ocr_guard = state_ocr.ocr.lock().unwrap();
                if ocr_guard.is_none() {
                    *ocr_guard = try_load_ocr_engine();
                }
                scan_picker_from_image(&img, &reg, ocr_guard.as_mut())
            };
            frames.push(cards);
            let merged_so_far = merge_wallet_scan_frames(&frames);
            let st = {
                let mut guard = state_ocr.wallet_scroll_status.lock().unwrap();
                guard.pages_processed = frames.len();
                guard.items_found = merged_so_far.len();
                guard.clone()
            };
            let _ = app_ocr.emit("wallet-scroll-update", &st);
            let _ = app_ocr.emit("overlay-update", state_ocr.build_overlay_payload());
        }

        let merged = merge_wallet_scan_frames(&frames);
        *state_ocr.wallet_scroll_results.lock().unwrap() = merged.clone();
        let final_status = {
            let mut guard = state_ocr.wallet_scroll_status.lock().unwrap();
            guard.active = false;
            guard.phase = "done".to_string();
            guard.pages_processed = frames.len();
            guard.items_found = merged.len();
            guard.message = format!(
                "Captured {} page(s) — {} owned currencies merged.",
                guard.pages_captured,
                merged.len()
            );
            guard.clone()
        };
        let ov_done = state_ocr.build_overlay_payload();
        sync_overlay_window(&app_ocr, &state_ocr, &ov_done);
        let _ = app_ocr.emit("overlay-update", ov_done);
        let _ = app_ocr.emit("wallet-scroll-update", &final_status);
        let _ = app_ocr.emit(
            "wallet-scroll-complete",
            json!({
                "candidates": merged,
                "pagesCaptured": final_status.pages_captured,
                "pagesProcessed": final_status.pages_processed,
            }),
        );
        if let Some(main_win) = app_ocr.get_webview_window("main") {
            let _ = main_win.unminimize();
            let _ = main_win.show();
            let _ = main_win.set_focus();
        }
    });

    // Fast settled-keyframe capture thread (150ms poll, <1ms thumbnail diff; zero synthetic input).
    let app_cap = app.clone();
    let state_cap = Arc::clone(&state);
    std::thread::spawn(move || {
        if minimize_main {
            std::thread::sleep(Duration::from_millis(160));
        }
        const MAX_PAGES: usize = 25;
        const SETTLE_DIFF_MAX: f32 = 2.5;
        const NEW_PAGE_DIFF_MIN: f32 = 6.0;

        let mut prev_thumb: Option<Vec<u8>> = None;
        let mut last_captured_thumb: Option<Vec<u8>> = None;
        let mut last_valid_img: Option<RgbImage> = None;
        let mut stable_ticks: u32 = 0;
        let mut pages: usize = 0;

        while state_cap.wallet_scroll_active.load(Ordering::Relaxed) && pages < MAX_PAGES {
            if let Ok(img) =
                resolve_capture_target(&state_cap.config.lock().unwrap().capture_display_id)
                    .and_then(capture_region_rgb)
            {
                if !is_image_mostly_black(&img) {
                    if let Some(thumb) = viewport_thumbnail_luma(&img) {
                        let settled = prev_thumb
                            .as_ref()
                            .map(|p| thumbnail_mean_abs_diff(p, &thumb) <= SETTLE_DIFF_MAX)
                            .unwrap_or(true);
                        if settled {
                            stable_ticks = stable_ticks.saturating_add(1);
                        } else {
                            stable_ticks = 0;
                        }
                        prev_thumb = Some(thumb.clone());
                        last_valid_img = Some(img.clone());

                        let should_capture = match last_captured_thumb.as_ref() {
                            None => stable_ticks >= 1,
                            Some(last) => {
                                stable_ticks >= 2
                                    && thumbnail_mean_abs_diff(last, &thumb) >= NEW_PAGE_DIFF_MIN
                            }
                        };
                        if should_capture && tx.send(img).is_ok() {
                            pages += 1;
                            last_captured_thumb = Some(thumb);
                            stable_ticks = 0;
                            let st = {
                                let mut guard = state_cap.wallet_scroll_status.lock().unwrap();
                                guard.pages_captured = pages;
                                guard.clone()
                            };
                            let ov = state_cap.build_overlay_payload();
                            sync_overlay_window(&app_cap, &state_cap, &ov);
                            let _ = app_cap.emit("wallet-scroll-update", &st);
                            let _ = app_cap.emit("overlay-update", ov);
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(150));
        }

        // Flush final settled position if it moved since last captured keyframe.
        if pages < MAX_PAGES {
            if let (Some(final_img), Some(final_thumb)) = (last_valid_img, prev_thumb) {
                let changed = last_captured_thumb
                    .as_ref()
                    .map(|last| thumbnail_mean_abs_diff(last, &final_thumb) >= NEW_PAGE_DIFF_MIN)
                    .unwrap_or(true);
                if changed && tx.send(final_img).is_ok() {
                    pages += 1;
                    let mut guard = state_cap.wallet_scroll_status.lock().unwrap();
                    guard.pages_captured = pages;
                }
            }
        }

        state_cap
            .wallet_scroll_active
            .store(false, Ordering::SeqCst);
        let merging_st = {
            let mut guard = state_cap.wallet_scroll_status.lock().unwrap();
            guard.phase = "merging".to_string();
            guard.message = format!("Finishing OCR across {} page(s)...", guard.pages_captured);
            guard.clone()
        };
        let _ = app_cap.emit("wallet-scroll-update", &merging_st);
        let _ = app_cap.emit("overlay-update", state_cap.build_overlay_payload());
        drop(tx);
    });

    initial
}

fn stop_wallet_scroll_scan_internal(state: &AppState) -> WalletScrollScanStatus {
    state.wallet_scroll_active.store(false, Ordering::SeqCst);
    state.wallet_scroll_status.lock().unwrap().clone()
}

#[tauri::command]
fn start_wallet_scroll_scan(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> WalletScrollScanStatus {
    start_wallet_scroll_scan_internal(app, Arc::clone(state.inner()), true)
}

#[tauri::command]
fn stop_wallet_scroll_scan(state: State<'_, Arc<AppState>>) -> WalletScrollScanStatus {
    stop_wallet_scroll_scan_internal(state.inner())
}

#[tauri::command]
fn get_wallet_scroll_status(state: State<'_, Arc<AppState>>) -> WalletScrollScanStatus {
    state.wallet_scroll_status.lock().unwrap().clone()
}

#[tauri::command]
fn seed_wallet_balances(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    seeds: Vec<Value>,
) -> Result<WalletSummary, String> {
    let tuples: Vec<(String, String, f64)> = seeds
        .iter()
        .filter_map(|item| {
            Some((
                item.get("assetId")?.as_str()?.to_string(),
                item.get("displayName")?.as_str()?.to_string(),
                item.get("freeQty")?.as_f64()?,
            ))
        })
        .collect();
    let summary = {
        let mut ledger = state.ledger.lock().unwrap();
        ledger.seed_wallet_balances(tuples);
        ledger.summary()
    };
    state.persist_ledger_to_db(&summary);
    let slots = state.last_slots.lock().unwrap().clone();
    let alt = *state.alt_tooltip_active.lock().unwrap();
    let _ = app.emit(
        "ledger-update",
        json!({ "slots": slots, "altTooltipActive": alt, "wallet": summary }),
    );
    Ok(summary)
}

#[tauri::command]
fn update_wallet_balance(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    asset_id: String,
    display_name: String,
    free_qty: f64,
    locked_qty: Option<f64>,
    avg_cost_ex: Option<f64>,
) -> Result<WalletSummary, String> {
    let summary = {
        let mut ledger = state.ledger.lock().unwrap();
        ledger.set_balance_full(
            &asset_id,
            &display_name,
            free_qty,
            locked_qty,
            avg_cost_ex,
            Utc::now().timestamp_millis(),
        );
        ledger.summary()
    };
    state.persist_ledger_to_db(&summary);
    let slots = state.last_slots.lock().unwrap().clone();
    let alt = *state.alt_tooltip_active.lock().unwrap();
    let _ = app.emit(
        "ledger-update",
        json!({ "slots": slots, "altTooltipActive": alt, "wallet": summary }),
    );
    Ok(summary)
}

#[tauri::command]
fn delete_wallet_balance(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    asset_id: String,
) -> Result<WalletSummary, String> {
    let summary = {
        let mut ledger = state.ledger.lock().unwrap();
        ledger.remove_balance(&asset_id);
        ledger.summary()
    };
    state.db.lock().unwrap().delete_wallet_balance(&asset_id)?;
    let slots = state.last_slots.lock().unwrap().clone();
    let alt = *state.alt_tooltip_active.lock().unwrap();
    let _ = app.emit(
        "ledger-update",
        json!({ "slots": slots, "altTooltipActive": alt, "wallet": summary }),
    );
    Ok(summary)
}

#[tauri::command]
fn reset_ledger_all(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<WalletSummary, String> {
    let summary = {
        let mut ledger = state.ledger.lock().unwrap();
        ledger.reset_all();
        ledger.summary()
    };
    state.db.lock().unwrap().clear_ledger_all()?;
    let empty_slots: Vec<ObservedSlot> = Vec::new();
    *state.last_slots.lock().unwrap() = empty_slots.clone();
    let alt = *state.alt_tooltip_active.lock().unwrap();
    let _ = app.emit(
        "ledger-update",
        json!({ "slots": empty_slots, "altTooltipActive": alt, "wallet": summary }),
    );
    Ok(summary)
}

#[tauri::command]
fn toggle_trading_session(state: State<'_, Arc<AppState>>, active: bool) -> Value {
    *state.session_active.lock().unwrap() = active;
    json!({ "sessionActive": active })
}

#[tauri::command]
async fn refresh_market_feeds(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let (opps, sources) = state.refresh_market_internal().await?;
    let catalog = state.currency_catalog.lock().unwrap().clone();
    Ok(json!({
        "opportunities": opps,
        "sourceHealth": sources,
        "currencyCatalog": catalog
    }))
}

#[tauri::command]
async fn get_poe2_leagues(state: State<'_, Arc<AppState>>) -> Result<Vec<LeagueInfo>, String> {
    Ok(state.refresh_leagues_internal().await)
}

#[tauri::command]
async fn post_discord_board(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    state.api_action("discord_post", Value::Null).await
}

#[tauri::command]
async fn get_discord_board_previews(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    state.api_action("discord_board_png", Value::Null).await
}

fn position_overlay_rect(ov: &tauri::WebviewWindow, rect: ScreenRect) {
    let _ = ov.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
        x: rect.x,
        y: rect.y,
    }));
    let _ = ov.set_size(tauri::Size::Physical(tauri::PhysicalSize {
        width: rect.w.max(1) as u32,
        height: rect.h.max(1) as u32,
    }));
    #[cfg(windows)]
    if let Ok(hwnd) = ov.hwnd() {
        let _ = set_window_bounds_topmost(hwnd.0 as isize, rect);
    }
}

fn sync_overlay_window(app: &AppHandle, state: &AppState, payload: &OverlayPayload) {
    if state.calibration.lock().unwrap().active {
        return;
    }
    let dismissed = *state.overlay_dismissed.lock().unwrap();
    let scroll_active = payload
        .wallet_scroll
        .as_ref()
        .map(|s| s.active)
        .unwrap_or(false);
    let should_show = scroll_active
        || (!dismissed && (payload.visible || payload.session_awake || payload.alt_paused));
    let Some(ov) = app.get_webview_window("overlay") else {
        return;
    };
    if should_show {
        let Ok(hud_rect) = resolve_capture_target(&state.config.lock().unwrap().capture_display_id)
        else {
            let _ = ov.hide();
            return;
        };
        let _ = ov.set_ignore_cursor_events(true);
        #[cfg(windows)]
        if let Ok(hwnd) = ov.hwnd() {
            let _ = set_exclude_from_capture(hwnd.0 as isize);
            let _ = show_window_topmost_noactivate(hwnd.0 as isize, hud_rect);
        }
        #[cfg(not(windows))]
        {
            position_overlay_rect(&ov, hud_rect);
            let _ = ov.show();
        }
    } else {
        let _ = ov.hide();
    }
}

fn restore_after_calibration(app: &AppHandle, state: &Arc<AppState>) {
    let reset = CalibrationStatePayload::default();
    *state.calibration.lock().unwrap() = reset.clone();
    let overlay_visible = state.build_overlay_payload().visible;
    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.set_ignore_cursor_events(true);
        if !overlay_visible {
            let _ = win.hide();
        } else {
            if let Ok(hud_rect) =
                resolve_capture_target(&state.config.lock().unwrap().capture_display_id)
            {
                position_overlay_rect(&win, hud_rect);
            }
        }
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }
    let _ = app.emit_to("overlay", "calibration-state", &reset);
}

#[tauri::command]
fn get_capture_displays() -> Result<Vec<CaptureDisplay>, String> {
    capture::list_capture_displays()
}
#[tauri::command]
async fn start_calibration(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    target: String,
    delay_secs: Option<u64>,
) -> Result<CalibrationStatePayload, String> {
    let delay = delay_secs.unwrap_or_else(|| state.config.lock().unwrap().calibration_delay_secs);
    let capture_rect = resolve_capture_target(&state.config.lock().unwrap().capture_display_id)?;
    if delay > 0 {
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.minimize();
        }
        if let Some(ov) = app.get_webview_window("overlay") {
            position_overlay_rect(&ov, capture_rect);
            let _ = ov.set_ignore_cursor_events(true);
            let _ = ov.show();
        }
        for rem in (1..=delay).rev() {
            let cd = CalibrationStatePayload {
                active: true,
                phase: "countdown".to_string(),
                remaining_sec: rem,
                target: Some(target.clone()),
                background_data_url: None,
                origin_x: None,
                origin_y: None,
                screen_width: None,
                screen_height: None,
                is_black_frame: false,
            };
            *state.calibration.lock().unwrap() = cd.clone();
            let _ = app.emit_to("overlay", "calibration-state", &cd);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    if let Some(ov) = app.get_webview_window("overlay") {
        let _ = ov.hide();
    }
    tokio::time::sleep(Duration::from_millis(60)).await;

    let display_id = state.config.lock().unwrap().capture_display_id.clone();
    let capture_rect = match resolve_capture_target(&display_id) {
        Ok(rect) => rect,
        Err(err) => {
            restore_after_calibration(&app, state.inner());
            return Err(err);
        }
    };
    let capture_res = tokio::task::spawn_blocking(move || -> Result<(String, bool), String> {
        let img = capture_region_rgb(capture_rect)?;
        let is_black = is_image_mostly_black(&img);
        let data_url = rgb_to_jpeg_data_url(&img, 84)?;
        Ok((data_url, is_black))
    })
    .await
    .map_err(|e| format!("Capture task failed: {e}"))
    .and_then(|inner| inner);

    let (data_url, is_black_frame) = match capture_res {
        Ok(res) => res,
        Err(err) => {
            restore_after_calibration(&app, state.inner());
            return Err(err);
        }
    };

    let payload = CalibrationStatePayload {
        active: true,
        phase: "snip".to_string(),
        remaining_sec: 0,
        target: Some(target),
        background_data_url: Some(data_url),
        origin_x: Some(capture_rect.x),
        origin_y: Some(capture_rect.y),
        screen_width: Some(capture_rect.w),
        screen_height: Some(capture_rect.h),
        is_black_frame,
    };
    let lightweight_payload = CalibrationStatePayload {
        background_data_url: None,
        ..payload.clone()
    };
    *state.calibration.lock().unwrap() = payload.clone();
    if let Some(ov) = app.get_webview_window("overlay") {
        position_overlay_rect(&ov, capture_rect);
        let _ = ov.set_ignore_cursor_events(false);
        let _ = ov.show();
        let _ = ov.set_focus();
    }
    let _ = app.emit_to("overlay", "calibration-state", &payload);
    Ok(lightweight_payload)
}

#[tauri::command]
fn complete_calibration(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    target: String,
    rect: ScreenRect,
) -> Result<AppConfig, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    let ov = to_rect_override(rect);
    match target.as_str() {
        "exchangeBox" => cfg.exchange_box = Some(ov),
        "altBox" => cfg.alt_box = Some(ov),
        "wantBox" => cfg.want_box = Some(ov),
        "haveBox" => cfg.have_box = Some(ov),
        _ => {}
    }
    if let Err(err) = state.db.lock().unwrap().save_config(&cfg) {
        restore_after_calibration(&app, state.inner());
        return Err(err);
    }
    *state.config.lock().unwrap() = cfg.clone();
    let _ = app.emit_to("main", "config-update", &cfg);

    restore_after_calibration(&app, state.inner());
    Ok(cfg)
}

#[tauri::command]
fn cancel_calibration(app: AppHandle, state: State<'_, Arc<AppState>>) {
    restore_after_calibration(&app, state.inner());
}

#[tauri::command]
async fn simulate_execution(
    state: State<'_, Arc<AppState>>,
    legs: Vec<RouteLegInput>,
    budget_amount: f64,
    budget_currency: String,
) -> Result<Value, String> {
    state
        .api_action(
            "market_simulate",
            json!({ "legs": legs, "budgetAmount": budget_amount, "budgetCurrency": budget_currency }),
        )
        .await
}

#[tauri::command]
async fn get_pair_history(
    state: State<'_, Arc<AppState>>,
    pair_id: String,
) -> Result<Value, String> {
    state
        .api_action("market_history", json!({ "pairId": pair_id }))
        .await
}

#[tauri::command]
async fn log_manual_trade(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    spent_asset: String,
    spent_name: String,
    spent_qty: f64,
    received_asset: String,
    received_name: String,
    received_qty: f64,
    note: String,
) -> Result<Value, String> {
    let wallet = state
        .api_action(
            "wallet_log_trade",
            json!({
                "spentAsset": spent_asset,
                "spentName": spent_name,
                "spentQty": spent_qty,
                "receivedAsset": received_asset,
                "receivedName": received_name,
                "receivedQty": received_qty,
                "note": note,
            }),
        )
        .await?;
    let slots = state.last_slots.lock().unwrap().clone();
    let alt = *state.alt_tooltip_active.lock().unwrap();
    let _ = app.emit(
        "ledger-update",
        json!({ "slots": slots, "altTooltipActive": alt, "wallet": wallet }),
    );
    Ok(wallet)
}

#[tauri::command]
async fn recompute_live_plan(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    strategy: String,
) -> Result<Value, String> {
    let res = state
        .api_action("live_recompute", json!({ "strategy": strategy }))
        .await?;
    let ov_payload = state.build_overlay_payload();
    sync_overlay_window(&app, state.inner(), &ov_payload);
    let _ = app.emit("overlay-update", ov_payload);
    Ok(res)
}

#[tauri::command]
fn test_exchange_anchor(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let img = capture_fullscreen_rgb()?;
    let anchor = anchor_from_image(&img);
    let reg = state.icon_registry.lock().unwrap();
    let frame = parse_anchored_exchange_frame(&img, anchor, &reg, None);
    Ok(json!({
        "ok": anchor.is_valid(),
        "slotsDetected": frame.active_slot_count,
        "anchorRect": anchor,
        "message": format!("Anchored {}x{} ({} active slots)", anchor.w, anchor.h, frame.active_slot_count),
    }))
}

#[tauri::command]
async fn save_debug_snapshot(
    state: State<'_, Arc<AppState>>,
    label: String,
) -> Result<Value, String> {
    state
        .api_action("diag_snapshot", json!({ "label": label }))
        .await
}

#[tauri::command]
async fn save_config(
    state: State<'_, Arc<AppState>>,
    config: AppConfig,
) -> Result<AppConfig, String> {
    validate_bridge_ttl(&config)?;
    let league_changed = config.league != state.config.lock().unwrap().league;
    state.db.lock().unwrap().save_config(&config)?;
    *state.config.lock().unwrap() = config.clone();
    if league_changed {
        state.clear_bridge_for_league();
    }
    let div_ex = *state.divine_to_exalt.lock().unwrap();
    let chaos_ex = *state.chaos_to_exalt.lock().unwrap();
    let balances = state.ledger.lock().unwrap().summary().balances;
    crate::market::enrich_pairs_with_budget(
        &mut state.opportunities.lock().unwrap(),
        config.budget_amount,
        &config.budget_currency,
        div_ex,
        chaos_ex,
        config.gold_cap,
        &balances,
    );
    state.recompute_pinned_trade_plan();
    Ok(config)
}

#[tauri::command]
async fn save_secret(
    state: State<'_, Arc<AppState>>,
    key: String,
    value: String,
) -> Result<SecretStatus, String> {
    let mut upd = SecretUpdate::default();
    match key.as_str() {
        "discord_token" => upd.discord_token = Some(value),
        "discord_webhook_url" => upd.discord_webhook_url = Some(value),
        "ai_api_key" => upd.ai_api_key = Some(value),
        _ => return Err(format!("Unsupported secret key '{key}'")),
    }
    state.secrets.lock().unwrap().update(upd)
}

#[tauri::command]
async fn check_for_updates(include_prerelease: bool) -> Result<Value, String> {
    let info = check_github_release(CURRENT_VERSION, include_prerelease).await?;
    Ok(json!({
        "currentVersion": info.current_version,
        "latestVersion": info.latest_version,
        "updateAvailable": info.has_update,
        "isPrerelease": info.is_prerelease,
        "releaseUrl": info.html_url,
        "downloadUrl": info.download_url,
        "expectedSha256": info.expected_sha256,
        "releaseNotes": info.release_notes,
    }))
}

#[tauri::command]
async fn install_update(
    download_url: String,
    expected_sha256: Option<String>,
) -> Result<Value, String> {
    let res = download_and_self_swap(&download_url, expected_sha256.as_deref()).await?;
    Ok(json!({ "status": if res.restart_required { "restart_required" } else { "done" } }))
}

#[tauri::command]
fn open_logs_folder(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(&state.paths.logs_dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    let _ = state;
    Ok(())
}

#[tauri::command]
fn verify_db_backup(state: State<'_, Arc<AppState>>, filename: String) -> Result<Value, String> {
    let path = state.paths.backups_dir.join(filename);
    let msg = verify_sqlite_backup(&path)?;
    Ok(json!({ "ok": true, "message": msg }))
}

#[tauri::command]
async fn send_advisor_chat(
    state: State<'_, Arc<AppState>>,
    message: String,
    history: Vec<Value>,
) -> Result<Value, String> {
    let mut messages: Vec<ChatMessage> = history
        .into_iter()
        .filter_map(|h| {
            Some(ChatMessage {
                role: h.get("role")?.as_str()?.to_string(),
                content: h.get("content")?.as_str()?.to_string(),
            })
        })
        .collect();
    messages.push(ChatMessage {
        role: "user".to_string(),
        content: message,
    });
    let res = state
        .ai_chat(AdvisorChatRequest {
            messages,
            model_override: None,
        })
        .await?;
    Ok(json!({
        "reply": res.reply,
        "modeUsed": res.mode_used,
        "modelUsed": res.model,
        "toolCallsCount": res.tool_calls_executed.len(),
    }))
}

#[tauri::command]
async fn fetch_ai_models(state: State<'_, Arc<AppState>>) -> Result<Vec<String>, String> {
    let cfg = state.config.lock().unwrap().clone();
    let key = state
        .secrets
        .lock()
        .unwrap()
        .ai_api_key()
        .map(|s| s.to_string());
    let models = fetch_provider_models(&cfg, key.as_deref()).await?;
    Ok(models.into_iter().map(|m| m.id).collect())
}

#[tauri::command]
async fn test_ai_connection(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    state.api_action("ai_test", Value::Null).await
}

#[tauri::command]
fn get_mcp_client_config(state: State<'_, Arc<AppState>>) -> String {
    let port = state.config.lock().unwrap().hub_port;
    let token = state.secrets.lock().unwrap().mcp_bearer_token().to_string();
    generate_mcp_client_config(port, &token)
}

#[tauri::command]
fn start_openrouter_pkce(state: State<'_, Arc<AppState>>) -> Value {
    let port = state.config.lock().unwrap().hub_port;
    let session = build_openrouter_pkce_auth(&format!("http://127.0.0.1:{port}/api/auth/pkce"));
    json!({ "authUrl": session.authorize_url })
}

#[tauri::command]
fn get_overlay_state(state: State<'_, Arc<AppState>>) -> OverlayPayload {
    state.build_overlay_payload()
}

#[tauri::command]
fn dismiss_overlay(app: AppHandle, state: State<'_, Arc<AppState>>) {
    *state.overlay_dismissed.lock().unwrap() = true;
    let ov_payload = state.build_overlay_payload();
    sync_overlay_window(&app, state.inner(), &ov_payload);
    let _ = app.emit("overlay-update", ov_payload);
}

/// Runs Hideout Warrior in pure headless server mode (`--headless`) without opening Tauri GUI windows.
pub fn run_headless(data_dir_override: Option<String>, port_override: Option<u16>) {
    let _ = cleanup_old_exe_on_boot();
    let state = AppState::init(data_dir_override.as_deref(), Some(PathBuf::from("dist")))
        .expect("Failed to initialize Hideout Warrior headless state");
    let cfg = state.config.lock().unwrap().clone();
    let port = port_override.unwrap_or(cfg.hub_port);

    let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
    rt.block_on(async move {
        let state_bg = Arc::clone(&state);
        tokio::spawn(async move {
            let _ = state_bg.refresh_leagues_internal().await;
            loop {
                let _ = state_bg.refresh_market_internal().await;
                let interval = state_bg.config.lock().unwrap().discord_interval_mins.max(5);
                tokio::time::sleep(Duration::from_secs((interval as u64) * 60)).await;
            }
        });
        let bridge: Arc<dyn ServiceBridge> = state;
        let _ = start_http_server(bridge, port, cfg.bind_tailscale).await;
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = cleanup_old_exe_on_boot();
    let dist_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("dist")))
        .filter(|d| d.is_dir())
        .or_else(|| {
            let p = PathBuf::from("dist");
            if p.is_dir() {
                Some(p)
            } else {
                None
            }
        });

    let app_state =
        AppState::init(None, dist_dir).expect("Failed to initialize Hideout Warrior v1.0.0 state");

    let state_for_server = Arc::clone(&app_state);
    let state_for_poll = Arc::clone(&app_state);

    tauri::Builder::default()
        .manage(app_state.clone())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .plugin({
            use tauri_plugin_global_shortcut::{Code, ShortcutState};
            let state_for_hk = Arc::clone(&app_state);
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    if shortcut.matches(tauri_plugin_global_shortcut::Modifiers::empty(), Code::F7) {
                        if state_for_hk.wallet_scroll_active.load(Ordering::SeqCst) {
                            let st = stop_wallet_scroll_scan_internal(&state_for_hk);
                            let _ = app.emit("wallet-scroll-update", &st);
                        } else {
                            let _ = start_wallet_scroll_scan_internal(
                                app.clone(),
                                Arc::clone(&state_for_hk),
                                false,
                            );
                        }
                    } else if shortcut.matches(tauri_plugin_global_shortcut::Modifiers::empty(), Code::F8) {
                        let app_f8 = app.clone();
                        let state_f8 = Arc::clone(&state_for_hk);
                        std::thread::spawn(move || {
                            let payload = match state_f8.rescan_live_ratio_internal(false) {
                                Ok(payload) => payload,
                                Err(err) => state_f8.live_update_value(Some(err)),
                            };
                            let _ = app_f8.emit("live-scan-update", &payload);
                            let ov_payload = state_f8.build_overlay_payload();
                            sync_overlay_window(&app_f8, &state_f8, &ov_payload);
                            let _ = app_f8.emit("overlay-update", ov_payload);
                        });
                    } else if shortcut.matches(tauri_plugin_global_shortcut::Modifiers::empty(), Code::F9) {
                        let mut dismissed = state_for_hk.overlay_dismissed.lock().unwrap();
                        *dismissed = !*dismissed;
                        drop(dismissed);
                        let ov_payload = state_for_hk.build_overlay_payload();
                        sync_overlay_window(app, &state_for_hk, &ov_payload);
                        let _ = app.emit("overlay-update", ov_payload);
                    } else if shortcut.matches(tauri_plugin_global_shortcut::Modifiers::empty(), Code::F10) {
                        let mut sess = state_for_hk.session_active.lock().unwrap();
                        *sess = !*sess;
                        let active = *sess;
                        drop(sess);
                        let _ = app.emit("session-update", json!({ "sessionActive": active }));
                    }
                })
                .build()
        })
        .setup(move |app| {
            {
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                let gs = app.global_shortcut();
                let _ = gs.register("F7");
                let _ = gs.register("F8");
                let _ = gs.register("F9");
                let _ = gs.register("F10");
            }
            let show_item = MenuItem::with_id(app, "tray_show", "Show Hideout Warrior", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "tray_quit", "Quit Hideout Warrior", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .menu(&tray_menu)
                .tooltip("Hideout Warrior")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "tray_show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "tray_quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            tray_builder.build(app)?;
            if let Some(ov) = app.get_webview_window("overlay") {
                let _ = ov.set_ignore_cursor_events(true);
                #[cfg(windows)]
                if let Ok(hwnd) = ov.hwnd() {
                    let _ = set_exclude_from_capture(hwnd.0 as isize);
                }
            }
            let init_ov = state_for_poll.build_overlay_payload();
            sync_overlay_window(app.handle(), &state_for_poll, &init_ov);

            // Embedded Axum HTTP + MCP server
            let cfg = state_for_server.config.lock().unwrap().clone();
            let state_for_market = Arc::clone(&state_for_server);
            let app_for_market = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let bridge: Arc<dyn ServiceBridge> = state_for_server;
                let _ = start_http_server(bridge, cfg.hub_port, cfg.bind_tailscale).await;
            });

            // Auto-refresh leagues & market feeds on boot and every 15 minutes
            tauri::async_runtime::spawn(async move {
                let leagues = state_for_market.refresh_leagues_internal().await;
                loop {
                    if let Ok((opps, sources)) = state_for_market.refresh_market_internal().await {
                        let catalog = state_for_market.currency_catalog.lock().unwrap().clone();
                        let _ = app_for_market.emit(
                            "market-update",
                            json!({
                                "opportunities": opps,
                                "sourceHealth": sources,
                                "availableLeagues": leagues,
                                "currencyCatalog": catalog,
                            }),
                        );
                    }
                    tokio::time::sleep(Duration::from_secs(15 * 60)).await;
                }
            });

            // Background Alt-hold, active trading session slot poller & overlay linger emitter
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut was_alt = false;
                let mut alt_attempts = 0u8;
                let mut alt_retry = false;
                let mut tick: u32 = 0;
                let mut last_should_show: Option<bool> = None;
                let mut last_hud_rect: Option<ScreenRect> = None;
                let mut exchange_wake = ExchangeAutoWake::default();
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    tick = tick.wrapping_add(1);
                    let alt = is_alt_held();
                    if alt && !was_alt {
                        alt_attempts = 0;
                        alt_retry = true;
                    }
                    if !alt {
                        alt_retry = false;
                    }
                    if alt && alt_retry && alt_attempts < 3 {
                        alt_attempts += 1;
                        let (payload, retry) = match state_for_poll.rescan_live_ratio_internal(true) {
                            Ok(payload) => {
                                let retry = payload.get("scanMessage").and_then(Value::as_str)
                                    .map(|message| message.starts_with("Scan ignored:")
                                        || message.starts_with("Bridge proof not accepted."))
                                    .unwrap_or(false);
                                (payload, retry)
                            }
                            Err(err) => (state_for_poll.live_update_value(Some(err)), true),
                        };
                        alt_retry = retry;
                        let _ = app_handle.emit("live-scan-update", &payload);
                    }
                    let manual_session = *state_for_poll.session_active.lock().unwrap();
                    let auto_wake = state_for_poll.config.lock().unwrap().exchange_auto_wake;
                    if manual_session || !auto_wake {
                        exchange_wake = ExchangeAutoWake::default();
                    }
                    let slots_update = if alt || state_for_poll.wallet_scroll_active.load(Ordering::Relaxed) {
                        exchange_wake.last_seen = None;
                        None
                    } else if manual_session && tick % 8 == 0 {
                        state_for_poll.scan_exchange_slots_internal().ok()
                    } else if auto_wake && !manual_session && tick % 4 == 0 {
                        state_for_poll.poll_exchange_auto_wake(&mut exchange_wake)
                    } else {
                        None
                    };
                    state_for_poll.exchange_auto_awake.store(exchange_wake.awake, Ordering::Relaxed);
                    if let Some((slots, alt_active, wallet)) = slots_update {
                        let _ = app_handle.emit(
                            "ledger-update",
                            json!({ "slots": slots, "altTooltipActive": alt_active, "wallet": wallet }),
                        );
                    }
                    was_alt = alt;
                    let ov_payload = state_for_poll.build_overlay_payload();
                    let dismissed = *state_for_poll.overlay_dismissed.lock().unwrap();
                    let scroll_active = ov_payload
                        .wallet_scroll
                        .as_ref()
                        .map(|s| s.active)
                        .unwrap_or(false);
                    let should_show = scroll_active
                        || (!dismissed
                            && (ov_payload.visible || ov_payload.session_awake || ov_payload.alt_paused));
                    let hud_rect = resolve_capture_target(
                        &state_for_poll.config.lock().unwrap().capture_display_id,
                    ).ok();
                    if last_should_show != Some(should_show)
                        || (should_show && last_hud_rect != hud_rect)
                    {
                        sync_overlay_window(&app_handle, &state_for_poll, &ov_payload);
                        last_should_show = Some(should_show);
                        last_hud_rect = hud_rect;
                    }
                    let _ = app_handle.emit("overlay-update", ov_payload);
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_snapshot,
            rescan_live_ratio,
            pin_live_book,
            pin_market_pair,
            set_wallet_bridge,
            scan_exchange_slots,
            scan_i_have_picker,
            start_wallet_scroll_scan,
            stop_wallet_scroll_scan,
            get_wallet_scroll_status,
            seed_wallet_balances,
            update_wallet_balance,
            delete_wallet_balance,
            reset_ledger_all,
            toggle_trading_session,
            refresh_market_feeds,
            get_poe2_leagues,
            post_discord_board,
            get_discord_board_previews,
            get_capture_displays,
            start_calibration,
            complete_calibration,
            cancel_calibration,
            test_exchange_anchor,
            save_debug_snapshot,
            save_config,
            save_secret,
            check_for_updates,
            install_update,
            open_logs_folder,
            verify_db_backup,
            send_advisor_chat,
            fetch_ai_models,
            test_ai_connection,
            get_mcp_client_config,
            start_openrouter_pkce,
            get_overlay_state,
            dismiss_overlay,
            simulate_execution,
            get_pair_history,
            log_manual_trade,
            recompute_live_plan,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Hideout Warrior");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchange_auto_wake_only_scans_stable_changes() {
        let fixture = |name: &str| {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../tests/fixtures")
                .join(name);
            image::open(path).unwrap().to_rgb8()
        };
        let before = fixture("CE1-N.jpg");
        let after = fixture("CE2-N.jpg");
        let client = ScreenRect::new(0, 0, before.width() as i32, before.height() as i32);
        let top = ScreenRect::new(0, 0, client.w, client.h / 4);
        let panel = find_exchange_panel_in_header(&top.crop_from(&before).unwrap(), client.h);
        assert_eq!(panel, find_exchange_panel(&before));
        let rect = panel.expect("panel in header");
        assert!(has_exchange_panel_header(&rect.crop_from(&before).unwrap()));
        assert!(has_exchange_panel_header(&rect.crop_from(&after).unwrap()));

        let mut wake = ExchangeAutoWake::default();
        wake.observe_header(client, panel);
        assert!(!wake.awake);
        wake.observe_header(client, panel);
        assert!(wake.awake);
        let board = exchange_board_fingerprint(&before, rect);
        assert!(!wake.needs_scan(board));
        assert!(wake.needs_scan(board));
        wake.last_scanned = Some(board);
        assert!(!wake.needs_scan(board));
        let changed = exchange_board_fingerprint(&after, rect);
        assert_ne!(board, changed);
        assert!(!wake.needs_scan(changed));
        assert!(wake.needs_scan(changed));
        wake.observe_header(client, None);
        assert!(!wake.awake);
    }

    #[test]
    fn test_snapshot_json_matches_frontend_contract() {
        let dir = std::env::temp_dir().join(format!("hw_snap_test_{}", uuid::Uuid::new_v4()));
        let dir_str = dir.to_string_lossy().to_string();
        let state = AppState::init(Some(&dir_str), None).expect("AppState::init failed");
        let snap = state.build_snapshot_value();
        let obj = snap.as_object().expect("snapshot must be a JSON object");

        assert!(
            obj.get("slots").and_then(|v| v.as_array()).is_some(),
            "slots must be an array"
        );
        assert!(
            !obj.contains_key("activeSlots"),
            "activeSlots must not be present"
        );
        assert!(obj.get("config").and_then(|v| v.as_object()).is_some());
        assert!(obj.get("secrets").and_then(|v| v.as_object()).is_some());
        assert!(obj.get("storage").and_then(|v| v.as_object()).is_some());
        assert!(obj.get("runtime").and_then(|v| v.as_object()).is_some());
        assert!(obj.contains_key("pinnedBook"));
        assert!(obj
            .get("altTooltipActive")
            .and_then(|v| v.as_bool())
            .is_some());
        assert!(obj.get("pathways").and_then(|v| v.as_array()).is_some());
        assert!(obj.get("scanHistory").and_then(|v| v.as_array()).is_some());
        assert!(obj
            .get("opportunities")
            .and_then(|v| v.as_array())
            .is_some());
        assert!(obj.get("sourceHealth").and_then(|v| v.as_array()).is_some());
        assert!(obj
            .get("availableLeagues")
            .and_then(|v| v.as_array())
            .is_some());
        assert!(obj
            .get("currencyCatalog")
            .and_then(|v| v.as_array())
            .is_some());
        assert!(obj.get("sessionActive").and_then(|v| v.as_bool()).is_some());
        assert!(obj.get("iconHashes").and_then(|v| v.as_array()).is_some());

        let wallet = obj
            .get("wallet")
            .and_then(|v| v.as_object())
            .expect("wallet must be an object");
        assert!(wallet.get("balances").and_then(|v| v.as_array()).is_some());
        assert!(wallet.get("journal").and_then(|v| v.as_array()).is_some());

        drop(state);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
