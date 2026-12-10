"""Fast 1-box screen capture and Win32 virtual-key detection."""

from __future__ import annotations

import ctypes
import sys

import mss
import numpy as np

VK_MENU = 0x12
VK_ESCAPE = 0x1B
VK_F8 = 0x77
VK_F9 = 0x78
VK_F10 = 0x79
WDA_EXCLUDEFROMCAPTURE = 0x00000011


def capture_region(region: dict[str, int]) -> np.ndarray:
    """Capture only the specified {left, top, width, height} box as a BGR array."""
    monitor = {
        "left": int(region["left"]),
        "top": int(region["top"]),
        "width": max(1, int(region["width"])),
        "height": max(1, int(region["height"])),
    }
    with mss.mss() as sct:
        shot = sct.grab(monitor)
        bgra = np.asarray(shot, dtype=np.uint8)
        return bgra[:, :, :3].copy()


def get_virtual_screen_bounds() -> dict[str, int]:
    """Return physical virtual desktop bounds {left, top, width, height}."""
    with mss.mss() as sct:
        mon = sct.monitors[0]
        return {
            "left": int(mon["left"]),
            "top": int(mon["top"]),
            "width": int(mon["width"]),
            "height": int(mon["height"]),
        }


def capture_virtual_screen() -> tuple[np.ndarray, dict[str, int]]:
    """Capture the full virtual desktop once for calibration snipping."""
    with mss.mss() as sct:
        mon = sct.monitors[0]
        shot = sct.grab(mon)
        bgra = np.asarray(shot, dtype=np.uint8)
        bgr = bgra[:, :, :3].copy()
        bounds = {
            "left": int(mon["left"]),
            "top": int(mon["top"]),
            "width": int(mon["width"]),
            "height": int(mon["height"]),
        }
        return bgr, bounds


def is_vk_pressed(vk_code: int) -> bool:
    """Return True if the given virtual key code is currently pressed on Windows."""
    if sys.platform != "win32":
        return False
    try:
        state = ctypes.windll.user32.GetAsyncKeyState(int(vk_code))
        return bool(state & 0x8000)
    except Exception:
        return False


def is_alt_pressed() -> bool:
    """Return True if Alt (VK_MENU) is currently held down on Windows."""
    return is_vk_pressed(VK_MENU)


def exclude_window_from_capture(hwnd: int) -> bool:
    """Make a top-level window invisible to screen capture (Windows 10 2004+ / 11)."""
    if sys.platform != "win32" or not hwnd:
        return False
    try:
        res = ctypes.windll.user32.SetWindowDisplayAffinity(
            ctypes.c_void_p(int(hwnd)), WDA_EXCLUDEFROMCAPTURE
        )
        return bool(res)
    except Exception:
        return False
