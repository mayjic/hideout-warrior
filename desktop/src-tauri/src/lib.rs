mod capture;
mod client;
mod config;
mod ocr;

use crate::capture::{
    capture_region_rgb, get_virtual_screen_bounds, is_alt_held, is_image_mostly_black,
    set_exclude_from_capture,
};
use crate::client::{
    build_http_client, check_server_me, fetch_server_leagues, post_ocr_plan, PlanRequestPayload,
};
use crate::config::{load_config, save_config, DesktopConfig, ScreenRect};
use crate::ocr::{clean_currency_label, parse_order_book, resolve_models_dir, DetectedBox, OcrEngine};
use image::RgbImage;
use serde::Serialize;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, ShortcutState};

#[derive(Clone, Serialize)]
pub struct ScanReport {
    pub timestamp_ms: u64,
    pub status: String,
    pub alt_held: bool,
    pub ocr_ms: f64,
    pub want_name: String,
    pub have_name: String,
    pub available_count: usize,
    pub competing_count: usize,
    pub raw_boxes: Vec<DetectedBox>,
    pub plan_response: Option<Value>,
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct OverlayPayload {
    pub visible: bool,
    pub show_boxes: bool,
    pub alt_box: ScreenRect,
    pub want_box: ScreenRect,
    pub have_box: ScreenRect,
    pub report: Option<ScanReport>,
    pub virtual_bounds: ScreenRect,
}

#[derive(Clone, Serialize)]
pub struct RuntimeStatus {
    pub running: bool,
    pub show_boxes: bool,
    pub models_ready: bool,
    pub models_dir: Option<String>,
    pub models_error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct CalibrationStatePayload {
    pub phase: String,
    pub target: String,
    pub remaining_sec: u64,
    pub screenshot_data_url: Option<String>,
    pub virtual_bounds: ScreenRect,
    pub is_black_frame: bool,
}

#[derive(Clone, Serialize)]
pub struct BoxPreviewsPayload {
    pub alt_url: Option<String>,
    pub want_url: Option<String>,
    pub have_url: Option<String>,
    pub want_text: String,
    pub have_text: String,
    pub is_black: bool,
}

#[derive(Default)]
struct LabelCache {
    want: Option<(u64, String)>,
    have: Option<(u64, String)>,
}

struct SharedState {
    config: DesktopConfig,
    running: bool,
    show_boxes: bool,
    calibrating: bool,
    models_ready: bool,
    models_dir: Option<String>,
    models_error: Option<String>,
    last_report: Option<ScanReport>,
    overlay_shown: bool,
    overlay_bounds: Option<(i32, i32, i32, i32)>,
}

struct AppContext {
    state: Mutex<SharedState>,
    engine: Mutex<Option<OcrEngine>>,
    label_cache: Mutex<LabelCache>,
    http: reqwest::Client,
}

fn fast_image_hash(img: &RgbImage) -> u64 {
    let raw = img.as_raw();
    let mut h: u64 = 0xcbf29ce484222325;
    let step = (raw.len() / 256).max(3);
    for &b in raw.iter().step_by(step) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^ ((img.width() as u64) << 32) ^ (img.height() as u64)
}

fn try_load_engine(cfg: &DesktopConfig) -> (Option<OcrEngine>, Option<String>, Option<String>) {
    if !cfg.models_dir.trim().is_empty() {
        return match resolve_models_dir(&cfg.models_dir) {
            Ok(dir) => match OcrEngine::load(&dir) {
                Ok(eng) => {
                    let path_str = eng.models_dir.display().to_string();
                    (Some(eng), Some(path_str), None)
                }
                Err(e) => (None, None, Some(e)),
            },
            Err(e) => (None, None, Some(e)),
        };
    }

    #[cfg(feature = "embed-models")]
    {
        match OcrEngine::load_embedded() {
            Ok(eng) => return (Some(eng), Some("Embedded in executable".to_string()), None),
            Err(e) => return (None, None, Some(e)),
        }
    }

    #[cfg(not(feature = "embed-models"))]
    match resolve_models_dir(&cfg.models_dir) {
        Ok(dir) => match OcrEngine::load(&dir) {
            Ok(eng) => {
                let path_str = eng.models_dir.display().to_string();
                (Some(eng), Some(path_str), None)
            }
            Err(e) => (None, None, Some(e)),
        },
        Err(e) => (None, None, Some(e)),
    }
}

fn runtime_status_snapshot(st: &SharedState) -> RuntimeStatus {
    RuntimeStatus {
        running: st.running,
        show_boxes: st.show_boxes,
        models_ready: st.models_ready,
        models_dir: st.models_dir.clone(),
        models_error: st.models_error.clone(),
    }
}

fn sync_overlay_window(app: &AppHandle, st: &mut SharedState) {
    let should_show = st.running || st.show_boxes || st.calibrating;
    if let Some(win) = app.get_webview_window("overlay") {
        let vb = get_virtual_screen_bounds();
        let bounds_key = (vb.x, vb.y, vb.w, vb.h);
        if should_show && st.overlay_bounds != Some(bounds_key) {
            let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
                x: vb.x,
                y: vb.y,
            }));
            let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
                width: vb.w.max(1) as u32,
                height: vb.h.max(1) as u32,
            }));
            if !st.calibrating {
                let _ = win.set_ignore_cursor_events(true);
            }
            #[cfg(windows)]
            if let Ok(hwnd) = win.hwnd() {
                let _ = set_exclude_from_capture(hwnd.0 as isize);
            }
            st.overlay_bounds = Some(bounds_key);
        }
        if st.overlay_shown != should_show {
            if should_show {
                if !st.calibrating {
                    let _ = win.set_ignore_cursor_events(true);
                }
                let _ = win.show();
            } else {
                let _ = win.hide();
            }
            st.overlay_shown = should_show;
        }
    }
}

fn emit_overlay_update(app: &AppHandle, st: &mut SharedState) {
    sync_overlay_window(app, st);
    let payload = OverlayPayload {
        visible: st.running || st.show_boxes,
        show_boxes: st.show_boxes,
        alt_box: st.config.alt_box.clone(),
        want_box: st.config.want_box.clone(),
        have_box: st.config.have_box.clone(),
        report: st.last_report.clone(),
        virtual_bounds: get_virtual_screen_bounds(),
    };
    let _ = app.emit("overlay-update", payload);
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn run_single_scan(ctx: Arc<AppContext>, force: bool) -> ScanReport {
    let alt = is_alt_held();
    let cfg = {
        let st = ctx.state.lock().unwrap();
        if !force && st.running && !st.config.keep_ocr_running && !alt {
            return ScanReport {
                timestamp_ms: now_epoch_ms(),
                status: "WAITING_ALT".to_string(),
                alt_held: false,
                ocr_ms: 0.0,
                want_name: String::new(),
                have_name: String::new(),
                available_count: 0,
                competing_count: 0,
                raw_boxes: Vec::new(),
                plan_response: None,
                error: None,
            };
        }
        st.config.clone()
    };

    let t0 = Instant::now();
    let ctx_ocr = ctx.clone();
    let cfg_ocr = cfg.clone();

    let scan_res = tokio::task::spawn_blocking(move || -> Result<(Vec<DetectedBox>, String, String), String> {
        let mut eng_guard = ctx_ocr.engine.lock().unwrap();
        if eng_guard.is_none() {
            let (eng, dir_str, err) = try_load_engine(&cfg_ocr);
            let mut st = ctx_ocr.state.lock().unwrap();
            st.models_ready = eng.is_some();
            st.models_dir = dir_str;
            st.models_error = err.clone();
            *eng_guard = eng;
        }
        let err_fallback = {
            ctx_ocr
                .state
                .lock()
                .unwrap()
                .models_error
                .clone()
                .unwrap_or_else(|| "Models not loaded".into())
        };
        let eng = eng_guard.as_mut().ok_or(err_fallback)?;

        // Scan ALT book directly at 1.0x (det internally upscales short side to 480)
        let alt_rgb = capture_region_rgb(&cfg_ocr.alt_box)?;
        let alt_boxes = eng.scan_rgb(&alt_rgb, 1.0)?;

        // Only re-OCR I WANT / I HAVE when pixels actually changed
        let mut cache = ctx_ocr.label_cache.lock().unwrap();
        let want_name = if cfg_ocr.want_box.is_valid() {
            match capture_region_rgb(&cfg_ocr.want_box) {
                Ok(im) => {
                    let h = fast_image_hash(&im);
                    if let Some((prev_h, prev_name)) = &cache.want {
                        if *prev_h == h {
                            prev_name.clone()
                        } else {
                            let parsed = eng
                                .scan_rgb(&im, 1.5)
                                .map(|bs| {
                                    let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                                    clean_currency_label(&raw)
                                })
                                .unwrap_or_default();
                            cache.want = Some((h, parsed.clone()));
                            parsed
                        }
                    } else {
                        let parsed = eng
                            .scan_rgb(&im, 1.5)
                            .map(|bs| {
                                let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                                clean_currency_label(&raw)
                            })
                            .unwrap_or_default();
                        cache.want = Some((h, parsed.clone()));
                        parsed
                    }
                }
                Err(_) => String::new(),
            }
        } else {
            String::new()
        };

        let have_name = if cfg_ocr.have_box.is_valid() {
            match capture_region_rgb(&cfg_ocr.have_box) {
                Ok(im) => {
                    let h = fast_image_hash(&im);
                    if let Some((prev_h, prev_name)) = &cache.have {
                        if *prev_h == h {
                            prev_name.clone()
                        } else {
                            let parsed = eng
                                .scan_rgb(&im, 1.5)
                                .map(|bs| {
                                    let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                                    clean_currency_label(&raw)
                                })
                                .unwrap_or_default();
                            cache.have = Some((h, parsed.clone()));
                            parsed
                        }
                    } else {
                        let parsed = eng
                            .scan_rgb(&im, 1.5)
                            .map(|bs| {
                                let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                                clean_currency_label(&raw)
                            })
                            .unwrap_or_default();
                        cache.have = Some((h, parsed.clone()));
                        parsed
                    }
                }
                Err(_) => String::new(),
            }
        } else {
            String::new()
        };

        Ok((alt_boxes, want_name, have_name))
    })
    .await
    .map_err(|e| format!("OCR task panic: {e}"))
    .and_then(|inner| inner);

    let ocr_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let now_ms = now_epoch_ms();

    match scan_res {
        Err(err) => ScanReport {
            timestamp_ms: now_ms,
            status: "ERROR".to_string(),
            alt_held: alt,
            ocr_ms,
            want_name: String::new(),
            have_name: String::new(),
            available_count: 0,
            competing_count: 0,
            raw_boxes: Vec::new(),
            plan_response: None,
            error: Some(err),
        },
        Ok((alt_boxes, want_name, have_name)) => {
            let book = parse_order_book(&alt_boxes);
            if book.available.is_empty() || book.competing.is_empty() {
                return ScanReport {
                    timestamp_ms: now_ms,
                    status: "NO_READ".to_string(),
                    alt_held: alt,
                    ocr_ms,
                    want_name,
                    have_name,
                    available_count: book.available.len(),
                    competing_count: book.competing.len(),
                    raw_boxes: alt_boxes,
                    plan_response: None,
                    error: None,
                };
            }

            let req = PlanRequestPayload {
                league: cfg.league.clone(),
                want_name: want_name.clone(),
                have_name: have_name.clone(),
                available_tiers: book.available.clone(),
                competing_tiers: book.competing.clone(),
                strategy: cfg.strategy.clone(),
                budget_div: cfg.budget_div,
                budget_currency: cfg.budget_currency.clone(),
                fallback_quote: cfg.fallback_quote.clone(),
                auto_skip_thin_walls: cfg.auto_skip_thin_walls,
                push_live: cfg.push_live_enabled,
            };

            match post_ocr_plan(&ctx.http, &cfg.server_url, &cfg.push_token, &req).await {
                Ok(plan_val) => ScanReport {
                    timestamp_ms: now_ms,
                    status: "OK".to_string(),
                    alt_held: alt,
                    ocr_ms,
                    want_name,
                    have_name,
                    available_count: book.available.len(),
                    competing_count: book.competing.len(),
                    raw_boxes: alt_boxes,
                    plan_response: Some(plan_val),
                    error: None,
                },
                Err(e) => ScanReport {
                    timestamp_ms: now_ms,
                    status: "ENGINE_ERR".to_string(),
                    alt_held: alt,
                    ocr_ms,
                    want_name,
                    have_name,
                    available_count: book.available.len(),
                    competing_count: book.competing.len(),
                    raw_boxes: alt_boxes,
                    plan_response: None,
                    error: Some(e),
                },
            }
        }
    }
}

#[tauri::command]
fn get_config(ctx: State<'_, Arc<AppContext>>) -> DesktopConfig {
    ctx.state.lock().unwrap().config.clone()
}

#[tauri::command]
fn save_desktop_config(
    app: AppHandle,
    ctx: State<'_, Arc<AppContext>>,
    cfg: DesktopConfig,
) -> Result<DesktopConfig, String> {
    save_config(&cfg)?;
    let models_changed = {
        let st = ctx.state.lock().unwrap();
        st.config.models_dir != cfg.models_dir
    };
    if models_changed {
        let (eng, dir_str, err) = try_load_engine(&cfg);
        *ctx.engine.lock().unwrap() = eng;
        let mut st = ctx.state.lock().unwrap();
        st.models_ready = dir_str.is_some();
        st.models_dir = dir_str;
        st.models_error = err;
    }
    let mut st = ctx.state.lock().unwrap();
    st.config = cfg.clone();
    *ctx.label_cache.lock().unwrap() = LabelCache::default();
    emit_overlay_update(&app, &mut st);
    Ok(cfg)
}

#[tauri::command]
fn get_runtime_status(ctx: State<'_, Arc<AppContext>>) -> RuntimeStatus {
    let st = ctx.state.lock().unwrap();
    runtime_status_snapshot(&st)
}

#[tauri::command]
fn set_overlay_running(
    app: AppHandle,
    ctx: State<'_, Arc<AppContext>>,
    running: bool,
) -> RuntimeStatus {
    let mut st = ctx.state.lock().unwrap();
    st.running = running;
    if !running {
        st.last_report = None;
    }
    emit_overlay_update(&app, &mut st);
    let rt = runtime_status_snapshot(&st);
    let _ = app.emit("runtime-status", rt.clone());
    rt
}

#[tauri::command]
fn set_show_boxes(
    app: AppHandle,
    ctx: State<'_, Arc<AppContext>>,
    show: bool,
) -> RuntimeStatus {
    let mut st = ctx.state.lock().unwrap();
    st.show_boxes = show;
    emit_overlay_update(&app, &mut st);
    let rt = runtime_status_snapshot(&st);
    let _ = app.emit("runtime-status", rt.clone());
    rt
}

#[tauri::command]
async fn trigger_test_scan(
    app: AppHandle,
    ctx: State<'_, Arc<AppContext>>,
) -> Result<ScanReport, String> {
    let report = run_single_scan(ctx.inner().clone(), true).await;
    {
        let mut st = ctx.state.lock().unwrap();
        st.last_report = Some(report.clone());
        emit_overlay_update(&app, &mut st);
    }
    let _ = app.emit("ocr-scan-result", report.clone());
    Ok(report)
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn encode_rgb_jpeg_data_url(rgb: &RgbImage, quality: u8) -> Result<String, String> {
    let mut buf: Vec<u8> = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode_image(rgb)
        .map_err(|e| format!("Failed encoding JPEG: {e}"))?;
    Ok(format!("data:image/jpeg;base64,{}", encode_base64(&buf)))
}

fn capture_fullscreen_jpeg_data_url(vb: &ScreenRect) -> Result<(String, bool), String> {
    let rgb = capture_region_rgb(vb)?;
    let is_black = is_image_mostly_black(&rgb);
    let url = encode_rgb_jpeg_data_url(&rgb, 82)?;
    Ok((url, is_black))
}

#[tauri::command]
async fn capture_box_previews(
    ctx: State<'_, Arc<AppContext>>,
) -> Result<BoxPreviewsPayload, String> {
    let cfg = ctx.state.lock().unwrap().config.clone();
    let ctx_c = ctx.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<BoxPreviewsPayload, String> {
        let mut alt_url = None;
        let mut want_url = None;
        let mut have_url = None;
        let mut is_black = false;

        if cfg.alt_box.is_valid() {
            if let Ok(rgb) = capture_region_rgb(&cfg.alt_box) {
                if is_image_mostly_black(&rgb) {
                    is_black = true;
                }
                alt_url = encode_rgb_jpeg_data_url(&rgb, 85).ok();
            }
        }
        let mut want_text = String::new();
        let mut have_text = String::new();

        let mut eng_guard = ctx_c.engine.lock().unwrap();
        if eng_guard.is_none() {
            let (eng, dir_str, err) = try_load_engine(&cfg);
            let mut st = ctx_c.state.lock().unwrap();
            st.models_ready = eng.is_some();
            st.models_dir = dir_str;
            st.models_error = err;
            *eng_guard = eng;
        }

        if cfg.want_box.is_valid() {
            if let Ok(rgb) = capture_region_rgb(&cfg.want_box) {
                want_url = encode_rgb_jpeg_data_url(&rgb, 88).ok();
                if let Some(eng) = eng_guard.as_mut() {
                    want_text = eng
                        .scan_rgb(&rgb, 1.5)
                        .map(|bs| {
                            let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                            clean_currency_label(&raw)
                        })
                        .unwrap_or_default();
                }
            }
        }

        if cfg.have_box.is_valid() {
            if let Ok(rgb) = capture_region_rgb(&cfg.have_box) {
                have_url = encode_rgb_jpeg_data_url(&rgb, 88).ok();
                if let Some(eng) = eng_guard.as_mut() {
                    have_text = eng
                        .scan_rgb(&rgb, 1.5)
                        .map(|bs| {
                            let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                            clean_currency_label(&raw)
                        })
                        .unwrap_or_default();
                }
            }
        }

        Ok(BoxPreviewsPayload {
            alt_url,
            want_url,
            have_url,
            want_text,
            have_text,
            is_black,
        })
    })
    .await
    .map_err(|e| format!("Preview capture panic: {e}"))?
}

#[tauri::command]
async fn start_box_calibration(
    app: AppHandle,
    ctx: State<'_, Arc<AppContext>>,
    target: String,
    delay_sec: u64,
) -> Result<(), String> {
    if !matches!(target.as_str(), "alt_box" | "want_box" | "have_box") {
        return Err(format!("Unknown calibration target: {target}"));
    }

    let vb = get_virtual_screen_bounds();
    {
        let mut st = ctx.state.lock().unwrap();
        st.calibrating = true;
        sync_overlay_window(&app, &mut st);
    }

    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.show();
    }

    if delay_sec > 0 {
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.minimize();
        }
        for rem in (1..=delay_sec).rev() {
            let _ = app.emit(
                "calibration-state",
                CalibrationStatePayload {
                    phase: "countdown".to_string(),
                    target: target.clone(),
                    remaining_sec: rem,
                    screenshot_data_url: None,
                    virtual_bounds: vb.clone(),
                    is_black_frame: false,
                },
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    // Hide the transparent overlay before BitBlt so WebView2 never interferes with screen capture
    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.hide();
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    let vb_cap = vb.clone();
    let (data_url, is_black_frame) =
        tokio::task::spawn_blocking(move || capture_fullscreen_jpeg_data_url(&vb_cap))
            .await
            .map_err(|e| format!("Calibration capture panic: {e}"))??;

    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
            x: vb.x,
            y: vb.y,
        }));
        let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
            width: vb.w.max(1) as u32,
            height: vb.h.max(1) as u32,
        }));
        let _ = win.set_ignore_cursor_events(false);
        let _ = win.show();
        let _ = win.set_focus();
    }

    let _ = app.emit(
        "calibration-state",
        CalibrationStatePayload {
            phase: "snip".to_string(),
            target,
            remaining_sec: 0,
            screenshot_data_url: Some(data_url),
            virtual_bounds: vb,
            is_black_frame,
        },
    );

    Ok(())
}

#[tauri::command]
fn finish_box_calibration(
    app: AppHandle,
    ctx: State<'_, Arc<AppContext>>,
    target: String,
    rect: Option<ScreenRect>,
) -> Result<DesktopConfig, String> {
    let updated_cfg = {
        let mut st = ctx.state.lock().unwrap();
        st.calibrating = false;
        *ctx.label_cache.lock().unwrap() = LabelCache::default();
        if let Some(r) = rect {
            if r.is_valid() {
                match target.as_str() {
                    "alt_box" => st.config.alt_box = r,
                    "want_box" => st.config.want_box = r,
                    "have_box" => st.config.have_box = r,
                    _ => return Err(format!("Unknown calibration target: {target}")),
                }
                save_config(&st.config)?;
            }
        }
        emit_overlay_update(&app, &mut st);
        st.config.clone()
    };

    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.set_ignore_cursor_events(true);
    }

    let _ = app.emit(
        "calibration-state",
        CalibrationStatePayload {
            phase: "idle".to_string(),
            target: String::new(),
            remaining_sec: 0,
            screenshot_data_url: None,
            virtual_bounds: get_virtual_screen_bounds(),
            is_black_frame: false,
        },
    );
    let _ = app.emit("config-updated", updated_cfg.clone());

    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }

    Ok(updated_cfg)
}

#[tauri::command]
async fn ping_server(
    ctx: State<'_, Arc<AppContext>>,
    server_url: String,
) -> Result<Value, String> {
    check_server_me(&ctx.http, &server_url).await
}

#[tauri::command]
async fn get_leagues(
    ctx: State<'_, Arc<AppContext>>,
    server_url: String,
) -> Result<Value, String> {
    fetch_server_leagues(&ctx.http, &server_url).await
}

fn toggle_overlay_state(app: &AppHandle, ctx: &Arc<AppContext>) {
    let mut st = ctx.state.lock().unwrap();
    st.running = !st.running;
    if !st.running {
        st.last_report = None;
    }
    emit_overlay_update(app, &mut st);
    let rt = runtime_status_snapshot(&st);
    let _ = app.emit("runtime-status", rt);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = load_config();
    let (engine, models_dir, models_error) = try_load_engine(&cfg);
    let http = build_http_client().expect("HTTP client initialization failed");
    let ctx = Arc::new(AppContext {
        state: Mutex::new(SharedState {
            config: cfg,
            running: false,
            show_boxes: false,
            calibrating: false,
            models_ready: engine.is_some(),
            models_dir,
            models_error,
            last_report: None,
            overlay_shown: false,
            overlay_bounds: None,
        }),
        engine: Mutex::new(engine),
        label_cache: Mutex::new(LabelCache::default()),
        http,
    });

    tauri::Builder::default()
        .manage(ctx.clone())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler({
                    let ctx = ctx.clone();
                    move |app, shortcut, event| {
                        if event.state != ShortcutState::Pressed {
                            return;
                        }
                        if shortcut.matches(tauri_plugin_global_shortcut::Modifiers::empty(), Code::F9) {
                            toggle_overlay_state(app, &ctx);
                        } else if shortcut.matches(tauri_plugin_global_shortcut::Modifiers::empty(), Code::F10) {
                            let mut st = ctx.state.lock().unwrap();
                            st.show_boxes = !st.show_boxes;
                            emit_overlay_update(app, &mut st);
                        } else if shortcut.matches(tauri_plugin_global_shortcut::Modifiers::empty(), Code::F8) {
                            let app_h = app.clone();
                            let ctx_c = ctx.clone();
                            tauri::async_runtime::spawn(async move {
                                let rep = run_single_scan(ctx_c.clone(), true).await;
                                {
                                    let mut st = ctx_c.state.lock().unwrap();
                                    st.last_report = Some(rep.clone());
                                    emit_overlay_update(&app_h, &mut st);
                                }
                                let _ = app_h.emit("ocr-scan-result", rep);
                            });
                        }
                    }
                })
                .build(),
        )
        .setup({
            let ctx = ctx.clone();
            move |app| {
                let gs = app.global_shortcut();
                let _ = gs.register("F9");
                let _ = gs.register("F10");
                let _ = gs.register("F8");

                let show_i = MenuItem::with_id(app, "show", "Show Hideout Warrior", true, None::<&str>)?;
                let toggle_i = MenuItem::with_id(app, "toggle", "Toggle Overlay (F9)", true, None::<&str>)?;
                let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
                let menu = Menu::with_items(app, &[&show_i, &toggle_i, &quit_i])?;
                let tray_ctx = ctx.clone();
                let _tray = TrayIconBuilder::new()
                    .icon(app.default_window_icon().unwrap().clone())
                    .tooltip("Hideout Warrior (F9 Overlay • F10 Boxes • F8 Scan)")
                    .menu(&menu)
                    .on_menu_event(move |app, event| match event.id.as_ref() {
                        "show" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.set_focus();
                            }
                        }
                        "toggle" => toggle_overlay_state(app, &tray_ctx),
                        "quit" => app.exit(0),
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let tauri::tray::TrayIconEvent::DoubleClick { .. } = event {
                            if let Some(w) = tray.app_handle().get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.set_focus();
                            }
                        }
                    })
                    .build(app)?;

                // Background live OCR loop
                let app_handle = app.handle().clone();
                let loop_ctx = ctx.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        let (is_running, is_calibrating, keep_running, interval_ms) = {
                            let st = loop_ctx.state.lock().unwrap();
                            (
                                st.running,
                                st.calibrating,
                                st.config.keep_ocr_running,
                                st.config.scan_interval_ms.max(150),
                            )
                        };
                        if is_running && !is_calibrating {
                            let rep = run_single_scan(loop_ctx.clone(), false).await;
                            if rep.status == "WAITING_ALT" {
                                let mut st = loop_ctx.state.lock().unwrap();
                                if !keep_running && st.last_report.is_some() {
                                    st.last_report = None;
                                    emit_overlay_update(&app_handle, &mut st);
                                }
                            } else {
                                {
                                    let mut st = loop_ctx.state.lock().unwrap();
                                    st.last_report = Some(rep.clone());
                                    emit_overlay_update(&app_handle, &mut st);
                                }
                                let _ = app_handle.emit("ocr-scan-result", rep);
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(interval_ms)).await;
                    }
                });

                Ok(())
            }
        })
        .on_window_event({
            let ctx = ctx.clone();
            move |window, event| {
                if window.label() == "main" {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        let min_tray = ctx.state.lock().unwrap().config.minimize_to_tray;
                        if min_tray {
                            api.prevent_close();
                            let _ = window.hide();
                        } else {
                            window.app_handle().exit(0);
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_desktop_config,
            get_runtime_status,
            set_overlay_running,
            set_show_boxes,
            trigger_test_scan,
            ping_server,
            get_leagues,
            start_box_calibration,
            finish_box_calibration,
            capture_box_previews,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Hideout Warrior Desktop");
}
