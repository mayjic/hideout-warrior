use crate::config::ScreenRect;
use image::RgbImage;

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SetWindowDisplayAffinity, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WINDOW_DISPLAY_AFFINITY,
    };

    const WDA_EXCLUDEFROMCAPTURE: WINDOW_DISPLAY_AFFINITY = WINDOW_DISPLAY_AFFINITY(0x00000011);

    pub fn is_alt_held() -> bool {
        unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 }
    }

    pub fn get_virtual_screen_bounds() -> ScreenRect {
        unsafe {
            ScreenRect {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            }
        }
    }

    pub fn set_exclude_from_capture(hwnd_raw: isize) -> bool {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut c_void);
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok()
        }
    }

    pub fn capture_region_rgb(rect: &ScreenRect) -> Result<RgbImage, String> {
        if !rect.is_valid() {
            return Err("Capture rectangle has invalid dimensions".to_string());
        }
        unsafe {
            let hdc_screen = GetDC(HWND(std::ptr::null_mut()));
            if hdc_screen.is_invalid() {
                return Err("GetDC(NULL) failed".to_string());
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            if hdc_mem.is_invalid() {
                let _ = ReleaseDC(HWND(std::ptr::null_mut()), hdc_screen);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let hbm = CreateCompatibleBitmap(hdc_screen, rect.w, rect.h);
            if hbm.is_invalid() {
                let _ = DeleteDC(hdc_mem);
                let _ = ReleaseDC(HWND(std::ptr::null_mut()), hdc_screen);
                return Err("CreateCompatibleBitmap failed".to_string());
            }

            let prev = SelectObject(hdc_mem, hbm);
            let blt_res = BitBlt(
                hdc_mem,
                0,
                0,
                rect.w,
                rect.h,
                hdc_screen,
                rect.x,
                rect.y,
                SRCCOPY | CAPTUREBLT,
            );

            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = rect.w;
            bmi.bmiHeader.biHeight = -rect.h; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bgra = vec![0u8; (rect.w as usize) * (rect.h as usize) * 4];
            let rows = if blt_res.is_ok() {
                GetDIBits(
                    hdc_mem,
                    hbm,
                    0,
                    rect.h as u32,
                    Some(bgra.as_mut_ptr() as *mut c_void),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };

            SelectObject(hdc_mem, prev);
            let _ = DeleteObject(hbm);
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(HWND(std::ptr::null_mut()), hdc_screen);

            if rows == 0 {
                return Err("BitBlt/GetDIBits failed".to_string());
            }

            let mut rgb = Vec::with_capacity((rect.w as usize) * (rect.h as usize) * 3);
            for px in bgra.chunks_exact(4) {
                rgb.push(px[2]);
                rgb.push(px[1]);
                rgb.push(px[0]);
            }
            RgbImage::from_raw(rect.w as u32, rect.h as u32, rgb)
                .ok_or_else(|| "Failed building RgbImage".to_string())
        }
    }
}

#[cfg(not(windows))]
mod win {
    use super::*;

    pub fn is_alt_held() -> bool {
        false
    }

    pub fn get_virtual_screen_bounds() -> ScreenRect {
        ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        }
    }

    pub fn set_exclude_from_capture(_hwnd_raw: isize) -> bool {
        false
    }

    pub fn capture_region_rgb(rect: &ScreenRect) -> Result<RgbImage, String> {
        if !rect.is_valid() {
            return Err("Invalid region".to_string());
        }
        Ok(RgbImage::new(rect.w as u32, rect.h as u32))
    }
}

pub use win::{
    capture_region_rgb, get_virtual_screen_bounds, is_alt_held, set_exclude_from_capture,
};

pub fn is_image_mostly_black(img: &RgbImage) -> bool {
    let raw = img.as_raw();
    if raw.is_empty() {
        return true;
    }
    let step = (raw.len() / 1500).max(3);
    let mut max_lum: u8 = 0;
    for chunk in raw.chunks_exact(3).step_by(step / 3 + 1) {
        let m = chunk[0].max(chunk[1]).max(chunk[2]);
        if m > max_lum {
            max_lum = m;
            if max_lum >= 8 {
                return false;
            }
        }
    }
    true
}
