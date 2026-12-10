"""Gilded setup, 3-box calibration, and control window for Hideout Warrior."""

from __future__ import annotations

from concurrent.futures import Future, ThreadPoolExecutor
import time

import cv2
import requests
from PyQt6.QtCore import QTimer
from PyQt6.QtWidgets import (
    QComboBox,
    QDoubleSpinBox,
    QFileDialog,
    QFormLayout,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMessageBox,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from hideout_warrior import __version__
from hideout_warrior.api import Poe2ScoutClient
from hideout_warrior.calculator import analyze_order_book
from hideout_warrior.capture import capture_region, is_alt_pressed
from hideout_warrior.config import AppConfig, load_config, save_config
from hideout_warrior.market.hybrid_provider import HybridProvider
from hideout_warrior.market.models import BotConfig
from hideout_warrior.market.scanner import MarketScanner
from hideout_warrior.ocr_engine import OCREngine
from hideout_warrior.ui.overlay import GildedOverlay
from hideout_warrior.ui.snipper import RegionSnipper
from hideout_warrior.ui.theme import PALETTE


class MainWindow(QMainWindow):
    """Setup-first dynamic configuration window and overlay controller."""

    def __init__(self) -> None:
        super().__init__()
        self.setWindowTitle(f"Hideout Warrior v{__version__}")
        self.setMinimumWidth(490)

        self.config: AppConfig = load_config()
        self.api_client = Poe2ScoutClient()
        self.market_provider = HybridProvider()
        self.market_scanner = MarketScanner()
        self.ocr_engine = OCREngine()
        self._trend_cache: dict[str, tuple[float, dict | None]] = {}
        self._snap_cache: tuple[float, str, object] | None = None
        self.overlay = GildedOverlay()
        self.overlay.move(
            self.config.overlay_position.get("x", 40),
            self.config.overlay_position.get("y", 40),
        )
        self.overlay.setWindowOpacity(self.config.overlay_opacity)
        self.overlay.position_changed.connect(self._on_overlay_moved)

        self._snipper: RegionSnipper | None = None
        self._calibration_queue: list[str] = []
        self._executor = ThreadPoolExecutor(max_workers=1)
        self._pending_future: Future | None = None
        self._running = False
        self._divine_rate = 100.0
        self._chaos_rate = 4.0

        self._scan_timer = QTimer(self)
        self._scan_timer.timeout.connect(self._on_poll_tick)

        self._build_ui()
        self._sync_ui_from_config()
        self._refresh_api_rate(force=False)

    def _build_ui(self) -> None:
        central = QWidget()
        central.setObjectName("MainSurface")
        self.setCentralWidget(central)

        root = QVBoxLayout(central)
        root.setContentsMargins(16, 14, 16, 14)
        root.setSpacing(12)

        title = QLabel("HIDEOUT WARRIOR")
        title.setObjectName("TitleLabel")
        subtitle = QLabel("Path of Exile 2 Currency Exchange Profit Overlay")
        subtitle.setObjectName("MutedLabel")
        root.addWidget(title)
        root.addWidget(subtitle)

        # 1. Calibration group (3-box support)
        cal_group = QGroupBox("1. Screen Calibration")
        cal_grid = QGridLayout(cal_group)
        cal_grid.setSpacing(6)

        self.alt_region_lbl = QLabel("Not calibrated")
        self.want_region_lbl = QLabel("Optional (auto-labels pair)")
        self.have_region_lbl = QLabel("Optional (auto-detects quote)")

        alt_btn = QPushButton("Calibrate Alt Box")
        alt_btn.clicked.connect(lambda: self._start_calibration_sequence(["capture_region"]))
        want_btn = QPushButton("Calibrate I WANT")
        want_btn.clicked.connect(lambda: self._start_calibration_sequence(["want_region"]))
        have_btn = QPushButton("Calibrate I HAVE")
        have_btn.clicked.connect(lambda: self._start_calibration_sequence(["have_region"]))

        guided_btn = QPushButton("Guided Setup (Market Ratio -> I WANT -> I HAVE)")
        guided_btn.setObjectName("PrimaryButton")
        guided_btn.clicked.connect(
            lambda: self._start_calibration_sequence(
                ["capture_region", "want_region", "have_region"]
            )
        )

        cal_grid.addWidget(QLabel("Alt Tooltip:"), 0, 0)
        cal_grid.addWidget(self.alt_region_lbl, 0, 1)
        cal_grid.addWidget(alt_btn, 0, 2)

        cal_grid.addWidget(QLabel("I WANT Box:"), 1, 0)
        cal_grid.addWidget(self.want_region_lbl, 1, 1)
        cal_grid.addWidget(want_btn, 1, 2)

        cal_grid.addWidget(QLabel("I HAVE Box:"), 2, 0)
        cal_grid.addWidget(self.have_region_lbl, 2, 1)
        cal_grid.addWidget(have_btn, 2, 2)

        cal_grid.addWidget(guided_btn, 3, 0, 1, 3)
        root.addWidget(cal_group)

        # 2. Market & API group
        api_group = QGroupBox("2. Market Reference Rates (poe2scout)")
        api_form = QFormLayout(api_group)

        league_row = QHBoxLayout()
        self.league_combo = QComboBox()
        self.league_combo.setEditable(True)
        self.league_combo.addItem(self.config.league)
        self.refresh_api_btn = QPushButton("Refresh API")
        self.refresh_api_btn.clicked.connect(lambda: self._refresh_api_rate(force=True))
        league_row.addWidget(self.league_combo, 1)
        league_row.addWidget(self.refresh_api_btn)
        api_form.addRow("League:", league_row)

        self.rate_lbl = QLabel("1 Div = -- Ex  |  1 Chaos = -- Ex")
        api_form.addRow("Live Rates:", self.rate_lbl)

        overrides_row = QHBoxLayout()
        self.manual_rate_input = QLineEdit()
        self.manual_rate_input.setPlaceholderText("Div override (e.g. 110)")
        self.manual_rate_input.editingFinished.connect(self._save_from_ui)
        self.manual_chaos_input = QLineEdit()
        self.manual_chaos_input.setPlaceholderText("Chaos override (e.g. 4)")
        self.manual_chaos_input.editingFinished.connect(self._save_from_ui)
        overrides_row.addWidget(self.manual_rate_input)
        overrides_row.addWidget(self.manual_chaos_input)
        api_form.addRow("Manual Overrides:", overrides_row)

        self.trend_server_input = QLineEdit()
        self.trend_server_input.setPlaceholderText("Optional Bot Web GUI URL (e.g. http://100.x.y.z:8080)")
        self.trend_server_input.editingFinished.connect(self._save_from_ui)
        api_form.addRow("Trend Server URL:", self.trend_server_input)
        root.addWidget(api_group)

        # 3. Flip settings group
        flip_group = QGroupBox("3. Flip & Trigger Settings")
        flip_form = QFormLayout(flip_group)

        self.quote_combo = QComboBox()
        self.quote_combo.addItems(
            ["Exalted Orb (exalt)", "Divine Orb (divine)", "Chaos Orb (chaos)"]
        )
        self.quote_combo.currentIndexChanged.connect(self._save_from_ui)
        flip_form.addRow("Fallback Quote:", self.quote_combo)

        budget_row = QHBoxLayout()
        self.budget_spin = QDoubleSpinBox()
        self.budget_spin.setRange(0.1, 1_000_000.0)
        self.budget_spin.setDecimals(2)
        self.budget_spin.valueChanged.connect(self._save_from_ui)
        self.budget_cur_combo = QComboBox()
        self.budget_cur_combo.addItems(["exalt", "divine", "chaos"])
        self.budget_cur_combo.currentIndexChanged.connect(self._save_from_ui)
        budget_row.addWidget(self.budget_spin, 1)
        budget_row.addWidget(self.budget_cur_combo)
        flip_form.addRow("Budget:", budget_row)

        self.trigger_combo = QComboBox()
        self.trigger_combo.addItems(["Hold Alt (alt_hold)", "Continuous (always)"])
        self.trigger_combo.currentIndexChanged.connect(self._save_from_ui)
        flip_form.addRow("Scan Trigger:", self.trigger_combo)
        root.addWidget(flip_group)

        # Action buttons
        actions = QHBoxLayout()
        self.toggle_btn = QPushButton("Start Overlay")
        self.toggle_btn.setObjectName("PrimaryButton")
        self.toggle_btn.clicked.connect(self._toggle_overlay)

        self.test_img_btn = QPushButton("Test on Image...")
        self.test_img_btn.clicked.connect(self._test_on_image)

        actions.addWidget(self.toggle_btn, 1)
        actions.addWidget(self.test_img_btn)
        root.addLayout(actions)

        self.footer_lbl = QLabel("Ready. Run Guided Setup while hovering Market Ratio with Alt held.")
        self.footer_lbl.setObjectName("MutedLabel")
        root.addWidget(self.footer_lbl)

    @staticmethod
    def _fmt_region(region: dict[str, int] | None, fallback: str) -> str:
        if not region:
            return fallback
        return f"({region['left']}, {region['top']}) {region['width']}x{region['height']}"

    def _sync_ui_from_config(self) -> None:
        self.alt_region_lbl.setText(self._fmt_region(self.config.capture_region, "Not calibrated"))
        self.want_region_lbl.setText(self._fmt_region(self.config.want_region, "Optional (pair label)"))
        self.have_region_lbl.setText(self._fmt_region(self.config.have_region, "Optional (auto-quote)"))

        self.league_combo.setCurrentText(self.config.league)
        self.manual_rate_input.setText(
            str(self.config.manual_divine_rate) if self.config.manual_divine_rate else ""
        )
        self.manual_chaos_input.setText(
            str(self.config.manual_chaos_rate) if self.config.manual_chaos_rate else ""
        )
        self.trend_server_input.setText(self.config.trend_server_url or "")
        quote_idx = {"exalt": 0, "divine": 1, "chaos": 2}.get(self.config.quote_currency, 0)
        self.quote_combo.setCurrentIndex(quote_idx)
        self.budget_spin.setValue(self.config.investment_budget)
        self.budget_cur_combo.setCurrentText(self.config.budget_currency)
        self.trigger_combo.setCurrentIndex(1 if self.config.trigger_mode == "always" else 0)

    def _save_from_ui(self) -> None:
        self.config.league = self.league_combo.currentText().strip() or "Standard"
        self.config.manual_divine_rate = self._parse_opt_float(self.manual_rate_input.text())
        self.config.manual_chaos_rate = self._parse_opt_float(self.manual_chaos_input.text())
        self.config.trend_server_url = self.trend_server_input.text().strip() or None

        idx = self.quote_combo.currentIndex()
        self.config.quote_currency = {0: "exalt", 1: "divine", 2: "chaos"}.get(idx, "exalt")
        self.config.investment_budget = float(self.budget_spin.value())
        self.config.budget_currency = self.budget_cur_combo.currentText()
        self.config.trigger_mode = "always" if self.trigger_combo.currentIndex() == 1 else "alt_hold"
        save_config(self.config)
        self._update_rate_display()

    @staticmethod
    def _parse_opt_float(text: str) -> float | None:
        raw = text.strip()
        if not raw:
            return None
        try:
            val = float(raw)
            return val if val > 0 else None
        except ValueError:
            return None

    def _refresh_api_rate(self, force: bool) -> None:
        leagues = self.api_client.fetch_leagues(force_refresh=force)
        if leagues:
            current = self.league_combo.currentText()
            self.league_combo.blockSignals(True)
            self.league_combo.clear()
            for lr in leagues:
                self.league_combo.addItem(lr.name)
            idx = self.league_combo.findText(current)
            if idx >= 0:
                self.league_combo.setCurrentIndex(idx)
            self.league_combo.blockSignals(False)

        self._update_rate_display()

    def _update_rate_display(self) -> None:
        div_rate, div_src = self.api_client.get_divine_rate(
            league=self.config.league,
            manual_override=self.config.manual_divine_rate,
        )
        chaos_rate, _ = self.api_client.get_chaos_rate(
            league=self.config.league,
            manual_override=self.config.manual_chaos_rate,
        )
        self._divine_rate = div_rate
        self._chaos_rate = chaos_rate
        self.rate_lbl.setText(
            f"1 Div = {div_rate:.2f} Ex  |  1 Chaos = {chaos_rate:.2f} Ex  [{div_src}]"
        )

    def _start_calibration_sequence(self, targets: list[str]) -> None:
        self._calibration_queue = list(targets)
        self.hide()
        QTimer.singleShot(150, self._launch_next_snipper)

    def _launch_next_snipper(self) -> None:
        if not self._calibration_queue:
            self._sync_ui_from_config()
            self.footer_lbl.setText("Calibration saved to config.json.")
            self.show()
            return

        target = self._calibration_queue[0]
        prompts = {
            "capture_region": "STEP 1 — Drag a box around the ALT Market Ratio tooltip (ESC to cancel)",
            "want_region": "STEP 2 — Drag a box around the I WANT currency name (ESC to skip)",
            "have_region": "STEP 3 — Drag a box around the I HAVE currency name (ESC to skip)",
        }
        self._snipper = RegionSnipper(prompt_text=prompts[target])
        self._snipper.region_selected.connect(
            lambda reg, key=target: self._on_region_selected(key, reg)
        )
        self._snipper.cancelled.connect(self._on_calibration_cancelled)
        self._snipper.show()

    def _on_region_selected(self, key: str, region: dict) -> None:
        setattr(self.config, key, region)
        save_config(self.config)
        if self._calibration_queue:
            self._calibration_queue.pop(0)
        QTimer.singleShot(120, self._launch_next_snipper)

    def _on_calibration_cancelled(self) -> None:
        self._calibration_queue.clear()
        self._sync_ui_from_config()
        self.show()

    def _on_overlay_moved(self, x: int, y: int) -> None:
        self.config.overlay_position = {"x": x, "y": y}
        save_config(self.config)

    def _toggle_overlay(self) -> None:
        if not self._running:
            if not self.config.capture_region:
                QMessageBox.warning(
                    self,
                    "Calibration Required",
                    "Please calibrate at least the Alt Tooltip Box first.",
                )
                return
            self._save_from_ui()
            self._running = True
            self.toggle_btn.setText("Stop Overlay")
            self.overlay.show()
            self._scan_timer.start(self.config.scan_interval_ms)
            self.footer_lbl.setText("Overlay active. Hover Market Ratio & hold Alt.")
        else:
            self._running = False
            self._scan_timer.stop()
            self.overlay.hide()
            self.toggle_btn.setText("Start Overlay")
            self.footer_lbl.setText("Overlay stopped.")

    def _on_poll_tick(self) -> None:
        if not self._running or not self.config.capture_region:
            return

        if self.config.trigger_mode == "alt_hold" and not is_alt_pressed():
            self.overlay.set_status("HOLD ALT", PALETTE["warn"])
            return

        if self._pending_future is not None and not self._pending_future.done():
            return

        alt_reg = dict(self.config.capture_region)
        want_reg = dict(self.config.want_region) if self.config.want_region else None
        have_reg = dict(self.config.have_region) if self.config.have_region else None
        self._pending_future = self._executor.submit(
            self._scan_worker, alt_reg, want_reg, have_reg
        )
        self._pending_future.add_done_callback(
            lambda fut: QTimer.singleShot(0, lambda: self._apply_scan_result(fut))
        )

    def _lookup_item_trend(self, want_name: str) -> dict | None:
        key = want_name.strip().lower()
        if not key:
            return None
        now = time.monotonic()
        cached = self._trend_cache.get(key)
        if cached and (now - cached[0]) < 300.0:
            return cached[1]

        info: dict | None = None
        server_url = (self.config.trend_server_url or "").strip().rstrip("/")
        if server_url:
            try:
                resp = requests.get(
                    f"{server_url}/api/item",
                    params={"item": want_name.strip()},
                    timeout=2.5,
                )
                if resp.status_code == 200:
                    data = resp.json()
                    if isinstance(data, dict):
                        info = data
            except Exception:
                info = None

        if info is None:
            try:
                snap = None
                if (
                    self._snap_cache
                    and self._snap_cache[1] == self.config.league
                    and (now - self._snap_cache[0]) < 300.0
                ):
                    snap = self._snap_cache[2]
                else:
                    snap = self.market_provider.get_snapshot("hybrid", self.config.league)
                    self._snap_cache = (now, self.config.league, snap)
                if snap is not None:
                    info = self.market_scanner.inspect_item(
                        snap, [], want_name.strip(), BotConfig(league=self.config.league)
                    )
            except Exception:
                info = None

        self._trend_cache[key] = (now, info)
        return info

    def _scan_worker(
        self,
        alt_reg: dict[str, int],
        want_reg: dict[str, int] | None,
        have_reg: dict[str, int] | None,
    ):
        alt_img = capture_region(alt_reg)
        book = self.ocr_engine.scan_image(alt_img)
        want_name = (
            self.ocr_engine.scan_label(capture_region(want_reg)) if want_reg else ""
        )
        have_name = (
            self.ocr_engine.scan_label(capture_region(have_reg)) if have_reg else ""
        )
        trend_info = self._lookup_item_trend(want_name) if want_name else None
        return book, want_name, have_name, trend_info

    def _apply_scan_result(self, fut: Future) -> None:
        try:
            book, want_name, have_name, trend_info = fut.result()
        except Exception as exc:
            self.overlay.set_status("ERR", PALETTE["loss"])
            self.footer_lbl.setText(f"Scan error: {exc}")
            return

        quote_cur = self.config.quote_currency
        quote_val_exalt: float | None = None
        display_have = have_name

        if have_name:
            quote_val_exalt, div_rate, display_have = (
                self.api_client.resolve_currency_exalt_value(
                    currency_name=have_name,
                    league=self.config.league,
                    manual_divine_rate=self.config.manual_divine_rate,
                    manual_chaos_rate=self.config.manual_chaos_rate,
                )
            )
            self._divine_rate = div_rate
            quote_cur = display_have.lower()

        analysis = analyze_order_book(
            book=book,
            quote_currency=quote_cur,
            divine_to_exalt=self._divine_rate,
            budget=self.config.investment_budget,
            budget_currency=self.config.budget_currency,
            quote_value_exalt=quote_val_exalt,
            chaos_to_exalt=self._chaos_rate,
            want_name=want_name,
            have_name=display_have,
        )
        self.overlay.update_analysis(
            book,
            analysis,
            self.config.investment_budget,
            self.config.budget_currency,
            trend_info=trend_info,
        )

    def _test_on_image(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self,
            "Select Currency Exchange Tooltip Image",
            "",
            "Images (*.png *.jpg *.jpeg *.bmp)",
        )
        if not path:
            return
        img = cv2.imread(path)
        if img is None:
            QMessageBox.warning(self, "Error", "Failed to load selected image.")
            return
        self._save_from_ui()
        book = self.ocr_engine.scan_image(img)
        analysis = analyze_order_book(
            book=book,
            quote_currency=self.config.quote_currency,
            divine_to_exalt=self._divine_rate,
            budget=self.config.investment_budget,
            budget_currency=self.config.budget_currency,
            chaos_to_exalt=self._chaos_rate,
        )
        self.overlay.show()
        self.overlay.update_analysis(
            book,
            analysis,
            self.config.investment_budget,
            self.config.budget_currency,
            trend_info=trend_info,
        )
        self.footer_lbl.setText(f"Tested image: {path}")

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._scan_timer.stop()
        self.overlay.close()
        self._executor.shutdown(wait=False)
        super().closeEvent(event)
