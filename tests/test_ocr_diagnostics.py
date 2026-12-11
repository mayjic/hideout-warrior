"""Tests for OCREngine structured scan diagnostics."""

from pathlib import Path

import cv2
import numpy as np

from hideout_warrior.ocr_engine import OCREngine, clean_currency_label

FIXTURE_PATH = Path(__file__).resolve().parent / "fixtures" / "ratio_sample.png"


def test_scan_image_and_label_diagnostics_on_fixture() -> None:
    img = cv2.imread(str(FIXTURE_PATH))
    assert img is not None

    h, w, _ = img.shape
    tooltip_crop = img[int(h * 0.175) : int(h * 0.945), int(w * 0.37) : int(w * 0.64)]
    want_crop = img[int(h * 0.18) : int(h * 0.29), int(w * 0.03) : int(w * 0.33)]

    engine = OCREngine()
    assert engine.is_loaded is False

    book_diag = engine.scan_image_debug(tooltip_crop)
    assert engine.is_loaded is True
    assert book_diag.error is None
    assert book_diag.image_width == tooltip_crop.shape[1]
    assert book_diag.image_height == tooltip_crop.shape[0]
    assert book_diag.elapsed_ms > 0
    assert len(book_diag.raw_boxes) > 0
    assert all(b.text for b in book_diag.raw_boxes)
    assert all(0.0 <= b.confidence <= 1.0 for b in book_diag.raw_boxes)
    assert book_diag.book.best_ask is not None
    assert book_diag.book.best_bid is not None

    label_diag = engine.scan_label_debug(want_crop)
    assert label_diag.error is None
    assert label_diag.image_width == want_crop.shape[1]
    assert label_diag.image_height == want_crop.shape[0]
    assert len(label_diag.raw_boxes) > 0
    assert "divine" in label_diag.text.lower()


def test_scan_diagnostics_handle_empty_images() -> None:
    engine = OCREngine()
    empty = np.zeros((0, 0, 3), dtype=np.uint8)

    book_diag = engine.scan_image_debug(empty)
    assert book_diag.error is None
    assert book_diag.raw_boxes == []
    assert book_diag.image_width == 0
    assert book_diag.image_height == 0
    assert book_diag.book.available == []

    label_diag = engine.scan_label_debug(empty)
    assert label_diag.error is None
    assert label_diag.raw_boxes == []
    assert label_diag.text == ""


def test_clean_currency_label_strips_stars_and_stack_counts() -> None:
    assert clean_currency_label("Divine Orb ★") == "Divine Orb"
    assert clean_currency_label("158 Chaos Orb") == "Chaos Orb"
    assert clean_currency_label("1,250 Exalted Orb ☆") == "Exalted Orb"
    assert clean_currency_label("  Astrid's   Creativity  ") == "Astrid's Creativity"
