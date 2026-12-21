"""I Have wallet OCR fixture preparation, PP-OCRv6 fine-tuning and tier selection.

prepare : transcribe tests/fixtures/ihave.csv + ihave.jpg into Paddle recognition crops/labels.
train   : fine-tune PP-OCRv6 tiny and small recognizers (in-sample, fixture only) and export
          runtime-ready ONNX bundles {det.onnx, rec.onnx, dict.txt} per tier.
select  : run the ignored Rust benchmark for both bundles, gate on the CE2/ratio fixtures and
          write winner.json.

Runtime models are compared by src-tauri/tests/fixtures_scenario.rs, never here.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

PREVIEW_W = 1568
PREVIEW_H = 882
IMAGE_W = 2560
IMAGE_H = 1440

COL_X = (330, 512, 694)
ROW_Y = (146, 185, 224, 263, 302, 368, 434, 500, 539, 605, 671)
ROW_COUNTS = (3, 3, 3, 3, 1, 1, 2, 3, 2, 1, 1)

BADGE_W = 26
BADGE_H = 11
NAME_X0 = 32
NAME_X1 = 174
NAME_H = 32
NAME_SPLIT_Y = 16

# Visible line breaks in the fixture; the name crop is split at NAME_SPLIT_Y.
TWO_LINE_NAMES = {
    "Greater Orb of Augmentation": ("Greater Orb of", "Augmentation"),
    "Perfect Orb of Augmentation": ("Perfect Orb of", "Augmentation"),
    "Greater Orb of Transmutation": ("Greater Orb of", "Transmutation"),
    "Blacksmith's Whetstone": ("Blacksmith's", "Whetstone"),
}

CSV_HEADER = ["index", "name", "amount"]

PADDLEOCR_REV = "5cf92330404ea5860077b488557bdce2268e980e"
PRETRAINED_URL = (
    "https://paddle-model-ecology.bj.bcebos.com/paddlex/official_pretrained_model/"
    "PP-OCRv6_{tier}_rec_pretrained.pdparams"
)
TIERS = ("tiny", "small")
BENCH_TEST = "benchmark_wallet_ocr_v6"


def die(msg: str) -> "None":
    sys.exit(f"error: {msg}")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


# ---------------------------------------------------------------- prepare


def mask_white_stack_digits(img):
    """Port of capture::mask_white_stack_digits (runtime badge masking)."""
    from PIL import Image

    w, h = img.size
    pad = 6
    out = Image.new("RGB", (w + pad * 2, h + pad * 2), (0, 0, 0))
    if w == 0 or h == 0:
        return out
    src = img.load()

    def classify(x, y):
        r, g, b = src[x, y][:3]
        chroma = max(r, g, b) - min(r, g, b)
        luma = 0.299 * r + 0.587 * g + 0.114 * b
        if luma >= 185.0 and chroma <= 65:
            return 2
        if luma >= 135.0 and chroma <= 72:
            return 1
        return 0

    grid = [[classify(x, y) for x in range(w)] for y in range(h)]
    dst = out.load()
    for y in range(h):
        for x in range(w):
            if grid[y][x] == 2:
                dst[x + pad, y + pad] = (255, 255, 255)
            elif grid[y][x] == 1:
                touches = False
                for dy in (-1, 0, 1):
                    ny = y + dy
                    if ny < 0 or ny >= h:
                        continue
                    for dx in (-1, 0, 1):
                        if dx == 0 and dy == 0:
                            continue
                        nx = x + dx
                        if 0 <= nx < w and grid[ny][nx] == 2:
                            touches = True
                            break
                    if touches:
                        break
                if touches:
                    dst[x + pad, y + pad] = (210, 210, 210)
    return out


def read_fixture(csv_path: Path) -> list[tuple[int, str, int]]:
    with csv_path.open("r", encoding="utf-8", newline="") as fh:
        reader = csv.reader(fh)
        try:
            header = next(reader)
        except StopIteration:
            die(f"{csv_path}: empty fixture")
        if header != CSV_HEADER:
            die(f"{csv_path}: header must be {','.join(CSV_HEADER)}, got {','.join(header)}")

    rows: list[tuple[int, str, int]] = []
    with csv_path.open("r", encoding="utf-8", newline="") as fh:
        for raw in csv.DictReader(fh):
            index_text = (raw.get("index") or "").strip()
            name = (raw.get("name") or "").strip()
            amount_text = (raw.get("amount") or "").strip()
            if not index_text.isdigit():
                die(f"{csv_path}: bad index {index_text!r}")
            if not name:
                die(f"{csv_path}: row {index_text} has empty name")
            if not re.fullmatch(r"\d+", amount_text):
                die(f"{csv_path}: row {index_text} bad amount {amount_text!r}")
            amount = int(amount_text)
            if amount <= 0:
                die(f"{csv_path}: row {index_text} amount must be nonzero")
            rows.append((int(index_text), name, amount))

    expected = sum(ROW_COUNTS)
    if len(rows) != expected:
        die(f"{csv_path}: expected {expected} rows, got {len(rows)}")
    for want, (index, _, _) in enumerate(rows):
        if index != want:
            die(f"{csv_path}: row indices must be contiguous 0..{expected - 1}; got {index} at position {want}")
    return rows


def card_slots() -> list[tuple[int, int, int]]:
    """(index, preview_x, preview_y) for every occupied card, row-major."""
    slots: list[tuple[int, int, int]] = []
    index = 0
    for row, count in enumerate(ROW_COUNTS):
        for col in range(count):
            slots.append((index, COL_X[col], ROW_Y[row]))
            index += 1
    return slots


def crop_box(x0: int, y0: int, x1: int, y1: int, sx: float, sy: float):
    return (
        round(x0 * sx),
        round(y0 * sy),
        round(x1 * sx),
        round(y1 * sy),
    )


def write_labels(path: Path, lines: list[str]) -> None:
    path.write_text("".join(f"{line}\n" for line in lines), encoding="utf-8")


def cmd_prepare(args) -> None:
    from PIL import Image

    work = Path(args.work).resolve()
    csv_path = Path(args.csv).resolve()
    image_path = Path(args.image).resolve()

    rows = read_fixture(csv_path)
    if not image_path.is_file():
        die(f"{image_path}: missing fixture image")
    with Image.open(image_path) as src:
        img = src.convert("RGB")
    if img.size != (IMAGE_W, IMAGE_H):
        die(f"{image_path}: expected {IMAGE_W}x{IMAGE_H}, got {img.size[0]}x{img.size[1]}")

    slots = card_slots()
    if len(slots) != len(rows):
        die(f"layout has {len(slots)} card slots but fixture has {len(rows)} rows")

    crops_dir = work / "dataset" / "crops"
    crops_dir.mkdir(parents=True, exist_ok=True)
    sx = img.size[0] / PREVIEW_W
    sy = img.size[1] / PREVIEW_H

    labels: list[str] = []
    written: list[str] = []

    def emit(name: str, box, label: str, mask: bool) -> None:
        x0, y0, x1, y1 = box
        if x1 - x0 < 2 or y1 - y0 < 2:
            die(f"{name}: degenerate crop {box}")
        x0 = max(0, min(x0, img.size[0] - 1))
        y0 = max(0, min(y0, img.size[1] - 1))
        x1 = max(x0 + 2, min(x1, img.size[0]))
        y1 = max(y0 + 2, min(y1, img.size[1]))
        crop = img.crop((x0, y0, x1, y1))
        if crop.size[0] < 2 or crop.size[1] < 2:
            die(f"{name}: empty crop")
        if mask:
            crop = mask_white_stack_digits(crop)
        crop.save(crops_dir / name)
        labels.append(f"crops/{name}\t{label}")
        written.append(name)

    for (index, px, py), (_, name, amount) in zip(slots, rows):
        badge = crop_box(px, py, px + BADGE_W, py + BADGE_H, sx, sy)
        emit(f"{index:02d}-badge.png", badge, str(amount), mask=True)

        name_box = crop_box(px + NAME_X0, py, px + NAME_X1, py + NAME_H, sx, sy)
        if name in TWO_LINE_NAMES:
            top_text, bottom_text = TWO_LINE_NAMES[name]
            split_y = round((py + NAME_SPLIT_Y) * sy)
            top = (name_box[0], name_box[1], name_box[2], max(split_y, name_box[1] + 2))
            bottom = (name_box[0], max(split_y, name_box[1] + 2), name_box[2], name_box[3])
            emit(f"{index:02d}-name-top.png", top, top_text, mask=False)
            emit(f"{index:02d}-name-bottom.png", bottom, bottom_text, mask=False)
        else:
            emit(f"{index:02d}-name.png", name_box, name, mask=False)

    write_labels(work / "dataset" / "train.txt", labels)

    badges = sum(1 for n in written if "-badge" in n)
    names = len(written) - badges
    print(f"wrote {len(written)} crops ({badges} badge, {names} name lines) to {crops_dir}")
    print(f"labels: {work / 'dataset' / 'train.txt'}")
    print("Review the CSV and every crop before training.")


# ------------------------------------------------------------------ train


def run(cmd: list[str], cwd: Path, what: str) -> None:
    printable = " ".join(cmd)
    print(f"$ {printable}")
    proc = subprocess.run(cmd, cwd=str(cwd))
    if proc.returncode != 0:
        die(f"{what} failed with exit code {proc.returncode} (cwd {cwd})")


def ensure_pretrained(work: Path, tier: str) -> Path:
    ckpt_dir = work / "checkpoints"
    ckpt_dir.mkdir(parents=True, exist_ok=True)
    target = ckpt_dir / f"PP-OCRv6_{tier}_rec_pretrained.pdparams"
    if target.is_file() and target.stat().st_size > 0:
        return target
    url = PRETRAINED_URL.format(tier=tier)
    print(f"downloading {url}")
    tmp = target.with_suffix(".pdparams.part")
    try:
        with urllib.request.urlopen(url) as resp, tmp.open("wb") as out:
            while True:
                chunk = resp.read(1 << 20)
                if not chunk:
                    break
                out.write(chunk)
    except Exception as exc:  # noqa: BLE001 - report prerequisite failure verbatim
        tmp.unlink(missing_ok=True)
        die(f"{tier}: pretrained download failed: {exc}")
    tmp.replace(target)
    return target


def train_overrides(work: Path, tier: str, pretrained: Path) -> list[str]:
    dataset = work / "dataset"
    out_dir = work / tier / "train"
    label = str(dataset / "train.txt")
    return [
        "Global.use_gpu=false",
        "Global.distributed=false",
        "Global.epoch_num=10",
        "Global.seed=2026",
        # No per-epoch checkpoints: each costs ~10x the final model and only best_accuracy is used.
        "Global.save_epoch_step=100",
        "Global.eval_batch_step=[0, 1]",
        "Global.print_batch_step=10",
        f"Global.save_model_dir={out_dir}",
        f"Global.pretrained_model={pretrained.with_suffix('')}",
        f"Train.dataset.data_dir={dataset}",
        f"Train.dataset.label_file_list=[{label}]",
        f"Eval.dataset.data_dir={dataset}",
        f"Eval.dataset.label_file_list=[{label}]",
        "Train.sampler.first_bs=8",
        "Train.loader.batch_size_per_card=8",
        "Train.loader.drop_last=false",
        "Train.loader.num_workers=0",
        "Eval.loader.batch_size_per_card=8",
        "Eval.loader.drop_last=false",
        "Eval.loader.num_workers=0",
        "Optimizer.lr.name=Cosine",
        "Optimizer.lr.learning_rate=0.0001",
        "Optimizer.lr.warmup_epoch=0",
    ]


def read_character_dict(export_dir: Path) -> list[str]:
    yml_path = export_dir / "inference.yml"
    if not yml_path.is_file():
        die(f"export produced no {yml_path}; cannot serialize the recognizer dictionary")
    import yaml

    doc = yaml.safe_load(yml_path.read_text(encoding="utf-8")) or {}
    post = doc.get("PostProcess") or {}
    chars = post.get("character_dict")
    if not isinstance(chars, list) or not chars:
        die(f"{yml_path}: PostProcess.character_dict missing or empty")
    tokens = [str(tok) for tok in chars]
    if any(tok == "" for tok in tokens):
        die(f"{yml_path}: with a blank character_dict entry")
    if len(set(tokens)) != len(tokens):
        die(f"{yml_path}: character_dict has duplicate entries")
    if post.get("use_space_char") and " " not in tokens:
        tokens.append(" ")
    return tokens


def onnx_class_count(rec_onnx: Path) -> int:
    import onnx

    model = onnx.load(str(rec_onnx))
    dims = model.graph.output[0].type.tensor_type.shape.dim
    if not dims:
        die(f"{rec_onnx}: output has no shape")
    last = dims[-1].dim_value
    if last <= 0:
        die(f"{rec_onnx}: output class dimension is not static ({last})")
    return int(last)


def cmd_train(args) -> None:
    work = Path(args.work).resolve()
    paddleocr = Path(args.paddleocr).resolve()
    stock_v6 = Path(args.stock_v6).resolve()

    train_txt = work / "dataset" / "train.txt"
    if not train_txt.is_file():
        die(f"{train_txt}: run `prepare` first")
    for required in ("tools/train.py", "tools/export_model.py"):
        if not (paddleocr / required).is_file():
            die(f"{paddleocr}: missing {required} (PaddleOCR checkout at revision {PADDLEOCR_REV})")
    try:
        import paddle  # noqa: F401
        import paddle2onnx  # noqa: F401
        import yaml  # noqa: F401
        import onnx  # noqa: F401
    except ImportError as exc:
        die(f"missing Python prerequisite: {exc} (need PaddlePaddle 3.3, PaddleOCR deps, PyYAML, Paddle2ONNX)")

    for tier in TIERS:
        config = paddleocr / "configs" / "rec" / "PP-OCRv6" / f"PP-OCRv6_{tier}_rec.yml"
        if not config.is_file():
            die(f"{tier}: missing upstream config {config}")
        det_src = stock_v6 / f"PP-OCRv6_{tier}_det_onnx" / "inference.onnx"
        if not det_src.is_file():
            die(f"{tier}: missing stock detector {det_src}")

        bundle = work / tier
        bundle.mkdir(parents=True, exist_ok=True)
        pretrained = ensure_pretrained(work, tier)

        best = bundle / "train" / "best_accuracy.pdparams"
        if best.is_file():
            print(f"{tier}: reuse {best}")
        else:
            # One `-o` only: argparse keeps the last group, so repeats drop overrides.
            run(
                [
                    sys.executable,
                    "tools/train.py",
                    "-c",
                    str(config),
                    "-o",
                    *train_overrides(work, tier, pretrained),
                ],
                cwd=paddleocr,
                what=f"{tier} training",
            )
            if not best.is_file():
                die(f"{tier}: training produced no {best}")

        export_dir = bundle / "export"
        run(
            [
                sys.executable,
                "tools/export_model.py",
                "-c",
                str(config),
                "-o",
                f"Global.pretrained_model={best.with_suffix('')}",
                f"Global.save_inference_dir={export_dir}",
            ],
            cwd=paddleocr,
            what=f"{tier} export",
        )

        rec_onnx = bundle / "rec.onnx"
        p2o = shutil.which("paddle2onnx") or str(
            Path(sys.executable).with_name("paddle2onnx.exe")
        )
        run(
            [
                p2o,
                "--model_dir",
                str(export_dir),
                "--model_filename",
                "inference.json",
                "--params_filename",
                "inference.pdiparams",
                "--save_file",
                str(rec_onnx),
                "--opset_version",
                "17",
            ],
            cwd=Path.cwd(),
            what=f"{tier} paddle2onnx export",
        )
        if not rec_onnx.is_file():
            die(f"{tier}: paddle2onnx produced no {rec_onnx}")

        det_dst = bundle / "det.onnx"
        det_dst.write_bytes(det_src.read_bytes())

        tokens = read_character_dict(export_dir)
        classes = onnx_class_count(rec_onnx)
        if classes == len(tokens) + 2 and " " not in tokens:
            # The export yml drops use_space_char; the trained head keeps that slot.
            tokens.append(" ")
        if classes != len(tokens) + 1:
            die(
                f"{tier}: recognizer outputs {classes} classes but dict.txt would carry "
                f"{len(tokens)} tokens (expected tokens + 1 blank)"
            )
        (bundle / "dict.txt").write_text("".join(f"{t}\n" for t in tokens), encoding="utf-8")

        total = sum(p.stat().st_size for p in (det_dst, rec_onnx, bundle / "dict.txt"))
        print(
            f"{tier}: IN-SAMPLE model (trained and evaluated on the same 50 fixture crops). "
            f"bundle {bundle} ({total} bytes, {classes} classes)"
        )

    print("Training done. Run `select --work <DIR>` to compare against the fixture gates.")


# ----------------------------------------------------------------- select


def run_benchmark(bundle: Path, repo_root: Path) -> dict | None:
    env = dict(os.environ)
    env["HW_OCR_BUNDLE"] = str(bundle)
    cmd = [
        "cargo",
        "test",
        "--release",
        "--manifest-path",
        "src-tauri/Cargo.toml",
        "--test",
        "fixtures_scenario",
        BENCH_TEST,
        "--",
        "--ignored",
        "--exact",
        "--nocapture",
    ]
    print(f"$ HW_OCR_BUNDLE={bundle} {' '.join(cmd)}")
    proc = subprocess.run(cmd, cwd=str(repo_root), env=env, capture_output=True, text=True)
    sys.stdout.write(proc.stdout)
    sys.stdout.write(proc.stderr)
    for line in proc.stdout.splitlines():
        if line.startswith("HW_OCR_RESULT "):
            try:
                return json.loads(line[len("HW_OCR_RESULT ") :])
            except json.JSONDecodeError:
                return None
    print(f"no HW_OCR_RESULT line (exit {proc.returncode})")
    return None


def report_wallet_totals(report: dict) -> tuple[int, int, int] | None:
    if all(isinstance(report.get(k), int) for k in ("exactHits", "expectedCards", "detectedCards")):
        return (report["exactHits"], report["expectedCards"], report["detectedCards"])
    images = report.get("walletImages")
    if isinstance(images, list) and images:
        exact = sum(int(img.get("ctcCorrect", 0)) for img in images if isinstance(img, dict))
        expected = sum(int(img.get("expected", 0)) for img in images if isinstance(img, dict))
        detected = sum(int(img.get("detected", 0)) for img in images if isinstance(img, dict))
        return (exact, expected, detected)
    return None


def valid_report(report: dict | None) -> bool:
    if not isinstance(report, dict):
        return False
    if "ce2Pass" not in report or "ratioPass" not in report:
        return False
    return report_wallet_totals(report) is not None


def cmd_select(args) -> None:
    work = Path(args.work).resolve()
    repo_root = Path(args.repo_root).resolve()
    winner_path = work / "winner.json"
    winner_path.unlink(missing_ok=True)

    results: list[dict] = []
    for tier in TIERS:
        bundle = work / tier
        missing = [f for f in ("det.onnx", "rec.onnx", "dict.txt") if not (bundle / f).is_file()]
        if missing:
            print(f"{tier}: missing {', '.join(missing)} in {bundle}; running anyway")
        report = run_benchmark(bundle, repo_root)
        ok = valid_report(report)
        results.append({"tier": tier, "bundle": bundle, "report": report, "valid": ok})
        if ok:
            exact, expected, detected = report_wallet_totals(report)
            print(
                f"{tier}: ce2 {'pass' if report['ce2Pass'] else 'FAIL'} "
                f"ratio {'pass' if report['ratioPass'] else 'FAIL'} "
                f"exact {exact}/{expected} "
                f"(detected {detected})"
            )
            for img in report.get("walletImages", []):
                if isinstance(img, dict):
                    print(
                        f"  - {img.get('label', '?')}: "
                        f"ctc {img.get('ctcCorrect', 0)}/{img.get('expected', 0)} "
                        f"(det {img.get('detected', 0)}, wrong {img.get('ctcIncorrectNonempty', 0)}, "
                        f"missed {img.get('missed', 0)}, extra {img.get('extra', 0)})"
                    )
        else:
            print(f"{tier}: benchmark report unusable")

    eligible = [
        r
        for r in results
        if r["valid"] and r["report"]["ce2Pass"] and r["report"]["ratioPass"]
    ]
    if not eligible:
        print("both candidates failed the mandatory fixture gates; release cutover stays blocked")
        return

    def accuracy(row: dict) -> tuple[int, int]:
        exact, expected, detected = report_wallet_totals(row["report"])
        denom = max(expected, detected, 1)
        return (exact, denom)

    best = eligible[0]
    for row in eligible[1:]:
        hits, denom = accuracy(row)
        best_hits, best_denom = accuracy(best)
        # Cross-multiplied exact-hit comparison; tiny wins ties.
        if hits * best_denom > best_hits * denom:
            best = row

    bundle = best["bundle"]
    manifest = {
        "tier": best["tier"],
        "bundle": str(bundle),
        "sha256": {name: sha256_file(bundle / name) for name in ("det.onnx", "rec.onnx", "dict.txt")},
    }
    winner_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"winner: {best['tier']} -> {winner_path}")
    print(json.dumps(manifest, indent=2))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)

    p_prepare = sub.add_parser("prepare", help="build dataset crops and labels from the fixture")
    p_prepare.add_argument("--work", required=True)
    p_prepare.add_argument("--csv", default="tests/fixtures/ihave.csv")
    p_prepare.add_argument("--image", default="tests/fixtures/ihave.jpg")
    p_prepare.set_defaults(func=cmd_prepare)

    p_train = sub.add_parser("train", help="fine-tune both PP-OCRv6 recognizers and export bundles")
    p_train.add_argument("--work", required=True)
    p_train.add_argument("--paddleocr", required=True)
    p_train.add_argument("--stock-v6", required=True)
    p_train.set_defaults(func=cmd_train)

    p_select = sub.add_parser("select", help="benchmark both bundles and write winner.json")
    p_select.add_argument("--work", required=True)
    p_select.add_argument("--repo-root", default=".")
    p_select.set_defaults(func=cmd_select)

    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
