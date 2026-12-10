"""Unit tests for spatial OCR parser."""

from hideout_warrior.parser import parse_ocr_boxes


def _box(x: float, y: float, w: float = 80.0, h: float = 20.0):
    return [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]


def test_parse_ocr_boxes_splits_sections_and_handles_spaces():
    detections = [
        (_box(100, 10), "AVAILABLE TRADES", 0.99),
        (_box(100, 35), "Ratio", 0.99),
        (_box(220, 35), "Stock", 0.99),
        (_box(100, 60), "1 : 108.80", 0.98),
        (_box(220, 60), "20", 0.99),
        (_box(100, 85), "< 1 : 109.80", 0.97),
        (_box(220, 85), "5 330", 0.98),
        (_box(100, 130), "COMPETING TRADES", 0.99),
        (_box(100, 155), "Ratio", 0.99),
        (_box(220, 155), "Stock", 0.99),
        (_box(100, 180), "1 : 108.50", 0.99),
        (_box(220, 180), "434", 0.99),
        (_box(100, 205), "> 1 : 106.70", 0.97),
        (_box(220, 205), "439 262", 0.98),
    ]

    book = parse_ocr_boxes(detections)
    assert len(book.available) == 2
    assert len(book.competing) == 2

    assert book.best_ask is not None
    assert book.best_ask.unit_price == 108.80
    assert book.best_ask.stock == 20
    assert book.available[1].is_tail is True
    assert book.available[1].stock == 5330

    assert book.best_bid is not None
    assert book.best_bid.unit_price == 108.50
    assert book.best_bid.stock == 434
    assert book.competing[1].is_tail is True
    assert book.competing[1].stock == 439262


def test_parse_ocr_boxes_handles_empty():
    book = parse_ocr_boxes([])
    assert book.available == []
    assert book.competing == []
    assert book.best_ask is None
    assert book.best_bid is None


def test_parse_ocr_boxes_normalizes_split_headers_and_scales_bboxes():
    detections = [
        (_box(100, 10, 160, 20), "AVAIL ABLE TRADES", 0.95),
        (_box(100, 60, 100, 20), "5.10 : 1", 0.98),
        (_box(220, 60, 60, 20), "2,091", 0.99),
        (_box(100, 130, 160, 20), "COM PETING TRADES", 0.92),
        (_box(100, 180, 100, 20), "6 : 1", 0.99),
        (_box(220, 180, 60, 20), "4,399", 0.99),
    ]

    book = parse_ocr_boxes(detections, scale=2.0)
    assert len(book.available) == 1
    assert len(book.competing) == 1
    assert book.available[0].left == 5.10
    assert book.available[0].stock == 2091
    assert book.available[0].bbox == (50, 30, 140, 40)
    assert book.competing[0].left == 6.0
    assert book.competing[0].stock == 4399
    assert book.competing[0].bbox == (50, 90, 140, 100)
