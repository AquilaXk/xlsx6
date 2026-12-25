#!/usr/bin/env python3
"""
Headless reference engine reopen verifier for saved `.xlsx` and `.xlsm` corpus roundtrip outputs.

For each target workbook:
  1. Runs `xlsx6 eval <in> --out <saved>` to decode, recalculate, and re-serialize OOXML.
  2. Opens BOTH the original workbook and the xlsx6-saved roundtrip workbook in the headless
     reference spreadsheet engine (`soffice --headless --convert-to pdf`) and counts pages via `pdftoppm`.
  3. Verifies Fail-Closed that the saved `.xlsx`/`.xlsm` opens cleanly (exit 0, non-empty valid `%PDF-`
     document, non-zero rendered pages) and matches the original workbook's page count.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys
import tempfile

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


def verify_one(
    cli: pathlib.Path,
    soffice: str,
    pdftoppm: str,
    src_path: pathlib.Path,
) -> dict:
    slug = src_path.stem
    suffix = src_path.suffix or ".xlsx"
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
                "workbook": str(src_path.relative_to(ROOT)) if src_path.is_relative_to(ROOT) else str(src_path),
                "ok": False,
                "error": f"xlsx6 eval failed (rc={eval_proc.returncode}): {eval_proc.stderr.strip()}",
            }

        orig_dir = tmp / "orig"
        rt_dir = tmp / "rt"
        orig_dir.mkdir()
        rt_dir.mkdir()

        orig_pages = vp.render_lo_calc_pages(soffice, pdftoppm, src_path, 72, orig_dir)
        rt_pages = vp.render_lo_calc_pages(soffice, pdftoppm, saved_path, 72, rt_dir)
        rt_pdfs = sorted((rt_dir / "lo_pdf").glob("*.pdf"))
        pdf_valid = bool(rt_pdfs and rt_pdfs[0].read_bytes().startswith(b"%PDF-"))

        ok = pdf_valid and len(rt_pages) > 0 and len(orig_pages) == len(rt_pages)
        return {
            "workbook": str(src_path.relative_to(ROOT)) if src_path.is_relative_to(ROOT) else str(src_path),
            "ext": suffix,
            "saved_bytes": saved_path.stat().st_size,
            "orig_pages": len(orig_pages),
            "reopen_pages": len(rt_pages),
            "pdf_valid": pdf_valid,
            "page_count_match": len(orig_pages) == len(rt_pages),
            "ok": ok,
            "error": None if ok else f"page mismatch or invalid PDF (orig={len(orig_pages)} reopen={len(rt_pages)} pdf_valid={pdf_valid})",
        }


def main() -> int:
    ap = argparse.ArgumentParser(description="Verify xlsx6 saved .xlsx/.xlsm outputs reopen cleanly in headless reference engine")
    ap.add_argument("--cli", default=str(ROOT / "target/release/xlsx6"), help="Path to xlsx6 CLI binary")
    ap.add_argument("--out-json", default=None, help="Optional JSON report output path")
    ap.add_argument("files", nargs="*", help="Explicit .xlsx/.xlsm files to verify")
    args = ap.parse_args()

    cli = pathlib.Path(args.cli)
    if not cli.is_file():
        sys.stderr.write(f"FAIL: xlsx6 CLI binary not found at {cli}\n")
        return 1

    soffice = vp.find_soffice()
    pdftoppm = vp.find_pdftoppm()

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
        # Ensure at least 4 real .xlsm files are included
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
        res = verify_one(cli, soffice, pdftoppm, t)
        results.append(res)
        status = "OK" if res["ok"] else "FAIL"
        print(
            f"[{idx}/{len(targets)}] {status} {res['workbook']} "
            f"(orig_pages={res.get('orig_pages', '?')} reopen_pages={res.get('reopen_pages', '?')} "
            f"bytes={res.get('saved_bytes', 0)})"
        )
        if not res["ok"]:
            failures.append(f"{res['workbook']}: {res.get('error')}")

    report = {
        "verified": len(results),
        "passed": sum(1 for r in results if r["ok"]),
        "xlsm_verified": sum(1 for r in results if r.get("ext") == ".xlsm" and r["ok"]),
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
        f"(including {report['xlsm_verified']} .xlsm) reopened cleanly with 100% page-count parity."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
