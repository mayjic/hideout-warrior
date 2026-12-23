use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::storage::{Database, MarketSnapshotInput, PairHistoryPoint};

pub const GGG_POE2_EXCHANGE_URL: &str = "https://web.poecdn.com/api/currency-exchange/poe2";
/// Public GGG item metadata (id, display text, icon) for trade2. No credentials required.
pub const GGG_TRADE2_STATIC_URL: &str = "https://www.pathofexile.com/api/trade2/data/static";
const TRADE_STATIC_KV: &str = "ggg_trade2_static";
pub const POE2SCOUT_CURRENCY_URL: &str = "https://api.poe2scout.com/poe2/Leagues/{league}/SnapshotPairs";
pub const POE2SCOUT_LEAGUES_URL: &str = "https://api.poe2scout.com/poe2/Leagues";
pub const USER_AGENT: &str =
    "HideoutWarrior/1.0.0 (+https://github.com/mayjic/hideout-warrior; contact@hideout-warrior)";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LeagueInfo {
    pub name: String,
    pub short_name: String,
    pub is_current: bool,
    pub divine_price: f64,
}

pub fn default_leagues() -> Vec<LeagueInfo> {
    vec![
        LeagueInfo {
            name: "Conquerors of Wraeclast".to_string(),
            short_name: "conquerors".to_string(),
            is_current: true,
            divine_price: 150.0,
        },
        LeagueInfo {
            name: "HC Conquerors of Wraeclast".to_string(),
            short_name: "conquerorshc".to_string(),
            is_current: true,
            divine_price: 48.0,
        },
        LeagueInfo {
            name: "Standard".to_string(),
            short_name: "standard".to_string(),
            is_current: false,
            divine_price: 830.0,
        },
        LeagueInfo {
            name: "Hardcore".to_string(),
            short_name: "hardcore".to_string(),
            is_current: false,
            divine_price: 358.0,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceHealth {
    pub name: String,
    pub status: String, // "LIVE" | "CACHED" | "OFFLINE"
    pub last_updated_ms: i64,
    pub pair_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MarketPair {
    pub id: String,
    pub base_asset: String,
    pub quote_asset: String,
    pub base_name: String,
    pub quote_name: String,
    pub base_icon_url: Option<String>,
    pub quote_icon_url: Option<String>,
    pub vwap_rate: f64,
    pub low_rate: f64,
    pub high_rate: f64,
    pub hourly_volume_div: f64,
    pub spread_pct: f64,
    pub source: String,
    pub persistence_hits: u32,
    pub persistence_window: u32,
    pub winrate_pct: f64,
    #[serde(default)]
    pub profit_per_10k_gold: f64,
    #[serde(default)]
    pub safe_cap_div: f64,
    #[serde(default)]
    pub bait_wall: bool,
    #[serde(default)]
    pub drift_pct: Option<f64>,
    pub signals: Vec<String>,
    #[serde(default = "default_pair_kind")]
    pub kind: String,
    #[serde(default)]
    pub path: Vec<String>,
    #[serde(default)]
    pub legs: Vec<crate::solver::RouteLegInput>,
    #[serde(default)]
    pub slope_24h_pct: f64,
    #[serde(default)]
    pub vol_ratio: f64,
    #[serde(default)]
    pub price_history: Vec<f64>,
    #[serde(default)]
    pub est_fill_time_min: f64,
    #[serde(default)]
    pub capital_turnover_pct: f64,
    #[serde(default)]
    pub risk_score: f64,
    #[serde(default)]
    pub is_high_risk: bool,
    #[serde(default)]
    pub risk_flags: Vec<String>,
    #[serde(default)]
    pub is_stagnant: bool,
    #[serde(default)]
    pub execution_plan: Option<crate::solver::ExecutionPlan>,
}

fn default_pair_kind() -> String {
    "spread".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyCatalogItem {
    pub asset_id: String,
    pub display_name: String,
    pub icon_url: Option<String>,
    pub price_ex: f64,
}

pub fn default_currency_catalog() -> Vec<CurrencyCatalogItem> {
    vec![
        CurrencyCatalogItem { asset_id: "divine".into(), display_name: "Divine Orb".into(), icon_url: None, price_ex: 150.0 },
        CurrencyCatalogItem { asset_id: "exalted".into(), display_name: "Exalted Orb".into(), icon_url: None, price_ex: 1.0 },
        CurrencyCatalogItem { asset_id: "chaos".into(), display_name: "Chaos Orb".into(), icon_url: None, price_ex: 4.0 },
        CurrencyCatalogItem { asset_id: "mirror".into(), display_name: "Mirror of Kalandra".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "annul".into(), display_name: "Orb of Annulment".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "vaal".into(), display_name: "Vaal Orb".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "regal".into(), display_name: "Regal Orb".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "alchemy".into(), display_name: "Orb of Alchemy".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "chance".into(), display_name: "Orb of Chance".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "armourers-scrap".into(), display_name: "Armourer's Scrap".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "arcanists-etcher".into(), display_name: "Arcanist's Etcher".into(), icon_url: None, price_ex: 0.0 },
        CurrencyCatalogItem { asset_id: "blacksmiths-whetstone".into(), display_name: "Blacksmith's Whetstone".into(), icon_url: None, price_ex: 0.0 },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketRefreshResult {
    pub league: String,
    pub updated_at_ms: i64,
    pub pairs: Vec<MarketPair>,
    pub sources: Vec<SourceHealth>,
    #[serde(default)]
    pub catalog_items: Vec<CurrencyCatalogItem>,
    #[serde(default)]
    pub divine_to_exalt: f64,
    #[serde(default)]
    pub chaos_to_exalt: f64,
    /// Direct feed pairs (never multihop/synthesized) used for wallet bridge estimates.
    #[serde(default)]
    pub bridge_market_pairs: Vec<MarketPair>,
}

pub struct MarketFetcher {
    client: Client,
    ggg_url: String,
    scout_url: String,
    static_url: String,
    ggg_digest_cache: Mutex<HashMap<i64, Arc<Value>>>,
}

impl Default for MarketFetcher {
    fn default() -> Self {
        Self::new()
    }
}

pub struct RawMarketFetchBundle {
    pub scout_raw: Result<Value, String>,
    pub ggg_digests: Vec<(i64, Result<Arc<Value>, String>)>,
    pub trade_static: Result<Value, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeStaticEntry {
    pub id: String,
    pub text: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ScoutCatalog {
    pub name_map: HashMap<String, String>,
    pub icon_map: HashMap<String, String>,
    pub api_id_map: HashMap<String, String>,
    pub prices_exalt: HashMap<String, f64>,
    pub divine_to_exalt: f64,
    pub chaos_to_exalt: f64,
    /// Exact public GGG ids (lowercased raw id) -> official display text / icon.
    pub static_name_map: HashMap<String, String>,
    pub static_icon_map: HashMap<String, String>,
    /// Unique case-insensitive image filename stem -> exact public GGG id. Kept apart from
    /// `api_id_map` so a shared image can never alias one tier onto another.
    pub filename_alias: HashMap<String, String>,
}

/// Strips query/fragment, takes the last path segment and its `.png` stem, lowercased.
fn image_filename_stem(raw: &str) -> Option<String> {
    let path = raw
        .trim()
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    let name = path.rsplit('/').next().unwrap_or("");
    let stem = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".PNG"))?;
    let stem = stem.trim();
    if stem.is_empty() {
        return None;
    }
    Some(stem.to_ascii_lowercase())
}

fn normalize_static_icon(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("https://web.poecdn.com/") {
        return Some(format!("https://web.poecdn.com/{rest}"));
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return None;
    }
    // Bare CDN path (`/gen/image/...`): single leading slash only.
    if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        return Some(format!("https://web.poecdn.com{trimmed}"));
    }
    None
}

/// Parses the grouped `result[].entries[]` of the trade2 static document.
pub fn parse_trade_static(body: &Value) -> Result<Vec<TradeStaticEntry>, String> {
    let groups = body
        .get("result")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "trade2 static response missing result[]".to_string())?;
    let mut out: Vec<TradeStaticEntry> = Vec::new();
    for group in groups {
        let Some(entries) = group.get("entries").and_then(|v| v.as_array()) else {
            continue;
        };
        for entry in entries {
            let id = entry.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            let text = entry.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            if id.is_empty() || text.is_empty() || id == "sep" {
                continue;
            }
            let icon_url = entry
                .get("image")
                .and_then(|v| v.as_str())
                .and_then(normalize_static_icon);
            out.push(TradeStaticEntry {
                id: id.to_string(),
                text: text.to_string(),
                icon_url,
            });
        }
    }
    if out.is_empty() {
        return Err("trade2 static returned no usable entries".to_string());
    }
    Ok(out)
}

fn load_cached_trade_static(db: Option<&Database>) -> Vec<TradeStaticEntry> {
    let Some(db) = db else {
        return Vec::new();
    };
    let Ok(Some(raw)) = db.get_kv(TRADE_STATIC_KV) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<TradeStaticEntry>>(&raw).unwrap_or_default()
}

fn core_metadata_name(tail_low: &str) -> Option<&'static str> {
    match tail_low {
        "currencymodvalues" => Some("Divine Orb"),
        "currencyaddmodtorare" => Some("Exalted Orb"),
        "currencyaddmodtorare2" => Some("Greater Exalted Orb"),
        "currencyaddmodtorare3" => Some("Perfect Exalted Orb"),
        "currencyrerollrare" => Some("Chaos Orb"),
        "currencyrerollrare2" => Some("Greater Chaos Orb"),
        "currencyrerollrare3" => Some("Perfect Chaos Orb"),
        "currencyduplicate" => Some("Mirror of Kalandra"),
        "currencyremovemod" => Some("Orb of Annulment"),
        "currencyupgradetorare" => Some("Orb of Alchemy"),
        "currencycorrupt" => Some("Vaal Orb"),
        "currencyupgrademagictorare" => Some("Regal Orb"),
        "currencygemquality" => Some("Gemcutter's Prism"),
        "currencyjewellerorb" => Some("Lesser Jeweller's Orb"),
        "currencyjewellerorb2" => Some("Greater Jeweller's Orb"),
        "currencyjewellerorb3" => Some("Perfect Jeweller's Orb"),
        "currencyupgradetomagic" => Some("Orb of Transmutation"),
        "currencyaddmodtomagic" => Some("Orb of Augmentation"),
        "currencyquality" | "currencyarmourquality" => Some("Armourer's Scrap"),
        "currencyweaponquality" => Some("Blacksmith's Whetstone"),
        "currencyflaskquality" => Some("Glassblower's Bauble"),
        "currencymagicquality" => Some("Arcanist's Etcher"),
        _ => None,
    }
}

fn slugify_name(name: &str) -> String {
    name.split_whitespace()
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join("-")
}

impl ScoutCatalog {
    /// Catalog seeded from built-in defaults only, for runs where Poe2Scout is unavailable.
    pub fn from_trade_static(entries: &[TradeStaticEntry]) -> Self {
        let mut cat = Self {
            divine_to_exalt: 150.0,
            chaos_to_exalt: 4.0,
            ..Default::default()
        };
        for item in default_currency_catalog() {
            cat.name_map
                .entry(item.asset_id.clone())
                .or_insert(item.display_name);
            if let Some(url) = item.icon_url {
                cat.icon_map.entry(item.asset_id.clone()).or_insert(url);
            }
            if item.price_ex > 0.0 {
                cat.prices_exalt
                    .entry(item.asset_id.clone())
                    .or_insert(item.price_ex);
            }
        }
        cat.apply_trade_static(entries);
        cat
    }

    /// Official GGG id -> text/icon, plus a filename alias per *unique* image stem.
    pub fn apply_trade_static(&mut self, entries: &[TradeStaticEntry]) {
        let mut stems: HashMap<String, Option<String>> = HashMap::new();
        for entry in entries {
            let id = entry.id.trim().to_ascii_lowercase();
            let text = entry.text.trim();
            if id.is_empty() || text.is_empty() || id == "sep" {
                continue;
            }
            self.static_name_map
                .entry(id.clone())
                .or_insert_with(|| text.to_string());
            let Some(icon) = entry.icon_url.as_deref() else {
                continue;
            };
            let icon = icon.trim();
            if icon.is_empty() {
                continue;
            }
            self.static_icon_map
                .entry(id.clone())
                .or_insert_with(|| icon.to_string());
            if let Some(stem) = image_filename_stem(icon) {
                match stems.get(&stem) {
                    None => {
                        stems.insert(stem, Some(id.clone()));
                    }
                    Some(Some(existing)) if existing != &id => {
                        stems.insert(stem, None);
                    }
                    _ => {}
                }
            }
        }
        for (stem, id) in stems {
            if let Some(id) = id {
                self.filename_alias.insert(stem, id);
            }
        }
    }

    fn static_lookup<'a>(
        map: &'a HashMap<String, String>,
        alias: &'a HashMap<String, String>,
        raw_id: &str,
    ) -> Option<&'a String> {
        let full_low = raw_id.trim().to_ascii_lowercase();
        let tail_low = full_low.rsplit('/').next().unwrap_or(&full_low).to_string();
        let canon = canonical_ggg_asset_id(raw_id);
        for key in [&full_low, &tail_low, &canon] {
            if let Some(hit) = map.get(key) {
                return Some(hit);
            }
        }
        let stem = image_filename_stem(raw_id)?;
        let id = alias.get(&stem)?;
        map.get(id)
    }

    pub fn static_name(&self, raw_id: &str) -> Option<&String> {
        Self::static_lookup(&self.static_name_map, &self.filename_alias, raw_id)
    }

    pub fn static_icon(&self, raw_id: &str) -> Option<&String> {
        Self::static_lookup(&self.static_icon_map, &self.filename_alias, raw_id)
    }

    pub fn from_snapshot_pairs(body: &Value) -> Self {
        let mut cat = Self {
            divine_to_exalt: 150.0,
            chaos_to_exalt: 4.0,
            ..Default::default()
        };

        for (k, v) in [
            ("exalted", "Exalted Orb"),
            ("divine", "Divine Orb"),
            ("chaos", "Chaos Orb"),
        ] {
            cat.name_map.insert(k.to_string(), v.to_string());
        }

        let rows = body
            .get("items")
            .and_then(|v| v.as_array())
            .or_else(|| body.as_array());
        let Some(rows) = rows else {
            return cat;
        };

        for row in rows {
            for (cur_k, data_k) in [
                ("CurrencyOne", "CurrencyOneData"),
                ("CurrencyTwo", "CurrencyTwoData"),
            ] {
                let Some(cur) = row.get(cur_k) else {
                    continue;
                };
                let text = cur
                    .get("Text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let api_id = cur
                    .get("ApiId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                let base_type = cur
                    .get("BaseItemTypeId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                let icon_url = normalize_icon_url(cur.get("IconUrl").and_then(|v| v.as_str()));
                let rel_price = row
                    .get(data_k)
                    .and_then(|d| d.get("RelativePrice"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);

                if api_id == "divine" && rel_price > 0.0 {
                    cat.divine_to_exalt = rel_price;
                } else if api_id == "chaos" && rel_price > 0.0 {
                    cat.chaos_to_exalt = rel_price;
                }

                let mut keys = Vec::new();
                if !base_type.is_empty() {
                    if let Some(tail) = base_type.rsplit('/').next() {
                        keys.push(tail.to_string());
                    }
                    keys.push(base_type.clone());
                }
                if !api_id.is_empty() {
                    keys.push(api_id.clone());
                }
                if !text.is_empty() {
                    keys.push(text.to_lowercase());
                    keys.push(slugify_name(&text));
                }

                for key in keys {
                    if !text.is_empty() {
                        cat.name_map.entry(key.clone()).or_insert_with(|| text.clone());
                    }
                    if !api_id.is_empty() {
                        cat.api_id_map
                            .entry(key.clone())
                            .or_insert_with(|| api_id.clone());
                    }
                    if let Some(ref url) = icon_url {
                        cat.icon_map.entry(key.clone()).or_insert_with(|| url.clone());
                    }
                    if rel_price > 0.0 {
                        cat.prices_exalt.entry(key).or_insert(rel_price);
                    }
                }
            }
        }
        cat
    }

    pub fn to_catalog_items(&self) -> Vec<CurrencyCatalogItem> {
        let mut by_id: HashMap<String, CurrencyCatalogItem> = HashMap::new();
        for (key, name) in &self.name_map {
            let api_id = self
                .api_id_map
                .get(key)
                .cloned()
                .unwrap_or_else(|| canonical_ggg_asset_id(key));
            if api_id.is_empty() || api_id.contains('/') || api_id.contains(' ') {
                continue;
            }
            let icon_url = self
                .icon_map
                .get(&api_id)
                .or_else(|| self.icon_map.get(key))
                .cloned();
            let price_ex = self
                .prices_exalt
                .get(&api_id)
                .or_else(|| self.prices_exalt.get(key))
                .copied()
                .unwrap_or(0.0);
            by_id.entry(api_id.clone()).or_insert(CurrencyCatalogItem {
                asset_id: api_id,
                display_name: name.clone(),
                icon_url,
                price_ex: round4(price_ex),
            });
        }
        // Official GGG metadata fills anything the Scout feed did not name; ids stay exact and
        // prices are never reassigned.
        for (raw_id, name) in &self.static_name_map {
            let asset_id = self
                .api_id_map
                .get(raw_id)
                .cloned()
                .unwrap_or_else(|| canonical_ggg_asset_id(raw_id));
            if asset_id.is_empty() || asset_id.contains('/') || asset_id.contains(' ') {
                continue;
            }
            let icon_url = self
                .static_icon_map
                .get(raw_id)
                .cloned()
                .or_else(|| self.icon_map.get(&asset_id).cloned());
            let price_ex = self.prices_exalt.get(&asset_id).copied().unwrap_or(0.0);
            by_id.entry(asset_id.clone()).or_insert(CurrencyCatalogItem {
                asset_id,
                display_name: name.clone(),
                icon_url,
                price_ex: round4(price_ex),
            });
        }
        let mut items: Vec<CurrencyCatalogItem> = by_id.into_values().collect();
        let priority = |id: &str| -> u8 {
            match id {
                "divine" => 0,
                "exalted" => 1,
                "chaos" => 2,
                "mirror" => 3,
                "annul" => 4,
                "vaal" => 5,
                _ => 10,
            }
        };
        items.sort_by(|a, b| {
            priority(&a.asset_id)
                .cmp(&priority(&b.asset_id))
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
        items
    }
}

fn split_camel_case_tail(raw_id: &str) -> String {
    let tail = raw_id.trim().rsplit('/').next().unwrap_or(raw_id.trim());
    let mut out = String::with_capacity(tail.len() + 8);
    let mut prev_lower = false;
    for ch in tail.chars() {
        if (ch.is_ascii_uppercase() || ch.is_ascii_digit()) && prev_lower {
            out.push(' ');
        }
        out.push(if ch == '_' || ch == '-' { ' ' } else { ch });
        prev_lower = ch.is_ascii_lowercase();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn resolve_display_name(raw_id: &str, catalog: Option<&ScoutCatalog>) -> String {
    let full_low = raw_id.trim().to_lowercase();
    let tail_low = full_low.rsplit('/').next().unwrap_or(&full_low);
    let canon = canonical_ggg_asset_id(raw_id);

    if let Some(cat) = catalog {
        // Exact GGG id (then unique image stem) beats Scout, which beats built-ins.
        if let Some(name) = cat.static_name(raw_id) {
            return name.clone();
        }
        for k in [&full_low, tail_low, &canon] {
            if let Some(name) = cat.name_map.get(k) {
                return name.clone();
            }
        }
    }
    if let Some(name) = core_metadata_name(tail_low) {
        return name.to_string();
    }
    let camel = split_camel_case_tail(raw_id);
    if !camel.is_empty() {
        camel
    } else {
        humanize_asset_id(&canon)
    }
}

fn resolve_icon_url(
    raw_id: &str,
    canonical_id: &str,
    display_name: &str,
    catalog: Option<&ScoutCatalog>,
) -> Option<String> {
    let Some(cat) = catalog else {
        return None;
    };
    if let Some(icon) = cat.static_icon(raw_id) {
        return Some(icon.clone());
    }
    let full_low = raw_id.trim().to_lowercase();
    let tail_low = full_low.rsplit('/').next().unwrap_or(&full_low);
    let disp_low = display_name.trim().to_lowercase();
    let disp_slug = slugify_name(display_name);

    for k in [
        full_low.as_str(),
        tail_low,
        canonical_id,
        disp_low.as_str(),
        disp_slug.as_str(),
    ] {
        if let Some(url) = cat.icon_map.get(k) {
            return Some(url.clone());
        }
    }
    None
}

impl MarketFetcher {
    pub fn new() -> Self {
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            client,
            ggg_url: GGG_POE2_EXCHANGE_URL.to_string(),
            scout_url: POE2SCOUT_CURRENCY_URL.to_string(),
            static_url: GGG_TRADE2_STATIC_URL.to_string(),
            ggg_digest_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn with_endpoints(ggg_url: impl Into<String>, scout_url: impl Into<String>) -> Self {
        let mut fetcher = Self::new();
        fetcher.ggg_url = ggg_url.into();
        fetcher.scout_url = scout_url.into();
        fetcher
    }

    /// Fetches both GGG Official Currency Exchange API and Poe2Scout concurrently,
    /// persisting fresh snapshots to SQLite and gracefully falling back to the last
    /// cached SQLite snapshot if either source is offline.
    pub async fn fetch_ggg_digest_raw(
        &self,
        hour_ts: Option<i64>,
    ) -> Result<(i64, Arc<Value>), String> {
        if let Some(ts) = hour_ts {
            if let Some(cached) = self.ggg_digest_cache.lock().unwrap().get(&ts).cloned() {
                return Ok((ts, cached));
            }
        }

        let is_cdn = self.ggg_url.starts_with("https://web.poecdn.com/");
        let url = if is_cdn {
            let target_ts =
                hour_ts.unwrap_or_else(|| (Utc::now().timestamp() / 3600) * 3600 - 3600);
            if self
                .ggg_url
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .map(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false)
            {
                self.ggg_url.clone()
            } else {
                format!("{}/{}", self.ggg_url.trim_end_matches('/'), target_ts)
            }
        } else {
            self.ggg_url.clone()
        };

        let mut actual_ts =
            hour_ts.unwrap_or_else(|| (Utc::now().timestamp() / 3600) * 3600 - 3600);
        let mut resp = self
            .client
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("GGG API request failed: {}", e))?;

        if resp.status().as_u16() == 404 && is_cdn {
            let target_ts =
                hour_ts.unwrap_or_else(|| (Utc::now().timestamp() / 3600) * 3600 - 3600);
            actual_ts = target_ts - 3600;
            let fallback_url = format!("{}/{}", self.ggg_url.trim_end_matches('/'), actual_ts);
            resp = self
                .client
                .get(&fallback_url)
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|e| format!("GGG API request failed: {}", e))?;
        }

        if !resp.status().is_success() {
            return Err(format!("GGG API HTTP {}", resp.status().as_u16()));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("GGG API invalid JSON: {}", e))?;
        let arc = Arc::new(body);

        if hour_ts.is_some() {
            let mut cache = self.ggg_digest_cache.lock().unwrap();
            if cache.len() >= 12 {
                if let Some(&oldest_key) = cache.keys().min() {
                    cache.remove(&oldest_key);
                }
            }
            cache.insert(actual_ts, Arc::clone(&arc));
        }

        Ok((actual_ts, arc))
    }

    pub async fn fetch_scout_raw(&self, league: &str) -> Result<Value, String> {
        let encoded_league = percent_encode_path(if league.trim().is_empty() {
            "Standard"
        } else {
            league.trim()
        });
        let resp = if self.scout_url.contains("{league}") {
            let url = self.scout_url.replace("{league}", &encoded_league);
            self.client
                .get(&url)
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|e| format!("Poe2Scout request failed: {}", e))?
        } else {
            self.client
                .get(&self.scout_url)
                .query(&[("league", league)])
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|e| format!("Poe2Scout request failed: {}", e))?
        };

        if !resp.status().is_success() {
            return Err(format!("Poe2Scout HTTP {}", resp.status().as_u16()));
        }

        resp.json()
            .await
            .map_err(|e| format!("Poe2Scout invalid JSON: {}", e))
    }

    /// Public item metadata (id, text, icon). Unauthenticated; used for names/icons only.
    pub async fn fetch_trade_static_raw(&self) -> Result<Value, String> {
        let resp = self
            .client
            .get(&self.static_url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("GGG static request failed: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!("GGG static HTTP {}", resp.status().as_u16()));
        }
        resp.json()
            .await
            .map_err(|e| format!("GGG static invalid JSON: {}", e))
    }

    pub async fn fetch_raw_bundles(&self, league: &str) -> RawMarketFetchBundle {
        let now_secs = Utc::now().timestamp();
        let latest_ts = (now_secs / 3600) * 3600 - 3600;
        let is_cdn = self.ggg_url.starts_with("https://web.poecdn.com/");

        if is_cdn {
            let h0 = latest_ts - 3 * 3600;
            let h1 = latest_ts - 2 * 3600;
            let h2 = latest_ts - 3600;
            let h3 = latest_ts;
            let (scout_raw, trade_static, r0, r1, r2, r3) = tokio::join!(
                self.fetch_scout_raw(league),
                self.fetch_trade_static_raw(),
                self.fetch_ggg_digest_raw(Some(h0)),
                self.fetch_ggg_digest_raw(Some(h1)),
                self.fetch_ggg_digest_raw(Some(h2)),
                self.fetch_ggg_digest_raw(Some(h3)),
            );
            RawMarketFetchBundle {
                scout_raw,
                ggg_digests: vec![(h0, r0), (h1, r1), (h2, r2), (h3, r3)]
                    .into_iter()
                    .map(|(requested, result)| match result {
                        Ok((actual, value)) => (actual, Ok(value)),
                        Err(err) => (requested, Err(err)),
                    })
                    .collect(),
                trade_static,
            }
        } else {
            let (scout_raw, trade_static, r0) = tokio::join!(
                self.fetch_scout_raw(league),
                self.fetch_trade_static_raw(),
                self.fetch_ggg_digest_raw(None),
            );
            RawMarketFetchBundle {
                scout_raw,
                ggg_digests: vec![match r0 {
                    Ok((actual, value)) => (actual, Ok(value)),
                    Err(err) => (latest_ts, Err(err)),
                }],
                trade_static,
            }
        }
    }

    pub fn finalize_refresh_bundle(
        &self,
        league: &str,
        bundle: RawMarketFetchBundle,
        db: Option<&mut Database>,
    ) -> MarketRefreshResult {
        self.finalize_refresh_for_wallet(league, bundle, db, &[])
    }

    pub fn finalize_refresh_for_wallet(
        &self,
        league: &str,
        bundle: RawMarketFetchBundle,
        mut db: Option<&mut Database>,
        balances: &[crate::ledger::AssetBalance],
    ) -> MarketRefreshResult {
        let now_ms = Utc::now().timestamp_millis();
        let mut sources = Vec::new();

        // Official GGG metadata first: it names/icons digest assets even without Scout. A live
        // payload overwrites the cache; a failed fetch or parse falls back to the cached copy.
        let static_entries = match &bundle.trade_static {
            Ok(body) => match parse_trade_static(body) {
                Ok(entries) => {
                    if let Some(database) = db.as_deref() {
                        if let Ok(raw) = serde_json::to_string(&entries) {
                            let _ = database.set_kv(TRADE_STATIC_KV, &raw);
                        }
                    }
                    entries
                }
                Err(_) => load_cached_trade_static(db.as_deref()),
            },
            Err(_) => load_cached_trade_static(db.as_deref()),
        };

        let (mut catalog, scout_pairs, scout_ok) = match bundle.scout_raw {
            Ok(ref raw_val) => {
                let cat = ScoutCatalog::from_snapshot_pairs(raw_val);
                let pairs = parse_poe2scout_json(raw_val);
                sources.push(SourceHealth {
                    name: "Poe2Scout".to_string(),
                    status: "LIVE".to_string(),
                    last_updated_ms: now_ms,
                    pair_count: pairs.len(),
                    error: None,
                });
                (Some(cat), pairs, true)
            }
            Err(err) => {
                let (cached_pairs, cached_ts) = db
                    .as_deref()
                    .map(|d| load_cached_source(d, league, "SCOUT"))
                    .unwrap_or_default();
                let status = if cached_pairs.is_empty() {
                    "OFFLINE"
                } else {
                    "CACHED"
                };
                sources.push(SourceHealth {
                    name: "Poe2Scout".to_string(),
                    status: status.to_string(),
                    last_updated_ms: cached_ts,
                    pair_count: cached_pairs.len(),
                    error: Some(err),
                });
                (None, cached_pairs, false)
            }
        };

        let scout_divine = scout_ok && catalog.as_ref().is_some_and(|c| c.prices_exalt.contains_key("divine"));
        let scout_chaos = scout_ok && catalog.as_ref().is_some_and(|c| c.prices_exalt.contains_key("chaos"));
        if !static_entries.is_empty() {
            match catalog.as_mut() {
                Some(cat) => cat.apply_trade_static(&static_entries),
                None => catalog = Some(ScoutCatalog::from_trade_static(&static_entries)),
            }
        }

        let mut snapshots: Vec<ParsedGggSnapshot> = Vec::new();
        let mut last_ggg_err: Option<String> = None;
        for (ts, res) in bundle.ggg_digests {
            match res {
                Ok(val) => {
                    let snap = parse_ggg_snapshot(&val, league, ts, catalog.as_ref());
                    if !snap.pairs.is_empty() {
                        snapshots.push(snap);
                    }
                }
                Err(err) => last_ggg_err = Some(err),
            }
        }

        snapshots.sort_by_key(|snapshot| snapshot.timestamp);
        snapshots.dedup_by_key(|snapshot| snapshot.timestamp);
        if let Some(latest) = snapshots.last() {
            let cat = catalog.get_or_insert_with(|| ScoutCatalog::from_trade_static(&[]));
            for (asset, rate) in [
                ("divine", latest.divine_to_exalt),
                ("chaos", latest.chaos_to_exalt),
            ] {
                if !(if asset == "divine" { scout_divine } else { scout_chaos })
                    && latest.item_prices_exalt.contains_key(asset)
                {
                    if asset == "divine" {
                        cat.divine_to_exalt = rate;
                    } else {
                        cat.chaos_to_exalt = rate;
                    }
                    cat.prices_exalt.insert(asset.to_string(), rate);
                }
            }
        }

        let ggg_pairs = if !snapshots.is_empty() {
            let analyzed = analyze_ggg_snapshots_for_wallet(&snapshots, catalog.as_ref(), balances);
            sources.push(SourceHealth {
                name: "GGG Official API".to_string(),
                status: "LIVE".to_string(),
                last_updated_ms: snapshots.last().map(|s| s.timestamp * 1000).unwrap_or(now_ms),
                pair_count: analyzed.len(),
                error: None,
            });
            analyzed
        } else {
            let (cached_pairs, cached_ts) = db
                .as_deref()
                .map(|d| load_cached_source(d, league, "GGG_1H"))
                .unwrap_or_default();
            let status = if cached_pairs.is_empty() {
                "OFFLINE"
            } else {
                "CACHED"
            };
            sources.push(SourceHealth {
                name: "GGG Official API".to_string(),
                status: status.to_string(),
                last_updated_ms: cached_ts,
                pair_count: cached_pairs.len(),
                error: Some(last_ggg_err.unwrap_or_else(|| "No GGG market pairs".to_string())),
            });
            cached_pairs
        };

        if snapshots.is_empty() {
            let cat = catalog.get_or_insert_with(|| ScoutCatalog::from_trade_static(&[]));
            for (asset, scout_present) in [("divine", scout_divine), ("chaos", scout_chaos)] {
                if !scout_present {
                    if let Some(pair) = ggg_pairs.iter().find(|pair| pair.base_asset == asset && pair.quote_asset == "exalted" && pair.vwap_rate > 0.0) {
                        if asset == "divine" { cat.divine_to_exalt = pair.vwap_rate; } else { cat.chaos_to_exalt = pair.vwap_rate; }
                        cat.prices_exalt.insert(asset.to_string(), pair.vwap_rate);
                    }
                }
            }
        }

        if let Some(ref mut database) = db {
            if scout_ok && !scout_pairs.is_empty() {
                let inputs = to_snapshot_inputs(&scout_pairs, now_ms);
                let _ = database.insert_market_snapshots(league, "SCOUT", &inputs);
            }
            if !snapshots.is_empty() && !ggg_pairs.is_empty() {
                let inputs = to_snapshot_inputs(&ggg_pairs, snapshots.last().map(|s| s.timestamp * 1000).unwrap_or(now_ms));
                let _ = database.insert_market_snapshots(league, "GGG_1H", &inputs);
            }
        }

        let bridge_market_pairs: Vec<MarketPair> = ggg_pairs
            .iter()
            .chain(scout_pairs.iter())
            .filter(|p| p.kind == "spread")
            .cloned()
            .collect();

        let mut combined_map: HashMap<String, MarketPair> = HashMap::new();
        for p in ggg_pairs {
            combined_map.insert(p.id.clone(), p);
        }

        let mut liquid_scout: Vec<MarketPair> = scout_pairs
            .into_iter()
            .filter(|p| p.hourly_volume_div >= 2.0)
            .collect();
        liquid_scout.sort_by(|a, b| {
            b.hourly_volume_div
                .partial_cmp(&a.hourly_volume_div)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for mut p in liquid_scout.into_iter().take(60) {
            // Scout keeps its own names/icons; static metadata only fills a missing icon.
            if p.base_icon_url.is_none() {
                p.base_icon_url =
                    resolve_icon_url(&p.base_asset, &p.base_asset, &p.base_name, catalog.as_ref());
            }
            if p.quote_icon_url.is_none() {
                p.quote_icon_url = resolve_icon_url(
                    &p.quote_asset,
                    &p.quote_asset,
                    &p.quote_name,
                    catalog.as_ref(),
                );
            }
            let key = format!("scout:{}", p.id);
            p.id = key.clone();
            combined_map.insert(key, p);
        }

        let since_24h_ms = now_ms - 24 * 3600 * 1000;
        if let Some(database) = db {
            for pair in combined_map.values_mut() {
                if let Ok(history) = database.load_pair_history(league, &pair.id, since_24h_ms) {
                    if !history.is_empty() {
                        apply_persistence_and_signals(pair, &history);
                    }
                }
                compute_risk_and_turnover(pair, 1.0, 1.0);
            }
        } else {
            for pair in combined_map.values_mut() {
                compute_risk_and_turnover(pair, 1.0, 1.0);
            }
        }

        let mut pairs: Vec<MarketPair> = combined_map.into_values().collect();
        pairs.sort_by(|a, b| {
            let score_a = pair_rank_score(a);
            let score_b = pair_rank_score(b);
            score_b
                .partial_cmp(&score_a)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let catalog_items = catalog
            .as_ref()
            .map(|c| c.to_catalog_items())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(default_currency_catalog);
        let divine_to_exalt = catalog.as_ref().map(|c| c.divine_to_exalt).unwrap_or(150.0);
        let chaos_to_exalt = catalog.as_ref().map(|c| c.chaos_to_exalt).unwrap_or(4.0);

        MarketRefreshResult {
            league: league.to_string(),
            updated_at_ms: now_ms,
            pairs,
            sources,
            catalog_items,
            divine_to_exalt,
            chaos_to_exalt,
            bridge_market_pairs,
        }
    }

    pub async fn fetch_raw_sources(
        &self,
        league: &str,
    ) -> (Result<Vec<MarketPair>, String>, Result<Vec<MarketPair>, String>) {
        tokio::join!(self.fetch_ggg(league), self.fetch_scout(league))
    }

    pub fn finalize_refresh(
        &self,
        league: &str,
        ggg_res: Result<Vec<MarketPair>, String>,
        scout_res: Result<Vec<MarketPair>, String>,
        db: Option<&mut Database>,
    ) -> MarketRefreshResult {
        let now_ms = Utc::now().timestamp_millis();

        let mut sources = Vec::new();
        let mut combined_map: HashMap<String, MarketPair> = HashMap::new();
        let mut icon_map: HashMap<String, String> = HashMap::new();

        // Process Poe2Scout first so we collect icon URLs for enrichment.
        let scout_pairs = match scout_res {
            Ok(pairs) => {
                for p in &pairs {
                    if let Some(url) = &p.base_icon_url {
                        icon_map.insert(p.base_asset.clone(), url.clone());
                    }
                    if let Some(url) = &p.quote_icon_url {
                        icon_map.insert(p.quote_asset.clone(), url.clone());
                    }
                }
                sources.push(SourceHealth {
                    name: "Poe2Scout".to_string(),
                    status: "LIVE".to_string(),
                    last_updated_ms: now_ms,
                    pair_count: pairs.len(),
                    error: None,
                });
                pairs
            }
            Err(err) => {
                let (cached_pairs, cached_ts) = db
                    .as_deref()
                    .map(|d| load_cached_source(d, league, "SCOUT"))
                    .unwrap_or_default();
                let status = if cached_pairs.is_empty() {
                    "OFFLINE"
                } else {
                    "CACHED"
                };
                for p in &cached_pairs {
                    if let Some(url) = &p.base_icon_url {
                        icon_map.insert(p.base_asset.clone(), url.clone());
                    }
                }
                sources.push(SourceHealth {
                    name: "Poe2Scout".to_string(),
                    status: status.to_string(),
                    last_updated_ms: cached_ts,
                    pair_count: cached_pairs.len(),
                    error: Some(err),
                });
                cached_pairs
            }
        };

        let ggg_pairs = match ggg_res {
            Ok(pairs) => {
                sources.push(SourceHealth {
                    name: "GGG Official API".to_string(),
                    status: "LIVE".to_string(),
                    last_updated_ms: now_ms,
                    pair_count: pairs.len(),
                    error: None,
                });
                pairs
            }
            Err(err) => {
                let (cached_pairs, cached_ts) = db
                    .as_deref()
                    .map(|d| load_cached_source(d, league, "GGG_1H"))
                    .unwrap_or_default();
                let status = if cached_pairs.is_empty() {
                    "OFFLINE"
                } else {
                    "CACHED"
                };
                sources.push(SourceHealth {
                    name: "GGG Official API".to_string(),
                    status: status.to_string(),
                    last_updated_ms: cached_ts,
                    pair_count: cached_pairs.len(),
                    error: Some(err),
                });
                cached_pairs
            }
        };

        // Persist fresh live snapshots into SQLite before computing multi-hour persistence.
        if let Some(database) = db {
            if sources
                .iter()
                .any(|s| s.name == "Poe2Scout" && s.status == "LIVE")
                && !scout_pairs.is_empty()
            {
                let inputs = to_snapshot_inputs(&scout_pairs, now_ms);
                let _ = database.insert_market_snapshots(league, "SCOUT", &inputs);
            }
            if sources
                .iter()
                .any(|s| s.name == "GGG Official API" && s.status == "LIVE")
                && !ggg_pairs.is_empty()
            {
                let inputs = to_snapshot_inputs(&ggg_pairs, now_ms);
                let _ = database.insert_market_snapshots(league, "GGG_1H", &inputs);
            }

            // Merge: Scout first, then GGG overwrites matching IDs while keeping icon URLs.
            for p in scout_pairs {
                combined_map.insert(p.id.clone(), p);
            }
            for mut p in ggg_pairs {
                if p.base_icon_url.is_none() {
                    p.base_icon_url = icon_map.get(&p.base_asset).cloned();
                }
                if p.quote_icon_url.is_none() {
                    p.quote_icon_url = icon_map.get(&p.quote_asset).cloned();
                }
                combined_map.insert(p.id.clone(), p);
            }

            let since_ms = now_ms - 12 * 3600 * 1000;
            for pair in combined_map.values_mut() {
                if let Ok(history) = database.load_pair_history(league, &pair.id, since_ms) {
                    apply_persistence_and_signals(pair, &history);
                }
            }
        } else {
            for p in scout_pairs {
                combined_map.insert(p.id.clone(), p);
            }
            for mut p in ggg_pairs {
                if p.base_icon_url.is_none() {
                    p.base_icon_url = icon_map.get(&p.base_asset).cloned();
                }
                if p.quote_icon_url.is_none() {
                    p.quote_icon_url = icon_map.get(&p.quote_asset).cloned();
                }
                combined_map.insert(p.id.clone(), p);
            }
        }

        let mut pairs: Vec<MarketPair> = combined_map.into_values().collect();
        pairs.sort_by(|a, b| {
            let score_a = pair_rank_score(a);
            let score_b = pair_rank_score(b);
            score_b
                .partial_cmp(&score_a)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        MarketRefreshResult {
            league: league.to_string(),
            updated_at_ms: now_ms,
            pairs,
            sources,
            catalog_items: default_currency_catalog(),
            divine_to_exalt: 150.0,
            chaos_to_exalt: 4.0,
            bridge_market_pairs: Vec::new(),
        }
    }

    /// Fetches both GGG Official Currency Exchange API and Poe2Scout concurrently,
    /// persisting fresh snapshots to SQLite and gracefully falling back to the last
    /// cached SQLite snapshot if either source is offline.
    pub async fn refresh_all(&self, league: &str, db: Option<&mut Database>) -> MarketRefreshResult {
        let (ggg_res, scout_res) = self.fetch_raw_sources(league).await;
        self.finalize_refresh(league, ggg_res, scout_res, db)
    }

    pub async fn fetch_leagues(&self) -> Result<Vec<LeagueInfo>, String> {
        let resp = self
            .client
            .get(POE2SCOUT_LEAGUES_URL)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("Poe2Scout leagues request failed: {}", e))?;

        if !resp.status().is_success() {
            return Err(format!("Poe2Scout leagues HTTP {}", resp.status().as_u16()));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Poe2Scout leagues invalid JSON: {}", e))?;

        let parsed = parse_poe2scout_leagues_json(&body);
        if parsed.is_empty() {
            Ok(default_leagues())
        } else {
            Ok(parsed)
        }
    }

    pub async fn fetch_ggg(&self, league: &str) -> Result<Vec<MarketPair>, String> {
        let url = if self.ggg_url.starts_with("https://web.poecdn.com/")
            && !self
                .ggg_url
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .map(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false)
        {
            let now_secs = Utc::now().timestamp();
            let completed_hour_ts = (now_secs / 3600) * 3600 - 3600;
            format!("{}/{}", self.ggg_url.trim_end_matches('/'), completed_hour_ts)
        } else {
            self.ggg_url.clone()
        };

        let mut resp = self
            .client
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("GGG API request failed: {}", e))?;

        if resp.status().as_u16() == 404 && self.ggg_url.starts_with("https://web.poecdn.com/") {
            let now_secs = Utc::now().timestamp();
            let prev_hour_ts = (now_secs / 3600) * 3600 - 7200;
            let fallback_url = format!("{}/{}", self.ggg_url.trim_end_matches('/'), prev_hour_ts);
            resp = self
                .client
                .get(&fallback_url)
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|e| format!("GGG API request failed: {}", e))?;
        }

        if !resp.status().is_success() {
            return Err(format!("GGG API HTTP {}", resp.status().as_u16()));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("GGG API invalid JSON: {}", e))?;

        Ok(parse_ggg_markets_json(&body, league))
    }

    pub async fn fetch_scout(&self, league: &str) -> Result<Vec<MarketPair>, String> {
        let encoded_league = percent_encode_path(if league.trim().is_empty() {
            "Standard"
        } else {
            league.trim()
        });
        let resp = if self.scout_url.contains("{league}") {
            let url = self.scout_url.replace("{league}", &encoded_league);
            self.client
                .get(&url)
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|e| format!("Poe2Scout request failed: {}", e))?
        } else {
            self.client
                .get(&self.scout_url)
                .query(&[("league", league)])
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|e| format!("Poe2Scout request failed: {}", e))?
        };

        if !resp.status().is_success() {
            return Err(format!("Poe2Scout HTTP {}", resp.status().as_u16()));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Poe2Scout invalid JSON: {}", e))?;

        Ok(parse_poe2scout_json(&body))
    }
}

fn load_cached_source(db: &Database, league: &str, source: &str) -> (Vec<MarketPair>, i64) {
    match db.load_latest_market_snapshots(league, Some(source)) {
        Ok(rows) => {
            let mut max_ts = 0i64;
            let mut pairs = Vec::with_capacity(rows.len());
            for (json_str, ts) in rows {
                if ts > max_ts {
                    max_ts = ts;
                }
                if let Ok(pair) = serde_json::from_str::<MarketPair>(&json_str) {
                    pairs.push(pair);
                }
            }
            (pairs, max_ts)
        }
        Err(_) => (Vec::new(), 0),
    }
}

fn to_snapshot_inputs(pairs: &[MarketPair], captured_at: i64) -> Vec<MarketSnapshotInput> {
    pairs
        .iter()
        .filter_map(|p| {
            let payload_json = serde_json::to_string(p).ok()?;
            Some(MarketSnapshotInput {
                pair_id: p.id.clone(),
                base_asset: p.base_asset.clone(),
                quote_asset: p.quote_asset.clone(),
                vwap_rate: p.vwap_rate,
                low_rate: p.low_rate,
                high_rate: p.high_rate,
                hourly_volume_div: p.hourly_volume_div,
                spread_pct: p.spread_pct,
                payload_json,
                captured_at,
            })
        })
        .collect()
}

pub fn pair_rank_score(p: &MarketPair) -> f64 {
    let cap_div = if p.safe_cap_div > 0.0 {
        p.safe_cap_div
    } else {
        (p.hourly_volume_div * 0.10).max(0.0)
    };
    let est_profit = cap_div.min(20.0) * (p.spread_pct / 100.0);
    let win_factor = (p.winrate_pct / 100.0).max(0.25);
    est_profit * win_factor
}

fn percent_encode_path(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn normalize_icon_url(raw: Option<&str>) -> Option<String> {
    raw.map(|s| s.trim().replace(".com//", ".com/"))
        .filter(|s| !s.is_empty())
}

fn ggg_anchor_rank(raw_id: &str) -> u8 {
    let low = raw_id.trim().to_lowercase();
    let tail = low.rsplit('/').next().unwrap_or(&low);
    if matches!(low.as_str(), "exalt" | "exalted" | "exalted-orb")
        || tail == "currencyaddmodtorare"
    {
        3
    } else if matches!(low.as_str(), "chaos" | "chaos-orb") || tail == "currencyrerollrare" {
        2
    } else if matches!(low.as_str(), "divine" | "divine-orb") || tail == "currencymodvalues" {
        1
    } else {
        0
    }
}

fn canonical_ggg_asset_id(raw_id: &str) -> String {
    let trimmed = raw_id.trim();
    let low = trimmed.to_lowercase();
    let tail = low.rsplit('/').next().unwrap_or(&low);
    match tail {
        "currencyaddmodtorare" => "exalted".to_string(),
        "currencymodvalues" => "divine".to_string(),
        "currencyrerollrare" => "chaos".to_string(),
        "currencyduplicate" => "mirror".to_string(),
        "currencyremovemod" => "annul".to_string(),
        "currencyupgradetorare" => "alchemy".to_string(),
        "currencycorrupt" => "vaal".to_string(),
        "currencyupgrademagictorare" => "regal".to_string(),
        "currencygemquality" => "gemcutters-prism".to_string(),
        "currencyjewellerorb" => "lesser-jewellers-orb".to_string(),
        "currencyjewellerorb2" => "greater-jewellers-orb".to_string(),
        "currencyjewellerorb3" => "perfect-jewellers-orb".to_string(),
        "currencyupgradetomagic" => "orb-of-transmutation".to_string(),
        "currencyaddmodtomagic" => "orb-of-augmentation".to_string(),
        "currencyquality" => "armourers-scrap".to_string(),
        "currencyweaponquality" => "blacksmiths-whetstone".to_string(),
        "currencyflaskquality" => "glassblowers-bauble".to_string(),
        other => other.to_string(),
    }
}

pub fn parse_poe2scout_leagues_json(body: &Value) -> Vec<LeagueInfo> {
    let Some(arr) = body.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(name) = item
            .get("Value")
            .or_else(|| item.get("value"))
            .or_else(|| item.get("Name"))
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let short_name = item
            .get("ShortName")
            .or_else(|| item.get("shortName"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let is_current = item
            .get("IsCurrent")
            .or_else(|| item.get("isCurrent"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let divine_price = item
            .get("DivinePrice")
            .or_else(|| item.get("divinePrice"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        out.push(LeagueInfo {
            name,
            short_name,
            is_current,
            divine_price,
        });
    }
    out.sort_by(|a, b| {
        b.is_current
            .cmp(&a.is_current)
            .then_with(|| {
                let a_std = a.name == "Standard" || a.name == "Hardcore";
                let b_std = b.name == "Standard" || b.name == "Hardcore";
                b_std.cmp(&a_std)
            })
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[derive(Debug, Clone)]
pub struct RawGggPair {
    pub base_asset: String,
    pub quote_asset: String,
    pub base_name: String,
    pub quote_name: String,
    pub base_icon_url: Option<String>,
    pub quote_icon_url: Option<String>,
    pub volume_base: f64,
    pub volume_quote: f64,
    pub vwap_rate: f64,
    pub low_rate: f64,
    pub high_rate: f64,
    pub lowest_stock_base: f64,
    pub lowest_stock_quote: f64,
    pub highest_stock_base: f64,
    pub highest_stock_quote: f64,
}

#[derive(Debug, Clone)]
pub struct ParsedGggSnapshot {
    pub timestamp: i64,
    pub divine_to_exalt: f64,
    pub chaos_to_exalt: f64,
    pub pairs: Vec<RawGggPair>,
    pub item_prices_exalt: HashMap<String, f64>,
}

struct DirectedMetrics {
    limit_ratio: f64,
    spread_factor: f64,
}

fn has_stock_data(p: &RawGggPair) -> bool {
    p.highest_stock_base > 0.0 || p.highest_stock_quote > 0.0
}

fn is_two_sided_pair(p: &RawGggPair) -> bool {
    if !has_stock_data(p) {
        return true;
    }
    p.lowest_stock_base > 0.0 && p.lowest_stock_quote > 0.0
}

fn directed_metrics(p: &RawGggPair, base_to_quote: bool) -> Option<DirectedMetrics> {
    if p.vwap_rate <= 0.0 || p.low_rate <= 0.0 || p.high_rate <= 0.0 {
        return None;
    }
    let has_stock = has_stock_data(p);
    let (raw_vwap, min_ratio, max_ratio, low_stock_to) = if base_to_quote {
        (
            p.vwap_rate,
            p.low_rate.min(p.vwap_rate),
            p.high_rate.max(p.vwap_rate),
            p.lowest_stock_quote,
        )
    } else {
        let inv_vwap = 1.0 / p.vwap_rate;
        let inv_high = 1.0 / p.high_rate;
        let inv_low = 1.0 / p.low_rate;
        (
            inv_vwap,
            inv_high.min(inv_vwap),
            inv_low.max(inv_vwap),
            p.lowest_stock_base,
        )
    };
    if min_ratio <= 0.0 {
        return None;
    }
    let spread_factor = max_ratio / min_ratio;
    let two_sided_to = if has_stock { low_stock_to > 0.0 } else { true };

    let mut conservative_vwap = raw_vwap;
    if spread_factor > 1.6 {
        let geom_mid = (min_ratio * max_ratio).sqrt();
        if !two_sided_to || spread_factor > 2.5 {
            conservative_vwap = raw_vwap.min(min_ratio * 1.1);
        } else {
            conservative_vwap = raw_vwap.min(geom_mid);
        }
    } else if !two_sided_to && spread_factor > 1.2 {
        conservative_vwap = raw_vwap.min(min_ratio * 1.1);
    }

    let limit_ratio = if spread_factor <= 2.0 {
        let capped_max = max_ratio.min(conservative_vwap * 1.25);
        if capped_max > conservative_vwap {
            conservative_vwap + 0.35 * (capped_max - conservative_vwap)
        } else {
            conservative_vwap
        }
    } else {
        let geom_mid = (min_ratio * max_ratio).sqrt();
        raw_vwap.min(geom_mid).min(conservative_vwap * 1.35)
    };

    Some(DirectedMetrics {
        limit_ratio,
        spread_factor,
    })
}

fn raw_spread_roi(p: &RawGggPair) -> f64 {
    if p.low_rate <= 0.0 || p.vwap_rate <= 0.0 || p.high_rate <= p.low_rate || p.volume_base < 10.0 {
        return 0.0;
    }
    if !is_two_sided_pair(p) {
        return 0.0;
    }
    let (Some(m_sell), Some(m_buy)) = (directed_metrics(p, true), directed_metrics(p, false)) else {
        return 0.0;
    };
    if m_sell.spread_factor > 2.5 {
        return 0.0;
    }
    let roi = (m_buy.limit_ratio * m_sell.limit_ratio - 1.0) * 100.0;
    if roi > 0.1 && roi <= 45.0 {
        roi
    } else {
        0.0
    }
}

fn pair_volume_div(p: &RawGggPair, snap: &ParsedGggSnapshot) -> f64 {
    let div_ex = if snap.divine_to_exalt > 0.0 {
        snap.divine_to_exalt
    } else {
        150.0
    };
    if p.quote_asset == "divine" {
        return p.volume_quote;
    }
    if p.base_asset == "divine" {
        return p.volume_base;
    }
    if p.quote_asset == "exalted" {
        return p.volume_quote / div_ex;
    }
    if p.quote_asset == "chaos" {
        return (p.volume_quote * snap.chaos_to_exalt) / div_ex;
    }
    if let Some(&base_ex) = snap.item_prices_exalt.get(&p.base_asset) {
        if base_ex > 0.0 {
            return (p.volume_base * base_ex) / div_ex;
        }
    }
    if let Some(&quote_ex) = snap.item_prices_exalt.get(&p.quote_asset) {
        if quote_ex > 0.0 {
            return (p.volume_quote * quote_ex) / div_ex;
        }
    }
    0.0
}

fn item_div_price(snap: &ParsedGggSnapshot, item_id: &str) -> Option<f64> {
    let div_ex = if snap.divine_to_exalt > 0.0 {
        snap.divine_to_exalt
    } else {
        150.0
    };
    if item_id == "divine" {
        return Some(1.0);
    }
    if item_id == "exalted" {
        return Some(1.0 / div_ex);
    }
    if item_id == "chaos" {
        return Some(snap.chaos_to_exalt / div_ex);
    }
    if let Some(&ex_val) = snap.item_prices_exalt.get(item_id) {
        if ex_val > 0.0 {
            return Some(ex_val / div_ex);
        }
    }
    None
}

fn compute_trend_winrate(series: &[f64], spread_pct: f64, hourly_vol_div: f64) -> (f64, f64) {
    let clean: Vec<f64> = series.iter().copied().filter(|p| *p > 0.0).collect();
    if clean.len() < 2 {
        let mut base = (50.0 + spread_pct.max(0.0) * 1.5).min(72.0);
        if hourly_vol_div < 10.0 {
            base = base.min(58.0);
        }
        return (round2(base.clamp(5.0, 99.0)), 0.0);
    }

    let cushion = ((spread_pct.max(0.0) / 100.0) * 0.75).max(0.005);
    let mut wins = 0usize;
    let mut total = 0usize;
    for i in 0..clean.len().saturating_sub(1) {
        let end = (i + 4).min(clean.len());
        let horizon = &clean[i + 1..end];
        if horizon.is_empty() {
            continue;
        }
        total += 1;
        let max_h = horizon.iter().copied().fold(0.0_f64, f64::max);
        if max_h >= clean[i] * (1.0 - cushion) {
            wins += 1;
        }
    }
    let backtest_rate = if total > 0 {
        (wins as f64 / total as f64) * 100.0
    } else {
        55.0
    };

    let slope_24h = if clean.len() >= 2 && clean[0] > 0.0 {
        ((clean[clean.len() - 1] - clean[0]) / clean[0]) * 100.0
    } else {
        0.0
    };
    let slope_adj = if slope_24h < -5.0 {
        ((slope_24h + 5.0) * 1.5).max(-35.0)
    } else if slope_24h > 0.0 {
        (slope_24h * 0.3).min(6.0)
    } else {
        0.0
    };

    let mut score = backtest_rate + slope_adj;
    if hourly_vol_div < 10.0 {
        score = score.min(60.0);
    }
    (round2(score.clamp(5.0, 99.0)), round2(slope_24h))
}

pub fn parse_ggg_snapshot(
    body: &Value,
    league_filter: &str,
    hour_ts: i64,
    catalog: Option<&ScoutCatalog>,
) -> ParsedGggSnapshot {
    let mut snap = ParsedGggSnapshot {
        timestamp: hour_ts,
        divine_to_exalt: catalog.map(|c| c.divine_to_exalt).unwrap_or(150.0),
        chaos_to_exalt: catalog.map(|c| c.chaos_to_exalt).unwrap_or(4.0),
        pairs: Vec::new(),
        item_prices_exalt: HashMap::new(),
    };
    let Some(markets) = body.get("markets").and_then(|v| v.as_array()) else {
        return snap;
    };
    let league_lower = league_filter.trim().to_lowercase();

    for m in markets {
        if let Some(m_league) = m.get("league").and_then(|v| v.as_str()) {
            if !league_lower.is_empty() && m_league.to_lowercase() != league_lower {
                continue;
            }
        }
        let Some(market_id) = m.get("market_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some((raw_a, raw_b)) = split_pair_id_raw(market_id) else {
            continue;
        };
        let (raw_base, raw_quote) = if ggg_anchor_rank(&raw_a) > ggg_anchor_rank(&raw_b) {
            (raw_b, raw_a)
        } else {
            (raw_a, raw_b)
        };

        let vol_base = obj_f64_ci(m.get("volume_traded"), &raw_base);
        let vol_quote = obj_f64_ci(m.get("volume_traded"), &raw_quote);
        if vol_base <= 0.0 || vol_quote <= 0.0 {
            continue;
        }
        let vwap_rate = vol_quote / vol_base;
        let r_low = extract_ratio_ci(m.get("lowest_ratio"), &raw_base, &raw_quote).unwrap_or(vwap_rate);
        let r_high = extract_ratio_ci(m.get("highest_ratio"), &raw_base, &raw_quote).unwrap_or(vwap_rate);
        let low_rate = r_low.min(r_high).min(vwap_rate);
        let high_rate = r_low.max(r_high).max(vwap_rate);

        let base_asset = canonical_ggg_asset_id(&raw_base);
        let quote_asset = canonical_ggg_asset_id(&raw_quote);
        let base_name = resolve_display_name(&raw_base, catalog);
        let quote_name = resolve_display_name(&raw_quote, catalog);
        let base_icon_url = resolve_icon_url(&raw_base, &base_asset, &base_name, catalog);
        let quote_icon_url = resolve_icon_url(&raw_quote, &quote_asset, &quote_name, catalog);

        let ls_base = obj_f64_ci(m.get("lowest_stock"), &raw_base);
        let ls_quote = obj_f64_ci(m.get("lowest_stock"), &raw_quote);
        let hs_base = obj_f64_ci(m.get("highest_stock"), &raw_base);
        let hs_quote = obj_f64_ci(m.get("highest_stock"), &raw_quote);

        snap.pairs.push(RawGggPair {
            base_asset,
            quote_asset,
            base_name: base_name.clone(),
            quote_name: quote_name.clone(),
            base_icon_url,
            quote_icon_url,
            volume_base: vol_base,
            volume_quote: vol_quote,
            vwap_rate,
            low_rate,
            high_rate,
            lowest_stock_base: ls_base,
            lowest_stock_quote: ls_quote,
            highest_stock_base: hs_base,
            highest_stock_quote: hs_quote,
        });
    }

    // 2-pass Exalt price derivation (matching ggg_provider.py _derive_exalt_prices)
    for p in &snap.pairs {
        if p.quote_asset == "exalted" {
            snap.item_prices_exalt.insert(p.base_asset.clone(), p.vwap_rate);
            snap.item_prices_exalt.insert("exalted".to_string(), 1.0);
            if p.base_asset == "divine" {
                snap.divine_to_exalt = p.vwap_rate;
            } else if p.base_asset == "chaos" {
                snap.chaos_to_exalt = p.vwap_rate;
            }
        }
    }
    for p in &snap.pairs {
        if !snap.item_prices_exalt.contains_key(&p.base_asset) {
            if p.quote_asset == "divine" {
                snap.item_prices_exalt
                    .insert(p.base_asset.clone(), p.vwap_rate * snap.divine_to_exalt);
            } else if p.quote_asset == "chaos" {
                snap.item_prices_exalt
                    .insert(p.base_asset.clone(), p.vwap_rate * snap.chaos_to_exalt);
            }
        }
    }

    snap
}

pub fn compute_risk_and_turnover(pair: &mut MarketPair, spread_factor: f64, budget_div: f64) {
    let vol = pair.hourly_volume_div.max(0.01);
    pair.est_fill_time_min = round2((budget_div / vol * 60.0).clamp(1.0, 720.0));
    let cap = if pair.safe_cap_div > 0.0 {
        pair.safe_cap_div
    } else {
        vol * 0.10
    };
    pair.capital_turnover_pct = round2(((cap / vol) * 100.0).min(100.0));

    let flat_prices = pair.price_history.len() >= 3 && {
        let min_p = pair.price_history.iter().copied().fold(f64::INFINITY, f64::min);
        let max_p = pair.price_history.iter().copied().fold(0.0_f64, f64::max);
        (max_p - min_p).abs() < 1e-9
    };
    pair.is_stagnant = pair.hourly_volume_div < 1.0 || flat_prices;

    let mut score = 0.0_f64;
    let mut flags = Vec::new();
    if pair.slope_24h_pct <= -8.0 {
        score += 35.0;
        flags.push(format!("Falling Knife ({:+.1}%)", pair.slope_24h_pct));
    } else if pair.slope_24h_pct <= -5.0 {
        score += 20.0;
        flags.push(format!("Dumping ({:+.1}%)", pair.slope_24h_pct));
    }
    if pair.hourly_volume_div < 10.0 {
        score += 20.0;
        flags.push("Thin Liquidity (<10 Div/h)".to_string());
    }
    if spread_factor > 2.0 {
        score += 15.0;
        flags.push("Wide Spread".to_string());
    }
    if pair.bait_wall {
        score += 25.0;
        flags.push("Bait / One-Sided Book".to_string());
    }
    if pair.is_stagnant {
        score += 20.0;
        flags.push("Stagnant Market".to_string());
    }
    if pair.signals.iter().any(|s| s == "DRYING") {
        score += 15.0;
        flags.push("Drying Volume".to_string());
    }
    pair.risk_score = score.min(100.0);
    pair.is_high_risk = pair.risk_score >= 55.0;
    pair.risk_flags = flags;
}

pub fn enrich_pairs_with_budget(
    pairs: &mut [MarketPair],
    budget_amount: f64,
    budget_currency: &str,
    div_ex: f64,
    chaos_ex: f64,
    gold_cap: Option<u64>,
    balances: &[crate::ledger::AssetBalance],
) {
    let safe_budget = if budget_amount > 0.0 && budget_amount.is_finite() {
        budget_amount
    } else {
        100.0
    };
    for pair in pairs.iter_mut() {
        if pair.legs.is_empty() && pair.vwap_rate > 0.0 {
            let buy_r = if pair.low_rate > 0.0 {
                1.0 / pair.low_rate
            } else {
                1.0 / pair.vwap_rate
            };
            let sell_r = if pair.high_rate > 0.0 {
                pair.high_rate
            } else {
                pair.vwap_rate
            };
            pair.legs = vec![
                crate::solver::RouteLegInput {
                    have_asset: pair.quote_asset.clone(),
                    want_asset: pair.base_asset.clone(),
                    have_name: pair.quote_name.clone(),
                    want_name: pair.base_name.clone(),
                    effective_ratio: buy_r,
                    source: pair.source.clone(),
                    fillable_pct: 100.0,
                },
                crate::solver::RouteLegInput {
                    have_asset: pair.base_asset.clone(),
                    want_asset: pair.quote_asset.clone(),
                    have_name: pair.base_name.clone(),
                    want_name: pair.quote_name.clone(),
                    effective_ratio: sell_r,
                    source: pair.source.clone(),
                    fillable_pct: 100.0,
                },
            ];
        }
        if !pair.legs.is_empty() {
            let first = &pair.legs[0];
            let held = balances.iter().find(|balance| {
                crate::solver::same_asset(&balance.asset_id, &first.have_asset)
            });
            let (amount, currency) = if let Some(balance) = held.filter(|b| b.free_qty >= 1.0) {
                let amount = if crate::solver::same_asset(budget_currency, &first.have_asset) {
                    balance.free_qty.min(safe_budget)
                } else {
                    balance.free_qty
                };
                (amount, first.have_asset.as_str())
            } else if balances.is_empty() {
                (safe_budget, budget_currency)
            } else {
                let free = balances.iter().find(|balance| {
                    crate::solver::same_asset(&balance.asset_id, budget_currency)
                }).map_or(0.0, |balance| balance.free_qty);
                (safe_budget.min(free), budget_currency)
            };
            pair.execution_plan = Some(crate::solver::simulate_route_execution(
                &pair.legs,
                amount,
                currency,
                div_ex,
                chaos_ex,
                gold_cap,
            ));
        }
    }
}

/// Display name and icon for an asset of the current digest: the digest's own resolved labels
/// first, then existing Scout/static lookups, and only then the asset-id fallback.
fn digest_asset_label(
    asset_index: &HashMap<String, (String, Option<String>)>,
    catalog: Option<&ScoutCatalog>,
    asset_id: &str,
) -> (String, Option<String>) {
    if let Some((name, icon)) = asset_index.get(asset_id) {
        return (name.clone(), icon.clone());
    }
    let name = resolve_display_name(asset_id, catalog);
    let icon = resolve_icon_url(asset_id, asset_id, &name, catalog);
    (name, icon)
}

pub fn analyze_ggg_snapshots(
    snapshots: &[ParsedGggSnapshot],
    catalog: Option<&ScoutCatalog>,
) -> Vec<MarketPair> {
    analyze_ggg_snapshots_for_wallet(snapshots, catalog, &[])
}

fn analyze_ggg_snapshots_for_wallet(
    snapshots: &[ParsedGggSnapshot],
    catalog: Option<&ScoutCatalog>,
    balances: &[crate::ledger::AssetBalance],
) -> Vec<MarketPair> {
    let Some(latest) = snapshots.last() else {
        return Vec::new();
    };
    let history = &snapshots[..snapshots.len().saturating_sub(1)];
    let div_ex = if latest.divine_to_exalt > 0.0 {
        latest.divine_to_exalt
    } else {
        150.0
    };

    // Canonical asset id -> (resolved name, icon) taken from the digest itself, so display names
    // are never re-derived from a lowercased graph id. First label wins; a later pair never donates
    // a conflicting icon to an already-named asset.
    let mut asset_index: HashMap<String, (String, Option<String>)> = HashMap::new();
    for p in &latest.pairs {
        asset_index
            .entry(p.base_asset.clone())
            .or_insert_with(|| (p.base_name.clone(), p.base_icon_url.clone()));
        asset_index
            .entry(p.quote_asset.clone())
            .or_insert_with(|| (p.quote_name.clone(), p.quote_icon_url.clone()));
    }

    let mut out = Vec::new();
    for min_vol in [10.0_f64, 2.0_f64] {
        out.clear();
        for p in &latest.pairs {
            let vol_div = pair_volume_div(p, latest);
            if vol_div < min_vol {
                continue;
            }
            let roi_pct = raw_spread_roi(p);
            if roi_pct <= 0.1 {
                continue;
            }

            let safe_cap_div = round2(0.10 * vol_div);
            let one_div_ex = div_ex.max(1.0);
            let profit_ex = one_div_ex * (roi_pct / 100.0);
            let g_buy = crate::solver::estimate_poe2_gold_fee(
                &p.base_asset,
                (one_div_ex / p.vwap_rate.max(1e-6)).ceil() as u64,
            );
            let g_sell =
                crate::solver::estimate_poe2_gold_fee(&p.quote_asset, one_div_ex.ceil() as u64);
            let total_gold = (g_buy + g_sell).max(1) as f64;
            let profit_per_10k_gold = round2((profit_ex / total_gold) * 10_000.0);

            let mut prior_rois = Vec::new();
            let mut prior_vols = Vec::new();
            let mut price_series = Vec::new();
            for h_snap in history {
                if let Some(hp) = h_snap
                    .pairs
                    .iter()
                    .find(|hp| hp.base_asset == p.base_asset && hp.quote_asset == p.quote_asset)
                {
                    prior_rois.push(raw_spread_roi(hp));
                    let hv = pair_volume_div(hp, h_snap);
                    if hv > 0.0 {
                        prior_vols.push(hv);
                    }
                } else {
                    prior_rois.push(0.0);
                }
                if let Some(pd) = item_div_price(h_snap, &p.base_asset) {
                    price_series.push(pd);
                }
            }
            if let Some(pd) = item_div_price(latest, &p.base_asset) {
                price_series.push(pd);
            }

            let mut all_rois = prior_rois;
            all_rois.push(roi_pct);
            let persistence_window = all_rois.len().max(1) as u32;
            let persistence_hits = all_rois.iter().filter(|r| **r > 0.5).count() as u32;

            let (winrate_pct, slope_24h) = compute_trend_winrate(&price_series, roi_pct, vol_div);

            let mut drift_pct = None;
            if let Some(cat) = catalog {
                if let (Some(&ggg_ex), Some(&scout_ex)) = (
                    latest.item_prices_exalt.get(&p.base_asset),
                    cat.prices_exalt.get(&p.base_asset),
                ) {
                    if ggg_ex > 0.0 && scout_ex > 0.0 && cat.divine_to_exalt > 0.0 {
                        let ggg_div = ggg_ex / div_ex;
                        let scout_div = scout_ex / cat.divine_to_exalt;
                        if ggg_div > 0.0 {
                            drift_pct = Some(round2(((scout_div - ggg_div) / ggg_div) * 100.0));
                        }
                    }
                }
            }

            let mut signals = Vec::new();
            let mut vol_ratio = 1.0_f64;
            if !prior_vols.is_empty() {
                let avg_vol = prior_vols.iter().sum::<f64>() / (prior_vols.len() as f64);
                if avg_vol > 0.0 {
                    vol_ratio = round2(vol_div / avg_vol);
                    if vol_div >= avg_vol * 1.5 {
                        signals.push("SURGE".to_string());
                    } else if vol_div <= avg_vol * 0.5 {
                        signals.push("DRYING".to_string());
                    }
                }
            }
            if price_series.len() >= 2 && price_series[price_series.len() - 2] > 0.0 {
                let prev = price_series[price_series.len() - 2];
                let curr = price_series[price_series.len() - 1];
                if ((curr - prev) / prev) * 100.0 >= 8.0 {
                    signals.push("SPIKE".to_string());
                }
            }
            if slope_24h <= -8.0 || drift_pct.map(|d| d <= -5.0).unwrap_or(false) {
                signals.push("DUMP".to_string());
            }
            if persistence_hits >= 3 {
                signals.push("PERSIST".to_string());
            }

            let m_buy = directed_metrics(p, false);
            let m_sell = directed_metrics(p, true);
            let spread_factor = m_sell.as_ref().map(|m| m.spread_factor).unwrap_or(1.0);
            let legs = if let (Some(mb), Some(ms)) = (&m_buy, &m_sell) {
                vec![
                    crate::solver::RouteLegInput {
                        have_asset: p.quote_asset.clone(),
                        want_asset: p.base_asset.clone(),
                        have_name: p.quote_name.clone(),
                        want_name: p.base_name.clone(),
                        effective_ratio: mb.limit_ratio,
                        source: "GGG_1H".to_string(),
                        fillable_pct: 100.0,
                    },
                    crate::solver::RouteLegInput {
                        have_asset: p.base_asset.clone(),
                        want_asset: p.quote_asset.clone(),
                        have_name: p.base_name.clone(),
                        want_name: p.quote_name.clone(),
                        effective_ratio: ms.limit_ratio,
                        source: "GGG_1H".to_string(),
                        fillable_pct: 100.0,
                    },
                ]
            } else {
                Vec::new()
            };

            let mut pair = MarketPair {
                id: format!("{}:{}", p.base_asset, p.quote_asset),
                base_asset: p.base_asset.clone(),
                quote_asset: p.quote_asset.clone(),
                base_name: p.base_name.clone(),
                quote_name: p.quote_name.clone(),
                base_icon_url: p.base_icon_url.clone(),
                quote_icon_url: p.quote_icon_url.clone(),
                vwap_rate: round4(p.vwap_rate),
                low_rate: round4(p.low_rate),
                high_rate: round4(p.high_rate),
                hourly_volume_div: round2(vol_div),
                spread_pct: round2(roi_pct),
                source: "GGG_1H".to_string(),
                persistence_hits,
                persistence_window,
                winrate_pct,
                profit_per_10k_gold,
                safe_cap_div,
                bait_wall: !is_two_sided_pair(p),
                drift_pct,
                signals,
                kind: "spread".to_string(),
                path: vec![p.quote_name.clone(), p.base_name.clone(), p.quote_name.clone()],
                legs,
                slope_24h_pct: slope_24h,
                vol_ratio,
                price_history: price_series,
                est_fill_time_min: 0.0,
                capital_turnover_pct: 0.0,
                risk_score: 0.0,
                is_high_risk: false,
                risk_flags: Vec::new(),
                is_stagnant: false,
                execution_plan: None,
            };
            compute_risk_and_turnover(&mut pair, spread_factor, 1.0);
            out.push(pair);
        }
        if out.len() >= 5 {
            break;
        }
    }

    // Multi-hop arbitrage discovery across major PoE 2 anchor currencies
    let mut edges: Vec<crate::solver::MarketEdge> = Vec::new();
    for p in &latest.pairs {
        let vol_div = pair_volume_div(p, latest);
        if vol_div < 5.0 || !is_two_sided_pair(p) {
            continue;
        }
        if let Some(ms) = directed_metrics(p, true) {
            edges.push(crate::solver::MarketEdge {
                from_asset: p.base_asset.clone(),
                to_asset: p.quote_asset.clone(),
                rate: ms.limit_ratio,
                source: "GGG_1H".to_string(),
                liquidity_from: (p.volume_base * 0.15).max(1.0),
                gold_per_unit_to: 0,
                queue_depth: 0,
                bait_wall: false,
            });
        }
        if let Some(mb) = directed_metrics(p, false) {
            edges.push(crate::solver::MarketEdge {
                from_asset: p.quote_asset.clone(),
                to_asset: p.base_asset.clone(),
                rate: mb.limit_ratio,
                source: "GGG_1H".to_string(),
                liquidity_from: (p.volume_quote * 0.15).max(1.0),
                gold_per_unit_to: 0,
                queue_depth: 0,
                bait_wall: false,
            });
        }
    }

    let mut seen_cycles: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut budgets = std::collections::BTreeMap::from([
        ("exalted".to_string(), 500.0),
        ("chaos".to_string(), 25.0),
        ("divine".to_string(), 5.0),
    ]);
    for balance in balances.iter().filter(|b| b.free_qty.is_finite() && b.free_qty >= 1.0) {
        let id = canonical_ggg_asset_id(&balance.asset_id).replace('_', "-");
        if edges.iter().any(|edge| edge.from_asset == id) {
            budgets.insert(id, balance.free_qty.floor());
        }
    }
    for (anchor, budget_qty) in &budgets {
        let cycles = crate::solver::find_multi_hop_opportunities(&edges, anchor, *budget_qty, 5);
        let mut counts_by_len: std::collections::HashMap<usize, usize> =
            std::collections::HashMap::new();
        for cyc in cycles
            .into_iter()
            .filter(|c| c.roi_pct > 0.5 && c.roi_pct <= 45.0)
        {
            let hop_len = cyc.legs.len();
            let entry = counts_by_len.entry(hop_len).or_insert(0);
            if *entry >= 4 {
                continue;
            }
            let sig_key: String = cyc
                .legs
                .iter()
                .map(|l| format!("{}>{}", l.from_asset, l.to_asset))
                .collect::<Vec<_>>()
                .join("|");
            if !seen_cycles.insert(sig_key.clone()) {
                continue;
            }
            *entry += 1;
            let mut path_names = Vec::new();
            let mut legs = Vec::new();
            for (idx, l) in cyc.legs.iter().enumerate() {
                let from_disp = digest_asset_label(&asset_index, catalog, &l.from_asset).0;
                let to_disp = digest_asset_label(&asset_index, catalog, &l.to_asset).0;
                if idx == 0 {
                    path_names.push(from_disp.clone());
                }
                path_names.push(to_disp.clone());
                legs.push(crate::solver::RouteLegInput {
                    have_asset: l.from_asset.clone(),
                    want_asset: l.to_asset.clone(),
                    have_name: from_disp,
                    want_name: to_disp,
                    effective_ratio: l.rate,
                    source: l.source.clone(),
                    fillable_pct: 100.0,
                });
            }
            let first_asset = cyc.legs.first().map(|l| l.from_asset.as_str()).unwrap_or(anchor);
            let mid_asset = cyc.legs.get(1).map(|l| l.from_asset.as_str()).unwrap_or(anchor);
            let (first_name, first_icon) = digest_asset_label(&asset_index, catalog, first_asset);
            let (mid_name, mid_icon) = digest_asset_label(&asset_index, catalog, mid_asset);
            let mut mp = MarketPair {
                id: format!("hop:{sig_key}"),
                base_asset: mid_asset.to_string(),
                quote_asset: first_asset.to_string(),
                base_name: mid_name.clone(),
                quote_name: first_name.clone(),
                base_icon_url: mid_icon,
                quote_icon_url: first_icon,
                vwap_rate: round4(cyc.legs.first().map(|l| l.rate).unwrap_or(1.0)),
                low_rate: 0.0,
                high_rate: 0.0,
                hourly_volume_div: 25.0,
                spread_pct: round2(cyc.roi_pct),
                source: "GGG_1H".to_string(),
                persistence_hits: 1,
                persistence_window: 1,
                winrate_pct: 65.0,
                profit_per_10k_gold: round2(cyc.profit_per_10k_gold),
                safe_cap_div: 5.0,
                bait_wall: false,
                drift_pct: None,
                signals: vec!["MULTIHOP".to_string()],
                kind: "multihop".to_string(),
                path: path_names,
                legs,
                slope_24h_pct: 0.0,
                vol_ratio: 1.0,
                price_history: Vec::new(),
                est_fill_time_min: 15.0,
                capital_turnover_pct: 20.0,
                risk_score: 15.0,
                is_high_risk: false,
                risk_flags: Vec::new(),
                is_stagnant: false,
                execution_plan: None,
            };
            compute_risk_and_turnover(&mut mp, 1.0, 1.0);
            out.push(mp);
        }
    }

    out
}
pub fn parse_ggg_markets_json(body: &Value, league_filter: &str) -> Vec<MarketPair> {
    let Some(markets) = body.get("markets").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let league_lower = league_filter.trim().to_lowercase();
    let mut div_to_ex = 250.0_f64;

    // First pass: estimate divine -> exalted rate for normalizing volume in Divines.
    for m in markets {
        if let Some(m_league) = m.get("league").and_then(|v| v.as_str()) {
            if !league_lower.is_empty() && m_league.to_lowercase() != league_lower {
                continue;
            }
        }
        let Some(market_id) = m.get("market_id").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some((raw_a, raw_b)) = split_pair_id_raw(market_id) {
            let ca = canonical_ggg_asset_id(&raw_a);
            let cb = canonical_ggg_asset_id(&raw_b);
            if (ca == "exalted" && cb == "divine") || (ca == "divine" && cb == "exalted") {
                let raw_ex = if ca == "exalted" { &raw_a } else { &raw_b };
                let raw_div = if ca == "divine" { &raw_a } else { &raw_b };
                let vol_ex = obj_f64_ci(m.get("volume_traded"), raw_ex);
                let vol_div = obj_f64_ci(m.get("volume_traded"), raw_div);
                if vol_ex > 0.0 && vol_div > 0.0 {
                    div_to_ex = vol_ex / vol_div;
                    break;
                }
            }
        }
    }

    let mut out = Vec::new();
    for m in markets {
        if let Some(m_league) = m.get("league").and_then(|v| v.as_str()) {
            if !league_lower.is_empty() && m_league.to_lowercase() != league_lower {
                continue;
            }
        }
        let Some(market_id) = m.get("market_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some((raw_a, raw_b)) = split_pair_id_raw(market_id) else {
            continue;
        };

        let (raw_base, raw_quote) = if ggg_anchor_rank(&raw_a) > ggg_anchor_rank(&raw_b) {
            (raw_b, raw_a)
        } else {
            (raw_a, raw_b)
        };

        let vol_base = obj_f64_ci(m.get("volume_traded"), &raw_base);
        let vol_quote = obj_f64_ci(m.get("volume_traded"), &raw_quote);
        if vol_base <= 0.0 || vol_quote <= 0.0 {
            continue;
        }
        let vwap_rate = vol_quote / vol_base;

        let low_rate = extract_ratio_ci(m.get("lowest_ratio"), &raw_base, &raw_quote)
            .unwrap_or(vwap_rate);
        let high_rate = extract_ratio_ci(m.get("highest_ratio"), &raw_base, &raw_quote)
            .unwrap_or(vwap_rate);

        let (low_rate, high_rate) = if low_rate > high_rate && high_rate > 0.0 {
            (high_rate, low_rate)
        } else {
            (low_rate, high_rate)
        };

        let effective_vwap = if vwap_rate > 0.0 {
            vwap_rate
        } else if low_rate > 0.0 && high_rate > 0.0 {
            (low_rate + high_rate) * 0.5
        } else {
            continue;
        };

        let spread_pct = if low_rate > 0.0 && high_rate >= low_rate {
            ((high_rate - low_rate) / low_rate) * 100.0
        } else {
            0.0
        };

        let base_asset = canonical_ggg_asset_id(&raw_base);
        let quote_asset = canonical_ggg_asset_id(&raw_quote);

        let hourly_volume_div = if quote_asset == "divine" {
            vol_quote
        } else if base_asset == "divine" {
            vol_base
        } else if quote_asset == "exalted" && div_to_ex > 0.0 {
            vol_quote / div_to_ex
        } else if base_asset == "exalted" && div_to_ex > 0.0 {
            vol_base / div_to_ex
        } else {
            (vol_quote / div_to_ex.max(1.0)).max(0.0)
        };

        out.push(MarketPair {
            id: format!("{}:{}", base_asset, quote_asset),
            base_name: humanize_asset_id(&base_asset),
            quote_name: humanize_asset_id(&quote_asset),
            base_asset,
            quote_asset,
            base_icon_url: None,
            quote_icon_url: None,
            vwap_rate: round4(effective_vwap),
            low_rate: round4(low_rate),
            high_rate: round4(high_rate),
            hourly_volume_div: round2(hourly_volume_div),
            spread_pct: round2(spread_pct),
            source: "GGG_1H".to_string(),
            persistence_hits: 0,
            persistence_window: 0,
            winrate_pct: 0.0,
            profit_per_10k_gold: 0.0,
            safe_cap_div: round2(hourly_volume_div * 0.10),
            bait_wall: false,
            drift_pct: None,
            signals: Vec::new(),
            kind: "spread".to_string(),
            path: Vec::new(),
            legs: Vec::new(),
            slope_24h_pct: 0.0,
            vol_ratio: 1.0,
            price_history: Vec::new(),
            est_fill_time_min: 0.0,
            capital_turnover_pct: 0.0,
            risk_score: 0.0,
            is_high_risk: false,
            risk_flags: Vec::new(),
            is_stagnant: false,
            execution_plan: None,
        });
    }

    out
}

/// Parses Poe2Scout currency endpoint JSON into normalized `MarketPair` entries quoted in Exalted Orbs.
pub fn parse_poe2scout_json(body: &Value) -> Vec<MarketPair> {
    let items = body
        .get("items")
        .and_then(|v| v.as_array())
        .or_else(|| body.as_array());

    let Some(items) = items else {
        return Vec::new();
    };

    // Real Poe2Scout SnapshotPairs format: array of { CurrencyOne, CurrencyTwo, CurrencyOneData, CurrencyTwoData, Volume }
    if items.iter().any(|x| x.get("CurrencyOne").is_some() && x.get("CurrencyTwo").is_some()) {
        return parse_poe2scout_snapshot_pairs(items);
    }

    // Estimate divine price in exalted from the payload for volume normalization.
    let mut div_price_ex = 250.0_f64;
    for item in items {
        let api_id = item
            .get("apiId")
            .or_else(|| item.get("api_id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        if api_id == "divine" {
            if let Some(p) = item.get("currentPrice").and_then(|v| v.as_f64()) {
                if p > 0.0 {
                    div_price_ex = p;
                }
            }
        }
    }

    let mut out = Vec::new();
    for item in items {
        let Some(raw_id) = item
            .get("apiId")
            .or_else(|| item.get("api_id"))
            .and_then(|v| v.as_str())
        else {
            continue;
        };
        let base_asset = raw_id.trim().to_lowercase();
        if base_asset.is_empty() || base_asset == "exalted" {
            continue;
        }
        let base_name = item
            .get("text")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| humanize_asset_id(&base_asset));
        let base_icon_url = item
            .get("iconUrl")
            .or_else(|| item.get("icon_url"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let current_price = item
            .get("currentPrice")
            .or_else(|| item.get("current_price"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if current_price <= 0.0 {
            continue;
        }

        let mut low_price = current_price;
        let mut high_price = current_price;
        let mut total_qty = 0.0_f64;

        if let Some(logs) = item.get("priceLogs").and_then(|v| v.as_array()) {
            let mut log_prices = Vec::new();
            for entry in logs {
                if entry.is_null() {
                    continue;
                }
                if let Some(p) = entry.get("price").and_then(|v| v.as_f64()) {
                    if p > 0.0 {
                        log_prices.push(p);
                    }
                }
                if let Some(q) = entry.get("quantity").and_then(|v| v.as_f64()) {
                    if q > 0.0 {
                        total_qty += q;
                    }
                }
            }
            if !log_prices.is_empty() {
                low_price = log_prices
                    .iter()
                    .copied()
                    .fold(f64::INFINITY, f64::min)
                    .min(current_price);
                high_price = log_prices
                    .iter()
                    .copied()
                    .fold(0.0_f64, f64::max)
                    .max(current_price);
            }
        }

        let spread_pct = if low_price > 0.0 && high_price >= low_price {
            ((high_price - low_price) / low_price) * 100.0
        } else {
            0.0
        };
        let hourly_volume_div = if total_qty > 0.0 {
            (total_qty * current_price) / div_price_ex.max(1.0)
        } else {
            0.0
        };

        out.push(MarketPair {
            id: format!("{}:exalted", base_asset),
            base_asset,
            quote_asset: "exalted".to_string(),
            base_name,
            quote_name: "Exalted Orb".to_string(),
            base_icon_url,
            quote_icon_url: None,
            vwap_rate: round4(current_price),
            low_rate: round4(low_price),
            high_rate: round4(high_price),
            hourly_volume_div: round2(hourly_volume_div),
            spread_pct: round2(spread_pct),
            source: "SCOUT".to_string(),
            persistence_hits: 0,
            persistence_window: 0,
            winrate_pct: 0.0,
            profit_per_10k_gold: 0.0,
            safe_cap_div: round2(hourly_volume_div * 0.10),
            bait_wall: false,
            drift_pct: None,
            signals: Vec::new(),
            kind: "spread".to_string(),
            path: Vec::new(),
            legs: Vec::new(),
            slope_24h_pct: 0.0,
            vol_ratio: 1.0,
            price_history: Vec::new(),
            est_fill_time_min: 0.0,
            capital_turnover_pct: 0.0,
            risk_score: 0.0,
            is_high_risk: false,
            risk_flags: Vec::new(),
            is_stagnant: false,
            execution_plan: None,
        });
    }

    out
}

/// Computes persistence score, winrate, and trading signals (`SPIKE`, `SURGE`, `DRYING`, `DUMP`, `PERSIST`)
/// from multi-hour SQLite history points.
pub fn apply_persistence_and_signals(pair: &mut MarketPair, history: &[PairHistoryPoint]) {
    pair.signals.clear();
    if history.is_empty() {
        pair.persistence_hits = if pair.spread_pct >= 3.0 { 1 } else { 0 };
        pair.persistence_window = 1;
        pair.winrate_pct = if pair.spread_pct >= 3.0 { 100.0 } else { 0.0 };
        return;
    }

    let window = history.len() as u32;
    let hits = history.iter().filter(|h| h.spread_pct >= 3.0).count() as u32;
    pair.persistence_window = window;
    pair.persistence_hits = hits;
    pair.winrate_pct = round2((hits as f64 / window as f64) * 100.0);

    let mut rates: Vec<f64> = history
        .iter()
        .map(|h| h.vwap_rate)
        .filter(|r| *r > 0.0)
        .collect();
    rates.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_rate = if rates.is_empty() {
        pair.vwap_rate
    } else {
        rates[rates.len() / 2]
    };

    pair.price_history = history.iter().map(|h| h.vwap_rate).filter(|r| *r > 0.0).collect();
    if pair.price_history.len() >= 2 && pair.price_history[0] > 0.0 {
        let first = pair.price_history[0];
        let last = pair.vwap_rate.max(pair.price_history[pair.price_history.len() - 1]);
        pair.slope_24h_pct = round2(((last - first) / first) * 100.0);
    }
    let avg_vol: f64 = history.iter().map(|h| h.hourly_volume_div).sum::<f64>()
        / (history.len().max(1) as f64);
    if avg_vol > 0.0 {
        pair.vol_ratio = round2(pair.hourly_volume_div / avg_vol);
    }

    if median_rate > 0.0 {
        if pair.vwap_rate >= median_rate * 1.12 {
            pair.signals.push("SPIKE".to_string());
        } else if pair.vwap_rate <= median_rate * 0.88 {
            pair.signals.push("DUMP".to_string());
        }
    }

    if avg_vol > 0.0 {
        if pair.hourly_volume_div >= avg_vol * 1.75 {
            pair.signals.push("SURGE".to_string());
        } else if pair.hourly_volume_div <= avg_vol * 0.45 {
            pair.signals.push("DRYING".to_string());
        }
    }

    if hits >= 3 && window >= 4 && (hits * 100 / window) >= 65 {
        pair.signals.push("PERSIST".to_string());
    }
}

fn split_pair_id_raw(market_id: &str) -> Option<(String, String)> {
    for sep in ['|', ':', '/'] {
        if let Some((a, b)) = market_id.split_once(sep) {
            let a = a.trim().to_string();
            let b = b.trim().to_string();
            if !a.is_empty() && !b.is_empty() {
                return Some((a, b));
            }
        }
    }
    None
}

fn obj_f64_ci(val: Option<&Value>, key: &str) -> f64 {
    let Some(obj) = val.and_then(|v| v.as_object()) else {
        return 0.0;
    };
    if let Some(v) = obj.get(key).and_then(|v| v.as_f64()) {
        return v;
    }
    let key_low = key.to_lowercase();
    obj.iter()
        .find(|(k, _)| k.to_lowercase() == key_low)
        .and_then(|(_, v)| v.as_f64())
        .unwrap_or(0.0)
}

fn extract_ratio_ci(val: Option<&Value>, base: &str, quote: &str) -> Option<f64> {
    let b = obj_f64_ci(val, base);
    let q = obj_f64_ci(val, quote);
    if b > 0.0 && q > 0.0 {
        Some(q / b)
    } else {
        None
    }
}

fn parse_poe2scout_snapshot_pairs(rows: &[Value]) -> Vec<MarketPair> {
    let mut div_price_ex = 200.0_f64;
    for row in rows {
        for (cur_k, data_k) in [
            ("CurrencyOne", "CurrencyOneData"),
            ("CurrencyTwo", "CurrencyTwoData"),
        ] {
            if let (Some(c), Some(d)) = (row.get(cur_k), row.get(data_k)) {
                let api_id = c.get("ApiId").and_then(|v| v.as_str()).unwrap_or("");
                if api_id.eq_ignore_ascii_case("divine") {
                    if let Some(rel) = d.get("RelativePrice").and_then(|v| v.as_f64()) {
                        if rel > 0.0 {
                            div_price_ex = rel;
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    for row in rows {
        let (Some(c1), Some(c2), Some(d1), Some(d2)) = (
            row.get("CurrencyOne"),
            row.get("CurrencyTwo"),
            row.get("CurrencyOneData"),
            row.get("CurrencyTwoData"),
        ) else {
            continue;
        };

        let vol1 = d1.get("VolumeTraded").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let vol2 = d2.get("VolumeTraded").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if vol1 <= 0.0 || vol2 <= 0.0 {
            continue;
        }

        let api1 = c1.get("ApiId").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
        let api2 = c2.get("ApiId").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
        if api1.is_empty() || api2.is_empty() {
            continue;
        }

        let (b_cur, q_cur, vol_b, vol_q) = if ggg_anchor_rank(&api1) > ggg_anchor_rank(&api2) {
            (c2, c1, vol2, vol1)
        } else {
            (c1, c2, vol1, vol2)
        };

        let base_asset = b_cur
            .get("ApiId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let quote_asset = q_cur
            .get("ApiId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let base_name = b_cur
            .get("Text")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| humanize_asset_id(&base_asset));
        let quote_name = q_cur
            .get("Text")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| humanize_asset_id(&quote_asset));
        let base_icon_url = normalize_icon_url(b_cur.get("IconUrl").and_then(|v| v.as_str()));
        let quote_icon_url = normalize_icon_url(q_cur.get("IconUrl").and_then(|v| v.as_str()));

        let vwap = vol_q / vol_b;
        let pair_vol = row.get("Volume").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let hourly_volume_div = if quote_asset == "divine" {
            vol_q
        } else if base_asset == "divine" {
            vol_b
        } else if pair_vol > 0.0 {
            pair_vol / div_price_ex.max(1.0)
        } else {
            vol_q / div_price_ex.max(1.0)
        };

        let (b_data, q_data) = if ggg_anchor_rank(&api1) > ggg_anchor_rank(&api2) {
            (d2, d1)
        } else {
            (d1, d2)
        };
        let b_rel = b_data.get("RelativePrice").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let q_rel = q_data.get("RelativePrice").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let spread_pct = if b_rel > 0.0 && q_rel > 0.0 {
            (((vwap * q_rel - b_rel).abs() / b_rel) * 100.0).clamp(0.0, 45.0)
        } else {
            0.0
        };
        let safe_cap_div = round2(0.10 * hourly_volume_div);
        let one_div_ex = div_price_ex.max(1.0);
        let profit_ex = one_div_ex * (spread_pct / 100.0);
        let g_buy = crate::solver::estimate_poe2_gold_fee(
            &base_asset,
            (one_div_ex / vwap.max(1e-6)).ceil() as u64,
        );
        let g_sell =
            crate::solver::estimate_poe2_gold_fee(&quote_asset, one_div_ex.ceil() as u64);
        let profit_per_10k_gold =
            round2((profit_ex / ((g_buy + g_sell).max(1) as f64)) * 10_000.0);
        let (winrate_pct, _) = compute_trend_winrate(&[], spread_pct, hourly_volume_div);
        let mut signals = Vec::new();
        if hourly_volume_div >= 50.0 {
            signals.push("SURGE".to_string());
        }

        out.push(MarketPair {
            id: format!("{}:{}", base_asset, quote_asset),
            base_asset,
            quote_asset,
            base_name: base_name.clone(),
            quote_name: quote_name.clone(),
            base_icon_url,
            quote_icon_url,
            vwap_rate: round4(vwap),
            low_rate: round4(vwap),
            high_rate: round4(vwap),
            hourly_volume_div: round2(hourly_volume_div),
            spread_pct: round2(spread_pct),
            source: "SCOUT".to_string(),
            persistence_hits: 1,
            persistence_window: 1,
            winrate_pct,
            profit_per_10k_gold,
            safe_cap_div,
            bait_wall: false,
            drift_pct: None,
            signals,
            kind: "spread".to_string(),
            path: vec![quote_name.clone(), base_name.clone(), quote_name.clone()],
            legs: Vec::new(),
            slope_24h_pct: 0.0,
            vol_ratio: 1.0,
            price_history: Vec::new(),
            est_fill_time_min: 0.0,
            capital_turnover_pct: 0.0,
            risk_score: 0.0,
            is_high_risk: false,
            risk_flags: Vec::new(),
            is_stagnant: false,
            execution_plan: None,
        });
    }
    out
}

pub fn humanize_asset_id(asset_id: &str) -> String {
    match asset_id.to_lowercase().as_str() {
        "exalted" => "Exalted Orb".to_string(),
        "divine" => "Divine Orb".to_string(),
        "chaos" => "Chaos Orb".to_string(),
        "annul" | "orb-of-annulment" => "Orb of Annulment".to_string(),
        "vaal" => "Vaal Orb".to_string(),
        "regal" => "Regal Orb".to_string(),
        "chance" => "Orb of Chance".to_string(),
        "alchemy" => "Orb of Alchemy".to_string(),
        "mirror" => "Mirror of Kalandra".to_string(),
        other => other
            .split(['-', '_'])
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::DataPaths;
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn test_parse_ggg_markets_json() {
        let payload = json!({
            "next_change_id": 12345,
            "markets": [
                {
                    "league": "Standard",
                    "market_id": "divine|exalted",
                    "volume_traded": { "divine": 100, "exalted": 30000 },
                    "lowest_ratio": { "divine": 1, "exalted": 290 },
                    "highest_ratio": { "divine": 1, "exalted": 310 }
                },
                {
                    "league": "Hardcore",
                    "market_id": "chaos|exalted",
                    "volume_traded": { "chaos": 100, "exalted": 200 },
                    "lowest_ratio": { "chaos": 1, "exalted": 2 },
                    "highest_ratio": { "chaos": 1, "exalted": 2 }
                }
            ]
        });

        let pairs = parse_ggg_markets_json(&payload, "Standard");
        assert_eq!(pairs.len(), 1);
        let p = &pairs[0];
        assert_eq!(p.id, "divine:exalted");
        assert_eq!(p.base_name, "Divine Orb");
        assert_eq!(p.quote_name, "Exalted Orb");
        assert!((p.vwap_rate - 300.0).abs() < 0.01);
        assert!((p.hourly_volume_div - 100.0).abs() < 0.01);
        assert!(p.spread_pct > 6.5);
        assert_eq!(p.source, "GGG_1H");
    }

    #[test]
    fn test_parse_poe2scout_json() {
        let payload = json!({
            "items": [
                {
                    "apiId": "divine",
                    "text": "Divine Orb",
                    "iconUrl": "https://cdn.example/divine.png",
                    "currentPrice": 300.0,
                    "priceLogs": [
                        { "price": 290.0, "quantity": 40.0 },
                        { "price": 310.0, "quantity": 60.0 }
                    ]
                },
                {
                    "apiId": "simulacrum-splinter",
                    "text": "Simulacrum Splinter",
                    "iconUrl": "https://cdn.example/splinter.png",
                    "currentPrice": 0.55,
                    "priceLogs": [
                        { "price": 0.50, "quantity": 1000.0 },
                        { "price": 0.60, "quantity": 1000.0 }
                    ]
                }
            ]
        });

        let pairs = parse_poe2scout_json(&payload);
        assert_eq!(pairs.len(), 2);
        let splinter = pairs
            .iter()
            .find(|p| p.base_asset == "simulacrum-splinter")
            .unwrap();
        assert_eq!(
            splinter.base_icon_url.as_deref(),
            Some("https://cdn.example/splinter.png")
        );
        assert!((splinter.spread_pct - 20.0).abs() < 0.1);
    }

    #[test]
    fn test_persistence_and_signals_computation() {
        let mut pair = MarketPair {
            id: "simulacrum-splinter:exalted".to_string(),
            base_asset: "simulacrum-splinter".to_string(),
            quote_asset: "exalted".to_string(),
            base_name: "Simulacrum Splinter".to_string(),
            quote_name: "Exalted Orb".to_string(),
            base_icon_url: None,
            quote_icon_url: None,
            vwap_rate: 1.25, // +25% vs median 1.0 -> SPIKE
            low_rate: 1.15,
            high_rate: 1.35,
            hourly_volume_div: 40.0, // 2x vs avg 20.0 -> SURGE
            spread_pct: 17.39,
            source: "GGG_1H".to_string(),
            persistence_hits: 0,
            persistence_window: 0,
            winrate_pct: 0.0,
            profit_per_10k_gold: 0.0,
            safe_cap_div: 4.0,
            bait_wall: false,
            drift_pct: None,
            signals: Vec::new(),
            kind: "spread".to_string(),
            path: Vec::new(),
            legs: Vec::new(),
            slope_24h_pct: 0.0,
            vol_ratio: 1.0,
            price_history: Vec::new(),
            est_fill_time_min: 0.0,
            capital_turnover_pct: 0.0,
            risk_score: 0.0,
            is_high_risk: false,
            risk_flags: Vec::new(),
            is_stagnant: false,
            execution_plan: None,
        };

        let history = vec![
            PairHistoryPoint {
                pair_id: pair.id.clone(),
                vwap_rate: 1.0,
                low_rate: 0.95,
                high_rate: 1.05,
                hourly_volume_div: 20.0,
                spread_pct: 10.5,
                captured_at: 1000,
            },
            PairHistoryPoint {
                pair_id: pair.id.clone(),
                vwap_rate: 1.0,
                low_rate: 0.96,
                high_rate: 1.04,
                hourly_volume_div: 18.0,
                spread_pct: 8.3,
                captured_at: 2000,
            },
            PairHistoryPoint {
                pair_id: pair.id.clone(),
                vwap_rate: 1.02,
                low_rate: 0.98,
                high_rate: 1.06,
                hourly_volume_div: 22.0,
                spread_pct: 8.1,
                captured_at: 3000,
            },
            PairHistoryPoint {
                pair_id: pair.id.clone(),
                vwap_rate: 0.99,
                low_rate: 0.98,
                high_rate: 1.00,
                hourly_volume_div: 20.0,
                spread_pct: 2.0,
                captured_at: 4000,
            },
        ];

        apply_persistence_and_signals(&mut pair, &history);
        assert_eq!(pair.persistence_hits, 3);
        assert_eq!(pair.persistence_window, 4);
        assert!((pair.winrate_pct - 75.0).abs() < 0.01);
        assert!(pair.signals.contains(&"SPIKE".to_string()));
        assert!(pair.signals.contains(&"SURGE".to_string()));
        assert!(pair.signals.contains(&"PERSIST".to_string()));

        // Test DUMP + DRYING
        pair.vwap_rate = 0.80;
        pair.hourly_volume_div = 5.0;
        apply_persistence_and_signals(&mut pair, &history);
        assert!(pair.signals.contains(&"DUMP".to_string()));
        assert!(pair.signals.contains(&"DRYING".to_string()));
    }

    #[tokio::test]
    async fn test_offline_fallback_uses_cached_sqlite_snapshot() {
        let dir = std::env::temp_dir().join(format!("hw-market-{}", Uuid::new_v4()));
        let paths = DataPaths::for_root(dir.clone(), true).unwrap();
        let mut db = Database::open(&paths.db_path, &paths.backups_dir).unwrap();

        let cached = MarketPair {
            id: "divine:exalted".to_string(),
            base_asset: "divine".to_string(),
            quote_asset: "exalted".to_string(),
            base_name: "Divine Orb".to_string(),
            quote_name: "Exalted Orb".to_string(),
            base_icon_url: None,
            quote_icon_url: None,
            vwap_rate: 300.0,
            low_rate: 292.0,
            high_rate: 308.0,
            hourly_volume_div: 120.0,
            spread_pct: 5.48,
            source: "GGG_1H".to_string(),
            persistence_hits: 4,
            persistence_window: 5,
            winrate_pct: 80.0,
            profit_per_10k_gold: 0.0,
            safe_cap_div: 12.0,
            bait_wall: false,
            drift_pct: None,
            signals: vec!["PERSIST".to_string()],
            kind: "spread".to_string(),
            path: Vec::new(),
            legs: Vec::new(),
            slope_24h_pct: 0.0,
            vol_ratio: 1.0,
            price_history: Vec::new(),
            est_fill_time_min: 0.0,
            capital_turnover_pct: 0.0,
            risk_score: 0.0,
            is_high_risk: false,
            risk_flags: Vec::new(),
            is_stagnant: false,
            execution_plan: None,
        };
        let inputs = to_snapshot_inputs(&[cached], Utc::now().timestamp_millis() - 60_000);
        db.insert_market_snapshots("Standard", "GGG_1H", &inputs)
            .unwrap();

        // Point fetcher to unreachable closed localhost port to trigger offline fallback deterministically.
        let fetcher = MarketFetcher::with_endpoints(
            "http://127.0.0.1:1/ggg",
            "http://127.0.0.1:1/scout",
        );
        let result = fetcher.refresh_all("Standard", Some(&mut db)).await;
        assert_eq!(result.pairs.len(), 1);
        assert_eq!(result.pairs[0].id, "divine:exalted");

        let ggg_health = result
            .sources
            .iter()
            .find(|s| s.name == "GGG Official API")
            .unwrap();
        assert_eq!(ggg_health.status, "CACHED");
        assert!(ggg_health.error.is_some());

        let scout_health = result
            .sources
            .iter()
            .find(|s| s.name == "Poe2Scout")
            .unwrap();
        assert_eq!(scout_health.status, "OFFLINE");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_ggg_live_metadata_format() {
        let payload = json!({
            "next_change_id": 1797318000,
            "markets": [
                {
                    "league": "Conquerors of Wraeclast",
                    "market_id": "Metadata/Items/Currency/CurrencyAddModToRare|Metadata/Items/Currency/CurrencyModValues",
                    "volume_traded": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 15000,
                        "Metadata/Items/Currency/CurrencyModValues": 100
                    },
                    "lowest_ratio": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 145,
                        "Metadata/Items/Currency/CurrencyModValues": 1
                    },
                    "highest_ratio": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 155,
                        "Metadata/Items/Currency/CurrencyModValues": 1
                    }
                },
                {
                    "league": "Conquerors of Wraeclast",
                    "market_id": "Metadata/Items/Currency/CurrencyDuplicate|Metadata/Items/Currency/CurrencyAddModToRare",
                    "volume_traded": {
                        "Metadata/Items/Currency/CurrencyDuplicate": 0,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 0
                    }
                }
            ]
        });

        let pairs = parse_ggg_markets_json(&payload, "Conquerors of Wraeclast");
        assert_eq!(pairs.len(), 1);
        let p = &pairs[0];
        assert_eq!(p.base_asset, "divine");
        assert_eq!(p.quote_asset, "exalted");
        assert!((p.vwap_rate - 150.0).abs() < 0.01);
        assert!((p.hourly_volume_div - 100.0).abs() < 0.01);
    }

    #[test]
    fn test_parse_poe2scout_snapshot_pairs_format() {
        let payload = json!([
            {
                "Volume": 1500.0,
                "CurrencyOne": {
                    "ApiId": "divine",
                    "Text": "Divine Orb",
                    "IconUrl": "https://web.poecdn.com//gen/image/divine.png"
                },
                "CurrencyTwo": {
                    "ApiId": "exalted",
                    "Text": "Exalted Orb",
                    "IconUrl": "https://web.poecdn.com//gen/image/exalted.png"
                },
                "CurrencyOneData": { "VolumeTraded": 10.0, "RelativePrice": 150.0 },
                "CurrencyTwoData": { "VolumeTraded": 1500.0, "RelativePrice": 1.0 }
            }
        ]);

        let pairs = parse_poe2scout_json(&payload);
        assert_eq!(pairs.len(), 1);
        let p = &pairs[0];
        assert_eq!(p.base_asset, "divine");
        assert_eq!(p.quote_asset, "exalted");
        assert!((p.vwap_rate - 150.0).abs() < 0.01);
        assert_eq!(p.base_icon_url.as_deref(), Some("https://web.poecdn.com/gen/image/divine.png"));
        assert_eq!(p.quote_icon_url.as_deref(), Some("https://web.poecdn.com/gen/image/exalted.png"));
    }

    #[test]
    fn test_parse_poe2scout_leagues_sorting() {
        let payload = json!([
            { "Value": "Dawn of the Hunt", "ShortName": "hunt", "IsCurrent": false, "DivinePrice": 1828.0 },
            { "Value": "Standard", "ShortName": "standard", "IsCurrent": false, "DivinePrice": 831.0 },
            { "Value": "Conquerors of Wraeclast", "ShortName": "conquerors", "IsCurrent": true, "DivinePrice": 152.8 }
        ]);
        let leagues = parse_poe2scout_leagues_json(&payload);
        assert_eq!(leagues.len(), 3);
        assert_eq!(leagues[0].name, "Conquerors of Wraeclast");
        assert!(leagues[0].is_current);
        assert_eq!(leagues[1].name, "Standard");
    }

    #[test]
    fn test_scout_catalog_resolves_metadata_names_and_icons() {
        let scout_payload = json!([
            {
                "CurrencyOne": {
                    "ApiId": "arcanists-etcher",
                    "BaseItemTypeId": "Metadata/Items/Currency/CurrencyMagicQuality",
                    "Text": "Arcanist's Etcher",
                    "IconUrl": "https://web.poecdn.com//gen/image/etcher.png"
                },
                "CurrencyTwo": {
                    "ApiId": "armourers-scrap",
                    "BaseItemTypeId": "Metadata/Items/Currency/CurrencyArmourQuality",
                    "Text": "Armourer's Scrap",
                    "IconUrl": "https://web.poecdn.com//gen/image/scrap.png"
                },
                "CurrencyOneData": { "VolumeTraded": 100.0, "RelativePrice": 2.5 },
                "CurrencyTwoData": { "VolumeTraded": 500.0, "RelativePrice": 0.5 }
            }
        ]);
        let cat = ScoutCatalog::from_snapshot_pairs(&scout_payload);

        let ggg_payload = json!({
            "markets": [
                {
                    "league": "Conquerors of Wraeclast",
                    "market_id": "Metadata/Items/Currency/CurrencyMagicQuality|Metadata/Items/Currency/CurrencyArmourQuality",
                    "volume_traded": {
                        "Metadata/Items/Currency/CurrencyMagicQuality": 1000,
                        "Metadata/Items/Currency/CurrencyArmourQuality": 5000
                    },
                    "lowest_ratio": {
                        "Metadata/Items/Currency/CurrencyMagicQuality": 1,
                        "Metadata/Items/Currency/CurrencyArmourQuality": 4
                    },
                    "highest_ratio": {
                        "Metadata/Items/Currency/CurrencyMagicQuality": 1,
                        "Metadata/Items/Currency/CurrencyArmourQuality": 6
                    },
                    "lowest_stock": {
                        "Metadata/Items/Currency/CurrencyMagicQuality": 50,
                        "Metadata/Items/Currency/CurrencyArmourQuality": 200
                    },
                    "highest_stock": {
                        "Metadata/Items/Currency/CurrencyMagicQuality": 100,
                        "Metadata/Items/Currency/CurrencyArmourQuality": 400
                    }
                }
            ]
        });

        let snap = parse_ggg_snapshot(&ggg_payload, "Conquerors of Wraeclast", 1000, Some(&cat));
        assert_eq!(snap.pairs.len(), 1);
        let p = &snap.pairs[0];
        assert_eq!(p.base_name, "Arcanist's Etcher");
        assert_eq!(p.quote_name, "Armourer's Scrap");
        assert_eq!(p.base_icon_url.as_deref(), Some("https://web.poecdn.com/gen/image/etcher.png"));
        assert_eq!(p.quote_icon_url.as_deref(), Some("https://web.poecdn.com/gen/image/scrap.png"));
    }

    #[test]
    fn test_scanner_rejects_one_sided_and_computes_metrics() {
        let scout_payload = json!([]);
        let cat = ScoutCatalog::from_snapshot_pairs(&scout_payload);
        let ggg_payload = json!({
            "markets": [
                {
                    "league": "Standard",
                    "market_id": "Metadata/Items/Currency/CurrencyModValues|Metadata/Items/Currency/CurrencyAddModToRare",
                    "volume_traded": {
                        "Metadata/Items/Currency/CurrencyModValues": 100,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 15000
                    },
                    "lowest_ratio": {
                        "Metadata/Items/Currency/CurrencyModValues": 1,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 145
                    },
                    "highest_ratio": {
                        "Metadata/Items/Currency/CurrencyModValues": 1,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 160
                    },
                    "lowest_stock": {
                        "Metadata/Items/Currency/CurrencyModValues": 10,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 1500
                    },
                    "highest_stock": {
                        "Metadata/Items/Currency/CurrencyModValues": 20,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 3000
                    }
                },
                {
                    "league": "Standard",
                    "market_id": "Metadata/Items/Currency/CurrencyDuplicate|Metadata/Items/Currency/CurrencyAddModToRare",
                    "volume_traded": {
                        "Metadata/Items/Currency/CurrencyDuplicate": 100,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 15000
                    },
                    "lowest_ratio": {
                        "Metadata/Items/Currency/CurrencyDuplicate": 1,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 100
                    },
                    "highest_ratio": {
                        "Metadata/Items/Currency/CurrencyDuplicate": 1,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 200
                    },
                    "lowest_stock": {
                        "Metadata/Items/Currency/CurrencyDuplicate": 0,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 1500
                    },
                    "highest_stock": {
                        "Metadata/Items/Currency/CurrencyDuplicate": 10,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 3000
                    }
                }
            ]
        });

        let s1 = parse_ggg_snapshot(&ggg_payload, "Standard", 1000, Some(&cat));
        let s2 = parse_ggg_snapshot(&ggg_payload, "Standard", 2000, Some(&cat));
        let s3 = parse_ggg_snapshot(&ggg_payload, "Standard", 3000, Some(&cat));
        let analyzed = analyze_ggg_snapshots(&[s1, s2, s3], Some(&cat));

        assert!(
            !analyzed
                .iter()
                .any(|p| p.base_asset.contains("duplicate") || p.quote_asset.contains("duplicate")),
            "one-sided market must be rejected from both spread and multihop output"
        );
        let spreads: Vec<_> = analyzed.iter().filter(|p| p.kind == "spread").collect();
        assert_eq!(spreads.len(), 1);
        let p = spreads[0];
        assert_eq!(p.base_name, "Divine Orb");
        assert_eq!(p.quote_name, "Exalted Orb");
        assert_eq!(p.persistence_hits, 3);
        assert_eq!(p.persistence_window, 3);
        assert!(p.safe_cap_div > 0.0);
        assert!(p.profit_per_10k_gold > 0.0);
        assert!(p.signals.contains(&"PERSIST".to_string()));
    }

    #[test]
    fn missing_scout_anchor_uses_requested_league_ggg_rate() {
        let payload = json!({"markets": [
            {"league": "Standard", "market_id": "divine|exalted", "volume_traded": {"divine": 2, "exalted": 400}},
            {"league": "Other", "market_id": "divine|exalted", "volume_traded": {"divine": 2, "exalted": 800}}
        ]});
        let result = MarketFetcher::new().finalize_refresh_bundle("Standard", RawMarketFetchBundle {
            scout_raw: Err("offline".into()),
            ggg_digests: vec![(1000, Ok(Arc::new(payload)))],
            trade_static: Err("offline".into()),
        }, None);
        assert_eq!(result.divine_to_exalt, 200.0);
        assert_eq!(result.chaos_to_exalt, 4.0);
    }

    #[test]
    fn test_finalize_refresh_bundle_populates_both_ggg_and_scout() {
        let scout_payload = json!([
            {
                "Volume": 3000.0,
                "CurrencyOne": {
                    "ApiId": "divine",
                    "BaseItemTypeId": "Metadata/Items/Currency/CurrencyModValues",
                    "Text": "Divine Orb",
                    "IconUrl": "https://web.poecdn.com//gen/image/divine.png"
                },
                "CurrencyTwo": {
                    "ApiId": "exalted",
                    "BaseItemTypeId": "Metadata/Items/Currency/CurrencyAddModToRare",
                    "Text": "Exalted Orb",
                    "IconUrl": "https://web.poecdn.com//gen/image/exalted.png"
                },
                "CurrencyOneData": { "VolumeTraded": 20.0, "RelativePrice": 150.0 },
                "CurrencyTwoData": { "VolumeTraded": 3000.0, "RelativePrice": 1.0 }
            }
        ]);
        let ggg_payload = json!({
            "markets": [
                {
                    "league": "Standard",
                    "market_id": "Metadata/Items/Currency/CurrencyModValues|Metadata/Items/Currency/CurrencyAddModToRare",
                    "volume_traded": {
                        "Metadata/Items/Currency/CurrencyModValues": 100,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 15000
                    },
                    "lowest_ratio": {
                        "Metadata/Items/Currency/CurrencyModValues": 1,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 145
                    },
                    "highest_ratio": {
                        "Metadata/Items/Currency/CurrencyModValues": 1,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 160
                    },
                    "lowest_stock": {
                        "Metadata/Items/Currency/CurrencyModValues": 10,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 1500
                    },
                    "highest_stock": {
                        "Metadata/Items/Currency/CurrencyModValues": 20,
                        "Metadata/Items/Currency/CurrencyAddModToRare": 3000
                    }
                }
            ]
        });

        let fetcher = MarketFetcher::new();
        let bundle = RawMarketFetchBundle {
            scout_raw: Ok(scout_payload),
            ggg_digests: vec![(1000, Ok(Arc::new(ggg_payload)))],
            trade_static: Err("static fixture not supplied".into()),
        };
        let res = fetcher.finalize_refresh_bundle("Standard", bundle, None);
        assert!(res.pairs.iter().any(|p| p.source == "GGG_1H"));
        assert!(res.pairs.iter().any(|p| p.source == "SCOUT"));
        let scout = res.pairs.iter().find(|p| p.source == "SCOUT").unwrap();
        assert!(scout.safe_cap_div > 0.0);
        assert!(scout.winrate_pct > 0.0);
        assert!(scout.base_icon_url.is_some());
    }

    #[test]
    fn ggg_static_metadata_and_multihop_names() {
        let static_payload = json!({
            "result": [
                { "id": "Currency", "label": "Currency", "entries": [
                    { "id": "sep", "text": "--------" },
                    {
                        "id": "Metadata/Items/Currency/CurrencyAddModToMagic2",
                        "text": "Greater Orb of Augmentation",
                        "image": "/gen/image/WzIstr/currencyaug2.png"
                    },
                    {
                        "id": "Metadata/Items/Currency/CurrencyAddModToMagic3",
                        "text": "Perfect Orb of Augmentation",
                        "image": "/gen/image/WzIstr/currencyaug2.png"
                    },
                    {
                        "id": "Metadata/Items/Currency/CurrencyRerollRare",
                        "text": "Chaos Orb",
                        "image": "https://web.poecdn.com/gen/image/chaos.png"
                    },
                    {
                        "id": "Metadata/Items/Currency/CurrencyAddModToRare",
                        "text": "Exalted Orb",
                        "image": "https://not-poecdn.example.com/gen/image/exalted.png"
                    }
                ] }
            ]
        });
        let entries = parse_trade_static(&static_payload).expect("static entries");
        assert_eq!(entries.len(), 4, "sep is skipped");
        let exalted_entry = entries
            .iter()
            .find(|e| e.id.ends_with("CurrencyAddModToRare"))
            .expect("exalted entry kept");
        assert!(
            exalted_entry.icon_url.is_none(),
            "icons from other hosts must be dropped"
        );

        let cat = ScoutCatalog::from_trade_static(&entries);
        assert_eq!(
            cat.static_name("Metadata/Items/Currency/CurrencyAddModToMagic2")
                .map(String::as_str),
            Some("Greater Orb of Augmentation")
        );
        assert_eq!(
            cat.static_name("Metadata/Items/Currency/CurrencyAddModToMagic3")
                .map(String::as_str),
            Some("Perfect Orb of Augmentation")
        );
        assert_eq!(
            cat.static_icon("Metadata/Items/Currency/CurrencyRerollRare")
                .map(String::as_str),
            Some("https://web.poecdn.com/gen/image/chaos.png")
        );
        // The shared image must not alias one augmentation tier onto another.
        assert!(
            !cat.filename_alias
                .values()
                .any(|id| id.contains("currencyaddmodtomagic")),
            "a shared image filename must stay unaliased"
        );
        assert_eq!(cat.static_name("/gen/image/WzIstr/currencyaug2.png"), None);
        // Built-in entries survive when Poe2Scout is absent.
        assert_eq!(resolve_display_name("divine", Some(&cat)), "Divine Orb");
        let items = cat.to_catalog_items();
        let greater = items
            .iter()
            .find(|i| i.display_name == "Greater Orb of Augmentation")
            .expect("greater augmentation catalogued");
        let perfect = items
            .iter()
            .find(|i| i.display_name == "Perfect Orb of Augmentation")
            .expect("perfect augmentation catalogued");
        assert_ne!(greater.asset_id, perfect.asset_id, "tiers must not collapse");
        assert!(items.iter().any(|i| i.display_name == "Divine Orb"));

        let ggg_payload = json!({
            "markets": [
                {
                    "league": "Standard",
                    "market_id": "Metadata/Items/Currency/CurrencyAddModToRare|Metadata/Items/Currency/ConquerorsReforgeEzomyte",
                    "volume_traded": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 15000,
                        "Metadata/Items/Currency/ConquerorsReforgeEzomyte": 100
                    },
                    "lowest_ratio": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 14500,
                        "Metadata/Items/Currency/ConquerorsReforgeEzomyte": 100
                    },
                    "highest_ratio": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 16000,
                        "Metadata/Items/Currency/ConquerorsReforgeEzomyte": 100
                    },
                    "lowest_stock": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 1500,
                        "Metadata/Items/Currency/ConquerorsReforgeEzomyte": 50
                    },
                    "highest_stock": {
                        "Metadata/Items/Currency/CurrencyAddModToRare": 3000,
                        "Metadata/Items/Currency/ConquerorsReforgeEzomyte": 120
                    }
                }
            ]
        });

        let snap = parse_ggg_snapshot(&ggg_payload, "Standard", 1000, Some(&cat));
        let pairs = analyze_ggg_snapshots(&[snap], Some(&cat));
        let hop = pairs
            .iter()
            .find(|p| p.kind == "multihop")
            .expect("profitable multihop");
        assert!(
            hop.path.iter().any(|n| n == "Conquerors Reforge Ezomyte"),
            "raw digest names keep their camel-case label, got {:?}",
            hop.path
        );
        assert!(
            hop.legs.iter().any(|l| l.have_asset == "conquerorsreforgeezomyte"
                || l.want_asset == "conquerorsreforgeezomyte"),
            "multihop must keep the canonical digest key"
        );

        let fetcher = MarketFetcher::new();
        let bundle = RawMarketFetchBundle {
            scout_raw: Err("scout offline".into()),
            ggg_digests: vec![(1000, Ok(Arc::new(ggg_payload)))],
            trade_static: Ok(static_payload),
        };
        let res = fetcher.finalize_refresh_bundle("Standard", bundle, None);
        assert!(
            res.catalog_items
                .iter()
                .any(|i| i.display_name == "Greater Orb of Augmentation"),
            "static metadata must name assets without Scout"
        );
        assert!(
            res.catalog_items.iter().any(|i| i.display_name == "Divine Orb"),
            "built-in catalog entries must survive a Scout outage"
        );
        assert!(
            res.pairs.iter().any(|p| p.base_asset == "conquerorsreforgeezomyte"),
            "digest identity must not be rewritten by metadata resolution"
        );
    }
}
