"""Gilded obsidian-and-gold vertical card PNG board renderers with sparklines & Div/Ex chart."""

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
CARD_OUTLINE = (54, 43, 29)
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


def _load_font(
    size: int, bold: bool = False
) -> ImageFont.ImageFont | ImageFont.FreeTypeFont:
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


def _text_width(
    draw: ImageDraw.ImageDraw,
    text: str,
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
) -> int:
    bbox = draw.textbbox((0, 0), text, font=font)
    return int(bbox[2] - bbox[0])


def _wrap_route(
    draw: ImageDraw.ImageDraw,
    text: str,
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
    max_w: int,
) -> list[str]:
    """Wrap long multi-hop routes cleanly across up to 2 lines without truncating."""
    if _text_width(draw, text, font) <= max_w:
        return [text]

    # Prefer splitting cleanly at " -> " hop boundaries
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

    # Fallback: split at word boundaries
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


def _pill_width(
    draw: ImageDraw.ImageDraw,
    text: str,
    font: ImageFont.ImageFont | ImageFont.FreeTypeFont,
) -> int:
    return _text_width(draw, text, font) + 14


def _draw_sparkline(
    draw: ImageDraw.ImageDraw,
    x: int,
    y: int,
    w: int,
    h: int,
    series: list[float],
    default_color: tuple[int, int, int] = GOLD_MID,
) -> None:
    """Draw a compact polyline sparkline inside (x, y, w, h)."""
    clean = [float(v) for v in series if v and v > 0]
    draw.rounded_rectangle(
        (x, y, x + w, y + h), radius=3, fill=(17, 14, 11), outline=(48, 39, 27), width=1
    )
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
    draw.ellipse((lx - 2, ly - 2, lx + 2, ly + 2), fill=color)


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
    right_reserve = 14 + 96 + 32  # sparkline + "24H" label + padding
    max_route_w = max(180, width - left_offset - right_reserve)
    lines = _wrap_route(draw, _format_pair_label(opp), font_bold, max_route_w)
    card_h = 88 if len(lines) > 1 else 70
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
) -> int:
    """Draw a 2-line vertical opportunity card and return its rendered height."""
    lines, icon_path, card_h = _measure_opp_card(
        draw, width, opp, icon_manager, fonts["bold"]
    )
    bg_col = ROW_DARK if idx % 2 == 1 else ROW_ALT
    draw.rounded_rectangle(
        (x, y, x + width, y + card_h),
        radius=6,
        fill=bg_col,
        outline=CARD_OUTLINE,
        width=1,
    )

    # Line 1: Rank + Icon + Full Pair/Route + Right Sparkline
    rank_x = x + 14
    draw.text((rank_x, y + 11), f"#{idx}", fill=GOLD_MID, font=fonts["bold"])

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

    # Right-aligned "24H" + 96x26 sparkline
    spark_w, spark_h = 96, 26
    spark_x = x + width - 14 - spark_w
    spark_y = y + 8
    draw.text(
        (spark_x - 30, spark_y + 6),
        "24H",
        fill=TEXT_MUTED,
        font=fonts["pill"],
    )
    _draw_sparkline(draw, spark_x, spark_y, spark_w, spark_h, opp.sparkline)

    # Line 2: Gilded metrics + right-aligned signal pills
    line2_y = y + (58 if len(lines) > 1 else 42)
    per_div = opp.profit_per_div if opp.profit_per_div > 0 else (opp.roi_pct / 100.0)
    if budget_div and budget_div > 0:
        roi_txt = f"+{opp.est_profit_div:.2f}D (+{opp.roi_pct:.1f}%)"
    else:
        roi_txt = f"+{opp.roi_pct:.1f}% (+{per_div:.3f}D/1D)"

    mx = x + 14
    draw.text((mx, line2_y), roi_txt, fill=PROFIT_GREEN, font=fonts["bold"])
    mx += _text_width(draw, roi_txt, fonts["bold"])

    safe_cap = (
        opp.max_safe_cap_div if opp.max_safe_cap_div > 0 else opp.deployable_cap_div
    )
    mid_txt = f"   •   Cap {safe_cap:.0f} Div/h   •   Persist {opp.persistence_hits}/{opp.persistence_window}   •   "
    draw.text((mx, line2_y + 1), mid_txt, fill=TEXT_PRIMARY, font=fonts["sub"])
    mx += _text_width(draw, mid_txt, fonts["sub"])

    win_col = (
        PROFIT_GREEN
        if opp.trend_winrate_pct >= 75
        else (WARN_AMBER if opp.trend_winrate_pct >= 55 else DANGER_RED)
    )
    win_txt = f"Win {opp.trend_winrate_pct:.0f}%"
    draw.text((mx, line2_y), win_txt, fill=win_col, font=fonts["bold"])
    mx += _text_width(draw, win_txt, fonts["bold"])

    # Right-aligned signal pills (only drawn if they fit cleanly without colliding)
    shown = [s for s in opp.signals if s != "Persist"][:2] or (
        ["Persist"] if "Persist" in opp.signals else []
    )
    if shown:
        total_pills_w = sum(
            _pill_width(draw, s.upper(), fonts["pill"]) + 5 for s in shown
        ) - 5
        pill_x = x + width - 14 - total_pills_w
        if pill_x >= mx + 12:
            for sig in shown:
                p_bg, p_fg = SIGNAL_COLORS.get(sig, ((45, 38, 28), TEXT_PRIMARY))
                pill_x += _draw_pill(
                    draw, pill_x, line2_y - 2, sig.upper(), p_bg, p_fg, fonts["pill"]
                )

    return card_h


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
) -> bytes:
    """Render an 820px-wide vertical stacked card board with zero path truncation."""
    width = 820
    pad = 18
    inner_w = width - 2 * pad
    header_h = 92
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
    }

    # Measure total canvas height cleanly before creating image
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

    height = pad + header_h + 8 + body_h + 12 + footer_h + pad

    img = Image.new("RGBA", (width, height), BG_OBSIDIAN + (255,))
    draw = ImageDraw.Draw(img)

    draw.rounded_rectangle(
        (4, 4, width - 5, height - 5),
        radius=8,
        fill=BG_OBSIDIAN,
        outline=GOLD_MID,
        width=2,
    )

    # Header band (92px)
    draw.rounded_rectangle(
        (pad, pad, width - pad, pad + header_h),
        radius=6,
        fill=HEADER_BG,
        outline=GOLD_BORDER,
        width=1,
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
    draw.text(
        (pad + 14, pad + 38),
        f"{source.upper()}   •   {budget_txt}",
        fill=TEXT_PRIMARY,
        font=fonts["sub"],
    )
    draw.text(
        (pad + 14, pad + 60),
        f"1 Div = {div_ex:g} Ex   •   1 Chaos = {chaos_ex:g} Ex",
        fill=GOLD_MID,
        font=fonts["sub"],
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
    y_cur = pad + header_h + 8
    for sec_idx, (sec_title, opps, empty_msg) in enumerate(sections):
        if sec_idx > 0:
            y_cur += 8

        draw.rounded_rectangle(
            (pad, y_cur, width - pad, y_cur + section_hdr_h),
            radius=4,
            fill=(26, 21, 16),
            outline=GOLD_BORDER,
            width=1,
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
            draw.rounded_rectangle(
                (pad, y_cur, width - pad, y_cur + empty_h),
                radius=6,
                fill=ROW_DARK,
                outline=CARD_OUTLINE,
                width=1,
            )
            draw.text((pad + 14, y_cur + 13), empty_msg, fill=TEXT_MUTED, font=fonts["sub"])
            y_cur += empty_h
        else:
            for c_idx, opp in enumerate(opps, start=1):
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
                )
                y_cur += ch + (card_gap if c_idx < len(opps) else 0)

    # Footer
    y_foot = y_cur + 12
    draw.rounded_rectangle(
        (pad, y_foot, width - pad, y_foot + footer_h),
        radius=6,
        fill=HEADER_BG,
        outline=GOLD_BORDER,
        width=1,
    )
    hot = highlights.get("hottest_liquidity", [])
    hot_txt = (
        ", ".join(f"{name} ({vol:.0f} Div/h)" for name, vol in hot)
        if hot
        else "Pending data"
    )
    dump = highlights.get("dumping_watch", [])
    dump_txt = (
        ", ".join(f"{name} ({chg:+.1f}%)" for name, chg in dump)
        if dump
        else "None >5% drop"
    )

    draw.text(
        (pad + 14, y_foot + 14),
        f"Hottest Liquidity: {_truncate(hot_txt, 82)}",
        fill=GOLD_MID,
        font=fonts["sub"],
    )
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
) -> bytes:
    """Render Board 1: vertical stacked card board for GGG Limit flips & VWAP cycles."""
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
    )


def render_scout_board_png(
    opportunities: list[Opportunity],
    highlights: dict[str, Any],
    league: str,
    budget_div: float | None = None,
    icon_manager: Any | None = None,
    hour_ts: int | None = None,
    max_rows: int = 6,
) -> bytes:
    """Render Board 2: poe2scout intra-hour VWAP cycles & Div/Ex Market Pulse chart."""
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
        title_text="POE2SCOUT  •  INTRA-HOUR PULSE & CYCLES",
        budget_div=budget_div,
        icon_manager=icon_manager,
        hour_ts=hour_ts,
        show_div_chart=True,
    )
