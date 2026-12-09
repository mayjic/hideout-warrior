"""Gilded setup, calibration, and control window for Hideout Warrior."""

from __future__ import annotations

from concurrent.futures import Future, ThreadPoolExecutor

import cv2
from PyQt6.QtCore import QTimer
from PyQt6.QtWidgets import (
    QComboBox,
    QDoubleSpinBox,
    QFileDialog,
    QFormLayout,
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
from hideout_warrior.ocr_engine import OCREngine
from hideout_warrior.ui.overlay import GildedOverlay
from hideout_warrior.ui.snipper import RegionSnipper
from hideout_warrior.ui.theme import PALETTE


class MainWindow(QMainWindow):
    """Setup-first dynamic configuration window and overlay controller."""

    def __init__(self) -> None:
        super().__init__()
        self.setWindowTitle(f"Hideout Warrior v{__version__}")
        self.setMinimumWidth(460)

        self.config: AppConfig = load_config()
        self.api_client = Poe2ScoutClient()
        self.ocr_engine = OCREngine()
        self.overlay = GildedOverlay()
        self.overlay.move(
            self.config.overlay_position.get("x", 40),
            self.config.overlay_position.get("y", 40),
        )
        self.overlay.setWindowOpacity(self.config.overlay_opacity)
        self.overlay.position_changed.connect(self._on_overlay_moved)

        self._snipper: RegionSnipper | None = None
        self._executor = ThreadPoolExecutor(max_workers=1)
        self._pending_future: Future | None = None
        self._running = False
        self._divine_rate = 100.0
        self._rate_source = "Fallback"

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
        subtitle = QLabel("PoE 2 Currency Exchange OCR Visualizer (No Gold Math)")
        subtitle.setObjectName("MutedLabel")
        root.addWidget(title)
        root.addWidget(subtitle)

        # 1. Calibration group
        cal_group = QGroupBox("1. Alt Tooltip Box Calibration")
        cal_layout = QHBoxLayout(cal_group)
        self.region_lbl = QLabel("Not calibrated")
        self.calibrate_btn = QPushButton("Calibrate Alt Box")
        self.calibrate_btn.clicked.connect(self._start_calibration)
        cal_layout.addWidget(self.region_lbl, 1)
        cal_layout.addWidget(self.calibrate_btn)
        root.addWidget(cal_group)

        # 2. Market & API group
        api_group = QGroupBox("2. External Rate (poe2scout — No API Key)")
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

        self.rate_lbl = QLabel("1 Div = -- Ex")
        api_form.addRow("Live Rate:", self.rate_lbl)

        self.manual_rate_input = QLineEdit()
        self.manual_rate_input.setPlaceholderText("Optional override (e.g. 110)")
        self.manual_rate_input.editingFinished.connect(self._save_from_ui)
        api_form.addRow("Manual Div Rate:", self.manual_rate_input)
        root.addWidget(api_group)

        # 3. Flip settings group
        flip_group = QGroupBox("3. Flip & Trigger Settings")
        flip_form = QFormLayout(flip_group)

        self.quote_combo = QComboBox()
        self.quote_combo.addItems(["Exalted Orb (exalt)", "Divine Orb (divine)"])
        self.quote_combo.currentIndexChanged.connect(self._save_from_ui)
        flip_form.addRow("I Have (Quote):", self.quote_combo)

        budget_row = QHBoxLayout()
        self.budget_spin = QDoubleSpinBox()
        self.budget_spin.setRange(0.1, 1_000_000.0)
        self.budget_spin.setDecimals(2)
        self.budget_spin.valueChanged.connect(self._save_from_ui)
        self.budget_cur_combo = QComboBox()
        self.budget_cur_combo.addItems(["exalt", "divine"])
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

        self.footer_lbl = QLabel("Ready. Calibrate your Alt tooltip box to begin.")
        self.footer_lbl.setObjectName("MutedLabel")
        root.addWidget(self.footer_lbl)

    def _sync_ui_from_config(self) -> None:
        if self.config.capture_region:
            r = self.config.capture_region
            self.region_lbl.setText(
                f"({r['left']}, {r['top']})  {r['width']}x{r['height']}"
            )
        else:
            self.region_lbl.setText("Not calibrated")

        self.league_combo.setCurrentText(self.config.league)
        self.manual_rate_input.setText(
            str(self.config.manual_divine_rate)
            if self.config.manual_divine_rate
            else ""
        )
        self.quote_combo.setCurrentIndex(
            1 if self.config.quote_currency == "divine" else 0
        )
        self.budget_spin.setValue(self.config.investment_budget)
        self.budget_cur_combo.setCurrentText(self.config.budget_currency)
        self.trigger_combo.setCurrentIndex(
            1 if self.config.trigger_mode == "always" else 0
        )

    def _save_from_ui(self) -> None:
        self.config.league = self.league_combo.currentText().strip() or "Standard"
        raw_manual = self.manual_rate_input.text().strip()
        try:
            val = float(raw_manual) if raw_manual else None
            self.config.manual_divine_rate = val if val and val > 0 else None
        except ValueError:
            self.config.manual_divine_rate = None

        self.config.quote_currency = (
            "divine" if self.quote_combo.currentIndex() == 1 else "exalt"
        )
        self.config.investment_budget = float(self.budget_spin.value())
        self.config.budget_currency = self.budget_cur_combo.currentText()
        self.config.trigger_mode = (
            "always" if self.trigger_combo.currentIndex() == 1 else "alt_hold"
        )
        save_config(self.config)
        self._update_rate_display()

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
        rate, src = self.api_client.get_divine_rate(
            league=self.config.league,
            manual_override=self.config.manual_divine_rate,
        )
        self._divine_rate = rate
        self._rate_source = src
        self.rate_lbl.setText(f"1 Div = {rate:.2f} Ex  [{src}]")

    def _start_calibration(self) -> None:
        self.hide()
        self._snipper = RegionSnipper()
        self._snipper.region_selected.connect(self._on_region_selected)
        self._snipper.cancelled.connect(self.show)
        self._snipper.show()

    def _on_region_selected(self, region: dict) -> None:
        self.config.capture_region = region
        save_config(self.config)
        self._sync_ui_from_config()
        self.footer_lbl.setText("Calibration saved to config.json.")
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
                    "Please click 'Calibrate Alt Box' and drag a box around the Alt tooltip first.",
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

        region = dict(self.config.capture_region)
        self._pending_future = self._executor.submit(self._scan_worker, region)
        self._pending_future.add_done_callback(
            lambda fut: QTimer.singleShot(0, lambda: self._apply_scan_result(fut))
        )

    def _scan_worker(self, region: dict[str, int]):
        img = capture_region(region)
        return self.ocr_engine.scan_image(img)

    def _apply_scan_result(self, fut: Future) -> None:
        try:
            book = fut.result()
        except Exception as exc:
            self.overlay.set_status("ERR", PALETTE["loss"])
            self.footer_lbl.setText(f"Scan error: {exc}")
            return

        analysis = analyze_order_book(
            book=book,
            quote_currency=self.config.quote_currency,
            divine_to_exalt=self._divine_rate,
            budget=self.config.investment_budget,
            budget_currency=self.config.budget_currency,
        )
        self.overlay.update_analysis(
            book,
            analysis,
            self.config.investment_budget,
            self.config.budget_currency,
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
        )
        self.overlay.show()
        self.overlay.update_analysis(
            book,
            analysis,
            self.config.investment_budget,
            self.config.budget_currency,
        )
        self.footer_lbl.setText(f"Tested image: {path}")

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._scan_timer.stop()
        self.overlay.close()
        self._executor.shutdown(wait=False)
        super().closeEvent(event)
