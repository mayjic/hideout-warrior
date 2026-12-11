"""Fullscreen HiDPI-safe region snipper and Alt-hold arming banner."""

from __future__ import annotations

import time

import numpy as np
from PyQt6.QtCore import QPoint, QRect, QRectF, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QGuiApplication, QImage, QPainter, QPen, QPixmap
from PyQt6.QtWidgets import QFrame, QHBoxLayout, QLabel, QVBoxLayout, QWidget

from hideout_warrior.capture import (
    VK_ESCAPE,
    VK_F8,
    capture_virtual_screen,
    is_alt_pressed,
    is_vk_pressed,
)
from hideout_warrior.ui.coords import (
    get_logical_virtual_geometry,
    logical_rect_to_physical,
    physical_region_to_logical,
)
from hideout_warrior.ui.region_overlay import REGION_SPECS, draw_labeled_region_outline
from hideout_warrior.ui.theme import PALETTE


class CalibrationArmBanner(QWidget):
    """Click-through top-center countdown / hotkey banner before freezing screen."""

    ready_to_capture = pyqtSignal()
    cancelled = pyqtSignal()

    def __init__(
        self,
        step_title: str,
        mode: str = "countdown",
        delay_sec: int = 4,
    ) -> None:
        super().__init__()
        self._step_title = step_title
        self._mode = mode if mode in ("countdown", "hotkey", "immediate") else "countdown"
        self._delay_sec = max(1, min(15, int(delay_sec)))
        self._started_at = time.monotonic()
        self._finished = False
        self._prev_f8 = is_vk_pressed(VK_F8)
        self._prev_esc = is_vk_pressed(VK_ESCAPE)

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
        self.setFixedWidth(560)

        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)

        frame = QFrame()
        frame.setObjectName("OverlayFrame")
        outer.addWidget(frame)

        layout = QVBoxLayout(frame)
        layout.setContentsMargins(14, 10, 14, 10)
        layout.setSpacing(6)

        header = QHBoxLayout()
        self._title_lbl = QLabel(step_title)
        self._title_lbl.setStyleSheet(
            f"color: {PALETTE['gold_bright']}; font-size: 13px; font-weight: 700;"
        )
        self._alt_badge = QLabel("ALT: NOT HELD")
        self._alt_badge.setStyleSheet(
            f"color: {PALETTE['warn']}; font-size: 11px; font-weight: 700; "
            f"border: 1px solid {PALETTE['gold_border']}; padding: 2px 6px; border-radius: 3px;"
        )
        header.addWidget(self._title_lbl, 1)
        header.addWidget(self._alt_badge)
        layout.addLayout(header)

        self._msg_lbl = QLabel("")
        self._msg_lbl.setStyleSheet(f"color: {PALETTE['text_primary']}; font-size: 12px;")
        self._msg_lbl.setWordWrap(True)
        layout.addWidget(self._msg_lbl)

        self._timer = QTimer(self)
        self._timer.setInterval(50)
        self._timer.timeout.connect(self._on_tick)

    def start(self) -> None:
        """Position at top-center of primary screen, show, and start polling."""
        self._started_at = time.monotonic()
        self._finished = False
        self._prev_f8 = is_vk_pressed(VK_F8)
        self._prev_esc = is_vk_pressed(VK_ESCAPE)

        screen = QGuiApplication.primaryScreen()
        if screen is not None:
            geo = screen.geometry()
            x = geo.left() + max(0, (geo.width() - self.width()) // 2)
            y = geo.top() + 18
            self.move(x, y)

        self._update_status_labels()
        self.show()
        self._timer.start()

    def cancel(self) -> None:
        """Stop polling and close silently without emitting ready_to_capture."""
        self._finished = True
        self._timer.stop()
        self.hide()
        self.close()

    def _update_status_labels(self) -> None:
        alt_down = is_alt_pressed()
        if alt_down:
            self._alt_badge.setText("ALT: HELD")
            self._alt_badge.setStyleSheet(
                f"color: {PALETTE['profit']}; font-size: 11px; font-weight: 700; "
                f"border: 1px solid {PALETTE['profit']}; padding: 2px 6px; border-radius: 3px;"
            )
        else:
            self._alt_badge.setText("ALT: NOT HELD")
            self._alt_badge.setStyleSheet(
                f"color: {PALETTE['warn']}; font-size: 11px; font-weight: 700; "
                f"border: 1px solid {PALETTE['gold_border']}; padding: 2px 6px; border-radius: 3px;"
            )

        elapsed = time.monotonic() - self._started_at
        if self._mode == "countdown":
            rem = max(0.0, self._delay_sec - elapsed)
            self._msg_lbl.setText(
                f"Capturing in {rem:.1f}s...  |  Hover Market Ratio & hold ALT  |  F8 = Snap Now  |  ESC = Cancel"
            )
        elif self._mode == "hotkey":
            self._msg_lbl.setText(
                "Hover Market Ratio & hold ALT, then press F8 to freeze screen  |  ESC = Cancel"
            )
        else:
            self._msg_lbl.setText("Preparing screen capture...")

    def _finish(self, ready: bool) -> None:
        if self._finished:
            return
        self._finished = True
        self._timer.stop()
        self.hide()
        if ready:
            self.ready_to_capture.emit()
        else:
            self.cancelled.emit()
        self.close()

    def _on_tick(self) -> None:
        if self._finished:
            return

        esc_down = is_vk_pressed(VK_ESCAPE)
        if esc_down and not self._prev_esc:
            self._finish(ready=False)
            return
        self._prev_esc = esc_down

        f8_down = is_vk_pressed(VK_F8)
        if f8_down and not self._prev_f8:
            self._finish(ready=True)
            return
        self._prev_f8 = f8_down

        self._update_status_labels()

        elapsed = time.monotonic() - self._started_at
        if self._mode == "immediate" and elapsed >= 0.15:
            self._finish(ready=True)
        elif self._mode == "countdown" and elapsed >= float(self._delay_sec):
            self._finish(ready=True)


class RegionSnipper(QWidget):
    """Drag-to-select overlay over a frozen desktop capture."""

    region_selected = pyqtSignal(dict)
    skipped = pyqtSignal()
    cancelled = pyqtSignal()

    def __init__(
        self,
        prompt_text: str = "HIDEOUT WARRIOR CALIBRATION — Drag a box around the target region (ESC to cancel)",
        frozen_capture: tuple[np.ndarray, dict[str, int]] | None = None,
        existing_regions: dict[str, dict[str, int] | None] | None = None,
        active_key: str | None = None,
        allow_skip: bool = False,
    ) -> None:
        super().__init__()
        self._prompt_text = prompt_text
        self._existing_regions = {
            k: (dict(v) if v is not None else None)
            for k, v in (existing_regions or {}).items()
        }
        self._active_key = active_key
        self._allow_skip = allow_skip
        self._too_small_hint = False

        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.Tool
        )
        self.setCursor(Qt.CursorShape.CrossCursor)

        if frozen_capture is not None:
            bgr, bounds = frozen_capture
        else:
            bgr, bounds = capture_virtual_screen()

        self._bounds = dict(bounds)
        h, w, ch = bgr.shape
        rgb = np.ascontiguousarray(bgr[:, :, ::-1])
        qimg = QImage(rgb.data, w, h, ch * w, QImage.Format.Format_RGB888).copy()
        self._bg_pixmap = QPixmap.fromImage(qimg)

        self._vgeo = get_logical_virtual_geometry()
        self.setGeometry(self._vgeo)
        self._origin: QPoint | None = None
        self._current: QPoint | None = None

    def paintEvent(self, event) -> None:  # type: ignore[override]
        painter = QPainter(self)
        painter.drawPixmap(self.rect(), self._bg_pixmap)

        # Dim background
        painter.fillRect(self.rect(), QColor(10, 8, 6, 145))

        # Show previously calibrated / saved boxes on the frozen frame
        vgeo = self._vgeo
        for key, (color_hex, base_label) in REGION_SPECS.items():
            reg = self._existing_regions.get(key)
            if not reg:
                continue
            gx, gy, gw, gh = physical_region_to_logical(
                region=reg,
                phys_bounds=self._bounds,
                logical_left=vgeo.left(),
                logical_top=vgeo.top(),
                logical_width=vgeo.width(),
                logical_height=vgeo.height(),
            )
            local_rect = QRect(gx - vgeo.left(), gy - vgeo.top(), gw, gh)
            is_active = key == self._active_key
            label = (
                f"PREVIOUS {base_label} {reg['width']}x{reg['height']}"
                if is_active
                else f"SAVED {base_label} {reg['width']}x{reg['height']}"
            )
            draw_labeled_region_outline(
                painter=painter,
                rect=local_rect,
                color_hex="#e3c47a" if is_active else color_hex,
                title=label,
                width_px=2,
                dashed=True,
                alpha=220 if is_active else 165,
                outside_margin=2,
                max_width=self.width(),
            )

        # Top instruction banner
        banner_text = self._prompt_text
        if self._too_small_hint:
            banner_text += "  [Selection too small - drag at least 20x20 px]"
        banner_w = min(max(420, self.width() - 32), 1060)
        banner_rect = QRect(16, 14, banner_w, 34)
        painter.save()
        painter.setPen(QPen(QColor("#8a6d3b"), 1))
        painter.setBrush(QColor(13, 11, 9, 232))
        painter.drawRoundedRect(banner_rect, 4, 4)
        painter.setFont(QFont("Segoe UI", 10, QFont.Weight.Bold))
        painter.setPen(QColor("#e3c47a"))
        painter.drawText(
            banner_rect.adjusted(12, 0, -12, 0),
            Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft,
            banner_text,
        )
        painter.restore()

        if self._origin and self._current:
            sel = QRect(self._origin, self._current).normalized()
            if sel.width() > 0 and sel.height() > 0:
                sx = self._bg_pixmap.width() / max(1, self.width())
                sy = self._bg_pixmap.height() / max(1, self.height())
                src_rect = QRectF(
                    sel.left() * sx,
                    sel.top() * sy,
                    sel.width() * sx,
                    sel.height() * sy,
                )
                painter.drawPixmap(QRectF(sel), self._bg_pixmap, src_rect)

            pen = QPen(QColor("#e3c47a"), 2, Qt.PenStyle.SolidLine)
            painter.setPen(pen)
            painter.setBrush(Qt.BrushStyle.NoBrush)
            painter.drawRect(sel)

            phys = logical_rect_to_physical(
                left=sel.left(),
                top=sel.top(),
                width=sel.width(),
                height=sel.height(),
                logical_width=self.width(),
                logical_height=self.height(),
                phys_bounds=self._bounds,
            )
            dim_text = f"{phys['width']} x {phys['height']} px"
            painter.save()
            painter.setFont(QFont("Segoe UI", 9, QFont.Weight.Bold))
            dim_x = max(2, min(sel.left(), max(2, self.width() - 130)))
            dim_y = sel.top() - 22 if sel.top() >= 26 else sel.bottom() + 4
            dim_rect = QRect(dim_x, dim_y, 128, 20)
            painter.setPen(QPen(QColor("#e3c47a"), 1))
            painter.setBrush(QColor(13, 11, 9, 225))
            painter.drawRoundedRect(dim_rect, 3, 3)
            painter.drawText(dim_rect, Qt.AlignmentFlag.AlignCenter, dim_text)
            painter.restore()

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self._too_small_hint = False
            self._origin = event.pos()
            self._current = event.pos()
            self.update()
        elif event.button() == Qt.MouseButton.RightButton and self._allow_skip:
            self.skipped.emit()
            self.close()

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        if self._origin is not None:
            self._current = event.pos()
            self.update()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton and self._origin is not None:
            sel = QRect(self._origin, event.pos()).normalized()
            self._origin = None
            self._current = None
            region = logical_rect_to_physical(
                left=sel.left(),
                top=sel.top(),
                width=sel.width(),
                height=sel.height(),
                logical_width=self.width(),
                logical_height=self.height(),
                phys_bounds=self._bounds,
            )
            if region["width"] >= 20 and region["height"] >= 20:
                self.region_selected.emit(region)
                self.close()
            else:
                self._too_small_hint = True
                self.update()

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.key() == Qt.Key.Key_Escape:
            self.cancelled.emit()
            self.close()
        elif (
            self._allow_skip
            and event.key() in (Qt.Key.Key_Space, Qt.Key.Key_S)
        ):
            self.skipped.emit()
            self.close()
