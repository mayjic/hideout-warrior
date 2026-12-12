use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierPayload {
    pub left: f64,
    pub right: f64,
    pub stock: i64,
    pub is_tail: bool,
    pub bbox: Option<[i32; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanRequestPayload {
    pub league: String,
    pub want_name: String,
    pub have_name: String,
    pub available_tiers: Vec<TierPayload>,
    pub competing_tiers: Vec<TierPayload>,
    pub strategy: String,
    pub budget_div: f64,
    pub budget_currency: String,
    pub fallback_quote: String,
    pub auto_skip_thin_walls: bool,
    pub push_live: bool,
}

pub fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| format!("Failed creating HTTP client: {e}"))
}

pub async fn check_server_me(client: &reqwest::Client, server_url: &str) -> Result<Value, String> {
    let base = server_url.trim().trim_end_matches('/');
    let url = format!("{base}/api/me");
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Server unreachable ({url}): {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}", resp.status()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Invalid JSON from server: {e}"))
}

pub async fn fetch_server_leagues(
    client: &reqwest::Client,
    server_url: &str,
) -> Result<Value, String> {
    let base = server_url.trim().trim_end_matches('/');
    let url = format!("{base}/api/leagues");
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed fetching leagues ({url}): {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Leagues HTTP {}", resp.status()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Invalid leagues JSON: {e}"))
}

pub async fn post_ocr_plan(
    client: &reqwest::Client,
    server_url: &str,
    push_token: &str,
    payload: &PlanRequestPayload,
) -> Result<Value, String> {
    let base = server_url.trim().trim_end_matches('/');
    let url = format!("{base}/api/ocr/plan");
    let mut req = client.post(&url).json(payload);
    if !push_token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", push_token.trim()));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Failed contacting Python engine ({url}): {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Python engine HTTP {}", resp.status()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Invalid plan JSON: {e}"))
}
