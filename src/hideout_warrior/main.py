"""Application entrypoint for Hideout Warrior."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from hideout_warrior import __version__


def _run_self_test() -> int:
    """Headless import & sanity check used by CI after PyInstaller bundling."""
    from hideout_warrior.api import Poe2ScoutClient
    from hideout_warrior.calculator import analyze_order_book
    from hideout_warrior.config import AppConfig
    from hideout_warrior.models import OrderBook, TradeTier
    from hideout_warrior.ocr_engine import OCREngine

    _ = Poe2ScoutClient()
    _ = AppConfig()
    _ = OCREngine()
    book = OrderBook(
        available=[TradeTier(1, 108.8, 20)],
        competing=[TradeTier(1, 108.5, 434)],
    )
    res = analyze_order_book(book, "exalt", 108.8, 100.0, "exalt")
    assert res is not None and res.spread_quote > 0
    print(f"Hideout Warrior v{__version__} self-test OK")
    return 0


def _find_icon_path() -> Path | None:
    if getattr(sys, "frozen", False) and hasattr(sys, "_MEIPASS"):
        candidate = Path(sys._MEIPASS) / "assets" / "icon.jpg"
        if candidate.exists():
            return candidate
    candidate = Path(__file__).resolve().parent.parent.parent / "assets" / "icon.jpg"
    return candidate if candidate.exists() else None


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="HideoutWarrior")
    parser.add_argument("--version", action="store_true", help="Print version and exit")
    parser.add_argument(
        "--self-test", action="store_true", help="Run headless smoke test and exit"
    )
    parser.add_argument(
        "--auto-start", action="store_true", help="Start overlay scanning immediately on launch"
    )
    args = parser.parse_args(argv)

    if args.version:
        print(__version__)
        return 0
    if args.self_test:
        return _run_self_test()

    from PyQt6.QtGui import QIcon
    from PyQt6.QtWidgets import QApplication

    from hideout_warrior.ui.main_window import MainWindow
    from hideout_warrior.ui.theme import GILDED_QSS

    app = QApplication(sys.argv)
    icon_path = _find_icon_path()
    if icon_path is not None:
        app.setWindowIcon(QIcon(str(icon_path)))
    app.setStyleSheet(GILDED_QSS)
    window = MainWindow(auto_start=args.auto_start)
    window.show()
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
