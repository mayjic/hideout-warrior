"""Gilded tabbed setup, armed 3-box calibration, live debug log, and HUD controller."""

from __future__ import annotations

from concurrent.futures import Future, ThreadPoolExecutor
from dataclasses import dataclass
from datetime import datetime
import sys
import threading
import time

import cv2
import numpy as np
import requests
from PyQt6.QtCore import Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QAction, QImage, QPixmap
from PyQt6.QtWidgets import (
    QApplication,
    QCheckBox,
    QComboBox,
    QDoubleSpinBox,
    QFileDialog,
    QFormLayout,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMenu,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QSpinBox,
    QSystemTrayIcon,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from hideout_warrior import __version__
from hideout_warrior.api import Poe2ScoutClient
from hideout_warrior.calculator import analyze_order_book
from hideout_warrior.capture import (
    VK_F9,
    VK_F10,
    capture_region,
    capture_virtual_screen,
    is_alt_pressed,
    is_vk_pressed,
)
from hideout_warrior.config import AppConfig, load_config, save_config
from hideout_warrior.live_push import push_live_scan
from hideout_warrior.market.hybrid_provider import HybridProvider
from hideout_warrior.market.models import BotConfig
from hideout_warrior.market.scanner import MarketScanner
from hideout_warrior.models import TradePlan
from hideout_warrior.ocr_engine import (
    LabelScanDiagnostics,
    OCREngine,
    OCRScanDiagnostics,
)
from hideout_warrior.strategy import STRATEGIES, STRATEGY_LABELS, build_trade_plan
from hideout_warrior.ui.annotated_overlay import AnnotatedTooltipOverlay
from hideout_warrior.ui.region_overlay import RegionOverlay
from hideout_warrior.ui.overlay import GildedOverlay
from hideout_warrior.ui.snipper import CalibrationArmBanner, RegionSnipper
from hideout_warrior.ui.theme import PALETTE


@dataclass
class ScanCycleResult:
    """Thread-safe container passed from background OCR worker to the GUI thread."""

    source: str
    alt_diag: OCRScanDiagnostics | None = None
    want_diag: LabelScanDiagnostics | None = None
    have_diag: LabelScanDiagnostics | None = None
    alt_crop: np.ndarray | None = None
    want_crop: np.ndarray | None = None
    have_crop: np.ndarray | None = None
    alt_region: dict[str, int] | None = None
    want_region: dict[str, int] | None = None
    have_region: dict[str, int] | None = None
    trend_info: dict | None = None
    alt_held: bool = False
    show_on_hud: bool = True
    push_status: str | None = None


def _crop_from_virtual(
    bgr: np.ndarray,
    bounds: dict[str, int],
    region: dict[str, int] | None,
) -> np.ndarray | None:
    """Slice a physical screen region from a full virtual desktop capture."""
    if region is None or bgr is None or bgr.size == 0:
        return None
    x0 = max(0, int(region["left"]) - int(bounds["left"]))
    y0 = max(0, int(region["top"]) - int(bounds["top"]))
    x1 = min(bgr.shape[1], x0 + max(1, int(region["width"])))
    y1 = min(bgr.shape[0], y0 + max(1, int(region["height"])))
    if x1 <= x0 or y1 <= y0:
        return np.zeros((0, 0, 3), dtype=np.uint8)
    return bgr[y0:y1, x0:x1].copy()


class MainWindow(QMainWindow):
    """Sectioned configuration window, region overlay manager, and OCR debug console."""

    scan_completed = pyqtSignal(object)

    def __init__(self, auto_start: bool = False) -> None:
        super().__init__()
        self.setWindowTitle(f"Hideout Warrior v{__version__}")
        self.setMinimumWidth(560)
        self.setMinimumHeight(560)

        self.config: AppConfig = load_config()
        self.api_client = Poe2ScoutClient()
        self.market_provider = HybridProvider()
        self.market_scanner = MarketScanner()
        self.ocr_engine = OCREngine()
        self._trend_cache: dict[str, tuple[float, dict | None]] = {}
        self._snap_cache: tuple[float, str, str, object] | None = None

        self.overlay = GildedOverlay()
        self.overlay.move(
            self.config.overlay_position.get("x", 40),
            self.config.overlay_position.get("y", 40),
        )
        self.overlay.setWindowOpacity(self.config.overlay_opacity)
        self.overlay.position_changed.connect(self._on_overlay_moved)

        self.annotated_overlay = AnnotatedTooltipOverlay()
        self.annotated_overlay.setWindowOpacity(self.config.overlay_opacity)
        self.region_overlay = RegionOverlay()

        self._snipper: RegionSnipper | None = None
        self._arm_banner: CalibrationArmBanner | None = None
        self._frozen_capture: tuple[np.ndarray, dict[str, int]] | None = None
        self._calibration_queue: list[str] = []
        self._calibration_total = 0
        self._calibration_is_guided = False
        self._arm_action = "calibrate"

        self._executor = ThreadPoolExecutor(max_workers=1)
        self._pending_future: Future | None = None
        self._running = False
        self._closing = False
        self._force_quit = False
        self._tray_notified = False
        self._tray_icon: QSystemTrayIcon | None = None
        self._prev_f9 = is_vk_pressed(VK_F9)
        self._prev_f10 = is_vk_pressed(VK_F10)
        self._last_flip_sig: str | None = None
        self._syncing_ui = False
        self._log_paused = False
        self._last_waiting_logged = False
        self._last_scan_status = "IDLE"
        self._divine_rate = 100.0
        self._chaos_rate = 4.0

        self.scan_completed.connect(self._apply_scan_result)

        self._scan_timer = QTimer(self)
        self._scan_timer.timeout.connect(self._on_poll_tick)

        self._status_timer = QTimer(self)
        self._status_timer.setInterval(250)
        self._status_timer.timeout.connect(self._update_debug_status)

        self._build_ui()
        self._setup_tray_icon()
        self._sync_ui_from_config()
        self._refresh_region_overlay()
        self._refresh_api_rate(force=False)
        self._update_debug_status()
        self._status_timer.start()

        if (auto_start or self.config.auto_start_overlay) and self.config.capture_region:
            QTimer.singleShot(300, self._toggle_overlay)

    def _build_ui(self) -> None:
        central = QWidget()
        central.setObjectName("MainSurface")
        self.setCentralWidget(central)

        root = QVBoxLayout(central)
        root.setContentsMargins(16, 14, 16, 14)
        root.setSpacing(10)

        title = QLabel("HIDEOUT WARRIOR")
        title.setObjectName("TitleLabel")
        subtitle = QLabel("Path of Exile 2 Currency Exchange Profit Overlay")
        subtitle.setObjectName("MutedLabel")
        root.addWidget(title)
        root.addWidget(subtitle)

        self.tabs = QTabWidget()
        self.tabs.addTab(self._build_calibration_tab(), "Calibration")
        self.tabs.addTab(self._build_market_tab(), "Market && API")
        self.tabs.addTab(self._build_flip_tab(), "Flip && Overlay")
        self.tabs.addTab(self._build_debug_tab(), "Debug Log")
        root.addWidget(self.tabs, 1)

        # Persistent bottom bar
        actions = QHBoxLayout()
        actions.setSpacing(8)
        self.toggle_btn = QPushButton("Start Overlay")
        self.toggle_btn.setObjectName("PrimaryButton")
        self.toggle_btn.clicked.connect(self._toggle_overlay)

        self.show_boxes_btn = QPushButton("Show Boxes")
        self.show_boxes_btn.setCheckable(True)
        self.show_boxes_btn.toggled.connect(self._on_show_boxes_toggled)

        self.always_run_chk = QCheckBox("Keep OCR running (no Alt hold)")
        self.always_run_chk.toggled.connect(self._on_always_run_toggled)

        actions.addWidget(self.toggle_btn, 1)
        actions.addWidget(self.always_run_chk)
        actions.addWidget(self.show_boxes_btn)
        root.addLayout(actions)

        self.footer_lbl = QLabel(
            "Ready. Use Guided Setup (countdown or F8) while hovering Market Ratio with Alt held."
        )
        self.footer_lbl.setObjectName("MutedLabel")
        self.footer_lbl.setWordWrap(True)
        root.addWidget(self.footer_lbl)

    def _build_calibration_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(10, 10, 10, 10)
        layout.setSpacing(10)

        # 1. Capture regions
        reg_group = QGroupBox("Capture Regions")
        reg_grid = QGridLayout(reg_group)
        reg_grid.setSpacing(6)

        self.alt_region_lbl = QLabel("Not calibrated")
        self.want_region_lbl = QLabel("Optional (pair label)")
        self.have_region_lbl = QLabel("Optional (auto-quote)")
        self._region_labels = {
            "capture_region": self.alt_region_lbl,
            "want_region": self.want_region_lbl,
            "have_region": self.have_region_lbl,
        }

        rows = [
            ("Alt Tooltip:", "capture_region", "Calibrate Alt Box"),
            ("I WANT Box:", "want_region", "Calibrate I WANT"),
            ("I HAVE Box:", "have_region", "Calibrate I HAVE"),
        ]
        for row_idx, (caption, key, btn_label) in enumerate(rows):
            cal_btn = QPushButton(btn_label)
            cal_btn.clicked.connect(
                lambda _checked=False, target=key: self._start_calibration_sequence([target])
            )
            clr_btn = QPushButton("Clear")
            clr_btn.clicked.connect(
                lambda _checked=False, target=key: self._clear_region(target)
            )
            reg_grid.addWidget(QLabel(caption), row_idx, 0)
            reg_grid.addWidget(self._region_labels[key], row_idx, 1)
            reg_grid.addWidget(cal_btn, row_idx, 2)
            reg_grid.addWidget(clr_btn, row_idx, 3)

        reg_grid.setColumnStretch(1, 1)

        guided_btn = QPushButton("Guided Setup (Alt Box -> I WANT -> I HAVE)")
        guided_btn.setObjectName("PrimaryButton")
        guided_btn.clicked.connect(
            lambda: self._start_calibration_sequence(
                ["capture_region", "want_region", "have_region"]
            )
        )
        reg_grid.addWidget(guided_btn, 3, 0, 1, 4)
        layout.addWidget(reg_group)

        # 2. Calibration capture & visual guide
        guide_group = QGroupBox("Calibration Capture & Visual Guide")
        guide_form = QFormLayout(guide_group)
        guide_form.setSpacing(8)

        self.cal_mode_combo = QComboBox()
        self.cal_mode_combo.addItem("Countdown Delay", "countdown")
        self.cal_mode_combo.addItem("Manual Hotkey (F8)", "hotkey")
        self.cal_mode_combo.addItem("Immediate (0s)", "immediate")
        self.cal_mode_combo.currentIndexChanged.connect(self._on_calibration_mode_changed)
        guide_form.addRow("Capture Mode:", self.cal_mode_combo)

        self.cal_delay_spin = QSpinBox()
        self.cal_delay_spin.setRange(1, 15)
        self.cal_delay_spin.setSuffix(" sec")
        self.cal_delay_spin.valueChanged.connect(self._save_from_ui)
        guide_form.addRow("Countdown:", self.cal_delay_spin)

        self.show_boxes_chk = QCheckBox("Show calibrated boxes overlay on screen")
        self.show_boxes_chk.toggled.connect(self._on_show_boxes_toggled)
        guide_form.addRow("", self.show_boxes_chk)

        tip = QLabel(
            "Tip: With Countdown or Manual Hotkey (F8), you have time to switch to Path of Exile 2 "
            "and hold Alt over Market Ratio before the screen freezes. Guided Setup reuses that single "
            "frozen frame across all 3 boxes, and saved boxes remain outlined on screen as a visual guide."
        )
        tip.setObjectName("MutedLabel")
        tip.setWordWrap(True)
        guide_form.addRow(tip)

        layout.addWidget(guide_group)
        layout.addStretch(1)
        return tab

    def _build_market_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(10, 10, 10, 10)
        layout.setSpacing(10)

        api_group = QGroupBox("Market Reference Rates && Data Source")
        api_form = QFormLayout(api_group)
        api_form.setSpacing(8)

        self.market_source_combo = QComboBox()
        self.market_source_combo.addItem("Hybrid (GGG + poe2scout)", "hybrid")
        self.market_source_combo.addItem("GGG Official (Hourly)", "ggg")
        self.market_source_combo.addItem("poe2scout (Live)", "poe2scout")
        self.market_source_combo.currentIndexChanged.connect(self._save_from_ui)
        api_form.addRow("API Source:", self.market_source_combo)

        league_row = QHBoxLayout()
        self.league_combo = QComboBox()
        self.league_combo.setEditable(True)
        self.league_combo.addItem(self.config.league)
        self.league_combo.currentTextChanged.connect(self._save_from_ui)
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
        layout.addWidget(api_group)

        trend_group = QGroupBox("Trend Guard && Shared Tailscale Server")
        trend_form = QFormLayout(trend_group)
        trend_form.setSpacing(8)

        self.trend_server_input = QLineEdit()
        self.trend_server_input.setPlaceholderText(
            "Optional Bot Web GUI URL (e.g. http://100.x.y.z:8080)"
        )
        self.trend_server_input.editingFinished.connect(self._save_from_ui)
        trend_form.addRow("Server URL:", self.trend_server_input)

        self.live_push_chk = QCheckBox("Push live OCR scans to server (/api/ocr/push)")
        self.live_push_chk.toggled.connect(self._save_from_ui)
        trend_form.addRow("", self.live_push_chk)

        self.live_push_token_input = QLineEdit()
        self.live_push_token_input.setEchoMode(QLineEdit.EchoMode.Password)
        self.live_push_token_input.setPlaceholderText(
            "Optional Bearer push token (if required by server)"
        )
        self.live_push_token_input.editingFinished.connect(self._save_from_ui)
        trend_form.addRow("Push Token:", self.live_push_token_input)

        trend_tip = QLabel(
            "Leave Server URL blank to query your selected API Source (Hybrid / GGG / poe2scout) directly."
        )
        trend_tip.setObjectName("MutedLabel")
        trend_tip.setWordWrap(True)
        trend_form.addRow(trend_tip)
        layout.addWidget(trend_group)

        layout.addStretch(1)
        return tab

    def _build_flip_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(10, 10, 10, 10)
        layout.setSpacing(10)

        currency_group = QGroupBox("Strategy, Currency && Budget")
        currency_form = QFormLayout(currency_group)
        currency_form.setSpacing(8)

        self.strategy_combo = QComboBox()
        for key in STRATEGIES:
            self.strategy_combo.addItem(STRATEGY_LABELS[key], key)
        self.strategy_combo.currentIndexChanged.connect(self._save_from_ui)
        currency_form.addRow("Flip Strategy:", self.strategy_combo)

        self.skip_thin_chk = QCheckBox("Auto-skip thin front dust walls")
        self.skip_thin_chk.toggled.connect(self._save_from_ui)
        currency_form.addRow("", self.skip_thin_chk)

        self.quote_combo = QComboBox()
        self.quote_combo.addItems(
            ["Exalted Orb (exalt)", "Divine Orb (divine)", "Chaos Orb (chaos)"]
        )
        self.quote_combo.currentIndexChanged.connect(self._save_from_ui)
        currency_form.addRow("Fallback Quote:", self.quote_combo)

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
        currency_form.addRow("Budget:", budget_row)
        layout.addWidget(currency_group)

        trigger_group = QGroupBox("Scan Trigger && HUD Overlay")
        trigger_form = QFormLayout(trigger_group)
        trigger_form.setSpacing(8)

        self.overlay_style_combo = QComboBox()
        self.overlay_style_combo.addItem("Annotated On-Tooltip", "annotated")
        self.overlay_style_combo.addItem("Compact Floating Card", "compact")
        self.overlay_style_combo.currentIndexChanged.connect(
            self._on_overlay_style_changed
        )
        trigger_form.addRow("Overlay Style:", self.overlay_style_combo)

        self.trigger_combo = QComboBox()
        self.trigger_combo.addItems(["Hold Alt (alt_hold)", "Continuous (always)"])
        self.trigger_combo.currentIndexChanged.connect(self._save_from_ui)
        trigger_form.addRow("Scan Trigger:", self.trigger_combo)

        self.scan_interval_spin = QSpinBox()
        self.scan_interval_spin.setRange(150, 2000)
        self.scan_interval_spin.setSingleStep(50)
        self.scan_interval_spin.setSuffix(" ms")
        self.scan_interval_spin.valueChanged.connect(self._save_from_ui)
        trigger_form.addRow("Scan Interval:", self.scan_interval_spin)

        self.opacity_spin = QSpinBox()
        self.opacity_spin.setRange(30, 100)
        self.opacity_spin.setSingleStep(5)
        self.opacity_spin.setSuffix(" %")
        self.opacity_spin.valueChanged.connect(self._save_from_ui)
        trigger_form.addRow("Overlay Opacity:", self.opacity_spin)

        layout.addWidget(trigger_group)

        qol_group = QGroupBox("Quality of Life && Hotkeys")
        qol_layout = QVBoxLayout(qol_group)
        qol_layout.setSpacing(6)

        self.minimize_tray_chk = QCheckBox("Minimize to system tray when closing window")
        self.minimize_tray_chk.toggled.connect(self._save_from_ui)
        self.auto_start_chk = QCheckBox("Auto-start overlay on launch")
        self.auto_start_chk.toggled.connect(self._save_from_ui)
        self.sound_chk = QCheckBox("Play chime when a profitable FLIP is detected")
        self.sound_chk.toggled.connect(self._save_from_ui)
        hotkey_tip = QLabel("Global hotkeys: F9 = Start/Stop Overlay  |  F10 = Keep OCR Running")
        hotkey_tip.setObjectName("MutedLabel")

        qol_layout.addWidget(self.minimize_tray_chk)
        qol_layout.addWidget(self.auto_start_chk)
        qol_layout.addWidget(self.sound_chk)
        qol_layout.addWidget(hotkey_tip)
        layout.addWidget(qol_group)

        layout.addStretch(1)
        return tab

    def _build_debug_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(10, 10, 10, 10)
        layout.setSpacing(8)

        # Live status strip
        status_frame = QFrame()
        status_frame.setObjectName("PreviewFrame")
        status_row = QHBoxLayout(status_frame)
        status_row.setContentsMargins(10, 6, 10, 6)
        status_row.setSpacing(12)

        self.debug_alt_lbl = QLabel("Alt Key: UP")
        self.debug_ocr_lbl = QLabel("OCR Engine: Not Loaded")
        self.debug_last_lbl = QLabel("Last Scan: IDLE")
        status_row.addWidget(self.debug_alt_lbl)
        status_row.addWidget(self.debug_ocr_lbl)
        status_row.addWidget(self.debug_last_lbl, 1)
        layout.addWidget(status_frame)

        # Crop preview strip
        previews_row = QHBoxLayout()
        previews_row.setSpacing(8)
        self.preview_labels: dict[str, QLabel] = {}
        for key, title in (
            ("capture_region", "Alt Tooltip Crop"),
            ("want_region", "I WANT Crop"),
            ("have_region", "I HAVE Crop"),
        ):
            card = QFrame()
            card.setObjectName("PreviewFrame")
            card_layout = QVBoxLayout(card)
            card_layout.setContentsMargins(6, 5, 6, 6)
            card_layout.setSpacing(4)

            cap = QLabel(title)
            cap.setStyleSheet(
                f"color: {PALETTE['gold_bright']}; font-size: 11px; font-weight: 600;"
            )
            img_lbl = QLabel("No capture yet")
            img_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            img_lbl.setFixedHeight(88)
            img_lbl.setStyleSheet(f"color: {PALETTE['text_muted']}; font-size: 11px;")
            card_layout.addWidget(cap)
            card_layout.addWidget(img_lbl)
            previews_row.addWidget(card, 1)
            self.preview_labels[key] = img_lbl
        layout.addLayout(previews_row)

        # Debug action buttons
        btn_row = QHBoxLayout()
        btn_row.setSpacing(6)

        test_armed_btn = QPushButton("Test Capture (Armed)")
        test_armed_btn.setObjectName("PrimaryButton")
        test_armed_btn.clicked.connect(self._start_armed_debug_capture)

        capture_now_btn = QPushButton("Capture Now")
        capture_now_btn.clicked.connect(self._capture_now_debug)

        self.test_img_btn = QPushButton("Test on Image...")
        self.test_img_btn.clicked.connect(self._test_on_image)

        self.pause_log_btn = QPushButton("Pause Log")
        self.pause_log_btn.setCheckable(True)
        self.pause_log_btn.toggled.connect(self._on_pause_log_toggled)

        copy_log_btn = QPushButton("Copy Log")
        copy_log_btn.clicked.connect(self._copy_debug_log)

        clear_log_btn = QPushButton("Clear")
        clear_log_btn.clicked.connect(self._clear_debug_log)

        btn_row.addWidget(test_armed_btn)
        btn_row.addWidget(capture_now_btn)
        btn_row.addWidget(self.test_img_btn)
        btn_row.addStretch(1)
        btn_row.addWidget(self.pause_log_btn)
        btn_row.addWidget(copy_log_btn)
        btn_row.addWidget(clear_log_btn)
        layout.addLayout(btn_row)

        self.debug_log_view = QPlainTextEdit()
        self.debug_log_view.setObjectName("DebugLogView")
        self.debug_log_view.setReadOnly(True)
        self.debug_log_view.setMaximumBlockCount(400)
        self.debug_log_view.setPlaceholderText(
            "OCR recognition logs (raw detected strings, confidence scores, crop dimensions, "
            "parsed order book tiers, and error diagnostics) will appear here."
        )
        layout.addWidget(self.debug_log_view, 1)
        return tab

    @staticmethod
    def _fmt_region(region: dict[str, int] | None, fallback: str) -> str:
        if not region:
            return fallback
        return f"({region['left']}, {region['top']}) {region['width']}x{region['height']}"

    def _sync_ui_from_config(self) -> None:
        self._syncing_ui = True
        try:
            self.alt_region_lbl.setText(
                self._fmt_region(self.config.capture_region, "Not calibrated")
            )
            self.want_region_lbl.setText(
                self._fmt_region(self.config.want_region, "Optional (pair label)")
            )
            self.have_region_lbl.setText(
                self._fmt_region(self.config.have_region, "Optional (auto-quote)")
            )

            cal_idx = self.cal_mode_combo.findData(self.config.calibration_mode)
            self.cal_mode_combo.setCurrentIndex(cal_idx if cal_idx >= 0 else 0)
            self.cal_delay_spin.setValue(self.config.calibration_delay_sec)
            self.cal_delay_spin.setEnabled(self.config.calibration_mode == "countdown")

            self.show_boxes_chk.setChecked(self.config.show_region_overlay)
            self.show_boxes_btn.setChecked(self.config.show_region_overlay)

            src_idx = self.market_source_combo.findData(self.config.market_source)
            self.market_source_combo.setCurrentIndex(src_idx if src_idx >= 0 else 0)
            self.league_combo.setCurrentText(self.config.league)
            self.manual_rate_input.setText(
                str(self.config.manual_divine_rate)
                if self.config.manual_divine_rate
                else ""
            )
            self.manual_chaos_input.setText(
                str(self.config.manual_chaos_rate)
                if self.config.manual_chaos_rate
                else ""
            )
            self.trend_server_input.setText(self.config.trend_server_url or "")
            self.live_push_chk.setChecked(self.config.live_push_enabled)
            self.live_push_token_input.setText(self.config.live_push_token or "")

            strat_idx = self.strategy_combo.findData(self.config.flip_strategy)
            self.strategy_combo.setCurrentIndex(strat_idx if strat_idx >= 0 else 0)
            self.skip_thin_chk.setChecked(self.config.auto_skip_thin_walls)
            style_idx = self.overlay_style_combo.findData(self.config.overlay_style)
            self.overlay_style_combo.setCurrentIndex(style_idx if style_idx >= 0 else 0)

            quote_idx = {"exalt": 0, "divine": 1, "chaos": 2}.get(
                self.config.quote_currency, 0
            )
            self.quote_combo.setCurrentIndex(quote_idx)
            self.budget_spin.setValue(self.config.investment_budget)
            self.budget_cur_combo.setCurrentText(self.config.budget_currency)
            self.trigger_combo.setCurrentIndex(
                1 if self.config.trigger_mode == "always" else 0
            )
            self.always_run_chk.setChecked(self.config.trigger_mode == "always")
            self.scan_interval_spin.setValue(self.config.scan_interval_ms)
            self.opacity_spin.setValue(int(round(self.config.overlay_opacity * 100)))
            self.minimize_tray_chk.setChecked(self.config.minimize_to_tray)
            self.auto_start_chk.setChecked(self.config.auto_start_overlay)
            self.sound_chk.setChecked(self.config.sound_feedback)
        finally:
            self._syncing_ui = False

    def _save_from_ui(self) -> None:
        if self._syncing_ui:
            return
        prev_source = self.config.market_source
        new_source = str(self.market_source_combo.currentData() or "hybrid")
        if new_source in ("hybrid", "ggg", "poe2scout"):
            self.config.market_source = new_source
        if self.config.market_source != prev_source:
            self._trend_cache.clear()
            self._snap_cache = None

        self.config.league = self.league_combo.currentText().strip() or "Standard"
        self.config.manual_divine_rate = self._parse_opt_float(
            self.manual_rate_input.text()
        )
        self.config.manual_chaos_rate = self._parse_opt_float(
            self.manual_chaos_input.text()
        )
        self.config.trend_server_url = self.trend_server_input.text().strip() or None
        self.config.live_push_enabled = self.live_push_chk.isChecked()
        self.config.live_push_token = self.live_push_token_input.text().strip() or None

        strat = str(self.strategy_combo.currentData() or "fast_undercut")
        if strat in STRATEGIES:
            self.config.flip_strategy = strat
        self.config.auto_skip_thin_walls = self.skip_thin_chk.isChecked()
        style = str(self.overlay_style_combo.currentData() or "annotated")
        if style in ("annotated", "compact"):
            self.config.overlay_style = style

        idx = self.quote_combo.currentIndex()
        self.config.quote_currency = {0: "exalt", 1: "divine", 2: "chaos"}.get(
            idx, "exalt"
        )
        self.config.investment_budget = float(self.budget_spin.value())
        self.config.budget_currency = self.budget_cur_combo.currentText()
        self.config.trigger_mode = (
            "always" if self.trigger_combo.currentIndex() == 1 else "alt_hold"
        )
        self._syncing_ui = True
        try:
            self.always_run_chk.setChecked(self.config.trigger_mode == "always")
        finally:
            self._syncing_ui = False
        self.config.scan_interval_ms = int(self.scan_interval_spin.value())
        if self._scan_timer.isActive():
            self._scan_timer.setInterval(self.config.scan_interval_ms)

        self.config.overlay_opacity = max(0.3, min(1.0, self.opacity_spin.value() / 100.0))
        self.overlay.setWindowOpacity(self.config.overlay_opacity)
        self.annotated_overlay.setWindowOpacity(self.config.overlay_opacity)

        cal_mode = self.cal_mode_combo.currentData()
        if cal_mode in ("countdown", "hotkey", "immediate"):
            self.config.calibration_mode = str(cal_mode)
        self.config.calibration_delay_sec = int(self.cal_delay_spin.value())
        self.config.show_region_overlay = self.show_boxes_chk.isChecked()
        self.config.minimize_to_tray = self.minimize_tray_chk.isChecked()
        self.config.auto_start_overlay = self.auto_start_chk.isChecked()
        self.config.sound_feedback = self.sound_chk.isChecked()

        save_config(self.config)
        self._update_rate_display()

    def _setup_tray_icon(self) -> None:
        if not QSystemTrayIcon.isSystemTrayAvailable():
            return
        app_inst = QApplication.instance()
        icon = app_inst.windowIcon() if isinstance(app_inst, QApplication) else self.windowIcon()
        tray = QSystemTrayIcon(icon, self)
        tray.setToolTip(f"Hideout Warrior v{__version__}")

        menu = QMenu(self)
        show_act = QAction("Show Hideout Warrior", self)
        show_act.triggered.connect(self._restore_from_tray)
        toggle_act = QAction("Start / Stop Overlay (F9)", self)
        toggle_act.triggered.connect(self._toggle_overlay)
        keep_act = QAction("Toggle Keep OCR Running (F10)", self)
        keep_act.triggered.connect(lambda: self.always_run_chk.toggle())
        boxes_act = QAction("Toggle Show Boxes", self)
        boxes_act.triggered.connect(lambda: self.show_boxes_btn.toggle())
        quit_act = QAction("Quit", self)
        quit_act.triggered.connect(self._quit_from_tray)

        menu.addAction(show_act)
        menu.addSeparator()
        menu.addAction(toggle_act)
        menu.addAction(keep_act)
        menu.addAction(boxes_act)
        menu.addSeparator()
        menu.addAction(quit_act)

        tray.setContextMenu(menu)
        tray.activated.connect(self._on_tray_activated)
        tray.show()
        self._tray_icon = tray

    def _restore_from_tray(self) -> None:
        self.showNormal()
        self.raise_()
        self.activateWindow()

    def _on_tray_activated(self, reason: QSystemTrayIcon.ActivationReason) -> None:
        if reason in (
            QSystemTrayIcon.ActivationReason.Trigger,
            QSystemTrayIcon.ActivationReason.DoubleClick,
        ):
            self._restore_from_tray()

    def _quit_from_tray(self) -> None:
        self._force_quit = True
        self.close()

    @staticmethod
    def _play_flip_chime() -> None:
        if sys.platform != "win32":
            return

        def _beep() -> None:
            try:
                import winsound

                winsound.Beep(980, 60)
                winsound.Beep(1320, 80)
            except Exception:
                pass

        threading.Thread(target=_beep, daemon=True).start()

    def _on_always_run_toggled(self, checked: bool) -> None:
        if self._syncing_ui:
            return
        self._syncing_ui = True
        try:
            self.trigger_combo.setCurrentIndex(1 if checked else 0)
        finally:
            self._syncing_ui = False
        self._save_from_ui()
        self._last_waiting_logged = False
        if self._running:
            self.footer_lbl.setText(
                "Overlay active (Continuous — no Alt hold required)."
                if checked
                else "Overlay active. Hover Market Ratio & hold Alt."
            )

    def _on_overlay_style_changed(self) -> None:
        self._save_from_ui()
        if not self._running:
            return
        if self.config.overlay_style == "annotated":
            self.overlay.hide()
            self.annotated_overlay.show()
        else:
            self.annotated_overlay.clear_annotations()
            self.annotated_overlay.hide()
            self.overlay.show()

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

    def _on_calibration_mode_changed(self) -> None:
        mode = self.cal_mode_combo.currentData()
        self.cal_delay_spin.setEnabled(mode == "countdown")
        self._save_from_ui()

    def _on_show_boxes_toggled(self, checked: bool) -> None:
        if self._syncing_ui:
            return
        self._syncing_ui = True
        try:
            self.show_boxes_chk.setChecked(checked)
            self.show_boxes_btn.setChecked(checked)
        finally:
            self._syncing_ui = False
        self._save_from_ui()
        self._refresh_region_overlay()

    def _refresh_region_overlay(self) -> None:
        self.region_overlay.set_regions(
            {
                "capture_region": self.config.capture_region,
                "want_region": self.config.want_region,
                "have_region": self.config.have_region,
            }
        )
        if self.config.show_region_overlay and self.region_overlay.has_any_region():
            self.region_overlay.show()
        else:
            self.region_overlay.hide()

    def _clear_region(self, key: str) -> None:
        setattr(self.config, key, None)
        save_config(self.config)
        self._sync_ui_from_config()
        self._refresh_region_overlay()
        self.footer_lbl.setText(f"Cleared {key.replace('_', ' ')}.")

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

    def _begin_armed_capture(self, action: str, title: str) -> None:
        if self._arm_banner is not None:
            self._arm_banner.cancel()
            self._arm_banner = None

        self._save_from_ui()
        self._arm_action = action
        self._frozen_capture = None
        self.region_overlay.hide()
        self.hide()

        mode = self.config.calibration_mode
        if mode == "immediate":
            QTimer.singleShot(150, self._on_arm_ready)
            return

        banner = CalibrationArmBanner(
            step_title=title,
            mode=mode,
            delay_sec=self.config.calibration_delay_sec,
        )
        banner.ready_to_capture.connect(self._on_arm_ready)
        banner.cancelled.connect(self._on_arm_cancelled)
        self._arm_banner = banner
        banner.start()

    def _start_calibration_sequence(self, targets: list[str]) -> None:
        self._calibration_queue = list(targets)
        self._calibration_total = len(targets)
        self._calibration_is_guided = len(targets) > 1
        title = (
            "GUIDED CALIBRATION (3 BOXES)"
            if self._calibration_is_guided
            else f"CALIBRATE {targets[0].replace('_', ' ').upper()}"
        )
        self._begin_armed_capture("calibrate", title)

    def _start_armed_debug_capture(self) -> None:
        if not (
            self.config.capture_region
            or self.config.want_region
            or self.config.have_region
        ):
            QMessageBox.warning(
                self,
                "Calibration Required",
                "Please calibrate at least one capture box first.",
            )
            return
        self._begin_armed_capture("debug_capture", "ARMED OCR TEST CAPTURE")

    def _on_arm_ready(self) -> None:
        self._arm_banner = None
        QApplication.processEvents()
        QTimer.singleShot(60, self._capture_and_proceed)

    def _capture_and_proceed(self) -> None:
        if self._closing:
            return
        frozen = capture_virtual_screen()
        if self._arm_action == "debug_capture":
            bgr, bounds = frozen
            alt_crop = _crop_from_virtual(bgr, bounds, self.config.capture_region)
            want_crop = _crop_from_virtual(bgr, bounds, self.config.want_region)
            have_crop = _crop_from_virtual(bgr, bounds, self.config.have_region)
            alt_reg = dict(self.config.capture_region) if self.config.capture_region else None
            want_reg = dict(self.config.want_region) if self.config.want_region else None
            have_reg = dict(self.config.have_region) if self.config.have_region else None
            alt_held = is_alt_pressed()

            self._refresh_region_overlay()
            self.tabs.setCurrentIndex(3)
            self.show()
            self.raise_()
            self.activateWindow()

            self._submit_scan_job(
                source="TEST CAPTURE",
                alt_reg=alt_reg,
                want_reg=want_reg,
                have_reg=have_reg,
                pre_crops=(alt_crop, want_crop, have_crop),
                alt_held=alt_held,
                show_on_hud=True,
            )
            return

        self._frozen_capture = frozen
        self._launch_next_snipper()

    def _on_arm_cancelled(self) -> None:
        self._arm_banner = None
        self._calibration_queue.clear()
        self._frozen_capture = None
        self._sync_ui_from_config()
        self._refresh_region_overlay()
        msg = (
            "Calibration cancelled."
            if self._arm_action == "calibrate"
            else "Armed test capture cancelled."
        )
        self.footer_lbl.setText(msg)
        self.show()
        self.raise_()
        self.activateWindow()

    def _launch_next_snipper(self) -> None:
        if not self._calibration_queue:
            self._frozen_capture = None
            self._sync_ui_from_config()
            self._refresh_region_overlay()
            self.footer_lbl.setText("Calibration saved to config.json.")
            self.show()
            self.raise_()
            self.activateWindow()
            return

        target = self._calibration_queue[0]
        step_num = self._calibration_total - len(self._calibration_queue) + 1
        allow_skip = self._calibration_is_guided and target in (
            "want_region",
            "have_region",
        )
        skip_hint = "Right-Click / Space to skip, ESC to cancel" if allow_skip else "ESC to cancel"
        prompts = {
            "capture_region": (
                f"STEP {step_num}/{self._calibration_total} — Drag a box around the ALT Market Ratio tooltip ({skip_hint})"
            ),
            "want_region": (
                f"STEP {step_num}/{self._calibration_total} — Drag a box around the I WANT currency name ({skip_hint})"
            ),
            "have_region": (
                f"STEP {step_num}/{self._calibration_total} — Drag a box around the I HAVE currency name ({skip_hint})"
            ),
        }
        existing = {
            "capture_region": self.config.capture_region,
            "want_region": self.config.want_region,
            "have_region": self.config.have_region,
        }
        self._snipper = RegionSnipper(
            prompt_text=prompts[target],
            frozen_capture=self._frozen_capture,
            existing_regions=existing,
            active_key=target,
            allow_skip=allow_skip,
        )
        self._snipper.region_selected.connect(
            lambda reg, key=target: self._on_region_selected(key, reg)
        )
        self._snipper.skipped.connect(self._on_region_skipped)
        self._snipper.cancelled.connect(self._on_calibration_cancelled)
        self._snipper.show()

    def _on_region_selected(self, key: str, region: dict) -> None:
        setattr(self.config, key, region)
        save_config(self.config)
        if self._calibration_queue:
            self._calibration_queue.pop(0)
        QTimer.singleShot(80, self._launch_next_snipper)

    def _on_region_skipped(self) -> None:
        if self._calibration_queue:
            self._calibration_queue.pop(0)
        QTimer.singleShot(80, self._launch_next_snipper)

    def _on_calibration_cancelled(self) -> None:
        self._calibration_queue.clear()
        self._frozen_capture = None
        self._sync_ui_from_config()
        self._refresh_region_overlay()
        self.footer_lbl.setText("Calibration cancelled.")
        self.show()
        self.raise_()
        self.activateWindow()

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
            self._last_waiting_logged = False
            self.toggle_btn.setText("Stop Overlay")
            if self.config.overlay_style == "annotated":
                self.overlay.hide()
                self.annotated_overlay.show()
                self.annotated_overlay.update_plan(
                    self.config.capture_region,
                    None,
                    market_source=self.config.market_source,
                    status_text=(
                        "HOLD ALT" if self.config.trigger_mode == "alt_hold" else "READY"
                    ),
                )
            else:
                self.annotated_overlay.clear_annotations()
                self.annotated_overlay.hide()
                self.overlay.show()
            self._scan_timer.start(self.config.scan_interval_ms)
            self.footer_lbl.setText("Overlay active. Hover Market Ratio & hold Alt.")
            self._append_debug_line(
                f"[{self._now_ts()}] LIVE | Overlay started "
                f"(style={self.config.overlay_style}, strategy={self.config.flip_strategy}, "
                f"source={self.config.market_source}, trigger={self.config.trigger_mode})"
            )
        else:
            self._running = False
            self._last_waiting_logged = False
            self._scan_timer.stop()
            self.overlay.hide()
            self.annotated_overlay.clear_annotations()
            self.annotated_overlay.hide()
            self.toggle_btn.setText("Start Overlay")
            self.footer_lbl.setText("Overlay stopped.")
            self._append_debug_line(f"[{self._now_ts()}] LIVE | Overlay stopped.")

    def _on_poll_tick(self) -> None:
        if not self._running or not self.config.capture_region:
            return

        alt_held = is_alt_pressed()
        if self.config.trigger_mode == "alt_hold" and not alt_held:
            self.overlay.set_status("HOLD ALT", PALETTE["warn"])
            self.annotated_overlay.clear_annotations()
            if not self._last_waiting_logged:
                self._last_waiting_logged = True
                self._append_debug_line(
                    f"[{self._now_ts()}] LIVE | Waiting for ALT key hold (trigger_mode=alt_hold)"
                )
            return

        self._last_waiting_logged = False
        if self._pending_future is not None and not self._pending_future.done():
            return

        alt_reg = dict(self.config.capture_region)
        want_reg = dict(self.config.want_region) if self.config.want_region else None
        have_reg = dict(self.config.have_region) if self.config.have_region else None
        self._submit_scan_job(
            source="LIVE",
            alt_reg=alt_reg,
            want_reg=want_reg,
            have_reg=have_reg,
            pre_crops=None,
            alt_held=alt_held,
            show_on_hud=True,
        )

    def _capture_now_debug(self) -> None:
        if not (
            self.config.capture_region
            or self.config.want_region
            or self.config.have_region
        ):
            QMessageBox.warning(
                self,
                "Calibration Required",
                "Please calibrate at least one capture box first.",
            )
            return
        if self._pending_future is not None and not self._pending_future.done():
            self.footer_lbl.setText("OCR scan already in progress...")
            return

        self._save_from_ui()
        alt_reg = dict(self.config.capture_region) if self.config.capture_region else None
        want_reg = dict(self.config.want_region) if self.config.want_region else None
        have_reg = dict(self.config.have_region) if self.config.have_region else None
        self._submit_scan_job(
            source="CAPTURE NOW",
            alt_reg=alt_reg,
            want_reg=want_reg,
            have_reg=have_reg,
            pre_crops=None,
            alt_held=is_alt_pressed(),
            show_on_hud=True,
        )

    def _submit_scan_job(
        self,
        source: str,
        alt_reg: dict[str, int] | None,
        want_reg: dict[str, int] | None,
        have_reg: dict[str, int] | None,
        pre_crops: tuple[np.ndarray | None, np.ndarray | None, np.ndarray | None] | None,
        alt_held: bool,
        show_on_hud: bool,
    ) -> None:
        self._pending_future = self._executor.submit(
            self._scan_worker,
            source,
            alt_reg,
            want_reg,
            have_reg,
            pre_crops,
            alt_held,
            show_on_hud,
        )
        self._pending_future.add_done_callback(self._emit_scan_completed)

    def _emit_scan_completed(self, fut: Future) -> None:
        if self._closing:
            return
        try:
            self.scan_completed.emit(fut)
        except RuntimeError:
            pass

    def _lookup_item_trend(self, want_name: str) -> dict | None:
        source = self.config.market_source
        league = self.config.league
        key = f"{source}:{league}:{want_name.strip().lower()}"
        if not want_name.strip():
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
                    params={"item": want_name.strip(), "source": source},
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
                    and self._snap_cache[1] == source
                    and self._snap_cache[2] == league
                    and (now - self._snap_cache[0]) < 300.0
                ):
                    snap = self._snap_cache[3]
                else:
                    snap = self.market_provider.get_snapshot(source, league)
                    self._snap_cache = (now, source, league, snap)
                if snap is not None:
                    info = self.market_scanner.inspect_item(
                        snap, [], want_name.strip(), BotConfig(league=league)
                    )
            except Exception:
                info = None

        self._trend_cache[key] = (now, info)
        return info

    def _scan_worker(
        self,
        source: str,
        alt_reg: dict[str, int] | None,
        want_reg: dict[str, int] | None,
        have_reg: dict[str, int] | None,
        pre_crops: tuple[np.ndarray | None, np.ndarray | None, np.ndarray | None] | None,
        alt_held: bool,
        show_on_hud: bool,
    ) -> ScanCycleResult:
        if pre_crops is not None:
            alt_crop, want_crop, have_crop = pre_crops
        else:
            alt_crop = capture_region(alt_reg) if alt_reg else None
            want_crop = capture_region(want_reg) if want_reg else None
            have_crop = capture_region(have_reg) if have_reg else None

        alt_diag = (
            self.ocr_engine.scan_image_debug(alt_crop)
            if alt_crop is not None
            else None
        )
        want_diag = (
            self.ocr_engine.scan_label_debug(want_crop)
            if want_crop is not None
            else None
        )
        have_diag = (
            self.ocr_engine.scan_label_debug(have_crop)
            if have_crop is not None
            else None
        )

        want_name = want_diag.text if want_diag else ""
        have_name = have_diag.text if have_diag else ""
        trend_info = self._lookup_item_trend(want_name) if want_name else None

        push_status: str | None = None
        if (
            self.config.live_push_enabled
            and self.config.trend_server_url
            and alt_diag is not None
            and alt_diag.book.available
            and want_name
            and have_name
        ):
            _, push_status = push_live_scan(
                server_url=self.config.trend_server_url,
                league=self.config.league,
                want_name=want_name,
                have_name=have_name,
                book=alt_diag.book,
                token=self.config.live_push_token,
            )

        return ScanCycleResult(
            source=source,
            alt_diag=alt_diag,
            want_diag=want_diag,
            have_diag=have_diag,
            alt_crop=alt_crop,
            want_crop=want_crop,
            have_crop=have_crop,
            alt_region=alt_reg,
            want_region=want_reg,
            have_region=have_reg,
            trend_info=trend_info,
            alt_held=alt_held,
            show_on_hud=show_on_hud,
            push_status=push_status,
        )

    def _apply_scan_result(self, fut: object) -> None:
        if not isinstance(fut, Future):
            return
        try:
            result: ScanCycleResult = fut.result()
        except Exception as exc:
            self._last_scan_status = "ERROR"
            if self._running:
                self.overlay.set_status("ERR", PALETTE["loss"])
            self.footer_lbl.setText(f"Scan error: {exc}")
            self._append_debug_line(f"[{self._now_ts()}] SCAN ERROR | {exc}")
            self._update_debug_status()
            return

        self._process_scan_result(result)

    def _process_scan_result(self, result: ScanCycleResult) -> None:
        # Update crop thumbnails safely on the GUI thread
        self._set_preview_pixmap(
            self.preview_labels["capture_region"], result.alt_crop, "No capture"
        )
        self._set_preview_pixmap(
            self.preview_labels["want_region"], result.want_crop, "Not calibrated"
        )
        self._set_preview_pixmap(
            self.preview_labels["have_region"], result.have_crop, "Not calibrated"
        )

        alt_diag = result.alt_diag
        want_name = result.want_diag.text if result.want_diag else ""
        have_name = result.have_diag.text if result.have_diag else ""

        quote_cur = self.config.quote_currency
        quote_val_exalt: float | None = None
        want_val_exalt: float | None = None
        display_have = have_name
        display_want = want_name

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

        if want_name:
            want_val_exalt, _, display_want = (
                self.api_client.resolve_currency_exalt_value(
                    currency_name=want_name,
                    league=self.config.league,
                    manual_divine_rate=self.config.manual_divine_rate,
                    manual_chaos_rate=self.config.manual_chaos_rate,
                )
            )

        analysis = None
        plan: TradePlan | None = None
        if alt_diag is not None:
            analysis = analyze_order_book(
                book=alt_diag.book,
                quote_currency=quote_cur,
                divine_to_exalt=self._divine_rate,
                budget=self.config.investment_budget,
                budget_currency=self.config.budget_currency,
                quote_value_exalt=quote_val_exalt,
                chaos_to_exalt=self._chaos_rate,
                want_name=display_want,
                have_name=display_have,
            )
            plan = build_trade_plan(
                book=alt_diag.book,
                strategy=self.config.flip_strategy,
                want_name=display_want,
                have_name=display_have,
                fallback_quote=self.config.quote_currency,
                divine_to_exalt=self._divine_rate,
                chaos_to_exalt=self._chaos_rate,
                quote_value_exalt=quote_val_exalt,
                want_value_exalt=want_val_exalt,
                budget=self.config.investment_budget,
                budget_currency=self.config.budget_currency,
                auto_skip_thin_walls=self.config.auto_skip_thin_walls,
                trend_info=result.trend_info,
            )

        has_error = bool(
            (alt_diag and alt_diag.error)
            or (result.want_diag and result.want_diag.error)
            or (result.have_diag and result.have_diag.error)
        )
        if has_error:
            self._last_scan_status = "ERROR"
        elif plan is not None or analysis is not None:
            self._last_scan_status = "OK"
        else:
            self._last_scan_status = "NO READ"

        self._append_debug_line(self._format_debug_entry(result, analysis, plan))
        self._update_debug_status()

        if plan is not None and plan.verdict == "FLIP" and self.config.sound_feedback:
            sig = f"{plan.item_name}|{plan.quote_name}|{plan.recommended_buy_price:g}|{plan.recommended_sell_price:g}"
            if sig != self._last_flip_sig:
                self._last_flip_sig = sig
                self._play_flip_chime()
        elif plan is None:
            self._last_flip_sig = None

        if result.source == "LIVE" and not self._running:
            return

        if result.show_on_hud and alt_diag is not None:
            if self.config.overlay_style == "annotated":
                if result.source in ("TEST IMAGE", "TEST CAPTURE", "CAPTURE NOW"):
                    if plan is not None or result.source == "TEST IMAGE":
                        self.annotated_overlay.show()
                self.annotated_overlay.update_plan(
                    capture_region=result.alt_region or self.config.capture_region,
                    plan=plan,
                    trend_info=result.trend_info,
                    market_source=self.config.market_source,
                    status_text="" if plan is not None else "NO READ",
                )
            else:
                if result.source in ("TEST IMAGE", "TEST CAPTURE", "CAPTURE NOW"):
                    if result.source == "TEST IMAGE" or analysis is not None:
                        self.overlay.show()
                self.overlay.update_analysis(
                    alt_diag.book,
                    analysis,
                    self.config.investment_budget,
                    self.config.budget_currency,
                    trend_info=result.trend_info,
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
        alt_diag = self.ocr_engine.scan_image_debug(img)
        result = ScanCycleResult(
            source="TEST IMAGE",
            alt_diag=alt_diag,
            alt_crop=img,
            trend_info=None,
            alt_held=is_alt_pressed(),
            show_on_hud=True,
        )
        self._process_scan_result(result)
        self.footer_lbl.setText(f"Tested image: {path}")

    def _update_debug_status(self) -> None:
        f9_down = is_vk_pressed(VK_F9)
        if f9_down and not self._prev_f9 and not self._closing:
            self._prev_f9 = True
            self._toggle_overlay()
        else:
            self._prev_f9 = f9_down

        f10_down = is_vk_pressed(VK_F10)
        if f10_down and not self._prev_f10 and not self._closing:
            self._prev_f10 = True
            self.always_run_chk.toggle()
        else:
            self._prev_f10 = f10_down

        alt_down = is_alt_pressed()
        self.debug_alt_lbl.setText("Alt Key: DOWN" if alt_down else "Alt Key: UP")
        self.debug_alt_lbl.setStyleSheet(
            f"color: {PALETTE['profit'] if alt_down else PALETTE['warn']}; "
            "font-size: 11px; font-weight: 700;"
        )

        loaded = self.ocr_engine.is_loaded
        self.debug_ocr_lbl.setText(
            "OCR Engine: Ready" if loaded else "OCR Engine: Not Loaded"
        )
        self.debug_ocr_lbl.setStyleSheet(
            f"color: {PALETTE['profit'] if loaded else PALETTE['text_muted']}; "
            "font-size: 11px; font-weight: 600;"
        )

        status_colors = {
            "OK": PALETTE["profit"],
            "NO READ": PALETTE["warn"],
            "ERROR": PALETTE["loss"],
            "IDLE": PALETTE["text_muted"],
        }
        s_col = status_colors.get(self._last_scan_status, PALETTE["text_muted"])
        self.debug_last_lbl.setText(f"Last Scan: {self._last_scan_status}")
        self.debug_last_lbl.setStyleSheet(
            f"color: {s_col}; font-size: 11px; font-weight: 700;"
        )

    def _set_preview_pixmap(
        self, label: QLabel, bgr: np.ndarray | None, fallback: str
    ) -> None:
        if bgr is None or bgr.size == 0:
            label.setPixmap(QPixmap())
            label.setText(fallback)
            label.setToolTip("")
            return
        rgb = np.ascontiguousarray(bgr[:, :, ::-1])
        h, w, ch = rgb.shape
        qimg = QImage(rgb.data, w, h, ch * w, QImage.Format.Format_RGB888).copy()
        pix = QPixmap.fromImage(qimg)
        target_w = max(140, label.width() - 6)
        target_h = max(72, label.height() - 4)
        scaled = pix.scaled(
            target_w,
            target_h,
            Qt.AspectRatioMode.KeepAspectRatio,
            Qt.TransformationMode.SmoothTransformation,
        )
        label.setText("")
        label.setPixmap(scaled)
        label.setToolTip(f"{w} x {h} px")

    @staticmethod
    def _now_ts() -> str:
        return datetime.now().strftime("%H:%M:%S.%f")[:-3]

    @staticmethod
    def _fmt_boxes(boxes) -> str:
        if not boxes:
            return "(none - 0 characters recognized)"
        return " | ".join(f"[{b.confidence:.2f}] {b.text!r}" for b in boxes)

    def _format_debug_entry(
        self,
        result: ScanCycleResult,
        analysis,
        plan: TradePlan | None = None,
    ) -> str:
        alt_flag = "YES" if result.alt_held else "NO"
        lines = [
            f"[{self._now_ts()}] {result.source} | Status: {self._last_scan_status} | AltHeld: {alt_flag}"
        ]

        if result.alt_diag is not None:
            d = result.alt_diag
            reg_str = self._fmt_region(result.alt_region, "image")
            lines.append(
                f"  ALT Box: {reg_str} | Crop: {d.image_width}x{d.image_height} px | "
                f"Time: {d.elapsed_ms:.1f} ms | Boxes: {len(d.raw_boxes)}"
            )
            if d.error:
                lines.append(f"  ALT OCR Error: {d.error}")
            else:
                lines.append(f"  ALT Text: {self._fmt_boxes(d.raw_boxes)}")
                ask = d.book.best_ask
                bid = d.book.best_bid
                lines.append(
                    f"  Parsed Book: Available={len(d.book.available)}, Competing={len(d.book.competing)}"
                    + (
                        f" | Best Ask={ask.ratio_str} ({ask.stock}) | Best Bid={bid.ratio_str} ({bid.stock})"
                        if ask and bid
                        else ""
                    )
                )
                if plan is not None:
                    lines.append(
                        f"  Plan [{plan.verdict} | {plan.strategy_label}]: "
                        f"Buy {plan.recommended_buy_price:g} -> Sell {plan.recommended_sell_price:g} {plan.quote_name} "
                        f"({plan.roi_pct:+.1f}%) | Units={plan.whole_units} | "
                        f"Step 1: {plan.step1_text} | Step 2: {plan.step2_text}"
                    )
                elif analysis is None:
                    if not d.raw_boxes:
                        lines.append(
                            "  Diagnosis: 0 characters recognized. Check box alignment and make sure Alt tooltip is visible."
                        )
                    else:
                        lines.append(
                            "  Diagnosis: Characters recognized, but missing AVAILABLE/COMPETING headers or valid '1 : X' ratio rows."
                        )

        for label_name, reg, diag in (
            ("I WANT", result.want_region, result.want_diag),
            ("I HAVE", result.have_region, result.have_diag),
        ):
            if diag is None:
                continue
            reg_str = self._fmt_region(reg, "none")
            if diag.error:
                lines.append(
                    f"  {label_name} Box: {reg_str} | Error: {diag.error}"
                )
            else:
                lines.append(
                    f"  {label_name} Box: {reg_str} | Crop: {diag.image_width}x{diag.image_height} px | "
                    f"Time: {diag.elapsed_ms:.1f} ms | Text: {diag.text!r} | Raw: {self._fmt_boxes(diag.raw_boxes)}"
                )

        if result.push_status:
            lines.append(f"  Live Push: {result.push_status}")

        return "\n".join(lines)

    def _append_debug_line(self, text: str) -> None:
        if self._log_paused:
            return
        self.debug_log_view.appendPlainText(text)

    def _on_pause_log_toggled(self, checked: bool) -> None:
        self._log_paused = checked
        self.pause_log_btn.setText("Resume Log" if checked else "Pause Log")

    def _copy_debug_log(self) -> None:
        clipboard = QApplication.clipboard()
        if clipboard is not None:
            clipboard.setText(self.debug_log_view.toPlainText())
            self.footer_lbl.setText("Copied debug log to clipboard.")

    def _clear_debug_log(self) -> None:
        self.debug_log_view.clear()
        self._last_scan_status = "IDLE"
        self._set_preview_pixmap(self.preview_labels["capture_region"], None, "No capture yet")
        self._set_preview_pixmap(self.preview_labels["want_region"], None, "No capture yet")
        self._set_preview_pixmap(self.preview_labels["have_region"], None, "No capture yet")
        self._update_debug_status()

    def closeEvent(self, event) -> None:  # type: ignore[override]
        if (
            self.config.minimize_to_tray
            and not self._force_quit
            and self._tray_icon is not None
            and self._tray_icon.isVisible()
        ):
            event.ignore()
            self.hide()
            if not self._tray_notified:
                self._tray_notified = True
                self._tray_icon.showMessage(
                    "Hideout Warrior",
                    "Minimized to system tray. Right-click the tray icon to Quit.",
                    QSystemTrayIcon.MessageIcon.Information,
                    2500,
                )
            return

        self._closing = True
        self._scan_timer.stop()
        self._status_timer.stop()
        if self._arm_banner is not None:
            self._arm_banner.cancel()
            self._arm_banner = None
        if self._snipper is not None:
            self._snipper.close()
            self._snipper = None
        if self._tray_icon is not None:
            self._tray_icon.hide()
        self.region_overlay.close()
        self.annotated_overlay.close()
        self.overlay.close()
        self._executor.shutdown(wait=False)
        super().closeEvent(event)
