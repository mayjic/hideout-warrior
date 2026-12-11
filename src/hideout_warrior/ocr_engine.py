"""RapidOCR wrapper with lightweight image upscaling and scan diagnostics."""

from __future__ import annotations

from dataclasses import dataclass, field
import time
from typing import Any, Sequence

import cv2
import numpy as np

from hideout_warrior.models import OrderBook
from hideout_warrior.parser import clean_currency_label, parse_ocr_boxes


@dataclass(frozen=True)
class OCRBox:
    """Single recognized text fragment and confidence score from RapidOCR."""

    text: str
    confidence: float = 0.0


@dataclass
class OCRScanDiagnostics:
    """Detailed result from an OrderBook OCR pass."""

    book: OrderBook = field(default_factory=OrderBook)
    raw_boxes: list[OCRBox] = field(default_factory=list)
    image_width: int = 0
    image_height: int = 0
    elapsed_ms: float = 0.0
    error: str | None = None


@dataclass
class LabelScanDiagnostics:
    """Detailed result from an I WANT / I HAVE label OCR pass."""

    text: str = ""
    raw_boxes: list[OCRBox] = field(default_factory=list)
    image_width: int = 0
    image_height: int = 0
    elapsed_ms: float = 0.0
    error: str | None = None


def _extract_boxes(result: Sequence[Any] | None) -> list[OCRBox]:
    """Safely extract OCRBox entries from RapidOCR output tuples."""
    if not result:
        return []
    boxes: list[OCRBox] = []
    for entry in result:
        if not isinstance(entry, (list, tuple)) or len(entry) < 2:
            continue
        text = str(entry[1]).strip()
        if not text:
            continue
        conf = 0.0
        if len(entry) >= 3:
            try:
                conf = float(entry[2])
            except (TypeError, ValueError):
                conf = 0.0
        boxes.append(OCRBox(text=text, confidence=conf))
    return boxes


class OCREngine:
    """Lazy-initialized RapidOCR engine for parsing PoE 2 Currency Exchange tooltips."""

    def __init__(self) -> None:
        self._ocr: Any | None = None

    @property
    def is_loaded(self) -> bool:
        """Return True once the underlying RapidOCR runtime is initialized."""
        return self._ocr is not None

    def _ensure_engine(self) -> Any:
        if self._ocr is None:
            from rapidocr_onnxruntime import RapidOCR

            self._ocr = RapidOCR()
        return self._ocr

    @staticmethod
    def preprocess(bgr_image: np.ndarray) -> np.ndarray:
        """Upscale 2x with bicubic interpolation while preserving natural UI contrast."""
        if bgr_image is None or bgr_image.size == 0:
            return bgr_image
        return cv2.resize(
            bgr_image, None, fx=2.0, fy=2.0, interpolation=cv2.INTER_CUBIC
        )

    def scan_image_debug(self, bgr_image: np.ndarray) -> OCRScanDiagnostics:
        """Run OCR on a cropped BGR tooltip image and return full diagnostics."""
        if bgr_image is None or bgr_image.size == 0:
            return OCRScanDiagnostics()

        h, w = bgr_image.shape[:2]
        t0 = time.perf_counter()
        try:
            engine = self._ensure_engine()
            upscaled = self.preprocess(bgr_image)
            result, _ = engine(upscaled)
            boxes = _extract_boxes(result)
            book = parse_ocr_boxes(result, scale=2.0)
            elapsed_ms = (time.perf_counter() - t0) * 1000.0
            return OCRScanDiagnostics(
                book=book,
                raw_boxes=boxes,
                image_width=int(w),
                image_height=int(h),
                elapsed_ms=elapsed_ms,
                error=None,
            )
        except Exception as exc:
            elapsed_ms = (time.perf_counter() - t0) * 1000.0
            return OCRScanDiagnostics(
                book=OrderBook(),
                raw_boxes=[],
                image_width=int(w),
                image_height=int(h),
                elapsed_ms=elapsed_ms,
                error=f"{type(exc).__name__}: {exc}",
            )

    def scan_label_debug(self, bgr_image: np.ndarray) -> LabelScanDiagnostics:
        """Run OCR on a cropped I WANT / I HAVE label box and return full diagnostics."""
        if bgr_image is None or bgr_image.size == 0:
            return LabelScanDiagnostics()

        h, w = bgr_image.shape[:2]
        t0 = time.perf_counter()
        try:
            engine = self._ensure_engine()
            upscaled = self.preprocess(bgr_image)
            result, _ = engine(upscaled)
            if not result:
                elapsed_ms = (time.perf_counter() - t0) * 1000.0
                return LabelScanDiagnostics(
                    text="",
                    raw_boxes=[],
                    image_width=int(w),
                    image_height=int(h),
                    elapsed_ms=elapsed_ms,
                    error=None,
                )

            def _x_center(entry: Any) -> float:
                bbox = entry[0]
                xs = [float(p[0]) for p in bbox]
                return (min(xs) + max(xs)) / 2.0

            ordered = sorted(result, key=_x_center)
            boxes = _extract_boxes(ordered)
            joined = clean_currency_label(" ".join(b.text for b in boxes))
            elapsed_ms = (time.perf_counter() - t0) * 1000.0
            return LabelScanDiagnostics(
                text=joined,
                raw_boxes=boxes,
                image_width=int(w),
                image_height=int(h),
                elapsed_ms=elapsed_ms,
                error=None,
            )
        except Exception as exc:
            elapsed_ms = (time.perf_counter() - t0) * 1000.0
            return LabelScanDiagnostics(
                text="",
                raw_boxes=[],
                image_width=int(w),
                image_height=int(h),
                elapsed_ms=elapsed_ms,
                error=f"{type(exc).__name__}: {exc}",
            )

    def scan_image(self, bgr_image: np.ndarray) -> OrderBook:
        """Run OCR on a cropped BGR tooltip image and parse into an OrderBook."""
        return self.scan_image_debug(bgr_image).book

    def scan_label(self, bgr_image: np.ndarray) -> str:
        """Run OCR on a cropped I WANT / I HAVE label box and return joined text."""
        return self.scan_label_debug(bgr_image).text
