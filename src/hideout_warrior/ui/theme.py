"""PoE-inspired Gilded Obsidian & Antique Gold QSS theme."""

PALETTE = {
    "bg_dark": "#0d0b09",
    "bg_panel": "#16120f",
    "bg_inset": "#1f1914",
    "gold_bright": "#e3c47a",
    "gold_mid": "#c8a96e",
    "gold_dim": "#8a6d3b",
    "gold_border": "#6e552c",
    "text_primary": "#ebe0cc",
    "text_muted": "#9c8d77",
    "profit": "#4ade80",
    "loss": "#f87171",
    "warn": "#fbbf24",
}

GILDED_QSS = """
QMainWindow, QWidget#MainSurface {
    background-color: #0d0b09;
    color: #ebe0cc;
    font-family: "Segoe UI", "Trebuchet MS", sans-serif;
    font-size: 13px;
}

QGroupBox {
    background-color: #16120f;
    border: 1px solid #6e552c;
    border-radius: 4px;
    margin-top: 14px;
    padding: 12px 10px 10px 10px;
    font-weight: 600;
    color: #e3c47a;
}

QGroupBox::title {
    subcontrol-origin: margin;
    left: 10px;
    padding: 0 6px;
    background-color: #0d0b09;
    color: #e3c47a;
    letter-spacing: 0.6px;
}

QLabel {
    color: #ebe0cc;
    background: transparent;
}

QLabel#TitleLabel {
    color: #e3c47a;
    font-size: 18px;
    font-weight: 700;
    letter-spacing: 1.5px;
}

QLabel#MutedLabel {
    color: #9c8d77;
    font-size: 12px;
}

QLineEdit, QDoubleSpinBox, QSpinBox, QComboBox {
    background-color: #1f1914;
    border: 1px solid #6e552c;
    border-radius: 3px;
    padding: 5px 8px;
    color: #ebe0cc;
    selection-background-color: #8a6d3b;
}

QDoubleSpinBox, QSpinBox, QComboBox {
    padding-right: 26px;
}

QLineEdit:focus, QDoubleSpinBox:focus, QSpinBox:focus, QComboBox:focus {
    border: 1px solid #e3c47a;
}

QComboBox::drop-down {
    subcontrol-origin: padding;
    subcontrol-position: top right;
    width: 22px;
    border-left: 1px solid #6e552c;
    background-color: #241c14;
    border-top-right-radius: 2px;
    border-bottom-right-radius: 2px;
}

QComboBox::down-arrow {
    width: 0px;
    height: 0px;
    border-left: 5px solid transparent;
    border-right: 5px solid transparent;
    border-top: 6px solid #c8a96e;
}

QSpinBox::up-button, QDoubleSpinBox::up-button {
    subcontrol-origin: border;
    subcontrol-position: top right;
    width: 20px;
    border-left: 1px solid #6e552c;
    border-bottom: 1px solid #3b2d1c;
    background-color: #241c14;
    border-top-right-radius: 2px;
}

QSpinBox::down-button, QDoubleSpinBox::down-button {
    subcontrol-origin: border;
    subcontrol-position: bottom right;
    width: 20px;
    border-left: 1px solid #6e552c;
    background-color: #241c14;
    border-bottom-right-radius: 2px;
}

QSpinBox::up-button:hover, QDoubleSpinBox::up-button:hover,
QSpinBox::down-button:hover, QDoubleSpinBox::down-button:hover,
QComboBox::drop-down:hover {
    background-color: #36291b;
}

QSpinBox::up-arrow, QDoubleSpinBox::up-arrow {
    width: 0px;
    height: 0px;
    border-left: 4px solid transparent;
    border-right: 4px solid transparent;
    border-bottom: 5px solid #c8a96e;
}

QSpinBox::down-arrow, QDoubleSpinBox::down-arrow {
    width: 0px;
    height: 0px;
    border-left: 4px solid transparent;
    border-right: 4px solid transparent;
    border-top: 5px solid #c8a96e;
}

QComboBox QAbstractItemView {
    background-color: #16120f;
    color: #ebe0cc;
    border: 1px solid #8a6d3b;
    selection-background-color: #3a2e1c;
}

QPushButton {
    background-color: qlineargradient(
        x1: 0, y1: 0, x2: 0, y2: 1,
        stop: 0 #2e2418, stop: 1 #1a140d
    );
    border: 1px solid #8a6d3b;
    border-radius: 3px;
    padding: 7px 14px;
    color: #e3c47a;
    font-weight: 600;
    letter-spacing: 0.4px;
}

QPushButton:hover {
    border: 1px solid #e3c47a;
    background-color: qlineargradient(
        x1: 0, y1: 0, x2: 0, y2: 1,
        stop: 0 #3f3120, stop: 1 #241b11
    );
}

QPushButton:pressed {
    background-color: #140f0a;
}

QPushButton#PrimaryButton {
    background-color: qlineargradient(
        x1: 0, y1: 0, x2: 0, y2: 1,
        stop: 0 #594322, stop: 1 #332512
    );
    border: 1px solid #c8a96e;
    color: #f7e6b7;
}

QPushButton#PrimaryButton:hover {
    border: 1px solid #f7e6b7;
    background-color: qlineargradient(
        x1: 0, y1: 0, x2: 0, y2: 1,
        stop: 0 #6e532b, stop: 1 #423017
    );
}

QFrame#OverlayFrame {
    background-color: rgba(13, 11, 9, 235);
    border: 2px solid #c8a96e;
    border-radius: 5px;
}

QProgressBar {
    background-color: #1f1914;
    border: 1px solid #6e552c;
    border-radius: 3px;
    text-align: center;
    color: #ebe0cc;
    height: 14px;
    font-size: 11px;
}

QProgressBar::chunk {
    background-color: #c8a96e;
}

QTabWidget::pane {
    border: 1px solid #6e552c;
    border-radius: 4px;
    background-color: #120f0c;
    top: -1px;
}

QTabBar::tab {
    background-color: #1a140d;
    color: #9c8d77;
    border: 1px solid #6e552c;
    border-bottom: none;
    border-top-left-radius: 4px;
    border-top-right-radius: 4px;
    padding: 7px 14px;
    margin-right: 3px;
    font-weight: 600;
}

QTabBar::tab:hover {
    color: #ebe0cc;
    background-color: #261d13;
}

QTabBar::tab:selected {
    background-color: #16120f;
    color: #e3c47a;
    border: 1px solid #c8a96e;
    border-bottom: 1px solid #16120f;
}

QCheckBox {
    color: #ebe0cc;
    spacing: 8px;
}

QCheckBox::indicator {
    width: 15px;
    height: 15px;
    border: 1px solid #8a6d3b;
    border-radius: 3px;
    background-color: #1f1914;
}

QCheckBox::indicator:checked {
    background-color: #c8a96e;
    border: 2px solid #e3c47a;
}

QPushButton:checked {
    background-color: #423017;
    border: 1px solid #e3c47a;
    color: #f7e6b7;
}

QPlainTextEdit#DebugLogView {
    background-color: #0b0907;
    color: #ebe0cc;
    border: 1px solid #6e552c;
    border-radius: 4px;
    font-family: Consolas, "Cascadia Mono", monospace;
    font-size: 11px;
    padding: 6px;
}

QFrame#PreviewFrame {
    background-color: #0b0907;
    border: 1px solid #6e552c;
    border-radius: 4px;
}
"""
