# Wallet OCR handover — v6 training checkpoint

State at this checkpoint: both PP-OCRv6 tiers trained and benchmarked. **Neither tier passes the mandatory `ratio.png` gate, so no `winner.json` exists and the v6 cutover is still blocked.** Source work for the cutover is already written but inactive (`OcrEngine::load_v6` is unused in production).

Everything below is measured on this workstation, not inferred.

## 1. Ready-to-use environment

All of it lives under `temp/` (ignored scratch, safe to delete and rebuild from the commands in §5).

### Python trainer venv — `temp/venv-ocr`

| item | value |
|---|---|
| interpreter | CPython 3.11.15 (`uv venv --python 3.11`) |
| paddlepaddle | **3.1.0** |
| paddle2onnx | 2.1.0 |
| also installed | onnx, onnxoptimizer, polygraphy, setuptools, `temp/PaddleOCR/requirements.txt` |

Paddle version is not free to change:

- `3.0.0` → paddle2onnx refuses: needs `>= 3.0.0.dev20250426`.
- `3.3.1` → `import paddle2onnx` fails: `DLL load failed ... paddle2onnx_cpp2py_export`.
- `3.1.0` → both work. PaddleOCR's `tools/program.py` only touches `ParallelEnv().dev_id` when `Global.use_gpu` is truthy, so CPU runs are fine.

### PaddleOCR checkout — `temp/PaddleOCR`

Revision `5cf92330404ea5860077b488557bdce2268e980e`, fetched blobless:

```bash
git init temp/PaddleOCR && cd temp/PaddleOCR
git remote add origin https://github.com/PaddlePaddle/PaddleOCR
git fetch --depth 1 origin 5cf92330404ea5860077b488557bdce2268e980e
git checkout FETCH_HEAD
```

Configs used: `configs/rec/PP-OCRv6/PP-OCRv6_{tiny,small}_rec.yml`.

### Weights

| file | source |
|---|---|
| `temp/wocr/checkpoints/PP-OCRv6_{tiny,small}_rec_pretrained.pdparams` | `https://paddle-model-ecology.bj.bcebos.com/paddlex/official_pretrained_model/PP-OCRv6_{tier}_rec_pretrained.pdparams` |
| `temp/wocr/stock/PP-OCRv6_{tiny,small}_det_onnx/inference.onnx` | `https://huggingface.co/PaddlePaddle/PP-OCRv6_{tier}_det_onnx/resolve/main/inference.onnx` |

The `*_train.pdparams` and `.../PP-OCRv6_{tier}_rec_train.tar` URL guesses 404; the `official_pretrained_model` path above is the live one.

### Dataset — `temp/wocr/dataset`

`crops/` holds 50 PNGs and `train.txt` the Paddle labels (23 badge crops, 27 name lines; two-line names split into `-name-top`/`-name-bottom`). Regenerated from `tests/fixtures/ihave.csv` + `tests/fixtures/ihave.jpg`. Geometry review image: `temp/wocr_crops_check.png`.

### Tier bundles — `temp/wocr/{tiny,small}`

`det.onnx`, `rec.onnx`, `dict.txt`, plus `train/best_accuracy.*` and `export/` kept for re-export.

| tier | det.onnx | rec.onnx | dict.txt | bundle | classes / tokens |
|---|---|---|---|---|---|
| tiny | 1.7 MB | 4.3 MB | 33 KB | 6,271,528 B | 6906 / 6905 |
| small | 9.4 MB | 20.2 MB | 91.5 KB | 31,117,744 B | 18710 / 18709 |

Both dictionaries end with the literal space token (the trained head keeps a space slot that the export YAML omits); `tokens + 1 == classes` holds for both. `src-tauri/src/ocr_onnx.rs::load_v6_charset` accepts these files as-is (it trims only `\r`, rejects blanks and duplicates).

### Bench evidence

`temp/bench_tiny.log`, `temp/bench_small.log`, `temp/bench_dbg.log` (crop dump run), `temp/badge_cmp.png` (clipped vs clean badge crops).

## 2. Baseline numbers (in-sample, do not regress)

| | tiny | small |
|---|---|---|
| train best acc (same 50 crops) | 0.875 @ epoch 8 | 0.979 @ epoch 8 |
| exact cards | 8/23 | 8/23 |
| detected | 24 (one card is a misread `IDENTIFICATION/CURRENCY` header) | 23 |
| name mismatch | 1 | 0 |
| count mismatch | 15 | 15 |
| `CE2.png` (10 slots, 160/297) | pass | pass |
| `ratio.png` | fail | fail |
| median ms ihave / CE2 / ratio | 596 / 5864 / 153 | 2226 / 14683 / 534 |
| peak working set | 745 MB | 1.20 GB |

Small's mid-training epochs collapse (acc 0.48–0.62) before recovering to 0.979 at epoch 8 — LR `1e-4` with only 7 steps per epoch is unstable. Informational, not a blocker.

## 3. Issues, in priority order

### I1 — Badge crop clips the digits (blocks any tier choice)

`src-tauri/src/exchange_parser.rs`:

- `:923-925` — `qty_crop_w = round(col_w*0.132)`, `qty_crop_h = round(h*0.017)`, `badge_up_off = h*0.005`
- `:980` — `badge_top = round(name_top - badge_up_off)`
- `:982-984` — crop, `mask_white_stack_digits`, `recognize_stack_count`
- `:1000` — fallback `(1, (avg_conf*0.72).min(0.65))` when the badge pass returns `None`

For `ihave.jpg` (2560×1440, `col_w` 307): the crop is 41×24 at `y = name_top - 7`. The training crop was 42×18 anchored at the **card tile top** from the CSV row table. Runtime anchors at the **DBNet text-box top**, which moves a few px per card with ascender/descender height, and the 24 px window is too tight to absorb it.

Evidence (dumped raw crops, bright-content bbox in px):

| card | bbox y | result |
|---|---|---|
| Orb of Augmentation (2) | 0..23, flush to top | `None` → fallback 1 |
| Greater Regal Orb (2) | 0..23, flush to top | `None` → fallback 1 |
| Greater Orb of Augmentation (24) | 3..23 | 24 |
| Blacksmith's Whetstone (4) | 3..23 | 4 |

Same glyph `2` decodes on card 02 and fails on 00/06/16 — alignment, not weights. Every `x1 (0.65)` line in the bench output is this fallback: 14 of the 15 count mismatches.

Fix: widen upward, e.g. `badge_top = round(name_top - h*0.012)` with `qty_crop_h = round(h*0.026)`. `mask_white_stack_digits` already upscales the crop (41×24 → 53×36), so vertical margin is free. Verify by re-running the tier benchmark; acceptance is zero `None` badges on `ihave.jpg`.

### I2 — A lost decimal silently becomes a 100× ratio

`src-tauri/src/ocr_onnx.rs:872` parses rows with `([<>])?\s*(\d+(?:\.\d+)?)\s*:\s*(\d+(?:\.\d+)?)`; `:883-891` derive `is_tail` from the prefix and `stock` from the digits after the match. Small read the competing row as `1:10850` (missing `.`), which parses cleanly as `10850` — no gate complains, the value is just 100× wrong.

Fix: reject implausible tiers. Cheapest rule: a row whose `right` (or `left`) exceeds ~10× the median magnitude of the other rows in the same book, or whose matched text contained no `.` while its neighbours did, is dropped instead of stored.

### I3 — Punctuation is out of distribution for both fine-tunes

The 50 training labels contain letters, spaces, digits and apostrophes — **no `.` and no `:`**. Decimal and separator decoding rests on the pretrained prior. That is why tiny misreads digits (`109.17`, stock 6) and small drops the separator (`10850`) on the same tooltip.

Options, cheapest first: (a) accept it and fix I2 so a bad row is rejected rather than trusted; (b) add ratio-tooltip line crops to the training set; (c) lower the LR so the prior is disturbed less.

### I4 — Selection gate cannot run

`tools/wallet_ocr.py select` writes `temp/wocr/winner.json` only when both reports are valid and at least one tier passes both fixture gates. Neither does, so it prints both rows and refuses. Ranking is: both gates pass → highest exact hits → tiny wins ties. Not reachable until I1/I2 land.

### I5 — Benchmark reporting flaw (cosmetic, but misleading)

`extraCards = detected - exact`, so it double counts count and name mismatches. Tiny's 16 is really 1 extra card + 15 non-exact. Either rename the JSON field or compute real extras against the expected multiset.

### I6 — Build cost and memory limits on this workstation

- The release test binary needs the full workspace; cold build ~23 min at `-j 1`.
- Release link previously died twice with commit-charge errors (`os error 1453`, then `1450` + an 8 KB allocation failure) while the pagefile was small. Freeing disk and retrying at `-j 1` worked; nothing in the profile was changed. If it recurs: `cargo clean`, free >10 GB on `D:`, and keep `-j 1`.
- Pagefile is system-managed (~2.4 GB at last check) on a 12 GB box; do not run training and a release build at the same time.

### I7 — Training run has already eaten disk once

Per-epoch checkpoints are ~10× the final model (small tier: ~1 GB per save). `save_epoch_step` is now `100` so only `best_accuracy` survives. If disk fills again, `rm -rf temp/wocr/*/train/iter_epoch_*`.

## 4. Fixes already applied to `tools/wallet_ocr.py` this session

Keep them; each was a real failure:

1. `crop.size[0]/[1]` instead of `crop.width()` (Pillow 13: attributes, not methods).
2. One `-o` argument followed by all overrides. `ArgsParser` declares `-o` with `nargs='+'`; repeating `-o` keeps only the last group, so overrides were silently dropped (`Global.use_gpu` stayed `true` and training crashed on `ParallelEnv`).
3. `Train.sampler.first_bs=8`, not `batch_size`; no `Train.sampler.shuffle` (not a kwarg of `MultiScaleSampler`).
4. No `Global.use_space_char=false` override — changing it breaks pretrained head shapes. The space slot is recovered from the ONNX class count instead: append `" "` when `classes == tokens + 2`.
5. `Global.save_epoch_step=100` (no intermediates — see I7).
6. Resume: if `<work>/<tier>/train/best_accuracy.pdparams` exists, skip training and go straight to export. Retraining a tier means deleting that file.
7. `paddle2onnx` is invoked via `shutil.which("paddle2onnx")` or the interpreter's sibling `paddle2onnx.exe` — it is not on `PATH`.
8. `setuptools` must be installed for `paddle.utils` to import on 3.11.

## 5. Commands

```bash
# dataset from the fixture (idempotent)
temp/venv-ocr/Scripts/python.exe tools/wallet_ocr.py prepare --work temp/wocr

# train + export both tiers (reuses finished tiers, see §4.6)
temp/venv-ocr/Scripts/python.exe tools/wallet_ocr.py train \
  --work temp/wocr --paddleocr temp/PaddleOCR --stock-v6 temp/wocr/stock

# one tier's benchmark (release build must exist; -j before the --)
HW_OCR_BUNDLE="D:/personal/hideout-warrior/temp/wocr/tiny" \
  cargo test -j 1 --release --manifest-path src-tauri/Cargo.toml \
  --test fixtures_scenario benchmark_wallet_ocr_v6 -- --ignored --exact --nocapture

# both tiers, gate, winner.json
temp/venv-ocr/Scripts/python.exe tools/wallet_ocr.py select --work temp/wocr
```

Static check used in this environment: `cargo check --manifest-path src-tauri/Cargo.toml --tests`.

## 6. Definition of done for this checkpoint

1. `ihave.jpg`: zero `None` badge reads (no `x1 (0.65)` lines) and exact cards ≥ 20/23 for the chosen tier.
2. `ratio.png`: both rows correct for at least one tier; a lost decimal must not produce a stored tier (I2).
3. `CE2.png`: unchanged pass (10 slots, 160/297).
4. `select` writes `temp/wocr/winner.json` with `tier`, `bundle` and SHA-256 of `det.onnx`, `rec.onnx`, `dict.txt`.
5. Only then the cutover: verify hashes, copy the three files to `src-tauri/models/`, point `resolve_models_dir` / `OcrEngine::load` / `load_embedded` at the v6 bundle, replace the v4 `include_bytes!` + CI RapidOCR staging in `.github/workflows/build.yml` with existence checks for the three committed files, and delete the v4 loader.
6. After cutover only: `cargo check --features custom-protocol,embed-models` plus `tsc --noEmit`.

## 7. Moving the pipeline to another project

### Copy these (≈ 420 MB with checkpoints, 62 MB without)

| path | size | why |
|---|---|---|
| `tools/wallet_ocr.py` | 21 KB | whole pipeline; constants in §7.3 must change |
| `tests/fixtures/ihave.csv`, `tests/fixtures/ihave.jpg` | small | the only training/benchmark fixture |
| `temp/wocr/dataset/` | 407 KB | skips `prepare` (regenerable from the two files above) |
| `temp/wocr/stock/` | 12 MB | stock det ONNX per tier, avoids the HF download |
| `temp/wocr/checkpoints/` | 188 MB | pretrained rec weights, avoids a 190 MB re-download |
| `temp/wocr/{tiny,small}/{det.onnx,rec.onnx,dict.txt}` | 6.3 MB + 30.4 MB | the trained bundles |
| `temp/wocr/{tiny,small}/train/best_accuracy.pdparams` + `train/config.yml` | 71 MB + 120 MB | re-export without retraining |
| `temp/wocr/{tiny,small}/export/` | 4.4 MB + 21 MB | optional; only to re-run `paddle2onnx` without a paddle export |

### Do not copy

| path | size | reason |
|---|---|---|
| `temp/venv-ocr/` | 801 MB | `pyvenv.cfg` and every `Scripts/*.exe` bake the absolute venv path; `paddle2onnx.exe` breaks after the move. Recreate, wheels are in uv's cache |
| `temp/PaddleOCR/` | 230 MB | plain git clone at the pinned SHA |
| `temp/wocr/*/train/{*.pdopt,*.states,latest.*,best_model/,iter_epoch_*}` | ~1.6 GB | optimizer state; `best_accuracy.pdparams` alone re-exports |
| `src-tauri/target/` | GB | build cache |
| `temp/bench_*.log`, `temp/badge_*`, `temp/wocr_crops_check.png` | small | evidence for this checkpoint only |

Rebuild the venv (machine path can be fixed and shared across projects):

```bash
uv venv --python 3.11 temp/venv-ocr
uv pip install --python temp/venv-ocr/Scripts/python.exe paddlepaddle==3.1.0 paddle2onnx onnx setuptools
uv pip install --python temp/venv-ocr/Scripts/python.exe -r temp/PaddleOCR/requirements.txt
```

### Code that must change for a different fixture or project

In `tools/wallet_ocr.py`:

- `:26-40` — `PREVIEW_W/H`, `IMAGE_W/H`, `COL_X`, `ROW_Y`, `ROW_COUNTS`, `BADGE_W/H`, `NAME_H`, `NAME_SPLIT_Y`
- `:43-48` — `TWO_LINE_NAMES`
- `:50` — `CSV_HEADER`
- `:58` — `BENCH_TEST`
- `:474-479` — hardcoded `--manifest-path src-tauri/Cargo.toml` and `--test fixtures_scenario` in `run_benchmark` (`--repo-root` is already a flag)
- `select` gates read `ce2Pass`, `ratioPass`, `exactHits`, `expectedCards`, `detectedCards` from `HW_OCR_RESULT` — keep those keys or edit `valid_report`

In the new project's Rust test, the benchmark must emit one line:

```text
HW_OCR_RESULT {"ce2Pass":bool,"ratioPass":bool,"exactHits":int,"expectedCards":int,
               "detectedCards":int,"medianMs":{...},"peakWorkingSetBytes":int,"bundleBytes":int}
```

`medianMs`, `peakWorkingSetBytes`, `bundleBytes` are informational; the first five drive the gate.

Runtime pieces the bundles depend on (port if the new project has no PP-OCRv6 path yet): `src-tauri/src/ocr_onnx.rs` (`load_v6`, `load_v6_charset`, `recognize_stack_count`, `token_mask`, `parse_order_book`), `src-tauri/src/exchange_parser.rs` badge crop, `src-tauri/src/capture.rs::mask_white_stack_digits`.

## 8. Out of scope / do not touch

- Do not ship an untrained or stock recognizer as a substitute.
- Do not weaken the fixture gates to unblock selection.
- Training is in-sample on one screenshot per gate; these numbers are not generalization evidence, and nothing here should be described as an accuracy guarantee.
- `.gitignore` and the user's local v4 model binaries are not part of this work.
