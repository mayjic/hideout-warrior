"""Always-on-top gilded HUD overlay displaying live OCR spread and Ex/Div profit."""

from __future__ import annotations

from PyQt6.QtCore import QPoint, Qt, pyqtSignal
from PyQt6.QtWidgets import (
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QProgressBar,
    QVBoxLayout,
    QWidget,
)

from hideout_warrior.models import FlipAnalysis, OrderBook
from hideout_warrior.ui.theme import PALETTE


def _short_quote(name: str, fallback: str) -> str:
    raw = (name or fallback or "").strip()
    low = raw.lower()
    if "divine" in low:
        return "Div"
    if "exalt" in low:
        return "Ex"
    if low in ("chaos", "chaos orb"):
        return "Chaos"
    return raw[:10] if len(raw) > 10 else (raw or "Quote")


class GildedOverlay(QWidget):
    """Draggable, always-on-top PoE-styled profit HUD."""

    position_changed = pyqtSignal(int, int)

    def __init__(self) -> None:
        super().__init__()
        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.Tool
        )
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.setFixedWidth(430)
        self._drag_offset: QPoint | None = None

        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)

        self.frame = QFrame()
        self.frame.setObjectName("OverlayFrame")
        outer.addWidget(self.frame)

        layout = QVBoxLayout(self.frame)
        layout.setContentsMargins(12, 10, 12, 10)
        layout.setSpacing(8)

        # Header row
        header = QHBoxLayout()
        self.pair_lbl = QLabel("HIDEOUT WARRIOR")
        self.pair_lbl.setStyleSheet(
            f"color: {PALETTE['gold_bright']}; font-weight: 700; letter-spacing: 0.8px;"
        )
        self.status_badge = QLabel("HOLD ALT")
        self.status_badge.setStyleSheet(
            f"color: {PALETTE['warn']}; font-size: 11px; font-weight: 600;"
        )
        self.quote_badge = QLabel("EXALT")
        self.quote_badge.setStyleSheet(
            f"color: {PALETTE['text_muted']}; font-size: 11px; border: 1px solid {PALETTE['gold_border']}; padding: 1px 5px; border-radius: 2px;"
        )
        header.addWidget(self.pair_lbl, 1)
        header.addWidget(self.quote_badge)
        header.addWidget(self.status_badge)
        layout.addLayout(header)

        # Bid / Ask / Spread row
        metrics = QGridLayout()
        metrics.setSpacing(4)
        self.bid_lbl = self._metric_label("Bid (Buy)", "--")
        self.ask_lbl = self._metric_label("Ask (Sell)", "--")
        self.roi_lbl = self._metric_label("Spread ROI", "--")
        metrics.addWidget(self.bid_lbl[0], 0, 0)
        metrics.addWidget(self.bid_lbl[1], 1, 0)
        metrics.addWidget(self.ask_lbl[0], 0, 1)
        metrics.addWidget(self.ask_lbl[1], 1, 1)
        metrics.addWidget(self.roi_lbl[0], 0, 2)
        metrics.addWidget(self.roi_lbl[1], 1, 2)
        layout.addLayout(metrics)

        # Profit per unit & budget
        self.unit_profit_lbl = QLabel("Unit Profit: --")
        self.unit_profit_lbl.setWordWrap(True)
        self.unit_profit_lbl.setStyleSheet(
            f"color: {PALETTE['text_primary']}; font-size: 12px;"
        )
        self.budget_profit_lbl = QLabel("Budget Profit: --")
        self.budget_profit_lbl.setWordWrap(True)
        self.budget_profit_lbl.setStyleSheet(
            f"color: {PALETTE['gold_bright']}; font-size: 13px; font-weight: 700;"
        )
        layout.addWidget(self.unit_profit_lbl)
        layout.addWidget(self.budget_profit_lbl)

        # Supply vs Demand bar
        self.depth_lbl = QLabel("Demand vs Supply: --")
        self.depth_lbl.setStyleSheet(f"color: {PALETTE['text_muted']}; font-size: 11px;")
        self.depth_bar = QProgressBar()
        self.depth_bar.setRange(0, 100)
        self.depth_bar.setValue(50)
        self.depth_bar.setFormat("%p% Demand Share")
        layout.addWidget(self.depth_lbl)
        layout.addWidget(self.depth_bar)

        # Desktop Trend Guard
        self.trend_lbl = QLabel("Trend Guard: --")
        self.trend_lbl.setStyleSheet(
            f"color: {PALETTE['text_muted']}; font-size: 11px; font-weight: 600;"
        )
        layout.addWidget(self.trend_lbl)

        # Compact top-3 order book preview
        self.book_lbl = QLabel("Waiting for Alt tooltip scan...")
        self.book_lbl.setStyleSheet(
            f"color: {PALETTE['text_muted']}; font-family: Consolas, monospace; font-size: 11px;"
        )
        self.book_lbl.setWordWrap(True)
        layout.addWidget(self.book_lbl)

    @staticmethod
    def _metric_label(caption: str, value: str) -> tuple[QLabel, QLabel]:
        cap = QLabel(caption)
        cap.setStyleSheet(f"color: {PALETTE['text_muted']}; font-size: 11px;")
        val = QLabel(value)
        val.setStyleSheet(
            f"color: {PALETTE['text_primary']}; font-size: 13px; font-weight: 700;"
        )
        return cap, val

    def set_status(self, text: str, color: str | None = None) -> None:
        c = color or PALETTE["warn"]
        self.status_badge.setText(text)
        self.status_badge.setStyleSheet(
            f"color: {c}; font-size: 11px; font-weight: 600;"
        )

    def update_analysis(
        self,
        book: OrderBook,
        analysis: FlipAnalysis | None,
        budget: float,
        budget_currency: str,
        trend_info: dict | None = None,
    ) -> None:
        if analysis is None:
            self.set_status("NO READ", PALETTE["warn"])
            self.book_lbl.setText("Could not parse Available + Competing tiers.")
            return

        self.set_status("LIVE", PALETTE["profit"])
        if analysis.want_name and analysis.have_name:
            self.pair_lbl.setText(f"{analysis.want_name} / {analysis.have_name}")
        elif analysis.have_name:
            self.pair_lbl.setText(f"Quote: {analysis.have_name}")
        else:
            self.pair_lbl.setText("HIDEOUT WARRIOR")

        q_short = _short_quote(analysis.have_name, analysis.quote_currency)
        self.quote_badge.setText(q_short.upper())

        self.bid_lbl[1].setText(f"{analysis.buy_price_quote:.2f} {q_short}")
        self.ask_lbl[1].setText(f"{analysis.sell_price_quote:.2f} {q_short}")

        roi_color = PALETTE["profit"] if analysis.roi_pct > 0 else PALETTE["loss"]
        sign = "+" if analysis.roi_pct >= 0 else ""
        self.roi_lbl[1].setText(f"{sign}{analysis.roi_pct:.2f}%")
        self.roi_lbl[1].setStyleSheet(
            f"color: {roi_color}; font-size: 13px; font-weight: 700;"
        )

        extra_unit = ""
        extra_budget = ""
        if q_short not in ("Ex", "Div"):
            extra_unit = f"{sign}{analysis.spread_quote:.2f} {q_short}  |  "
            extra_budget = f"{sign}{analysis.budget_profit_quote:.2f} {q_short}  |  "

        self.unit_profit_lbl.setText(
            f"Per 1 Unit: {extra_unit}{sign}{analysis.profit_per_unit_exalt:.2f} Ex  |  "
            f"{sign}{analysis.profit_per_unit_divine:.4f} Div"
        )
        b_short = _short_quote("", budget_currency)
        self.budget_profit_lbl.setText(
            f"Budget ({budget:g} {b_short} -> {analysis.budget_units:.1f}u): "
            f"{extra_budget}{sign}{analysis.budget_profit_exalt:.2f} Ex  |  "
            f"{sign}{analysis.budget_profit_divine:.3f} Div"
        )
        self.budget_profit_lbl.setStyleSheet(
            f"color: {roi_color}; font-size: 13px; font-weight: 700;"
        )

        total = analysis.demand_stock + analysis.supply_stock
        pct = int((analysis.demand_stock / total) * 100) if total > 0 else 50
        self.depth_bar.setValue(pct)
        self.depth_lbl.setText(
            f"Top Tier: Demand {analysis.demand_stock:,} vs Supply {analysis.supply_stock:,} "
            f"({analysis.demand_supply_ratio:.2f}x)"
        )

        if trend_info:
            slope = float(trend_info.get("slope_24h_pct", 0.0))
            win = float(trend_info.get("trend_winrate_pct", 50.0))
            vol = float(trend_info.get("hourly_vol_div", 0.0))
            if slope <= -8.0:
                self.trend_lbl.setText(
                    f"⚠ FALLING KNIFE {slope:+.1f}% (24h)  |  Win: {win:.0f}%  |  Vol: {vol:.0f} Div/h"
                )
                self.trend_lbl.setStyleSheet(
                    f"color: {PALETTE['loss']}; font-size: 11px; font-weight: 700;"
                )
            else:
                t_col = PALETTE["profit"] if win >= 70.0 else PALETTE["gold_bright"]
                self.trend_lbl.setText(
                    f"Trend (24h): {slope:+.1f}%  |  Winrate: {win:.0f}%  |  Vol: {vol:.0f} Div/h"
                )
                self.trend_lbl.setStyleSheet(
                    f"color: {t_col}; font-size: 11px; font-weight: 600;"
                )
        elif analysis.want_name:
            self.trend_lbl.setText("Trend Guard: No market history match")
            self.trend_lbl.setStyleSheet(
                f"color: {PALETTE['text_muted']}; font-size: 11px;"
            )
        else:
            self.trend_lbl.setText("Trend Guard: Calibrate I WANT box for live trend")
            self.trend_lbl.setStyleSheet(
                f"color: {PALETTE['text_muted']}; font-size: 11px;"
            )

        avail_lines = [f"A: {t.ratio_str} ({t.stock:,})" for t in book.available[:3]]
        comp_lines = [f"C: {t.ratio_str} ({t.stock:,})" for t in book.competing[:3]]
        self.book_lbl.setText("  |  ".join(avail_lines) + "\n" + "  |  ".join(comp_lines))

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self._drag_offset = event.globalPosition().toPoint() - self.frameGeometry().topLeft()

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        if self._drag_offset is not None:
            pos = event.globalPosition().toPoint() - self._drag_offset
            self.move(pos)

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._drag_offset is not None:
            self._drag_offset = None
            self.position_changed.emit(self.x(), self.y())
