use crate::capture::{mask_poe_digits, mask_white_stack_digits, ScreenRect};
use crate::icon_hash::{
    compute_phash_16x16, format_phash_hex, is_desaturated_icon, IconHashRegistry,
};
use crate::ocr_onnx::{clean_currency_label, DetectedBox, OcrEngine};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// PoE 2 Currency Exchange panel aspect ratio (width / height) measured from real captures:
/// CE1 = 1048/1137 (0.922), CE2 = 1040/1154 (0.901) -> nominal 0.912.
const PANEL_ASPECT_W_OVER_H: f32 = 0.912;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SlotStatus {
    Empty,
    Listed,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservedSlot {
    pub slot_index: usize,
    pub status: SlotStatus,
    pub want_asset: Option<String>,
    pub have_asset: Option<String>,
    pub want_icon_hash: Option<String>,
    pub have_icon_hash: Option<String>,
    pub buying_desaturated: bool,
    pub selling_desaturated: bool,
    pub want_total: Option<u64>,
    pub have_total: Option<u64>,
    pub received_qty: Option<u64>,
    pub leftover_qty: Option<u64>,
    pub raw_ocr: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedExchangeFrame {
    pub anchor: ScreenRect,
    pub alt_tooltip_active: bool,
    pub top_want_name: Option<String>,
    pub top_have_name: Option<String>,
    pub active_slot_count: usize,
    pub slots: Vec<ObservedSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletSeedCandidate {
    pub asset_id: String,
    pub display_name: String,
    pub detected_qty: u64,
    pub confidence: f32,
}

fn has_top_right_close_button(img: &RgbImage) -> bool {
    let w = img.width();
    let h = img.height();
    if w < 100 || h < 80 {
        return false;
    }
    let x1 = ((w as f32) * 0.92).floor() as u32;
    let y2 = (((w as f32) * 0.08).ceil() as u32).min(h);
    let mut red_count = 0usize;
    for y in 0..y2 {
        for x in x1..w {
            let [r, g, b] = img.get_pixel(x, y).0;
            if r > 105 && (r as u16) > (g as u16) * 2 && r > b.saturating_add(60) {
                red_count += 1;
            }
        }
    }
    red_count >= 20
}

/// Computes the height-scaled (`H`) anchor rectangle of the PoE 2 Currency Exchange panel.
///
/// Handles all three real input shapes cleanly:
/// 1. Full cropped Currency Exchange panel (`CE1..CE5`, aspect ~0.85..1.15) -> `(0, 0, w, h)`
/// 2. Top-cropped Exchange panel with Alt tooltip (`ratio.png`, top-right close `X` present)
///    -> `(0, 0, w, round(w / 0.912))` so `H`-scaled ratios align identically!
/// 3. Full-screen PoE 2 game capture (`1920x1080`, `2560x1440`, `3440x1440`, `3840x2160`)
///    -> locates panel via `H`-scaled height (`0.835 * screen_h`) & width (`0.912 * panel_h`),
///    refining horizontal anchor if the red close `X` button is visible.
pub fn anchor_from_image(img: &RgbImage) -> ScreenRect {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w <= 0 || h <= 0 {
        return ScreenRect::new(0, 0, 0, 0);
    }

    let aspect = (w as f32) / (h as f32);
    if aspect <= 1.15 {
        return ScreenRect::new(0, 0, w, h);
    }

    // Cropped top portion of Currency Exchange (e.g. ratio.png 1297x870)
    if has_top_right_close_button(img) {
        let virtual_h = ((w as f32) / PANEL_ASPECT_W_OVER_H).round() as i32;
        return ScreenRect::new(0, 0, w, virtual_h.max(h));
    }

    // Full-screen PoE 2 client capture: H-scaled Currency Exchange geometry
    let panel_h = ((h as f32) * 0.835).round() as i32;
    let panel_w = ((panel_h as f32) * PANEL_ASPECT_W_OVER_H).round() as i32;
    let panel_y = ((h as f32) * 0.065).round() as i32;

    // Try to refine panel_x by searching for the bright red close (X) circle along top bar band
    let band_y1 = (panel_y.max(0)) as u32;
    let band_y2 = ((panel_y + (panel_h as f32 * 0.065) as i32).min(h)) as u32;
    let mut best_col_x: Option<i32> = None;
    let mut best_red_score = 0usize;

    if band_y2 > band_y1 {
        let step = 4u32;
        let mut x = (panel_w.max(0) as u32).min(img.width());
        while x < img.width().saturating_sub(8) {
            let mut hits = 0usize;
            for yy in (band_y1..band_y2).step_by(2) {
                for dx in 0..8u32 {
                    let [r, g, b] = img.get_pixel(x + dx, yy).0;
                    if r > 120 && (r as u16) > (g as u16) * 2 && r > b.saturating_add(65) {
                        hits += 1;
                    }
                }
            }
            if hits >= 16 && hits > best_red_score {
                best_red_score = hits;
                best_col_x = Some(x as i32);
            }
            x += step;
        }
    }

    let panel_x = if let Some(red_x) = best_col_x {
        // Close button center sits at ~0.967 * panel_w from panel left edge
        (red_x - ((panel_w as f32) * 0.965).round() as i32).clamp(0, (w - panel_w).max(0))
    } else {
        ((w - panel_w) / 2).max(0)
    };

    ScreenRect::new(panel_x, panel_y, panel_w.min(w), panel_h.min(h))
}

/// Returns the bounding rectangle for one of the 10 Exchange slots (`slot_index` in `0..10`,
/// laid out as a 2-column x 5-row grid: 0=row0-col0, 1=row0-col1, ..., 9=row4-col1).
pub fn slot_cell_rect(anchor: ScreenRect, slot_index: usize) -> ScreenRect {
    let idx = slot_index.min(9);
    let row = (idx / 2) as f32;
    let col = (idx % 2) as f32;

    let w = anchor.w as f32;
    let h = anchor.h as f32;

    let cx = anchor.x + ((0.0346 + col * 0.4664) * w).round() as i32;
    let cy = anchor.y + ((0.3065 + row * 0.1326) * h).round() as i32;
    let cw = (0.4220 * w).round() as i32;
    let ch = (0.1170 * h).round() as i32;
    ScreenRect::new(cx, cy, cw, ch)
}

/// Inner Buying (left) currency icon square, inset clear of the gold/silver frame border.
pub fn slot_buying_icon_rect(cell: ScreenRect) -> ScreenRect {
    let w = cell.w as f32;
    let h = cell.h as f32;
    ScreenRect::new(
        cell.x + (0.036 * w).round() as i32,
        cell.y + (0.252 * h).round() as i32,
        (0.146 * w).round() as i32,
        (0.490 * h).round() as i32,
    )
}

/// Inner Selling (right) currency icon square, inset clear of the gold/silver frame border.
pub fn slot_selling_icon_rect(cell: ScreenRect) -> ScreenRect {
    let w = cell.w as f32;
    let h = cell.h as f32;
    ScreenRect::new(
        cell.x + (0.813 * w).round() as i32,
        cell.y + (0.252 * h).round() as i32,
        (0.146 * w).round() as i32,
        (0.490 * h).round() as i32,
    )
}

/// Top-left stack-count digit box overlaid on the Buying (left) icon.
pub fn slot_buying_qty_rect(cell: ScreenRect) -> ScreenRect {
    let w = cell.w as f32;
    let h = cell.h as f32;
    ScreenRect::new(
        cell.x + (0.024 * w).round() as i32,
        cell.y + (0.222 * h).round() as i32,
        (0.132 * w).round() as i32,
        (0.240 * h).round() as i32,
    )
}

/// Top-left stack-count digit box overlaid on the Selling (right) icon.
pub fn slot_selling_qty_rect(cell: ScreenRect) -> ScreenRect {
    let w = cell.w as f32;
    let h = cell.h as f32;
    ScreenRect::new(
        cell.x + (0.800 * w).round() as i32,
        cell.y + (0.222 * h).round() as i32,
        (0.132 * w).round() as i32,
        (0.240 * h).round() as i32,
    )
}

/// Center trade summary region containing `want_total ⇄ have_total` and ratio lines.
pub fn slot_center_rect(cell: ScreenRect) -> ScreenRect {
    let w = cell.w as f32;
    let h = cell.h as f32;
    ScreenRect::new(
        cell.x + (0.205 * w).round() as i32,
        cell.y + (0.215 * h).round() as i32,
        (0.585 * w).round() as i32,
        (0.585 * h).round() as i32,
    )
}

/// Bottom footer bar showing `ORDER COMPLETED`, `ORDER LISTED`, or `ORDER CANCELLED`.
pub fn slot_status_rect(cell: ScreenRect) -> ScreenRect {
    let w = cell.w as f32;
    let h = cell.h as f32;
    ScreenRect::new(
        cell.x + (0.120 * w).round() as i32,
        cell.y + (0.790 * h).round() as i32,
        (0.760 * w).round() as i32,
        (0.210 * h).round() as i32,
    )
}

/// Top-left `I Want` currency selector box (icon + currency name).
pub fn top_want_rect(anchor: ScreenRect) -> ScreenRect {
    let w = anchor.w as f32;
    let h = anchor.h as f32;
    ScreenRect::new(
        anchor.x + (0.032 * w).round() as i32,
        anchor.y + (0.120 * h).round() as i32,
        (0.295 * w).round() as i32,
        (0.068 * h).round() as i32,
    )
}

/// Top-right `I Have` currency selector box (icon + currency name).
pub fn top_have_rect(anchor: ScreenRect) -> ScreenRect {
    let w = anchor.w as f32;
    let h = anchor.h as f32;
    ScreenRect::new(
        anchor.x + (0.672 * w).round() as i32,
        anchor.y + (0.120 * h).round() as i32,
        (0.295 * w).round() as i32,
        (0.068 * h).round() as i32,
    )
}

/// Centered Alt Market Ratio tooltip box (`AVAILABLE TRADES` / `COMPETING TRADES`).
pub fn alt_tooltip_rect(anchor: ScreenRect) -> ScreenRect {
    let w = anchor.w as f32;
    let h = anchor.h as f32;
    ScreenRect::new(
        anchor.x + (0.360 * w).round() as i32,
        anchor.y + (0.155 * h).round() as i32,
        (0.280 * w).round() as i32,
        (0.620 * h).round() as i32,
    )
}

fn pixel_luma(rgb: [u8; 3]) -> f32 {
    0.299 * (rgb[0] as f32) + 0.587 * (rgb[1] as f32) + 0.114 * (rgb[2] as f32)
}

/// Detects when PoE 2's centered Alt Market Ratio tooltip (`AVAILABLE TRADES` / `COMPETING TRADES`)
/// overlaps the Currency Exchange panel (covering Slots 1-6 as seen in `tests/fixtures/ratio.png`),
/// allowing slot diffing to pause cleanly with zero phantom clears!
pub fn detect_alt_tooltip_overlap(img: &RgbImage) -> bool {
    let anchor = anchor_from_image(img);
    if !anchor.is_valid() {
        return false;
    }

    let pw = anchor.w as f32;

    // 1. Check the centered band right above `PLACE ORDER` (x in 0.39..0.61 * W, y in 0.185..0.225 * W).
    // Normally this is dark wood + tiny gold coin (mean luma ~25-28).
    // When Alt is held, the bright `AVAILABLE TRADES` stone parchment banner covers it (mean luma ~75-95)!
    let hdr_rect = ScreenRect::new(
        anchor.x + (0.390 * pw).round() as i32,
        anchor.y + (0.185 * pw).round() as i32,
        (0.220 * pw).round() as i32,
        (0.040 * pw).round() as i32,
    )
    .clamp_to(img.width(), img.height());

    if !hdr_rect.is_valid() {
        return false;
    }

    let mut hdr_sum = 0.0f64;
    let mut hdr_cnt = 0usize;
    for y in hdr_rect.y..(hdr_rect.y + hdr_rect.h) {
        for x in hdr_rect.x..(hdr_rect.x + hdr_rect.w) {
            hdr_sum += pixel_luma(img.get_pixel(x as u32, y as u32).0) as f64;
            hdr_cnt += 1;
        }
    }
    let hdr_luma = if hdr_cnt == 0 {
        0.0
    } else {
        hdr_sum / (hdr_cnt as f64)
    };

    // 2. Check the vertical inter-column gap between Column 0 and Column 1 (x in 0.474..0.500 * W,
    // y in 0.32..0.64 * W). Normally dark stone background (<2% bright pixels). When Alt tooltip is
    // open, ratio/stock rows run straight across this gap (>5% bright text pixels).
    let gap_rect = ScreenRect::new(
        anchor.x + (0.474 * pw).round() as i32,
        anchor.y + (0.320 * pw).round() as i32,
        (0.026 * pw).round() as i32,
        (0.320 * pw).round() as i32,
    )
    .clamp_to(img.width(), img.height());

    let mut gap_bright = 0usize;
    let mut gap_cnt = 0usize;
    if gap_rect.is_valid() {
        for y in gap_rect.y..(gap_rect.y + gap_rect.h) {
            for x in gap_rect.x..(gap_rect.x + gap_rect.w) {
                if pixel_luma(img.get_pixel(x as u32, y as u32).0) > 140.0 {
                    gap_bright += 1;
                }
                gap_cnt += 1;
            }
        }
    }
    let gap_bright_ratio = if gap_cnt == 0 {
        0.0
    } else {
        (gap_bright as f64) / (gap_cnt as f64)
    };

    (hdr_luma > 52.0 && gap_bright_ratio > 0.035) || hdr_luma > 64.0
}

struct SlotVisualSignals {
    hdr_luma: f64,
    hdr_gold_ratio: f64,
    mid_luma: f64,
    mid_bright_ratio: f64,
    tab_gold_ratio: f64,
    lower_right_bright_ratio: f64,
}

fn measure_slot_visuals(img: &RgbImage, cell: ScreenRect) -> SlotVisualSignals {
    let cw = cell.w as f32;
    let ch = cell.h as f32;

    let sample_rect = |rx: f32, ry: f32, rw: f32, rh: f32| -> (f64, f64, f64) {
        let r = ScreenRect::new(
            cell.x + (rx * cw).round() as i32,
            cell.y + (ry * ch).round() as i32,
            (rw * cw).round() as i32,
            (rh * ch).round() as i32,
        )
        .clamp_to(img.width(), img.height());
        if !r.is_valid() {
            return (0.0, 0.0, 0.0);
        }
        let mut luma_sum = 0.0f64;
        let mut gold = 0usize;
        let mut bright = 0usize;
        let mut cnt = 0usize;
        for y in r.y..(r.y + r.h) {
            for x in r.x..(r.x + r.w) {
                let p = img.get_pixel(x as u32, y as u32).0;
                let l = pixel_luma(p);
                luma_sum += l as f64;
                if p[0] > 110 && p[1] > 95 && p[0] > p[2].saturating_add(25) {
                    gold += 1;
                }
                if l > 170.0 {
                    bright += 1;
                }
                cnt += 1;
            }
        }
        let n = cnt.max(1) as f64;
        (luma_sum / n, (gold as f64) / n, (bright as f64) / n)
    };

    let (hdr_luma, hdr_gold_ratio, _) = sample_rect(0.04, 0.03, 0.92, 0.15);
    let (mid_luma, _, mid_bright_ratio) = sample_rect(0.24, 0.22, 0.52, 0.56);
    let (_, tab_gold_ratio, _) = sample_rect(1.00, 0.35, 0.075, 0.37);
    let (_, _, lower_right_bright_ratio) = sample_rect(0.52, 0.55, 0.25, 0.25);

    SlotVisualSignals {
        hdr_luma,
        hdr_gold_ratio,
        mid_luma,
        mid_bright_ratio,
        tab_gold_ratio,
        lower_right_bright_ratio,
    }
}

fn classify_slot_status_visual(
    sig: &SlotVisualSignals,
    buying_desaturated: bool,
    selling_desaturated: bool,
) -> SlotStatus {
    // Empty parchment mural background: low luminance, zero bright text, zero gold header
    if sig.mid_luma < 78.0 && sig.hdr_luma < 78.0 && sig.mid_bright_ratio < 0.004 && sig.hdr_gold_ratio < 0.25 {
        return SlotStatus::Empty;
    }

    // Gold header banner & right gold claim tab -> Completed or Cancelled
    if sig.hdr_gold_ratio >= 0.30 || sig.tab_gold_ratio >= 0.20 {
        // Cancelled zero-fill order: Buying side is desaturated 0, Selling side holds refund,
        // and the lower-right executed fill ratio text is completely absent!
        if buying_desaturated && !selling_desaturated && sig.lower_right_bright_ratio < 0.005 {
            return SlotStatus::Cancelled;
        }
        return SlotStatus::Completed;
    }

    SlotStatus::Listed
}

fn classify_slot_status_ocr(text: &str) -> Option<SlotStatus> {
    let upper = text.to_ascii_uppercase();
    if upper.contains("CANCEL") {
        Some(SlotStatus::Cancelled)
    } else if upper.contains("COMPLET") {
        Some(SlotStatus::Completed)
    } else if upper.contains("LISTED") {
        Some(SlotStatus::Listed)
    } else {
        None
    }
}

fn parse_uint_from_boxes(boxes: &[DetectedBox]) -> Option<u64> {
    let mut joined = String::new();
    let mut sorted = boxes.to_vec();
    sorted.sort_by_key(|b| b.bbox[0]);
    for b in sorted {
        for ch in b.text.chars() {
            if ch.is_ascii_digit() {
                joined.push(ch);
            }
        }
    }
    if joined.is_empty() {
        None
    } else {
        joined.parse::<u64>().ok()
    }
}

fn parse_center_totals(boxes: &[DetectedBox], center_h: i32) -> (Option<u64>, Option<u64>) {
    // Top row of center box (y center < 55% of center height) holds `want_total` (left) and `have_total` (right).
    // Bottom row holds ratios containing `:` which we exclude.
    let split_y = (center_h as f32) * 0.56;
    let mut top_nums: Vec<(i32, u64)> = Vec::new();
    for b in boxes {
        let yc = ((b.bbox[1] + b.bbox[3]) as f32) * 0.5;
        if yc > split_y || b.text.contains(':') {
            continue;
        }
        let digits: String = b.text.chars().filter(|c| c.is_ascii_digit()).collect();
        if let Ok(val) = digits.parse::<u64>() {
            if val > 0 {
                let xc = (b.bbox[0] + b.bbox[2]) / 2;
                top_nums.push((xc, val));
            }
        }
    }
    top_nums.sort_by_key(|(x, _)| *x);
    match top_nums.as_slice() {
        [(_, a), (_, b), ..] => (Some(*a), Some(*b)),
        [(_, a)] => (Some(*a), None),
        [] => (None, None),
    }
}

fn ocr_text_joined(engine: &mut OcrEngine, crop: &RgbImage, scale: f32) -> Option<(String, Vec<DetectedBox>)> {
    let boxes = engine.scan_rgb(crop, scale).ok()?;
    if boxes.is_empty() {
        return None;
    }
    let mut sorted = boxes.clone();
    sorted.sort_by_key(|b| (b.bbox[1] / 12, b.bbox[0]));
    let text = sorted
        .iter()
        .map(|b| b.text.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some((text, boxes))
}

/// Parses an entire PoE 2 Currency Exchange frame into structured slots + Alt-tooltip pause state.
///
/// Works BOTH with a live ONNX `OcrEngine` AND gracefully in structural / icon-hash mode
/// (`ocr = None`) when ONNX models are not loaded!
pub fn parse_exchange_frame(
    img: &RgbImage,
    registry: &IconHashRegistry,
    mut ocr: Option<&mut OcrEngine>,
) -> ParsedExchangeFrame {
    let anchor = anchor_from_image(img);
    let alt_tooltip_active = detect_alt_tooltip_overlap(img);

    let mut top_want_name = None;
    let mut top_have_name = None;
    if let Some(engine) = ocr.as_deref_mut() {
        if let Some(crop) = top_want_rect(anchor).crop_from(img) {
            if let Some((txt, _)) = ocr_text_joined(engine, &crop, 1.5) {
                let cleaned = clean_currency_label(&txt);
                if !cleaned.is_empty() && !cleaned.to_ascii_lowercase().contains("click to select") {
                    top_want_name = Some(cleaned);
                }
            }
        }
        if let Some(crop) = top_have_rect(anchor).crop_from(img) {
            if let Some((txt, _)) = ocr_text_joined(engine, &crop, 1.5) {
                let cleaned = clean_currency_label(&txt);
                if !cleaned.is_empty() && !cleaned.to_ascii_lowercase().contains("click to select") {
                    top_have_name = Some(cleaned);
                }
            }
        }
    }

    let mut slots = Vec::with_capacity(10);
    let mut active_slot_count = 0usize;

    for slot_index in 0..10 {
        let cell = slot_cell_rect(anchor, slot_index);
        let cell_clamped = cell.clamp_to(img.width(), img.height());

        // If slot falls outside a cropped image (e.g. bottom rows of ratio.png), emit Empty
        if !cell_clamped.is_valid() || cell_clamped.h < (cell.h / 2).max(12) {
            slots.push(ObservedSlot {
                slot_index,
                status: SlotStatus::Empty,
                want_asset: None,
                have_asset: None,
                want_icon_hash: None,
                have_icon_hash: None,
                buying_desaturated: false,
                selling_desaturated: false,
                want_total: None,
                have_total: None,
                received_qty: None,
                leftover_qty: None,
                raw_ocr: None,
            });
            continue;
        }

        let visuals = measure_slot_visuals(img, cell);

        // Extract icon crops & check desaturation
        let buy_crop = slot_buying_icon_rect(cell).crop_from(img);
        let sell_crop = slot_selling_icon_rect(cell).crop_from(img);

        let buying_desaturated = buy_crop
            .as_ref()
            .map(is_desaturated_icon)
            .unwrap_or(false);
        let selling_desaturated = sell_crop
            .as_ref()
            .map(is_desaturated_icon)
            .unwrap_or(false);

        let mut status = classify_slot_status_visual(&visuals, buying_desaturated, selling_desaturated);

        if status == SlotStatus::Empty {
            slots.push(ObservedSlot {
                slot_index,
                status: SlotStatus::Empty,
                want_asset: None,
                have_asset: None,
                want_icon_hash: None,
                have_icon_hash: None,
                buying_desaturated: false,
                selling_desaturated: false,
                want_total: None,
                have_total: None,
                received_qty: None,
                leftover_qty: None,
                raw_ocr: None,
            });
            continue;
        }

        active_slot_count += 1;

        let want_hash_u64 = buy_crop.as_ref().map(compute_phash_16x16);
        let have_hash_u64 = sell_crop.as_ref().map(compute_phash_16x16);
        let want_icon_hash = want_hash_u64.map(format_phash_hex);
        let have_icon_hash = have_hash_u64.map(format_phash_hex);

        let want_asset = want_hash_u64
            .and_then(|h| registry.lookup(h))
            .map(|m| m.asset_id);
        let have_asset = have_hash_u64
            .and_then(|h| registry.lookup(h))
            .map(|m| m.asset_id);

        let mut want_total = None;
        let mut have_total = None;
        let mut received_qty = if buying_desaturated { Some(0) } else { None };
        let mut leftover_qty = if selling_desaturated { Some(0) } else { None };
        let mut raw_parts: Vec<String> = Vec::new();

        let had_ocr = ocr.is_some();
        let mut ocr_saw_status = false;

        if let Some(engine) = ocr.as_deref_mut() {
            if let Some(status_crop) = slot_status_rect(cell).crop_from(img) {
                if let Some((txt, _)) = ocr_text_joined(engine, &status_crop, 1.5) {
                    if let Some(ocr_status) = classify_slot_status_ocr(&txt) {
                        status = ocr_status;
                        ocr_saw_status = true;
                    }
                    raw_parts.push(txt);
                }
            }

            let center_rect = slot_center_rect(cell);
            if let Some(center_crop) = center_rect.crop_from(img) {
                if let Some((txt, boxes)) = ocr_text_joined(engine, &center_crop, 1.5) {
                    let (wt, ht) = parse_center_totals(&boxes, center_crop.height() as i32);
                    want_total = wt;
                    have_total = ht;
                    raw_parts.push(txt);
                }
            }

            if !buying_desaturated {
                if let Some(qty_crop) = slot_buying_qty_rect(cell).crop_from(img) {
                    let masked = mask_poe_digits(&qty_crop);
                    if let Some((txt, boxes)) = ocr_text_joined(engine, &masked, 2.0) {
                        received_qty = parse_uint_from_boxes(&boxes);
                        raw_parts.push(format!("buy:{txt}"));
                    }
                }
            }

            if !selling_desaturated {
                if let Some(qty_crop) = slot_selling_qty_rect(cell).crop_from(img) {
                    let masked = mask_poe_digits(&qty_crop);
                    if let Some((txt, boxes)) = ocr_text_joined(engine, &masked, 2.0) {
                        leftover_qty = parse_uint_from_boxes(&boxes);
                        raw_parts.push(format!("sell:{txt}"));
                    }
                }
            }
        }

        if had_ocr
            && !ocr_saw_status
            && want_total.is_none()
            && have_total.is_none()
            && want_asset.is_none()
            && have_asset.is_none()
        {
            active_slot_count = active_slot_count.saturating_sub(1);
            slots.push(ObservedSlot {
                slot_index,
                status: SlotStatus::Empty,
                want_asset: None,
                have_asset: None,
                want_icon_hash: None,
                have_icon_hash: None,
                buying_desaturated: false,
                selling_desaturated: false,
                want_total: None,
                have_total: None,
                received_qty: None,
                leftover_qty: None,
                raw_ocr: None,
            });
            continue;
        }

        let raw_ocr = if raw_parts.is_empty() {
            None
        } else {
            Some(raw_parts.join(" | "))
        };

        slots.push(ObservedSlot {
            slot_index,
            status,
            want_asset,
            have_asset,
            want_icon_hash,
            have_icon_hash,
            buying_desaturated,
            selling_desaturated,
            want_total,
            have_total,
            received_qty,
            leftover_qty,
            raw_ocr,
        });
    }

    ParsedExchangeFrame {
        anchor,
        alt_tooltip_active,
        top_want_name,
        top_have_name,
        active_slot_count,
        slots,
    }
}

fn is_picker_section_header(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    if low.is_empty() || low.chars().count() < 3 {
        return true;
    }
    matches!(
        low.as_str(),
        "currency"
            | "jewellers' currency"
            | "jewellers currency"
            | "currency shards"
            | "quality currency"
            | "identification currency"
            | "abyssal bones"
            | "essences"
            | "fragments"
            | "delirium"
            | "breach"
            | "abyss"
            | "atziri's temple"
            | "runes"
            | "ritual"
            | "soul cores"
            | "idols"
            | "uncut gems"
            | "expedition"
            | "gems"
            | "conquerors"
            | "all"
            | "owned"
            | "i have"
            | "i want"
            | "type keywords here..."
            | "type keywords here"
    ) || low.starts_with("type keywords")
}

fn canonical_asset_id(display_name: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for ch in display_name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    out.trim_matches('_').to_string()
}

fn is_all_caps_header(text: &str) -> bool {
    let trimmed = text.trim();
    if is_picker_section_header(trimmed) {
        return true;
    }
    let alpha_cnt = trimmed.chars().filter(|c| c.is_ascii_alphabetic()).count();
    alpha_cnt >= 5
        && trimmed
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .all(|c| c.is_ascii_uppercase())
}

fn split_leading_qty_and_name(text: &str) -> (Option<u64>, &str) {
    let trimmed = text.trim();
    let mut split_idx = None;
    for (i, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() || ch == ',' {
            continue;
        }
        if ch.is_whitespace() && i > 0 {
            let rest = trimmed[i..].trim_start();
            if rest.chars().any(|c| c.is_ascii_alphabetic()) {
                split_idx = Some(i);
            }
        }
        break;
    }
    if let Some(idx) = split_idx {
        let digits: String = trimmed[..idx].chars().filter(|c| c.is_ascii_digit()).collect();
        let qty = digits.parse::<u64>().ok().filter(|&q| q > 0);
        return (qty, trimmed[idx..].trim_start());
    }
    (None, trimmed)
}

/// Scans PoE 2's `I Have` currency stash picker into editable wallet seed candidates.
///
/// Matches PoE 2's 3-column card layout (`tests/fixtures/ihave.jpg`) where each card displays
/// the stack count on the top-left of its icon and the currency name beside it.
/// Uses OCR directly on the 3 column strips when `ocr` is available, and falls back to
/// `IconHashRegistry` grid matching when `ocr` is `None`.
pub fn scan_i_have_picker(
    img: &RgbImage,
    registry: &IconHashRegistry,
    mut ocr: Option<&mut OcrEngine>,
) -> Vec<WalletSeedCandidate> {
    if img.width() < 64 || img.height() < 64 {
        return Vec::new();
    }

    if let Some(engine) = ocr.as_deref_mut() {
        let mut best_by_asset: HashMap<String, WalletSeedCandidate> = HashMap::new();
        for cand in scan_i_have_picker_cards(img, engine) {
            match best_by_asset.get(&cand.asset_id) {
                Some(existing) if existing.confidence >= cand.confidence => {}
                _ => {
                    best_by_asset.insert(cand.asset_id.clone(), cand);
                }
            }
        }
        let mut out: Vec<WalletSeedCandidate> = best_by_asset.into_values().collect();
        out.sort_by(|a, b| a.display_name.cmp(&b.display_name));
        return out;
    }

    scan_i_have_picker_icons(img, registry)
}

/// Raw OCR cards of the `I Have` picker in reading order (rows top-down, columns left-right).
/// Duplicate or merged detections are kept: scoring needs to see them, `scan_i_have_picker`
/// collapses them by asset id.
pub fn scan_i_have_picker_cards(
    img: &RgbImage,
    engine: &mut OcrEngine,
) -> Vec<WalletSeedCandidate> {
    if img.width() < 64 || img.height() < 64 {
        return Vec::new();
    }

    let w = img.width() as f32;
    let h = img.height() as f32;

    {
        // H-scaled 16:9 reference width so ultrawide monitors center the modal accurately.
        let u = (h * (16.0 / 9.0)).min(w);
        let ox = ((w - u) * 0.5).max(0.0);

        let col_spans: [(f32, f32); 3] = [
            (0.204, 0.324),
            (0.324, 0.441),
            (0.441, 0.560),
        ];
        let y_start = (h * 0.145).round() as i32;
        let y_end = (h * 0.840).round() as i32;
        let col_h = (y_end - y_start).max(16);
        let cluster_gap = (h * 0.010).round().max(5.0) as i32;
        let max_card_h = (h * 0.042).round().max(24.0) as i32;

        // (card top, column index, candidate)
        let mut cards: Vec<(i32, usize, WalletSeedCandidate)> = Vec::new();

        for (col_idx, (rx0, rx1)) in col_spans.into_iter().enumerate() {
            let x0 = (ox + u * rx0).round() as i32;
            let x1 = (ox + u * rx1).round() as i32;
            let col_w = (x1 - x0).max(16);
            let col_rect = ScreenRect::new(x0, y_start, col_w, col_h);
            let Some(col_crop) = col_rect.crop_from(img) else {
                continue;
            };

            let Ok(raw_boxes) = engine.scan_rgb(&col_crop, 1.0) else {
                continue;
            };
            let mut boxes: Vec<DetectedBox> = raw_boxes
                .into_iter()
                .filter(|b| !is_all_caps_header(&b.text))
                .collect();
            if boxes.is_empty() {
                continue;
            }

            boxes.sort_by(|a, b| a.bbox[1].cmp(&b.bbox[1]).then_with(|| a.bbox[0].cmp(&b.bbox[0])));

            // Cluster OCR boxes belonging to the same currency card.
            let mut groups: Vec<Vec<DetectedBox>> = Vec::new();
            let mut cur_min_y = 0_i32;
            let mut cur_max_y = 0_i32;
            for b in boxes {
                if let Some(last_group) = groups.last_mut() {
                    if b.bbox[1] - cur_max_y <= cluster_gap && b.bbox[3] - cur_min_y <= max_card_h {
                        cur_min_y = cur_min_y.min(b.bbox[1]);
                        cur_max_y = cur_max_y.max(b.bbox[3]);
                        last_group.push(b);
                        continue;
                    }
                }
                cur_min_y = b.bbox[1];
                cur_max_y = b.bbox[3];
                groups.push(vec![b]);
            }

            let qty_max_x = ((col_w as f32) * 0.25).round() as i32;
            let qty_crop_w = ((col_w as f32) * 0.132).round().max(16.0) as i32;
            let qty_crop_h = (h * 0.017).round().max(14.0) as i32;
            let badge_up_off = h * 0.005;
            let row_bucket = (h * 0.012).round().max(6.0) as i32;

            for mut group in groups {
                group.sort_by(|a, b| {
                    let row_a = a.bbox[1] / row_bucket;
                    let row_b = b.bbox[1] / row_bucket;
                    row_a.cmp(&row_b).then_with(|| a.bbox[0].cmp(&b.bbox[0]))
                });

                let mut name_parts: Vec<String> = Vec::new();
                let mut qty_boxes: Vec<DetectedBox> = Vec::new();
                let mut inline_qty: Option<u64> = None;
                let mut name_top = i32::MAX;
                let mut conf_sum = 0.0_f32;
                let mut conf_cnt = 0usize;

                for b in &group {
                    let t = b.text.trim();
                    if t.is_empty() {
                        continue;
                    }
                    let is_pure_digits = t.chars().all(|c| c.is_ascii_digit() || c == ',');
                    if is_pure_digits {
                        if b.bbox[0] < qty_max_x {
                            qty_boxes.push(b.clone());
                        }
                    } else if t.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2 {
                        name_top = name_top.min(b.bbox[1]);
                        let (lead_qty, name_part) = split_leading_qty_and_name(t);
                        if lead_qty.is_some() && inline_qty.is_none() {
                            inline_qty = lead_qty;
                        }
                        if !name_part.is_empty() {
                            name_parts.push(name_part.to_string());
                            conf_sum += b.confidence;
                            conf_cnt += 1;
                        }
                    }
                }

                let raw_name = name_parts.join(" ");
                let display_name = clean_currency_label(&raw_name);
                if is_all_caps_header(&display_name) {
                    continue;
                }
                let asset_id = canonical_asset_id(&display_name);
                if asset_id.is_empty() {
                    continue;
                }

                // Badge first: the stack count sits on the icon at the top line of the card, so a
                // digits-only CTC pass on the masked badge beats any inline/labeled number.
                let mut detected_qty: Option<u64> = None;
                if name_top < i32::MAX {
                    let badge_top = (name_top as f32 - badge_up_off).round() as i32;
                    let qty_rect = ScreenRect::new(0, badge_top.max(0), qty_crop_w, qty_crop_h);
                    if let Some(qty_crop) = qty_rect.crop_from(&col_crop) {
                        let masked = mask_white_stack_digits(&qty_crop);
                        detected_qty = engine.recognize_stack_count(&masked).ok().flatten();
                    }
                }
                if detected_qty.is_none() {
                    detected_qty = parse_uint_from_boxes(&qty_boxes)
                        .or(inline_qty)
                        .filter(|q| *q > 0);
                }

                let avg_conf = if conf_cnt > 0 {
                    (conf_sum / (conf_cnt as f32)).clamp(0.4, 0.99)
                } else {
                    0.75
                };
                let (qty, confidence) = match detected_qty {
                    Some(q) if q > 0 => (q, avg_conf),
                    _ => (1, (avg_conf * 0.72).min(0.65)),
                };

                let top = if name_top < i32::MAX {
                    name_top
                } else {
                    group.iter().map(|b| b.bbox[1]).min().unwrap_or(0)
                };
                cards.push((
                    top,
                    col_idx,
                    WalletSeedCandidate {
                        asset_id,
                        display_name,
                        detected_qty: qty,
                        confidence,
                    },
                ));
            }
        }

        // Row-major ordering: card tops within round(h * 0.012) of the row's first card share a row.
        let row_tol = (h * 0.012).round().max(1.0) as i32;
        cards.sort_by_key(|(top, _, _)| *top);
        let mut decorated: Vec<(usize, usize, WalletSeedCandidate)> = Vec::with_capacity(cards.len());
        let mut row_idx = 0usize;
        let mut row_top = 0i32;
        for (i, (top, col, cand)) in cards.into_iter().enumerate() {
            if i == 0 {
                row_top = top;
            } else if top - row_top > row_tol {
                row_top = top;
                row_idx += 1;
            }
            decorated.push((row_idx, col, cand));
        }
        decorated.sort_by_key(|(row, col, _)| (*row, *col));
        return decorated.into_iter().map(|(_, _, c)| c).collect();
    }
}

fn scan_i_have_picker_icons(
    img: &RgbImage,
    registry: &IconHashRegistry,
) -> Vec<WalletSeedCandidate> {
    if registry.is_empty() {
        return Vec::new();
    }
    let w = img.width() as f32;
    let h = img.height() as f32;

    // Fallback icon-hash grid scan when OCR engine is unavailable
    let tile = (h * 0.032).round().clamp(24.0, 64.0) as i32;
    let step = ((tile as f32) * 1.12).round() as i32;
    if step <= 0 {
        return Vec::new();
    }

    let start_x = (w * 0.20).round() as i32;
    let end_x = (w * 0.56).round() as i32 - tile;
    let start_y = (h * 0.14).round() as i32;
    let end_y = (h * 0.85).round() as i32 - tile;

    let mut best_by_asset: HashMap<String, WalletSeedCandidate> = HashMap::new();
    let mut y = start_y;
    while y <= end_y {
        let mut x = start_x;
        while x <= end_x {
            let cell = ScreenRect::new(x, y, tile, tile);
            if let Some(crop) = cell.crop_from(img) {
                let mut bright_px = 0usize;
                let total_px = (crop.width() * crop.height()).max(1) as usize;
                for px in crop.pixels() {
                    if pixel_luma(px.0) > 45.0 {
                        bright_px += 1;
                    }
                }
                let fill_ratio = (bright_px as f32) / (total_px as f32);
                if fill_ratio >= 0.18 && !is_desaturated_icon(&crop) {
                    if let Some(matched) = registry.lookup_crop(&crop) {
                        let base_conf = (1.0 - (matched.distance as f32) / 16.0).clamp(0.35, 0.99);
                        let cand = WalletSeedCandidate {
                            asset_id: matched.asset_id.clone(),
                            display_name: matched.display_name,
                            detected_qty: 1,
                            confidence: base_conf * 0.75,
                        };
                        match best_by_asset.get(&matched.asset_id) {
                            Some(existing) if existing.confidence >= cand.confidence => {}
                            _ => {
                                best_by_asset.insert(matched.asset_id, cand);
                            }
                        }
                    }
                }
            }
            x += step;
        }
        y += step;
    }

    let mut out: Vec<WalletSeedCandidate> = best_by_asset.into_values().collect();
    out.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    out
}
