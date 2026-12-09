"""End-to-end OCR + parser + calculator test using the real PoE 2 tooltip fixture."""

from pathlib import Path

import cv2
import pytest

from hideout_warrior.calculator import analyze_order_book
from hideout_warrior.ocr_engine import OCREngine

FIXTURE_PATH = Path(__file__).resolve().parent / "fixtures" / "ratio_sample.png"


def test_real_poe2_tooltip_ocr():
    assert FIXTURE_PATH.exists(), f"Missing fixture: {FIXTURE_PATH}"
    img = cv2.imread(str(FIXTURE_PATH))
    assert img is not None

    h, w, _ = img.shape
    # Crop the Alt tooltip box (x: 37%..64%, y: 17.5%..94.5%)
    crop = img[int(h * 0.175) : int(h * 0.945), int(w * 0.37) : int(w * 0.64)]

    engine = OCREngine()
    book = engine.scan_image(crop)

    assert book.best_ask is not None, f"Failed to parse Available tiers: {book.raw_lines}"
    assert book.best_bid is not None, f"Failed to parse Competing tiers: {book.raw_lines}"

    assert book.best_ask.unit_price == pytest.approx(108.80, abs=0.05)
    assert book.best_ask.stock == 20
    assert book.best_bid.unit_price == pytest.approx(108.50, abs=0.05)
    assert book.best_bid.stock == 434

    analysis = analyze_order_book(
        book=book,
        quote_currency="exalt",
        divine_to_exalt=108.80,
        budget=108.50,
        budget_currency="exalt",
    )
    assert analysis is not None
    assert analysis.spread_quote == pytest.approx(0.30, abs=0.05)
    assert analysis.roi_pct > 0


def test_real_poe2_want_and_have_labels():
    assert FIXTURE_PATH.exists(), f"Missing fixture: {FIXTURE_PATH}"
    img = cv2.imread(str(FIXTURE_PATH))
    assert img is not None

    h, w, _ = img.shape
    want_crop = img[int(h * 0.18) : int(h * 0.29), int(w * 0.03) : int(w * 0.33)]
    have_crop = img[int(h * 0.18) : int(h * 0.29), int(w * 0.68) : int(w * 0.96)]

    engine = OCREngine()
    want_text = engine.scan_label(want_crop)
    have_text = engine.scan_label(have_crop)

    assert "divine" in want_text.lower(), f"Unexpected I WANT OCR: {want_text!r}"
    assert "exalted" in have_text.lower(), f"Unexpected I HAVE OCR: {have_text!r}"
