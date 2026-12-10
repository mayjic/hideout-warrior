"""Unit tests for AppConfig persistence, validation, and legacy compatibility."""

import json
from pathlib import Path

from hideout_warrior.config import AppConfig, load_config, save_config


def test_config_round_trip_with_calibration_and_overlay_settings(tmp_path: Path) -> None:
    cfg_path = tmp_path / "config.json"
    cfg = AppConfig(
        capture_region={"left": 100, "top": 200, "width": 300, "height": 400},
        want_region={"left": 20, "top": 50, "width": 120, "height": 40},
        calibration_mode="hotkey",
        calibration_delay_sec=7,
        show_region_overlay=False,
        market_source="ggg",
        flip_strategy="patient_wall",
        overlay_style="compact",
        auto_skip_thin_walls=False,
        live_push_enabled=True,
        live_push_token="secret-token",
        minimize_to_tray=False,
        sound_feedback=True,
        auto_start_overlay=True,
    )
    save_config(cfg, path=cfg_path)
    loaded = load_config(path=cfg_path)

    assert loaded.capture_region == cfg.capture_region
    assert loaded.want_region == cfg.want_region
    assert loaded.have_region is None
    assert loaded.calibration_mode == "hotkey"
    assert loaded.calibration_delay_sec == 7
    assert loaded.show_region_overlay is False
    assert loaded.market_source == "ggg"
    assert loaded.flip_strategy == "patient_wall"
    assert loaded.overlay_style == "compact"
    assert loaded.auto_skip_thin_walls is False
    assert loaded.live_push_enabled is True
    assert loaded.live_push_token == "secret-token"
    assert loaded.minimize_to_tray is False
    assert loaded.sound_feedback is True
    assert loaded.auto_start_overlay is True


def test_config_validation_and_clamping() -> None:
    parsed = AppConfig.from_dict(
        {
            "calibration_mode": "invalid_mode",
            "calibration_delay_sec": 99,
            "show_region_overlay": "false",
        }
    )
    assert parsed.calibration_mode == "countdown"
    assert parsed.calibration_delay_sec == 15
    assert parsed.show_region_overlay is False

    clamped_low = AppConfig.from_dict(
        {
            "calibration_delay_sec": -3,
            "show_region_overlay": "0",
        }
    )
    assert clamped_low.calibration_delay_sec == 1
    assert clamped_low.show_region_overlay is False


def test_legacy_config_json_backwards_compatibility(tmp_path: Path) -> None:
    cfg_path = tmp_path / "legacy_config.json"
    legacy_payload = {
        "capture_region": {"left": 10, "top": 20, "width": 200, "height": 300},
        "quote_currency": "divine",
        "investment_budget": 50.0,
        "budget_currency": "divine",
        "league": "Standard",
        "trigger_mode": "always",
    }
    cfg_path.write_text(json.dumps(legacy_payload), encoding="utf-8")

    loaded = load_config(path=cfg_path)
    assert loaded.capture_region == legacy_payload["capture_region"]
    assert loaded.quote_currency == "divine"
    assert loaded.trigger_mode == "always"
    assert loaded.calibration_mode == "countdown"
    assert loaded.calibration_delay_sec == 4
    assert loaded.show_region_overlay is True
    assert loaded.market_source == "hybrid"
    assert loaded.flip_strategy == "fast_undercut"
    assert loaded.overlay_style == "annotated"
    assert loaded.auto_skip_thin_walls is True
    assert loaded.live_push_enabled is False
    assert loaded.live_push_token is None
