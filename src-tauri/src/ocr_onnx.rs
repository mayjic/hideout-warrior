use image::{imageops::FilterType, RgbImage};
use ndarray::Array4;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierPayload {
    pub left: f64,
    pub right: f64,
    pub stock: i64,
    pub is_tail: bool,
    pub bbox: Option<[i32; 4]>,
}

const DET_MODEL_NAME: &str = "ch_PP-OCRv4_det_infer.onnx";
const REC_MODEL_NAME: &str = "ch_PP-OCRv4_rec_infer.onnx";
const REC_BATCH_SIZE: usize = 8;

/// PP-OCRv6 bundle layout produced by `tools/wallet_ocr.py train` (and later committed to
/// `src-tauri/models/`). One dictionary per bundle: tiny and small do not share a dict file.
const V6_DET_MODEL_NAME: &str = "det.onnx";
const V6_REC_MODEL_NAME: &str = "rec.onnx";
const V6_DICT_NAME: &str = "dict.txt";

#[cfg(feature = "embed-models")]
const EMBEDDED_DET_MODEL: &[u8] = include_bytes!("../models/ch_PP-OCRv4_det_infer.onnx");
#[cfg(feature = "embed-models")]
const EMBEDDED_REC_MODEL: &[u8] = include_bytes!("../models/ch_PP-OCRv4_rec_infer.onnx");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedBox {
    pub bbox: [i32; 4], // [x1, y1, x2, y2] in original image pixels
    pub text: String,
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedOrderBook {
    pub available: Vec<TierPayload>,
    pub competing: Vec<TierPayload>,
}

pub fn resolve_models_dir(configured: &str) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !configured.trim().is_empty() {
        candidates.push(PathBuf::from(configured.trim()));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("models"));
            candidates.push(dir.join("resources").join("models"));
            candidates.push(dir.join("..").join("..").join("models"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("models"));
        candidates.push(cwd.join("src-tauri").join("models"));
        candidates.push(cwd.join("..").join("models"));
        candidates.push(cwd.join("..").join("src-tauri").join("models"));
    }

    for cand in &candidates {
        if cand.join(DET_MODEL_NAME).is_file() && cand.join(REC_MODEL_NAME).is_file() {
            return Ok(cand.clone());
        }
    }

    Err(format!(
        "Could not find {DET_MODEL_NAME} and {REC_MODEL_NAME}. Set Models Dir or place them in a models/ folder next to the executable."
    ))
}

pub struct OcrEngine {
    det: Session,
    rec: Session,
    charset: Vec<String>,
    allowed_tokens: Vec<bool>,
    pub models_dir: PathBuf,
    /// PP-OCRv6 detector preprocessing (mean/std normalisation, BGR planes) instead of v4's
    /// symmetric `(pixel/127.5 - 1)` scaling.
    det_v6: bool,
}

impl OcrEngine {
    pub fn load(models_dir: &Path) -> Result<Self, String> {
        let env = ort::init()
            .with_name("hideout_warrior")
            .build()
            .map_err(|e| format!("ort init: {e}"))?;

        let det_path = models_dir.join(DET_MODEL_NAME);
        let rec_path = models_dir.join(REC_MODEL_NAME);

        let det = Self::open_session(&env, &det_path, "det")?;
        let rec = Self::open_session(&env, &rec_path, "rec")?;

        let charset = Self::load_charset(&rec, Some(models_dir))?;
        let allowed_tokens = Self::build_allowed_mask(&charset);
        Ok(Self {
            det,
            rec,
            charset,
            allowed_tokens,
            models_dir: models_dir.to_path_buf(),
            det_v6: false,
        })
    }

    /// Loads a PP-OCRv6 bundle: `det.onnx`, `rec.onnx` and that bundle's own `dict.txt`.
    pub fn load_v6(models_dir: &Path) -> Result<Self, String> {
        let det_path = models_dir.join(V6_DET_MODEL_NAME);
        let rec_path = models_dir.join(V6_REC_MODEL_NAME);
        let dict_path = models_dir.join(V6_DICT_NAME);
        for (path, what) in [
            (&det_path, "v6 detector"),
            (&rec_path, "v6 recognizer"),
            (&dict_path, "v6 dictionary"),
        ] {
            if !path.is_file() {
                return Err(format!("{what} missing: {}", path.display()));
            }
        }

        let env = ort::init()
            .with_name("hideout_warrior")
            .build()
            .map_err(|e| format!("ort init: {e}"))?;

        let det = Self::open_session(&env, &det_path, "det")?;
        let rec = Self::open_session(&env, &rec_path, "rec")?;
        let output_classes = rec.outputs()[0]
            .dtype()
            .tensor_shape()
            .and_then(|shape| shape.last().copied())
            .filter(|classes| *classes > 0)
            .map(|classes| classes as usize);
        let charset = Self::load_v6_charset(&dict_path, output_classes)?;
        let allowed_tokens = Self::build_allowed_mask(&charset);
        Ok(Self {
            det,
            rec,
            charset,
            allowed_tokens,
            models_dir: models_dir.to_path_buf(),
            det_v6: true,
        })
    }

    fn open_session(env: &Environment, path: &Path, what: &str) -> Result<Session, String> {
        Session::builder(env)
            .map_err(|e| format!("ort {what} builder: {e}"))?
            .with_intra_threads(4)
            .map_err(|e| format!("ort {what} threads: {e}"))?
            .commit_from_file(path)
            .map_err(|e| format!("Failed loading {}: {e}", path.display()))
    }

    #[cfg(feature = "embed-models")]
    pub fn load_embedded() -> Result<Self, String> {
        let env = ort::init()
            .with_name("hideout_warrior")
            .build()
            .map_err(|e| format!("ort init: {e}"))?;

        let det = Session::builder(&env)
            .map_err(|e| format!("ort det builder: {e}"))?
            .with_intra_threads(4)
            .map_err(|e| format!("ort det threads: {e}"))?
            .commit_from_memory(EMBEDDED_DET_MODEL)
            .map_err(|e| format!("Failed loading embedded det model: {e}"))?;

        let rec = Session::builder(&env)
            .map_err(|e| format!("ort rec builder: {e}"))?
            .with_intra_threads(4)
            .map_err(|e| format!("ort rec threads: {e}"))?
            .commit_from_memory(EMBEDDED_REC_MODEL)
            .map_err(|e| format!("Failed loading embedded rec model: {e}"))?;

        let charset = Self::load_charset(&rec, None)?;
        let allowed_tokens = Self::build_allowed_mask(&charset);
        Ok(Self {
            det,
            rec,
            charset,
            allowed_tokens,
            models_dir: PathBuf::from("embedded"),
            det_v6: false,
        })
    }

    fn load_charset(rec: &Session, models_dir: Option<&Path>) -> Result<Vec<String>, String> {
        let mut chars: Vec<String> = Vec::new();
        if let Ok(meta) = rec.metadata() {
            if let Some(raw) = meta.custom("character") {
                for line in raw.lines() {
                    chars.push(line.trim_end_matches('\r').to_string());
                }
            }
        }
        if chars.is_empty() {
            if let Some(dir) = models_dir {
                let dict_path = dir.join("ppocr_keys_v1.txt");
                if dict_path.is_file() {
                    if let Ok(raw) = std::fs::read_to_string(&dict_path) {
                        for line in raw.lines() {
                            chars.push(line.trim_end_matches('\r').to_string());
                        }
                    }
                }
            }
        }
        if chars.is_empty() {
            return Err(
                "No character dictionary found in ONNX metadata or ppocr_keys_v1.txt".to_string(),
            );
        }
        let mut out = Vec::with_capacity(chars.len() + 2);
        out.push("blank".to_string());
        out.extend(chars);
        out.push(" ".to_string());
        Ok(out)
    }

    /// Aligns the upstream v6 dictionary with the exported CTC head, which may include a space
    /// token that inference.yml omits from `character_dict`.
    fn load_v6_charset(
        dict_path: &Path,
        output_classes: Option<usize>,
    ) -> Result<Vec<String>, String> {
        let raw = std::fs::read_to_string(dict_path)
            .map_err(|e| format!("Failed reading {}: {e}", dict_path.display()))?;
        Self::decode_v6_charset(&raw, dict_path, output_classes)
    }

    fn decode_v6_charset(
        raw: &str,
        dict_path: &Path,
        output_classes: Option<usize>,
    ) -> Result<Vec<String>, String> {
        let mut chars: Vec<String> = raw
            .lines()
            .map(|line| line.trim_end_matches('\r').to_string())
            .collect();
        if chars.is_empty() {
            return Err(format!("Empty character dictionary {}", dict_path.display()));
        }
        if chars.iter().any(|c| c.is_empty()) {
            return Err(format!(
                "Character dictionary {} has a blank entry",
                dict_path.display()
            ));
        }
        let mut seen = std::collections::HashSet::with_capacity(chars.len());
        if let Some(dup) = chars.iter().find(|c| !seen.insert(c.as_str())) {
            return Err(format!(
                "Character dictionary {} has duplicate entry {dup:?}",
                dict_path.display()
            ));
        }
        let mut out = Vec::with_capacity(chars.len() + 1);
        out.push("blank".to_string());
        out.append(&mut chars);
        if output_classes == Some(out.len() + 1) {
            out.push(" ".to_string());
        }
        if let Some(classes) = output_classes {
            if out.len() != classes {
                return Err(format!(
                    "Character dictionary {} has {} decoder tokens but recognizer emits {classes} classes",
                    dict_path.display(),
                    out.len()
                ));
            }
        }
        Ok(out)
    }

    /// Token mask for a recognition pass. `digits_only` keeps blank plus ASCII digits and the
    /// stack-count comma so a badge crop can only decode as a number.
    fn token_mask(&self, digits_only: bool) -> Vec<bool> {
        if !digits_only {
            return self.allowed_tokens.clone();
        }
        self.charset
            .iter()
            .enumerate()
            .map(|(i, tok)| i == 0 || matches!(tok.as_str(), "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | ","))
            .collect()
    }

    fn build_allowed_mask(charset: &[String]) -> Vec<bool> {
        charset
            .iter()
            .enumerate()
            .map(|(i, tok)| {
                if i == 0 {
                    return true; // CTC blank
                }
                !tok.is_empty() && tok.bytes().all(|b| (0x20..=0x7E).contains(&b))
            })
            .collect()
    }

    /// Scan `img` using DBNet detection (at `limit_side_len = 480`) + batched CTC recognition.
    /// `scale` > 1.0 upscales only small single-line label regions when requested; for the full
    /// tooltip order book pass `scale = 1.0` so we avoid redundant double-upscaling.
    pub fn scan_rgb(&mut self, img: &RgbImage, scale: f32) -> Result<Vec<DetectedBox>, String> {
        if img.width() < 4 || img.height() < 4 {
            return Ok(Vec::new());
        }
        let s = if scale > 1.01 { scale } else { 1.0 };
        let work_owned;
        let work_img: &RgbImage = if s > 1.01 {
            let up_w = ((img.width() as f32) * s).round().max(16.0) as u32;
            let up_h = ((img.height() as f32) * s).round().max(16.0) as u32;
            let resized = image::imageops::resize(img, up_w, up_h, FilterType::Triangle);
            work_owned = enhance_tooltip_contrast(&resized);
            &work_owned
        } else {
            img
        };

        let raw_boxes = self.detect_boxes(work_img, 480.0)?;
        if raw_boxes.is_empty() {
            return Ok(Vec::new());
        }

        let mut crop_bboxes: Vec<[i32; 4]> = Vec::with_capacity(raw_boxes.len());
        let mut crops: Vec<RgbImage> = Vec::with_capacity(raw_boxes.len());
        let max_w = work_img.width() as i32;
        let max_h = work_img.height() as i32;

        for [bx1, by1, bx2, by2] in raw_boxes {
            let x1 = bx1.max(0).min(max_w - 2) as u32;
            let y1 = by1.max(0).min(max_h - 2) as u32;
            let x2 = bx2.max((x1 as i32) + 2).min(max_w) as u32;
            let y2 = by2.max((y1 as i32) + 2).min(max_h) as u32;
            let cw = x2.saturating_sub(x1);
            let ch = y2.saturating_sub(y1);
            if cw < 4 || ch < 4 {
                continue;
            }
            crops.push(image::imageops::crop_imm(work_img, x1, y1, cw, ch).to_image());
            crop_bboxes.push([
                ((x1 as f32) / s).round() as i32,
                ((y1 as f32) / s).round() as i32,
                ((x2 as f32) / s).round() as i32,
                ((y2 as f32) / s).round() as i32,
            ]);
        }

        let rec_results = self.recognize_crops_batched(&crops, false)?;
        let mut out: Vec<DetectedBox> = Vec::with_capacity(crops.len());
        for (bbox, (text, conf)) in crop_bboxes.into_iter().zip(rec_results.into_iter()) {
            let trimmed = text.trim();
            if !trimmed.is_empty() && conf >= 0.45 {
                out.push(DetectedBox {
                    bbox,
                    text: trimmed.to_string(),
                    confidence: conf,
                });
            }
        }
        Ok(out)
    }

    fn detect_boxes(&mut self, img: &RgbImage, limit_side: f32) -> Result<Vec<[i32; 4]>, String> {
        let h = img.height() as f32;
        let w = img.width() as f32;
        let min_side = h.min(w);
        let ratio = if min_side < limit_side {
            limit_side / min_side.max(1.0)
        } else {
            1.0
        };
        let max_side = h.max(w).max(1.0);
        let ratio = ratio.min(1152.0 / max_side);
        let resize_h = ((((h * ratio) / 32.0).round() * 32.0) as u32).max(32);
        let resize_w = ((((w * ratio) / 32.0).round() * 32.0) as u32).max(32);

        let resized_owned;
        let src: &RgbImage = if resize_w == img.width() && resize_h == img.height() {
            img
        } else {
            resized_owned = image::imageops::resize(img, resize_w, resize_h, FilterType::Triangle);
            &resized_owned
        };

        let rw = resize_w as usize;
        let rh = resize_h as usize;
        let plane_len = rw * rh;
        let mut data = vec![0.0f32; 3 * plane_len];
        let (b_plane, rest) = data.split_at_mut(plane_len);
        let (g_plane, r_plane) = rest.split_at_mut(plane_len);

        if self.det_v6 {
            // PP-OCRv6 det: Paddle decodes BGR planes, so the mean/std triplets are applied in
            // B, G, R order.
            const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
            const STD: [f32; 3] = [0.229, 0.224, 0.225];
            let inv255 = 1.0f32 / 255.0;
            for (i, px) in src.as_raw().chunks_exact(3).enumerate() {
                b_plane[i] = ((px[2] as f32) * inv255 - MEAN[0]) / STD[0];
                g_plane[i] = ((px[1] as f32) * inv255 - MEAN[1]) / STD[1];
                r_plane[i] = ((px[0] as f32) * inv255 - MEAN[2]) / STD[2];
            }
        } else {
            let inv = 1.0f32 / 127.5f32;
            for (i, px) in src.as_raw().chunks_exact(3).enumerate() {
                b_plane[i] = (px[2] as f32) * inv - 1.0;
                g_plane[i] = (px[1] as f32) * inv - 1.0;
                r_plane[i] = (px[0] as f32) * inv - 1.0;
            }
        }
        let tensor_arr = Array4::from_shape_vec((1, 3, rh, rw), data)
            .map_err(|e| format!("det shape: {e}"))?;

        let input_name = self.det.inputs()[0].name().to_string();
        let input_tensor =
            Tensor::from_array(tensor_arr).map_err(|e| format!("det tensor: {e}"))?;
        let outputs = self
            .det
            .run(ort::inputs![input_name.as_str() => input_tensor])
            .map_err(|e| format!("det run: {e}"))?;

        let pred_view = outputs[0]
            .try_extract_array::<f32>()
            .map_err(|e| format!("det extract: {e}"))?;
        let shape = pred_view.shape();
        if shape.len() < 4 {
            return Ok(Vec::new());
        }
        let ph = shape[2];
        let pw = shape[3];
        let pred_slice = pred_view
            .as_slice()
            .ok_or_else(|| "Non-contiguous det output".to_string())?;

        let pixel_threshold = if self.det_v6 { 0.20 } else { 0.30 };
        let mut mask = vec![false; ph * pw];
        for y in 0..ph {
            let row_off = y * pw;
            for x in 0..pw {
                if pred_slice[row_off + x] > pixel_threshold {
                    mask[row_off + x] = true;
                    if x + 1 < pw {
                        mask[row_off + x + 1] = true;
                    }
                    if y + 1 < ph {
                        mask[row_off + pw + x] = true;
                    }
                    if x + 1 < pw && y + 1 < ph {
                        mask[row_off + pw + x + 1] = true;
                    }
                }
            }
        }

        let mut visited = vec![false; ph * pw];
        let mut boxes: Vec<[i32; 4]> = Vec::new();
        let sx = (img.width() as f32) / (pw as f32);
        let sy = (img.height() as f32) / (ph as f32);
        let mut q = VecDeque::with_capacity(64);

        for start_y in 0..ph {
            for start_x in 0..pw {
                let idx = start_y * pw + start_x;
                if !mask[idx] || visited[idx] {
                    continue;
                }
                q.clear();
                q.push_back((start_x, start_y));
                visited[idx] = true;

                let mut min_x = start_x;
                let mut max_x = start_x;
                let mut min_y = start_y;
                let mut max_y = start_y;
                let mut count = 0usize;
                let mut prob_sum = 0.0f32;

                while let Some((cx, cy)) = q.pop_front() {
                    let cidx = cy * pw + cx;
                    count += 1;
                    prob_sum += pred_slice[cidx];
                    min_x = min_x.min(cx);
                    max_x = max_x.max(cx);
                    min_y = min_y.min(cy);
                    max_y = max_y.max(cy);

                    let nbrs = [
                        (cx.wrapping_sub(1), cy),
                        (cx + 1, cy),
                        (cx, cy.wrapping_sub(1)),
                        (cx, cy + 1),
                    ];
                    for (nx, ny) in nbrs {
                        if nx < pw && ny < ph {
                            let nidx = ny * pw + nx;
                            if mask[nidx] && !visited[nidx] {
                                visited[nidx] = true;
                                q.push_back((nx, ny));
                            }
                        }
                    }
                }

                let bw = (max_x - min_x + 1) as f32;
                let bh = (max_y - min_y + 1) as f32;
                let mean_prob = prob_sum / (count.max(1) as f32);
                if count < 9 || bw < 3.0 || bh < 3.0 || mean_prob < 0.45 {
                    continue;
                }

                let pad_x = (bh * 0.55).clamp(4.0, 18.0);
                let pad_y = (bh * 0.25).clamp(2.0, 10.0);
                let ox1 = (((min_x as f32) - pad_x) * sx).round() as i32;
                let oy1 = (((min_y as f32) - pad_y) * sy).round() as i32;
                let ox2 = (((max_x as f32 + 1.0) + pad_x) * sx).round() as i32;
                let oy2 = (((max_y as f32 + 1.0) + pad_y) * sy).round() as i32;
                boxes.push([ox1, oy1, ox2, oy2]);
            }
        }

        boxes.sort_by_key(|b| (b[1], b[0]));
        Ok(boxes)
    }

    fn recognize_crops_batched(
        &mut self,
        crops: &[RgbImage],
        digits_only: bool,
    ) -> Result<Vec<(String, f32)>, String> {
        let refs: Vec<&RgbImage> = crops.iter().collect();
        self.recognize_slices(&refs, digits_only)
    }

    /// Runs CTC recognition directly on pre-cropped single-line ROIs, bypassing DBNet detection.
    pub fn recognize_line_crops(
        &mut self,
        crops: &[RgbImage],
        digits_only: bool,
    ) -> Result<Vec<(String, f32)>, String> {
        self.recognize_crops_batched(crops, digits_only)
    }

    /// OCRs a batch of masked stack-count / integer crops in one recognizer pass.
    pub fn recognize_stack_counts_batched(
        &mut self,
        imgs: &[RgbImage],
    ) -> Result<Vec<Option<u64>>, String> {
        let mut out = vec![None; imgs.len()];
        let mut valid_indices: Vec<usize> = Vec::with_capacity(imgs.len());
        let mut valid_refs: Vec<&RgbImage> = Vec::with_capacity(imgs.len());
        for (idx, img) in imgs.iter().enumerate() {
            if img.width() >= 2 && img.height() >= 2 {
                valid_indices.push(idx);
                valid_refs.push(img);
            }
        }
        if valid_refs.is_empty() {
            return Ok(out);
        }
        let rec = self.recognize_slices(&valid_refs, true)?;
        for (idx, (text, conf)) in valid_indices.into_iter().zip(rec.into_iter()) {
            if conf < 0.45 {
                continue;
            }
            let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
            out[idx] = digits.parse::<u64>().ok().filter(|v| *v > 0);
        }
        Ok(out)
    }

    /// OCRs one masked stack-count badge. CTC is restricted to blank + ASCII digits + comma so a
    /// badge cannot decode as a name; commas are stripped, and empty/overflow/zero/unsure
    /// readings return `Ok(None)` rather than a guessed count.
    #[allow(dead_code)]
    pub(crate) fn recognize_stack_count(&mut self, img: &RgbImage) -> Result<Option<u64>, String> {
        if img.width() < 2 || img.height() < 2 {
            return Ok(None);
        }
        let mut res = self.recognize_slices(&[img], true)?;
        let Some((text, conf)) = res.pop() else {
            return Ok(None);
        };
        if conf < 0.45 {
            return Ok(None);
        }
        let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
        Ok(digits.parse::<u64>().ok().filter(|v| *v > 0))
    }

    fn recognize_slices(
        &mut self,
        crops: &[&RgbImage],
        digits_only: bool,
    ) -> Result<Vec<(String, f32)>, String> {
        let mut results = vec![(String::new(), 0.0f32); crops.len()];
        if crops.is_empty() {
            return Ok(results);
        }

        // Sort indices by width/height aspect ratio so batches share tight canvas widths
        let mut order: Vec<usize> = (0..crops.len()).collect();
        order.sort_by(|&a, &b| {
            let ra = (crops[a].width() as f32) / (crops[a].height().max(1) as f32);
            let rb = (crops[b].width() as f32) / (crops[b].height().max(1) as f32);
            ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
        });

        // Exported recognizers may pin batch/height/width; honour those instead of assuming
        // 48px high, dynamic-width, dynamic-batch input.
        let input_shape: Vec<i64> = self.rec.inputs()[0]
            .dtype()
            .tensor_shape()
            .map(|s| s.to_vec())
            .unwrap_or_default();
        let fixed = |dim: usize| input_shape.get(dim).copied().filter(|d| *d > 0);
        let img_h = fixed(2).map(|d| d as u32).unwrap_or(48);
        let fixed_w = fixed(3).map(|d| d as usize);
        let fixed_batch = fixed(0).map(|d| d as usize);
        let batch_cap = fixed_batch.unwrap_or(REC_BATCH_SIZE);

        let allowed = self.token_mask(digits_only);
        let inv = 1.0f32 / 127.5f32;
        let input_name = self.rec.inputs()[0].name().to_string();

        for chunk in order.chunks(batch_cap) {
            let batch_n = if fixed_batch.is_some() {
                batch_cap
            } else {
                chunk.len()
            };
            let mut target_widths = vec![8u32; batch_n];
            let mut max_w = 48u32;

            for (b, &idx) in chunk.iter().enumerate() {
                let c = crops[idx];
                let rw = ((img_h as f32) * (c.width() as f32) / (c.height().max(1) as f32))
                    .ceil()
                    .max(8.0) as u32;
                target_widths[b] = rw;
                max_w = max_w.max(rw);
            }
            let canvas_w = match fixed_w {
                Some(w) => w.max(8),
                None => ((max_w + 7) / 8 * 8).max(48) as usize,
            };
            let plane_len = (img_h as usize) * canvas_w;
            let mut batch_data = vec![0.0f32; batch_n * 3 * plane_len];

            for (b, &idx) in chunk.iter().enumerate() {
                let c = crops[idx];
                let rw = target_widths[b].min(canvas_w as u32);
                let resized = image::imageops::resize(c, rw, img_h, FilterType::Triangle);
                let raw = resized.as_raw();
                let rw_us = rw as usize;
                let base_off = b * 3 * plane_len;

                for y in 0..(img_h as usize) {
                    let dst_row = y * canvas_w;
                    let src_row = y * rw_us * 3;
                    for x in 0..rw_us {
                        let s = src_row + x * 3;
                        let d = dst_row + x;
                        batch_data[base_off + d] = (raw[s + 2] as f32) * inv - 1.0;
                        batch_data[base_off + plane_len + d] = (raw[s + 1] as f32) * inv - 1.0;
                        batch_data[base_off + 2 * plane_len + d] = (raw[s] as f32) * inv - 1.0;
                    }
                }
            }

            let tensor_arr =
                Array4::from_shape_vec((batch_n, 3, img_h as usize, canvas_w), batch_data)
                    .map_err(|e| format!("rec shape: {e}"))?;
            let input_tensor =
                Tensor::from_array(tensor_arr).map_err(|e| format!("rec tensor: {e}"))?;
            let outputs = self
                .rec
                .run(ort::inputs![input_name.as_str() => input_tensor])
                .map_err(|e| format!("rec run: {e}"))?;

            let pred_view = outputs[0]
                .try_extract_array::<f32>()
                .map_err(|e| format!("rec extract: {e}"))?;
            let shape = pred_view.shape();
            if shape.len() != 3 {
                return Err(format!(
                    "rec output rank {} (expected 3: batch, time, classes)",
                    shape.len()
                ));
            }
            let seq_len = shape[1];
            let num_classes = shape[2];
            if shape[0] != batch_n {
                return Err(format!(
                    "rec output batch {} != requested {batch_n}",
                    shape[0]
                ));
            }
            if num_classes != self.charset.len() {
                return Err(format!(
                    "rec output has {num_classes} classes but the decoder has {} tokens",
                    self.charset.len()
                ));
            }
            let pred_slice = pred_view
                .as_slice()
                .ok_or_else(|| "Non-contiguous rec output".to_string())?;

            for (b, &orig_idx) in chunk.iter().enumerate() {
                let batch_off = b * seq_len * num_classes;
                let mut prev_idx = 0usize;
                let mut text = String::new();
                let mut prob_sum = 0.0f32;
                let mut prob_cnt = 0usize;

                for t in 0..seq_len {
                    let row = &pred_slice[batch_off + t * num_classes..batch_off + (t + 1) * num_classes];
                    let mut best_idx = 0usize;
                    let mut best_prob = f32::NEG_INFINITY;
                    for (c_idx, &val) in row.iter().enumerate() {
                        if !allowed[c_idx] {
                            continue;
                        }
                        if val > best_prob {
                            best_prob = val;
                            best_idx = c_idx;
                        }
                    }
                    let keep = best_idx != 0 && best_idx != prev_idx;
                    prev_idx = best_idx;
                    if keep {
                        if let Some(ch) = self.charset.get(best_idx) {
                            text.push_str(ch);
                            prob_sum += best_prob;
                            prob_cnt += 1;
                        }
                    }
                }

                let mean_conf = if prob_cnt == 0 {
                    0.0
                } else {
                    prob_sum / (prob_cnt as f32)
                };
                results[orig_idx] = (text, mean_conf);
            }
        }

        Ok(results)
    }
}

fn enhance_tooltip_contrast(img: &RgbImage) -> RgbImage {
    let mut out = img.clone();
    for px in out.pixels_mut() {
        for ch in px.0.iter_mut() {
            // Boost mid-high tooltip text while keeping dark background low
            let v = ((*ch as f32 - 22.0) * 1.28).clamp(0.0, 255.0);
            *ch = v.round() as u8;
        }
    }
    out
}

use crate::currency_catalog_names::CANONICAL_CURRENCIES;

fn edit_distance(a: &str, b: &str) -> usize {
    let ab: Vec<char> = a.chars().collect();
    let bb: Vec<char> = b.chars().collect();
    let n = bb.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for (i, &ac) in ab.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in bb.iter().enumerate() {
            let cost = if ac == bc { 0 } else { 1 };
            curr[j + 1] = (curr[j] + 1).min(prev[j + 1] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Whole-token tier/family flags `[greater, perfect, lesser, shard, essence, catalyst, omen, core]`.
/// A fuzzy candidate must agree on all flags so tiers and item families never cross-contaminate.
fn tier_flags(text: &str) -> [bool; 8] {
    let low = text.to_ascii_lowercase();
    let mut flags = [false; 8];
    for tok in low.split_whitespace() {
        match tok {
            "greater" => flags[0] = true,
            "perfect" => flags[1] = true,
            "lesser" => flags[2] = true,
            _ => {
                if tok.starts_with("shard") {
                    flags[3] = true;
                } else if tok.starts_with("essence") {
                    flags[4] = true;
                } else if tok.starts_with("catalyst") {
                    flags[5] = true;
                } else if tok.starts_with("omen") {
                    flags[6] = true;
                } else if tok.starts_with("core") {
                    flags[7] = true;
                }
            }
        }
    }
    flags
}

fn canonical_with_flags() -> &'static [(&'static str, [bool; 8])] {
    static TABLE: std::sync::LazyLock<Vec<(&'static str, [bool; 8])>> =
        std::sync::LazyLock::new(|| {
            CANONICAL_CURRENCIES
                .iter()
                .map(|c| (*c, tier_flags(c)))
                .collect()
        });
    TABLE.as_slice()
}

fn strip_alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn digit_signature(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn fuzzy_match_currency(cleaned: &str) -> Option<&'static str> {
    let norm = cleaned.to_ascii_lowercase();
    if norm.len() < 4 {
        return None;
    }
    let norm_digits = digit_signature(&norm);
    let norm_has_level = norm.contains("level");
    let norm_compact = strip_alnum_lower(&norm);
    // Exact compact match handles merged DBNet words (e.g. "GreaterOrbof Transmutation").
    for &(cand, _) in canonical_with_flags() {
        let cn = cand.to_ascii_lowercase();
        if norm == cn || (!norm_compact.is_empty() && strip_alnum_lower(&cn) == norm_compact) {
            return Some(cand);
        }
    }

    let wanted = tier_flags(&norm);
    let min_sim = if norm.len() < 10 { 0.76 } else { 0.70 };
    let mut best: Option<(&'static str, f32)> = None;
    let mut tied = false;
    for &(cand, cand_flags) in canonical_with_flags() {
        let cand_digits = digit_signature(cand);
        if cand_flags != wanted || ((!cand_digits.is_empty() || norm_has_level) && cand_digits != norm_digits) {
            continue;
        }
        let cn = cand.to_ascii_lowercase();
        let max_len = norm.len().max(cn.len()) as f32;
        let dist = edit_distance(&norm, &cn) as f32;
        let sim = 1.0 - (dist / max_len);
        if sim < min_sim {
            continue;
        }
        match best {
            None => {
                best = Some((cand, sim));
                tied = false;
            }
            Some((_, bs)) if sim > bs + 1e-4 => {
                best = Some((cand, sim));
                tied = false;
            }
            Some((_, bs)) if (sim - bs).abs() <= 1e-4 => {
                tied = true;
            }
            _ => {}
        }
    }
    if !tied && best.is_some() {
        return best.map(|(c, _)| c);
    }

    // Fallback compact match (ignores dropped spaces and 1-char OCR typos like "Catalvst" or "Lessereweller's").
    // Requires high similarity (>= 0.84) and strict uniqueness so distinct tiers never collide.
    if norm_compact.len() < 8 {
        return None;
    }
    let mut c_best: Option<(&'static str, f32)> = None;
    let mut c_tied = false;
    for &(cand, _) in canonical_with_flags() {
        let cand_digits = digit_signature(cand);
        if (!cand_digits.is_empty() || norm_has_level) && cand_digits != norm_digits {
            continue;
        }
        let cc = strip_alnum_lower(cand);
        let max_len = norm_compact.len().max(cc.len()) as f32;
        let dist = edit_distance(&norm_compact, &cc) as f32;
        let sim = 1.0 - (dist / max_len);
        if sim < 0.84 {
            continue;
        }
        match c_best {
            None => {
                c_best = Some((cand, sim));
                c_tied = false;
            }
            Some((_, bs)) if sim > bs + 1e-4 => {
                c_best = Some((cand, sim));
                c_tied = false;
            }
            Some((_, bs)) if (sim - bs).abs() <= 1e-4 => {
                c_tied = true;
            }
            _ => {}
        }
    }
    if c_tied {
        None
    } else {
        c_best.map(|(c, _)| c)
    }
}

/// Label cleanup without any fuzzy correction: symbols, leading stack counts and camel-case
/// splits only. Proof matching compares this text, so a fuzzy guess can never authenticate a pair.
pub fn cleanup_currency_label(raw: &str) -> String {
    static SYMBOLS_RE: OnceLock<Regex> = OnceLock::new();
    static STACK_RE: OnceLock<Regex> = OnceLock::new();
    static CAMEL_RE: OnceLock<Regex> = OnceLock::new();
    static POSS_RE: OnceLock<Regex> = OnceLock::new();
    static GARBAGE_PREFIX_RE: OnceLock<Regex> = OnceLock::new();
    let sym = SYMBOLS_RE
        .get_or_init(|| Regex::new(r"[★☆✦✧●•·◆◇■□▸►▶✕✖×|\[\](){}]").unwrap());
    let stk = STACK_RE.get_or_init(|| Regex::new(r"^\s*\d[\d,.\s]*\s+").unwrap());
    let camel = CAMEL_RE
        .get_or_init(|| Regex::new(r"([a-z])(Orb|Shard|Splinter|Catalyst|Core|Lock|Prism|Bauble|Scrap|Etcher)\b").unwrap());
    let poss = POSS_RE.get_or_init(|| Regex::new(r"([a-z]'s)([A-Z])").unwrap());
    let gpref = GARBAGE_PREFIX_RE.get_or_init(|| Regex::new(r"^[a-z]{2,6}\.\s+").unwrap());

    // Strip non-ASCII CJK/garbage before symbol & stack cleanup
    let ascii_only: String = raw
        .chars()
        .map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { ' ' })
        .collect();
    let no_sym = sym.replace_all(&ascii_only, " ");
    let no_stk = stk.replace(&no_sym, "");
    let spaced = camel.replace_all(&no_stk, "$1 $2");
    let spaced = poss.replace_all(&spaced, "$1 $2");
    let trimmed = spaced.trim_start();
    let no_gpref = gpref.replace(trimmed, "");
    let collapsed = no_gpref.split_whitespace().collect::<Vec<_>>().join(" ");

    collapsed
}

pub fn clean_currency_label(raw: &str) -> String {
    let collapsed = cleanup_currency_label(raw);
    if let Some(matched) = fuzzy_match_currency(&collapsed) {
        return matched.to_string();
    }
    collapsed
}

fn parse_tier_row(row_text: &str, bbox: [i32; 4]) -> Option<TierPayload> {
    static RATIO_RE: OnceLock<Regex> = OnceLock::new();
    static DIGITS_RE: OnceLock<Regex> = OnceLock::new();
    let ratio_re = RATIO_RE
        .get_or_init(|| Regex::new(r"([<>])?\s*(\d+(?:\.\d+)?)\s*:\s*(\d+(?:\.\d+)?)").unwrap());
    let digits_re = DIGITS_RE.get_or_init(|| Regex::new(r"[^\d]").unwrap());

    let cap = ratio_re.captures(row_text)?;
    let prefix = cap.get(1).map(|m| m.as_str()).unwrap_or("");
    let left: f64 = cap.get(2)?.as_str().parse().ok()?;
    let right: f64 = cap.get(3)?.as_str().parse().ok()?;
    if left <= 0.0 || right <= 0.0 {
        return None;
    }

    let is_tail = prefix == "<" || prefix == ">";
    let end = cap.get(0)?.end();
    let remainder = row_text[end..].trim();
    let digits = digits_re.replace_all(remainder, "");
    let stock = if digits.is_empty() {
        0
    } else {
        digits.parse::<i64>().unwrap_or(0)
    };

    Some(TierPayload {
        left,
        right,
        stock,
        is_tail,
        bbox: Some(bbox),
    })
}

fn group_rows(items: &[&DetectedBox], y_tol: f32) -> Vec<(String, [i32; 4])> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut sorted: Vec<&DetectedBox> = items.to_vec();
    sorted.sort_by(|a, b| {
        let ay = (a.bbox[1] + a.bbox[3]) as f32 * 0.5;
        let by = (b.bbox[1] + b.bbox[3]) as f32 * 0.5;
        ay.partial_cmp(&by).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut rows: Vec<Vec<&DetectedBox>> = Vec::new();
    let mut cur_row: Vec<&DetectedBox> = vec![sorted[0]];
    let mut cur_y = (sorted[0].bbox[1] + sorted[0].bbox[3]) as f32 * 0.5;

    for it in sorted.into_iter().skip(1) {
        let yc = (it.bbox[1] + it.bbox[3]) as f32 * 0.5;
        if (yc - cur_y).abs() <= y_tol {
            cur_row.push(it);
            let sum_y: f32 = cur_row
                .iter()
                .map(|x| (x.bbox[1] + x.bbox[3]) as f32 * 0.5)
                .sum();
            cur_y = sum_y / (cur_row.len() as f32);
        } else {
            rows.push(cur_row);
            cur_row = vec![it];
            cur_y = yc;
        }
    }
    rows.push(cur_row);

    let mut out = Vec::new();
    for mut row in rows {
        row.sort_by_key(|x| x.bbox[0]);
        let text = row
            .iter()
            .map(|x| x.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            continue;
        }
        let x1 = row.iter().map(|x| x.bbox[0]).min().unwrap_or(0);
        let y1 = row.iter().map(|x| x.bbox[1]).min().unwrap_or(0);
        let x2 = row.iter().map(|x| x.bbox[2]).max().unwrap_or(0);
        let y2 = row.iter().map(|x| x.bbox[3]).max().unwrap_or(0);
        out.push((text, [x1, y1, x2, y2]));
    }
    out
}

pub fn parse_order_book(boxes: &[DetectedBox]) -> ParsedOrderBook {
    if boxes.is_empty() {
        return ParsedOrderBook {
            available: Vec::new(),
            competing: Vec::new(),
        };
    }

    let mut available_y: Option<f32> = None;
    let mut competing_y: Option<f32> = None;
    let mut heights: Vec<f32> = Vec::with_capacity(boxes.len());

    for b in boxes {
        let yc = (b.bbox[1] + b.bbox[3]) as f32 * 0.5;
        let h = ((b.bbox[3] - b.bbox[1]) as f32).max(1.0);
        heights.push(h);

        let compact: String = b
            .text
            .to_uppercase()
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .collect();
        if (compact.contains("AVAIL") || compact.contains("VAILAB")) && available_y.is_none() {
            available_y = Some(yc);
        } else if (compact.contains("COMPET") || compact.contains("MPETIN"))
            && competing_y.is_none()
        {
            competing_y = Some(yc);
        }
    }

    heights.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let med_h = heights[heights.len() / 2];
    let y_tol = (0.6 * med_h).max(6.0);

    let mut avail_items: Vec<&DetectedBox> = Vec::new();
    let mut comp_items: Vec<&DetectedBox> = Vec::new();

    for b in boxes {
        let compact: String = b
            .text
            .to_uppercase()
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .collect();
        if compact.contains("AVAIL")
            || compact.contains("VAILAB")
            || compact.contains("COMPET")
            || compact.contains("MPETIN")
            || compact == "RATIO"
            || compact == "STOCK"
        {
            continue;
        }
        let yc = (b.bbox[1] + b.bbox[3]) as f32 * 0.5;
        if let Some(cy) = competing_y {
            if yc > cy + y_tol * 0.5 {
                comp_items.push(b);
                continue;
            }
        }
        if let Some(ay) = available_y {
            if yc > ay + y_tol * 0.5
                && competing_y.map(|cy| yc < cy - y_tol * 0.5).unwrap_or(true)
            {
                avail_items.push(b);
                continue;
            }
        }
        if available_y.is_none() || competing_y.is_none() {
            avail_items.push(b);
        }
    }

    let mut available: Vec<TierPayload> = group_rows(&avail_items, y_tol)
        .into_iter()
        .filter_map(|(t, bb)| parse_tier_row(&t, bb))
        .collect();
    let mut competing: Vec<TierPayload> = group_rows(&comp_items, y_tol)
        .into_iter()
        .filter_map(|(t, bb)| parse_tier_row(&t, bb))
        .collect();

    // Y-gap fallback if one or both section headers were misread
    if (available.is_empty() || competing.is_empty()) && available.len() + competing.len() >= 2 {
        let mut all_tiers: Vec<TierPayload> = Vec::new();
        all_tiers.extend(available.drain(..));
        all_tiers.extend(competing.drain(..));
        all_tiers.sort_by_key(|t| t.bbox.map(|b| (b[1] + b[3]) / 2).unwrap_or(0));

        let mut best_gap = 0i32;
        let mut split_at = 0usize;
        for i in 1..all_tiers.len() {
            let y_prev = all_tiers[i - 1].bbox.map(|b| (b[1] + b[3]) / 2).unwrap_or(0);
            let y_curr = all_tiers[i].bbox.map(|b| (b[1] + b[3]) / 2).unwrap_or(0);
            let gap = y_curr - y_prev;
            if gap > best_gap {
                best_gap = gap;
                split_at = i;
            }
        }
        if best_gap as f32 > med_h * 1.7 && split_at > 0 && split_at < all_tiers.len() {
            competing = all_tiers.split_off(split_at);
            available = all_tiers;
        } else {
            available = all_tiers;
        }
    }

    // Issue I2 guard: reject tiers whose ratio magnitude deviates >8x from the order book median
    // (catches dropped decimal points such as `1:108.50` misread as `1:10850`).
    let total_tiers = available.len() + competing.len();
    if total_tiers >= 3 {
        let tier_mag = |t: &TierPayload| -> f64 { (t.right / t.left).max(t.left / t.right) };
        let mut mags: Vec<f64> = available
            .iter()
            .chain(competing.iter())
            .map(tier_mag)
            .filter(|m| m.is_finite() && *m > 0.0)
            .collect();
        if mags.len() >= 3 {
            mags.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let med_mag = mags[mags.len() / 2];
            let keep = |t: &TierPayload| -> bool {
                let m = tier_mag(t);
                m.is_finite() && m <= med_mag * 8.0 && m >= med_mag / 8.0
            };
            available.retain(keep);
            competing.retain(keep);
        }
    }

    ParsedOrderBook {
        available,
        competing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v6_charset_adds_space_only_when_recognizer_head_requires_it() {
        let path = Path::new("dict.txt");
        let with_space = OcrEngine::decode_v6_charset("a\nb", path, Some(4)).unwrap();
        assert_eq!(with_space, ["blank", "a", "b", " "]);

        let without_space = OcrEngine::decode_v6_charset("a\nb", path, Some(3)).unwrap();
        assert_eq!(without_space, ["blank", "a", "b"]);

        assert!(OcrEngine::decode_v6_charset("a\nb", path, Some(5)).is_err());
    }

    #[test]
    fn clean_label_strips_cjk_and_fuzzy_matches() {
        assert_eq!(clean_currency_label("福 DivineOrb"), "Divine Orb");
        assert_eq!(clean_currency_label("12 ExaItedOrb"), "Exalted Orb");
        assert_eq!(clean_currency_label("ChaosOrb"), "Chaos Orb");
    }

    #[test]
    fn fuzzy_match_respects_digit_signatures_for_leveled_items() {
        assert_eq!(
            clean_currency_label("Uncut Skill Gem (LeveI 18)"),
            "Uncut Skill Gem (Level 18)"
        );
        assert_eq!(
            clean_currency_label("Uncut Skill Gem (Level 18)"),
            "Uncut Skill Gem (Level 18)"
        );
        assert_ne!(
            clean_currency_label("Uncut Skill Gem (Level 18)"),
            "Uncut Skill Gem (Level 19)"
        );
        assert_ne!(
            clean_currency_label("Uncut Skill Gem (Level 18)"),
            "Uncut Skill Gem (Level 13)"
        );
    }

    #[test]
    fn order_book_splits_by_y_gap_when_headers_missing() {
        let boxes = vec![
            DetectedBox {
                bbox: [10, 40, 120, 58],
                text: "1:100 500".into(),
                confidence: 0.95,
            },
            DetectedBox {
                bbox: [10, 62, 120, 80],
                text: "1:102 300".into(),
                confidence: 0.94,
            },
            // Large vertical gap (140px) where COMPETING header was missed
            DetectedBox {
                bbox: [10, 200, 120, 218],
                text: "105:1 400".into(),
                confidence: 0.93,
            },
        ];
        let parsed = parse_order_book(&boxes);
        assert_eq!(parsed.available.len(), 2);
        assert_eq!(parsed.competing.len(), 1);
    }

    #[test]
    fn order_book_drops_hundredfold_lost_decimal_outlier() {
        let boxes = vec![
            DetectedBox { bbox: [10, 10, 120, 28], text: "AVAILABLE TRADES".into(), confidence: 0.99 },
            DetectedBox { bbox: [10, 40, 120, 58], text: "1:108.80 20".into(), confidence: 0.95 },
            DetectedBox { bbox: [10, 62, 120, 80], text: "1:109 98".into(), confidence: 0.94 },
            DetectedBox { bbox: [10, 120, 120, 138], text: "COMPETING TRADES".into(), confidence: 0.99 },
            DetectedBox { bbox: [10, 150, 120, 168], text: "1:10850 434".into(), confidence: 0.85 },
            DetectedBox { bbox: [10, 172, 120, 190], text: "1:108 3888".into(), confidence: 0.94 },
        ];
        let parsed = parse_order_book(&boxes);
        assert_eq!(parsed.available.len(), 2);
        assert_eq!(parsed.competing.len(), 1);
        assert!((parsed.competing[0].right - 108.0).abs() < 1e-6);
    }
}
