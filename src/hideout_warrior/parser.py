"""Pure-Python spatial parser for RapidOCR results from the PoE 2 Alt tooltip."""

from __future__ import annotations

import re
from statistics import median
from typing import Any, Sequence

from hideout_warrior.models import OrderBook, TradeTier

_RATIO_RE = re.compile(r"([<>])?\s*(\d+(?:\.\d+)?)\s*:\s*(\d+(?:\.\d+)?)")
_DIGITS_RE = re.compile(r"[^\d]")
_ICON_SYMBOLS_RE = re.compile(r"[★☆✦✧●•·◆◇■□▸►▶✕✖×|\[\](){}]")
_LEADING_STACK_RE = re.compile(r"^\s*\d[\d,.\s]*\s+")


def clean_currency_label(raw: str) -> str:
    """Strip favorite stars, icon glyphs, and leading stash stack counts from OCR labels."""
    text = _ICON_SYMBOLS_RE.sub(" ", raw or "")
    text = _LEADING_STACK_RE.sub("", text)
    return " ".join(text.split()).strip()


def _box_metrics(
    bbox: Sequence[Sequence[float]],
) -> tuple[float, float, float, float, float, float]:
    """Return (x1, y1, x2, y2, y_center, height) for a 4-point OCR bounding box."""
    xs = [float(p[0]) for p in bbox]
    ys = [float(p[1]) for p in bbox]
    x1, x2 = min(xs), max(xs)
    y1, y2 = min(ys), max(ys)
    return x1, y1, x2, y2, (y1 + y2) / 2.0, max(1.0, y2 - y1)


def _parse_tier_row(
    row_text: str, bbox: tuple[int, int, int, int] | None = None
) -> TradeTier | None:
    """Parse a single horizontal row like '1 : 108.80 20' or '< 1 : 109.80 5 330'."""
    match = _RATIO_RE.search(row_text)
    if not match:
        return None

    prefix, left_s, right_s = match.group(1), match.group(2), match.group(3)
    try:
        left_val = float(left_s)
        right_val = float(right_s)
    except ValueError:
        return None

    if left_val <= 0 or right_val <= 0:
        return None

    is_tail = prefix in ("<", ">")
    remainder = row_text[match.end() :].strip()
    digits = _DIGITS_RE.sub("", remainder)
    stock = int(digits) if digits else 0

    return TradeTier(
        left=left_val, right=right_val, stock=stock, is_tail=is_tail, bbox=bbox
    )


def _group_rows(
    items: list[tuple[float, float, float, float, float, float, str]],
    y_tolerance: float,
    scale: float = 1.0,
) -> list[tuple[str, tuple[int, int, int, int]]]:
    """Group (x1, y1, x2, y2, y_center, height, text) into horizontal rows with unscaled bboxes."""
    if not items:
        return []

    s = scale if scale > 0 else 1.0
    sorted_items = sorted(items, key=lambda it: it[4])
    rows: list[list[tuple[float, float, float, float, float, float, str]]] = []
    current_row = [sorted_items[0]]
    current_y = sorted_items[0][4]

    for item in sorted_items[1:]:
        if abs(item[4] - current_y) <= y_tolerance:
            current_row.append(item)
            current_y = sum(x[4] for x in current_row) / len(current_row)
        else:
            rows.append(current_row)
            current_row = [item]
            current_y = item[4]
    rows.append(current_row)

    result: list[tuple[str, tuple[int, int, int, int]]] = []
    for row in rows:
        row.sort(key=lambda it: it[0])
        text = " ".join(it[6].strip() for it in row if it[6].strip())
        if not text:
            continue
        x1 = int(round(min(it[0] for it in row) / s))
        y1 = int(round(min(it[1] for it in row) / s))
        x2 = int(round(max(it[2] for it in row) / s))
        y2 = int(round(max(it[3] for it in row) / s))
        result.append((text, (x1, y1, x2, y2)))
    return result


def parse_ocr_boxes(
    ocr_results: Sequence[tuple[Any, str, float]] | None,
    scale: float = 1.0,
) -> OrderBook:
    """Convert RapidOCR (bbox, text, confidence) detections into an OrderBook."""
    if not ocr_results:
        return OrderBook()

    boxes: list[tuple[float, float, float, float, float, float, str]] = []
    available_y: float | None = None
    competing_y: float | None = None

    for entry in ocr_results:
        if len(entry) < 2:
            continue
        bbox, text = entry[0], str(entry[1]).strip()
        if not text:
            continue
        x1, y1, x2, y2, y_center, height = _box_metrics(bbox)
        boxes.append((x1, y1, x2, y2, y_center, height, text))

        compact = re.sub(r"[^A-Z]", "", text.upper())
        if "AVAILABLE" in compact and available_y is None:
            available_y = y_center
        elif "COMPETING" in compact and competing_y is None:
            competing_y = y_center

    if not boxes:
        return OrderBook()

    med_height = median(b[5] for b in boxes)
    y_tol = max(6.0, 0.6 * med_height)

    avail_items: list[tuple[float, float, float, float, float, float, str]] = []
    comp_items: list[tuple[float, float, float, float, float, float, str]] = []

    for item in boxes:
        _, _, _, _, y_center, _, text = item
        compact = re.sub(r"[^A-Z]", "", text.upper())
        if "AVAILABLE" in compact or "COMPETING" in compact or compact in ("RATIO", "STOCK"):
            continue

        if competing_y is not None and y_center > competing_y + y_tol * 0.5:
            comp_items.append(item)
        elif available_y is not None and y_center > available_y + y_tol * 0.5:
            if competing_y is None or y_center < competing_y - y_tol * 0.5:
                avail_items.append(item)
        elif available_y is None and competing_y is None:
            # Fallback when headers were clipped out: treat all rows as available
            avail_items.append(item)

    avail_rows = _group_rows(avail_items, y_tol, scale=scale)
    comp_rows = _group_rows(comp_items, y_tol, scale=scale)

    available_tiers = [
        t
        for row_text, row_bbox in avail_rows
        if (t := _parse_tier_row(row_text, bbox=row_bbox)) is not None
    ]
    competing_tiers = [
        t
        for row_text, row_bbox in comp_rows
        if (t := _parse_tier_row(row_text, bbox=row_bbox)) is not None
    ]

    return OrderBook(
        available=available_tiers,
        competing=competing_tiers,
        raw_lines=[r[0] for r in avail_rows] + ["---"] + [r[0] for r in comp_rows],
    )
