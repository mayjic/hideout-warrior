"""Persistent, click-through screen overlay showing calibrated capture boxes."""

from __future__ import annotations

from PyQt6.QtCore import QRect, Qt
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QPainter, QPen
from PyQt6.QtWidgets import QWidget

from hideout_warrior.capture import (
    exclude_window_from_capture,
    get_virtual_screen_bounds,
)
from hideout_warrior.ui.coords import (
    get_logical_virtual_geometry,
    physical_region_to_logical,
)

REGION_SPECS: dict[str, tuple[str, str]] = {
    "capture_region": ("#e3c47a", "ALT BOX"),
    "want_region": ("#38bdf8", "I WANT"),
    "have_region": ("#4ade80", "I HAVE"),
}


def draw_labeled_region_outline(
    painter: QPainter,
    rect: QRect,
    color_hex: str,
    title: str,
    width_px: int = 2,
    dashed: bool = True,
    alpha: int = 235,
    outside_margin: int = 2,
    max_width: int = 99999,
) -> None:
    """Draw an OCR-safe hollow outline outside `rect` with a pill label outside it."""
    outer = rect.adjusted(-outside_margin, -outside_margin, outside_margin, outside_margin)
    color = QColor(color_hex)
    color.setAlpha(alpha)

    pen_style = Qt.PenStyle.DashLine if dashed else Qt.PenStyle.SolidLine
    pen = QPen(color, width_px, pen_style)
    painter.save()
    painter.setPen(pen)
    painter.setBrush(Qt.BrushStyle.NoBrush)
    painter.drawRect(outer)

    font = QFont("Segoe UI", 9, QFont.Weight.Bold)
    painter.setFont(font)
    fm = QFontMetrics(font)
    pad_x = 6
    pad_y = 2
    pill_w = fm.horizontalAdvance(title) + pad_x * 2
    pill_h = fm.height() + pad_y * 2

    pill_x = max(2, min(outer.left(), max(2, max_width - pill_w - 2)))
    if outer.top() >= pill_h + 4:
        pill_y = outer.top() - pill_h - 3
    else:
        pill_y = outer.bottom() + 4

    pill_rect = QRect(pill_x, pill_y, pill_w, pill_h)
    painter.setPen(QPen(color, 1))
    painter.setBrush(QColor(13, 11, 9, min(230, alpha)))
    painter.drawRoundedRect(pill_rect, 3, 3)

    painter.setPen(color)
    painter.drawText(pill_rect, Qt.AlignmentFlag.AlignCenter, title)
    painter.restore()


class RegionOverlay(QWidget):
    """Transparent click-through overlay outlining calibrated OCR regions."""

    def __init__(self) -> None:
        super().__init__()
        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.Tool
            | Qt.WindowType.WindowTransparentForInput
            | Qt.WindowType.WindowDoesNotAcceptFocus
        )
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)

        self._regions: dict[str, dict[str, int] | None] = {}
        self._vgeo: QRect = get_logical_virtual_geometry()
        self._phys_bounds: dict[str, int] = get_virtual_screen_bounds()

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        exclude_window_from_capture(int(self.winId()))

    def has_any_region(self) -> bool:
        """Return True if at least one region is calibrated."""
        return any(reg is not None for reg in self._regions.values())

    def set_regions(self, regions: dict[str, dict[str, int] | None]) -> None:
        """Store region definitions, sync virtual screen geometry, and repaint."""
        self._regions = {
            k: (dict(v) if v is not None else None) for k, v in regions.items()
        }
        self._vgeo = get_logical_virtual_geometry()
        self._phys_bounds = get_virtual_screen_bounds()
        self.setGeometry(self._vgeo)
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if not self.has_any_region():
            return

        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, False)

        vgeo = self._vgeo
        for key, (color_hex, base_label) in REGION_SPECS.items():
            region = self._regions.get(key)
            if not region:
                continue
            gx, gy, gw, gh = physical_region_to_logical(
                region=region,
                phys_bounds=self._phys_bounds,
                logical_left=vgeo.left(),
                logical_top=vgeo.top(),
                logical_width=vgeo.width(),
                logical_height=vgeo.height(),
            )
            local_rect = QRect(gx - vgeo.left(), gy - vgeo.top(), gw, gh)
            label = f"{base_label} {region['width']}x{region['height']}"
            draw_labeled_region_outline(
                painter=painter,
                rect=local_rect,
                color_hex=color_hex,
                title=label,
                width_px=2,
                dashed=True,
                alpha=230,
                outside_margin=2,
                max_width=self.width(),
            )
