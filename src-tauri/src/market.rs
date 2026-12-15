use std::collections::HashMap;
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::storage::{Database, MarketSnapshotInput, PairHistoryPoint};

pub const GGG_POE2_EXCHANGE_URL: &str = "https://api.pathofexile.com/currency-exchange/poe2";
pub const POE2SCOUT_CURRENCY_URL: &str = "https://poe2scout.com/api/items/currency/currency";
pub const USER_AGENT: &str =
    "HideoutWarrior/1.0.0 (+https://github.com/mayjic/hideout-warrior; contact@hideout-warrior)";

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
    pub signals: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketRefreshResult {
    pub league: String,
    pub updated_at_ms: i64,
    pub pairs: Vec<MarketPair>,
    pub sources: Vec<SourceHealth>,
}

pub struct MarketFetcher {
    client: Client,
    ggg_url: String,
    scout_url: String,
}

impl Default for MarketFetcher {
    fn default() -> Self {
        Self::new()
    }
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
    pub async fn refresh_all(&self, league: &str, db: Option<&mut Database>) -> MarketRefreshResult {
        let now_ms = Utc::now().timestamp_millis();
        let (ggg_res, scout_res) = tokio::join!(self.fetch_ggg(league), self.fetch_scout(league));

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
        }
    }

    pub async fn fetch_ggg(&self, league: &str) -> Result<Vec<MarketPair>, String> {
        let resp = self
            .client
            .get(&self.ggg_url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("GGG API request failed: {}", e))?;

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
        let resp = self
            .client
            .get(&self.scout_url)
            .query(&[("league", league)])
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("Poe2Scout request failed: {}", e))?;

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
    let spread_component = p.spread_pct.clamp(0.0, 60.0);
    let vol_component = (p.hourly_volume_div.max(0.0) + 1.0).ln();
    let persist_bonus = if p.persistence_window > 0 {
        1.0 + (p.persistence_hits as f64 / p.persistence_window as f64) * 0.5
    } else {
        1.0
    };
    spread_component * vol_component * persist_bonus
}

/// Parses GGG Official PoE 2 Currency Exchange API JSON into normalized `MarketPair` items.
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
        if let Some((a, b)) = split_pair_id(market_id) {
            if (a == "exalted" && b == "divine") || (a == "divine" && b == "exalted") {
                let vol_ex = obj_f64(m.get("volume_traded"), "exalted");
                let vol_div = obj_f64(m.get("volume_traded"), "divine");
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
        let Some((base_asset, quote_asset)) = split_pair_id(market_id) else {
            continue;
        };

        let vol_base = obj_f64(m.get("volume_traded"), &base_asset);
        let vol_quote = obj_f64(m.get("volume_traded"), &quote_asset);
        let vwap_rate = if vol_base > 0.0 && vol_quote > 0.0 {
            vol_quote / vol_base
        } else {
            0.0
        };

        let low_rate = extract_ratio(m.get("lowest_ratio"), &base_asset, &quote_asset)
            .unwrap_or(vwap_rate);
        let high_rate = extract_ratio(m.get("highest_ratio"), &base_asset, &quote_asset)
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
            signals: Vec::new(),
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
            signals: Vec::new(),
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

    let avg_vol: f64 = history.iter().map(|h| h.hourly_volume_div).sum::<f64>()
        / (history.len().max(1) as f64);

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

fn split_pair_id(market_id: &str) -> Option<(String, String)> {
    for sep in ['|', ':', '/'] {
        if let Some((a, b)) = market_id.split_once(sep) {
            let a = a.trim().to_lowercase();
            let b = b.trim().to_lowercase();
            if !a.is_empty() && !b.is_empty() {
                return Some((a, b));
            }
        }
    }
    None
}

fn obj_f64(val: Option<&Value>, key: &str) -> f64 {
    val.and_then(|v| v.get(key))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

fn extract_ratio(val: Option<&Value>, base: &str, quote: &str) -> Option<f64> {
    let b = obj_f64(val, base);
    let q = obj_f64(val, quote);
    if b > 0.0 && q > 0.0 {
        Some(q / b)
    } else {
        None
    }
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
            signals: Vec::new(),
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
            signals: vec!["PERSIST".to_string()],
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
}
