"""Pure-Python spatial parser for RapidOCR results from the PoE 2 Alt tooltip."""

from __future__ import annotations

import re
from statistics import median
from typing import Any, Sequence

from hideout_warrior.models import OrderBook, TradeTier

_RATIO_RE = re.compile(r"([<>])?\s*(\d+(?:\.\d+)?)\s*:\s*(\d+(?:\.\d+)?)")
_DIGITS_RE = re.compile(r"[^\d]")


def _box_metrics(bbox: Sequence[Sequence[float]]) -> tuple[float, float, float]:
    """Return (x_left, y_center, height) for a 4-point OCR bounding box."""
    xs = [float(p[0]) for p in bbox]
    ys = [float(p[1]) for p in bbox]
    return min(xs), (min(ys) + max(ys)) / 2.0, max(1.0, max(ys) - min(ys))


def _parse_tier_row(row_text: str) -> TradeTier | None:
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

    return TradeTier(left=left_val, right=right_val, stock=stock, is_tail=is_tail)


def _group_rows(
    items: list[tuple[float, float, float, str]], y_tolerance: float
) -> list[str]:
    """Group (x_left, y_center, height, text) tuples into horizontal row strings."""
    if not items:
        return []

    sorted_items = sorted(items, key=lambda it: it[1])
    rows: list[list[tuple[float, float, float, str]]] = []
    current_row: list[tuple[float, float, float, str]] = [sorted_items[0]]
    current_y = sorted_items[0][1]

    for item in sorted_items[1:]:
        if abs(item[1] - current_y) <= y_tolerance:
            current_row.append(item)
            current_y = sum(x[1] for x in current_row) / len(current_row)
        else:
            rows.append(current_row)
            current_row = [item]
            current_y = item[1]
    rows.append(current_row)

    result: list[str] = []
    for row in rows:
        row.sort(key=lambda it: it[0])
        result.append(" ".join(it[3].strip() for it in row if it[3].strip()))
    return result


def parse_ocr_boxes(ocr_results: Sequence[tuple[Any, str, float]] | None) -> OrderBook:
    """Convert RapidOCR (bbox, text, confidence) detections into an OrderBook."""
    if not ocr_results:
        return OrderBook()

    boxes: list[tuple[float, float, float, str]] = []
    available_y: float | None = None
    competing_y: float | None = None

    for entry in ocr_results:
        if len(entry) < 2:
            continue
        bbox, text = entry[0], str(entry[1]).strip()
        if not text:
            continue
        x_left, y_center, height = _box_metrics(bbox)
        boxes.append((x_left, y_center, height, text))

        upper = text.upper()
        if "AVAILABLE" in upper and available_y is None:
            available_y = y_center
        elif "COMPETING" in upper and competing_y is None:
            competing_y = y_center

    if not boxes:
        return OrderBook()

    med_height = median(b[2] for b in boxes)
    y_tol = max(6.0, 0.6 * med_height)

    avail_items: list[tuple[float, float, float, str]] = []
    comp_items: list[tuple[float, float, float, str]] = []

    for item in boxes:
        _, y_center, _, text = item
        upper = text.upper()
        if "AVAILABLE" in upper or "COMPETING" in upper or upper in ("RATIO", "STOCK"):
            continue

        if competing_y is not None and y_center > competing_y + y_tol * 0.5:
            comp_items.append(item)
        elif available_y is not None and y_center > available_y + y_tol * 0.5:
            if competing_y is None or y_center < competing_y - y_tol * 0.5:
                avail_items.append(item)
        elif available_y is None and competing_y is None:
            # Fallback when headers were clipped out: treat all rows as available
            avail_items.append(item)

    avail_rows = _group_rows(avail_items, y_tol)
    comp_rows = _group_rows(comp_items, y_tol)

    available_tiers = [t for row in avail_rows if (t := _parse_tier_row(row)) is not None]
    competing_tiers = [t for row in comp_rows if (t := _parse_tier_row(row)) is not None]

    return OrderBook(
        available=available_tiers,
        competing=competing_tiers,
        raw_lines=avail_rows + ["---"] + comp_rows,
    )
