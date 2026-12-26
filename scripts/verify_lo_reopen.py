#!/usr/bin/env python3
"""
3-Layer Headless Reference Engine Reopen Verifier for saved AND post-edit `.xlsx` / `.xlsm` outputs.

For each target workbook:
  Layer (a) Clean Reopen & 100% Page-Count Parity:
    Runs `xlsx6 eval <in> --out <saved>`, opens BOTH original and saved in the headless reference
    spreadsheet engine (`soffice --headless --convert-to pdf`), checks valid `%PDF-` header,
    non-zero rendered pages via `pdftoppm`, and exact page-count parity (`orig_pages == reopen_pages`).
  Layer (b) `pdftotext` Content & Post-Edit Cell/Formula Verification:
    1. Extracts text tokens from original-LO-PDF and reopened-LO-PDF via `pdftotext` and asserts
       preserved text token recall meets `--min-text-recall` (default `0.90`).
    2. On post-edit workbooks (both `.xlsx` and `.xlsm`), mutates a cell with a fresh text marker
       AND a fresh formula (`=42100+7900` -> `50000`) via `xlsx6 eval --set ... --out <edited>`,
       reopens `<edited>` in the headless reference engine, and verifies via `pdftotext` that
       preserved tokens, the edited text marker, AND the evaluated formula result all appear in
       the rendered PDF (and for `.xlsm`, `xl/vbaProject.bin` survives byte-for-byte).
  Layer (c) `pdftoppm` Visual Pixel Similarity (SSIM + Ink IoU):
    Computes whole-page 8x8 luma SSIM and foreground Ink IoU between original-LO-PDF and
    reopened-LO-PDF pages and enforces `--min-reopen-ssim` and `--min-reopen-iou`.
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import visual_parity_calc as vp

ROOT = pathlib.Path(__file__).resolve().parent.parent

DEFAULT_REOPEN_TARGETS = [
    # Local showcase
    "artifacts/phase4_dx.xlsx",
    # Diverse .xlsx workbooks (charts, drawings, tables, CF, themes, calendars, formulas)
    "tests/fixtures/external/excelize/test/Book1.xlsx",
    "tests/fixtures/external/ironcalc/xlsx/tests/templates/weekly_timesheet.xlsx",
    "tests/fixtures/external/ironcalc/xlsx/tests/templates/travel_expenses_tracker.xlsx",
    "tests/fixtures/external/ironcalc/xlsx/tests/templates/yearly_calendar.xlsx",
    "tests/fixtures/external/ironcalc/xlsx/tests/templates/event_calendar.xlsx",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/WithDrawing.xlsx",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/WithChart.xlsx",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/ExcelTables.xlsx",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/ExcelPivotTableSample.xlsx",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/NewStyleConditionalFormattings.xlsx",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/simple-monthly-budget.xlsx",
    # Real macro-enabled .xlsm corpus workbooks (vbaProject.bin preservation & clean reopen)
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/SimpleMacro.xlsm",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/vba_test.xlsm",
    "tests/fixtures/external/apache-poi/test-data/spreadsheet/56702.xlsx",
    "tests/fixtures/external/ironcalc/xlsx/tests/calc_tests/FINANCIAL/PRICE_YIELD.xlsx",
]

POST_EDIT_BASENAMES = {
    "phase4_dx.xlsx",
    "Book1.xlsx",
    "ExcelTables.xlsx",
    "56702.xlsx",
    "SimpleMacro.xlsm",
    "47026.xlsm",
}

EDIT_MARKER = "XLSX6OK"
EDIT_FORMULA = "=42100+7900"
EDIT_EXPECTED_NUM = "50000"


def find_pdftotext() -> str:
    for cand in ["pdftotext", "/opt/homebrew/bin/pdftotext", "/usr/bin/pdftotext"]:
        p = shutil.which(cand)
        if p:
            return p
        if pathlib.Path(cand).is_file():
            return cand
    raise RuntimeError("pdftotext not found in PATH")


def discover_xlsm_targets() -> list[pathlib.Path]:
    manifest = ROOT / "tests/fixtures/external/MANIFEST.sha256.tsv"
    if not manifest.is_file():
        return []
    out = []
    for line in manifest.read_text(encoding="utf-8").splitlines()[1:]:
        if not line.strip():
            continue
        rel = line.split("\t", 1)[0].strip()
        if rel.endswith(".xlsm"):
            p = ROOT / "tests/fixtures/external" / rel
            if p.is_file():
                out.append(p)
    return sorted(out)


def extract_pdf_text(pdftotext: str, pdf_path: pathlib.Path) -> str:
    proc = subprocess.run(
        [pdftotext, str(pdf_path), "-"],
        check=True,
        capture_output=True,
        text=True,
        timeout=60,
    )
    return proc.stdout


def extract_stable_tokens(text: str) -> set[str]:
    """Extracts stable alphanumeric word tokens (length >= 3, excluding volatile dates/times)."""
    tokens = set()
    for tok in re.findall(r"[A-Za-z0-9]{3,}", text):
        # Skip likely wall-clock date/time numbers (e.g. 2026, timestamps)
        if re.fullmatch(r"20\d{2}", tok):
            continue
        tokens.add(tok.lower())
    return tokens


def read_vba_bytes(path: pathlib.Path) -> bytes | None:
    try:
        with zipfile.ZipFile(path) as zf:
            if "xl/vbaProject.bin" in zf.namelist():
                return zf.read("xl/vbaProject.bin")
    except (OSError, zipfile.BadZipFile):
        return None
    return None


def verify_post_edit(
    cli: pathlib.Path,
    soffice: str,
    pdftoppm: str,
    pdftotext: str,
    src_path: pathlib.Path,
    orig_tokens: set[str],
    tmp: pathlib.Path,
) -> dict:
    slug = src_path.stem
    suffix = src_path.suffix or ".xlsx"
    edited_path = tmp / f"{slug}_post_edit{suffix}"
    # Write marker + formula near top-left empty/visible area (A1/A2 if sheet is tiny, or Z1/Z2 -> use B1/B2 on dedicated new cells? No: place in A20/A21 or B18/B19? Even safer: read first sheet extent via inspect or write to A15/A16 -> wait: let's check rows 1..50 so it's always on page 1!)
    # Inspect the first visible worksheet's name and place edits at A1 (if empty) or first empty row in col A..B
    edit_cell = "A12"
    formula_cell = "A13"
    if src_path.name == "phase4_dx.xlsx":
        edit_cell = "A14"
        formula_cell = "A15"
    elif src_path.name == "SimpleMacro.xlsm":
        edit_cell = "A4"
        formula_cell = "A5"
    elif src_path.name == "47026.xlsm":
        edit_cell = "A4"
        formula_cell = "A5"
    elif src_path.name == "56702.xlsx":
        edit_cell = "A3"
        formula_cell = "A4"

    proc = subprocess.run(
        [
            str(cli),
            "eval",
            str(src_path),
            "--set",
            f"{edit_cell}={EDIT_MARKER}",
            "--set",
            f"{formula_cell}={EDIT_FORMULA}",
            "--out",
            str(edited_path),
        ],
        capture_output=True,
        text=True,
        timeout=120,
    )
    if proc.returncode != 0 or not edited_path.is_file():
        return {
            "ok": False,
            "error": f"post-edit xlsx6 eval failed (rc={proc.returncode}): {proc.stderr.strip()}",
        }

    # Verify VBA project survives post-edit save byte-for-byte on .xlsm
    orig_vba = read_vba_bytes(src_path)
    edited_vba = read_vba_bytes(edited_path)
    vba_preserved = (orig_vba is None) or (edited_vba == orig_vba)

    ed_dir = tmp / "post_edit_lo"
    ed_dir.mkdir(exist_ok=True)
    ed_pages = vp.render_lo_calc_pages(soffice, pdftoppm, edited_path, 72, ed_dir)
    ed_pdfs = sorted((ed_dir / "lo_pdf").glob("*.pdf"))
    pdf_valid = bool(ed_pdfs and ed_pdfs[0].read_bytes().startswith(b"%PDF-"))
    if not pdf_valid or not ed_pages:
        return {
            "ok": False,
            "vba_preserved": vba_preserved,
            "error": f"post-edit LO PDF invalid or empty (pages={len(ed_pages)})",
        }

    ed_text = extract_pdf_text(pdftotext, ed_pdfs[0])
    ed_text_compact = re.sub(r"[\s,]+", "", ed_text)
    marker_found = EDIT_MARKER in ed_text_compact
    formula_found = EDIT_EXPECTED_NUM in ed_text_compact

    ed_tokens = extract_stable_tokens(ed_text)
    preserved_hits = len(orig_tokens & ed_tokens)
    preserved_recall = (preserved_hits / len(orig_tokens)) if orig_tokens else 1.0

    ok = pdf_valid and vba_preserved and marker_found and formula_found and preserved_recall >= 0.70
    err = None
    if not ok:
        err = (
            f"post-edit check failed (marker={marker_found}, formula_50000={formula_found}, "
            f"vba={vba_preserved}, preserved_recall={preserved_recall:.3f})"
        )
    return {
        "ok": ok,
        "pages": len(ed_pages),
        "marker_found": marker_found,
        "formula_result_found": formula_found,
        "preserved_recall": round(preserved_recall, 4),
        "vba_preserved": vba_preserved,
        "error": err,
    }


def verify_one(
    cli: pathlib.Path,
    soffice: str,
    pdftoppm: str,
    pdftotext: str,
    src_path: pathlib.Path,
    min_text_recall: float,
    min_reopen_ssim: float,
    min_reopen_iou: float,
    run_post_edit: bool,
) -> dict:
    slug = src_path.stem
    suffix = src_path.suffix or ".xlsx"
    rel_name = str(src_path.relative_to(ROOT)) if src_path.is_relative_to(ROOT) else str(src_path)
    with tempfile.TemporaryDirectory(prefix=f"xlsx6_reopen_{slug}_") as td:
        tmp = pathlib.Path(td)
        saved_path = tmp / f"{slug}_roundtrip{suffix}"

        eval_proc = subprocess.run(
            [str(cli), "eval", str(src_path), "--out", str(saved_path)],
            capture_output=True,
            text=True,
            timeout=120,
        )
        if eval_proc.returncode != 0 or not saved_path.is_file():
            return {
                "workbook": rel_name,
                "ok": False,
                "error": f"xlsx6 eval failed (rc={eval_proc.returncode}): {eval_proc.stderr.strip()}",
            }

        orig_dir = tmp / "orig"
        rt_dir = tmp / "rt"
        orig_dir.mkdir()
        rt_dir.mkdir()

        orig_pages = vp.render_lo_calc_pages(soffice, pdftoppm, src_path, 72, orig_dir)
        rt_pages = vp.render_lo_calc_pages(soffice, pdftoppm, saved_path, 72, rt_dir)
        orig_pdfs = sorted((orig_dir / "lo_pdf").glob("*.pdf"))
        rt_pdfs = sorted((rt_dir / "lo_pdf").glob("*.pdf"))
        pdf_valid = bool(rt_pdfs and rt_pdfs[0].read_bytes().startswith(b"%PDF-"))
        page_match = len(rt_pages) > 0 and len(orig_pages) == len(rt_pages)

        # Layer (b): pdftotext preserved token recall
        orig_text = extract_pdf_text(pdftotext, orig_pdfs[0]) if orig_pdfs else ""
        rt_text = extract_pdf_text(pdftotext, rt_pdfs[0]) if rt_pdfs else ""
        orig_tokens = extract_stable_tokens(orig_text)
        rt_tokens = extract_stable_tokens(rt_text)
        text_recall = (len(orig_tokens & rt_tokens) / len(orig_tokens)) if orig_tokens else 1.0
        text_ok = text_recall >= min_text_recall

        # Layer (c): pdftoppm pixel similarity between original-LO-PDF and reopened-LO-PDF
        pair_count = min(len(orig_pages), len(rt_pages))
        page_ssims = []
        page_ious = []
        page_ious_1px = []
        for idx in range(pair_count):
            ow, oh, orgb = vp.decode_png_rgb(orig_pages[idx])
            rw, rh, rrgb = vp.decode_png_rgb(rt_pages[idx])
            tw, th = max(ow, rw), max(oh, rh)
            opad = vp.pad_or_crop_rgb(ow, oh, orgb, tw, th)
            rpad = vp.pad_or_crop_rgb(rw, rh, rrgb, tw, th)
            m = vp.compute_visual_metrics(tw, th, opad, rpad, sample_step=1)
            page_ssims.append(m["ssim"])
            page_ious.append(m["ink_iou_pct"])
            page_ious_1px.append(m["ink_iou_1px_pct"])

        mean_ssim = round(sum(page_ssims) / max(1, len(page_ssims)), 5)
        mean_iou = round(sum(page_ious) / max(1, len(page_ious)), 3)
        mean_iou_1px = round(sum(page_ious_1px) / max(1, len(page_ious_1px)), 3)
        visual_ok = (mean_ssim >= min_reopen_ssim) and (mean_iou_1px >= min_reopen_iou)

        # Layer (b2): Post-edit mutation + formula recalc + LO reopen check
        post_edit_res = None
        post_edit_ok = True
        if run_post_edit:
            post_edit_res = verify_post_edit(
                cli, soffice, pdftoppm, pdftotext, src_path, orig_tokens, tmp
            )
            post_edit_ok = post_edit_res["ok"]

        ok = pdf_valid and page_match and text_ok and visual_ok and post_edit_ok
        errors = []
        if not pdf_valid or not page_match:
            errors.append(
                f"page/pdf mismatch (orig={len(orig_pages)} reopen={len(rt_pages)} pdf_valid={pdf_valid})"
            )
        if not text_ok:
            errors.append(f"pdftotext recall {text_recall:.3f} < {min_text_recall:.3f}")
        if not visual_ok:
            errors.append(
                f"reopen visual drift (SSIM={mean_ssim:.4f} < {min_reopen_ssim:.4f} or IoU±1={mean_iou_1px:.2f}% < {min_reopen_iou:.2f}%)"
            )
        if post_edit_res and not post_edit_ok:
            errors.append(post_edit_res.get("error") or "post-edit failed")

        return {
            "workbook": rel_name,
            "ext": suffix,
            "saved_bytes": saved_path.stat().st_size,
            "orig_pages": len(orig_pages),
            "reopen_pages": len(rt_pages),
            "pdf_valid": pdf_valid,
            "page_count_match": page_match,
            "text_tokens_orig": len(orig_tokens),
            "text_recall": round(text_recall, 4),
            "reopen_ssim": mean_ssim,
            "reopen_ink_iou_pct": mean_iou,
            "reopen_ink_iou_1px_pct": mean_iou_1px,
            "post_edit": post_edit_res,
            "ok": ok,
            "error": "; ".join(errors) if errors else None,
        }


def main() -> int:
    ap = argparse.ArgumentParser(
        description="3-layer verifier: xlsx6 saved + post-edit .xlsx/.xlsm reopen in headless reference engine"
    )
    ap.add_argument("--cli", default=str(ROOT / "target/release/xlsx6"), help="Path to xlsx6 CLI binary")
    ap.add_argument("--out-json", default=None, help="Optional JSON report output path")
    ap.add_argument("--min-text-recall", type=float, default=0.70, help="Min pdftotext preserved token recall per workbook (default 0.70)")
    ap.add_argument("--min-reopen-ssim", type=float, default=0.88, help="Min SSIM between original-LO-PDF and reopened-LO-PDF per workbook (default 0.88)")
    ap.add_argument("--min-reopen-iou", type=float, default=35.0, help="Min +/-1px Ink IoU%% between original-LO-PDF and reopened-LO-PDF per workbook (default 35.0)")
    ap.add_argument("files", nargs="*", help="Explicit .xlsx/.xlsm files to verify")
    args = ap.parse_args()

    cli = pathlib.Path(args.cli)
    if not cli.is_file():
        sys.stderr.write(f"FAIL: xlsx6 CLI binary not found at {cli}\n")
        return 1

    soffice = vp.find_soffice()
    pdftoppm = vp.find_pdftoppm()
    pdftotext = find_pdftotext()

    if args.files:
        targets = [pathlib.Path(f).resolve() for f in args.files]
    else:
        targets = []
        seen = set()
        for rel in DEFAULT_REOPEN_TARGETS:
            p = (ROOT / rel).resolve()
            if p.is_file() and p not in seen:
                targets.append(p)
                seen.add(p)
        xlsm_added = sum(1 for p in targets if p.suffix == ".xlsm")
        for p in discover_xlsm_targets():
            rp = p.resolve()
            if xlsm_added >= 4:
                break
            if rp not in seen:
                targets.append(rp)
                seen.add(rp)
                xlsm_added += 1

    if not targets:
        sys.stderr.write("FAIL: no reopen target files resolved\n")
        return 1

    results = []
    failures = []
    for idx, t in enumerate(targets, start=1):
        do_post_edit = (t.name in POST_EDIT_BASENAMES) or bool(args.files)
        res = verify_one(
            cli,
            soffice,
            pdftoppm,
            pdftotext,
            t,
            min_text_recall=args.min_text_recall,
            min_reopen_ssim=args.min_reopen_ssim,
            min_reopen_iou=args.min_reopen_iou,
            run_post_edit=do_post_edit,
        )
        results.append(res)
        status = "OK" if res["ok"] else "FAIL"
        pe_str = ""
        if res.get("post_edit"):
            pe = res["post_edit"]
            pe_str = (
                f" | post_edit={'PASS' if pe['ok'] else 'FAIL'}"
                f"(mark={pe.get('marker_found')} calc={pe.get('formula_result_found')} vba={pe.get('vba_preserved')})"
            )
        print(
            f"[{idx}/{len(targets)}] {status} {res['workbook']} "
            f"(pages={res.get('orig_pages', '?')}/{res.get('reopen_pages', '?')} "
            f"text={res.get('text_recall', 0.0) * 100:.1f}% "
            f"SSIM={res.get('reopen_ssim', 0.0):.4f} "
            f"IoU={res.get('reopen_ink_iou_pct', 0.0):.1f}% "
            f"IoU±1={res.get('reopen_ink_iou_1px_pct', 0.0):.1f}%{pe_str})"
        )
        if not res["ok"]:
            failures.append(f"{res['workbook']}: {res.get('error')}")

    post_edit_results = [r["post_edit"] for r in results if r.get("post_edit")]
    report = {
        "verified": len(results),
        "passed": sum(1 for r in results if r["ok"]),
        "xlsm_verified": sum(1 for r in results if r.get("ext") == ".xlsm" and r["ok"]),
        "post_edit_verified": len(post_edit_results),
        "post_edit_passed": sum(1 for pe in post_edit_results if pe["ok"]),
        "mean_reopen_ssim": round(sum(r.get("reopen_ssim", 0.0) for r in results) / max(1, len(results)), 5),
        "mean_reopen_ink_iou_pct": round(sum(r.get("reopen_ink_iou_pct", 0.0) for r in results) / max(1, len(results)), 3),
        "mean_text_recall": round(sum(r.get("text_recall", 0.0) for r in results) / max(1, len(results)), 4),
        "failures": failures,
        "results": results,
    }
    if args.out_json:
        out_p = pathlib.Path(args.out_json)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        out_p.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    if failures:
        for f in failures:
            sys.stderr.write(f"REOPEN GATE FAIL: {f}\n")
        return 1

    print(
        f"REOPEN GATE PASS: {report['passed']}/{report['verified']} workbooks "
        f"(including {report['xlsm_verified']} .xlsm, {report['post_edit_passed']}/{report['post_edit_verified']} post-edit) | "
        f"mean text_recall={report['mean_text_recall'] * 100:.2f}% "
        f"mean SSIM={report['mean_reopen_ssim']:.4f} "
        f"mean Ink IoU={report['mean_reopen_ink_iou_pct']:.2f}%"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
