#!/usr/bin/env python3
"""
Zero-pip-dependency external differential oracle for xlsx6 workbooks against LibreOffice Calc.

Uses 100% Python standard library (`zipfile`, `xml.etree.ElementTree`, `subprocess`, `tempfile`):
  1. Parses the xlsx6-emitted workbook and extracts all formula cells (`<f>`) and their cached `<v>` values.
  2. Writes a temporary stripped copy with `<v>` removed from every formula cell so LibreOffice Calc
     cannot reuse cached values and must genuinely recalculate every formula from scratch.
  3. Runs `soffice --headless --calc --convert-to xlsx` to produce an independently recalculated workbook.
  4. Compares every formula cell's cached `<v>` value across all worksheets against LibreOffice Calc.
"""

import argparse
import math
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile

NS_MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
NS_REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
NS = {"m": NS_MAIN, "r": NS_REL}

ET.register_namespace("", NS_MAIN)
ET.register_namespace("r", NS_REL)


def find_soffice() -> str:
    candidates = [
        "soffice",
        "/opt/homebrew/bin/soffice",
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
        "libreoffice",
        "/usr/bin/soffice",
        "/usr/bin/libreoffice",
    ]
    for cand in candidates:
        found = shutil.which(cand)
        if found:
            return found
        if pathlib.Path(cand).is_file():
            return cand
    raise RuntimeError("soffice / LibreOffice not found in PATH")


def normalize_sheet_target(target: str) -> str:
    clean = target.lstrip("/")
    if not clean.startswith("xl/"):
        clean = "xl/" + clean
    return clean


def parse_xlsx_cells(path: pathlib.Path) -> dict[str, dict[str, tuple[str | None, str, str | None]]]:
    """Return {sheet_name: {cell_ref: (formula_text_or_none, cell_type, resolved_value_or_none)}}."""
    sheets: dict[str, dict[str, tuple[str | None, str, str | None]]] = {}
    with zipfile.ZipFile(path, "r") as zf:
        names = set(zf.namelist())
        sst: list[str] = []
        if "xl/sharedStrings.xml" in names:
            sst_root = ET.fromstring(zf.read("xl/sharedStrings.xml"))
            for si in sst_root.findall("m:si", NS):
                sst.append("".join(t.text or "" for t in si.iter(f"{{{NS_MAIN}}}t")))

        rels: dict[str, str] = {}
        rels_root = ET.fromstring(zf.read("xl/_rels/workbook.xml.rels"))
        for rel in rels_root:
            rid = rel.attrib.get("Id")
            target = rel.attrib.get("Target")
            if rid and target:
                rels[rid] = target

        wb_root = ET.fromstring(zf.read("xl/workbook.xml"))
        for sh in wb_root.findall(".//m:sheets/m:sheet", NS):
            name = sh.attrib["name"]
            rid = sh.attrib[f"{{{NS_REL}}}id"]
            if rid not in rels:
                raise ValueError(f"Missing relationship {rid} for sheet {name!r} in {path}")
            target = normalize_sheet_target(rels[rid])
            if target not in names:
                raise ValueError(f"Missing worksheet XML {target!r} in {path}")

            sroot = ET.fromstring(zf.read(target))
            cells: dict[str, tuple[str | None, str, str | None]] = {}
            for c in sroot.findall(".//m:sheetData/m:row/m:c", NS):
                ref = c.attrib.get("r")
                if not ref:
                    continue
                ctype = c.attrib.get("t", "n")
                f_el = c.find("m:f", NS)
                v_el = c.find("m:v", NS)
                is_el = c.find("m:is", NS)

                formula = f_el.text if f_el is not None else None
                val: str | None = None
                if ctype == "s" and v_el is not None and v_el.text is not None:
                    idx = int(v_el.text)
                    val = sst[idx] if 0 <= idx < len(sst) else None
                elif ctype == "inlineStr" and is_el is not None:
                    val = "".join(t.text or "" for t in is_el.iter(f"{{{NS_MAIN}}}t"))
                elif v_el is not None:
                    val = v_el.text
                cells[ref] = (formula, ctype, val)
            sheets[name] = cells
    return sheets


def write_stripped_workbook(src: pathlib.Path, dst: pathlib.Path) -> int:
    """Copy workbook to dst with cached <v> removed from all formula cells to force full recalculation."""
    stripped_count = 0
    with zipfile.ZipFile(src, "r") as zin, zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename.startswith("xl/worksheets/") and item.filename.endswith(".xml"):
                root = ET.fromstring(data)
                for c in root.findall(f".//{{{NS_MAIN}}}c"):
                    f_el = c.find(f"{{{NS_MAIN}}}f")
                    v_el = c.find(f"{{{NS_MAIN}}}v")
                    if f_el is not None and v_el is not None:
                        c.remove(v_el)
                        if c.attrib.get("t") in ("str", "b", "e", "s"):
                            del c.attrib["t"]
                        stripped_count += 1
                data = ET.tostring(root, encoding="utf-8", xml_declaration=True)
            zout.writestr(item, data)
    return stripped_count


def parse_float(val: str | None) -> float | None:
    if val is None:
        return None
    try:
        num = float(val)
        return num if math.isfinite(num) else None
    except ValueError:
        return None


def norm_bool(val: str | None) -> str | None:
    if val is None:
        return None
    low = val.strip().lower()
    if low in ("1", "true"):
        return "1"
    if low in ("0", "false"):
        return "0"
    return val


def values_match(
    x6_type: str,
    x6_val: str | None,
    lo_type: str,
    lo_val: str | None,
    abs_tol: float,
    rel_tol: float,
) -> tuple[bool, float]:
    if x6_type == "b" or lo_type == "b":
        return norm_bool(x6_val) == norm_bool(lo_val), 0.0
    if x6_type == "e" or lo_type == "e":
        return (x6_val or "").strip().upper() == (lo_val or "").strip().upper(), 0.0

    fx = parse_float(x6_val)
    fl = parse_float(lo_val)
    if fx is not None and fl is not None and x6_type in ("n", "") and lo_type in ("n", ""):
        diff = abs(fx - fl)
        scale = max(abs(fx), abs(fl), 1.0)
        ok = diff <= abs_tol or diff <= rel_tol * scale
        return ok, diff

    return (x6_val or "") == (lo_val or ""), 0.0


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Zero-pip differential formula oracle comparing xlsx6 cached values against LibreOffice Calc"
    )
    ap.add_argument("workbook", help="Path to xlsx6-emitted .xlsx workbook")
    ap.add_argument("--abs-tol", type=float, default=1e-6, help="Absolute numeric tolerance (default 1e-6)")
    ap.add_argument("--rel-tol", type=float, default=1e-9, help="Relative numeric tolerance (default 1e-9)")
    ap.add_argument("--timeout", type=int, default=60, help="LibreOffice conversion timeout in seconds")
    args = ap.parse_args()

    xlsx_path = pathlib.Path(args.workbook).resolve()
    if not xlsx_path.is_file():
        sys.stderr.write(f"FAIL: workbook not found: {xlsx_path}\n")
        return 1

    soffice = find_soffice()
    x6_sheets = parse_xlsx_cells(xlsx_path)

    with tempfile.TemporaryDirectory(prefix="xlsx6_oracle_") as tmpdir:
        tmp = pathlib.Path(tmpdir)
        stripped_xlsx = tmp / xlsx_path.name
        stripped_count = write_stripped_workbook(xlsx_path, stripped_xlsx)

        lo_profile = tmp / "lo_profile"
        out_dir = tmp / "lo_out"
        out_dir.mkdir(parents=True, exist_ok=True)

        cmd = [
            soffice,
            f"-env:UserInstallation=file://{lo_profile}",
            "--headless",
            "--calc",
            "--convert-to",
            "xlsx",
            "--outdir",
            str(out_dir),
            str(stripped_xlsx),
        ]
        res = subprocess.run(
            cmd,
            env={**os.environ, "HOME": tmpdir, "TMPDIR": tmpdir},
            capture_output=True,
            text=True,
            timeout=args.timeout,
        )
        recalc_xlsx = out_dir / stripped_xlsx.name
        if res.returncode != 0 or not recalc_xlsx.is_file() or recalc_xlsx.stat().st_size == 0:
            sys.stderr.write(f"FAIL: LibreOffice Calc recalculation failed (rc={res.returncode}): {res.stderr}\n")
            return 1

        lo_sheets = parse_xlsx_cells(recalc_xlsx)

    formula_total = 0
    formula_matched = 0
    max_num_delta = 0.0
    mismatches: list[str] = []

    for sheet_name, cells in x6_sheets.items():
        if sheet_name not in lo_sheets:
            mismatches.append(f"Sheet {sheet_name!r} missing in LibreOffice output")
            continue
        lo_cells = lo_sheets[sheet_name]
        for ref, (formula, x6_type, x6_val) in cells.items():
            if formula is None:
                continue
            formula_total += 1
            if ref not in lo_cells:
                mismatches.append(f"{sheet_name}!{ref} (={formula}): missing in LibreOffice output")
                continue
            _lo_f, lo_type, lo_val = lo_cells[ref]
            if lo_val is None:
                mismatches.append(
                    f"{sheet_name}!{ref} (={formula}): LibreOffice produced no value (xlsx6={x6_val!r})"
                )
                continue
            ok, delta = values_match(x6_type, x6_val, lo_type, lo_val, args.abs_tol, args.rel_tol)
            if delta > max_num_delta:
                max_num_delta = delta
            if ok:
                formula_matched += 1
            else:
                mismatches.append(
                    f"{sheet_name}!{ref} (={formula}): xlsx6=({x6_type},{x6_val!r}) != libreoffice=({lo_type},{lo_val!r})"
                )

    if formula_total == 0:
        sys.stderr.write(f"FAIL: no formula cells found in {xlsx_path}\n")
        return 1

    if mismatches:
        sys.stderr.write(
            f"ORACLE DIFFERENTIAL VERIFICATION FAIL: {formula_matched}/{formula_total} formula cells matched "
            f"({len(mismatches)} mismatches):\n"
        )
        for line in mismatches[:30]:
            sys.stderr.write(f"  - {line}\n")
        return 1

    print(
        f"ORACLE DIFFERENTIAL VERIFICATION PASS: {xlsx_path.name} — "
        f"{formula_matched}/{formula_total} formula cells across {len(x6_sheets)} sheets matched "
        f"LibreOffice Calc fresh recalculation ({stripped_count} cached <v> stripped, "
        f"max numeric delta={max_num_delta:.3e})."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
