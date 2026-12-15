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

#[cfg(target_os = "windows")]
mod win32 {
    use super::ScreenRect;
    use image::RgbImage;
    use std::ffi::c_void;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetClientRect, GetSystemMetrics, GetWindowTextLengthW,
        GetWindowTextW, IsIconic, IsWindowVisible, SetWindowDisplayAffinity, SetWindowPos,
        HWND_TOPMOST, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, WDA_EXCLUDEFROMCAPTURE,
    };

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
}

#[cfg(not(target_os = "windows"))]
mod win32 {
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

pub fn find_poe2_client_bounds() -> Option<ScreenRect> {
    win32::find_poe2_client_bounds()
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
}
