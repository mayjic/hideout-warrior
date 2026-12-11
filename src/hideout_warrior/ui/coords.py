"""HiDPI coordinate conversion helpers between Qt logical and mss physical pixels."""

from __future__ import annotations

from PyQt6.QtCore import QRect
from PyQt6.QtGui import QGuiApplication


def get_logical_virtual_geometry() -> QRect:
    """Return the bounding union of all QScreen logical geometries."""
    screens = QGuiApplication.screens()
    if not screens:
        return QRect(0, 0, 1920, 1080)
    rect = screens[0].geometry()
    for screen in screens[1:]:
        rect = rect.united(screen.geometry())
    return rect


def logical_rect_to_physical(
    left: int,
    top: int,
    width: int,
    height: int,
    logical_width: int,
    logical_height: int,
    phys_bounds: dict[str, int],
) -> dict[str, int]:
    """Map a widget-local logical selection rectangle to mss physical screen bounds."""
    sx = phys_bounds["width"] / max(1, logical_width)
    sy = phys_bounds["height"] / max(1, logical_height)
    return {
        "left": int(phys_bounds["left"] + round(left * sx)),
        "top": int(phys_bounds["top"] + round(top * sy)),
        "width": max(1, int(round(width * sx))),
        "height": max(1, int(round(height * sy))),
    }


def physical_region_to_logical(
    region: dict[str, int],
    phys_bounds: dict[str, int],
    logical_left: int,
    logical_top: int,
    logical_width: int,
    logical_height: int,
) -> tuple[int, int, int, int]:
    """Map an mss physical region dict back to Qt global logical (x, y, w, h)."""
    inv_sx = max(1, logical_width) / max(1, phys_bounds["width"])
    inv_sy = max(1, logical_height) / max(1, phys_bounds["height"])
    gx = int(logical_left + round((region["left"] - phys_bounds["left"]) * inv_sx))
    gy = int(logical_top + round((region["top"] - phys_bounds["top"]) * inv_sy))
    gw = max(1, int(round(region["width"] * inv_sx)))
    gh = max(1, int(round(region["height"] * inv_sy)))
    return gx, gy, gw, gh
