"""Fullscreen frozen-frame region snipper for calibrating the 1 Alt tooltip box."""

from __future__ import annotations

from PyQt6.QtCore import QPoint, QRect, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QGuiApplication, QImage, QPainter, QPen, QPixmap
from PyQt6.QtWidgets import QWidget

from hideout_warrior.capture import capture_virtual_screen


class RegionSnipper(QWidget):
    """Drag-to-select overlay over a frozen desktop capture."""

    region_selected = pyqtSignal(dict)
    cancelled = pyqtSignal()

    def __init__(
        self,
        prompt_text: str = "HIDEOUT WARRIOR CALIBRATION — Drag a box around the target region (ESC to cancel)",
    ) -> None:
        super().__init__()
        self._prompt_text = prompt_text
        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.Tool
        )
        self.setCursor(Qt.CursorShape.CrossCursor)

        bgr, bounds = capture_virtual_screen()
        self._bounds = bounds
        h, w, ch = bgr.shape
        rgb = bgr[:, :, ::-1].copy()
        qimg = QImage(rgb.data, w, h, ch * w, QImage.Format.Format_RGB888)
        self._bg_pixmap = QPixmap.fromImage(qimg)

        self.setGeometry(
            bounds["left"], bounds["top"], bounds["width"], bounds["height"]
        )
        self._origin: QPoint | None = None
        self._current: QPoint | None = None

    def paintEvent(self, event) -> None:  # type: ignore[override]
        painter = QPainter(self)
        painter.drawPixmap(0, 0, self._bg_pixmap)

        # Dim background
        painter.fillRect(self.rect(), QColor(10, 8, 6, 145))

        # Instruction banner
        painter.setPen(QColor("#e3c47a"))
        painter.drawText(
            24,
            36,
            self._prompt_text,
        )

        if self._origin and self._current:
            sel = QRect(self._origin, self._current).normalized()
            # Draw bright un-dimmed interior
            painter.drawPixmap(sel, self._bg_pixmap, sel)
            # Antique gold border
            pen = QPen(QColor("#e3c47a"), 2, Qt.PenStyle.SolidLine)
            painter.setPen(pen)
            painter.drawRect(sel)
            painter.drawText(
                sel.left(),
                max(18, sel.top() - 6),
                f"{sel.width()} x {sel.height()}",
            )

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self._origin = event.pos()
            self._current = event.pos()
            self.update()

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        if self._origin is not None:
            self._current = event.pos()
            self.update()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton and self._origin is not None:
            sel = QRect(self._origin, event.pos()).normalized()
            self._origin = None
            self._current = None
            if sel.width() >= 20 and sel.height() >= 20:
                # Account for Qt high-DPI scaling if any
                screen = QGuiApplication.primaryScreen()
                dpr = screen.devicePixelRatio() if screen else 1.0
                region = {
                    "left": int(self._bounds["left"] + sel.left() * dpr),
                    "top": int(self._bounds["top"] + sel.top() * dpr),
                    "width": int(sel.width() * dpr),
                    "height": int(sel.height() * dpr),
                }
                self.region_selected.emit(region)
            else:
                self.cancelled.emit()
            self.close()

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.key() == Qt.Key.Key_Escape:
            self.cancelled.emit()
            self.close()
