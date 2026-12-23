use chrono::Utc;
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl ScreenRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn is_valid(&self) -> bool {
        self.w > 0 && self.h > 0
    }

    pub fn clamp_to(&self, max_w: u32, max_h: u32) -> Self {
        if max_w == 0 || max_h == 0 || !self.is_valid() {
            return Self::new(0, 0, 0, 0);
        }
        let x1 = self.x.clamp(0, max_w as i32);
        let y1 = self.y.clamp(0, max_h as i32);
        let x2 = (self.x + self.w).clamp(x1, max_w as i32);
        let y2 = (self.y + self.h).clamp(y1, max_h as i32);
        Self::new(x1, y1, x2 - x1, y2 - y1)
    }

    pub fn crop_from(&self, img: &RgbImage) -> Option<RgbImage> {
        let clamped = self.clamp_to(img.width(), img.height());
        if !clamped.is_valid() {
            return None;
        }
        Some(
            image::imageops::crop_imm(
                img,
                clamped.x as u32,
                clamped.y as u32,
                clamped.w as u32,
                clamped.h as u32,
            )
            .to_image(),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureDisplay {
    pub id: String,
    pub bounds: ScreenRect,
    pub primary: bool,
}
pub fn resolve_capture_target(id: &str) -> Result<ScreenRect, String> {
    if id.is_empty() {
        return find_poe2_client_bounds().ok_or_else(|| {
            "PoE 2 window not found. Open the game or select a display in Calibration.".to_string()
        });
    }
    list_capture_displays()?
        .into_iter()
        .find(|d| d.id == id)
        .map(|d| d.bounds)
        .ok_or_else(|| {
            "Selected capture display is unavailable. Select another display in Calibration."
                .to_string()
        })
}
pub fn list_capture_displays() -> Result<Vec<CaptureDisplay>, String> {
    win32::list_capture_displays()
}
#[cfg(target_os = "windows")]
mod win32 {
    use super::{CaptureDisplay, ScreenRect};
    use image::RgbImage;
    use std::ffi::c_void;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR,
        MONITORINFO, MONITORINFOEXW, SRCCOPY,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetClientRect, GetForegroundWindow, GetSystemMetrics,
        GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible, SetWindowDisplayAffinity,
        SetWindowPos, HWND_TOPMOST, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN,
        SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        WDA_EXCLUDEFROMCAPTURE,
    };

    pub fn list_capture_displays() -> Result<Vec<CaptureDisplay>, String> {
        unsafe extern "system" fn collect(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            let displays = &mut *(data.0 as *mut Vec<CaptureDisplay>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
                let r = info.monitorInfo.rcMonitor;
                let len = info
                    .szDevice
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(info.szDevice.len());
                displays.push(CaptureDisplay {
                    id: String::from_utf16_lossy(&info.szDevice[..len]),
                    bounds: ScreenRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top),
                    primary: info.monitorInfo.dwFlags & 1 != 0,
                });
            }
            BOOL(1)
        }
        let mut displays = Vec::new();
        if unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(collect),
                LPARAM(&mut displays as *mut _ as isize),
            )
        }
        .as_bool()
        {
            Ok(displays)
        } else {
            Err("Could not enumerate displays".to_string())
        }
    }

    pub fn get_virtual_screen_bounds() -> ScreenRect {
        unsafe {
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            ScreenRect::new(x, y, w, h)
        }
    }

    pub fn get_primary_monitor_bounds() -> ScreenRect {
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN);
            let h = GetSystemMetrics(SM_CYSCREEN);
            ScreenRect::new(0, 0, w, h)
        }
    }

    pub fn capture_region_rgb(rect: ScreenRect) -> Result<RgbImage, String> {
        if !rect.is_valid() {
            return Err(format!("Invalid capture rect: {rect:?}"));
        }

        let w = rect.w;
        let h = rect.h;
        unsafe {
            let screen_dc = GetDC(HWND::default());
            if screen_dc.is_invalid() {
                return Err("Win32 GetDC(NULL) failed".to_string());
            }

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return Err("Win32 CreateCompatibleDC failed".to_string());
            }

            let bitmap = CreateCompatibleBitmap(screen_dc, w, h);
            if bitmap.is_invalid() {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return Err("Win32 CreateCompatibleBitmap failed".to_string());
            }

            let old_obj = SelectObject(mem_dc, bitmap);
            let blit_res = BitBlt(
                mem_dc,
                0,
                0,
                w,
                h,
                screen_dc,
                rect.x,
                rect.y,
                SRCCOPY | CAPTUREBLT,
            );

            if let Err(err) = blit_res {
                let _ = SelectObject(mem_dc, old_obj);
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return Err(format!("Win32 BitBlt failed: {err}"));
            }

            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };

            let pixel_count = (w as usize) * (h as usize);
            let mut bgra = vec![0u8; pixel_count * 4];
            let scanlines = GetDIBits(
                mem_dc,
                bitmap,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            );

            let _ = SelectObject(mem_dc, old_obj);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);

            if scanlines == 0 {
                return Err("Win32 GetDIBits returned 0 scanlines".to_string());
            }

            let mut rgb = Vec::with_capacity(pixel_count * 3);
            for px in bgra.chunks_exact(4) {
                rgb.push(px[2]); // R
                rgb.push(px[1]); // G
                rgb.push(px[0]); // B
            }

            RgbImage::from_raw(w as u32, h as u32, rgb)
                .ok_or_else(|| "Failed to construct RgbImage from GDI buffer".to_string())
        }
    }

    pub fn is_alt_held() -> bool {
        unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 }
    }

    pub fn set_exclude_from_capture(hwnd: isize) -> Result<(), String> {
        if hwnd == 0 {
            return Err("Null HWND passed to set_exclude_from_capture".to_string());
        }
        unsafe {
            SetWindowDisplayAffinity(HWND(hwnd as *mut c_void), WDA_EXCLUDEFROMCAPTURE)
                .map_err(|e| format!("SetWindowDisplayAffinity failed: {e}"))
        }
    }

    pub fn set_window_bounds_topmost(hwnd: isize, rect: ScreenRect) -> Result<(), String> {
        if hwnd == 0 {
            return Err("Null HWND passed to set_window_bounds_topmost".to_string());
        }
        unsafe {
            SetWindowPos(
                HWND(hwnd as *mut c_void),
                HWND_TOPMOST,
                rect.x,
                rect.y,
                rect.w.max(1),
                rect.h.max(1),
                SWP_NOACTIVATE,
            )
            .map_err(|e| format!("SetWindowPos failed: {e}"))
        }
    }

    pub fn show_window_topmost_noactivate(hwnd: isize, rect: ScreenRect) -> Result<(), String> {
        if hwnd == 0 {
            return Err("Null HWND passed to show_window_topmost_noactivate".to_string());
        }
        unsafe {
            SetWindowPos(
                HWND(hwnd as *mut c_void),
                HWND_TOPMOST,
                rect.x,
                rect.y,
                rect.w.max(1),
                rect.h.max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .map_err(|e| format!("SetWindowPos (SWP_SHOWWINDOW) failed: {e}"))
        }
    }

    struct EnumSearchState {
        found: Option<ScreenRect>,
    }

    unsafe extern "system" fn enum_poe2_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }

        let mut matched = false;

        let mut class_buf = [0u16; 128];
        let class_len = GetClassNameW(hwnd, &mut class_buf);
        if class_len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
            if class_name.eq_ignore_ascii_case("POEWindowClass") {
                matched = true;
            }
        }

        if !matched {
            let title_len = GetWindowTextLengthW(hwnd);
            if title_len > 0 {
                let mut title_buf = vec![0u16; (title_len as usize) + 1];
                let copied = GetWindowTextW(hwnd, &mut title_buf);
                if copied > 0 {
                    let title = String::from_utf16_lossy(&title_buf[..copied as usize]);
                    let lower = title.to_ascii_lowercase();
                    if lower.contains("path of exile 2") || lower == "path of exile" {
                        matched = true;
                    }
                }
            }
        }

        if matched {
            let mut client = RECT::default();
            if GetClientRect(hwnd, &mut client).is_ok() {
                let mut origin = POINT { x: 0, y: 0 };
                let _ = ClientToScreen(hwnd, &mut origin);
                let rect = ScreenRect::new(
                    origin.x,
                    origin.y,
                    client.right - client.left,
                    client.bottom - client.top,
                );
                if rect.w >= 320 && rect.h >= 240 {
                    let state = &mut *(lparam.0 as *mut EnumSearchState);
                    state.found = Some(rect);
                    return BOOL(0);
                }
            }
        }

        BOOL(1)
    }

    pub fn find_poe2_client_bounds() -> Option<ScreenRect> {
        let mut state = EnumSearchState { found: None };
        unsafe {
            let _ = EnumWindows(
                Some(enum_poe2_window),
                LPARAM((&mut state as *mut EnumSearchState) as isize),
            );
        }
        state.found
    }

    pub fn focused_poe2_client_bounds() -> Option<ScreenRect> {
        let mut state = EnumSearchState { found: None };
        unsafe {
            let hwnd = GetForegroundWindow();
            if !hwnd.is_invalid() {
                let _ =
                    enum_poe2_window(hwnd, LPARAM((&mut state as *mut EnumSearchState) as isize));
            }
        }
        state.found
    }
}

#[cfg(not(target_os = "windows"))]
mod win32 {
    pub fn list_capture_displays() -> Result<Vec<super::CaptureDisplay>, String> {
        Err("Display enumeration is only supported on Windows".to_string())
    }
    use super::ScreenRect;
    use image::RgbImage;

    pub fn get_virtual_screen_bounds() -> ScreenRect {
        ScreenRect::new(0, 0, 1920, 1080)
    }

    pub fn get_primary_monitor_bounds() -> ScreenRect {
        ScreenRect::new(0, 0, 1920, 1080)
    }

    pub fn capture_region_rgb(_rect: ScreenRect) -> Result<RgbImage, String> {
        Err("Win32 GDI screen capture is only supported on Windows".to_string())
    }

    pub fn is_alt_held() -> bool {
        false
    }

    pub fn set_exclude_from_capture(_hwnd: isize) -> Result<(), String> {
        Ok(())
    }

    pub fn set_window_bounds_topmost(_hwnd: isize, _rect: ScreenRect) -> Result<(), String> {
        Ok(())
    }

    pub fn show_window_topmost_noactivate(_hwnd: isize, _rect: ScreenRect) -> Result<(), String> {
        Ok(())
    }

    pub fn find_poe2_client_bounds() -> Option<ScreenRect> {
        None
    }
}

pub fn get_virtual_screen_bounds() -> ScreenRect {
    win32::get_virtual_screen_bounds()
}

pub fn get_primary_monitor_bounds() -> ScreenRect {
    win32::get_primary_monitor_bounds()
}

pub fn capture_region_rgb(rect: ScreenRect) -> Result<RgbImage, String> {
    win32::capture_region_rgb(rect)
}

pub fn capture_fullscreen_rgb() -> Result<RgbImage, String> {
    capture_region_rgb(get_virtual_screen_bounds())
}

pub fn is_alt_held() -> bool {
    win32::is_alt_held()
}

pub fn set_exclude_from_capture(hwnd: isize) -> Result<(), String> {
    win32::set_exclude_from_capture(hwnd)
}

pub fn set_window_bounds_topmost(hwnd: isize, rect: ScreenRect) -> Result<(), String> {
    win32::set_window_bounds_topmost(hwnd, rect)
}

pub fn show_window_topmost_noactivate(hwnd: isize, rect: ScreenRect) -> Result<(), String> {
    win32::show_window_topmost_noactivate(hwnd, rect)
}

pub fn find_poe2_client_bounds() -> Option<ScreenRect> {
    win32::find_poe2_client_bounds()
}

pub fn focused_poe2_client_bounds() -> Option<ScreenRect> {
    #[cfg(windows)]
    return win32::focused_poe2_client_bounds();
    #[cfg(not(windows))]
    None
}

/// Detects dead/black GDI captures (e.g. exclusive fullscreen / minimized / DRM-protected surface).
pub fn is_image_mostly_black(img: &RgbImage) -> bool {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return true;
    }

    let step_x = (w / 48).max(1);
    let step_y = (h / 48).max(1);
    let mut total = 0usize;
    let mut dark = 0usize;

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let p = img.get_pixel(x, y).0;
            let max_ch = p[0].max(p[1]).max(p[2]);
            total += 1;
            if max_ch <= 8 {
                dark += 1;
            }
            x += step_x;
        }
        y += step_y;
    }

    total == 0 || (dark as f32 / total as f32) >= 0.96
}

/// Isolates PoE 2's crisp bright white/gold stack-count digit pixels against a pure black
/// background to dramatically improve OCR accuracy on numbers overlaid over currency icons.
pub fn mask_poe_digits(img: &RgbImage) -> RgbImage {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return RgbImage::new(w, h);
    }

    let len = (w as usize) * (h as usize);
    let mut core = vec![false; len];
    let mut soft = vec![false; len];

    for y in 0..h {
        let row_off = (y as usize) * (w as usize);
        for x in 0..w {
            let [r, g, b] = img.get_pixel(x, y).0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let chroma = max_c - min_c;
            let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);

            let is_white_digit = luma >= 166.0 && chroma <= 68;
            let is_gold_digit =
                luma >= 152.0 && r >= 180 && g >= 145 && r >= b.saturating_add(30) && chroma <= 135;

            if is_white_digit || is_gold_digit {
                core[row_off + (x as usize)] = true;
            } else if luma >= 118.0 && chroma <= 80 {
                soft[row_off + (x as usize)] = true;
            }
        }
    }

    let mut out = RgbImage::from_pixel(w, h, Rgb([0, 0, 0]));
    let wi = w as isize;
    let hi = h as isize;

    for y in 0..h {
        let row_off = (y as usize) * (w as usize);
        for x in 0..w {
            let idx = row_off + (x as usize);
            if core[idx] {
                out.put_pixel(x, y, Rgb([255, 255, 255]));
                continue;
            }
            if soft[idx] {
                let mut touches_core = false;
                'nbr: for dy in -1..=1 {
                    let ny = (y as isize) + dy;
                    if ny < 0 || ny >= hi {
                        continue;
                    }
                    let nrow = (ny as usize) * (w as usize);
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = (x as isize) + dx;
                        if nx >= 0 && nx < wi && core[nrow + (nx as usize)] {
                            touches_core = true;
                            break 'nbr;
                        }
                    }
                }
                if touches_core {
                    out.put_pixel(x, y, Rgb([210, 210, 210]));
                }
            }
        }
    }

    out
}

/// Strictly isolates PoE 2's crisp white top-left stack-count digits (no gold mask)
/// and pads with a 6px black border so PP-OCRv4 detects 1-3 digit stack counts cleanly.
pub fn mask_white_stack_digits(img: &RgbImage) -> RgbImage {
    let w = img.width();
    let h = img.height();
    let pad = 6u32;
    let out_w = w + pad * 2;
    let out_h = h + pad * 2;
    let mut out = RgbImage::from_pixel(out_w, out_h, Rgb([0, 0, 0]));
    if w == 0 || h == 0 {
        return out;
    }

    let len = (w as usize) * (h as usize);
    let mut core = vec![false; len];
    let mut soft = vec![false; len];

    for y in 0..h {
        let row_off = (y as usize) * (w as usize);
        for x in 0..w {
            let [r, g, b] = img.get_pixel(x, y).0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let chroma = max_c - min_c;
            let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);

            if luma >= 185.0 && chroma <= 65 {
                core[row_off + (x as usize)] = true;
            } else if luma >= 135.0 && chroma <= 72 {
                soft[row_off + (x as usize)] = true;
            }
        }
    }

    let wi = w as isize;
    let hi = h as isize;
    for y in 0..h {
        let row_off = (y as usize) * (w as usize);
        for x in 0..w {
            let idx = row_off + (x as usize);
            if core[idx] {
                out.put_pixel(x + pad, y + pad, Rgb([255, 255, 255]));
                continue;
            }
            if soft[idx] {
                let mut touches_core = false;
                'nbr: for dy in -1..=1 {
                    let ny = (y as isize) + dy;
                    if ny < 0 || ny >= hi {
                        continue;
                    }
                    let nrow = (ny as usize) * (w as usize);
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = (x as isize) + dx;
                        if nx >= 0 && nx < wi && core[nrow + (nx as usize)] {
                            touches_core = true;
                            break 'nbr;
                        }
                    }
                }
                if touches_core {
                    out.put_pixel(x + pad, y + pad, Rgb([210, 210, 210]));
                }
            }
        }
    }

    out
}

/// Trims a black-background masked glyph image tightly around non-black foreground pixels
/// and applies a uniform `pad` pixel black border. Returns `None` if no foreground exists.
pub fn trim_foreground_padded(masked: &RgbImage, pad: u32) -> Option<RgbImage> {
    let w = masked.width();
    let h = masked.height();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;

    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = masked.get_pixel(x, y).0;
            if r > 20 || g > 20 || b > 20 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                found = true;
            }
        }
    }
    if !found {
        return None;
    }

    let fw = max_x - min_x + 1;
    let fh = max_y - min_y + 1;
    let mut out = RgbImage::from_pixel(fw + pad * 2, fh + pad * 2, Rgb([0, 0, 0]));
    for y in 0..fh {
        for x in 0..fw {
            out.put_pixel(x + pad, y + pad, *masked.get_pixel(min_x + x, min_y + y));
        }
    }
    Some(out)
}

/// Isolates PoE 2's white top-left stack-count digits using both color neutrality and PoE 2's
/// dark outline halo around each glyph, rejecting bright un-outlined currency artwork glints.
/// Output is tightly cropped around surviving digits with a 6px black pad.
pub fn mask_outlined_stack_digits(img: &RgbImage) -> RgbImage {
    let w = img.width();
    let h = img.height();
    let pad = 6u32;
    if w == 0 || h == 0 {
        return RgbImage::from_pixel(pad * 2, pad * 2, Rgb([0, 0, 0]));
    }

    let wu = w as usize;
    let hu = h as usize;
    let len = wu * hu;
    let mut orig_luma = vec![0.0f32; len];
    let mut orig_chroma = vec![0.0f32; len];
    let mut core = vec![false; len];
    let mut soft = vec![false; len];

    // 864p downscales (h <= 14) blend 1px strokes with dark halos; 1080p (15..=19) and 1440p+ (h > 19)
    // render crisp native 255-luma digits that need higher thresholds to prevent adjacent digits bridging.
    let (core_luma, soft_luma, min_comp_h, dark_luma, min_dark_ratio) = if h <= 14 {
        (130.0f32, 98.0f32, 4usize, 88.0f32, 0.25f32)
    } else if h <= 19 {
        (168.0f32, 122.0f32, 5usize, 90.0f32, 0.28f32)
    } else {
        (
            172.0f32,
            126.0f32,
            ((hu * 28) / 100).max(5),
            90.0f32,
            0.30f32,
        )
    };

    for y in 0..hu {
        let row_off = y * wu;
        for x in 0..wu {
            let [r, g, b] = img.get_pixel(x as u32, y as u32).0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let chroma = max_c - min_c;
            let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
            orig_luma[row_off + x] = luma;
            orig_chroma[row_off + x] = chroma as f32;

            if luma >= core_luma && chroma <= 68 {
                core[row_off + x] = true;
            } else if luma >= soft_luma && chroma <= 75 {
                soft[row_off + x] = true;
            }
        }
    }

    struct CompInfo {
        label: u32,
        min_x: usize,
        max_x: usize,
        min_y: usize,
        max_y: usize,
        mean_chroma: f32,
        keep_halo: bool,
        keep_fb: bool,
    }

    // 8-connected components over core pixels
    let mut labels = vec![0u32; len];
    let mut next_label = 1u32;
    let mut stack: Vec<(usize, usize)> = Vec::with_capacity(64);
    let mut comps: Vec<CompInfo> = Vec::new();

    let max_start_y = ((hu * 60) / 100).max(6);
    let max_start_x = ((wu * 85) / 100).max(8);
    let wi = w as isize;
    let hi = h as isize;

    for sy in 0..hu {
        for sx in 0..wu {
            let start_idx = sy * wu + sx;
            if !core[start_idx] || labels[start_idx] != 0 {
                continue;
            }
            let lbl = next_label;
            next_label += 1;
            let mut min_x = sx;
            let mut min_y = sy;
            let mut max_x = sx;
            let mut max_y = sy;
            let mut comp_px: Vec<(usize, usize)> = Vec::new();

            labels[start_idx] = lbl;
            stack.push((sx, sy));
            while let Some((cx, cy)) = stack.pop() {
                comp_px.push((cx, cy));
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);

                for dy in -1isize..=1 {
                    let ny = cy as isize + dy;
                    if ny < 0 || ny >= hi {
                        continue;
                    }
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx as isize + dx;
                        if nx < 0 || nx >= wi {
                            continue;
                        }
                        let nidx = (ny as usize) * wu + (nx as usize);
                        if core[nidx] && labels[nidx] == 0 {
                            labels[nidx] = lbl;
                            stack.push((nx as usize, ny as usize));
                        }
                    }
                }
            }

            let comp_h = max_y - min_y + 1;
            let comp_w = max_x - min_x + 1;
            let in_zone = min_y <= max_start_y && min_x <= max_start_x;
            let valid_aspect = if min_x <= (wu * 35) / 100 {
                comp_w <= comp_h * 2 + 3
            } else {
                comp_w <= (comp_h * 85) / 100 + 1
            };
            let valid_size = comp_h >= min_comp_h && comp_w <= wu && valid_aspect;
            // Reject solid filled icon-art highlights (e.g. Exalted Orb face): digit strokes stay hollow/sparse.
            let bbox_area = (comp_w * comp_h).max(1);
            let fill_ratio = (comp_px.len() as f32) / (bbox_area as f32);
            let not_solid_blob = !(comp_w >= 8 && comp_h >= 7 && fill_ratio > 0.62);

            // Measure 1-2px outer ring darkness around this component in the original image.
            let mut ring_total = 0usize;
            let mut ring_dark = 0usize;
            let mut visited_ring = std::collections::HashSet::new();
            for &(cx, cy) in &comp_px {
                for dy in -2isize..=2 {
                    let ny = cy as isize + dy;
                    if ny < 0 || ny >= hi {
                        continue;
                    }
                    for dx in -2isize..=2 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx as isize + dx;
                        if nx < 0 || nx >= wi {
                            continue;
                        }
                        let nidx = (ny as usize) * wu + (nx as usize);
                        if labels[nidx] == lbl || core[nidx] {
                            continue;
                        }
                        if visited_ring.insert(nidx) {
                            ring_total += 1;
                            if orig_luma[nidx] <= dark_luma {
                                ring_dark += 1;
                            }
                        }
                    }
                }
            }
            let dark_ratio = if ring_total > 0 {
                (ring_dark as f32) / (ring_total as f32)
            } else {
                0.0
            };

            let mean_chroma = comp_px
                .iter()
                .map(|&(cx, cy)| orig_chroma[cy * wu + cx])
                .sum::<f32>()
                / (comp_px.len().max(1) as f32);

            let keep_halo = valid_size && in_zone && not_solid_blob && dark_ratio >= min_dark_ratio;
            let keep_fb = valid_size && in_zone && not_solid_blob;
            comps.push(CompInfo {
                label: lbl,
                min_x,
                max_x,
                min_y,
                max_y,
                mean_chroma,
                keep_halo,
                keep_fb,
            });
        }
    }

    let use_halo = comps.iter().any(|c| c.keep_halo);
    let mut active: Vec<&CompInfo> = comps
        .iter()
        .filter(|c| if use_halo { c.keep_halo } else { c.keep_fb })
        .collect();
    active.sort_by_key(|c| (c.min_x, c.min_y));

    let mut accepted_label = vec![false; next_label as usize];
    if let Some(first) = active.first() {
        let anchor_max_x = ((wu * 45) / 100).max(6);
        if first.min_x <= anchor_max_x {
            accepted_label[first.label as usize] = true;
            let ref_min_y = first.min_y;
            let ref_max_y = first.max_y;
            let mut prev_max_x = first.max_x;
            let y_tol = 2usize;
            let max_gap = if h <= 14 { 3usize } else { 4usize };
            for c in &active[1..] {
                if c.min_x <= prev_max_x + max_gap + 1
                    && c.min_y.abs_diff(ref_min_y) <= y_tol
                    && c.max_y.abs_diff(ref_max_y) <= y_tol
                    && (h <= 14 || c.mean_chroma <= first.mean_chroma + 14.0)
                {
                    accepted_label[c.label as usize] = true;
                    prev_max_x = prev_max_x.max(c.max_x);
                }
            }
        }
    }

    let chosen = &accepted_label;

    let mut raw_out = RgbImage::from_pixel(w, h, Rgb([0, 0, 0]));
    for y in 0..hu {
        let row_off = y * wu;
        for x in 0..wu {
            let idx = row_off + x;
            let lbl = labels[idx] as usize;
            if lbl > 0 && chosen.get(lbl).copied().unwrap_or(false) {
                raw_out.put_pixel(x as u32, y as u32, Rgb([255, 255, 255]));
                continue;
            }
            if soft[idx] {
                let mut touches_kept = false;
                'nbr: for dy in -1isize..=1 {
                    let ny = y as isize + dy;
                    if ny < 0 || ny >= hi {
                        continue;
                    }
                    let nrow = (ny as usize) * wu;
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as isize + dx;
                        if nx >= 0 && nx < wi {
                            let nlbl = labels[nrow + nx as usize] as usize;
                            if nlbl > 0 && chosen.get(nlbl).copied().unwrap_or(false) {
                                touches_kept = true;
                                break 'nbr;
                            }
                        }
                    }
                }
                if touches_kept {
                    raw_out.put_pixel(x as u32, y as u32, Rgb([210, 210, 210]));
                }
            }
        }
    }

    trim_foreground_padded(&raw_out, pad).unwrap_or_else(|| mask_white_stack_digits(img))
}

/// Parses a PoE 2 `Client.txt` tail and returns whether the most recent non-transitional
/// `[SCENE] Set Source [...]` entry is a Hideout. Ignores `(null)` and `(unknown)` markers.
pub fn parse_poe2_latest_scene_is_hideout(log_tail: &str) -> Option<bool> {
    const MARKER: &str = "[SCENE] Set Source [";
    for line in log_tail.lines().rev() {
        let Some(pos) = line.find(MARKER) else {
            continue;
        };
        let rest = &line[pos + MARKER.len()..];
        let Some(end) = rest.find(']') else {
            continue;
        };
        let scene = rest[..end].trim();
        if scene.is_empty() || scene == "(null)" || scene == "(unknown)" {
            continue;
        }
        return Some(scene.to_ascii_lowercase().contains("hideout"));
    }
    None
}

/// Reads up to the last 128 KB of a PoE 2 `Client.txt` log file and returns whether the player's
/// most recent scene is a Hideout (useful to auto-pause screen capture while mapping).
pub fn poe2_client_log_in_hideout(log_path: &Path) -> Option<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(log_path).ok()?;
    let len = file.metadata().ok()?.len();
    let max_tail = 128 * 1024u64;
    let start = len.saturating_sub(max_tail);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    file.read_to_end(&mut buf).ok()?;
    let tail = String::from_utf8_lossy(&buf);
    parse_poe2_latest_scene_is_hideout(&tail)
}

pub fn save_debug_snapshot(img: &RgbImage, dir: &Path, label: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed creating debug snapshot dir {}: {e}", dir.display()))?;

    let clean_label: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = if clean_label.is_empty() {
        "snapshot".to_string()
    } else {
        clean_label
    };
    let ts = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let path = dir.join(format!("{stem}-{ts}.png"));

    img.save(&path)
        .map_err(|e| format!("Failed saving debug snapshot {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_rect_validation_and_clamping() {
        assert!(!ScreenRect::new(0, 0, 0, 100).is_valid());
        assert!(!ScreenRect::new(0, 0, 100, -5).is_valid());
        let r = ScreenRect::new(-10, 5, 100, 100);
        assert!(r.is_valid());
        assert_eq!(r.clamp_to(50, 50), ScreenRect::new(0, 5, 50, 45));
    }

    #[test]
    fn black_image_and_digit_mask_detection() {
        let black = RgbImage::from_pixel(64, 64, Rgb([2, 2, 2]));
        assert!(is_image_mostly_black(&black));

        let mut img = RgbImage::from_pixel(32, 32, Rgb([40, 35, 25]));
        assert!(!is_image_mostly_black(&img));
        img.put_pixel(10, 10, Rgb([245, 245, 240])); // crisp white digit pixel
        img.put_pixel(11, 10, Rgb([145, 145, 140])); // anti-aliased edge
        img.put_pixel(20, 20, Rgb([220, 185, 90])); // gold digit pixel
        img.put_pixel(5, 5, Rgb([90, 75, 50])); // dim icon background

        let masked = mask_poe_digits(&img);
        assert_eq!(masked.get_pixel(10, 10).0, [255, 255, 255]);
        assert_eq!(masked.get_pixel(11, 10).0, [210, 210, 210]);
        assert_eq!(masked.get_pixel(20, 20).0, [255, 255, 255]);
        assert_eq!(masked.get_pixel(5, 5).0, [0, 0, 0]);
    }

    #[test]
    fn outlined_stack_mask_rejects_unoutlined_glint_and_keeps_dark_halo_digit() {
        let mut img = RgbImage::from_pixel(40, 28, Rgb([45, 42, 38]));
        // Draw a crisp vertical digit '1' with a 1px dark outline halo at top-left
        for y in 2..=12u32 {
            for x in 4..=8u32 {
                img.put_pixel(x, y, Rgb([12, 12, 12]));
            }
        }
        for y in 3..=11u32 {
            img.put_pixel(6, y, Rgb([245, 245, 245]));
        }
        // Bright un-outlined artwork glint inside a bright patch at bottom-right
        for y in 16..=25u32 {
            for x in 24..=36u32 {
                img.put_pixel(x, y, Rgb([150, 160, 180]));
            }
        }
        for y in 18..=23u32 {
            for x in 28..=32u32 {
                img.put_pixel(x, y, Rgb([240, 245, 255]));
            }
        }
        let masked = mask_outlined_stack_digits(&img);
        // Tightly trimmed around the 1px-wide x 9px-tall digit + 6px pad on each side
        assert_eq!(masked.width(), 1 + 12);
        assert_eq!(masked.height(), 9 + 12);
        assert_eq!(masked.get_pixel(6, 6).0, [255, 255, 255]);
    }

    #[test]
    fn outlined_stack_mask_strips_misaligned_right_icon_face_and_crystal_spike() {
        let mut img = RgbImage::from_pixel(36, 24, Rgb([40, 38, 36]));
        // Draw two dark-haloed digits aligned horizontally at y = 3..=13 (x = 2..=6 and x = 9..=13).
        for &(x0, x1) in &[(2u32, 6u32), (9u32, 13u32)] {
            for y in 2..=14u32 {
                for x in (x0 - 1)..=(x1 + 1) {
                    img.put_pixel(x, y, Rgb([10, 10, 10]));
                }
            }
            for x in x0..=x1 {
                img.put_pixel(x, 3, Rgb([245, 245, 245]));
                img.put_pixel(x, 13, Rgb([245, 245, 245]));
            }
            for y in 3..=13u32 {
                img.put_pixel(x0, y, Rgb([245, 245, 245]));
                img.put_pixel(x1, y, Rgb([245, 245, 245]));
            }
        }
        // Right-side hollow square/crystal spike at x = 18..=28, y = 7..=21 with dark ring.
        for y in 6..=22u32 {
            for x in 17..=29u32 {
                img.put_pixel(x, y, Rgb([10, 10, 10]));
            }
        }
        for x in 18..=28u32 {
            img.put_pixel(x, 7, Rgb([245, 245, 245]));
            img.put_pixel(x, 21, Rgb([245, 245, 245]));
        }
        for y in 7..=21u32 {
            img.put_pixel(18, y, Rgb([245, 245, 245]));
            img.put_pixel(28, y, Rgb([245, 245, 245]));
        }
        let masked = mask_outlined_stack_digits(&img);
        // Must retain only x = 2..=13 (width 12) and y = 3..=13 (height 11), plus 6px pad on each side.
        assert_eq!(masked.width(), 12 + 12);
        assert_eq!(masked.height(), 11 + 12);
    }

    #[test]
    fn poe2_scene_log_detects_hideout_ignoring_null_and_unknown() {
        let tail_hideout = "\
2026/12/18 22:00:00 1 a [INFO Client 1] [SCENE] Set Source [The Riverbank]\n\
2026/12/18 22:05:00 2 b [INFO Client 1] [SCENE] Set Source [Felled Hideout]\n\
2026/12/18 22:05:01 3 c [INFO Client 1] [SCENE] Set Source [(null)]\n\
2026/12/18 22:05:02 4 d [INFO Client 1] [SCENE] Set Source [(unknown)]\n";
        assert_eq!(parse_poe2_latest_scene_is_hideout(tail_hideout), Some(true));

        let tail_map = "\
2026/12/18 22:05:00 2 b [INFO Client 1] [SCENE] Set Source [Felled Hideout]\n\
2026/12/18 22:10:00 3 c [INFO Client 1] [SCENE] Set Source [Steppe]\n\
2026/12/18 22:10:01 4 d [INFO Client 1] [SCENE] Set Source [(null)]\n";
        assert_eq!(parse_poe2_latest_scene_is_hideout(tail_map), Some(false));
        assert_eq!(parse_poe2_latest_scene_is_hideout("no scene lines"), None);
    }
}
