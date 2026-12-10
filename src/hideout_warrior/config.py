"""Dynamic JSON configuration management for Hideout Warrior."""

from __future__ import annotations

import json
import sys
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any


def get_config_path() -> Path:
    """Return path to config.json next to the executable or current working directory."""
    if getattr(sys, "frozen", False):
        base_dir = Path(sys.executable).resolve().parent
    else:
        base_dir = Path.cwd()
    return base_dir / "config.json"


def _parse_region(region: Any) -> dict[str, int] | None:
    if isinstance(region, dict) and all(
        k in region for k in ("left", "top", "width", "height")
    ):
        return {
            "left": int(region["left"]),
            "top": int(region["top"]),
            "width": max(10, int(region["width"])),
            "height": max(10, int(region["height"])),
        }
    return None


def _parse_positive_float(val: Any) -> float | None:
    if val is None:
        return None
    try:
        parsed = float(val)
        return parsed if parsed > 0 else None
    except (TypeError, ValueError):
        return None


@dataclass
class AppConfig:
    """Runtime and calibration settings persisted to config.json."""

    capture_region: dict[str, int] | None = None
    want_region: dict[str, int] | None = None
    have_region: dict[str, int] | None = None
    quote_currency: str = "exalt"  # "exalt", "divine", or "chaos"
    investment_budget: float = 100.0
    budget_currency: str = "exalt"  # "exalt", "divine", or "chaos"
    league: str = "Standard"
    manual_divine_rate: float | None = None
    manual_chaos_rate: float | None = None
    trigger_mode: str = "alt_hold"  # "alt_hold" or "always"
    scan_interval_ms: int = 400
    overlay_position: dict[str, int] = field(default_factory=lambda: {"x": 40, "y": 40})
    overlay_opacity: float = 0.92
    trend_server_url: str | None = None
    calibration_mode: str = "countdown"  # "countdown", "hotkey", or "immediate"
    calibration_delay_sec: int = 4
    show_region_overlay: bool = True
    market_source: str = "hybrid"  # "hybrid", "ggg", or "poe2scout"
    flip_strategy: str = "fast_undercut"  # "fast_undercut", "match_top", "patient_wall", "instant_sweep"
    overlay_style: str = "annotated"  # "annotated" or "compact"
    auto_skip_thin_walls: bool = True
    live_push_enabled: bool = False
    live_push_token: str | None = None
    minimize_to_tray: bool = True
    sound_feedback: bool = False
    auto_start_overlay: bool = False

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "AppConfig":
        """Construct AppConfig from a parsed JSON dictionary with safe defaults."""
        defaults = cls()

        quote = str(data.get("quote_currency", defaults.quote_currency)).lower()
        if quote not in ("exalt", "divine", "chaos"):
            quote = defaults.quote_currency

        budget_cur = str(data.get("budget_currency", defaults.budget_currency)).lower()
        if budget_cur not in ("exalt", "divine", "chaos"):
            budget_cur = defaults.budget_currency

        trigger = str(data.get("trigger_mode", defaults.trigger_mode)).lower()
        if trigger not in ("alt_hold", "always"):
            trigger = defaults.trigger_mode

        cal_mode = str(data.get("calibration_mode", defaults.calibration_mode)).lower()
        if cal_mode not in ("countdown", "hotkey", "immediate"):
            cal_mode = defaults.calibration_mode

        try:
            raw_delay = int(
                data.get("calibration_delay_sec", defaults.calibration_delay_sec)
            )
        except (TypeError, ValueError):
            raw_delay = defaults.calibration_delay_sec
        cal_delay = min(15, max(1, raw_delay))

        raw_show_overlay = data.get(
            "show_region_overlay", defaults.show_region_overlay
        )
        if isinstance(raw_show_overlay, str):
            show_overlay = raw_show_overlay.strip().lower() not in (
                "false",
                "0",
                "no",
                "off",
            )
        else:
            show_overlay = bool(raw_show_overlay)

        market_source = str(data.get("market_source", defaults.market_source)).lower()
        if market_source not in ("hybrid", "ggg", "poe2scout"):
            market_source = defaults.market_source

        flip_strategy = str(data.get("flip_strategy", defaults.flip_strategy)).lower()
        if flip_strategy not in (
            "fast_undercut",
            "match_top",
            "patient_wall",
            "instant_sweep",
        ):
            flip_strategy = defaults.flip_strategy

        overlay_style = str(data.get("overlay_style", defaults.overlay_style)).lower()
        if overlay_style not in ("annotated", "compact"):
            overlay_style = defaults.overlay_style

        def _parse_bool(val: Any, default: bool) -> bool:
            if val is None:
                return default
            if isinstance(val, str):
                return val.strip().lower() not in ("false", "0", "no", "off")
            return bool(val)

        skip_thin = _parse_bool(
            data.get("auto_skip_thin_walls"), defaults.auto_skip_thin_walls
        )
        push_enabled = _parse_bool(
            data.get("live_push_enabled"), defaults.live_push_enabled
        )
        raw_token = data.get("live_push_token")
        push_token = str(raw_token).strip() or None if raw_token else None
        min_tray = _parse_bool(
            data.get("minimize_to_tray"), defaults.minimize_to_tray
        )
        sound_fb = _parse_bool(
            data.get("sound_feedback"), defaults.sound_feedback
        )
        auto_start = _parse_bool(
            data.get("auto_start_overlay"), defaults.auto_start_overlay
        )

        pos = data.get("overlay_position", defaults.overlay_position)
        if not isinstance(pos, dict) or "x" not in pos or "y" not in pos:
            pos = dict(defaults.overlay_position)
        else:
            pos = {"x": int(pos["x"]), "y": int(pos["y"])}

        return cls(
            capture_region=_parse_region(data.get("capture_region")),
            want_region=_parse_region(data.get("want_region")),
            have_region=_parse_region(data.get("have_region")),
            quote_currency=quote,
            investment_budget=max(
                0.01, float(data.get("investment_budget", defaults.investment_budget))
            ),
            budget_currency=budget_cur,
            league=str(data.get("league", defaults.league)) or defaults.league,
            manual_divine_rate=_parse_positive_float(data.get("manual_divine_rate")),
            manual_chaos_rate=_parse_positive_float(data.get("manual_chaos_rate")),
            trigger_mode=trigger,
            scan_interval_ms=max(
                100, int(data.get("scan_interval_ms", defaults.scan_interval_ms))
            ),
            overlay_position=pos,
            overlay_opacity=min(
                1.0,
                max(0.3, float(data.get("overlay_opacity", defaults.overlay_opacity))),
            ),
            trend_server_url=(
                str(data["trend_server_url"]).strip() or None
                if data.get("trend_server_url")
                else None
            ),
            calibration_mode=cal_mode,
            calibration_delay_sec=cal_delay,
            show_region_overlay=show_overlay,
            market_source=market_source,
            flip_strategy=flip_strategy,
            overlay_style=overlay_style,
            auto_skip_thin_walls=skip_thin,
            live_push_enabled=push_enabled,
            live_push_token=push_token,
            minimize_to_tray=min_tray,
            sound_feedback=sound_fb,
            auto_start_overlay=auto_start,
        )


def load_config(path: Path | None = None) -> AppConfig:
    """Load AppConfig from JSON file, returning defaults if missing or invalid."""
    target = path or get_config_path()
    if not target.exists():
        return AppConfig()
    try:
        raw = json.loads(target.read_text(encoding="utf-8"))
        if isinstance(raw, dict):
            return AppConfig.from_dict(raw)
    except (OSError, ValueError, TypeError):
        pass
    return AppConfig()


def save_config(config: AppConfig, path: Path | None = None) -> Path:
    """Persist AppConfig to JSON file and return the written path."""
    target = path or get_config_path()
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(asdict(config), indent=2), encoding="utf-8")
    return target
