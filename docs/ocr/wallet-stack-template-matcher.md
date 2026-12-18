# Wallet stack-count template matcher

## Scope

Added a diagnostic-only grayscale template matcher for `I Have` wallet stack counts. Existing CTC OCR and quantity fallbacks remain authoritative. No production count behavior changed.

## Implementation

- Added grayscale normalized cross-correlation matching in `src-tauri/src/exchange_parser.rs`.
- Added complete-count safeguards:
  - requires templates for digits `0` through `9`;
  - rejects ambiguous near-ties;
  - suppresses overlapping hits;
  - orders accepted glyphs left-to-right;
  - returns no result when a complete quantity cannot be established.
- Kept the matcher behind the diagnostic scan path beside wallet card OCR.
- Added focused unit coverage for source-glyph matching and overlapping-hit suppression.

## Template provenance

`tests/fixtures/ihave2.templates.json` records the approved composite source:

- Digits `0`–`6`, `8`, and `9`: verified crops from `tests/fixtures/ihave2.png`.
- Digit `7`: clean crop from `tests/fixtures/ihave.jpg` because every inspected `ihave2.png` `7` crop touched badge artwork.
- `tests/fixtures/ihave1.png` is excluded from template creation and remains held out.
- Coordinates are bounds-checked against each declared source image.

## Benchmark support

`src-tauri/tests/fixtures_scenario.rs` now:

- Loads and validates `ihave2.csv` and the reviewed `ihave1.expected.json` manifest.
- Validates image paths, duplicate names, positive counts, and template source declarations.
- Reports CTC quantity separately from fallback-detected quantity.
- Separates CTC/template correct, incorrect-nonempty, missed, extra, and unscorable results.
- Labels `ihave2.png` as in-sample calibration and `ihave1.png` as the held-out image.

## Verification

Passed:

```text
cargo check --manifest-path src-tauri/Cargo.toml --tests
```

Focused matcher tests, the wallet benchmark, and CE2/ratio checks were not run in this implementation pass. Template results remain diagnostic evidence only; no production integration or accuracy claim follows from this summary.
