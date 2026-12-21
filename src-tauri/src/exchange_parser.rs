use crate::capture::{mask_outlined_stack_digits, mask_poe_digits, trim_foreground_padded, ScreenRect};
use crate::icon_hash::{
    compute_phash_16x16, format_phash_hex, is_desaturated_icon, IconHashRegistry,
};
use crate::ocr_onnx::{clean_currency_label, DetectedBox, OcrEngine};
use image::{GrayImage, RgbImage};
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

/// Diagnostic-only grayscale glyph template. Production scan paths never construct or use these.
#[derive(Debug, Clone)]
pub struct WalletDigitTemplate {
    pub digit: u8,
    pub gray: GrayImage,
}

#[derive(Debug, Clone)]
pub struct WalletTemplateMatch {
    pub qty: u64,
    pub digits: String,
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletCardDiagnostic {
    pub display_name: String,
    pub ctc_qty: Option<u64>,
    pub detected_qty: u64,
    pub confidence: f32,
    pub template_qty: Option<u64>,
    pub template_confidence: Option<f32>,
    pub template_digits: Option<String>,
    pub roi_present: bool,
}

const WALLET_TEMPLATE_SCALES: [f32; 3] = [0.9, 1.0, 1.1];
const WALLET_TEMPLATE_MIN_SCORE: f32 = 0.62;
const WALLET_TEMPLATE_AMBIGUITY_MARGIN: f32 = 0.05;
const WALLET_TEMPLATE_OVERLAP_FRACTION: f32 = 0.35;

#[derive(Debug, Clone, Copy)]
struct TemplateHit {
    digit: u8,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    score: f32,
}

impl TemplateHit {
    fn center(&self) -> (f32, f32) {
        (
            self.x as f32 + self.w as f32 * 0.5,
            self.y as f32 + self.h as f32 * 0.5,
        )
    }
}

fn luma_from_rgb(img: &RgbImage) -> (u32, u32, Vec<f32>) {
    let (w, h) = img.dimensions();
    let mut out = Vec::with_capacity((w * h) as usize);
    for px in img.pixels() {
        let [r, g, b] = px.0;
        out.push(0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32);
    }
    (w, h, out)
}

fn luma_from_gray(img: &GrayImage) -> (u32, u32, Vec<f32>) {
    let (w, h) = img.dimensions();
    (w, h, img.pixels().map(|p| p.0[0] as f32).collect())
}

fn resize_luma(src: &[f32], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<f32> {
    if sw == dw && sh == dh {
        return src.to_vec();
    }
    let mut out = Vec::with_capacity((dw * dh) as usize);
    for y in 0..dh {
        let sy = ((y as f32 + 0.5) * sh as f32 / dh as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = sy - y0 as f32;
        for x in 0..dw {
            let sx = ((x as f32 + 0.5) * sw as f32 / dw as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = sx - x0 as f32;
            let p00 = src[(y0 * sw + x0) as usize];
            let p10 = src[(y0 * sw + x1) as usize];
            let p01 = src[(y1 * sw + x0) as usize];
            let p11 = src[(y1 * sw + x1) as usize];
            let top = p00 * (1.0 - fx) + p10 * fx;
            let bot = p01 * (1.0 - fx) + p11 * fx;
            out.push(top * (1.0 - fy) + bot * fy);
        }
    }
    out
}

fn ncc_at(
    crop: &[f32],
    cw: u32,
    x: u32,
    y: u32,
    tpl_centered: &[f32],
    tw: u32,
    th: u32,
    t_var: f32,
) -> f32 {
    let n = (tw * th) as f32;
    let mut sum = 0.0f32;
    let mut sum2 = 0.0f32;
    let mut sum_it = 0.0f32;
    for ty in 0..th {
        let row = ((y + ty) * cw + x) as usize;
        let trow = (ty * tw) as usize;
        for tx in 0..tw {
            let v = crop[row + tx as usize];
            sum += v;
            sum2 += v * v;
            sum_it += v * tpl_centered[trow + tx as usize];
        }
    }
    let var_i = sum2 - sum * sum / n;
    if var_i <= 1e-4 {
        return 0.0;
    }
    sum_it / (var_i.sqrt() * t_var.sqrt())
}

fn hit_overlap_fraction(a: &TemplateHit, b: &TemplateHit) -> f32 {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    if x2 <= x1 || y2 <= y1 {
        return 0.0;
    }
    let inter = ((x2 - x1) * (y2 - y1)) as f32;
    let min_area = (a.w * a.h).min(b.w * b.h) as f32;
    inter / min_area.max(1.0)
}

/// Canonical 0..=9 stack-count digit bitmaps extracted from PoE 2 verified fixture crops
/// (`tests/fixtures/ihave2.templates.json`: `ihave2.png` + `ihave.jpg` for digit 7) in natural
/// grayscale luma so anti-aliased dark outline halos match downscaled 864p-1440p glyphs.
/// `ihave1.png` is strictly held out and unused.
const DIGIT_TPL_0: (u32, u32, &[u8]) = (8, 11, &[72, 7, 93, 192, 189, 173, 11, 3, 3, 162, 239, 197, 203, 255, 251, 111, 139, 255, 138, 8, 1, 161, 254, 220, 204, 228, 4, 48, 52, 8, 221, 252, 241, 191, 6, 69, 83, 6, 169, 247, 246, 186, 4, 162, 99, 6, 131, 253, 244, 189, 8, 125, 139, 13, 137, 254, 245, 229, 7, 47, 62, 3, 167, 255, 227, 246, 114, 2, 20, 9, 195, 218, 149, 254, 218, 9, 7, 157, 252, 135, 4, 169, 249, 240, 219, 247, 134, 7]);
const DIGIT_TPL_1: (u32, u32, &[u8]) = (5, 13, &[31, 16, 6, 0, 18, 0, 7, 130, 185, 7, 149, 225, 253, 252, 108, 136, 170, 213, 251, 8, 1, 0, 186, 251, 1, 29, 2, 191, 248, 0, 40, 5, 192, 255, 2, 27, 2, 190, 252, 8, 31, 4, 185, 246, 3, 31, 4, 185, 254, 0, 30, 3, 184, 253, 1, 31, 4, 185, 249, 134, 29, 6, 6, 5, 4]);
const DIGIT_TPL_2: (u32, u32, &[u8]) = (8, 13, &[19, 3, 1, 4, 1, 4, 21, 43, 3, 101, 181, 187, 187, 119, 4, 30, 103, 242, 221, 135, 213, 247, 146, 7, 107, 219, 96, 1, 96, 249, 224, 1, 1, 1, 2, 4, 1, 255, 240, 1, 35, 37, 35, 2, 102, 252, 189, 3, 27, 35, 37, 2, 190, 238, 101, 4, 33, 32, 5, 3, 243, 173, 2, 32, 32, 11, 1, 220, 208, 3, 32, 49, 4, 3, 205, 209, 0, 0, 2, 1, 1, 208, 220, 137, 132, 139, 137, 120, 138, 250, 255, 255, 255, 255, 246, 136, 2, 8, 1, 1, 1, 1, 0, 2]);
const DIGIT_TPL_3: (u32, u32, &[u8]) = (8, 15, &[27, 1, 6, 1, 1, 8, 34, 45, 3, 103, 187, 182, 186, 93, 8, 23, 102, 243, 220, 154, 231, 255, 115, 5, 103, 223, 5, 1, 134, 245, 194, 7, 8, 8, 17, 1, 131, 250, 174, 3, 43, 52, 1, 4, 231, 207, 5, 23, 46, 39, 7, 239, 228, 172, 4, 14, 46, 39, 9, 3, 201, 252, 194, 8, 47, 47, 41, 19, 1, 250, 255, 9, 40, 43, 40, 44, 2, 238, 249, 10, 49, 42, 45, 13, 3, 255, 229, 0, 0, 0, 5, 6, 203, 252, 142, 1, 124, 136, 192, 239, 220, 119, 0, 24, 117, 192, 174, 116, 0, 5, 29, 43, 6, 2, 2, 3, 23, 36, 45, 54]);
const DIGIT_TPL_4: (u32, u32, &[u8]) = (10, 14, &[25, 33, 37, 40, 19, 2, 3, 21, 47, 43, 29, 35, 37, 22, 0, 161, 190, 1, 101, 94, 32, 35, 38, 2, 150, 255, 220, 2, 108, 85, 35, 43, 13, 0, 245, 240, 226, 1, 106, 124, 30, 23, 8, 227, 165, 226, 229, 1, 60, 53, 29, 7, 133, 222, 2, 222, 227, 0, 145, 128, 13, 2, 241, 141, 3, 221, 221, 1, 136, 74, 0, 165, 220, 7, 0, 222, 221, 7, 144, 5, 1, 249, 157, 6, 0, 228, 217, 1, 1, 8, 162, 254, 253, 252, 253, 255, 248, 251, 197, 157, 6, 134, 140, 132, 137, 228, 232, 140, 7, 3, 19, 3, 5, 0, 1, 232, 222, 2, 49, 88, 32, 28, 37, 34, 0, 255, 227, 3, 38, 57, 35, 29, 37, 44, 1, 179, 180, 3, 42, 48]);
const DIGIT_TPL_5: (u32, u32, &[u8]) = (8, 14, &[11, 99, 139, 135, 140, 135, 155, 8, 6, 175, 249, 255, 250, 240, 187, 12, 4, 193, 168, 9, 3, 1, 0, 19, 4, 222, 140, 9, 7, 26, 43, 49, 4, 222, 206, 187, 152, 9, 10, 49, 4, 117, 160, 205, 249, 234, 8, 14, 21, 5, 0, 3, 167, 255, 210, 6, 27, 36, 38, 22, 0, 241, 247, 12, 30, 38, 43, 26, 0, 236, 253, 12, 30, 29, 36, 1, 92, 249, 225, 3, 15, 1, 1, 1, 211, 241, 130, 5, 4, 134, 182, 239, 246, 134, 5, 26, 5, 171, 189, 136, 8, 4, 23, 38, 15, 3, 1, 3, 26, 45, 42, 44]);
const DIGIT_TPL_6: (u32, u32, &[u8]) = (9, 13, &[37, 39, 27, 9, 0, 0, 0, 0, 0, 39, 26, 8, 115, 224, 254, 248, 225, 116, 46, 3, 120, 241, 220, 102, 0, 151, 178, 32, 1, 226, 238, 5, 5, 10, 1, 1, 0, 119, 250, 172, 1, 0, 0, 20, 47, 1, 186, 255, 121, 125, 189, 164, 0, 3, 8, 218, 255, 199, 191, 198, 252, 252, 104, 1, 227, 254, 2, 8, 1, 171, 255, 211, 3, 220, 253, 0, 31, 28, 5, 246, 220, 0, 201, 252, 135, 8, 39, 4, 254, 222, 3, 167, 253, 175, 1, 22, 0, 255, 177, 24, 9, 240, 245, 7, 5, 168, 249, 0, 44, 0, 127, 239, 239, 217, 241, 123, 0]);
const DIGIT_TPL_7: (u32, u32, &[u8]) = (8, 14, &[0, 3, 7, 0, 5, 0, 6, 20, 105, 156, 137, 145, 139, 147, 143, 5, 107, 254, 254, 254, 254, 251, 250, 2, 1, 1, 144, 139, 141, 235, 199, 4, 41, 36, 0, 2, 127, 253, 108, 0, 52, 52, 28, 2, 213, 222, 1, 33, 43, 43, 2, 110, 253, 141, 1, 57, 58, 51, 0, 193, 243, 3, 34, 78, 49, 22, 1, 254, 173, 1, 105, 150, 48, 5, 169, 249, 4, 68, 114, 98, 26, 8, 231, 211, 2, 120, 167, 86, 0, 135, 254, 103, 4, 158, 125, 191, 4, 231, 218, 4, 67, 128, 112, 95, 3, 185, 8, 41, 91, 83, 126, 70]);
const DIGIT_TPL_8: (u32, u32, &[u8]) = (9, 14, &[34, 23, 3, 3, 3, 3, 0, 15, 43, 35, 1, 150, 232, 250, 255, 208, 7, 12, 2, 103, 249, 164, 6, 2, 227, 207, 3, 4, 189, 253, 6, 0, 2, 184, 229, 3, 1, 181, 252, 199, 4, 2, 201, 163, 5, 20, 3, 230, 252, 208, 178, 206, 5, 24, 43, 5, 1, 232, 255, 236, 121, 3, 87, 30, 5, 163, 220, 204, 247, 250, 128, 2, 0, 148, 245, 0, 7, 162, 252, 249, 3, 0, 203, 193, 10, 8, 1, 186, 255, 173, 2, 220, 185, 1, 16, 3, 141, 252, 156, 4, 203, 241, 0, 0, 1, 231, 241, 12, 5, 9, 222, 254, 222, 248, 220, 99, 4, 32, 14, 3, 105, 143, 102, 8, 10, 36]);
const DIGIT_TPL_9: (u32, u32, &[u8]) = (10, 15, &[43, 44, 21, 4, 4, 7, 5, 25, 38, 44, 36, 15, 2, 136, 186, 187, 139, 5, 26, 44, 26, 0, 201, 231, 154, 222, 252, 168, 2, 43, 5, 172, 255, 3, 0, 1, 227, 255, 2, 28, 6, 220, 222, 2, 51, 0, 192, 255, 155, 0, 6, 242, 221, 2, 48, 6, 136, 254, 193, 1, 2, 227, 252, 6, 20, 8, 136, 255, 186, 2, 0, 200, 255, 175, 1, 7, 148, 248, 190, 4, 14, 1, 223, 250, 255, 231, 190, 255, 186, 6, 51, 11, 2, 1, 1, 1, 180, 255, 140, 6, 45, 46, 44, 43, 28, 0, 206, 236, 1, 35, 21, 1, 0, 1, 1, 138, 251, 185, 6, 47, 5, 208, 194, 181, 198, 244, 208, 5, 14, 48, 16, 3, 178, 226, 215, 162, 0, 8, 40, 44, 40, 20, 2, 9, 6, 12, 24, 58, 46, 62]);
const DEFAULT_DIGIT_TEMPLATES: [(u32, u32, &[u8]); 10] = [
    DIGIT_TPL_0, DIGIT_TPL_1, DIGIT_TPL_2, DIGIT_TPL_3, DIGIT_TPL_4,
    DIGIT_TPL_5, DIGIT_TPL_6, DIGIT_TPL_7, DIGIT_TPL_8, DIGIT_TPL_9,
];

/// Returns the built-in halo-masked canonical PoE 2 `0..=9` digit templates (calibrated at 1440p).
pub fn default_wallet_digit_templates() -> Vec<WalletDigitTemplate> {
    DEFAULT_DIGIT_TEMPLATES
        .iter()
        .enumerate()
        .map(|(digit, &(w, h, data))| {
            let gray = GrayImage::from_raw(w, h, data.to_vec()).expect("valid digit template");
            WalletDigitTemplate {
                digit: digit as u8,
                gray,
            }
        })
        .collect()
}

/// Diagnostic-only grayscale normalized cross-correlation over one badge ROI crop.
/// Returns `None` when no glyph clears the threshold, when a near-tie digit is ambiguous,
/// or when the assembled digits cannot form a positive count.
pub fn wallet_templates_cover_all_digits(templates: &[WalletDigitTemplate]) -> bool {
    (0..=9u8).all(|digit| templates.iter().any(|t| t.digit == digit))
}

pub fn match_wallet_stack_count(
    crop: &RgbImage,
    templates: &[WalletDigitTemplate],
) -> Option<WalletTemplateMatch> {
    if crop.width() < 2
        || crop.height() < 2
        || templates.is_empty()
        || !wallet_templates_cover_all_digits(templates)
    {
        return None;
    }
    match_wallet_stack_count_with_scales(crop, templates, &WALLET_TEMPLATE_SCALES)
}

/// Scale-aware template match supporting 960p/1080p/1440p/4K stack badges.
/// Runs matching against the halo-masked glyph image first, falling back to raw luma.
pub fn match_wallet_stack_count_scaled(
    crop: &RgbImage,
    templates: &[WalletDigitTemplate],
    scale_hint: Option<f32>,
) -> Option<WalletTemplateMatch> {
    if crop.width() < 2
        || crop.height() < 2
        || templates.is_empty()
        || !wallet_templates_cover_all_digits(templates)
    {
        return None;
    }
    let scales: [f32; 5] = match scale_hint {
        Some(s) if s.is_finite() && s > 0.2 => [0.86 * s, 0.94 * s, s, 1.06 * s, 1.14 * s],
        _ => [0.75, 0.90, 1.00, 1.10, 1.25],
    };
    let masked = mask_outlined_stack_digits(crop);
    match_wallet_stack_count_with_scales(&masked, templates, &scales)
        .or_else(|| match_wallet_stack_count_with_scales(crop, templates, &scales))
}

fn suppress_overlapping_hits(mut accepted: Vec<TemplateHit>) -> Vec<TemplateHit> {
    accepted.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut kept: Vec<TemplateHit> = Vec::new();
    for hit in accepted {
        if kept
            .iter()
            .any(|k| hit_overlap_fraction(k, &hit) > WALLET_TEMPLATE_OVERLAP_FRACTION)
        {
            continue;
        }
        kept.push(hit);
    }
    kept
}

#[cfg(test)]
fn match_wallet_stack_count_impl(
    crop: &RgbImage,
    templates: &[WalletDigitTemplate],
) -> Option<WalletTemplateMatch> {
    match_wallet_stack_count_with_scales(crop, templates, &WALLET_TEMPLATE_SCALES)
}

fn match_wallet_stack_count_with_scales(
    crop: &RgbImage,
    templates: &[WalletDigitTemplate],
    scales: &[f32],
) -> Option<WalletTemplateMatch> {
    let (cw, ch, gray) = luma_from_rgb(crop);
    let mut hits: Vec<TemplateHit> = Vec::new();

    for template in templates {
        let (sw, sh, src) = luma_from_gray(&template.gray);
        if sw < 2 || sh < 2 {
            continue;
        }
        for &scale in scales {
            let tw = ((sw as f32) * scale).round().max(1.0) as u32;
            let th = ((sh as f32) * scale).round().max(1.0) as u32;
            if tw > cw || th > ch {
                continue;
            }
            let scaled = resize_luma(&src, sw, sh, tw, th);
            let n = scaled.len() as f32;
            let mean_t = scaled.iter().sum::<f32>() / n;
            let centered: Vec<f32> = scaled.iter().map(|v| v - mean_t).collect();
            let t_var = centered.iter().map(|v| v * v).sum::<f32>();
            if t_var <= 1e-4 {
                continue;
            }
            let pos_w = cw - tw + 1;
            let pos_h = ch - th + 1;
            let mut scores = vec![0.0f32; (pos_w * pos_h) as usize];
            for y in 0..pos_h {
                for x in 0..pos_w {
                    scores[(y * pos_w + x) as usize] =
                        ncc_at(&gray, cw, x, y, &centered, tw, th, t_var);
                }
            }
            for y in 0..pos_h {
                for x in 0..pos_w {
                    let score = scores[(y * pos_w + x) as usize];
                    if score < WALLET_TEMPLATE_MIN_SCORE {
                        continue;
                    }
                    let mut is_max = true;
                    'nbr: for dy in -1i32..=1 {
                        for dx in -1i32..=1 {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            let nx = x as i32 + dx;
                            let ny = y as i32 + dy;
                            if nx < 0 || ny < 0 || nx >= pos_w as i32 || ny >= pos_h as i32 {
                                continue;
                            }
                            if scores[(ny as u32 * pos_w + nx as u32) as usize] > score {
                                is_max = false;
                                break 'nbr;
                            }
                        }
                    }
                    if is_max {
                        hits.push(TemplateHit {
                            digit: template.digit,
                            x,
                            y,
                            w: tw,
                            h: th,
                            score,
                        });
                    }
                }
            }
        }
    }

    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    // Merge hits at the same glyph location. A close runner-up digit rejects the location.
    struct Cluster {
        best: TemplateHit,
        second_best: f32,
    }
    let mut clusters: Vec<Cluster> = Vec::new();
    for hit in hits {
        let (hx, hy) = hit.center();
        let mut found = None;
        for (i, cluster) in clusters.iter().enumerate() {
            let (cx, cy) = cluster.best.center();
            let near_x = (hx - cx).abs() <= hit.w.min(cluster.best.w) as f32 * 0.5;
            let near_y = (hy - cy).abs() <= hit.h.min(cluster.best.h) as f32 * 0.5;
            if near_x && near_y {
                found = Some(i);
                break;
            }
        }
        if let Some(i) = found {
            let cluster = &mut clusters[i];
            if hit.digit != cluster.best.digit {
                cluster.second_best = cluster.second_best.max(hit.score);
            }
        } else {
            clusters.push(Cluster {
                best: hit,
                second_best: 0.0,
            });
        }
    }

    let accepted: Vec<TemplateHit> = clusters
        .into_iter()
        .filter(|c| c.second_best <= 0.0 || c.best.score - c.second_best >= WALLET_TEMPLATE_AMBIGUITY_MARGIN)
        .map(|c| c.best)
        .collect();
    let mut kept = suppress_overlapping_hits(accepted);
    if kept.is_empty() || kept.len() > 5 {
        return None;
    }
    kept.sort_by_key(|h| h.x);
    for pair in kept.windows(2) {
        let prev = &pair[0];
        let cur = &pair[1];
        let (_, py) = prev.center();
        let (_, cy) = cur.center();
        if (py - cy).abs() > prev.h.max(cur.h) as f32 * 0.5 {
            return None;
        }
        let gap = cur.x as i32 - (prev.x + prev.w) as i32;
        if gap > (prev.w.min(cur.w) as i32 / 2).max(4) {
            return None;
        }
    }

    let mut digits = String::with_capacity(kept.len());
    let mut confidence = 0.0f32;
    for hit in &kept {
        digits.push((b'0' + hit.digit) as char);
        confidence += hit.score;
    }
    confidence /= kept.len() as f32;
    let qty = digits.parse::<u64>().ok().filter(|q| *q > 0)?;
    Some(WalletTemplateMatch {
        qty,
        digits,
        confidence,
    })
}

fn is_close_button_red([r, g, b]: [u8; 3]) -> bool {
    r > 105 && u16::from(r) > 2 * u16::from(g) && r > b.saturating_add(55)
}

fn exchange_ornament_score(img: &RgbImage, x: i32, y: i32, width: i32) -> usize {
    let step = (width / 400).max(1);
    let mut hits = 0;
    for dy in -6..=6 {
        for dx in -6..=6 {
            let px = x + dx * step;
            let py = y + dy * step;
            if px < 0 || py < 0 || px >= img.width() as i32 || py >= img.height() as i32 {
                continue;
            }
            let [r, g, b] = img.get_pixel(px as u32, py as u32).0;
            if b > 100 && b > r.saturating_add(40) && g > r.saturating_add(25) {
                hits += 1;
            }
        }
    }
    hits
}

/// Finds the exchange panel in a game-client image using the close button and the two
/// blue ornaments beside the title. Their separation gives the scale even when the
/// panel shifts to make room for the inventory.
pub fn find_exchange_panel(img: &RgbImage) -> Option<ScreenRect> {
    find_exchange_panel_in_header(img, img.height() as i32)
}

/// Accepts the top quarter of a client without needing to capture the rest of it.
pub(crate) fn find_exchange_panel_in_header(img: &RgbImage, client_height: i32) -> Option<ScreenRect> {
    let w = img.width() as i32;
    let h = client_height;
    let mut best = None;
    let mut best_score = 0;
    let step = (h / 360).max(1);
    for y in (0..(h / 4).min(img.height() as i32)).step_by(step as usize) {
        for x in (h / 2..w).step_by(step as usize) {
            if !is_close_button_red(img.get_pixel(x as u32, y as u32).0) {
                continue;
            }
            // The panel occupies most of the client height. Check nearby scales
            // so we can fit the header at different resolutions and UI sizes.
            for width_percent in 61..=86 {
                let width = h * width_percent / 100;
                let panel_h = (width as f32 / PANEL_ASPECT_W_OVER_H).round() as i32;
                let left = x - width * 965 / 1000;
                let top = y - width * 36 / 1000;
                let ornament_y = y - width * 7 / 1000;
                let panel = ScreenRect::new(left, top, width, panel_h);
                if panel != panel.clamp_to(img.width(), h as u32) {
                    continue;
                }
                let left_score = exchange_ornament_score(img, left + width * 294 / 1000, ornament_y, width);
                if left_score < 20 {
                    continue;
                }
                let right_score = exchange_ornament_score(img, left + width * 706 / 1000, ornament_y, width);
                let score = left_score.min(right_score);
                if score >= 20 && score > best_score {
                    best_score = score;
                    best = Some(panel);
                }
            }
        }
    }
    best
}

/// Also accepts tightly cropped exchange fixtures and manually calibrated panel images.
pub fn anchor_from_image(img: &RgbImage) -> ScreenRect {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w <= 0 || h <= 0 {
        return ScreenRect::default();
    }
    if let Some(panel) = find_exchange_panel(img) {
        return panel;
    }
    if !has_exchange_panel_header(img) {
        return ScreenRect::default();
    }
    let panel_h = if w as f32 / h as f32 <= 1.15 {
        h
    } else {
        // The older ratio capture ends partway down the panel.
        (w as f32 / PANEL_ASPECT_W_OVER_H).round() as i32
    };
    ScreenRect::new(0, 0, w, panel_h)
}

/// Checks that a crop still contains the exchange at the cached position.
pub(crate) fn has_exchange_panel_header(img: &RgbImage) -> bool {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let close_x = w * 969 / 1000;
    let sample_radius = (w / 42).max(1);
    let close_red_hits = (0..(w * 55 / 1000).min(h))
        .step_by(2)
        .flat_map(|y| ((close_x - sample_radius).max(0)..(close_x + sample_radius).min(w))
            .step_by(2)
            .map(move |x| (x, y)))
        .filter(|&(x, y)| is_close_button_red(img.get_pixel(x as u32, y as u32).0))
        .count();
    close_red_hits >= 6 && [20, 28].into_iter().any(|y| {
        exchange_ornament_score(img, w * 294 / 1000, w * y / 1000, w) >= 20
            && exchange_ornament_score(img, w * 706 / 1000, w * y / 1000, w) >= 20
    })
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

/// Crop the centered Alt tooltip, which can open above or below the Market Ratio label.
pub fn alt_tooltip_rect(anchor: ScreenRect) -> ScreenRect {
    let w = anchor.w as f32;
    ScreenRect::new(
        anchor.x + (0.375 * w).round() as i32,
        anchor.y + (0.065 * w).round() as i32,
        (0.275 * w).round() as i32,
        (0.570 * w).round() as i32,
    )
}

fn pixel_luma(rgb: [u8; 3]) -> f32 {
    0.299 * (rgb[0] as f32) + 0.587 * (rgb[1] as f32) + 0.114 * (rgb[2] as f32)
}

/// Detects when PoE 2's centered Alt Market Ratio tooltip (`AVAILABLE TRADES` / `COMPETING TRADES`)
/// overlaps the Currency Exchange panel (covering Slots 1-6 as seen in `tests/fixtures/ratio.png`),
/// allowing slot diffing to pause cleanly with zero phantom clears!
pub fn detect_alt_tooltip_overlap(img: &RgbImage) -> bool {
    has_alt_tooltip_overlap(img, anchor_from_image(img))
}

pub(crate) fn has_alt_tooltip_overlap(img: &RgbImage, anchor: ScreenRect) -> bool {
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
    ocr: Option<&mut OcrEngine>,
) -> ParsedExchangeFrame {
    parse_anchored_exchange_frame(img, anchor_from_image(img), registry, ocr)
}

pub(crate) fn parse_anchored_exchange_frame(
    img: &RgbImage,
    anchor: ScreenRect,
    registry: &IconHashRegistry,
    mut ocr: Option<&mut OcrEngine>,
) -> ParsedExchangeFrame {
    let alt_tooltip_active = has_alt_tooltip_overlap(img, anchor);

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

    let mut slots: Vec<ObservedSlot> = Vec::with_capacity(10);
    let mut active_indices: Vec<usize> = Vec::new();

    // Pass 1: fast visual classification + icon pHash for all 10 slots (0 OCR calls).
    for slot_index in 0..10 {
        let cell = slot_cell_rect(anchor, slot_index);
        let cell_clamped = cell.clamp_to(img.width(), img.height());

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
        let buy_crop = slot_buying_icon_rect(cell).crop_from(img);
        let sell_crop = slot_selling_icon_rect(cell).crop_from(img);

        let buying_desaturated = buy_crop.as_ref().map(is_desaturated_icon).unwrap_or(false);
        let selling_desaturated = sell_crop.as_ref().map(is_desaturated_icon).unwrap_or(false);

        let status = classify_slot_status_visual(&visuals, buying_desaturated, selling_desaturated);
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

        active_indices.push(slot_index);
        slots.push(ObservedSlot {
            slot_index,
            status,
            want_asset,
            have_asset,
            want_icon_hash,
            have_icon_hash,
            buying_desaturated,
            selling_desaturated,
            want_total: None,
            have_total: None,
            received_qty: if buying_desaturated { Some(0) } else { None },
            leftover_qty: if selling_desaturated { Some(0) } else { None },
            raw_ocr: None,
        });
    }

    // Pass 2: batched direct CTC recognition for all active slots (0 DBNet calls in the hot path!).
    let mut active_slot_count = active_indices.len();
    if let Some(engine) = ocr.as_deref_mut() {
        if !active_indices.is_empty() {
            let mut status_crops: Vec<RgbImage> = Vec::with_capacity(active_indices.len());
            let mut status_slots: Vec<usize> = Vec::with_capacity(active_indices.len());

            enum DigitField {
                WantTotal,
                HaveTotal,
                ReceivedQty,
                LeftoverQty,
            }
            let mut digit_crops: Vec<RgbImage> = Vec::with_capacity(active_indices.len() * 4);
            let mut digit_meta: Vec<(usize, DigitField)> =
                Vec::with_capacity(active_indices.len() * 4);

            let pad_trim = |raw: &RgbImage| -> Option<RgbImage> {
                let masked = mask_poe_digits(raw);
                trim_foreground_padded(&masked, 6)
            };

            for &slot_index in &active_indices {
                let cell = slot_cell_rect(anchor, slot_index);
                if let Some(sc) = slot_status_rect(cell).crop_from(img) {
                    status_slots.push(slot_index);
                    status_crops.push(sc);
                }

                let center = slot_center_rect(cell);
                let cw = center.w as f32;
                let ch = center.h as f32;
                let want_sub = ScreenRect::new(
                    center.x + (0.04 * cw).round() as i32,
                    center.y + (0.04 * ch).round() as i32,
                    (0.40 * cw).round() as i32,
                    (0.51 * ch).round() as i32,
                );
                let have_sub = ScreenRect::new(
                    center.x + (0.56 * cw).round() as i32,
                    center.y + (0.04 * ch).round() as i32,
                    (0.40 * cw).round() as i32,
                    (0.51 * ch).round() as i32,
                );
                if let Some(sub) = want_sub.crop_from(img).and_then(|c| pad_trim(&c)) {
                    digit_meta.push((slot_index, DigitField::WantTotal));
                    digit_crops.push(sub);
                }
                if let Some(sub) = have_sub.crop_from(img).and_then(|c| pad_trim(&c)) {
                    digit_meta.push((slot_index, DigitField::HaveTotal));
                    digit_crops.push(sub);
                }

                if !slots[slot_index].buying_desaturated {
                    if let Some(qc) = slot_buying_qty_rect(cell).crop_from(img) {
                        let masked = mask_outlined_stack_digits(&qc);
                        digit_meta.push((slot_index, DigitField::ReceivedQty));
                        digit_crops.push(masked);
                    }
                }
                if !slots[slot_index].selling_desaturated {
                    if let Some(qc) = slot_selling_qty_rect(cell).crop_from(img) {
                        let masked = mask_outlined_stack_digits(&qc);
                        digit_meta.push((slot_index, DigitField::LeftoverQty));
                        digit_crops.push(masked);
                    }
                }
            }

            let mut ocr_saw_status = [false; 10];
            let mut raw_parts: Vec<Vec<String>> = vec![Vec::new(); 10];

            if let Ok(status_res) = engine.recognize_line_crops(&status_crops, false) {
                for (&slot_index, (txt, _)) in status_slots.iter().zip(status_res.into_iter()) {
                    if let Some(ocr_status) = classify_slot_status_ocr(&txt) {
                        slots[slot_index].status = ocr_status;
                        ocr_saw_status[slot_index] = true;
                    }
                    if !txt.trim().is_empty() {
                        raw_parts[slot_index].push(txt);
                    }
                }
            }

            if let Ok(digit_res) = engine.recognize_stack_counts_batched(&digit_crops) {
                for ((slot_index, field), val) in digit_meta.into_iter().zip(digit_res.into_iter())
                {
                    if let Some(v) = val {
                        match field {
                            DigitField::WantTotal => {
                                slots[slot_index].want_total = Some(v);
                                raw_parts[slot_index].push(format!("wt:{v}"));
                            }
                            DigitField::HaveTotal => {
                                slots[slot_index].have_total = Some(v);
                                raw_parts[slot_index].push(format!("ht:{v}"));
                            }
                            DigitField::ReceivedQty => {
                                slots[slot_index].received_qty = Some(v);
                                raw_parts[slot_index].push(format!("buy:{v}"));
                            }
                            DigitField::LeftoverQty => {
                                slots[slot_index].leftover_qty = Some(v);
                                raw_parts[slot_index].push(format!("sell:{v}"));
                            }
                        }
                    }
                }
            }

            // Targeted DBNet fallback only for slots whose direct batched totals missed.
            for &slot_index in &active_indices {
                if slots[slot_index].want_total.is_none() || slots[slot_index].have_total.is_none()
                {
                    let cell = slot_cell_rect(anchor, slot_index);
                    if let Some(center_crop) = slot_center_rect(cell).crop_from(img) {
                        if let Some((txt, boxes)) = ocr_text_joined(engine, &center_crop, 1.5) {
                            let (wt, ht) = parse_center_totals(&boxes, center_crop.height() as i32);
                            if slots[slot_index].want_total.is_none() {
                                slots[slot_index].want_total = wt;
                            }
                            if slots[slot_index].have_total.is_none() {
                                slots[slot_index].have_total = ht;
                            }
                            raw_parts[slot_index].push(txt);
                        }
                    }
                }

                if !raw_parts[slot_index].is_empty() {
                    slots[slot_index].raw_ocr = Some(raw_parts[slot_index].join(" | "));
                }

                if !ocr_saw_status[slot_index]
                    && slots[slot_index].want_total.is_none()
                    && slots[slot_index].have_total.is_none()
                    && slots[slot_index].want_asset.is_none()
                    && slots[slot_index].have_asset.is_none()
                {
                    active_slot_count = active_slot_count.saturating_sub(1);
                    slots[slot_index] = ObservedSlot {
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
                    };
                }
            }
        }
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
            | "lesser essences"
            | "greater essences"
            | "perfect essences"
            | "essences"
            | "corrupted essences"
            | "liquid emotions"
            | "catalysts"
            | "omens"
            | "reliquary keys"
            | "ultimatum"
            | "relics"
            | "fragments"
            | "delirium"
            | "breach"
            | "abyss"
            | "atziri's temple"
            | "runes"
            | "greater runes"
            | "ritual"
            | "soul cores"
            | "idols"
            | "uncut gems"
            | "uncut support gems"
            | "uncut reservation gems"
            | "uncut skill gems"
            | "fluxes"
            | "alloys"
            | "lineage support gems"
            | "expedition"
            | "gems"
            | "conquerors"
            | "all"
            | "owned"
            | "i have"
            | "i want"
            | "type keywords here..."
            | "type keywords here"
            | "use"
            | "edit"
            | "export"
            | "import"
    ) || low.replace(' ', "").starts_with("typekeywords")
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
    alpha_cnt >= 4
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

/// Merges `I Have` wallet scan candidates collected across multiple scrolled captures.
/// Picks the highest-confidence observation per `asset_id`, breaking near-ties within `0.03`
/// by majority vote / median `detected_qty` (preferring non-fallback counts > 1 over `1`).
pub fn merge_wallet_scan_frames(frames: &[Vec<WalletSeedCandidate>]) -> Vec<WalletSeedCandidate> {
    let mut by_asset: HashMap<String, Vec<&WalletSeedCandidate>> = HashMap::new();
    for frame in frames {
        for cand in frame {
            by_asset
                .entry(cand.asset_id.clone())
                .or_default()
                .push(cand);
        }
    }

    let mut out: Vec<WalletSeedCandidate> = Vec::with_capacity(by_asset.len());
    for (_, group) in by_asset {
        let best_conf = group
            .iter()
            .map(|c| c.confidence)
            .fold(f32::NEG_INFINITY, f32::max);
        let mut contenders: Vec<&WalletSeedCandidate> = group
            .into_iter()
            .filter(|c| best_conf - c.confidence <= 0.03)
            .collect();

        // Majority vote over detected_qty among near-tie contenders; prefer > 1 over fallback 1.
        let mut counts: HashMap<u64, usize> = HashMap::new();
        for c in &contenders {
            *counts.entry(c.detected_qty).or_insert(0) += 1;
        }
        contenders.sort_by(|a, b| {
            let ca = counts.get(&a.detected_qty).copied().unwrap_or(0);
            let cb = counts.get(&b.detected_qty).copied().unwrap_or(0);
            cb.cmp(&ca)
                .then_with(|| (b.detected_qty > 1).cmp(&(a.detected_qty > 1)))
                .then_with(|| {
                    b.confidence
                        .partial_cmp(&a.confidence)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.detected_qty.cmp(&b.detected_qty))
        });

        // If every contender has a distinct qty (no majority), pick the median qty.
        let chosen = if counts.values().all(|&n| n == 1) && contenders.len() >= 3 {
            let mut qtys: Vec<u64> = contenders.iter().map(|c| c.detected_qty).collect();
            qtys.sort_unstable();
            let median_qty = qtys[qtys.len() / 2];
            contenders
                .iter()
                .copied()
                .find(|c| c.detected_qty == median_qty)
                .unwrap_or(contenders[0])
        } else {
            contenders[0]
        };

        out.push(chosen.clone());
    }

    out.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    out
}

/// Computes a compact 48x64 Rec.601 grayscale thumbnail of the detected `I Have` slate viewport
/// for fast (<1ms) scroll-motion and keyframe-change detection without running OCR every frame.
pub fn viewport_thumbnail_luma(img: &RgbImage) -> Option<Vec<u8>> {
    let vp = detect_ihave_viewport(img);
    if !vp.is_valid() || vp.w < 120 || vp.h < 120 {
        return None;
    }
    let inset_x = (vp.x + 4).clamp(0, img.width().saturating_sub(1) as i32);
    let inset_y = (vp.y + 4).clamp(0, img.height().saturating_sub(1) as i32);
    let inner_w = (vp.w - 8).max(16).min(img.width() as i32 - inset_x);
    let inner_h = (vp.h - 8).max(16).min(img.height() as i32 - inset_y);
    if inner_w < 16 || inner_h < 16 {
        return None;
    }

    const TW: usize = 48;
    const TH: usize = 64;
    let mut out = Vec::with_capacity(TW * TH);
    for ty in 0..TH {
        let sy = (inset_y as usize) + (ty * (inner_h as usize)) / TH;
        let py = (sy as u32).min(img.height() - 1);
        for tx in 0..TW {
            let sx = (inset_x as usize) + (tx * (inner_w as usize)) / TW;
            let px = (sx as u32).min(img.width() - 1);
            let [r, g, b] = img.get_pixel(px, py).0;
            let luma = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32).round() as u8;
            out.push(luma);
        }
    }
    Some(out)
}

/// Mean absolute pixel difference (`0.0..=255.0`) between two viewport thumbnails.
pub fn thumbnail_mean_abs_diff(a: &[u8], b: &[u8]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 255.0;
    }
    let sum: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| x.abs_diff(y) as u64)
        .sum();
    (sum as f32) / (a.len() as f32)
}

/// Raw OCR cards of the `I Have` picker in reading order (rows top-down, columns left-right).
/// Duplicate or merged detections are kept: scoring needs to see them, `scan_i_have_picker`
/// collapses them by asset id.
struct ScannedWalletCard {
    top: i32,
    left_x: i32,
    candidate: WalletSeedCandidate,
    ctc_qty: Option<u64>,
    template: Option<WalletTemplateMatch>,
    roi_present: bool,
}

pub fn scan_i_have_picker_cards(
    img: &RgbImage,
    engine: &mut OcrEngine,
) -> Vec<WalletSeedCandidate> {
    let default_tpls = default_wallet_digit_templates();
    scan_i_have_picker_cards_inner(img, engine, Some(&default_tpls), true)
        .into_iter()
        .map(|card| card.candidate)
        .collect()
}

pub fn scan_i_have_picker_cards_diagnostic(
    img: &RgbImage,
    engine: &mut OcrEngine,
    templates: &[WalletDigitTemplate],
) -> Vec<WalletCardDiagnostic> {
    let usable = Some(templates).filter(|t| wallet_templates_cover_all_digits(t));
    scan_i_have_picker_cards_inner(img, engine, usable, false)
        .into_iter()
        .map(|card| {
            let ScannedWalletCard {
                candidate,
                ctc_qty,
                template,
                roi_present,
                ..
            } = card;
            let (template_qty, template_confidence, template_digits) = match template {
                Some(m) => (Some(m.qty), Some(m.confidence), Some(m.digits)),
                None => (None, None, None),
            };
            WalletCardDiagnostic {
                display_name: candidate.display_name,
                ctc_qty,
                detected_qty: candidate.detected_qty,
                confidence: candidate.confidence,
                template_qty,
                template_confidence,
                template_digits,
                roi_present,
            }
        })
        .collect()
}

/// Automatically locates the 3-column slate card viewport inside the `I Have` picker modal.
/// Supports full-screen 16:9 / ultrawide captures (`ihave.jpg`, `ihave1.png`, 1080p) as well as
/// tightly cropped modal screenshots (`ihave2.png`).
pub fn detect_ihave_viewport(img: &RgbImage) -> ScreenRect {
    let w = img.width();
    let h = img.height();
    let wf = w as f32;
    let hf = h as f32;
    let aspect = wf / hf.max(1.0);
    let u = (hf * (16.0 / 9.0)).min(wf);
    let ox = ((wf - u) * 0.5).max(0.0);

    // Column mean luma and chroma across y in [0.18, 0.78] * h
    let y0 = (hf * 0.18).round() as u32;
    let y1 = ((hf * 0.78).round() as u32).min(h).max(y0 + 1);
    let step_y = ((y1 - y0) / 48).max(4);
    let mut col_luma = vec![0.0f32; w as usize];
    let mut col_chroma = vec![0.0f32; w as usize];
    let mut ys_cnt = 0usize;
    let mut yy = y0;
    while yy < y1 {
        for x in 0..w {
            let [r, g, b] = img.get_pixel(x, yy).0;
            col_luma[x as usize] += 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
            col_chroma[x as usize] += (r.max(g).max(b) - r.min(g).min(b)) as f32;
        }
        ys_cnt += 1;
        yy += step_y;
    }
    let inv_ys = 1.0 / (ys_cnt.max(1) as f32);
    for x in 0..w as usize {
        col_luma[x] *= inv_ys;
        col_chroma[x] *= inv_ys;
    }

    let (left_seam, right_seam) = if aspect <= 1.32 {
        // Left vertical seam separating category sidebar from card slate viewport
        let left_min_x = (wf * 0.14).round() as usize;
        let left_max_x = ((wf * 0.34).round() as usize).min(w.saturating_sub(48) as usize);
        let mut best_left: Option<(usize, f32)> = None;
        for x in left_min_x..left_max_x {
            if col_luma[x] >= 38.0 {
                continue;
            }
            let r0 = (x + 8).min(w as usize);
            let r1 = (x + 44).min(w as usize);
            if r1 <= r0 {
                continue;
            }
            let mean_l: f32 = col_luma[r0..r1].iter().sum::<f32>() / (r1 - r0) as f32;
            let mean_c: f32 = col_chroma[r0..r1].iter().sum::<f32>() / (r1 - r0) as f32;
            if mean_l > 48.0 && mean_c < 24.0 {
                if best_left.map(|(_, bl)| col_luma[x] < bl).unwrap_or(true) {
                    best_left = Some((x, col_luma[x]));
                }
            }
        }
        let ls = best_left
            .map(|(x, _)| x as i32)
            .unwrap_or_else(|| (wf * 0.215).round() as i32);

        let rx0 = ((wf * 0.92).round() as usize).min(w as usize);
        let mut found: Option<(usize, f32)> = None;
        for x in rx0..w as usize {
            if col_luma[x] < 32.0 && found.map(|(_, bl)| col_luma[x] < bl).unwrap_or(true) {
                found = Some((x, col_luma[x]));
            }
        }
        let rs = found.map(|(x, _)| x as i32).unwrap_or(w as i32 - 4);
        (ls, rs)
    } else {
        // Position-independent fullscreen detector (handles centered & left-shifted I Have windows).
        let ry_lo = (hf * 0.05).round() as u32;
        let ry_hi = ((hf * 0.16).round() as u32).min(h);
        let mut red_xs: Vec<u32> = Vec::new();
        for y in ry_lo..ry_hi {
            for x in 0..w {
                let [r, g, b] = img.get_pixel(x, y).0;
                if r > 105 && (r as u16) > (g as u16) * 2 && r > b.saturating_add(60) {
                    red_xs.push(x);
                }
            }
        }
        red_xs.sort_unstable();
        let mut red_x_centers: Vec<f32> = Vec::new();
        let mut i = 0usize;
        while i < red_xs.len() {
            let start = i;
            let mut sum = red_xs[i] as f64;
            let mut prev = red_xs[i];
            i += 1;
            while i < red_xs.len() && red_xs[i] <= prev + 20 {
                sum += red_xs[i] as f64;
                prev = red_xs[i];
                i += 1;
            }
            let cnt = i - start;
            let x_span = prev - red_xs[start];
            if (15..=220).contains(&cnt) && x_span <= 32 {
                red_x_centers.push((sum / cnt as f64) as f32);
            }
        }

        let w_min = (hf * 0.58).round() as usize;
        let w_max = (hf * 0.78).round() as usize;
        let l_min = (wf * 0.08).round() as usize;
        let l_max = (w as usize)
            .saturating_sub(w_min + 8)
            .min((wf * 0.65).round() as usize);
        let red_tol = (hf * 0.035).round();

        let mut best_pair: Option<(usize, usize, f32)> = None;
        for lx in l_min..l_max {
            if col_luma[lx] >= 38.0 {
                continue;
            }
            let r0 = (lx + 8).min(w as usize);
            let r1 = (lx + 44).min(w as usize);
            if r1 <= r0 {
                continue;
            }
            let rl: f32 = col_luma[r0..r1].iter().sum::<f32>() / (r1 - r0) as f32;
            let rc: f32 = col_chroma[r0..r1].iter().sum::<f32>() / (r1 - r0) as f32;
            if rl <= 45.0 || rc >= 24.0 {
                continue;
            }

            let rx_lo = (lx + w_min).min(w.saturating_sub(2) as usize);
            let rx_hi = (lx + w_max).min(w.saturating_sub(2) as usize);
            if rx_hi < rx_lo {
                continue;
            }

            let mut best_rx: Option<(usize, f32, bool)> = None;
            for rx in rx_lo..=rx_hi {
                if col_luma[rx] < 32.0 {
                    let has_red = red_x_centers
                        .iter()
                        .any(|&rcx| (rcx - rx as f32).abs() <= red_tol);
                    let sc_r = (if has_red { 50.0 } else { 0.0 }) + (32.0 - col_luma[rx]);
                    if best_rx.map(|(_, br, _)| sc_r > br).unwrap_or(true) {
                        best_rx = Some((rx, sc_r, has_red));
                    }
                }
            }
            let Some((rx, _, has_red)) = best_rx else {
                continue;
            };

            let int_lo = (lx + 24).min(rx);
            let int_hi = rx.saturating_sub(24).max(int_lo);
            if int_hi <= int_lo {
                continue;
            }
            let int_len = (int_hi - int_lo) as f32;
            let int_l: f32 = col_luma[int_lo..int_hi].iter().sum::<f32>() / int_len;
            let int_c: f32 = col_chroma[int_lo..int_hi].iter().sum::<f32>() / int_len;
            if int_c > 26.0 || int_l < 35.0 || int_l > 95.0 {
                continue;
            }

            let sb_x0 = lx.saturating_sub((hf * 0.14).round() as usize);
            let sb_x1 = lx.saturating_sub(8).max(sb_x0 + 4).min(w as usize);
            let sb_len = (sb_x1 - sb_x0).max(1) as f32;
            let sb_l: f32 = col_luma[sb_x0..sb_x1].iter().sum::<f32>() / sb_len;
            let sb_c: f32 = col_chroma[sb_x0..sb_x1].iter().sum::<f32>() / sb_len;
            let sb_ok = (34.0..=90.0).contains(&sb_l) && sb_c < 22.0;

            let ob_x0 = lx.saturating_sub((hf * 0.19).round() as usize);
            let ob_x1 = lx
                .saturating_sub((hf * 0.14).round() as usize)
                .max(ob_x0 + 1)
                .min(w as usize);
            let has_outer_left = col_luma[ob_x0..ob_x1]
                .iter()
                .copied()
                .fold(f32::INFINITY, f32::min)
                < 34.0;

            let w_ratio = (rx - lx) as f32 / hf.max(1.0);
            let width_pen = (w_ratio - 0.668).abs() * 80.0;
            let score = (if has_red { 60.0 } else { 0.0 })
                + (if sb_ok { 35.0 } else { 0.0 })
                + (if has_outer_left { 20.0 } else { 0.0 })
                + (38.0 - col_luma[lx])
                + 0.5 * (32.0 - col_luma[rx])
                - 1.2 * int_c
                - width_pen;

            if best_pair.map(|(_, _, bs)| score > bs).unwrap_or(true) {
                best_pair = Some((lx, rx, score));
            }
        }

        if let Some((lx, rx, _)) = best_pair {
            (lx as i32, rx as i32)
        } else {
            (
                (ox + u * 0.192).round() as i32,
                (ox + u * 0.568).round() as i32,
            )
        }
    };

    let right_seam = right_seam.max(left_seam + 80).min(w as i32);

    // Top horizontal seam separating "I HAVE" title bar from scrollable slate viewport
    let sx0 = (left_seam + 20).clamp(0, w.saturating_sub(1) as i32) as u32;
    let sx1 = (right_seam - 20).clamp(sx0 as i32 + 1, w as i32) as u32;
    let step_x = ((sx1 - sx0) / 48).max(4);
    let max_top_y = ((hf * 0.22).round() as u32).min(h);
    let mut row_luma = vec![0.0f32; max_top_y as usize];
    for y in 0..max_top_y {
        let mut sum = 0.0f32;
        let mut cnt = 0usize;
        let mut x = sx0;
        while x < sx1 {
            let [r, g, b] = img.get_pixel(x, y).0;
            sum += 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
            cnt += 1;
            x += step_x;
        }
        row_luma[y as usize] = sum / (cnt.max(1) as f32);
    }

    // Pick the FIRST dark horizontal frame seam separating the "I HAVE" title bar from the slate viewport.
    let mut top_y: Option<i32> = None;
    let top_search_start = if aspect <= 1.32 {
        (hf * 0.015).round() as usize
    } else {
        (hf * 0.055).round() as usize
    };
    let top_search_end = max_top_y.saturating_sub(10) as usize;
    for y in top_search_start..top_search_end {
        if row_luma[y] < 38.0 {
            let b_end = (y + 10).min(max_top_y as usize);
            let below = row_luma[y + 4..b_end].iter().sum::<f32>() / (b_end - (y + 4)) as f32;
            if below > 46.0 {
                top_y = Some(y as i32);
                break;
            }
        }
    }
    let top_y = top_y.unwrap_or_else(|| {
        if aspect <= 1.32 {
            (hf * 0.03).round() as i32
        } else {
            (hf * 0.115).round() as i32
        }
    });

    let vp_x = left_seam + 6;
    let vp_w = (right_seam - left_seam - 12).max(64);
    let vp_y = (top_y + 2).min(h as i32 - 32).max(0);
    // Stop cleanly above the dark "Type keywords here..." search box.
    let cx0 = (vp_x + (vp_w as f32 * 0.20).round() as i32).clamp(0, w.saturating_sub(1) as i32) as u32;
    let cx1 = (vp_x + (vp_w as f32 * 0.75).round() as i32).clamp(cx0 as i32 + 1, w as i32) as u32;
    let cstep_x = ((cx1 - cx0) / 48).max(4);
    let b_lo = (vp_y + (vp_w as f32 * 1.02).round() as i32).clamp(0, h as i32) as u32;
    let b_hi = (vp_y + (vp_w as f32 * 1.24).round() as i32).clamp(b_lo as i32, h as i32) as u32;
    let mut sbox_top: Option<i32> = None;
    let mut dark_run = 0usize;
    for y in b_lo..b_hi {
        let mut sum = 0.0f32;
        let mut cnt = 0usize;
        let mut x = cx0;
        while x < cx1 {
            let [r, g, b] = img.get_pixel(x, y).0;
            sum += 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
            cnt += 1;
            x += cstep_x;
        }
        let mean_y = sum / (cnt.max(1) as f32);
        if mean_y < 28.0 {
            dark_run += 1;
            if dark_run >= 10 {
                sbox_top = Some((y as usize + 1 - dark_run) as i32);
                break;
            }
        } else {
            dark_run = 0;
        }
    }
    let sbox_margin = if aspect <= 1.32 { 0.020 } else { 0.028 };
    let vp_h = if let Some(sbox) = sbox_top {
        (sbox - (vp_w as f32 * sbox_margin).round() as i32 - vp_y)
            .clamp(64, (h as i32 - vp_y - 2).max(64))
    } else {
        ((vp_w as f32 * 1.11).round() as i32)
            .min(h as i32 - vp_y - 2)
            .max(64)
    };
    ScreenRect::new(vp_x, vp_y, vp_w, vp_h).clamp_to(w, h)
}

fn row_mean_luma(img: &RgbImage, y: i32, x0: i32, x1: i32) -> f32 {
    if y < 0 || y >= img.height() as i32 || x1 <= x0 {
        return 0.0;
    }
    let xs = x0.clamp(0, img.width() as i32 - 1) as u32;
    let xe = x1.clamp(xs as i32 + 1, img.width() as i32) as u32;
    let mut sum = 0.0f32;
    for x in xs..xe {
        let [r, g, b] = img.get_pixel(x, y as u32).0;
        sum += 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
    }
    sum / ((xe - xs).max(1) as f32)
}

fn col_mean_luma(img: &RgbImage, x: i32, y0: i32, y1: i32) -> f32 {
    if x < 0 || x >= img.width() as i32 || y1 <= y0 {
        return 0.0;
    }
    let ys = y0.clamp(0, img.height() as i32 - 1) as u32;
    let ye = y1.clamp(ys as i32 + 1, img.height() as i32) as u32;
    let mut sum = 0.0f32;
    for y in ys..ye {
        let [r, g, b] = img.get_pixel(x as u32, y).0;
        sum += 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
    }
    sum / ((ye - ys).max(1) as f32)
}

fn scan_i_have_picker_cards_inner(
    img: &RgbImage,
    engine: &mut OcrEngine,
    templates: Option<&[WalletDigitTemplate]>,
    allow_template_fallback: bool,
) -> Vec<ScannedWalletCard> {
    if img.width() < 64 || img.height() < 64 {
        return Vec::new();
    }

    let vp = detect_ihave_viewport(img);
    let Some(vp_crop) = vp.crop_from(img) else {
        return Vec::new();
    };
    let vp_w = vp_crop.width() as i32;
    let vp_h = vp_crop.height() as i32;

    let scale_s = ((vp.w as f32) / 962.0).clamp(0.45, 2.2);
    let card_w = (286.0 * scale_s).round().max(80.0) as i32;
    let card_h = (54.0 * scale_s).round().max(20.0) as i32;

    // Single DBNet + rec pass over the unified viewport (handles 3-col and centered 1-/2-col rows).
    let Ok(raw_boxes) = engine.scan_rgb(&vp_crop, 1.0) else {
        return Vec::new();
    };

    let mut qty_boxes: Vec<DetectedBox> = Vec::new();
    let mut name_boxes: Vec<DetectedBox> = Vec::new();

    for b in raw_boxes {
        let t = b.text.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().all(|c| c.is_ascii_digit() || c == ',') {
            qty_boxes.push(b);
            continue;
        }
        if is_all_caps_header(t) {
            continue;
        }
        if matches!(t, "II" | "III" | "IV" | "VI" | "ll" | "lll" | "Il" | "lI") {
            continue;
        }
        if t.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2 {
            name_boxes.push(b);
        }
    }

    if name_boxes.is_empty() {
        return Vec::new();
    }

    name_boxes.sort_by(|a, b| a.bbox[1].cmp(&b.bbox[1]).then_with(|| a.bbox[0].cmp(&b.bbox[0])));

    // 2D card clustering: group wrapped 2-line names belonging to the same card.
    struct CardCluster {
        min_x: i32,
        min_y: i32,
        max_y: i32,
        boxes: Vec<DetectedBox>,
    }
    let v_gap_max = (0.36 * card_h as f32).round().max(4.0) as i32;
    let h_merge_max = (1.06 * card_h as f32).round().max(18.0) as i32;
    let x_align_max = (0.24 * card_w as f32).round().max(16.0) as i32;

    let mut clusters: Vec<CardCluster> = Vec::new();
    for b in name_boxes {
        let mut target: Option<usize> = None;
        for (idx, c) in clusters.iter().enumerate() {
            let v_ok = b.bbox[1] >= c.min_y - 4
                && b.bbox[1] - c.max_y <= v_gap_max
                && b.bbox[3].max(c.max_y) - b.bbox[1].min(c.min_y) <= h_merge_max;
            let x_ok = (b.bbox[0] - c.min_x).abs() <= x_align_max;
            if v_ok && x_ok {
                target = Some(idx);
                break;
            }
        }
        if let Some(idx) = target {
            let c = &mut clusters[idx];
            c.min_x = c.min_x.min(b.bbox[0]);
            c.min_y = c.min_y.min(b.bbox[1]);
            c.max_y = c.max_y.max(b.bbox[3]);
            c.boxes.push(b);
        } else {
            clusters.push(CardCluster {
                min_x: b.bbox[0],
                min_y: b.bbox[1],
                max_y: b.bbox[3],
                boxes: vec![b],
            });
        }
    }

    struct PendingCard {
        card_top: i32,
        card_left: i32,
        name_x1: i32,
        asset_id: String,
        display_name: String,
        inline_qty: Option<u64>,
        avg_conf: f32,
        qty_crop: Option<RgbImage>,
        masked_idx: Option<usize>,
    }

    let badge_w = (0.72 * card_h as f32).round().max(18.0) as i32;
    let badge_h = (0.40 * card_h as f32).round().max(14.0) as i32;
    let snap_y_rad = (0.13 * card_h as f32).round().max(4.0) as i32;
    let snap_x_rad = (0.24 * card_h as f32).round().max(4.0) as i32;

    let mut pending: Vec<PendingCard> = Vec::with_capacity(clusters.len());
    let mut masked_badges: Vec<RgbImage> = Vec::with_capacity(clusters.len());

    for mut cluster in clusters {
        cluster
            .boxes
            .sort_by(|a, b| a.bbox[1].cmp(&b.bbox[1]).then_with(|| a.bbox[0].cmp(&b.bbox[0])));

        let mut name_parts: Vec<String> = Vec::new();
        let mut inline_qty: Option<u64> = None;
        let mut conf_sum = 0.0f32;
        let mut conf_cnt = 0usize;

        for b in &cluster.boxes {
            let (lead_qty, name_part) = split_leading_qty_and_name(b.text.trim());
            if lead_qty.is_some() && inline_qty.is_none() {
                inline_qty = lead_qty;
            }
            if !name_part.is_empty() {
                name_parts.push(name_part.to_string());
                conf_sum += b.confidence;
                conf_cnt += 1;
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

        let name_x1 = cluster.min_x;
        let name_y1 = cluster.min_y;
        let name_y2 = cluster.max_y;

        // Snap card_top onto the dark horizontal top border within a tight window around est_top
        // so neither the previous card's bottom text nor 1-line internal card text can hijack it.
        let est_top = ((name_y1 + name_y2) / 2) - (card_h / 2);
        let probe_x1 = (name_x1 + card_w / 2).min(vp_w);
        let max_top_y = (name_y1 - 2).min(vp_h - 3).min(est_top + snap_y_rad);
        let min_top_y = (est_top - snap_y_rad).max(2);
        let mut best_top: Option<(i32, f32)> = None;
        for y in min_top_y..=max_top_y {
            let above = row_mean_luma(&vp_crop, y - 2, name_x1, probe_x1);
            let cur = row_mean_luma(&vp_crop, y, name_x1, probe_x1);
            let below = row_mean_luma(&vp_crop, y + 2, name_x1, probe_x1);
            let diff = above - below;
            if above >= 66.0 && above <= 122.0 && below <= 78.0 && diff > 14.0 && cur <= above - 10.0 {
                let score = (above - cur) + diff;
                if best_top.map(|(_, bs)| score > bs).unwrap_or(true) {
                    best_top = Some((y, score));
                }
            }
        }
        let card_top = best_top
            .map(|(y, _)| y)
            .unwrap_or_else(|| est_top.max(0));

        // Guard against partially scrolled cards clipped at the viewport top/bottom edges.
        // The top scroll shadow extends ~0.30 * card_h below the viewport seam (`vp_y = 0`).
        let top_clip_margin = (0.30 * card_h as f32).round().max(8.0) as i32;
        if est_top < 0
            || (best_top.is_none() && name_y1 < (0.35 * card_h as f32).round() as i32)
            || card_top < top_clip_margin
        {
            continue;
        }
        if card_top + card_h > vp_h + 4 {
            continue;
        }

        // Snap card_left onto the outer 1px dark card frame (comparing slate gap at x-2 vs frame at x),
        // capping slate_l <= 108.0 so bright artwork inside the card (e.g. Verisium) never hijacks it.
        let est_left = name_x1 - (0.88 * card_h as f32).round() as i32;
        let py0 = (card_top + 4).max(0);
        let py1 = (card_top + card_h - 4).min(vp_h);
        let mut best_left: Option<(i32, f32)> = None;
        let mut first_hit_x: Option<i32> = None;
        for x in (est_left - snap_x_rad).max(2)..=(est_left + snap_x_rad).min(vp_w - 3) {
            if let Some(fx) = first_hit_x {
                if x > fx + 2 {
                    break;
                }
            }
            let slate_l = col_mean_luma(&vp_crop, x - 2, py0, py1);
            let border_l = col_mean_luma(&vp_crop, x, py0, py1);
            let diff = slate_l - border_l;
            let score = slate_l - 2.0 * border_l;
            if (56.0..=108.0).contains(&slate_l) && border_l <= 46.0 && diff > 16.0 {
                if first_hit_x.is_none() {
                    first_hit_x = Some(x);
                }
                if best_left.map(|(_, bs)| score > bs).unwrap_or(true) {
                    best_left = Some((x, score));
                }
            }
        }
        // Fallback for bright/hovered card borders (e.g. crimson Vaal Orb frame with border_l ~ 58)
        // that miss the strict <= 46.0 dark-border gate but still show a strong slate-to-frame drop.
        if best_left.is_none() {
            let mut fb_first_x: Option<i32> = None;
            for x in (est_left - snap_x_rad).max(2)..=(est_left + snap_x_rad).min(vp_w - 3) {
                if let Some(fx) = fb_first_x {
                    if x > fx + 2 {
                        break;
                    }
                }
                let slate_l = col_mean_luma(&vp_crop, x - 2, py0, py1);
                let border_l = col_mean_luma(&vp_crop, x, py0, py1);
                let diff = slate_l - border_l;
                let score = slate_l - 2.0 * border_l;
                if (56.0..=108.0).contains(&slate_l) && border_l <= 66.0 && diff > 20.0 {
                    if fb_first_x.is_none() {
                        fb_first_x = Some(x);
                    }
                    if best_left.map(|(_, bs)| score > bs).unwrap_or(true) {
                        best_left = Some((x, score));
                    }
                }
            }
        }
        let card_left = best_left.map(|(x, _)| x).unwrap_or_else(|| est_left.max(0));

        let top_inset = if card_h <= 40 { 0 } else { 1 };
        let qty_rect = ScreenRect::new(
            (card_left + 1).max(0),
            (card_top + top_inset).max(0),
            badge_w,
            badge_h,
        );
        let qty_crop = qty_rect.crop_from(&vp_crop);
        let masked_idx = if let Some(ref qc) = qty_crop {
            let idx = masked_badges.len();
            masked_badges.push(mask_outlined_stack_digits(qc));
            Some(idx)
        } else {
            None
        };

        let avg_conf = if conf_cnt > 0 {
            (conf_sum / (conf_cnt as f32)).clamp(0.4, 0.99)
        } else {
            0.75
        };

        pending.push(PendingCard {
            card_top,
            card_left,
            name_x1,
            asset_id,
            display_name,
            inline_qty,
            avg_conf,
            qty_crop,
            masked_idx,
        });
    }

    // One single batched digits-only CTC pass across all card stack badges.
    let badge_counts = engine
        .recognize_stack_counts_batched(&masked_badges)
        .unwrap_or_else(|_| vec![None; masked_badges.len()]);

    let mut cards: Vec<ScannedWalletCard> = Vec::with_capacity(pending.len());
    for pc in pending {
        let roi_present = pc.qty_crop.is_some();
        let ctc_qty = pc.masked_idx.and_then(|i| badge_counts.get(i).copied().flatten());
        let template_match = match (&pc.qty_crop, templates) {
            (Some(qc), Some(tpls)) => match_wallet_stack_count_scaled(qc, tpls, Some(scale_s)),
            _ => None,
        };

        let nearby_qty_boxes: Vec<DetectedBox> = qty_boxes
            .iter()
            .filter(|b| {
                b.bbox[0] >= pc.card_left - 4
                    && b.bbox[0] <= pc.name_x1 + 4
                    && b.bbox[1] >= pc.card_top - 4
                    && b.bbox[1] <= pc.card_top + card_h
            })
            .cloned()
            .collect();

        // Production hybrid consensus: canonical halo-masked PoE 2 font templates outperform
        // CJK CTC across all tested resolutions (1440p, cropped modal, and held-out 864p:
        // 75/82 exact with only 2 non-empty disagreements vs 57/82 raw CTC). Prefer templates
        // at >= 0.72, fall back to batched CTC, then lower-margin templates (>= 0.70).
        let mut detected_qty = if allow_template_fallback {
            template_match
                .as_ref()
                .filter(|m| m.confidence >= 0.72)
                .map(|m| m.qty)
                .or(ctc_qty)
                .or_else(|| {
                    template_match
                        .as_ref()
                        .filter(|m| m.confidence >= 0.70)
                        .map(|m| m.qty)
                })
        } else {
            ctc_qty
        };
        if detected_qty.is_none() {
            detected_qty = parse_uint_from_boxes(&nearby_qty_boxes)
                .or(pc.inline_qty)
                .filter(|q| *q > 0);
        }

        let (qty, confidence) = match detected_qty {
            Some(q) if q > 0 => (q, pc.avg_conf),
            _ => (1, (pc.avg_conf * 0.72).min(0.65)),
        };

        cards.push(ScannedWalletCard {
            top: pc.card_top,
            left_x: pc.card_left,
            candidate: WalletSeedCandidate {
                asset_id: pc.asset_id,
                display_name: pc.display_name,
                detected_qty: qty,
                confidence,
            },
            ctc_qty,
            template: template_match,
            roi_present,
        });
    }

    // Row-major ordering: card tops within 0.45 * card_h share a row, sorted left-to-right.
    let row_tol = (0.45 * card_h as f32).round().max(6.0) as i32;
    cards.sort_by_key(|card| card.top);
    let mut decorated: Vec<(usize, i32, ScannedWalletCard)> = Vec::with_capacity(cards.len());
    let mut row_idx = 0usize;
    let mut row_top = 0i32;
    for (i, card) in cards.into_iter().enumerate() {
        let top = card.top;
        let left_x = card.left_x;
        if i == 0 {
            row_top = top;
        } else if top - row_top > row_tol {
            row_top = top;
            row_idx += 1;
        }
        decorated.push((row_idx, left_x, card));
    }
    decorated.sort_by_key(|(row, left_x, _)| (*row, *left_x));
    decorated.into_iter().map(|(_, _, c)| c).collect()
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

#[cfg(test)]
mod wallet_template_tests {
    use super::*;
    use image::Luma;
    use std::path::PathBuf;

    #[test]
    fn exact_source_glyph_from_ihave2_matches_once() {
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("tests")
            .join("fixtures");
        let manifest: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(fixtures.join("ihave2.templates.json")).expect("template manifest"),
        )
        .expect("template manifest json");
        let mut chosen: Option<(u8, u32, u32, GrayImage)> = None;
        for item in manifest["templates"].as_array().expect("templates") {
            let digit = item["digit"].as_u64().expect("digit") as u8;
            if digit != 3 {
                continue;
            }
            let source_image = item["image"].as_str().expect("template image");
            let src = image::open(fixtures.join(source_image))
                .expect("template source image")
                .to_rgb8();
            let x = item["x"].as_u64().expect("x") as u32;
            let y = item["y"].as_u64().expect("y") as u32;
            let w = item["w"].as_u64().expect("w") as u32;
            let h = item["h"].as_u64().expect("h") as u32;
            let mut gray = GrayImage::new(w, h);
            for gy in 0..h {
                for gx in 0..w {
                    let [r, g, b] = src.get_pixel(x + gx, y + gy).0;
                    let luma =
                        (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32).round() as u8;
                    gray.put_pixel(gx, gy, Luma([luma]));
                }
            }
            chosen = Some((digit, x, y, gray));
            break;
        }
        let (digit, x, y, gray) = chosen.expect("source template for digit 3");
        let src = image::open(fixtures.join("ihave2.png"))
            .expect("ihave2.png")
            .to_rgb8();
        let crop = image::imageops::crop_imm(&src, x, y, gray.width(), gray.height()).to_image();
        let template = WalletDigitTemplate { digit, gray };
        let matched = match_wallet_stack_count_impl(&crop, &[template]).expect("source glyph match");
        assert_eq!(matched.qty, 3);
        assert_eq!(matched.digits, "3");
    }

    #[test]
    fn overlapping_hits_are_suppressed() {
        let first = TemplateHit { digit: 1, x: 2, y: 1, w: 5, h: 7, score: 0.9 };
        let second = TemplateHit { digit: 2, x: 5, y: 1, w: 5, h: 7, score: 0.8 };
        let kept = suppress_overlapping_hits(vec![second, first]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].digit, 1);
    }

    #[test]
    fn thumbnail_diff_and_scroll_frame_merge() {
        let a = vec![40u8; 48 * 64];
        let mut b = a.clone();
        assert_eq!(thumbnail_mean_abs_diff(&a, &b), 0.0);
        for px in b.iter_mut().take(48 * 32) {
            *px = 90;
        }
        let diff = thumbnail_mean_abs_diff(&a, &b);
        assert!((diff - 25.0).abs() < 0.01, "expected diff ~25.0, got {diff}");

        let f1 = vec![
            WalletSeedCandidate {
                asset_id: "vaal_orb".into(),
                display_name: "Vaal Orb".into(),
                detected_qty: 7,
                confidence: 0.96,
            },
            WalletSeedCandidate {
                asset_id: "chaos_orb".into(),
                display_name: "Chaos Orb".into(),
                detected_qty: 12,
                confidence: 0.98,
            },
        ];
        let f2 = vec![
            WalletSeedCandidate {
                asset_id: "vaal_orb".into(),
                display_name: "Vaal Orb".into(),
                detected_qty: 1,
                confidence: 0.65,
            },
            WalletSeedCandidate {
                asset_id: "verisium".into(),
                display_name: "Verisium".into(),
                detected_qty: 2443,
                confidence: 0.99,
            },
        ];
        let f3 = vec![WalletSeedCandidate {
            asset_id: "vaal_orb".into(),
            display_name: "Vaal Orb".into(),
            detected_qty: 7,
            confidence: 0.95,
        }];
        let merged = merge_wallet_scan_frames(&[f1, f2, f3]);
        assert_eq!(merged.len(), 3);
        let vaal = merged.iter().find(|c| c.asset_id == "vaal_orb").unwrap();
        assert_eq!(vaal.detected_qty, 7);
        let verisium = merged.iter().find(|c| c.asset_id == "verisium").unwrap();
        assert_eq!(verisium.detected_qty, 2443);
    }
}
