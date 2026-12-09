"""Fast 1-box screen capture and Alt-key detection."""

from __future__ import annotations

import ctypes
import sys

import mss
import numpy as np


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


def is_alt_pressed() -> bool:
    """Return True if Alt (VK_MENU) is currently held down on Windows."""
    if sys.platform != "win32":
        return False
    try:
        state = ctypes.windll.user32.GetAsyncKeyState(0x12)
        return bool(state & 0x8000)
    except Exception:
        return False
