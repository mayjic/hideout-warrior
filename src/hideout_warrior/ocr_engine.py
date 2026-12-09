"""RapidOCR wrapper with lightweight image upscaling for PoE 2 tooltips."""

from __future__ import annotations

from typing import Any

import cv2
import numpy as np

from hideout_warrior.models import OrderBook
from hideout_warrior.parser import parse_ocr_boxes


class OCREngine:
    """Lazy-initialized RapidOCR engine for parsing PoE 2 Currency Exchange tooltips."""

    def __init__(self) -> None:
        self._ocr: Any | None = None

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

    def scan_image(self, bgr_image: np.ndarray) -> OrderBook:
        """Run OCR on a cropped BGR tooltip image and parse into an OrderBook."""
        if bgr_image is None or bgr_image.size == 0:
            return OrderBook()

        engine = self._ensure_engine()
        upscaled = self.preprocess(bgr_image)
        result, _ = engine(upscaled)
        return parse_ocr_boxes(result)
