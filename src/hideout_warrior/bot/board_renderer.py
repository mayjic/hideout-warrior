"""Gilded obsidian-and-gold PNG table card renderer for Discord market boards."""

from __future__ import annotations

import io
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw, ImageFont

from hideout_warrior.market.models import Opportunity

# Gilded PoE Palette
BG_OBSIDIAN = (13, 11, 9)
ROW_DARK = (22, 18, 15)
ROW_ALT = (28, 23, 19)
HEADER_BG = (33, 26, 18)
GOLD_BRIGHT = (227, 196, 122)
GOLD_MID = (200, 169, 110)
GOLD_BORDER = (110, 85, 44)
TEXT_PRIMARY = (235, 224, 204)
TEXT_MUTED = (156, 141, 119)
PROFIT_GREEN = (74, 222, 128)
WARN_AMBER = (251, 191, 36)
DANGER_RED = (248, 113, 113)
SPIKE_CYAN = (56, 189, 248)

SIGNAL_COLORS = {
    "Surge": ((22, 65, 42), PROFIT_GREEN),
    "Spike": ((16, 56, 78), SPIKE_CYAN),
    "Drying": ((74, 52, 16), WARN_AMBER),
    "Dump": ((78, 26, 26), DANGER_RED),
    "Persist": ((56, 44, 22), GOLD_BRIGHT),
}


def _load_font(size: int, bold: bool = False) -> ImageFont.ImageFont | ImageFont.FreeTypeFont:
    candidates = (
        ["segoeuib.ttf", "DejaVuSans-Bold.ttf", "arialbd.ttf"]
        if bold
        else ["segoeui.ttf", "DejaVuSans.ttf", "arial.ttf"]
    )
    for fname in candidates:
        for prefix in (
            "",
            "C:/Windows/Fonts/",
            "/usr/share/fonts/truetype/dejavu/",
            "/usr/share/fonts/truetype/liberation/",
        ):
            try:
                return ImageFont.truetype(f"{prefix}{fname}", size=size)
            except OSError:
                continue
    return ImageFont.load_default()


def _truncate(text: str, max_len: int) -> str:
    return text if len(text) <= max_len else text[: max_len - 1] + "…"


def _draw_pill(
    draw: ImageDraw.ImageDraw,
    x: int,
    y: int,
    text: str,
    bg: tuple[int, int, int],
    fg: tuple[int, int, int],
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
) -> int:
    bbox = draw.textbbox((0, 0), text, font=font)
    tw = bbox[2] - bbox[0]
    th = bbox[3] - bbox[1]
    pad_x = 7
    pad_y = 3
    w = tw + pad_x * 2
    h = th + pad_y * 2
    draw.rounded_rectangle((x, y, x + w, y + h), radius=4, fill=bg, outline=fg, width=1)
    draw.text((x + pad_x, y + pad_y - 1), text, fill=fg, font=font)
    return w + 5


def render_market_board_png(
    opportunities: list[Opportunity],
    highlights: dict[str, Any],
    league: str,
    source: str,
    budget_div: float | None = None,
    icon_manager: Any | None = None,
    hour_ts: int | None = None,
) -> bytes:
    """Render a crisp gilded PNG table card of top opportunities + market pulse."""
    width = 1120
    pad = 22
    header_h = 84
    col_hdr_h = 36
    row_h = 46
    footer_h = 68

    rows = opportunities[:8]
    body_h = max(1, len(rows)) * row_h if rows else 90
    height = pad + header_h + col_hdr_h + body_h + footer_h + pad

    img = Image.new("RGBA", (width, height), BG_OBSIDIAN + (255,))
    draw = ImageDraw.Draw(img)

    font_title = _load_font(22, bold=True)
    font_sub = _load_font(14, bold=False)
    font_hdr = _load_font(13, bold=True)
    font_row = _load_font(14, bold=False)
    font_bold = _load_font(14, bold=True)
    font_pill = _load_font(11, bold=True)

    # Outer gilded frame
    draw.rounded_rectangle(
        (4, 4, width - 5, height - 5),
        radius=8,
        fill=BG_OBSIDIAN,
        outline=GOLD_MID,
        width=2,
    )

    # Header band
    draw.rectangle((pad, pad, width - pad, pad + header_h - 6), fill=HEADER_BG, outline=GOLD_BORDER, width=1)
    draw.text((pad + 14, pad + 10), f"HIDEOUT WARRIOR  •  {league.upper()}", fill=GOLD_BRIGHT, font=font_title)

    ts_label = (
        datetime.fromtimestamp(hour_ts, tz=timezone.utc).strftime("Updated %H:%M UTC")
        if hour_ts
        else "Live Snapshot"
    )
    div_ex = highlights.get("divine_to_exalt", 100.0)
    chaos_ex = highlights.get("chaos_to_exalt", 4.0)
    budget_txt = f"Budget: {budget_div:g} Div" if budget_div and budget_div > 0 else "General View (per 1 Div)"
    pulse_line = f"Source: {source.upper()}   •   {budget_txt}   •   1 Div = {div_ex:g} Ex   •   1 Chaos = {chaos_ex:g} Ex"
    draw.text((pad + 14, pad + 44), pulse_line, fill=TEXT_PRIMARY, font=font_sub)

    ts_bbox = draw.textbbox((0, 0), ts_label, font=font_sub)
    draw.text((width - pad - 14 - (ts_bbox[2] - ts_bbox[0]), pad + 16), ts_label, fill=TEXT_MUTED, font=font_sub)

    # Column coordinates
    y_col = pad + header_h
    draw.rectangle((pad, y_col, width - pad, y_col + col_hdr_h), fill=(26, 21, 16), outline=GOLD_BORDER, width=1)

    cols = [
        (pad + 12, "#"),
        (pad + 44, "PAIR / ROUTE"),
        (pad + 382, "TYPE"),
        (pad + 472, "ROI %"),
        (pad + 558, "EST PROFIT" if budget_div and budget_div > 0 else "PER 1 DIV"),
        (pad + 686, "SAFE CAP"),
        (pad + 784, "PERSIST"),
        (pad + 866, "WIN"),
        (pad + 926, "SIGNALS"),
    ]
    for cx, title in cols:
        draw.text((cx, y_col + 10), title, fill=GOLD_MID, font=font_hdr)

    # Rows
    y_cur = y_col + col_hdr_h
    if not rows:
        draw.rectangle((pad, y_cur, width - pad, y_cur + body_h), fill=ROW_DARK, outline=GOLD_BORDER, width=1)
        draw.text(
            (pad + 20, y_cur + 34),
            "No flips currently clear the ROI, liquidity, and persistence gates.",
            fill=TEXT_MUTED,
            font=font_sub,
        )
        y_cur += body_h
    else:
        for idx, opp in enumerate(rows, start=1):
            bg_col = ROW_DARK if idx % 2 == 1 else ROW_ALT
            draw.rectangle((pad, y_cur, width - pad, y_cur + row_h), fill=bg_col, outline=(48, 39, 27), width=1)

            ty = y_cur + 14
            draw.text((cols[0][0], ty), f"{idx}", fill=GOLD_MID, font=font_bold)

            # Icon + Pair label
            text_x = cols[1][0]
            icon_path: Path | None = None
            if icon_manager is not None:
                icon_key = opp.primary_item_key or (opp.path[1] if len(opp.path) > 1 else opp.path[0])
                icon_path = icon_manager.get_icon_path(icon_key, opp.primary_icon_url)
            if icon_path and icon_path.exists():
                try:
                    ic = Image.open(icon_path).convert("RGBA").resize((26, 26), Image.Resampling.LANCZOS)
                    img.paste(ic, (text_x, y_cur + 10), ic)
                    text_x += 34
                except Exception:
                    pass

            if opp.kind == "spread" and len(opp.path) >= 2:
                pair_label = f"{opp.path[1]} / {opp.path[0]}"
                type_label = "Limit"
            else:
                pair_label = " -> ".join(opp.path)
                type_label = "Cycle" if opp.pricing_mode == "passive_limit" else "VWAP"

            draw.text((text_x, ty), _truncate(pair_label, 34), fill=TEXT_PRIMARY, font=font_bold)
            draw.text((cols[2][0], ty), type_label, fill=TEXT_MUTED, font=font_row)
            draw.text((cols[3][0], ty), f"+{opp.roi_pct:.1f}%", fill=PROFIT_GREEN, font=font_bold)

            if budget_div and budget_div > 0:
                profit_txt = f"+{opp.est_profit_div:.2f} Div"
            else:
                per_div = opp.profit_per_div if opp.profit_per_div > 0 else (opp.roi_pct / 100.0)
                profit_txt = f"+{per_div:.3f} Div"
            draw.text((cols[4][0], ty), profit_txt, fill=GOLD_BRIGHT, font=font_bold)

            safe_cap = opp.max_safe_cap_div if opp.max_safe_cap_div > 0 else opp.deployable_cap_div
            draw.text((cols[5][0], ty), f"{safe_cap:.0f} Div/h", fill=TEXT_PRIMARY, font=font_row)
            draw.text(
                (cols[6][0], ty),
                f"{opp.persistence_hits}/{opp.persistence_window}",
                fill=TEXT_PRIMARY,
                font=font_row,
            )
            win_col = PROFIT_GREEN if opp.trend_winrate_pct >= 75 else (WARN_AMBER if opp.trend_winrate_pct >= 55 else DANGER_RED)
            draw.text((cols[7][0], ty), f"{opp.trend_winrate_pct:.0f}%", fill=win_col, font=font_bold)

            # Signal pills
            px = cols[8][0]
            py = y_cur + 12
            shown_signals = [s for s in opp.signals if s != "Persist"][:2] or (["Persist"] if "Persist" in opp.signals else [])
            for sig in shown_signals:
                p_bg, p_fg = SIGNAL_COLORS.get(sig, ((45, 38, 28), TEXT_PRIMARY))
                px += _draw_pill(draw, px, py, sig.upper(), p_bg, p_fg, font_pill)

            y_cur += row_h

    # Footer: Hottest Liquidity + Dumping Watch
    draw.rectangle((pad, y_cur + 8, width - pad, height - pad), fill=HEADER_BG, outline=GOLD_BORDER, width=1)
    hot = highlights.get("hottest_liquidity", [])
    hot_txt = ", ".join(f"{name} ({vol:.0f} Div/h)" for name, vol in hot) if hot else "Pending data"
    dump = highlights.get("dumping_watch", [])
    dump_txt = ", ".join(f"{name} ({chg:+.1f}%)" for name, chg in dump) if dump else "None >5% drop"

    draw.text((pad + 14, y_cur + 16), f"Hottest Liquidity: {_truncate(hot_txt, 95)}", fill=GOLD_MID, font=font_sub)
    draw.text((pad + 14, y_cur + 38), f"Dumping Watch: {_truncate(dump_txt, 95)}", fill=WARN_AMBER if dump else TEXT_MUTED, font=font_sub)

    out = io.BytesIO()
    img.convert("RGB").save(out, format="PNG", optimize=True)
    return out.getvalue()
