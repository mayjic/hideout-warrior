# Implementation handover — 2026-12-23

## Branch and verification

Continue on `fontin-v6`, based on `f3a784c`. The current changes address five reported defects, with additional work required before release acceptance.

- `npm run build` passed.
- `cargo check --manifest-path src-tauri/Cargo.toml --tests -j 1` passed.
- `cargo test --manifest-path src-tauri/Cargo.toml -j 1` passed with 55 unit tests, 14 integration tests and one ignored OCR benchmark. The ordinary suite can skip model-backed coverage when the v6 bundle is absent.
- The local Rust run used `$env:CARGO_PROFILE_DEV_PACKAGE_WINDOWS_OPT_LEVEL='0'` to work around memory exhaustion compiling Windows dependencies. The successful test build took 6m 09s.
- Embedded v6 tests, GitHub Actions results and actual game behavior still need verification.

## Current implementation

| Area | Changes |
| --- | --- |
| OCR | Three bounded Alt attempts, diagnostic messages for label and tier failures, v6-only experiment workflow and an explicit embedded-model CI fixture test. |
| Market rates | Actual GGG digest timestamps, same-league fallback rates and serialized refreshes with a league check. |
| Gold | Optional persisted `goldCap`, estimated fees for conversion and subsequent legs, corrected Exalted Orb alias and rejection of over-cap plans. |
| Displays | Automatic PoE window or explicit display selection in Calibration, shared capture target resolution and re-resolution after the countdown. |
| Wallet | GGG route discovery includes free non-anchor holdings on refresh. Execution plans use held funding and reject unsupported asset mismatches. |

## Priority 1 — Gold sizing and HUD

Work in `src-tauri/src/solver.rs`, `src-tauri/src/lib.rs`, `src/pages/LivePathwayPage.tsx` and the overlay. Replace rejection-only gold enforcement with whole-unit sizing across the complete route. Count Step 0 and every leg, including return trades. Compare all fees against the available gold cap, retain unused funding and report estimated costs and remaining gold. Handle unset and zero caps, minimum viable orders, rounding and conversions that yield zero units. Verify estimated fees against the game. Use the same constrained plan for the HUD and Live Pathway so the displayed instructions agree.

## Priority 2 — PP-OCRv6 and Alt scan

Use the pinned upstream model downloads and dictionary extraction in `.github/workflows/build.yml`. Stage `det.onnx`, `rec.onnx` and `dict.txt` in `src-tauri/models/` and run:

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --features embed-models --test fixtures_scenario scenario_embedded_exchange_captures -- --exact --nocapture
$env:HW_OCR_BUNDLE = (Resolve-Path src-tauri/models).Path
cargo test --manifest-path src-tauri/Cargo.toml --test fixtures_scenario benchmark_wallet_ocr_v6 -- --ignored --exact --nocapture
```

The Dec 21 comparison failed because the v4 test invoked the v6 loader. The current experiment runs v6 independently. Restore v4 comparison only with a compatible historical baseline or loader. Check `new_ratio.png`, `ratio.png`, CE fixtures and wallet fixtures. The user's additional fullscreen ratio screenshot is still missing. Obtain it and reproduce the live Alt failure before changing detection thresholds. Use the diagnostics to distinguish panel geometry, tooltip visibility, label resolution and tier parsing.

## Priority 3 — Multi-monitor and calibration

Test PoE on both primary and secondary displays with the app on the other display, using automatic and explicit selection. Include mixed DPI and negative monitor coordinates. Verify Alt scans, calibration, wallet scans, exchange auto-wake and HUD placement. Saved absolute calibration rectangles can become stale after moving the game or changing display geometry. Validate or invalidate them against the selected target. Ensure capture failures restore hidden windows and calibration state.

## Priority 4 — Market and wallet follow-through

- Verify source freshness and conversion rates using real feeds, including a missing Scout anchor and a delayed GGG digest. Test league switches during refresh, including switching away and back, and confirm the UI refreshes conversion values.
- Verify automatic wallet updates recalculate per-row plans and discover routes for newly seeded assets. Current discovery occurs at market refresh and needs confirmation for other wallet update paths. Check non-anchor IDs and aliases, zero and locked holdings, per-row funding and drawer consistency. Unsupported cross-asset funding requires an explicit quote with source and age.
- Add targeted regression coverage for new wallet funding and display behavior. Re-run the full Rust suite, frontend build and embedded OCR checks before accepting a release.

Historical OCR training and matcher notes are available in Git history and the remaining `docs/ocr/` reference assets.
