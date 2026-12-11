"""8bitcn retro obsidian-and-gold vertical card PNG board renderers with Live OCR & claims."""

from __future__ import annotations

import io
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw, ImageFont

from hideout_warrior.market.models import Opportunity

# 8bitcn Obsidian & Gold Palette (matches web/src/index.css & desktop/src/index.css)
BG_OBSIDIAN = (14, 11, 8)         # #0e0b08
PANEL_DARK = (18, 14, 10)         # #120e0a
ROW_DARK = (22, 17, 13)           # #16110d
ROW_ALT = (28, 22, 16)            # #1c1610
HEADER_BG = (26, 20, 14)          # #1a140e
CARD_OUTLINE = (74, 57, 34)       # #4a3922
GOLD_BRIGHT = (244, 215, 139)     # #f4d78b
GOLD_MID = (200, 169, 110)        # #c8a96e
GOLD_BORDER = (110, 85, 44)       # #6e552c
TEXT_PRIMARY = (235, 224, 204)    # #ebe0cc
TEXT_MUTED = (156, 141, 119)      # #9c8d77
PROFIT_GREEN = (74, 222, 128)     # #4ade80
LIVE_BG = (14, 42, 26)            # #0e2a1a
WARN_AMBER = (251, 191, 36)       # #fbbf24
DANGER_RED = (248, 113, 113)      # #f87171
SPIKE_CYAN = (56, 189, 248)       # #38bdf8

SIGNAL_COLORS = {
    "Surge": ((22, 65, 42), PROFIT_GREEN),
    "Spike": ((16, 56, 78), SPIKE_CYAN),
    "Drying": ((74, 52, 16), WARN_AMBER),
    "Dump": ((78, 26, 26), DANGER_RED),
    "Persist": ((56, 44, 22), GOLD_BRIGHT),
}


_BUNDLED_PIXEL_FONT = (
    Path(__file__).resolve().parents[1] / "assets" / "fonts" / "PressStart2P-Regular.ttf"
)


def _load_font(
    size: int, bold: bool = False
) -> ImageFont.ImageFont | ImageFont.FreeTypeFont:
    if _BUNDLED_PIXEL_FONT.is_file():
        try:
            px_size = max(8, int(round(size * 0.72)))
            return ImageFont.truetype(str(_BUNDLED_PIXEL_FONT), size=px_size)
        except OSError:
            pass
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


def _load_mono_font(
    size: int, bold: bool = False
) -> ImageFont.ImageFont | ImageFont.FreeTypeFont:
    if _BUNDLED_PIXEL_FONT.is_file():
        try:
            px_size = max(8, int(round(size * 0.72)))
            return ImageFont.truetype(str(_BUNDLED_PIXEL_FONT), size=px_size)
        except OSError:
            pass
    candidates = (
        ["consolab.ttf", "DejaVuSansMono-Bold.ttf", "lucon.ttf"]
        if bold
        else ["consola.ttf", "DejaVuSansMono.ttf", "cour.ttf"]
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
    return _load_font(size, bold=bold)


def _truncate(text: str, max_len: int) -> str:
    return text if len(text) <= max_len else text[: max_len - 1] + "…"


def _text_width(
    draw: ImageDraw.ImageDraw,
    text: str,
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
) -> int:
    bbox = draw.textbbox((0, 0), text, font=font)
    return int(bbox[2] - bbox[0])


def _parse_hex_color(
    hex_str: str | None,
    fallback: tuple[int, int, int] = GOLD_BRIGHT,
) -> tuple[int, int, int]:
    if not hex_str:
        return fallback
    s = hex_str.strip().lstrip("#")
    if len(s) != 6:
        return fallback
    try:
        return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16))
    except ValueError:
        return fallback


def _darken(rgb: tuple[int, int, int], factor: float = 0.25) -> tuple[int, int, int]:
    return (
        max(10, int(rgb[0] * factor)),
        max(10, int(rgb[1] * factor)),
        max(10, int(rgb[2] * factor)),
    )


def _draw_pixel_box(
    draw: ImageDraw.ImageDraw,
    x1: int,
    y1: int,
    x2: int,
    y2: int,
    fill: tuple[int, int, int],
    border: tuple[int, int, int],
    inner_border: tuple[int, int, int] | None = None,
    notch: int = 3,
) -> None:
    """Draw a crisp 8-bit stepped-corner pixel box with optional inner bezel."""
    n = max(1, notch)
    pts = [
        (x1 + n, y1),
        (x2 - n, y1),
        (x2 - n, y1 + n),
        (x2, y1 + n),
        (x2, y2 - n),
        (x2 - n, y2 - n),
        (x2 - n, y2),
        (x1 + n, y2),
        (x1 + n, y2 - n),
        (x1, y2 - n),
        (x1, y1 + n),
        (x1 + n, y1 + n),
    ]
    draw.polygon(pts, fill=fill)
    # Top / Bottom / Left / Right stepped border lines
    draw.line([(x1 + n, y1), (x2 - n, y1)], fill=border, width=2)
    draw.line([(x1 + n, y2), (x2 - n, y2)], fill=border, width=2)
    draw.line([(x1, y1 + n), (x1, y2 - n)], fill=border, width=2)
    draw.line([(x2, y1 + n), (x2, y2 - n)], fill=border, width=2)
    # Corner pixel blocks
    for cx, cy in (
        (x1 + n - 1, y1 + n - 1),
        (x2 - n, y1 + n - 1),
        (x1 + n - 1, y2 - n),
        (x2 - n, y2 - n),
    ):
        draw.rectangle((cx, cy, cx + 1, cy + 1), fill=border)

    if inner_border is not None and (x2 - x1) > 12 and (y2 - y1) > 12:
        draw.rectangle((x1 + 4, y1 + 4, x2 - 4, y2 - 4), outline=inner_border, width=1)


def _draw_pixel_pill(
    draw: ImageDraw.ImageDraw,
    x: int,
    y: int,
    text: str,
    bg: tuple[int, int, int],
    fg: tuple[int, int, int],
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
    pad_x: int = 6,
    height: int = 18,
) -> int:
    tw = _text_width(draw, text, font)
    w = tw + pad_x * 2
    draw.rectangle((x + 1, y, x + w - 1, y + height), fill=bg)
    draw.rectangle((x, y + 1, x + w, y + height - 1), fill=bg)
    draw.line([(x + 1, y), (x + w - 1, y)], fill=fg, width=1)
    draw.line([(x + 1, y + height), (x + w - 1, y + height)], fill=fg, width=1)
    draw.line([(x, y + 1), (x, y + height - 1)], fill=fg, width=1)
    draw.line([(x + w, y + 1), (x + w, y + height - 1)], fill=fg, width=1)
    draw.text((x + pad_x, y + 2), text, fill=fg, font=font)
    return w + 5


def _pill_width(
    draw: ImageDraw.ImageDraw,
    text: str,
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
    pad_x: int = 6,
) -> int:
    return _text_width(draw, text, font) + pad_x * 2


def _wrap_route(
    draw: ImageDraw.ImageDraw,
    text: str,
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
    max_w: int,
) -> list[str]:
    """Wrap long multi-hop routes cleanly across up to 2 lines without truncating."""
    if _text_width(draw, text, font) <= max_w:
        return [text]

    if " -> " in text:
        parts = text.split(" -> ")
        line1 = parts[0]
        split_idx = 1
        while split_idx < len(parts):
            cand = f"{line1} -> {parts[split_idx]}"
            if _text_width(draw, cand, font) <= max_w:
                line1 = cand
                split_idx += 1
            else:
                break
        if split_idx < len(parts):
            rem = " -> ".join(parts[split_idx:])
            return [f"{line1} ->", rem]

    words = text.split(" ")
    line1 = words[0]
    w_idx = 1
    while w_idx < len(words):
        cand = f"{line1} {words[w_idx]}"
        if _text_width(draw, cand, font) <= max_w:
            line1 = cand
            w_idx += 1
        else:
            break
    if w_idx < len(words):
        return [line1, " ".join(words[w_idx:])]
    return [text]


def _draw_sparkline(
    draw: ImageDraw.ImageDraw,
    x: int,
    y: int,
    w: int,
    h: int,
    series: list[float],
    default_color: tuple[int, int, int] = GOLD_MID,
) -> None:
    """Draw a compact 8-bit polyline sparkline inside (x, y, w, h)."""
    clean = [float(v) for v in series if v and v > 0]
    draw.rectangle((x, y, x + w, y + h), fill=(12, 9, 7), outline=CARD_OUTLINE, width=1)
    if len(clean) < 2:
        mid_y = y + h // 2
        draw.line([(x + 6, mid_y), (x + w - 6, mid_y)], fill=TEXT_MUTED, width=1)
        return

    lo, hi = min(clean), max(clean)
    span = hi - lo
    pct_chg = ((clean[-1] - clean[0]) / clean[0]) * 100.0 if clean[0] > 0 else 0.0
    color = PROFIT_GREEN if pct_chg >= 2.0 else (DANGER_RED if pct_chg <= -2.0 else default_color)

    pad_in = 4
    pts: list[tuple[float, float]] = []
    for idx, val in enumerate(clean):
        px = x + pad_in + (idx / (len(clean) - 1)) * (w - 2 * pad_in)
        if span <= 1e-12:
            py = y + h / 2.0
        else:
            py = y + h - pad_in - ((val - lo) / span) * (h - 2 * pad_in)
        pts.append((px, py))

    draw.line(pts, fill=color, width=2)
    lx, ly = pts[-1]
    draw.rectangle((lx - 2, ly - 2, lx + 2, ly + 2), fill=color)


def _format_pair_label(opp: Opportunity) -> str:
    if opp.kind == "spread" and len(opp.path) >= 2:
        return f"{opp.path[1]} / {opp.path[0]}"
    return " -> ".join(opp.path)


def _resolve_icon_path(
    opp: Opportunity, icon_manager: Any | None
) -> Path | None:
    if icon_manager is None:
        return None
    icon_key = opp.primary_item_key or (
        opp.path[1] if len(opp.path) > 1 else opp.path[0]
    )
    path = icon_manager.get_icon_path(icon_key, opp.primary_icon_url)
    return path if path and path.exists() else None


def _measure_opp_card(
    draw: ImageDraw.ImageDraw,
    width: int,
    opp: Opportunity,
    icon_manager: Any | None,
    font_bold: Any,
) -> tuple[list[str], Path | None, int]:
    """Compute wrapped route lines, optional icon path, and exact card height."""
    icon_path = _resolve_icon_path(opp, icon_manager)
    left_offset = 14 + 34 + (34 if icon_path else 0)
    right_reserve = 14 + 96 + 32
    max_route_w = max(180, width - left_offset - right_reserve)
    lines = _wrap_route(draw, _format_pair_label(opp), font_bold, max_route_w)
    card_h = 90 if len(lines) > 1 else 72
    return lines, icon_path, card_h


def _draw_opp_card(
    img: Image.Image,
    draw: ImageDraw.ImageDraw,
    x: int,
    y: int,
    width: int,
    idx: int,
    opp: Opportunity,
    budget_div: float | None,
    icon_manager: Any | None,
    fonts: dict[str, Any],
    claim: dict[str, Any] | None = None,
) -> int:
    """Draw an 8bitcn 2-line vertical opportunity card and return its rendered height."""
    lines, icon_path, card_h = _measure_opp_card(
        draw, width, opp, icon_manager, fonts["bold"]
    )
    bg_col = ROW_DARK if idx % 2 == 1 else ROW_ALT
    border_col = PROFIT_GREEN if opp.has_live_override else CARD_OUTLINE
    _draw_pixel_box(
        draw,
        x,
        y,
        x + width,
        y + card_h,
        fill=bg_col,
        border=border_col,
        notch=2,
    )

    # Line 1: Rank + Icon + Full Pair/Route + inline [LIVE]/[CLAIMED] + Right Sparkline
    rank_x = x + 14
    draw.text((rank_x, y + 11), f"#{idx}", fill=GOLD_BRIGHT, font=fonts["mono_bold"])

    cur_x = rank_x + 34
    if icon_path is not None:
        try:
            ic = (
                Image.open(icon_path)
                .convert("RGBA")
                .resize((26, 26), Image.Resampling.LANCZOS)
            )
            img.paste(ic, (cur_x, y + 8), ic)
            cur_x += 34
        except Exception:
            pass

    for l_idx, line_txt in enumerate(lines[:2]):
        draw.text(
            (cur_x, y + 10 + l_idx * 18),
            line_txt,
            fill=TEXT_PRIMARY,
            font=fonts["bold"],
        )

    # Inline [LIVE] / [CLAIMED: Name] badges on line 1 if space permits before sparkline
    spark_w, spark_h = 96, 26
    spark_x = x + width - 14 - spark_w
    spark_y = y + 8
    inline_x = cur_x + _text_width(draw, lines[0], fonts["bold"]) + 10
    badge_limit_x = spark_x - 38

    if opp.has_live_override:
        bw = _pill_width(draw, "LIVE", fonts["pill"])
        if inline_x + bw <= badge_limit_x:
            inline_x += _draw_pixel_pill(
                draw, inline_x, y + 9, "LIVE", LIVE_BG, PROFIT_GREEN, fonts["pill"]
            )

    if claim and claim.get("claimed_by"):
        c_lbl = f"CLAIM: {_truncate(str(claim['claimed_by']), 10).upper()}"
        c_fg = _parse_hex_color(claim.get("color"), GOLD_BRIGHT)
        c_bg = _darken(c_fg, 0.24)
        bw = _pill_width(draw, c_lbl, fonts["pill"])
        if inline_x + bw <= badge_limit_x:
            _draw_pixel_pill(draw, inline_x, y + 9, c_lbl, c_bg, c_fg, fonts["pill"])

    draw.text(
        (spark_x - 30, spark_y + 6),
        "24H",
        fill=TEXT_MUTED,
        font=fonts["pill"],
    )
    _draw_sparkline(draw, spark_x, spark_y, spark_w, spark_h, opp.sparkline)

    # Line 2: Metrics (ROI, Fill %, Cap, Min Div if >1, Persist, Win) + right-aligned signal pills
    line2_y = y + (59 if len(lines) > 1 else 43)
    per_div = opp.profit_per_div if opp.profit_per_div > 0 else (opp.roi_pct / 100.0)
    if budget_div and budget_div > 0:
        roi_txt = f"+{opp.est_profit_div:.2f}D (+{opp.roi_pct:.1f}%)"
    else:
        roi_txt = f"+{opp.roi_pct:.1f}% (+{per_div:.3f}D/1D)"

    mx = x + 14
    draw.text((mx, line2_y), roi_txt, fill=PROFIT_GREEN, font=fonts["mono_bold"])
    mx += _text_width(draw, roi_txt, fonts["mono_bold"])

    # Fillable %
    fill_pct = float(getattr(opp, "fillable_pct", 100.0))
    fill_col = (
        PROFIT_GREEN
        if fill_pct >= 80.0
        else (WARN_AMBER if fill_pct >= 40.0 else DANGER_RED)
    )
    sep = "  •  "
    draw.text((mx, line2_y + 1), sep, fill=TEXT_MUTED, font=fonts["sub"])
    mx += _text_width(draw, sep, fonts["sub"])
    fill_txt = f"Fill {fill_pct:.0f}%"
    draw.text((mx, line2_y), fill_txt, fill=fill_col, font=fonts["mono_bold"])
    mx += _text_width(draw, fill_txt, fonts["mono_bold"])

    safe_cap = (
        opp.max_safe_cap_div if opp.max_safe_cap_div > 0 else opp.deployable_cap_div
    )
    speed_tag = "FAST" if safe_cap >= 100.0 else ("MED" if safe_cap >= 20.0 else "SLOW")
    min_b = float(getattr(opp, "min_budget_div", 0.0))
    min_seg = f"  •  Min {min_b:.0f}D" if min_b > 1.0 else ""
    mid_txt = f"  •  {speed_tag} {safe_cap:.0f}D/h{min_seg}  •  "
    draw.text((mx, line2_y + 1), mid_txt, fill=TEXT_PRIMARY, font=fonts["mono"])
    mx += _text_width(draw, mid_txt, fonts["mono"])

    if "Dump" in opp.signals or opp.trend_winrate_pct < 50:
        safety_tag, safety_col = "RISKY", DANGER_RED
    elif opp.trend_winrate_pct >= 70 and safe_cap >= 25.0:
        safety_tag, safety_col = "SAFE", PROFIT_GREEN
    else:
        safety_tag, safety_col = "CAUTION", WARN_AMBER
    draw.text((mx, line2_y), safety_tag, fill=safety_col, font=fonts["mono_bold"])
    mx += _text_width(draw, safety_tag, fonts["mono_bold"])

    # Right-aligned signal pills (collision-guarded)
    shown = [s for s in opp.signals if s != "Persist"][:2] or (
        ["Persist"] if "Persist" in opp.signals else []
    )
    if shown:
        total_pills_w = sum(
            _pill_width(draw, s.upper(), fonts["pill"]) + 5 for s in shown
        ) - 5
        pill_x = x + width - 14 - total_pills_w
        if pill_x >= mx + 10:
            for sig in shown:
                p_bg, p_fg = SIGNAL_COLORS.get(sig, ((45, 38, 28), TEXT_PRIMARY))
                pill_x += _draw_pixel_pill(
                    draw, pill_x, line2_y - 2, sig.upper(), p_bg, p_fg, fonts["pill"]
                )

    return card_h


def _fmt_age(captured_at: int, now_ts: int) -> str:
    age = max(0, now_ts - int(captured_at))
    if age < 60:
        return f"{age}s"
    return f"{age // 60}m"


def _measure_fact_checker_panel(
    live_books: list[Any],
    stale_wanted_legs: list[dict[str, Any]],
) -> int:
    n_books = max(1, min(3, len(live_books)))
    n_stale = min(3, len(stale_wanted_legs))
    # Title bar (28) + book lines + optional stale header/lines + bottom pad
    h = 34 + n_books * 20
    if n_stale > 0:
        h += 24 + n_stale * 20
    return h + 10


def _draw_fact_checker_panel(
    draw: ImageDraw.ImageDraw,
    x: int,
    y: int,
    width: int,
    live_books: list[Any],
    stale_wanted_legs: list[dict[str, Any]],
    fonts: dict[str, Any],
) -> int:
    panel_h = _measure_fact_checker_panel(live_books, stale_wanted_legs)
    _draw_pixel_box(
        draw,
        x,
        y,
        x + width,
        y + panel_h,
        fill=PANEL_DARK,
        border=GOLD_BORDER,
        notch=2,
    )
    fresh_cnt = sum(1 for b in live_books if not getattr(b, "quarantined", False))
    quar_cnt = sum(1 for b in live_books if getattr(b, "quarantined", False))
    draw.text(
        (x + 12, y + 8),
        "LIVE FACT-CHECKER & SCAN QUEUE",
        fill=GOLD_BRIGHT,
        font=fonts["hdr"],
    )
    badge_txt = f"{fresh_cnt} Fresh / {quar_cnt} Quar"
    bw = _text_width(draw, badge_txt, fonts["mono"])
    draw.text((x + width - 12 - bw, y + 9), badge_txt, fill=TEXT_MUTED, font=fonts["mono"])

    cy = y + 32
    now_ts = int(time.time())
    if not live_books:
        draw.text(
            (x + 14, cy),
            "No live Rust OCR scans pushed yet. Enable 'Push live OCR scans' in Desktop.",
            fill=TEXT_MUTED,
            font=fonts["sub"],
        )
        cy += 20
    else:
        for b in live_books[:3]:
            have_n = getattr(b, "have_name", "") or getattr(b, "have_id", "")
            want_n = getattr(b, "want_name", "") or getattr(b, "want_id", "")
            ratio = float(getattr(b, "best_ratio", 0.0))
            stock = int(round(float(getattr(b, "total_visible_stock", 0.0))))
            sub_by = str(getattr(b, "submitted_by", "Trader") or "Trader")
            quar = bool(getattr(b, "quarantined", False))
            age_s = _fmt_age(int(getattr(b, "captured_at", now_ts)), now_ts)
            tag = "[QUAR]" if quar else "[LIVE]"
            col = DANGER_RED if quar else PROFIT_GREEN
            line = f"{tag} {_truncate(f'{have_n} -> {want_n}', 30)}  |  1:{ratio:.3g}  |  Stk {stock:,}  |  {sub_by} ({age_s} ago)"
            draw.text((x + 14, cy), _truncate(line, 92), fill=col, font=fonts["mono"])
            cy += 20

    if stale_wanted_legs:
        cy += 4
        draw.text(
            (x + 14, cy),
            "NEEDS LIVE ALT SCAN (Highest Unverified Legs):",
            fill=WARN_AMBER,
            font=fonts["pill"],
        )
        cy += 18
        for leg in stale_wanted_legs[:3]:
            h_name = leg.get("have_name", leg.get("have_id", "?"))
            w_name = leg.get("want_name", leg.get("want_id", "?"))
            roi = float(leg.get("best_opp_roi_pct", 0.0))
            vol = float(leg.get("hourly_volume_div", 0.0))
            txt = f"• {_truncate(f'{h_name} -> {w_name}', 38)}   (+{roi:.1f}% opp, {vol:.0f} Div/h)"
            draw.text((x + 18, cy), txt, fill=TEXT_PRIMARY, font=fonts["mono"])
            cy += 20

    return panel_h


def _render_vertical_board(
    sections: list[tuple[str, list[Opportunity], str]],
    highlights: dict[str, Any],
    league: str,
    source: str,
    title_text: str,
    budget_div: float | None = None,
    icon_manager: Any | None = None,
    hour_ts: int | None = None,
    show_div_chart: bool = True,
    live_books: list[Any] | None = None,
    stale_wanted_legs: list[dict[str, Any]] | None = None,
    claims: dict[str, dict[str, Any]] | None = None,
    show_fact_checker: bool = False,
) -> bytes:
    """Render an 820px-wide 8bitcn vertical stacked card board with zero path truncation."""
    width = 820
    pad = 18
    inner_w = width - 2 * pad
    header_h = 94
    section_hdr_h = 28
    card_gap = 6
    empty_h = 44
    footer_h = 68

    fonts = {
        "title": _load_font(19, bold=True),
        "sub": _load_font(13, bold=False),
        "hdr": _load_font(12, bold=True),
        "bold": _load_font(14, bold=True),
        "pill": _load_font(11, bold=True),
        "mono": _load_mono_font(12, bold=False),
        "mono_bold": _load_mono_font(13, bold=True),
    }

    measure_img = Image.new("RGBA", (1, 1))
    measure_draw = ImageDraw.Draw(measure_img)

    body_h = 0
    for sec_idx, (_sec_title, opps, _empty_msg) in enumerate(sections):
        if sec_idx > 0:
            body_h += 8
        body_h += section_hdr_h + 6
        if not opps:
            body_h += empty_h
        else:
            for c_idx, opp in enumerate(opps):
                _, _, ch = _measure_opp_card(
                    measure_draw, inner_w, opp, icon_manager, fonts["bold"]
                )
                body_h += ch + (card_gap if c_idx < len(opps) - 1 else 0)

    fc_books = live_books or []
    fc_stale = stale_wanted_legs or []
    fact_h = _measure_fact_checker_panel(fc_books, fc_stale) if show_fact_checker else 0
    fact_gap = 10 if show_fact_checker else 0

    height = pad + header_h + 10 + body_h + fact_gap + fact_h + 12 + footer_h + pad

    img = Image.new("RGBA", (width, height), BG_OBSIDIAN + (255,))
    draw = ImageDraw.Draw(img)

    # Outer 8bitcn double bezel frame
    _draw_pixel_box(
        draw,
        4,
        4,
        width - 5,
        height - 5,
        fill=BG_OBSIDIAN,
        border=GOLD_MID,
        inner_border=CARD_OUTLINE,
        notch=4,
    )

    # Header band
    _draw_pixel_box(
        draw,
        pad,
        pad,
        width - pad,
        pad + header_h,
        fill=HEADER_BG,
        border=GOLD_BORDER,
        notch=3,
    )
    draw.text(
        (pad + 14, pad + 10),
        f"{title_text}  •  {league.upper()}",
        fill=GOLD_BRIGHT,
        font=fonts["title"],
    )

    ts_label = (
        datetime.fromtimestamp(hour_ts, tz=timezone.utc).strftime("Updated %H:%M UTC")
        if hour_ts
        else "Live Snapshot"
    )
    ts_w = _text_width(draw, ts_label, fonts["sub"])
    draw.text(
        (width - pad - 14 - ts_w, pad + 12),
        ts_label,
        fill=TEXT_MUTED,
        font=fonts["sub"],
    )

    div_ex = highlights.get("divine_to_exalt", 100.0)
    chaos_ex = highlights.get("chaos_to_exalt", 4.0)
    budget_txt = (
        f"Budget: {budget_div:g} Div"
        if budget_div and budget_div > 0
        else "General View (per 1 Div)"
    )
    claims_map = claims or {}
    meta_parts = [source.upper(), budget_txt]
    if live_books is not None or claims is not None:
        meta_parts.append(f"{len(fc_books)} Live Books • {len(claims_map)} Claimed")
    draw.text(
        (pad + 14, pad + 38),
        "   •   ".join(meta_parts),
        fill=TEXT_PRIMARY,
        font=fonts["sub"],
    )
    draw.text(
        (pad + 14, pad + 61),
        f"1 Div = {div_ex:g} Ex   •   1 Chaos = {chaos_ex:g} Ex",
        fill=GOLD_MID,
        font=fonts["mono_bold"],
    )

    if show_div_chart:
        div_series = highlights.get("div_ex_series", [])
        chart_w, chart_h = 154, 34
        chart_x = width - pad - 14 - chart_w
        chart_y = pad + 44
        draw.text(
            (chart_x - 56, chart_y + 10),
            "DIV/EX:",
            fill=TEXT_MUTED,
            font=fonts["pill"],
        )
        _draw_sparkline(
            draw,
            chart_x,
            chart_y,
            chart_w,
            chart_h,
            div_series,
            default_color=GOLD_BRIGHT,
        )

    # Body sections
    y_cur = pad + header_h + 10
    for sec_idx, (sec_title, opps, empty_msg) in enumerate(sections):
        if sec_idx > 0:
            y_cur += 8

        _draw_pixel_box(
            draw,
            pad,
            y_cur,
            width - pad,
            y_cur + section_hdr_h,
            fill=(26, 21, 16),
            border=GOLD_BORDER,
            notch=2,
        )
        draw.text((pad + 12, y_cur + 6), sec_title, fill=GOLD_BRIGHT, font=fonts["hdr"])
        count_lbl = f"{len(opps)} qualifying"
        cw = _text_width(draw, count_lbl, fonts["hdr"])
        draw.text(
            (width - pad - 12 - cw, y_cur + 6),
            count_lbl,
            fill=TEXT_MUTED,
            font=fonts["hdr"],
        )
        y_cur += section_hdr_h + 6

        if not opps:
            _draw_pixel_box(
                draw,
                pad,
                y_cur,
                width - pad,
                y_cur + empty_h,
                fill=ROW_DARK,
                border=CARD_OUTLINE,
                notch=2,
            )
            draw.text((pad + 14, y_cur + 13), empty_msg, fill=TEXT_MUTED, font=fonts["sub"])
            y_cur += empty_h
        else:
            for c_idx, opp in enumerate(opps, start=1):
                opp_claim = claims_map.get(getattr(opp, "opportunity_id", ""))
                ch = _draw_opp_card(
                    img=img,
                    draw=draw,
                    x=pad,
                    y=y_cur,
                    width=inner_w,
                    idx=c_idx,
                    opp=opp,
                    budget_div=budget_div,
                    icon_manager=icon_manager,
                    fonts=fonts,
                    claim=opp_claim,
                )
                y_cur += ch + (card_gap if c_idx < len(opps) else 0)

    if show_fact_checker:
        y_cur += fact_gap
        y_cur += _draw_fact_checker_panel(
            draw, pad, y_cur, inner_w, fc_books, fc_stale, fonts
        )

    # Footer: Volume Surges (fallback Hottest Liquidity) + Falling Knives
    y_foot = y_cur + 12
    _draw_pixel_box(
        draw,
        pad,
        y_foot,
        width - pad,
        y_foot + footer_h,
        fill=HEADER_BG,
        border=GOLD_BORDER,
        notch=3,
    )

    surges = highlights.get("volume_surges", [])
    if surges:
        surge_txt = ", ".join(
            f"{s.get('item', s.get('label', '?'))} {float(s.get('surge_mult', 0)):.1f}x ({float(s.get('vol_div', 0)):.0f}D/h)"
            for s in surges[:3]
        )
        line1_lbl = f"Volume Surges: {_truncate(surge_txt, 82)}"
        line1_col = PROFIT_GREEN
    else:
        hot = highlights.get("hottest_liquidity", [])
        hot_txt = (
            ", ".join(f"{name} ({vol:.0f} Div/h)" for name, vol in hot)
            if hot
            else "Pending data"
        )
        line1_lbl = f"Hottest Liquidity: {_truncate(hot_txt, 82)}"
        line1_col = GOLD_MID

    dump = highlights.get("dumping_watch", [])
    dump_txt = (
        ", ".join(f"{name} ({chg:+.1f}%)" for name, chg in dump)
        if dump
        else "None >5% drop"
    )

    draw.text((pad + 14, y_foot + 14), line1_lbl, fill=line1_col, font=fonts["sub"])
    draw.text(
        (pad + 14, y_foot + 38),
        f"Falling Knives (Avoid): {_truncate(dump_txt, 78)}",
        fill=WARN_AMBER if dump else TEXT_MUTED,
        font=fonts["sub"],
    )

    out = io.BytesIO()
    img.convert("RGB").save(out, format="PNG", optimize=True)
    return out.getvalue()


def render_market_board_png(
    opportunities: list[Opportunity],
    highlights: dict[str, Any],
    league: str,
    source: str,
    budget_div: float | None = None,
    icon_manager: Any | None = None,
    hour_ts: int | None = None,
    max_rows: int = 8,
    title_text: str = "GGG OFFICIAL  •  LIMIT & VWAP",
    vwap_opportunities: list[Opportunity] | None = None,
    show_div_chart: bool = True,
    live_books: list[Any] | None = None,
    claims: dict[str, dict[str, Any]] | None = None,
) -> bytes:
    """Render Board 1: 8bitcn vertical card board for GGG Limit flips & VWAP cycles."""
    cap = max(1, max_rows)
    if vwap_opportunities is not None:
        sections = [
            (
                "SAFE LIMIT FLIPS (TWO-SIDED)",
                opportunities[:cap],
                "No two-sided Limit flips cleared the gates this hour.",
            ),
            (
                "GGG VWAP CYCLES (MULTI-HOP)",
                vwap_opportunities[:4],
                "No multi-hop GGG VWAP cycles cleared the hurdle this hour.",
            ),
        ]
    else:
        sections = [
            (
                "TOP PROMISING OPPORTUNITIES",
                opportunities[:cap],
                "No flips currently clear the liquidity, ROI, and persistence gates.",
            )
        ]
    return _render_vertical_board(
        sections=sections,
        highlights=highlights,
        league=league,
        source=source,
        title_text=title_text,
        budget_div=budget_div,
        icon_manager=icon_manager,
        hour_ts=hour_ts,
        show_div_chart=show_div_chart,
        live_books=live_books,
        claims=claims,
        show_fact_checker=False,
    )


def render_scout_board_png(
    opportunities: list[Opportunity],
    highlights: dict[str, Any],
    league: str,
    budget_div: float | None = None,
    icon_manager: Any | None = None,
    hour_ts: int | None = None,
    max_rows: int = 6,
    live_books: list[Any] | None = None,
    stale_wanted_legs: list[dict[str, Any]] | None = None,
    claims: dict[str, dict[str, Any]] | None = None,
) -> bytes:
    """Render Board 2: poe2scout intra-hour VWAP cycles & Live Fact-Checker panel."""
    sections = [
        (
            "INTRA-HOUR VWAP CYCLES",
            opportunities[: max(1, max_rows)],
            "No intra-hour poe2scout VWAP cycles cleared the hurdle right now.",
        )
    ]
    return _render_vertical_board(
        sections=sections,
        highlights=highlights,
        league=league,
        source="poe2scout",
        title_text="POE2SCOUT  •  PULSE & FACT-CHECKER",
        budget_div=budget_div,
        icon_manager=icon_manager,
        hour_ts=hour_ts,
        show_div_chart=True,
        live_books=live_books,
        stale_wanted_legs=stale_wanted_legs,
        claims=claims,
        show_fact_checker=True,
    )
