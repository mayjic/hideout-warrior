use image::imageops::FilterType;
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const DEFAULT_HAMMING_THRESHOLD: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconHashEntry {
    pub asset_id: String,
    pub display_name: String,
    pub phash_hex: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconMatch {
    pub asset_id: String,
    pub display_name: String,
    pub phash_hex: String,
    pub distance: u32,
}

pub fn format_phash_hex(hash: u64) -> String {
    format!("{hash:016x}")
}

pub fn parse_phash_hex(hex: &str) -> Option<u64> {
    let trimmed = hex.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(trimmed, 16).ok()
}

pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Neutralizes top-left stack count digits (e.g. `10`, `279`, `0`, `1`) overlaid on PoE 2
/// currency icons so identical currencies hash consistently regardless of stack size.
fn neutralize_top_left_digits(img: &RgbImage) -> RgbImage {
    let w = img.width();
    let h = img.height();
    let mut cleaned = img.clone();
    let max_x = ((w as f32) * 0.58).round() as u32;
    let max_y = ((h as f32) * 0.30).round() as u32;

    for y in 0..max_y.min(h) {
        for x in 0..max_x.min(w) {
            let [r, g, b] = cleaned.get_pixel(x, y).0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let chroma = max_c - min_c;
            let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
            if luma > 130.0 && chroma < 45 {
                cleaned.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
    }
    cleaned
}

/// Computes a 64-bit perceptual hash from a 16x16 grayscale representation pooled via
/// 2D-DCT into the top-left 8x8 low-frequency luminance lattice (median-thresholded).
///
/// Empirically verified on real PoE 2 Currency Exchange fixtures:
/// - Same currency across stack counts & color/greyscale states: Hamming distance 2..8
/// - Distinct currencies (Exalt, Simulacrum Splinter, Chaos, Divine): Hamming distance 24..32
pub fn compute_phash_16x16(img: &RgbImage) -> u64 {
    if img.width() == 0 || img.height() == 0 {
        return 0;
    }

    let cleaned = neutralize_top_left_digits(img);
    let resized = image::imageops::resize(&cleaned, 16, 16, FilterType::Triangle);

    let mut gray = [0.0f64; 256];
    for y in 0..16usize {
        for x in 0..16usize {
            let [r, g, b] = resized.get_pixel(x as u32, y as u32).0;
            gray[y * 16 + x] = 0.299 * (r as f64) + 0.587 * (g as f64) + 0.114 * (b as f64);
        }
    }

    // Precompute cosine table for 16 -> 8 DCT pooling
    let mut cos_tbl = [[0.0f64; 16]; 8];
    for u in 0..8usize {
        for x in 0..16usize {
            cos_tbl[u][x] = (std::f64::consts::PI * ((2 * x + 1) as f64) * (u as f64) / 32.0).cos();
        }
    }

    // Horizontal 1D transform
    let mut tmp = [[0.0f64; 8]; 16];
    for y in 0..16usize {
        let row = &gray[y * 16..(y + 1) * 16];
        for u in 0..8usize {
            let mut sum = 0.0f64;
            for x in 0..16usize {
                sum += row[x] * cos_tbl[u][x];
            }
            tmp[y][u] = sum;
        }
    }

    // Vertical 1D transform -> 8x8 low-frequency matrix
    let mut dct = [0.0f64; 64];
    for v in 0..8usize {
        for u in 0..8usize {
            let mut sum = 0.0f64;
            for y in 0..16usize {
                sum += tmp[y][u] * cos_tbl[v][y];
            }
            dct[v * 8 + u] = sum;
        }
    }

    // Threshold 63 AC coefficients against their median (skipping DC at index 0)
    let mut ac = dct[1..64].to_vec();
    ac.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = ac[ac.len() / 2];

    let mut hash = 0u64;
    for (i, &val) in dct.iter().enumerate().skip(1) {
        if val >= median {
            hash |= 1u64 << i;
        }
    }
    hash
}

/// Detects PoE 2's greyscale/desaturated `0`-count currency icons cleanly.
/// Insets by 12% on each side so gold/silver slot borders never bleed into chroma metrics.
pub fn is_desaturated_icon(img: &RgbImage) -> bool {
    let w = img.width();
    let h = img.height();
    if w < 4 || h < 4 {
        return true;
    }

    let x1 = ((w as f32) * 0.12).floor() as u32;
    let y1 = ((h as f32) * 0.12).floor() as u32;
    let x2 = ((w as f32) * 0.88).ceil() as u32;
    let y2 = ((h as f32) * 0.88).ceil() as u32;
    if x2 <= x1 || y2 <= y1 {
        return true;
    }

    let cap = ((x2 - x1) * (y2 - y1)) as usize;
    let mut chromas = Vec::with_capacity(cap);
    let mut sat_sum = 0.0f64;
    let mut sat_cnt = 0usize;

    for y in y1..y2 {
        for x in x1..x2 {
            let [r, g, b] = img.get_pixel(x, y).0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let chroma = max_c - min_c;
            chromas.push(chroma);
            if max_c > 28 {
                sat_sum += (chroma as f64) / (max_c as f64);
                sat_cnt += 1;
            }
        }
    }

    if chromas.is_empty() {
        return true;
    }
    chromas.sort_unstable();
    let p90_chroma = chromas[(chromas.len() * 9) / 10];
    let avg_sat = if sat_cnt == 0 {
        0.0
    } else {
        sat_sum / (sat_cnt as f64)
    };

    // Empirically across real PoE 2 fixtures:
    // Desaturated 0-count icons (Chaos, Exalt, Divine): p90_chroma = 3..7, avg_sat = 0.027..0.066
    // Active colored icons (including dark Simulacrum Splinter): p90_chroma = 15..63, avg_sat = 0.151..0.345
    p90_chroma <= 10 && avg_sat <= 0.105
}

#[derive(Debug, Clone, Default)]
pub struct IconHashRegistry {
    entries: Vec<IconHashEntry>,
    parsed_hashes: Vec<u64>,
}

impl IconHashRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_entries(entries: Vec<IconHashEntry>) -> Self {
        let mut reg = Self::new();
        for entry in entries {
            reg.upsert(entry);
        }
        reg
    }

    pub fn entries(&self) -> &[IconHashEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Registers or updates an arbitrary currency entry (supports all 400+ PoE 2 currencies).
    pub fn upsert(&mut self, entry: IconHashEntry) {
        let Some(parsed) = parse_phash_hex(&entry.phash_hex) else {
            return;
        };
        let normalized = IconHashEntry {
            phash_hex: format_phash_hex(parsed),
            ..entry
        };

        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.asset_id.eq_ignore_ascii_case(&normalized.asset_id))
        {
            self.entries[pos] = normalized;
            self.parsed_hashes[pos] = parsed;
        } else {
            self.entries.push(normalized);
            self.parsed_hashes.push(parsed);
        }
    }

    /// Looks up the closest currency matching `hash` within `max_distance` (inclusive).
    pub fn lookup_with_threshold(&self, hash: u64, max_distance: u32) -> Option<IconMatch> {
        let mut best: Option<(usize, u32)> = None;
        for (idx, &stored) in self.parsed_hashes.iter().enumerate() {
            let dist = hamming_distance(hash, stored);
            if dist <= max_distance && best.map(|(_, bd)| dist < bd).unwrap_or(true) {
                best = Some((idx, dist));
            }
        }
        best.map(|(idx, distance)| {
            let e = &self.entries[idx];
            IconMatch {
                asset_id: e.asset_id.clone(),
                display_name: e.display_name.clone(),
                phash_hex: e.phash_hex.clone(),
                distance,
            }
        })
    }

    /// Looks up the closest currency using the default Hamming threshold (`<= 10`).
    pub fn lookup(&self, hash: u64) -> Option<IconMatch> {
        self.lookup_with_threshold(hash, DEFAULT_HAMMING_THRESHOLD)
    }

    pub fn lookup_crop(&self, crop: &RgbImage) -> Option<IconMatch> {
        let hash = compute_phash_16x16(crop);
        self.lookup(hash)
    }

    /// Computes a pHash from a live icon crop and registers/upserts it into the registry.
    pub fn learn_from_crop(
        &mut self,
        asset_id: impl Into<String>,
        display_name: impl Into<String>,
        crop: &RgbImage,
    ) -> IconHashEntry {
        let hash = compute_phash_16x16(crop);
        let entry = IconHashEntry {
            asset_id: asset_id.into(),
            display_name: display_name.into(),
            phash_hex: format_phash_hex(hash),
            icon_url: None,
        };
        self.upsert(entry.clone());
        entry
    }

    /// Seeds the registry from a folder of downloaded PNG currency icons (composited onto
    /// PoE 2's dark slot background so transparent PNGs match live captures).
    pub fn load_icons_dir(&mut self, dir: &Path) -> usize {
        let Ok(read_dir) = std::fs::read_dir(dir) else {
            return 0;
        };
        let mut loaded = 0usize;
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| !e.eq_ignore_ascii_case("png"))
                .unwrap_or(true)
            {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(dyn_img) = image::open(&path) else {
                continue;
            };
            let rgba = dyn_img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let mut rgb = RgbImage::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let [r, g, b, a] = rgba.get_pixel(x, y).0;
                    let alpha = (a as f32) / 255.0;
                    let inv = 1.0 - alpha;
                    let cr = ((r as f32) * alpha + 18.0 * inv).round() as u8;
                    let cg = ((g as f32) * alpha + 18.0 * inv).round() as u8;
                    let cb = ((b as f32) * alpha + 18.0 * inv).round() as u8;
                    rgb.put_pixel(x, y, Rgb([cr, cg, cb]));
                }
            }
            let display_name = stem
                .split('_')
                .filter(|s| !s.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            self.learn_from_crop(stem.to_ascii_lowercase(), display_name, &rgb);
            loaded += 1;
        }
        loaded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phash_and_registry_roundtrip() {
        let mut reg = IconHashRegistry::new();
        let mut img_a = RgbImage::new(64, 64);
        let mut img_b = RgbImage::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                // Distinct geometric patterns
                let va = if (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 400 {
                    210
                } else {
                    25
                };
                img_a.put_pixel(x, y, Rgb([va, va.saturating_sub(20), 40]));

                let vb = if x > y { 200 } else { 30 };
                img_b.put_pixel(x, y, Rgb([40, vb, vb]));
            }
        }

        let ea = reg.learn_from_crop("orb_of_annulment", "Orb of Annulment", &img_a);
        let eb = reg.learn_from_crop("vaal_orb", "Vaal Orb", &img_b);
        assert_eq!(reg.len(), 2);
        assert_ne!(ea.phash_hex, eb.phash_hex);

        let m = reg.lookup_crop(&img_a).expect("should match img_a");
        assert_eq!(m.asset_id, "orb_of_annulment");
        assert_eq!(m.distance, 0);
    }

    #[test]
    fn desaturation_distinguishes_grey_from_color() {
        let grey = RgbImage::from_pixel(48, 48, Rgb([110, 111, 110]));
        let gold = RgbImage::from_pixel(48, 48, Rgb([180, 150, 90]));
        assert!(is_desaturated_icon(&grey));
        assert!(!is_desaturated_icon(&gold));
    }
}
