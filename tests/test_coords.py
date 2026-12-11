"""Unit tests for HiDPI logical-to-physical coordinate conversions."""

import pytest

from hideout_warrior.ui.coords import (
    logical_rect_to_physical,
    physical_region_to_logical,
)


@pytest.mark.parametrize(
    ("dpi_scale", "logical_left", "logical_top", "logical_w", "logical_h"),
    [
        (1.0, 0, 0, 1920, 1080),
        (1.25, 0, 0, 2048, 1152),
        (1.5, 0, 0, 2560, 1440),
        (1.5, -1920, -120, 3840, 1200),
    ],
)
def test_logical_physical_round_trip(
    dpi_scale: float,
    logical_left: int,
    logical_top: int,
    logical_w: int,
    logical_h: int,
) -> None:
    phys_bounds = {
        "left": int(round(logical_left * dpi_scale)),
        "top": int(round(logical_top * dpi_scale)),
        "width": int(round(logical_w * dpi_scale)),
        "height": int(round(logical_h * dpi_scale)),
    }
    sel_left, sel_top, sel_w, sel_h = 320, 180, 480, 620

    phys = logical_rect_to_physical(
        left=sel_left,
        top=sel_top,
        width=sel_w,
        height=sel_h,
        logical_width=logical_w,
        logical_height=logical_h,
        phys_bounds=phys_bounds,
    )
    assert phys["width"] == int(round(sel_w * dpi_scale))
    assert phys["height"] == int(round(sel_h * dpi_scale))

    gx, gy, gw, gh = physical_region_to_logical(
        region=phys,
        phys_bounds=phys_bounds,
        logical_left=logical_left,
        logical_top=logical_top,
        logical_width=logical_w,
        logical_height=logical_h,
    )
    assert (gx - logical_left, gy - logical_top, gw, gh) == pytest.approx(
        (sel_left, sel_top, sel_w, sel_h), abs=1
    )
