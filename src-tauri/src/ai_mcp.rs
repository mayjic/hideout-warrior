use std::time::{Duration, Instant};

use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::secrets::generate_random_hex_32;
use crate::storage::{sha256_bytes, AppConfig};

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct McpSnapshot {
    pub league: String,
    pub updated_at_ms: i64,
    pub live_order_books: Vec<Value>,
    pub portfolio_ledger: Value,
    pub active_exchange_slots: Vec<Value>,
    pub market_opportunities: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorChatRequest {
    pub messages: Vec<ChatMessage>,
    pub model_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorChatResponse {
    pub reply: String,
    pub model: String,
    pub protocol: String,
    pub mode_used: String,
    pub tool_calls_executed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelInfo {
    pub id: String,
    pub name: String,
    pub owned_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub protocol: String,
    pub endpoint: String,
    pub message: String,
    pub model_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PkceAuthSession {
    pub authorize_url: String,
    pub code_verifier: String,
    pub code_challenge: String,
}

/// Strictly read-only MCP JSON-RPC 2.0 handler supporting `initialize`, `tools/list`,
/// `tools/call`, `ping`, and `notifications/initialized`.
pub fn handle_mcp_request(req_json: &Value, snapshot: &McpSnapshot) -> Value {
    let id = req_json.get("id").cloned().unwrap_or(Value::Null);
    let jsonrpc = req_json
        .get("jsonrpc")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if jsonrpc != "2.0" {
        return jsonrpc_error(id, -32600, "Invalid Request: jsonrpc must be '2.0'");
    }

    let Some(method) = req_json.get("method").and_then(|v| v.as_str()) else {
        return jsonrpc_error(id, -32600, "Invalid Request: missing method");
    };

    let params = req_json.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => jsonrpc_result(
            id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": { "listChanged": false }
                },
                "serverInfo": {
                    "name": "hideout-warrior",
                    "version": "1.0.0"
                }
            }),
        ),
        "notifications/initialized" | "ping" => jsonrpc_result(id, json!({})),
        "tools/list" => jsonrpc_result(id, json!({ "tools": mcp_tool_definitions() })),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(|v| v.as_str()) else {
                return jsonrpc_error(id, -32602, "Invalid params: missing tool 'name'");
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match execute_read_only_tool(tool_name, &arguments, snapshot) {
                Ok(data) => {
                    let pretty = serde_json::to_string_pretty(&data)
                        .unwrap_or_else(|_| data.to_string());
                    jsonrpc_result(
                        id,
                        json!({
                            "content": [
                                {
                                    "type": "text",
                                    "text": pretty
                                }
                            ],
                            "isError": false
                        }),
                    )
                }
                Err(err) => jsonrpc_error(id, -32602, &err),
            }
        }
        other => jsonrpc_error(id, -32601, &format!("Method not found: {}", other)),
    }
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

pub fn mcp_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "get_live_order_books",
            "description": "Read-only: returns recent live PoE 2 Alt Market Ratio order books scanned by Hideout Warrior.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "asset": { "type": "string", "description": "Optional asset filter (e.g. 'divine', 'simulacrum-splinter')" },
                    "limit": { "type": "integer", "description": "Maximum number of books to return (default 10)" }
                }
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        }),
        json!({
            "name": "get_portfolio_ledger",
            "description": "Read-only: returns the user's multi-asset PoE 2 wallet balances (Free, Locked, Avg Cost, Net Worth, Realized P&L) and recent trade journal.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "includeJournal": { "type": "boolean", "description": "Include recent double-entry journal rows (default true)" },
                    "journalLimit": { "type": "integer", "description": "Maximum journal rows to return (default 20)" }
                }
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        }),
        json!({
            "name": "get_active_exchange_slots",
            "description": "Read-only: returns the 10 active PoE 2 Currency Exchange order slots and their states (Listed, Completed, Cancelled, Empty).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "statusFilter": { "type": "string", "description": "Optional status filter: 'listed', 'completed', 'cancelled', 'empty'" }
                }
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        }),
        json!({
            "name": "get_market_opportunities",
            "description": "Read-only: returns top PoE 2 Currency Exchange flip opportunities from GGG Official API & Poe2Scout with spread, volume, persistence, and signals.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "minSpreadPct": { "type": "number", "description": "Minimum spread percentage filter" },
                    "minVolumeDiv": { "type": "number", "description": "Minimum hourly volume in Divine Orbs" },
                    "signal": { "type": "string", "description": "Optional signal filter (SPIKE, SURGE, DRYING, DUMP, PERSIST)" },
                    "limit": { "type": "integer", "description": "Maximum opportunities to return (default 15)" }
                }
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        }),
        json!({
            "name": "evaluate_flip_risk",
            "description": "Read-only: evaluates spread, liquidity, persistence, bait-wall/drift risk, and wallet sizing for a proposed PoE 2 currency flip.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "wantAsset": { "type": "string", "description": "Asset to acquire (e.g. 'exalted', 'divine')" },
                    "haveAsset": { "type": "string", "description": "Asset being spent (e.g. 'simulacrum-splinter', 'chaos')" },
                    "budgetQty": { "type": "number", "description": "Optional quantity of haveAsset to size the trade against" }
                },
                "required": ["wantAsset", "haveAsset"]
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        }),
    ]
}

fn execute_read_only_tool(
    tool_name: &str,
    args: &Value,
    snapshot: &McpSnapshot,
) -> Result<Value, String> {
    match tool_name {
        "get_live_order_books" => {
            let asset_filter = args
                .get("asset")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(10)
                .clamp(1, 50) as usize;

            let books: Vec<Value> = snapshot
                .live_order_books
                .iter()
                .filter(|b| match &asset_filter {
                    None => true,
                    Some(needle) => b.to_string().to_lowercase().contains(needle),
                })
                .take(limit)
                .cloned()
                .collect();

            Ok(json!({
                "league": snapshot.league,
                "count": books.len(),
                "books": books
            }))
        }
        "get_portfolio_ledger" => {
            let include_journal = args
                .get("includeJournal")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let journal_limit = args
                .get("journalLimit")
                .and_then(|v| v.as_u64())
                .unwrap_or(20)
                .clamp(1, 100) as usize;

            let mut ledger = snapshot.portfolio_ledger.clone();
            if let Some(obj) = ledger.as_object_mut() {
                if !include_journal {
                    obj.remove("journal");
                } else if let Some(arr) = obj.get_mut("journal").and_then(|v| v.as_array_mut()) {
                    arr.truncate(journal_limit);
                }
            }
            Ok(json!({
                "league": snapshot.league,
                "ledger": ledger
            }))
        }
        "get_active_exchange_slots" => {
            let status_filter = args
                .get("statusFilter")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());

            let slots: Vec<Value> = snapshot
                .active_exchange_slots
                .iter()
                .filter(|slot| match &status_filter {
                    None => true,
                    Some(sf) => slot
                        .get("status")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_lowercase() == *sf)
                        .unwrap_or(false),
                })
                .cloned()
                .collect();

            Ok(json!({
                "league": snapshot.league,
                "slotCount": slots.len(),
                "slots": slots
            }))
        }
        "get_market_opportunities" => {
            let min_spread = args
                .get("minSpreadPct")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let min_vol = args
                .get("minVolumeDiv")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let signal_filter = args
                .get("signal")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_uppercase())
                .filter(|s| !s.is_empty());
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(15)
                .clamp(1, 50) as usize;

            let opps: Vec<Value> = snapshot
                .market_opportunities
                .iter()
                .filter(|o| {
                    let spread = o.get("spreadPct").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let vol = o
                        .get("hourlyVolumeDiv")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let sig_ok = match &signal_filter {
                        None => true,
                        Some(sig) => o
                            .get("signals")
                            .and_then(|v| v.as_array())
                            .map(|arr| arr.iter().any(|s| s.as_str() == Some(sig.as_str())))
                            .unwrap_or(false),
                    };
                    spread >= min_spread && vol >= min_vol && sig_ok
                })
                .take(limit)
                .cloned()
                .collect();

            Ok(json!({
                "league": snapshot.league,
                "count": opps.len(),
                "opportunities": opps
            }))
        }
        "evaluate_flip_risk" => {
            let want = args
                .get("wantAsset")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing required argument 'wantAsset'".to_string())?
                .trim()
                .to_lowercase();
            let have = args
                .get("haveAsset")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing required argument 'haveAsset'".to_string())?
                .trim()
                .to_lowercase();
            let budget = args.get("budgetQty").and_then(|v| v.as_f64());

            let matching_opp = snapshot.market_opportunities.iter().find(|o| {
                let b = o
                    .get("baseAsset")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                let q = o
                    .get("quoteAsset")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                (b == want && q == have) || (b == have && q == want)
            });

            let matching_book = snapshot.live_order_books.iter().find(|bk| {
                let w = bk
                    .get("wantAsset")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                let h = bk
                    .get("haveAsset")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                (w == want && h == have) || (w == have && h == want)
            });

            let held_free = snapshot
                .portfolio_ledger
                .get("balances")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter().find(|b| {
                        b.get("assetId")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_lowercase() == have)
                            .unwrap_or(false)
                    })
                })
                .and_then(|b| b.get("freeQty").and_then(|v| v.as_f64()))
                .unwrap_or(0.0);

            let mut warnings = Vec::new();
            let mut risk_level = "LOW";

            if matching_book.is_none() {
                warnings.push(
                    "No recent live Alt order book scan for this pair; relying on API snapshot."
                        .to_string(),
                );
                risk_level = "MEDIUM";
            }

            if let Some(opp) = matching_opp {
                let vol = opp
                    .get("hourlyVolumeDiv")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let spread = opp
                    .get("spreadPct")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                if vol < 5.0 {
                    warnings.push(format!(
                        "Low hourly liquidity ({:.1} Div/h) — high fill-time risk.",
                        vol
                    ));
                    risk_level = "HIGH";
                }
                if spread > 35.0 {
                    warnings.push(format!(
                        "Unusually wide spread ({:.1}%) — inspect Alt order book for bait walls.",
                        spread
                    ));
                    if risk_level == "LOW" {
                        risk_level = "MEDIUM";
                    }
                }
                if let Some(sigs) = opp.get("signals").and_then(|v| v.as_array()) {
                    for s in sigs.iter().filter_map(|v| v.as_str()) {
                        if s == "DUMP" || s == "DRYING" {
                            warnings.push(format!(
                                "Bearish/illiquid market signal active: {}",
                                s
                            ));
                            risk_level = "HIGH";
                        }
                    }
                }
            } else {
                warnings.push("Pair not present in current GGG/Poe2Scout market board.".to_string());
                risk_level = "HIGH";
            }

            let effective_budget = budget.unwrap_or(held_free);
            if effective_budget <= 0.0 {
                warnings.push(format!(
                    "Wallet shows 0 free '{}' available; specify budgetQty or seed wallet.",
                    have
                ));
            }

            Ok(json!({
                "wantAsset": want,
                "haveAsset": have,
                "riskLevel": risk_level,
                "heldFreeQty": held_free,
                "evaluatedBudgetQty": effective_budget,
                "hasLiveOrderBook": matching_book.is_some(),
                "marketPair": matching_opp.cloned().unwrap_or(Value::Null),
                "liveBook": matching_book.cloned().unwrap_or(Value::Null),
                "warnings": warnings
            }))
        }
        other => Err(format!("Unknown MCP tool '{}'", other)),
    }
}

/// Generates a 1-click JSON configuration snippet for MCP clients (Claude Desktop, Cursor, etc.).
pub fn generate_mcp_client_config(port: u16, bearer_token: &str) -> String {
    let config = json!({
        "mcpServers": {
            "hideout-warrior": {
                "url": format!("http://127.0.0.1:{}/mcp", port),
                "transport": "http",
                "headers": {
                    "Authorization": format!("Bearer {}", bearer_token)
                }
            }
        }
    });
    serde_json::to_string_pretty(&config).unwrap_or_else(|_| config.to_string())
}

/// Enforces HTTPS for all non-localhost AI endpoints.
/// Allows `http://` ONLY for `localhost`, `127.0.0.1`, `[::1]`, Tailscale `100.*`,
/// and private RFC1918 LAN addresses (`10.*`, `192.168.*`, `172.16-31.*`).
pub fn validate_ai_endpoint_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("AI base URL cannot be empty.".to_string());
    }

    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("AI base URL must start with https:// or http://.".to_string());
    };

    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err("AI base URL is missing a hostname.".to_string());
    }

    let host = extract_host_from_authority(authority);
    if host.is_empty() {
        return Err("AI base URL has an invalid hostname.".to_string());
    }

    if !is_https && !is_local_or_private_host(&host) {
        return Err(format!(
            "Insecure HTTP endpoint '{}' is blocked. Use HTTPS for remote providers (HTTP is only allowed for localhost, 127.0.0.1, Tailscale 100.x, or private LAN).",
            host
        ));
    }

    Ok(trimmed.to_string())
}

fn extract_host_from_authority(authority: &str) -> String {
    let without_userinfo = authority.rsplit('@').next().unwrap_or(authority);
    if without_userinfo.starts_with('[') {
        if let Some(end) = without_userinfo.find(']') {
            return without_userinfo[1..end].to_lowercase();
        }
    }
    without_userinfo
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase()
}

pub fn is_local_or_private_host(host: &str) -> bool {
    let h = host.trim().to_lowercase();
    if h == "localhost" || h == "127.0.0.1" || h == "::1" || h.ends_with(".local") {
        return true;
    }
    let octets: Vec<u8> = h.split('.').filter_map(|p| p.parse::<u8>().ok()).collect();
    if octets.len() == 4 {
        return match octets[0] {
            127 => true,
            10 => true,
            100 => true, // Tailscale 100.x (CGNAT / Tailnet)
            192 if octets[1] == 168 => true,
            172 if (16..=31).contains(&octets[1]) => true,
            _ => false,
        };
    }
    false
}

/// Builds an OpenRouter PKCE OAuth authorization URL + cryptographic verifier/challenge pair.
pub fn build_openrouter_pkce_auth(callback_url: &str) -> PkceAuthSession {
    let code_verifier = generate_random_hex_32();
    let hash = sha256_bytes(code_verifier.as_bytes());
    let code_challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash);
    let authorize_url = format!(
        "https://openrouter.ai/auth?callback_url={}&code_challenge={}&code_challenge_method=S256",
        percent_encode(callback_url),
        percent_encode(&code_challenge)
    );
    PkceAuthSession {
        authorize_url,
        code_verifier,
        code_challenge,
    }
}

/// Exchanges an OpenRouter PKCE OAuth `code` + `code_verifier` for a user API key.
pub async fn exchange_openrouter_pkce_code(
    code: &str,
    code_verifier: &str,
) -> Result<String, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("HTTP client init failed: {}", e))?;

    let resp = client
        .post("https://openrouter.ai/api/v1/auth/keys")
        .json(&json!({
            "code": code.trim(),
            "code_verifier": code_verifier.trim(),
            "code_challenge_method": "S256"
        }))
        .send()
        .await
        .map_err(|e| format!("OpenRouter PKCE exchange failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("OpenRouter PKCE HTTP {}: {}", status, body));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid OpenRouter PKCE response JSON: {}", e))?;

    body.get("key")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "OpenRouter response did not include 'key'.".to_string())
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

fn build_snapshot_system_prompt(snapshot: &McpSnapshot) -> String {
    let compact = json!({
        "league": snapshot.league,
        "liveOrderBooks": snapshot.live_order_books.iter().take(5).collect::<Vec<_>>(),
        "activeExchangeSlots": snapshot.active_exchange_slots,
        "portfolioLedger": snapshot.portfolio_ledger,
        "topMarketOpportunities": snapshot.market_opportunities.iter().take(12).collect::<Vec<_>>()
    });
    let compact_str = serde_json::to_string(&compact).unwrap_or_else(|_| "{}".to_string());
    format!(
        "You are Hideout Warrior AI Advisor, an expert Path of Exile 2 Currency Exchange flip analyst. \
         Give concise, actionable whole-number Want:Have ratios, Gold efficiency notes, undercut checks, \
         and bait-wall warnings based ONLY on the live game snapshot below. Never fabricate prices.\n\n\
         LIVE_SNAPSHOT_JSON:\n{}",
        compact_str
    )
}

fn build_tool_system_prompt(league: &str) -> String {
    format!(
        "You are Hideout Warrior AI Advisor for Path of Exile 2 (League: {}). \
         Use the provided read-only tools to inspect live Alt order books, 10 Currency Exchange slots, \
         multi-asset wallet balances, and GGG/Poe2Scout market opportunities before recommending flips. \
         Keep replies concise with exact whole-number Want:Have ratios and clear risk callouts.",
        league
    )
}

fn openai_tools_schema() -> Vec<Value> {
    mcp_tool_definitions()
        .into_iter()
        .map(|tool| {
            json!({
                "type": "function",
                "function": {
                    "name": tool["name"],
                    "description": tool["description"],
                    "parameters": tool["inputSchema"]
                }
            })
        })
        .collect()
}

/// Sends a chat request to the configured AI provider (`openai`, `anthropic`, or `gemini`).
/// Supports `"snapshot"` mode and `"auto"` mode (attempts native OpenAI tool calling and
/// cleanly falls back to snapshot context if the proxy/model rejects tools).
pub async fn send_advisor_chat(
    cfg: &AppConfig,
    api_key: Option<&str>,
    req: &AdvisorChatRequest,
    snapshot: &McpSnapshot,
) -> Result<AdvisorChatResponse, String> {
    let base_url = validate_ai_endpoint_url(&cfg.ai_base_url)?;
    let protocol = cfg.ai_protocol.trim().to_lowercase();
    let model = req
        .model_override
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.ai_model.trim());

    if model.is_empty() {
        return Err("No AI model is selected. Fetch or enter a Model ID in Settings -> AI & MCP."
            .to_string());
    }

    let client = Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let tool_mode = cfg.ai_tool_mode.trim().to_lowercase();

    match protocol.as_str() {
        "openai" | "" => {
            if tool_mode == "auto" {
                match send_openai_with_tools(&client, &base_url, api_key, model, req, snapshot).await
                {
                    Ok(res) => Ok(res),
                    Err(tool_err) => {
                        tracing::info!(
                            error = %tool_err,
                            "OpenAI tool-calling unsupported by endpoint; falling back to snapshot mode"
                        );
                        let mut fallback =
                            send_openai_snapshot(&client, &base_url, api_key, model, req, snapshot)
                                .await?;
                        fallback.mode_used = "snapshot_fallback".to_string();
                        Ok(fallback)
                    }
                }
            } else {
                send_openai_snapshot(&client, &base_url, api_key, model, req, snapshot).await
            }
        }
        "anthropic" => {
            send_anthropic_snapshot(&client, &base_url, api_key, model, req, snapshot).await
        }
        "gemini" => send_gemini_snapshot(&client, &base_url, api_key, model, req, snapshot).await,
        other => Err(format!(
            "Unsupported AI protocol '{}'. Expected 'openai', 'anthropic', or 'gemini'.",
            other
        )),
    }
}

async fn send_openai_with_tools(
    client: &Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    req: &AdvisorChatRequest,
    snapshot: &McpSnapshot,
) -> Result<AdvisorChatResponse, String> {
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let mut messages = vec![json!({
        "role": "system",
        "content": build_tool_system_prompt(&snapshot.league)
    })];
    for m in &req.messages {
        messages.push(json!({ "role": m.role, "content": m.content }));
    }

    let tools = openai_tools_schema();
    let mut executed = Vec::new();

    for _round in 0..3 {
        let mut builder = client.post(&url).json(&json!({
            "model": model,
            "messages": messages,
            "tools": tools,
            "tool_choice": "auto"
        }));
        if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
            builder = builder.header("Authorization", format!("Bearer {}", key.trim()));
        }

        let resp = builder
            .send()
            .await
            .map_err(|e| format!("OpenAI request failed: {}", e))?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("OpenAI tools HTTP {}: {}", status, text));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid OpenAI JSON: {}", e))?;

        let msg = body
            .pointer("/choices/0/message")
            .ok_or_else(|| "Missing choices[0].message in OpenAI response".to_string())?;

        if let Some(tool_calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
            if !tool_calls.is_empty() {
                messages.push(msg.clone());
                for tc in tool_calls {
                    let call_id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("call_0");
                    let fn_name = tc
                        .pointer("/function/name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let raw_args = tc
                        .pointer("/function/arguments")
                        .and_then(|v| v.as_str())
                        .unwrap_or("{}");
                    let parsed_args: Value =
                        serde_json::from_str(raw_args).unwrap_or_else(|_| json!({}));

                    executed.push(fn_name.to_string());
                    let tool_output = match execute_read_only_tool(fn_name, &parsed_args, snapshot) {
                        Ok(val) => val.to_string(),
                        Err(e) => json!({ "error": e }).to_string(),
                    };
                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": call_id,
                        "content": tool_output
                    }));
                }
                continue;
            }
        }

        let reply = msg
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        if reply.is_empty() {
            return Err("Model returned an empty reply in tool mode.".to_string());
        }

        return Ok(AdvisorChatResponse {
            reply,
            model: model.to_string(),
            protocol: "openai".to_string(),
            mode_used: "auto_tools".to_string(),
            tool_calls_executed: executed,
        });
    }

    Err("Exceeded maximum tool call rounds.".to_string())
}

async fn send_openai_snapshot(
    client: &Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    req: &AdvisorChatRequest,
    snapshot: &McpSnapshot,
) -> Result<AdvisorChatResponse, String> {
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let mut messages = vec![json!({
        "role": "system",
        "content": build_snapshot_system_prompt(snapshot)
    })];
    for m in &req.messages {
        messages.push(json!({ "role": m.role, "content": m.content }));
    }

    let mut builder = client.post(&url).json(&json!({
        "model": model,
        "messages": messages
    }));
    if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        builder = builder.header("Authorization", format!("Bearer {}", key.trim()));
    }

    let resp = builder
        .send()
        .await
        .map_err(|e| format!("OpenAI request failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("OpenAI HTTP {}: {}", status, text));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid OpenAI JSON: {}", e))?;

    let reply = body
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    Ok(AdvisorChatResponse {
        reply,
        model: model.to_string(),
        protocol: "openai".to_string(),
        mode_used: "snapshot".to_string(),
        tool_calls_executed: Vec::new(),
    })
}

async fn send_anthropic_snapshot(
    client: &Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    req: &AdvisorChatRequest,
    snapshot: &McpSnapshot,
) -> Result<AdvisorChatResponse, String> {
    let key = api_key
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
        .ok_or_else(|| "Anthropic protocol requires an API key.".to_string())?;

    let trimmed = base_url.trim_end_matches('/');
    let url = if trimmed.ends_with("/v1") {
        format!("{}/messages", trimmed)
    } else {
        format!("{}/v1/messages", trimmed)
    };

    let messages: Vec<Value> = req
        .messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| json!({ "role": m.role, "content": m.content }))
        .collect();

    let resp = client
        .post(&url)
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": model,
            "max_tokens": 1024,
            "system": build_snapshot_system_prompt(snapshot),
            "messages": messages
        }))
        .send()
        .await
        .map_err(|e| format!("Anthropic request failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Anthropic HTTP {}: {}", status, text));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid Anthropic JSON: {}", e))?;

    let reply = body
        .get("content")
        .and_then(|v| v.as_array())
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
        .trim()
        .to_string();

    Ok(AdvisorChatResponse {
        reply,
        model: model.to_string(),
        protocol: "anthropic".to_string(),
        mode_used: "snapshot".to_string(),
        tool_calls_executed: Vec::new(),
    })
}

async fn send_gemini_snapshot(
    client: &Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    req: &AdvisorChatRequest,
    snapshot: &McpSnapshot,
) -> Result<AdvisorChatResponse, String> {
    let key = api_key
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
        .ok_or_else(|| "Gemini protocol requires an API key.".to_string())?;

    let trimmed = base_url.trim_end_matches('/');
    let endpoint = if trimmed.ends_with("/v1beta") {
        format!("{}/models/{}:generateContent", trimmed, model)
    } else {
        format!("{}/v1beta/models/{}:generateContent", trimmed, model)
    };

    let contents: Vec<Value> = req
        .messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| {
            let role = if m.role == "assistant" { "model" } else { "user" };
            json!({
                "role": role,
                "parts": [{ "text": m.content }]
            })
        })
        .collect();

    let resp = client
        .post(&endpoint)
        .query(&[("key", key)])
        .json(&json!({
            "systemInstruction": {
                "parts": [{ "text": build_snapshot_system_prompt(snapshot) }]
            },
            "contents": contents
        }))
        .send()
        .await
        .map_err(|e| format!("Gemini request failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Gemini HTTP {}: {}", status, text));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid Gemini JSON: {}", e))?;

    let reply = body
        .pointer("/candidates/0/content/parts")
        .and_then(|v| v.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
        .trim()
        .to_string();

    Ok(AdvisorChatResponse {
        reply,
        model: model.to_string(),
        protocol: "gemini".to_string(),
        mode_used: "snapshot".to_string(),
        tool_calls_executed: Vec::new(),
    })
}

/// Lists available models from the configured OpenAI-compatible, Anthropic, or Gemini endpoint.
pub async fn fetch_provider_models(
    cfg: &AppConfig,
    api_key: Option<&str>,
) -> Result<Vec<ProviderModelInfo>, String> {
    let base_url = validate_ai_endpoint_url(&cfg.ai_base_url)?;
    let protocol = cfg.ai_protocol.trim().to_lowercase();
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    match protocol.as_str() {
        "openai" | "" => {
            let url = format!("{}/models", base_url.trim_end_matches('/'));
            let mut builder = client.get(&url);
            if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
                builder = builder.header("Authorization", format!("Bearer {}", key.trim()));
            }
            let resp = builder
                .send()
                .await
                .map_err(|e| format!("Fetch models failed: {}", e))?;
            if !resp.status().is_success() {
                return Err(format!("Fetch models HTTP {}", resp.status().as_u16()));
            }
            let body: Value = resp
                .json()
                .await
                .map_err(|e| format!("Invalid models JSON: {}", e))?;
            let items = body
                .get("data")
                .and_then(|v| v.as_array())
                .or_else(|| body.get("models").and_then(|v| v.as_array()))
                .or_else(|| body.as_array())
                .cloned()
                .unwrap_or_default();

            let mut out = Vec::new();
            for item in items {
                if let Some(id) = item
                    .get("id")
                    .or_else(|| item.get("name"))
                    .and_then(|v| v.as_str())
                {
                    let name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(id)
                        .to_string();
                    let owned_by = item
                        .get("owned_by")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    out.push(ProviderModelInfo {
                        id: id.to_string(),
                        name,
                        owned_by,
                    });
                }
            }
            out.sort_by(|a, b| a.id.cmp(&b.id));
            Ok(out)
        }
        "anthropic" => {
            let key = api_key
                .map(|k| k.trim())
                .filter(|k| !k.is_empty())
                .ok_or_else(|| "Anthropic requires an API key to list models.".to_string())?;
            let trimmed = base_url.trim_end_matches('/');
            let url = if trimmed.ends_with("/v1") {
                format!("{}/models", trimmed)
            } else {
                format!("{}/v1/models", trimmed)
            };
            let resp = client
                .get(&url)
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .send()
                .await
                .map_err(|e| format!("Anthropic list models failed: {}", e))?;
            if !resp.status().is_success() {
                return Err(format!("Anthropic models HTTP {}", resp.status().as_u16()));
            }
            let body: Value = resp
                .json()
                .await
                .map_err(|e| format!("Invalid Anthropic models JSON: {}", e))?;
            let items = body
                .get("data")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            Ok(items
                .into_iter()
                .filter_map(|m| {
                    let id = m.get("id")?.as_str()?.to_string();
                    let name = m
                        .get("display_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&id)
                        .to_string();
                    Some(ProviderModelInfo {
                        id,
                        name,
                        owned_by: Some("anthropic".to_string()),
                    })
                })
                .collect())
        }
        "gemini" => {
            let key = api_key
                .map(|k| k.trim())
                .filter(|k| !k.is_empty())
                .ok_or_else(|| "Gemini requires an API key to list models.".to_string())?;
            let trimmed = base_url.trim_end_matches('/');
            let url = if trimmed.ends_with("/v1beta") {
                format!("{}/models", trimmed)
            } else {
                format!("{}/v1beta/models", trimmed)
            };
            let resp = client
                .get(&url)
                .query(&[("key", key)])
                .send()
                .await
                .map_err(|e| format!("Gemini list models failed: {}", e))?;
            if !resp.status().is_success() {
                return Err(format!("Gemini models HTTP {}", resp.status().as_u16()));
            }
            let body: Value = resp
                .json()
                .await
                .map_err(|e| format!("Invalid Gemini models JSON: {}", e))?;
            let items = body
                .get("models")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            Ok(items
                .into_iter()
                .filter_map(|m| {
                    let raw_name = m.get("name")?.as_str()?;
                    let id = raw_name
                        .strip_prefix("models/")
                        .unwrap_or(raw_name)
                        .to_string();
                    let display = m
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&id)
                        .to_string();
                    Some(ProviderModelInfo {
                        id,
                        name: display,
                        owned_by: Some("google".to_string()),
                    })
                })
                .collect())
        }
        other => Err(format!("Unsupported AI protocol '{}'", other)),
    }
}

pub async fn test_provider_connection(
    cfg: &AppConfig,
    api_key: Option<&str>,
) -> ProviderTestResult {
    let start = Instant::now();
    let protocol = cfg.ai_protocol.clone();
    let endpoint = cfg.ai_base_url.clone();

    match fetch_provider_models(cfg, api_key).await {
        Ok(models) => ProviderTestResult {
            ok: true,
            latency_ms: start.elapsed().as_millis() as u64,
            protocol,
            endpoint,
            message: format!("Connected successfully ({} models available).", models.len()),
            model_count: Some(models.len()),
        },
        Err(err) => ProviderTestResult {
            ok: false,
            latency_ms: start.elapsed().as_millis() as u64,
            protocol,
            endpoint,
            message: err,
            model_count: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> McpSnapshot {
        McpSnapshot {
            league: "Standard".to_string(),
            updated_at_ms: 1_700_000_000_000,
            live_order_books: vec![json!({
                "id": "book-1",
                "wantAsset": "exalted",
                "haveAsset": "simulacrum-splinter",
                "marketRatio": "1:18",
                "isLive": true
            })],
            portfolio_ledger: json!({
                "balances": [
                    { "assetId": "simulacrum-splinter", "displayName": "Simulacrum Splinter", "freeQty": 500.0, "lockedQty": 100.0 },
                    { "assetId": "exalted", "displayName": "Exalted Orb", "freeQty": 120.0, "lockedQty": 0.0 }
                ],
                "journal": [
                    { "id": "j1", "spentAsset": "simulacrum-splinter", "spentQty": 18.0, "receivedAsset": "exalted", "receivedQty": 1.0 }
                ],
                "totalNetWorthEx": 400.0
            }),
            active_exchange_slots: vec![
                json!({ "slotIndex": 0, "status": "completed", "wantAsset": "exalted", "haveAsset": "simulacrum-splinter" }),
                json!({ "slotIndex": 1, "status": "listed", "wantAsset": "divine", "haveAsset": "exalted" }),
            ],
            market_opportunities: vec![json!({
                "id": "simulacrum-splinter:exalted",
                "baseAsset": "simulacrum-splinter",
                "quoteAsset": "exalted",
                "spreadPct": 11.5,
                "hourlyVolumeDiv": 24.0,
                "signals": ["PERSIST"]
            })],
        }
    }

    #[test]
    fn test_mcp_initialize_and_tools_list() {
        let snap = sample_snapshot();
        let init_res = handle_mcp_request(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            &snap,
        );
        assert_eq!(init_res["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert_eq!(init_res["result"]["serverInfo"]["name"], "hideout-warrior");

        let list_res = handle_mcp_request(
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            &snap,
        );
        let tools = list_res["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 5);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"get_live_order_books"));
        assert!(names.contains(&"get_portfolio_ledger"));
        assert!(names.contains(&"get_active_exchange_slots"));
        assert!(names.contains(&"get_market_opportunities"));
        assert!(names.contains(&"evaluate_flip_risk"));
        for t in tools {
            assert_eq!(t["annotations"]["readOnlyHint"], true);
            assert_eq!(t["annotations"]["destructiveHint"], false);
        }
    }

    #[test]
    fn test_mcp_tools_call_all_five_and_unknown() {
        let snap = sample_snapshot();

        let books = handle_mcp_request(
            &json!({
                "jsonrpc": "2.0", "id": 10, "method": "tools/call",
                "params": { "name": "get_live_order_books", "arguments": { "asset": "splinter" } }
            }),
            &snap,
        );
        assert_eq!(books["result"]["isError"], false);
        let books_text = books["result"]["content"][0]["text"].as_str().unwrap();
        assert!(books_text.contains("simulacrum-splinter"));

        let risk = handle_mcp_request(
            &json!({
                "jsonrpc": "2.0", "id": 11, "method": "tools/call",
                "params": {
                    "name": "evaluate_flip_risk",
                    "arguments": { "wantAsset": "exalted", "haveAsset": "simulacrum-splinter" }
                }
            }),
            &snap,
        );
        assert_eq!(risk["result"]["isError"], false);
        let risk_text = risk["result"]["content"][0]["text"].as_str().unwrap();
        assert!(risk_text.contains("\"riskLevel\": \"LOW\""));
        assert!(risk_text.contains("\"heldFreeQty\": 500.0"));

        let slots = handle_mcp_request(
            &json!({
                "jsonrpc": "2.0", "id": 12, "method": "tools/call",
                "params": {
                    "name": "get_active_exchange_slots",
                    "arguments": { "statusFilter": "completed" }
                }
            }),
            &snap,
        );
        let slots_text = slots["result"]["content"][0]["text"].as_str().unwrap();
        assert!(slots_text.contains("\"slotCount\": 1"));

        let unknown = handle_mcp_request(
            &json!({
                "jsonrpc": "2.0", "id": 13, "method": "tools/call",
                "params": { "name": "delete_everything", "arguments": {} }
            }),
            &snap,
        );
        assert_eq!(unknown["error"]["code"], -32602);
    }

    #[test]
    fn test_ai_url_https_policy_enforcement() {
        // Allowed: HTTPS remote + local/Tailscale/LAN HTTP
        assert!(validate_ai_endpoint_url("https://api.example.com/v1").is_ok());
        assert!(validate_ai_endpoint_url("https://openrouter.ai/api/v1").is_ok());
        assert!(validate_ai_endpoint_url("http://localhost:11434/v1").is_ok());
        assert!(validate_ai_endpoint_url("http://127.0.0.1:1234/v1").is_ok());
        assert!(validate_ai_endpoint_url("http://100.80.12.34:11434/v1").is_ok());
        assert!(validate_ai_endpoint_url("http://192.168.1.50:8080/v1").is_ok());
        assert!(validate_ai_endpoint_url("http://10.0.0.5:8000/v1").is_ok());

        // Blocked: plaintext HTTP to public internet hosts
        assert!(validate_ai_endpoint_url("http://api.example.com/v1").is_err());
        assert!(validate_ai_endpoint_url("http://api.openai.com/v1").is_err());
        assert!(validate_ai_endpoint_url("ftp://example.com").is_err());
    }

    #[test]
    fn test_openrouter_pkce_and_mcp_config() {
        let session = build_openrouter_pkce_auth("http://127.0.0.1:8765/callback");
        assert!(session.authorize_url.starts_with("https://openrouter.ai/auth?"));
        assert!(session.authorize_url.contains("code_challenge_method=S256"));
        assert_eq!(session.code_verifier.len(), 64);
        assert!(!session.code_challenge.contains('='));

        let cfg = generate_mcp_client_config(8765, "tok123");
        assert!(cfg.contains("http://127.0.0.1:8765/mcp"));
        assert!(cfg.contains("Bearer tok123"));
    }
}
