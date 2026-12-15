use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use chrono::{Local, Timelike, Utc};
use image::imageops::FilterType;
use image::{ImageFormat, Rgba, RgbaImage};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::market::{MarketPair, SourceHealth};
use crate::secrets::SecretStore;
use crate::storage::AppConfig;

pub const DISCORD_API_BASE: &str = "https://discord.com/api/v10";
pub const EMBED_GOLD_COLOR: u32 = 0xD4AF37;

const BG_OBSIDIAN: Rgba<u8> = Rgba([10, 11, 15, 255]);
const PANEL_DARK: Rgba<u8> = Rgba([17, 19, 26, 255]);
const ROW_DARK: Rgba<u8> = Rgba([12, 14, 20, 255]);
const ROW_ALT: Rgba<u8> = Rgba([18, 21, 29, 255]);
const HEADER_BG: Rgba<u8> = Rgba([24, 26, 34, 255]);
const GOLD_BRIGHT: Rgba<u8> = Rgba([245, 216, 140, 255]);
const GOLD_MID: Rgba<u8> = Rgba([224, 184, 92, 255]);
const GOLD_BORDER: Rgba<u8> = Rgba([92, 74, 36, 255]);
const CARD_OUTLINE: Rgba<u8> = Rgba([38, 42, 54, 255]);
const TEXT_PRIMARY: Rgba<u8> = Rgba([236, 238, 244, 255]);
const TEXT_MUTED: Rgba<u8> = Rgba([156, 165, 181, 255]);
const PROFIT_GREEN: Rgba<u8> = Rgba([52, 211, 153, 255]);
const WARN_AMBER: Rgba<u8> = Rgba([251, 191, 36, 255]);
const DANGER_RED: Rgba<u8> = Rgba([248, 113, 113, 255]);
const SPIKE_CYAN: Rgba<u8> = Rgba([56, 189, 248, 255]);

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

/// Compact text embed builder (kept for fallback & unit test compatibility).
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

struct FontPair {
    regular: Option<FontVec>,
    bold: Option<FontVec>,
}

fn load_system_fonts() -> FontPair {
    let reg_paths = [
        "C:/Windows/Fonts/segoeui.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "C:/Windows/Fonts/consola.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ];
    let bold_paths = [
        "C:/Windows/Fonts/segoeuib.ttf",
        "C:/Windows/Fonts/arialbd.ttf",
        "C:/Windows/Fonts/consolab.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    ];

    let regular = reg_paths
        .iter()
        .find_map(|p| std::fs::read(p).ok().and_then(|b| FontVec::try_from_vec(b).ok()));
    let bold = bold_paths
        .iter()
        .find_map(|p| std::fs::read(p).ok().and_then(|b| FontVec::try_from_vec(b).ok()));

    FontPair { regular, bold }
}

fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, src: Rgba<u8>) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let a = src.0[3] as f32 / 255.0;
    if a <= 0.0 {
        return;
    }
    let dst = img.get_pixel_mut(x as u32, y as u32);
    if a >= 0.999 {
        *dst = src;
        return;
    }
    let inv = 1.0 - a;
    dst.0[0] = (src.0[0] as f32 * a + dst.0[0] as f32 * inv).round() as u8;
    dst.0[1] = (src.0[1] as f32 * a + dst.0[1] as f32 * inv).round() as u8;
    dst.0[2] = (src.0[2] as f32 * a + dst.0[2] as f32 * inv).round() as u8;
    dst.0[3] = 255;
}

fn fill_rect(img: &mut RgbaImage, x1: i32, y1: i32, x2: i32, y2: i32, color: Rgba<u8>) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let sx = x1.max(0);
    let sy = y1.max(0);
    let ex = x2.min(w);
    let ey = y2.min(h);
    for y in sy..ey {
        for x in sx..ex {
            blend_pixel(img, x, y, color);
        }
    }
}

fn draw_panel(
    img: &mut RgbaImage,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    fill: Rgba<u8>,
    border: Rgba<u8>,
) {
    fill_rect(img, x1, y1, x2, y2, fill);
    // 2px border
    fill_rect(img, x1, y1, x2, y1 + 2, border);
    fill_rect(img, x1, y2 - 2, x2, y2, border);
    fill_rect(img, x1, y1, x1 + 2, y2, border);
    fill_rect(img, x2 - 2, y1, x2, y2, border);
}

fn draw_text(
    img: &mut RgbaImage,
    fonts: &FontPair,
    text: &str,
    x: i32,
    y: i32,
    size: f32,
    bold: bool,
    color: Rgba<u8>,
) {
    let font_opt = if bold {
        fonts.bold.as_ref().or(fonts.regular.as_ref())
    } else {
        fonts.regular.as_ref().or(fonts.bold.as_ref())
    };
    let Some(font) = font_opt else {
        // Minimal 5x7 fallback block glyphs when no system TTF is installed
        let mut cx = x;
        for _ in text.chars() {
            fill_rect(img, cx, y + 4, cx + 5, y + 12, color);
            cx += 7;
        }
        return;
    };

    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let mut caret_x = x as f32;
    let baseline_y = y as f32 + scaled.ascent();
    let mut prev_glyph = None;

    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(prev) = prev_glyph {
            caret_x += scaled.kern(prev, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let alpha = (cov * color.0[3] as f32).round() as u8;
                if alpha > 0 {
                    blend_pixel(
                        img,
                        bounds.min.x as i32 + gx as i32,
                        bounds.min.y as i32 + gy as i32,
                        Rgba([color.0[0], color.0[1], color.0[2], alpha]),
                    );
                }
            });
        }
        caret_x += scaled.h_advance(gid);
        prev_glyph = Some(gid);
    }
}

fn text_width(fonts: &FontPair, text: &str, size: f32, bold: bool) -> i32 {
    let font_opt = if bold {
        fonts.bold.as_ref().or(fonts.regular.as_ref())
    } else {
        fonts.regular.as_ref().or(fonts.bold.as_ref())
    };
    let Some(font) = font_opt else {
        return (text.chars().count() as i32) * 7;
    };
    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let mut w = 0.0_f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(p) = prev {
            w += scaled.kern(p, gid);
        }
        w += scaled.h_advance(gid);
        prev = Some(gid);
    }
    w.ceil() as i32
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn composite_icon(img: &mut RgbaImage, icon: &RgbaImage, dst_x: i32, dst_y: i32) {
    for iy in 0..icon.height() {
        for ix in 0..icon.width() {
            let px = *icon.get_pixel(ix, iy);
            blend_pixel(img, dst_x + ix as i32, dst_y + iy as i32, px);
        }
    }
}

fn safe_icon_filename(key: &str) -> String {
    let slug: String = key
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{}.png", slug.trim_matches('_'))
}

/// Prefetches & caches 24x24 RGBA PoE 2 currency icons for the top board rows.
pub async fn prefetch_board_icons(
    pairs: &[MarketPair],
    icons_cache_dir: &Path,
) -> HashMap<String, RgbaImage> {
    let _ = std::fs::create_dir_all(icons_cache_dir);
    let mut map = HashMap::new();
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .unwrap_or_else(|_| Client::new());

    let mut targets: Vec<(String, String)> = Vec::new();
    for p in pairs.iter().take(16) {
        if let Some(ref url) = p.base_icon_url {
            targets.push((p.base_asset.clone(), url.clone()));
        }
        if let Some(ref url) = p.quote_icon_url {
            targets.push((p.quote_asset.clone(), url.clone()));
        }
    }

    for (asset_id, url) in targets {
        if map.contains_key(&asset_id) {
            continue;
        }
        let cache_path = icons_cache_dir.join(safe_icon_filename(&asset_id));
        if cache_path.exists() {
            if let Ok(dyn_img) = image::open(&cache_path) {
                let resized = dyn_img.resize_exact(24, 24, FilterType::Lanczos3).to_rgba8();
                map.insert(asset_id, resized);
                continue;
            }
        }
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                        let resized = dyn_img.resize_exact(24, 24, FilterType::Lanczos3).to_rgba8();
                        let _ = resized.save(&cache_path);
                        map.insert(asset_id, resized);
                    }
                }
            }
        }
    }

    map
}

fn draw_line(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, color: Rgba<u8>) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut x = x0;
    let mut y = y0;
    loop {
        blend_pixel(img, x, y, color);
        blend_pixel(img, x, y + 1, color);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

fn draw_sparkline(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, points: &[f64], up: bool) {
    fill_rect(img, x, y, x + w, y + h, Rgba([16, 18, 25, 255]));
    if points.len() < 2 {
        draw_line(img, x + 2, y + h / 2, x + w - 2, y + h / 2, TEXT_MUTED);
        return;
    }
    let min_v = points.iter().copied().fold(f64::INFINITY, f64::min);
    let max_v = points.iter().copied().fold(0.0_f64, f64::max);
    let span = (max_v - min_v).max(1e-9);
    let col = if up { PROFIT_GREEN } else { DANGER_RED };
    let n = points.len();
    for i in 0..(n - 1) {
        let px0 = x + 2 + ((i as f64 / (n - 1) as f64) * (w - 4) as f64).round() as i32;
        let py0 = y + h - 3 - (((points[i] - min_v) / span) * (h - 6) as f64).round() as i32;
        let px1 = x + 2 + (((i + 1) as f64 / (n - 1) as f64) * (w - 4) as f64).round() as i32;
        let py1 = y + h - 3 - (((points[i + 1] - min_v) / span) * (h - 6) as f64).round() as i32;
        draw_line(img, px0, py0, px1, py1, col);
    }
}

/// Renders a crisp 1040px Obsidian & Gold PNG capture of a Market Board.
pub fn render_market_board_png(
    board_title: &str,
    subtitle: &str,
    league: &str,
    pairs: &[MarketPair],
    sources: &[SourceHealth],
    div_to_ex: f64,
    icons: &HashMap<String, RgbaImage>,
) -> Result<Vec<u8>, String> {
    let fonts = load_system_fonts();
    let width: u32 = 1040;
    let pad: i32 = 18;
    let inner_w = width as i32 - pad * 2;
    let header_h: i32 = 76;
    let row_h: i32 = 60;
    let table_head_h: i32 = 34;
    let rows_count = pairs.len().min(8).max(1) as i32;
    let table_h = table_head_h + rows_count * row_h + 10;
    let footer_h: i32 = 88;
    let height: u32 = (pad + header_h + 12 + table_h + 12 + footer_h + pad) as u32;

    let mut img = RgbaImage::from_pixel(width, height, BG_OBSIDIAN);

    // Header Panel
    draw_panel(&mut img, pad, pad, width as i32 - pad, pad + header_h, PANEL_DARK, GOLD_BORDER);
    let title_str = format!("{}  •  {}", board_title, league.to_uppercase());
    draw_text(&mut img, &fonts, &title_str, pad + 16, pad + 14, 20.0, true, GOLD_BRIGHT);
    let sub_str = format!("{}  •  1 Div = {:.1} Ex", subtitle, div_to_ex.max(1.0));
    draw_text(&mut img, &fonts, &sub_str, pad + 16, pad + 44, 13.0, false, TEXT_MUTED);

    let updated_str = format!("Updated {}", Utc::now().format("%H:%M UTC"));
    let uw = text_width(&fonts, &updated_str, 13.0, false);
    draw_text(&mut img, &fonts, &updated_str, width as i32 - pad - 16 - uw, pad + 18, 13.0, false, TEXT_MUTED);

    // Table Panel
    let ty = pad + header_h + 12;
    draw_panel(&mut img, pad, ty, width as i32 - pad, ty + table_h, PANEL_DARK, CARD_OUTLINE);
    fill_rect(&mut img, pad + 2, ty + 2, width as i32 - pad - 2, ty + table_head_h, HEADER_BG);

    let cols = [
        ("#", pad + 14),
        ("PAIR / ROUTE & INTEGER PLAN", pad + 44),
        ("TREND", pad + 390),
        ("ROI %", pad + 470),
        ("GOLD EFF", pad + 545),
        ("SAFE CAP", pad + 635),
        ("PERSIST", pad + 725),
        ("WIN", pad + 795),
        ("SIGNALS", pad + 855),
    ];
    for (lbl, cx) in cols {
        draw_text(&mut img, &fonts, lbl, cx, ty + 10, 11.5, true, GOLD_MID);
    }

    if pairs.is_empty() {
        draw_text(
            &mut img,
            &fonts,
            "No pairs cleared the liquidity & spread gates for this source yet.",
            pad + 44,
            ty + table_head_h + 18,
            13.5,
            false,
            TEXT_MUTED,
        );
    } else {
        for (idx, p) in pairs.iter().take(8).enumerate() {
            let ry = ty + table_head_h + (idx as i32) * row_h;
            let row_bg = if idx % 2 == 0 { ROW_DARK } else { ROW_ALT };
            fill_rect(&mut img, pad + 2, ry, width as i32 - pad - 2, ry + row_h, row_bg);

            draw_text(&mut img, &fonts, &format!("{}", idx + 1), pad + 14, ry + 20, 13.0, true, GOLD_MID);

            let mut name_x = pad + 44;
            if let Some(icon) = icons.get(&p.base_asset) {
                composite_icon(&mut img, icon, name_x, ry + 8);
                name_x += 28;
            }
            if let Some(qicon) = icons.get(&p.quote_asset) {
                composite_icon(&mut img, qicon, name_x, ry + 8);
                name_x += 28;
            }
            let route_lbl = if p.path.len() >= 2 {
                p.path.join(" -> ")
            } else {
                format!("{} / {}", p.base_name, p.quote_name)
            };
            draw_text(&mut img, &fonts, &truncate_str(&route_lbl, 40), name_x, ry + 10, 13.0, true, TEXT_PRIMARY);

            let exec_sub = if let Some(ref ep) = p.execution_plan {
                if ep.executable {
                    format!(
                        "Exec: {} {} -> {} {} ({:+} {})",
                        ep.deployed_quote_int,
                        ep.start_currency,
                        ep.gross_return_quote_int,
                        ep.start_currency,
                        ep.net_profit_quote_int,
                        ep.start_currency
                    )
                } else {
                    format!("Min bundle: {} {}", ep.steps.first().map(|s| s.have_qty).unwrap_or(1), ep.start_currency)
                }
            } else {
                format!("Vol: {:.1} Div/h · Fill ~{:.0}m", p.hourly_volume_div, p.est_fill_time_min.max(1.0))
            };
            draw_text(&mut img, &fonts, &truncate_str(&exec_sub, 48), name_x, ry + 34, 11.0, false, TEXT_MUTED);

            draw_sparkline(&mut img, pad + 390, ry + 18, 64, 22, &p.price_history, p.slope_24h_pct >= 0.0);

            let roi_str = format!("+{:.1}%", p.spread_pct);
            draw_text(&mut img, &fonts, &roi_str, pad + 470, ry + 20, 13.0, true, PROFIT_GREEN);

            let gold_str = format!("{:+.1} ex", p.profit_per_10k_gold);
            draw_text(&mut img, &fonts, &gold_str, pad + 545, ry + 20, 13.0, false, GOLD_BRIGHT);

            let cap_val = if p.safe_cap_div > 0.0 { p.safe_cap_div } else { p.hourly_volume_div * 0.10 };
            let cap_str = format!("{:.1} Div", cap_val);
            draw_text(&mut img, &fonts, &cap_str, pad + 635, ry + 20, 13.0, false, TEXT_PRIMARY);

            let pers_str = format!("{}/{}h", p.persistence_hits, p.persistence_window.max(1));
            draw_text(&mut img, &fonts, &pers_str, pad + 725, ry + 20, 13.0, false, TEXT_MUTED);

            let win_col = if p.winrate_pct >= 70.0 {
                PROFIT_GREEN
            } else if p.winrate_pct >= 45.0 {
                WARN_AMBER
            } else {
                DANGER_RED
            };
            let win_str = format!("{:.0}%", p.winrate_pct);
            draw_text(&mut img, &fonts, &win_str, pad + 795, ry + 20, 13.0, true, win_col);

            let mut sx = pad + 855;
            let mut badges: Vec<String> = p.signals.iter().take(2).cloned().collect();
            if p.is_high_risk && badges.len() < 2 {
                badges.push("RISK".to_string());
            }
            for sig in badges {
                let (bg, fg) = match sig.as_str() {
                    "SURGE" => (Rgba([22, 65, 42, 255]), PROFIT_GREEN),
                    "SPIKE" => (Rgba([16, 56, 78, 255]), SPIKE_CYAN),
                    "DRYING" => (Rgba([74, 52, 16, 255]), WARN_AMBER),
                    "DUMP" | "RISK" => (Rgba([78, 26, 26, 255]), DANGER_RED),
                    _ => (Rgba([56, 44, 22, 255]), GOLD_BRIGHT),
                };
                let sw = text_width(&fonts, &sig, 10.5, true) + 12;
                if sx + sw < width as i32 - pad - 6 {
                    fill_rect(&mut img, sx, ry + 18, sx + sw, ry + 38, bg);
                    draw_text(&mut img, &fonts, &sig, sx + 6, ry + 22, 10.5, true, fg);
                    sx += sw + 6;
                }
            }
        }
    }

    // Footer Panel
    let fy = ty + table_h + 12;
    draw_panel(&mut img, pad, fy, pad + inner_w, fy + footer_h, HEADER_BG, GOLD_BORDER);

    let mut surges: Vec<&MarketPair> = pairs.iter().filter(|p| p.vol_ratio >= 1.3 || p.signals.iter().any(|s| s == "SURGE")).collect();
    surges.sort_by(|a, b| b.hourly_volume_div.partial_cmp(&a.hourly_volume_div).unwrap_or(std::cmp::Ordering::Equal));
    let surge_txt = if surges.is_empty() {
        "None".to_string()
    } else {
        surges.iter().take(3).map(|p| format!("{} ({:.1}x)", p.base_name, p.vol_ratio.max(1.0))).collect::<Vec<_>>().join(", ")
    };

    let dumps: Vec<&MarketPair> = pairs.iter().filter(|p| p.slope_24h_pct <= -5.0 || p.signals.iter().any(|s| s == "DUMP")).collect();
    let dump_txt = if dumps.is_empty() {
        "None".to_string()
    } else {
        dumps.iter().take(3).map(|p| format!("{} ({:+.1}%)", p.base_name, p.slope_24h_pct)).collect::<Vec<_>>().join(", ")
    };

    draw_text(
        &mut img,
        &fonts,
        &truncate_str(&format!("Volume Surges: {}", surge_txt), 105),
        pad + 14,
        fy + 14,
        12.0,
        false,
        PROFIT_GREEN,
    );
    draw_text(
        &mut img,
        &fonts,
        &truncate_str(&format!("Dumping Watch (>5%): {}", dump_txt), 105),
        pad + 14,
        fy + 36,
        12.0,
        false,
        DANGER_RED,
    );

    let feeds_txt = if sources.is_empty() {
        "Feeds: Pending".to_string()
    } else {
        sources
            .iter()
            .map(|s| format!("{}: {} ({})", s.name, s.status, s.pair_count))
            .collect::<Vec<_>>()
            .join("  •  ")
    };
    draw_text(&mut img, &fonts, &feeds_txt, pad + 14, fy + 60, 11.5, false, TEXT_MUTED);

    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {}", e))?;
    Ok(out)
}

pub fn build_discord_multipart_body(
    boundary: &str,
    payload_json: &Value,
    files: &[(&str, &[u8])],
) -> Vec<u8> {
    let mut body = Vec::new();
    let json_str = serde_json::to_string(payload_json).unwrap_or_else(|_| "{}".to_string());
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{}\r\n",
            boundary, json_str
        )
        .as_bytes(),
    );
    for (idx, (filename, bytes)) in files.iter().enumerate() {
        body.extend_from_slice(
            format!(
                "--{}\r\nContent-Disposition: form-data; name=\"files[{}]\"; filename=\"{}\"\r\nContent-Type: image/png\r\n\r\n",
                boundary, idx, filename
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
    body
}

fn build_dual_board_payload(league: &str, has_scout: bool) -> Value {
    let mut embeds = vec![json!({
        "title": format!("Hideout Warrior • GGG Official ({})", league),
        "color": EMBED_GOLD_COLOR,
        "image": { "url": "attachment://ggg_board.png" }
    })];
    let mut attachments = vec![json!({ "id": 0, "filename": "ggg_board.png" })];
    if has_scout {
        embeds.push(json!({
            "title": format!("Hideout Warrior • Poe2Scout Pulse ({})", league),
            "color": EMBED_GOLD_COLOR,
            "image": { "url": "attachment://scout_board.png" }
        }));
        attachments.push(json!({ "id": 1, "filename": "scout_board.png" }));
    }
    json!({
        "embeds": embeds,
        "attachments": attachments
    })
}

/// Publishes or edits in-place the Discord Market Board PNG captures using `"webhook"` or `"bot"` mode.
pub async fn publish_board(
    cfg: &AppConfig,
    secrets: &SecretStore,
    pairs: &[MarketPair],
    sources: &[SourceHealth],
    div_to_ex: f64,
    icons_cache_dir: &Path,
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

    let ggg_pairs: Vec<MarketPair> = pairs
        .iter()
        .filter(|p| p.source.to_uppercase().contains("GGG"))
        .cloned()
        .collect();
    let scout_pairs: Vec<MarketPair> = pairs
        .iter()
        .filter(|p| p.source.to_uppercase().contains("SCOUT"))
        .cloned()
        .collect();

    let icons = prefetch_board_icons(pairs, icons_cache_dir).await;
    let ggg_png = render_market_board_png(
        "GGG OFFICIAL  •  LIMIT & VWAP",
        "Hourly Exchange Digest",
        &cfg.league,
        &ggg_pairs,
        sources,
        div_to_ex,
        &icons,
    )?;

    let mut files: Vec<(&str, Vec<u8>)> = vec![("ggg_board.png", ggg_png)];
    let has_scout = !scout_pairs.is_empty();
    if has_scout {
        let scout_png = render_market_board_png(
            "POE2SCOUT  •  INTRA-HOUR PULSE",
            "Live SnapshotPairs",
            &cfg.league,
            &scout_pairs,
            sources,
            div_to_ex,
            &icons,
        )?;
        files.push(("scout_board.png", scout_png));
    }

    let payload = build_dual_board_payload(&cfg.league, has_scout);
    let boundary = format!("----HideoutWarriorBoundary{}", now_ms);
    let file_refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    let body = build_discord_multipart_body(&boundary, &payload, &file_refs);
    let content_type = format!("multipart/form-data; boundary={}", boundary);

    let client = Client::builder()
        .timeout(Duration::from_secs(15))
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
                &content_type,
                &body,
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
                &content_type,
                &body,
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
    content_type: &str,
    body: &[u8],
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
            .header("Content-Type", content_type)
            .body(body.to_vec())
            .send()
            .await
            .map_err(|e| format!("Discord webhook PATCH failed: {}", e))?;

        if resp.status().is_success() {
            let resp_json: Value = resp.json().await.unwrap_or(Value::Null);
            let id = resp_json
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
    }

    let post_url = webhook_post_url(webhook_url);
    let resp = client
        .post(&post_url)
        .header("Content-Type", content_type)
        .body(body.to_vec())
        .send()
        .await
        .map_err(|e| format!("Discord webhook POST failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Discord webhook POST HTTP {}: {}", status, text));
    }

    let resp_json: Value = resp.json().await.unwrap_or(Value::Null);
    let message_id = resp_json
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
    content_type: &str,
    body: &[u8],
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
            .header("Content-Type", content_type)
            .body(body.to_vec())
            .send()
            .await
            .map_err(|e| format!("Discord bot PATCH failed: {}", e))?;

        if resp.status().is_success() {
            let resp_json: Value = resp.json().await.unwrap_or(Value::Null);
            let id = resp_json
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
        .header("Content-Type", content_type)
        .body(body.to_vec())
        .send()
        .await
        .map_err(|e| format!("Discord bot POST failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Discord bot POST HTTP {}: {}", status, text));
    }

    let resp_json: Value = resp.json().await.unwrap_or(Value::Null);
    let message_id = resp_json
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
            profit_per_10k_gold: 12.5,
            safe_cap_div: 2.5,
            bait_wall: false,
            drift_pct: None,
            signals: vec!["PERSIST".to_string()],
            kind: "spread".to_string(),
            path: vec!["Exalted Orb".to_string(), format!("Orb #{}", idx), "Exalted Orb".to_string()],
            legs: Vec::new(),
            slope_24h_pct: 4.2,
            vol_ratio: 1.4,
            price_history: vec![9.5, 9.8, 10.1, 10.4, 10.6],
            est_fill_time_min: 12.0,
            capital_turnover_pct: 10.0,
            risk_score: 15.0,
            is_high_risk: false,
            risk_flags: Vec::new(),
            is_stagnant: false,
            execution_plan: None,
        }
    }

    #[test]
    fn test_quiet_hours_logic() {
        assert!(!is_in_quiet_hours(12, None, None));
        assert!(is_in_quiet_hours(2, Some(2), Some(6)));
        assert!(!is_in_quiet_hours(6, Some(2), Some(6)));
        assert!(is_in_quiet_hours(23, Some(23), Some(7)));
        assert!(is_in_quiet_hours(3, Some(23), Some(7)));
        assert!(!is_in_quiet_hours(12, Some(23), Some(7)));
    }

    #[test]
    fn test_build_board_embed_top_8_limit() {
        let pairs: Vec<MarketPair> = (0..12).map(sample_pair).collect();
        let sources = vec![SourceHealth {
            name: "GGG Official API".to_string(),
            status: "LIVE".to_string(),
            last_updated_ms: 1_700_000_000_000,
            pair_count: 12,
            error: None,
        }];
        let preview = build_board_embed("Standard", &pairs, &sources);
        assert!(preview.description.contains("Top 8"));
        assert_eq!(preview.fields.len(), 3);
        assert!(preview.fields[0].value.contains("Orb #0"));
        assert!(preview.fields[1].value.contains("Orb #7"));
        assert!(!preview.fields[1].value.contains("Orb #8"));
    }

    #[test]
    fn test_webhook_post_url_wait_param() {
        assert_eq!(
            webhook_post_url("https://discord.com/api/webhooks/1/abc"),
            "https://discord.com/api/webhooks/1/abc?wait=true"
        );
        assert_eq!(
            webhook_post_url("https://discord.com/api/webhooks/1/abc?thread_id=9"),
            "https://discord.com/api/webhooks/1/abc?thread_id=9&wait=true"
        );
        assert_eq!(
            webhook_post_url("https://discord.com/api/webhooks/1/abc?wait=true"),
            "https://discord.com/api/webhooks/1/abc?wait=true"
        );
    }

    #[test]
    fn test_render_market_board_png_produces_valid_png() {
        let pairs: Vec<MarketPair> = (0..8).map(sample_pair).collect();
        let sources = vec![SourceHealth {
            name: "GGG Official API".to_string(),
            status: "LIVE".to_string(),
            last_updated_ms: 1_700_000_000_000,
            pair_count: 8,
            error: None,
        }];
        let png = render_market_board_png(
            "GGG OFFICIAL  •  LIMIT & VWAP",
            "Hourly Exchange Digest",
            "Conquerors of Wraeclast",
            &pairs,
            &sources,
            150.0,
            &HashMap::new(),
        )
        .expect("PNG render should succeed");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::load_from_memory(&png).expect("PNG should decode");
        assert_eq!(decoded.width(), 1040);
        assert!(decoded.height() >= 400);
    }

    #[test]
    fn test_discord_multipart_body_contains_both_boards() {
        let payload = build_dual_board_payload("Standard", true);
        let body = build_discord_multipart_body(
            "TESTBOUNDARY",
            &payload,
            &[("ggg_board.png", b"PNG1"), ("scout_board.png", b"PNG2")],
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--TESTBOUNDARY"));
        assert!(text.contains("name=\"payload_json\""));
        assert!(text.contains("attachment://ggg_board.png"));
        assert!(text.contains("attachment://scout_board.png"));
        assert!(text.contains("name=\"files[0]\"; filename=\"ggg_board.png\""));
        assert!(text.contains("name=\"files[1]\"; filename=\"scout_board.png\""));
    }
}
