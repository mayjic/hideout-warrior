use std::time::Duration;

use chrono::{Local, Timelike, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::market::{MarketPair, SourceHealth};
use crate::secrets::SecretStore;
use crate::storage::AppConfig;

pub const DISCORD_API_BASE: &str = "https://discord.com/api/v10";
pub const EMBED_GOLD_COLOR: u32 = 0xD4AF37;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscordEmbedField {
    pub name: String,
    pub value: String,
    pub inline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordEmbedPreview {
    pub title: String,
    pub description: String,
    pub color: u32,
    pub fields: Vec<DiscordEmbedField>,
    pub footer: String,
    pub timestamp_iso: String,
    pub embed_json: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordPublishResult {
    pub posted: bool,
    pub skipped_reason: Option<String>,
    pub mode: String,
    pub message_id: Option<String>,
    pub edited_in_place: bool,
    pub timestamp_ms: i64,
}

/// Checks whether `current_hour` (0..=23) falls inside the configured quiet window.
/// Supports both same-day (e.g. 2..=6) and overnight wraparound (e.g. 23..=7) ranges.
pub fn is_in_quiet_hours(current_hour: u8, start: Option<u8>, end: Option<u8>) -> bool {
    let (Some(s), Some(e)) = (start, end) else {
        return false;
    };
    let h = current_hour % 24;
    let s = s % 24;
    let e = e % 24;
    if s == e {
        return false;
    }
    if s < e {
        h >= s && h < e
    } else {
        h >= s || h < e
    }
}

/// Renders a clean, mobile-friendly compact Discord Embed for the top 8 opportunities
/// plus source health summary.
pub fn build_board_embed(
    league: &str,
    pairs: &[MarketPair],
    sources: &[SourceHealth],
) -> DiscordEmbedPreview {
    let now_iso = Utc::now().to_rfc3339();
    let title = "Hideout Warrior v1.0 • Top Flip Board".to_string();
    let description = format!(
        "League: **{}** • Top {} Currency Exchange spreads (auto-updated in-place)",
        league,
        pairs.len().min(8)
    );

    let mut fields = Vec::new();
    if pairs.is_empty() {
        fields.push(DiscordEmbedField {
            name: "No Opportunities Cached".to_string(),
            value: "Refresh Market Board or scan a live ratio in-game to populate opportunities."
                .to_string(),
            inline: false,
        });
    } else {
        let mut lines = Vec::new();
        for (idx, p) in pairs.iter().take(8).enumerate() {
            let sig_str = if p.signals.is_empty() {
                String::new()
            } else {
                format!(" `[{}]`", p.signals.join(","))
            };
            let persist_str = if p.persistence_window > 0 {
                format!(" • P:{}/{}", p.persistence_hits, p.persistence_window)
            } else {
                String::new()
            };
            lines.push(format!(
                "**{}. {} / {}** — `+{:.1}%` | `{:.1} Div/h`{}{} ({})",
                idx + 1,
                p.base_name,
                p.quote_name,
                p.spread_pct,
                p.hourly_volume_div,
                persist_str,
                sig_str,
                p.source
            ));
        }

        // Split into 2 compact blocks of up to 4 rows to stay well below Discord's 1024-char field limit.
        for (chunk_idx, chunk) in lines.chunks(4).enumerate() {
            let name = if chunk_idx == 0 {
                "Top Opportunities (#1–#4)".to_string()
            } else {
                "Top Opportunities (#5–#8)".to_string()
            };
            fields.push(DiscordEmbedField {
                name,
                value: chunk.join("\n"),
                inline: false,
            });
        }
    }

    let health_summary = if sources.is_empty() {
        "No sources queried yet".to_string()
    } else {
        sources
            .iter()
            .map(|s| format!("{}: **{}** ({})", s.name, s.status, s.pair_count))
            .collect::<Vec<_>>()
            .join(" • ")
    };

    fields.push(DiscordEmbedField {
        name: "Source Health".to_string(),
        value: health_summary,
        inline: false,
    });

    let footer = format!("Hideout Warrior v1.0.0 • {}", league);

    let embed_fields_json: Vec<Value> = fields
        .iter()
        .map(|f| {
            json!({
                "name": f.name,
                "value": f.value,
                "inline": f.inline
            })
        })
        .collect();

    let embed_json = json!({
        "embeds": [
            {
                "title": title,
                "description": description,
                "color": EMBED_GOLD_COLOR,
                "fields": embed_fields_json,
                "footer": { "text": footer },
                "timestamp": now_iso
            }
        ]
    });

    DiscordEmbedPreview {
        title,
        description,
        color: EMBED_GOLD_COLOR,
        fields,
        footer,
        timestamp_iso: now_iso,
        embed_json,
    }
}

/// Publishes or edits in-place the simplified Board-Only Discord Embed using either
/// `"webhook"` or `"bot"` mode with decrypted secrets from `SecretStore`.
pub async fn publish_board(
    cfg: &AppConfig,
    secrets: &SecretStore,
    pairs: &[MarketPair],
    sources: &[SourceHealth],
    force: bool,
) -> Result<DiscordPublishResult, String> {
    let now_ms = Utc::now().timestamp_millis();
    let mode = cfg.discord_mode.trim().to_lowercase();

    if mode == "off" || mode.is_empty() {
        return Ok(DiscordPublishResult {
            posted: false,
            skipped_reason: Some("Discord board mode is turned off.".to_string()),
            mode: "off".to_string(),
            message_id: None,
            edited_in_place: false,
            timestamp_ms: now_ms,
        });
    }

    if !force {
        let local_hour = Local::now().hour() as u8;
        if is_in_quiet_hours(
            local_hour,
            cfg.discord_quiet_start_hour,
            cfg.discord_quiet_end_hour,
        ) {
            return Ok(DiscordPublishResult {
                posted: false,
                skipped_reason: Some(format!(
                    "Suppressed during configured quiet hours (local hour {:02}:00).",
                    local_hour
                )),
                mode,
                message_id: non_empty(&cfg.discord_message_id),
                edited_in_place: false,
                timestamp_ms: now_ms,
            });
        }
    }

    let preview = build_board_embed(&cfg.league, pairs, sources);
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let existing_msg_id = non_empty(&cfg.discord_message_id);

    match mode.as_str() {
        "webhook" => {
            let webhook_url = secrets
                .discord_webhook_url()
                .ok_or_else(|| "Discord webhook URL is not configured in SecretStore.".to_string())?;
            publish_via_webhook(
                &client,
                webhook_url,
                existing_msg_id.as_deref(),
                &preview.embed_json,
                now_ms,
            )
            .await
        }
        "bot" => {
            let bot_token = secrets
                .discord_token()
                .ok_or_else(|| "Discord bot token is not configured in SecretStore.".to_string())?;
            let channel_id = cfg.discord_channel_id.trim();
            if channel_id.is_empty() {
                return Err("Discord channel ID is required in Bot mode.".to_string());
            }
            publish_via_bot(
                &client,
                bot_token,
                channel_id,
                existing_msg_id.as_deref(),
                &preview.embed_json,
                now_ms,
            )
            .await
        }
        other => Err(format!(
            "Unsupported discord_mode '{}'. Expected 'off', 'webhook', or 'bot'.",
            other
        )),
    }
}

async fn publish_via_webhook(
    client: &Client,
    webhook_url: &str,
    existing_msg_id: Option<&str>,
    payload: &Value,
    now_ms: i64,
) -> Result<DiscordPublishResult, String> {
    let base = strip_query_and_slash(webhook_url);
    if !base.starts_with("https://") {
        return Err("Discord webhook URL must use HTTPS.".to_string());
    }

    if let Some(msg_id) = existing_msg_id {
        let patch_url = format!("{}/messages/{}", base, msg_id);
        let resp = client
            .patch(&patch_url)
            .json(payload)
            .send()
            .await
            .map_err(|e| format!("Discord webhook PATCH failed: {}", e))?;

        if resp.status().is_success() {
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let id = body
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| Some(msg_id.to_string()));
            return Ok(DiscordPublishResult {
                posted: true,
                skipped_reason: None,
                mode: "webhook".to_string(),
                message_id: id,
                edited_in_place: true,
                timestamp_ms: now_ms,
            });
        }
        if resp.status().as_u16() != 404 {
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Discord webhook PATCH HTTP {}: {}", status, text));
        }
        // Message was deleted -> fall through to POST a fresh message.
    }

    let post_url = webhook_post_url(webhook_url);
    let resp = client
        .post(&post_url)
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("Discord webhook POST failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Discord webhook POST HTTP {}: {}", status, text));
    }

    let body: Value = resp.json().await.unwrap_or(Value::Null);
    let message_id = body
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(DiscordPublishResult {
        posted: true,
        skipped_reason: None,
        mode: "webhook".to_string(),
        message_id,
        edited_in_place: false,
        timestamp_ms: now_ms,
    })
}

async fn publish_via_bot(
    client: &Client,
    bot_token: &str,
    channel_id: &str,
    existing_msg_id: Option<&str>,
    payload: &Value,
    now_ms: i64,
) -> Result<DiscordPublishResult, String> {
    let auth_header = if bot_token.starts_with("Bot ") {
        bot_token.to_string()
    } else {
        format!("Bot {}", bot_token)
    };

    if let Some(msg_id) = existing_msg_id {
        let patch_url = format!(
            "{}/channels/{}/messages/{}",
            DISCORD_API_BASE, channel_id, msg_id
        );
        let resp = client
            .patch(&patch_url)
            .header("Authorization", &auth_header)
            .json(payload)
            .send()
            .await
            .map_err(|e| format!("Discord bot PATCH failed: {}", e))?;

        if resp.status().is_success() {
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let id = body
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| Some(msg_id.to_string()));
            return Ok(DiscordPublishResult {
                posted: true,
                skipped_reason: None,
                mode: "bot".to_string(),
                message_id: id,
                edited_in_place: true,
                timestamp_ms: now_ms,
            });
        }
        if resp.status().as_u16() != 404 {
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Discord bot PATCH HTTP {}: {}", status, text));
        }
    }

    let post_url = format!("{}/channels/{}/messages", DISCORD_API_BASE, channel_id);
    let resp = client
        .post(&post_url)
        .header("Authorization", &auth_header)
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("Discord bot POST failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Discord bot POST HTTP {}: {}", status, text));
    }

    let body: Value = resp.json().await.unwrap_or(Value::Null);
    let message_id = body
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(DiscordPublishResult {
        posted: true,
        skipped_reason: None,
        mode: "bot".to_string(),
        message_id,
        edited_in_place: false,
        timestamp_ms: now_ms,
    })
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn strip_query_and_slash(url: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    without_query.trim_end_matches('/').to_string()
}

pub fn webhook_post_url(webhook_url: &str) -> String {
    let trimmed = webhook_url.trim();
    if trimmed.contains("wait=true") {
        trimmed.to_string()
    } else if trimmed.contains('?') {
        format!("{}&wait=true", trimmed)
    } else {
        format!("{}?wait=true", trimmed.trim_end_matches('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pair(idx: usize) -> MarketPair {
        MarketPair {
            id: format!("asset{}:exalted", idx),
            base_asset: format!("asset{}", idx),
            quote_asset: "exalted".to_string(),
            base_name: format!("Orb #{}", idx),
            quote_name: "Exalted Orb".to_string(),
            base_icon_url: None,
            quote_icon_url: None,
            vwap_rate: 10.0 + idx as f64,
            low_rate: 9.5 + idx as f64,
            high_rate: 10.8 + idx as f64,
            hourly_volume_div: 25.0,
            spread_pct: 8.5,
            source: "GGG_1H".to_string(),
            persistence_hits: 4,
            persistence_window: 5,
            winrate_pct: 80.0,
            signals: vec!["PERSIST".to_string()],
        }
    }

    #[test]
    fn test_quiet_hours_logic() {
        assert!(!is_in_quiet_hours(12, None, None));
        // Same-day 02:00..06:00
        assert!(is_in_quiet_hours(2, Some(2), Some(6)));
        assert!(is_in_quiet_hours(5, Some(2), Some(6)));
        assert!(!is_in_quiet_hours(6, Some(2), Some(6)));
        assert!(!is_in_quiet_hours(1, Some(2), Some(6)));
        // Overnight 23:00..07:00
        assert!(is_in_quiet_hours(23, Some(23), Some(7)));
        assert!(is_in_quiet_hours(0, Some(23), Some(7)));
        assert!(is_in_quiet_hours(6, Some(23), Some(7)));
        assert!(!is_in_quiet_hours(7, Some(23), Some(7)));
        assert!(!is_in_quiet_hours(18, Some(23), Some(7)));
    }

    #[test]
    fn test_build_board_embed_top_8_limit() {
        let pairs: Vec<MarketPair> = (1..=12).map(sample_pair).collect();
        let sources = vec![SourceHealth {
            name: "GGG Official API".to_string(),
            status: "LIVE".to_string(),
            last_updated_ms: 1_700_000_000_000,
            pair_count: 120,
            error: None,
        }];
        let preview = build_board_embed("Standard", &pairs, &sources);
        assert_eq!(preview.title, "Hideout Warrior v1.0 • Top Flip Board");
        assert_eq!(preview.fields.len(), 3); // #1-#4, #5-#8, Source Health
        assert!(preview.fields[1].value.contains("Orb #8"));
        assert!(!preview.fields[1].value.contains("Orb #9"));
        assert!(preview.fields[2].value.contains("GGG Official API: **LIVE**"));
    }

    #[test]
    fn test_webhook_post_url_wait_param() {
        assert_eq!(
            webhook_post_url("https://discord.com/api/webhooks/1/abc/"),
            "https://discord.com/api/webhooks/1/abc?wait=true"
        );
        assert_eq!(
            webhook_post_url("https://discord.com/api/webhooks/1/abc?thread_id=9"),
            "https://discord.com/api/webhooks/1/abc?thread_id=9&wait=true"
        );
    }
}
