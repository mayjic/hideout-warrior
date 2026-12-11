"""Click-through on-tooltip annotated overlay (Image 1 style) excluded from OCR capture."""

from __future__ import annotations

from PyQt6.QtCore import QPoint, QRect, Qt
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QPainter, QPen
from PyQt6.QtWidgets import QWidget

from hideout_warrior.capture import (
    exclude_window_from_capture,
    get_virtual_screen_bounds,
)
from hideout_warrior.models import TradePlan, TradeTier
from hideout_warrior.ui.coords import (
    get_logical_virtual_geometry,
    physical_region_to_logical,
)
from hideout_warrior.ui.overlay import _short_quote

_SOURCE_LABELS: dict[str, str] = {
    "hybrid": "Hybrid",
    "ggg": "GGG Official",
    "poe2scout": "poe2scout",
}


def _fmt_price(val: float) -> str:
    if abs(val - round(val)) < 1e-6:
        return str(int(round(val)))
    return f"{val:.2f}".rstrip("0").rstrip(".")


class AnnotatedTooltipOverlay(QWidget):
    """Draws Buy/Sell row highlights, callouts, and profit pathway around the live tooltip."""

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

        self._capture_region: dict[str, int] | None = None
        self._plan: TradePlan | None = None
        self._trend_info: dict | None = None
        self._market_source: str = "hybrid"
        self._status_text: str = ""
        self._vgeo: QRect = get_logical_virtual_geometry()
        self._phys_bounds: dict[str, int] = get_virtual_screen_bounds()

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        exclude_window_from_capture(int(self.winId()))

    def update_plan(
        self,
        capture_region: dict[str, int] | None,
        plan: TradePlan | None,
        trend_info: dict | None = None,
        market_source: str = "hybrid",
        status_text: str = "",
    ) -> None:
        """Update current TradePlan and schedule a repaint across the virtual desktop."""
        self._capture_region = dict(capture_region) if capture_region else None
        self._plan = plan
        self._trend_info = trend_info
        self._market_source = market_source
        self._status_text = status_text
        self._vgeo = get_logical_virtual_geometry()
        self._phys_bounds = get_virtual_screen_bounds()
        self.setGeometry(self._vgeo)
        self.update()

    def clear_annotations(self) -> None:
        """Hide active tooltip annotations when Alt is released."""
        self._plan = None
        self._trend_info = None
        self._status_text = ""
        self.update()

    def _to_local_rect(self, region: dict[str, int]) -> QRect:
        vgeo = self._vgeo
        gx, gy, gw, gh = physical_region_to_logical(
            region=region,
            phys_bounds=self._phys_bounds,
            logical_left=vgeo.left(),
            logical_top=vgeo.top(),
            logical_width=vgeo.width(),
            logical_height=vgeo.height(),
        )
        return QRect(gx - vgeo.left(), gy - vgeo.top(), gw, gh)

    def _row_local_rect(
        self,
        tier: TradeTier,
        cap_phys: dict[str, int],
        cap_local: QRect,
        fallback_frac_y: float,
    ) -> QRect:
        if tier.bbox is not None:
            x1, y1, x2, y2 = tier.bbox
            tier_phys = {
                "left": int(cap_phys["left"] + x1),
                "top": int(cap_phys["top"] + y1),
                "width": max(20, int(x2 - x1)),
                "height": max(16, int(y2 - y1)),
            }
            raw_rect = self._to_local_rect(tier_phys)
            left = cap_local.left() + 8
            width = max(raw_rect.width(), cap_local.width() - 16)
            return QRect(left, raw_rect.top() - 2, width, raw_rect.height() + 4)

        y = cap_local.top() + int(cap_local.height() * fallback_frac_y)
        return QRect(cap_local.left() + 8, y, max(60, cap_local.width() - 16), 22)

    @staticmethod
    def _draw_card(
        painter: QPainter,
        rect: QRect,
        border_hex: str,
        bg_rgba: tuple[int, int, int, int],
    ) -> None:
        painter.save()
        painter.setPen(QPen(QColor(border_hex), 1.5))
        painter.setBrush(QColor(*bg_rgba))
        painter.drawRoundedRect(rect, 6, 6)
        painter.restore()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if self._capture_region is None:
            return

        cap_phys = self._capture_region
        cap_rect = self._to_local_rect(cap_phys)
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)

        if self._plan is None:
            if self._status_text:
                pill_w, pill_h = 260, 28
                px = max(8, min(cap_rect.center().x() - pill_w // 2, self.width() - pill_w - 8))
                py = cap_rect.top() - pill_h - 8 if cap_rect.top() > pill_h + 14 else cap_rect.bottom() + 8
                pill = QRect(px, py, pill_w, pill_h)
                self._draw_card(painter, pill, "#8a6d3b", (13, 11, 9, 225))
                painter.setFont(QFont("Segoe UI", 9, QFont.Weight.Bold))
                painter.setPen(QColor("#fbbf24"))
                painter.drawText(
                    pill,
                    Qt.AlignmentFlag.AlignCenter,
                    f"HIDEOUT WARRIOR  |  {self._status_text}",
                )
            return

        plan = self._plan
        is_avoid = plan.verdict == "AVOID"
        is_tight = plan.verdict in ("TIGHT", "NO_BUDGET")
        buy_hex = "#f87171" if is_avoid else "#4ade80"
        sell_hex = "#f87171" if is_avoid else "#f5c65c"
        banner_hex = "#f87171" if is_avoid else ("#fbbf24" if is_tight else "#4ade80")
        banner_bg = (34, 14, 14, 238) if is_avoid else ((36, 27, 12, 238) if is_tight else (14, 26, 20, 238))

        q_short = _short_quote(plan.quote_name, plan.quote_name)
        src_label = _SOURCE_LABELS.get(self._market_source, self._market_source)
        buy_s = _fmt_price(plan.recommended_buy_price)
        sell_s = _fmt_price(plan.recommended_sell_price)
        spread_s = _fmt_price(plan.spread_quote)

        # 1. Top Verdict Banner (dimension-aware)
        font_sub = QFont("Segoe UI", 9, QFont.Weight.Bold)
        font_main = QFont("Segoe UI", 10, QFont.Weight.Bold)
        banner_line1 = f"{plan.verdict}: {plan.verdict_reason}  |  Source: {src_label}"
        roi_sign = "+" if plan.roi_pct >= 0 else ""
        spr_sign = "+" if plan.spread_quote >= 0 else ""
        banner_line2 = (
            f"Buy 1 {plan.item_name} @ {buy_s} {q_short}  ->  Sell @ {sell_s} {q_short}  |  "
            f"{spr_sign}{spread_s} {q_short} ({roi_sign}{plan.roi_pct:.1f}%)"
        )
        banner_w = min(620, max(420, cap_rect.width() + 240))
        b_inner_w = banner_w - 24
        b_h1 = QFontMetrics(font_sub).boundingRect(
            QRect(0, 0, b_inner_w, 400), Qt.TextFlag.TextWordWrap | Qt.AlignmentFlag.AlignCenter, banner_line1
        ).height()
        b_h2 = QFontMetrics(font_main).boundingRect(
            QRect(0, 0, b_inner_w, 400), Qt.TextFlag.TextWordWrap | Qt.AlignmentFlag.AlignCenter, banner_line2
        ).height()
        banner_h = b_h1 + b_h2 + 18
        bx = max(8, min(cap_rect.center().x() - banner_w // 2, self.width() - banner_w - 8))
        by = cap_rect.top() - banner_h - 10 if cap_rect.top() >= banner_h + 16 else cap_rect.bottom() + 10
        banner_rect = QRect(bx, by, banner_w, banner_h)
        self._draw_card(painter, banner_rect, banner_hex, banner_bg)

        painter.setFont(font_sub)
        painter.setPen(QColor(banner_hex))
        painter.drawText(
            QRect(bx + 12, by + 6, b_inner_w, b_h1 + 2),
            Qt.TextFlag.TextWordWrap | Qt.AlignmentFlag.AlignCenter,
            banner_line1,
        )
        painter.setFont(font_main)
        painter.setPen(QColor("#ebe0cc"))
        painter.drawText(
            QRect(bx + 12, by + 10 + b_h1, b_inner_w, b_h2 + 2),
            Qt.TextFlag.TextWordWrap | Qt.AlignmentFlag.AlignCenter,
            banner_line2,
        )

        # 2. Row Highlights inside Tooltip
        buy_row = self._row_local_rect(
            plan.buy_tier,
            cap_phys,
            cap_rect,
            0.28 if plan.buy_section == "available" else 0.68,
        )
        sell_row = self._row_local_rect(
            plan.sell_tier,
            cap_phys,
            cap_rect,
            0.68 if plan.sell_section == "competing" else 0.28,
        )

        for row_rect, col_hex in ((buy_row, buy_hex), (sell_row, sell_hex)):
            col = QColor(col_hex)
            tint = QColor(col)
            tint.setAlpha(40)
            painter.save()
            painter.setPen(QPen(col, 2))
            painter.setBrush(tint)
            painter.drawRoundedRect(row_rect, 4, 4)
            painter.restore()

        if plan.skipped_thin_sell_tier is not None:
            thin_rect = self._row_local_rect(plan.skipped_thin_sell_tier, cap_phys, cap_rect, 0.58)
            painter.save()
            painter.setPen(QPen(QColor("#fb923c"), 1.5, Qt.PenStyle.DashLine))
            painter.setBrush(QColor(251, 146, 60, 26))
            painter.drawRoundedRect(thin_rect, 4, 4)
            painter.restore()

        # 3. Left Callout Cards (Buy & Sell)
        l_w, l_h = 228, 66
        can_draw_left = cap_rect.left() >= l_w + 22
        if can_draw_left:
            lx = cap_rect.left() - l_w - 16
            top_is_buy = buy_row.center().y() <= sell_row.center().y()
            first_y = max(8, min((buy_row if top_is_buy else sell_row).center().y() - l_h // 2, self.height() - l_h * 2 - 20))
            second_y = max(first_y + l_h + 12, min((sell_row if top_is_buy else buy_row).center().y() - l_h // 2, self.height() - l_h - 8))

            cards = [
                (
                    QRect(lx, first_y if top_is_buy else second_y, l_w, l_h),
                    buy_row,
                    buy_hex,
                    (34, 14, 14, 235) if is_avoid else (14, 26, 20, 235),
                    "RISKY ENTRY" if is_avoid else f"BUY {plan.item_name.upper()} HERE",
                    f"Bid ~{buy_s} {q_short} / unit",
                    f"Pool depth: {plan.buy_tier.stock:,} stock",
                ),
                (
                    QRect(lx, second_y if top_is_buy else first_y, l_w, l_h),
                    sell_row,
                    sell_hex,
                    (34, 14, 14, 235) if is_avoid else (31, 24, 12, 235),
                    "THIN EXIT" if is_avoid else "SELL TARGET (LIMIT)",
                    f"Ask ~{sell_s} {q_short} / unit",
                    f"Wall depth: {plan.sell_tier.stock:,} stock",
                ),
            ]
            for c_rect, target_row, c_hex, c_bg, c_title, c_line1, c_line2 in cards:
                self._draw_card(painter, c_rect, c_hex, c_bg)
                painter.save()
                painter.setPen(QPen(QColor(c_hex), 2))
                painter.drawLine(
                    QPoint(c_rect.right(), c_rect.center().y()),
                    QPoint(target_row.left(), target_row.center().y()),
                )
                painter.restore()
                painter.setFont(QFont("Segoe UI", 8, QFont.Weight.Bold))
                painter.setPen(QColor(c_hex))
                painter.drawText(QRect(c_rect.left() + 10, c_rect.top() + 6, l_w - 20, 16), Qt.AlignmentFlag.AlignLeft, c_title)
                painter.setFont(QFont("Segoe UI", 10, QFont.Weight.Bold))
                painter.setPen(QColor("#ebe0cc"))
                painter.drawText(QRect(c_rect.left() + 10, c_rect.top() + 24, l_w - 20, 18), Qt.AlignmentFlag.AlignLeft, c_line1)
                painter.setFont(QFont("Segoe UI", 8))
                painter.setPen(QColor("#c7b89e"))
                painter.drawText(QRect(c_rect.left() + 10, c_rect.top() + 44, l_w - 20, 16), Qt.AlignmentFlag.AlignLeft, c_line2)

        # 4. Right Decision & Trend Guard Card (dimension-aware, zero clipping)
        r_w = 328
        r_inner_w = r_w - 24
        font_hdr = QFont("Segoe UI", 9, QFont.Weight.Bold)
        font_body = QFont("Segoe UI", 8)
        font_bold = QFont("Segoe UI", 8, QFont.Weight.Bold)

        p_sign = "+" if plan.budget_profit_quote >= 0 else ""
        net_col = "#4ade80" if plan.budget_profit_quote > 0 and not is_avoid else "#f87171"
        if self._trend_info:
            slope = float(self._trend_info.get("slope_24h_pct", 0.0))
            win = float(self._trend_info.get("trend_winrate_pct", 50.0))
            vol = float(self._trend_info.get("hourly_vol_div", 0.0))
            t_col = "#f87171" if slope <= -8.0 else ("#4ade80" if win >= 70.0 else "#e3c47a")
            trend_msg = f"Trend ({src_label}): 24h {slope:+.1f}% | Win {win:.0f}% | {vol:.0f} Div/h"
        else:
            t_col = "#9c8d77"
            trend_msg = f"Trend ({src_label}): No history match"

        blocks: list[tuple[QFont, str, str, int]] = [
            (font_hdr, "#e3c47a", f"PROFIT PATHWAY  ({plan.whole_units} whole units)", 6),
            (font_body, "#4ade80", f"Step 1 (Buy): {plan.step1_text}", 5),
            (font_body, "#f5c65c", f"Step 2 (Sell): {plan.step2_text}", 6),
            (
                font_hdr,
                net_col,
                f"Net: {p_sign}{plan.budget_profit_quote:.1f} {q_short} ({p_sign}{plan.budget_profit_divine:.2f} Div) | Res: {plan.reserve_quote:.1f} {q_short}",
                6,
            ),
        ]
        if plan.alt_hop_text:
            blocks.append((font_bold, "#38bdf8", plan.alt_hop_text, 6))
        if plan.skipped_thin_sell_tier is not None:
            blocks.append(
                (
                    font_body,
                    "#fb923c",
                    f"Skipped thin wall: {plan.skipped_thin_sell_tier.ratio_str} ({plan.skipped_thin_sell_tier.stock:,} stock)",
                    6,
                )
            )
        blocks.append((font_bold, t_col, trend_msg, 0))

        measured: list[tuple[QFont, str, str, int, int]] = []
        total_h = 20
        for fnt, col, txt, gap in blocks:
            h_px = QFontMetrics(fnt).boundingRect(
                QRect(0, 0, r_inner_w, 2000), Qt.TextFlag.TextWordWrap, txt
            ).height()
            measured.append((fnt, col, txt, gap, h_px))
            total_h += h_px + gap

        r_h = max(140, total_h + 4)
        rx = cap_rect.right() + 16 if cap_rect.right() + r_w + 24 <= self.width() else max(8, self.width() - r_w - 8)
        ry = max(8, min(cap_rect.top(), self.height() - r_h - 8))
        r_rect = QRect(rx, ry, r_w, r_h)
        self._draw_card(painter, r_rect, "#8a6d3b", (16, 13, 10, 238))

        y_cur = ry + 10
        for fnt, col, txt, gap, h_px in measured:
            painter.setFont(fnt)
            painter.setPen(QColor(col))
            painter.drawText(
                QRect(rx + 12, y_cur, r_inner_w, h_px + 2),
                Qt.TextFlag.TextWordWrap | Qt.AlignmentFlag.AlignLeft,
                txt,
            )
            y_cur += h_px + gap
