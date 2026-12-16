use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use reqwest::Client;
use serde_json::{json, Value};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::ai_mcp::{
    handle_mcp_request, AdvisorChatRequest, AdvisorChatResponse, McpSnapshot,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Loosely coupled bridge implemented by `AppState` in `lib.rs` so the Axum HTTP/MCP
/// server never creates circular dependencies with Tauri or vision/ledger modules.
pub trait ServiceBridge: Send + Sync {
    fn health_json(&self) -> BoxFuture<'_, Value>;
    fn snapshot_json(&self) -> BoxFuture<'_, Value>;
    fn mcp_snapshot(&self) -> BoxFuture<'_, McpSnapshot>;
    fn market_opportunities(&self) -> BoxFuture<'_, Result<Value, String>>;
    fn refresh_market(&self) -> BoxFuture<'_, Result<Value, String>>;
    fn get_live_books(&self) -> BoxFuture<'_, Result<Vec<Value>, String>>;
    fn push_live_book(&self, book: Value) -> BoxFuture<'_, Result<Value, String>>;
    fn ai_chat(&self, req: AdvisorChatRequest) -> BoxFuture<'_, Result<AdvisorChatResponse, String>>;
    fn is_browser_ai_chat_allowed(&self) -> bool;
    fn is_mcp_enabled(&self) -> bool;
    fn verify_mcp_token(&self, token: &str) -> bool;
    fn verify_hub_token(&self, token: &str) -> bool;
    fn dist_dir(&self) -> Option<PathBuf>;
    fn api_action(&self, _action: &str, _body: Value) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async { Err("Action not implemented".to_string()) })
    }
}

/// Builds the embedded Axum 0.8 HTTP + MCP + Static WebUI router.
pub fn build_router(state: Arc<dyn ServiceBridge>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| {
            origin
                .to_str()
                .map(is_allowed_browser_origin)
                .unwrap_or(false)
        }))
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT]);

    Router::new()
        .route("/api/health", get(handle_health))
        .route("/api/snapshot", get(handle_snapshot))
        .route(
            "/api/market/opportunities",
            get(handle_market_opportunities),
        )
        .route("/api/market/refresh", post(handle_market_refresh))
        .route("/api/market/leagues", get(action_get("market_leagues")))
        .route("/api/market/simulate", post(action_post("market_simulate")))
        .route("/api/market/history", post(action_post("market_history")))
        .route("/api/live-books/recompute", post(action_post("live_recompute")))
        .route("/api/wallet/log-trade", post(action_post("wallet_log_trade")))
        .route(
            "/api/live-books",
            get(handle_get_live_books).post(handle_push_live_book),
        )
        .route("/api/ai/chat", post(handle_ai_chat))
        .route("/api/live-books/rescan", post(action_post("live_rescan")))
        .route("/api/live-books/pin", post(action_post("live_pin")))
        .route("/api/live-books/bridge", post(action_post("wallet_bridge")))
        .route("/api/market/pin", post(action_post("market_pin")))
        .route("/api/exchange/scan", post(action_post("exchange_scan")))
        .route("/api/session/toggle", post(action_post("session_toggle")))
        .route("/api/wallet/scan-picker", post(action_post("wallet_scan_picker")))
        .route("/api/wallet/seed", post(action_post("wallet_seed")))
        .route("/api/wallet/balance", post(action_post("wallet_balance")))
        .route("/api/discord/post", post(action_post("discord_post")))
        .route("/api/discord/board-preview", get(action_get("discord_board_png")))
        .route("/api/diagnostics/snapshot", post(action_post("diag_snapshot")))
        .route("/api/config", post(action_post("save_config")))
        .route("/api/secrets", post(action_post("save_secret")))
        .route("/api/updates/check", get(handle_updates_check))
        .route("/api/storage/verify-backup", post(action_post("verify_backup")))
        .route("/api/ai/models", get(action_get("ai_models")))
        .route("/api/ai/test", post(action_post("ai_test")))
        .route("/api/mcp/config", get(action_get("mcp_config")))
        .route("/mcp", post(handle_mcp))
        .fallback(serve_static_dist)
        .layer(cors)
        .with_state(state)
}

/// Starts the embedded Axum server on `127.0.0.1:{port}` (standalone) or `0.0.0.0:{port}`
/// when `bind_tailscale` is enabled.
pub async fn start_http_server(
    state: Arc<dyn ServiceBridge>,
    port: u16,
    bind_tailscale: bool,
) -> Result<(), String> {
    let ip = if bind_tailscale {
        IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    } else {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    };
    let addr = SocketAddr::new(ip, port);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("Failed to bind HTTP server on {}: {}", addr, e))?;

    tracing::info!(%addr, bind_tailscale, "Hideout Warrior HTTP/MCP server listening");
    let app = build_router(state);
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("HTTP server exited with error: {}", e))
}

async fn handle_health(State(state): State<Arc<dyn ServiceBridge>>) -> Json<Value> {
    Json(state.health_json().await)
}

fn action_post(
    action: &'static str,
) -> impl Fn(State<Arc<dyn ServiceBridge>>, Option<Json<Value>>) -> BoxFuture<'static, (StatusCode, Json<Value>)>
       + Clone {
    move |State(state): State<Arc<dyn ServiceBridge>>, body: Option<Json<Value>>| {
        let payload = body.map(|j| j.0).unwrap_or(Value::Null);
        Box::pin(async move {
            match state.api_action(action, payload).await {
                Ok(val) => (StatusCode::OK, Json(val)),
                Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
            }
        })
    }
}

fn action_get(
    action: &'static str,
) -> impl Fn(State<Arc<dyn ServiceBridge>>) -> BoxFuture<'static, (StatusCode, Json<Value>)> + Clone {
    move |State(state): State<Arc<dyn ServiceBridge>>| {
        Box::pin(async move {
            match state.api_action(action, Value::Null).await {
                Ok(val) => (StatusCode::OK, Json(val)),
                Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
            }
        })
    }
}

async fn handle_updates_check(
    State(state): State<Arc<dyn ServiceBridge>>,
    uri: Uri,
) -> impl IntoResponse {
    let prerelease = uri
        .query()
        .map(|q| q.contains("prerelease=1") || q.contains("prerelease=true"))
        .unwrap_or(false);
    match state
        .api_action("updates_check", json!({ "includePrerelease": prerelease }))
        .await
    {
        Ok(val) => (StatusCode::OK, Json(val)),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

async fn handle_snapshot(State(state): State<Arc<dyn ServiceBridge>>) -> Json<Value> {
    Json(state.snapshot_json().await)
}

async fn handle_market_opportunities(
    State(state): State<Arc<dyn ServiceBridge>>,
) -> impl IntoResponse {
    match state.market_opportunities().await {
        Ok(val) => (StatusCode::OK, Json(val)),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))),
    }
}

async fn handle_market_refresh(
    State(state): State<Arc<dyn ServiceBridge>>,
) -> impl IntoResponse {
    match state.refresh_market().await {
        Ok(val) => (StatusCode::OK, Json(val)),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))),
    }
}

async fn handle_get_live_books(
    State(state): State<Arc<dyn ServiceBridge>>,
) -> impl IntoResponse {
    match state.get_live_books().await {
        Ok(books) => (StatusCode::OK, Json(json!({ "books": books }))),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))),
    }
}

async fn handle_push_live_book(
    State(state): State<Arc<dyn ServiceBridge>>,
    headers: HeaderMap,
    Json(book): Json<Value>,
) -> impl IntoResponse {
    // Require Hub Bearer token when accessed over a non-loopback Host (Tailscale Hub sync).
    if !is_loopback_host_header(&headers) {
        let Some(token) = extract_bearer_token(&headers) else {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Missing Authorization Bearer token for remote hub sync." })),
            );
        };
        if !state.verify_hub_token(token) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Invalid Hub access token." })),
            );
        }
    }

    match state.push_live_book(book).await {
        Ok(saved) => (StatusCode::OK, Json(saved)),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

async fn handle_ai_chat(
    State(state): State<Arc<dyn ServiceBridge>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !state.is_browser_ai_chat_allowed() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "Browser AI chat is disabled. Enable 'Allow Browser AI Chat' in Settings -> AI & MCP."
            })),
        );
    }

    // When called remotely (e.g. over Tailscale), strictly enforce Hub Bearer token.
    if !is_loopback_host_header(&headers) {
        let Some(token) = extract_bearer_token(&headers) else {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Missing Hub Bearer token for remote AI chat." })),
            );
        };
        if !state.verify_hub_token(token) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Invalid Hub Bearer token." })),
            );
        }
    } else if let Some(token) = extract_bearer_token(&headers) {
        if !state.verify_hub_token(token) && !state.verify_mcp_token(token) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Invalid Bearer token." })),
            );
        }
    }

    let req: AdvisorChatRequest = if body.get("messages").is_some() {
        match serde_json::from_value(body) {
            Ok(r) => r,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("Invalid chat request: {e}") })),
                );
            }
        }
    } else {
        let mut messages: Vec<crate::ai_mcp::ChatMessage> = body
            .get("history")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|h| {
                        Some(crate::ai_mcp::ChatMessage {
                            role: h.get("role")?.as_str()?.to_string(),
                            content: h.get("content")?.as_str()?.to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(msg) = body.get("message").and_then(|v| v.as_str()) {
            if !msg.trim().is_empty() {
                messages.push(crate::ai_mcp::ChatMessage {
                    role: "user".to_string(),
                    content: msg.to_string(),
                });
            }
        }
        AdvisorChatRequest {
            messages,
            model_override: body
                .get("modelOverride")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        }
    };

    match state.ai_chat(req).await {
        Ok(res) => (
            StatusCode::OK,
            Json(json!({
                "reply": res.reply,
                "modeUsed": res.mode_used,
                "modelUsed": res.model,
                "toolCallsCount": res.tool_calls_executed.len(),
            })),
        ),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

async fn handle_mcp(
    State(state): State<Arc<dyn ServiceBridge>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !state.is_mcp_enabled() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "jsonrpc": "2.0",
                "id": body.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32000, "message": "Local MCP server is disabled in Settings." }
            })),
        );
    }

    // Strict Origin header validation to block browser CSRF / DNS rebinding attacks.
    if let Some(origin_val) = headers.get(header::ORIGIN) {
        let allowed = origin_val
            .to_str()
            .map(is_strict_local_origin)
            .unwrap_or(false);
        if !allowed {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "jsonrpc": "2.0",
                    "id": body.get("id").cloned().unwrap_or(Value::Null),
                    "error": { "code": -32001, "message": "Forbidden Origin header for MCP endpoint." }
                })),
            );
        }
    }

    // Strict Host header guard against DNS rebinding on /mcp.
    if !is_loopback_host_header(&headers) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "jsonrpc": "2.0",
                "id": body.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32002, "message": "MCP endpoint is restricted to localhost." }
            })),
        );
    }

    // Strict Bearer token authentication.
    let Some(token) = extract_bearer_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "jsonrpc": "2.0",
                "id": body.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32003, "message": "Missing Authorization: Bearer <mcp_token>." }
            })),
        );
    };

    if !state.verify_mcp_token(token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "jsonrpc": "2.0",
                "id": body.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32003, "message": "Invalid MCP Bearer token." }
            })),
        );
    }

    let snapshot = state.mcp_snapshot().await;
    let reply = handle_mcp_request(&body, &snapshot);
    (StatusCode::OK, Json(reply))
}

async fn serve_static_dist(State(state): State<Arc<dyn ServiceBridge>>, uri: Uri) -> Response {
    let raw_path = uri.path();
    if raw_path.starts_with("/api/") || raw_path == "/mcp" {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Endpoint not found" })),
        )
            .into_response();
    }

    let Some(dist_root) = state.dist_dir() else {
        return (StatusCode::NOT_FOUND, "WebUI dist directory not configured").into_response();
    };
    if !dist_root.is_dir() {
        return (StatusCode::NOT_FOUND, "WebUI dist directory missing").into_response();
    }

    let rel = raw_path.trim_start_matches('/');
    let candidate = if rel.is_empty() {
        dist_root.join("index.html")
    } else {
        match safe_join(&dist_root, rel) {
            Some(p) => p,
            None => return (StatusCode::FORBIDDEN, "Invalid path").into_response(),
        }
    };

    let target = if candidate.is_file() {
        candidate
    } else {
        let spa_index = dist_root.join("index.html");
        if spa_index.is_file() {
            spa_index
        } else {
            return (StatusCode::NOT_FOUND, "Not found").into_response();
        }
    };

    match tokio::fs::read(&target).await {
        Ok(bytes) => {
            let mime = guess_mime(&target);
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) => (StatusCode::NOT_FOUND, "File read error").into_response(),
    }
}

fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

fn guess_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

pub fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    raw.strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

pub fn is_loopback_host_header(headers: &HeaderMap) -> bool {
    let Some(host_val) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let host = extract_host(host_val);
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
}

/// Strictly local origins permitted to call `/mcp`.
pub fn is_strict_local_origin(origin: &str) -> bool {
    let lower = origin.trim().to_lowercase();
    if lower == "tauri://localhost"
        || lower == "http://tauri.localhost"
        || lower == "https://tauri.localhost"
    {
        return true;
    }
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let host = extract_host(rest.split('/').next().unwrap_or(""));
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
}

/// Browser CORS origins allowed for `/api/*` (localhost + Tailscale 100.x + LAN).
pub fn is_allowed_browser_origin(origin: &str) -> bool {
    if is_strict_local_origin(origin) {
        return true;
    }
    let lower = origin.trim().to_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let host = extract_host(rest.split('/').next().unwrap_or(""));
    crate::ai_mcp::is_local_or_private_host(&host)
}

fn extract_host(authority: &str) -> String {
    let trimmed = authority.trim();
    if trimmed.starts_with('[') {
        if let Some(end) = trimmed.find(']') {
            return trimmed[1..end].to_lowercase();
        }
    }
    trimmed.split(':').next().unwrap_or("").to_lowercase()
}

/// Remote Tailscale Hub client helper: pushes a scanned `LiveOrderBook` JSON payload to a Hub.
pub async fn push_live_book_to_remote_hub(
    hub_url: &str,
    hub_token: &str,
    book: &Value,
) -> Result<Value, String> {
    let base = crate::ai_mcp::validate_ai_endpoint_url(hub_url)?;
    let url = format!("{}/api/live-books", base.trim_end_matches('/'));
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let mut req = client.post(&url).json(book);
    if !hub_token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", hub_token.trim()));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Remote hub push failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Remote hub push HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Invalid remote hub JSON: {}", e))
}

/// Remote Tailscale Hub client helper: pulls the shared pool of live Alt scans from a Hub.
pub async fn fetch_live_books_from_remote_hub(
    hub_url: &str,
    hub_token: &str,
) -> Result<Vec<Value>, String> {
    let base = crate::ai_mcp::validate_ai_endpoint_url(hub_url)?;
    let url = format!("{}/api/live-books", base.trim_end_matches('/'));
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let mut req = client.get(&url);
    if !hub_token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", hub_token.trim()));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Remote hub pull failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Remote hub pull HTTP {}", resp.status().as_u16()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid remote hub JSON: {}", e))?;
    Ok(body
        .get("books")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::sync::RwLock;
    use uuid::Uuid;

    struct MockBridge {
        books: RwLock<Vec<Value>>,
        allow_chat: AtomicBool,
        mcp_enabled: AtomicBool,
        mcp_token: String,
        hub_token: String,
        dist: Option<PathBuf>,
    }

    impl ServiceBridge for MockBridge {
        fn health_json(&self) -> BoxFuture<'_, Value> {
            Box::pin(async { json!({ "status": "ok", "version": "1.0.0" }) })
        }

        fn snapshot_json(&self) -> BoxFuture<'_, Value> {
            Box::pin(async { json!({ "league": "Standard", "slots": [] }) })
        }

        fn mcp_snapshot(&self) -> BoxFuture<'_, McpSnapshot> {
            Box::pin(async {
                McpSnapshot {
                    league: "Standard".to_string(),
                    updated_at_ms: 1_700_000_000_000,
                    live_order_books: self.books.read().await.clone(),
                    portfolio_ledger: json!({ "balances": [] }),
                    active_exchange_slots: Vec::new(),
                    market_opportunities: Vec::new(),
                }
            })
        }

        fn market_opportunities(&self) -> BoxFuture<'_, Result<Value, String>> {
            Box::pin(async { Ok(json!({ "pairs": [] })) })
        }

        fn refresh_market(&self) -> BoxFuture<'_, Result<Value, String>> {
            Box::pin(async { Ok(json!({ "refreshed": true })) })
        }

        fn get_live_books(&self) -> BoxFuture<'_, Result<Vec<Value>, String>> {
            Box::pin(async { Ok(self.books.read().await.clone()) })
        }

        fn push_live_book(&self, book: Value) -> BoxFuture<'_, Result<Value, String>> {
            Box::pin(async move {
                self.books.write().await.push(book.clone());
                Ok(json!({ "stored": true, "book": book }))
            })
        }

        fn ai_chat(
            &self,
            _req: AdvisorChatRequest,
        ) -> BoxFuture<'_, Result<AdvisorChatResponse, String>> {
            Box::pin(async {
                Ok(AdvisorChatResponse {
                    reply: "Buy 1 Divine for 300 Exalt.".to_string(),
                    model: "test-model".to_string(),
                    protocol: "openai".to_string(),
                    mode_used: "snapshot".to_string(),
                    tool_calls_executed: Vec::new(),
                })
            })
        }

        fn is_browser_ai_chat_allowed(&self) -> bool {
            self.allow_chat.load(Ordering::Relaxed)
        }

        fn is_mcp_enabled(&self) -> bool {
            self.mcp_enabled.load(Ordering::Relaxed)
        }

        fn verify_mcp_token(&self, token: &str) -> bool {
            token == self.mcp_token
        }

        fn verify_hub_token(&self, token: &str) -> bool {
            token == self.hub_token
        }

        fn dist_dir(&self) -> Option<PathBuf> {
            self.dist.clone()
        }
    }

    async fn spawn_test_server(bridge: Arc<MockBridge>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = build_router(bridge);
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[tokio::test]
    async fn test_http_routes_mcp_security_and_static_serving() {
        let dist_dir = std::env::temp_dir().join(format!("hw-dist-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dist_dir).unwrap();
        std::fs::write(dist_dir.join("index.html"), "<html>Hideout Warrior</html>").unwrap();

        let bridge = Arc::new(MockBridge {
            books: RwLock::new(Vec::new()),
            allow_chat: AtomicBool::new(false),
            mcp_enabled: AtomicBool::new(true),
            mcp_token: "mcp-secret-123".to_string(),
            hub_token: "hub-secret-456".to_string(),
            dist: Some(dist_dir.clone()),
        });

        let base = spawn_test_server(bridge.clone()).await;
        let client = Client::new();

        // 1. Health & static index.html
        let health: Value = client
            .get(format!("{}/api/health", base))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["status"], "ok");

        let html = client
            .get(format!("{}/", base))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(html.contains("Hideout Warrior"));

        // 2. Push & pull live books
        let push_resp = client
            .post(format!("{}/api/live-books", base))
            .json(&json!({ "id": "scan-1", "wantAsset": "divine", "haveAsset": "exalted" }))
            .send()
            .await
            .unwrap();
        assert_eq!(push_resp.status(), StatusCode::OK);

        let books_json: Value = client
            .get(format!("{}/api/live-books", base))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(books_json["books"].as_array().unwrap().len(), 1);

        // 3. AI chat gated by allow_browser_ai_chat
        let chat_denied = client
            .post(format!("{}/api/ai/chat", base))
            .json(&json!({ "messages": [{ "role": "user", "content": "Best flip?" }] }))
            .send()
            .await
            .unwrap();
        assert_eq!(chat_denied.status(), StatusCode::FORBIDDEN);

        bridge.allow_chat.store(true, Ordering::Relaxed);
        let chat_ok = client
            .post(format!("{}/api/ai/chat", base))
            .json(&json!({ "messages": [{ "role": "user", "content": "Best flip?" }] }))
            .send()
            .await
            .unwrap();
        assert_eq!(chat_ok.status(), StatusCode::OK);

        // 4. MCP security: reject missing Bearer, reject bad Origin, allow valid Bearer
        let mcp_no_auth = client
            .post(format!("{}/mcp", base))
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
            .send()
            .await
            .unwrap();
        assert_eq!(mcp_no_auth.status(), StatusCode::UNAUTHORIZED);

        let mcp_bad_origin = client
            .post(format!("{}/mcp", base))
            .header("Origin", "https://evil.attacker.example")
            .header("Authorization", "Bearer mcp-secret-123")
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
            .send()
            .await
            .unwrap();
        assert_eq!(mcp_bad_origin.status(), StatusCode::FORBIDDEN);

        let mcp_ok: Value = client
            .post(format!("{}/mcp", base))
            .header("Authorization", "Bearer mcp-secret-123")
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(mcp_ok["result"]["tools"].as_array().unwrap().len(), 5);

        let _ = std::fs::remove_dir_all(&dist_dir);
    }
}
