#!/usr/bin/env python3
"""
Honest, zero-pip-dependency external visual parity verifier for xlsx6 vs LibreOffice Calc.

Compares BOTH:
  1. xlsx6 native pure-Rust TrueType PNG renderer (`xlsx6 render --dpi <dpi>`)
  2. xlsx6 native pure-Rust TrueType-embedded PDF 1.7 exporter (`xlsx6 pdf` -> `pdftoppm`)
directly against headless LibreOffice Calc (`soffice --headless --calc --convert-to pdf` -> `pdftoppm`).

Uses 100% Python stdlib (`zlib`, `struct`, `subprocess`, `math`, `json`) — zero pip packages required.
Reports honest whole-page AND foreground-only (non-white union) metrics:
  - exact_0lsb_pct
  - within16_pct
  - mae_rgb
  - ssim (8x8 luma structural similarity)
and writes side-by-side + amplified diff contact PNGs for direct visual inspection.
"""

import argparse
import json
import math
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from array import array

ROOT = pathlib.Path(__file__).resolve().parent.parent


def find_soffice() -> str:
    for cand in ["soffice", "/opt/homebrew/bin/soffice", "/Applications/LibreOffice.app/Contents/MacOS/soffice", "libreoffice"]:
        p = shutil.which(cand)
        if p:
            return p
        if pathlib.Path(cand).is_file():
            return cand
    raise RuntimeError("soffice / LibreOffice not found in PATH")


def find_pdftoppm() -> str:
    for cand in ["pdftoppm", "/opt/homebrew/bin/pdftoppm", "/usr/bin/pdftoppm"]:
        p = shutil.which(cand)
        if p:
            return p
        if pathlib.Path(cand).is_file():
            return cand
    raise RuntimeError("pdftoppm not found in PATH")


def paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def decode_png_rgb(path: pathlib.Path) -> tuple[int, int, bytearray]:
    """Pure-Python stdlib PNG decoder returning (width, height, tightly-packed RGB bytearray)."""
    raw = path.read_bytes()
    if raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"Not a PNG file: {path}")
    pos = 8
    w = h = bit_depth = color_type = 0
    idat = bytearray()
    palette = b""
    while pos + 8 <= len(raw):
        length, ctype = struct.unpack(">I4s", raw[pos : pos + 8])
        data = raw[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            w, h, bit_depth, color_type, comp, filt, inter = struct.unpack(">IIBBBBB", data)
            if bit_depth != 8 or comp != 0 or filt != 0 or inter != 0:
                raise ValueError(f"Unsupported PNG format in {path}: bd={bit_depth} ct={color_type} inter={inter}")
        elif ctype == b"PLTE":
            palette = data
        elif ctype == b"IDAT":
            idat.extend(data)
        elif ctype == b"IEND":
            break

    bpp = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(color_type)
    if bpp is None:
        raise ValueError(f"Unsupported PNG color_type={color_type}")
    stride = w * bpp
    decomp = zlib.decompress(bytes(idat))

    prev = bytearray(stride)
    rgb = bytearray(w * h * 3)
    in_off = 0
    out_off = 0
    for _y in range(h):
        ftype = decomp[in_off]
        in_off += 1
        row = bytearray(decomp[in_off : in_off + stride])
        in_off += stride
        if ftype == 1:  # Sub
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif ftype == 2:  # Up
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif ftype == 3:  # Average
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:  # Paeth
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + paeth(a, b, c)) & 0xFF
        elif ftype != 0:
            raise ValueError(f"Unknown PNG filter type {ftype}")
        prev = row

        if color_type == 2:  # RGB
            rgb[out_off : out_off + w * 3] = row
        elif color_type == 6:  # RGBA -> composite over white
            for x in range(w):
                si = x * 4
                di = out_off + x * 3
                a = row[si + 3]
                if a == 255:
                    rgb[di] = row[si]
                    rgb[di + 1] = row[si + 1]
                    rgb[di + 2] = row[si + 2]
                else:
                    inv = 255 - a
                    rgb[di] = (row[si] * a + 255 * inv + 127) // 255
                    rgb[di + 1] = (row[si + 1] * a + 255 * inv + 127) // 255
                    rgb[di + 2] = (row[si + 2] * a + 255 * inv + 127) // 255
        elif color_type == 0:  # Gray
            for x in range(w):
                g = row[x]
                di = out_off + x * 3
                rgb[di] = g
                rgb[di + 1] = g
                rgb[di + 2] = g
        elif color_type == 3:  # Palette
            for x in range(w):
                idx = row[x] * 3
                di = out_off + x * 3
                rgb[di : di + 3] = palette[idx : idx + 3]
        out_off += w * 3
    return w, h, rgb


def encode_png_rgb(w: int, h: int, rgb: bytes) -> bytes:
    """Pure-Python stdlib PNG encoder for RGB byte buffers."""
    def chunk(ctype: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(ctype + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)

    raw_rows = bytearray()
    stride = w * 3
    for y in range(h):
        raw_rows.append(0)  # Filter None
        raw_rows.extend(rgb[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw_rows), 6))
        + chunk(b"IEND", b"")
    )


def pad_or_crop_rgb(w: int, h: int, rgb: bytearray, tw: int, th: int) -> bytearray:
    if w == tw and h == th:
        return rgb
    out = bytearray(b"\xff" * (tw * th * 3))
    cw = min(w, tw)
    ch = min(h, th)
    src_stride = w * 3
    dst_stride = tw * 3
    copy_bytes = cw * 3
    for y in range(ch):
        out[y * dst_stride : y * dst_stride + copy_bytes] = rgb[y * src_stride : y * src_stride + copy_bytes]
    return out


def compute_visual_metrics(
    w: int, h: int, ref_rgb: bytearray, act_rgb: bytearray, sample_step: int = 1
) -> dict:
    """Computes honest whole-page AND foreground-only exact, within16, MAE, and 8x8 luma SSIM."""
    total_px = 0
    exact_px = 0
    within16_px = 0
    within32_px = 0
    abs_sum = 0

    fg_total = 0
    fg_exact = 0
    fg_within16 = 0
    fg_abs_sum = 0

    stride = w * 3
    for y in range(0, h, sample_step):
        row_off = y * stride
        for x in range(0, w, sample_step):
            i = row_off + x * 3
            r1, g1, b1 = ref_rgb[i], ref_rgb[i + 1], ref_rgb[i + 2]
            r2, g2, b2 = act_rgb[i], act_rgb[i + 1], act_rgb[i + 2]
            dr = abs(r1 - r2)
            dg = abs(g1 - g2)
            db = abs(b1 - b2)
            md = dr if dr >= dg and dr >= db else (dg if dg >= db else db)
            s_err = dr + dg + db

            total_px += 1
            abs_sum += s_err
            if md == 0:
                exact_px += 1
            if md <= 16:
                within16_px += 1
            if md <= 32:
                within32_px += 1

            is_fg = (r1 < 248 or g1 < 248 or b1 < 248) or (r2 < 248 or g2 < 248 or b2 < 248)
            if is_fg:
                fg_total += 1
                fg_abs_sum += s_err
                if md == 0:
                    fg_exact += 1
                if md <= 16:
                    fg_within16 += 1

    # 8x8 block luma SSIM (Wang et al. 2004, C1=(0.01*255)^2, C2=(0.03*255)^2)
    c1 = 6.5025
    c2 = 58.5225
    ssim_sum = 0.0
    ssim_blocks = 0
    block = 8
    for by in range(0, h - block + 1, block * max(1, sample_step)):
        for bx in range(0, w - block + 1, block * max(1, sample_step)):
            n = 0
            s1 = s2 = s11 = s22 = s12 = 0.0
            for dy in range(0, block, 2):
                row_off = (by + dy) * stride
                for dx in range(0, block, 2):
                    i = row_off + (bx + dx) * 3
                    y1 = 0.299 * ref_rgb[i] + 0.587 * ref_rgb[i + 1] + 0.114 * ref_rgb[i + 2]
                    y2 = 0.299 * act_rgb[i] + 0.587 * act_rgb[i + 1] + 0.114 * act_rgb[i + 2]
                    s1 += y1
                    s2 += y2
                    s11 += y1 * y1
                    s22 += y2 * y2
                    s12 += y1 * y2
                    n += 1
            mu1 = s1 / n
            mu2 = s2 / n
            v1 = max(0.0, s11 / n - mu1 * mu1)
            v2 = max(0.0, s22 / n - mu2 * mu2)
            cov = s12 / n - mu1 * mu2
            ssim_b = ((2.0 * mu1 * mu2 + c1) * (2.0 * cov + c2)) / ((mu1 * mu1 + mu2 * mu2 + c1) * (v1 + v2 + c2))
            ssim_sum += ssim_b
            ssim_blocks += 1

    return {
        "width": w,
        "height": h,
        "total_px": total_px,
        "exact_0lsb_pct": round(100.0 * exact_px / max(1, total_px), 3),
        "within16_pct": round(100.0 * within16_px / max(1, total_px), 3),
        "within32_pct": round(100.0 * within32_px / max(1, total_px), 3),
        "mae_rgb": round(abs_sum / max(1, total_px * 3), 3),
        "ssim": round(ssim_sum / max(1, ssim_blocks), 5),
        "fg_px": fg_total,
        "fg_pct_of_page": round(100.0 * fg_total / max(1, total_px), 3),
        "fg_exact_0lsb_pct": round(100.0 * fg_exact / max(1, fg_total), 3),
        "fg_within16_pct": round(100.0 * fg_within16 / max(1, fg_total), 3),
        "fg_mae_rgb": round(fg_abs_sum / max(1, fg_total * 3), 3),
    }


def make_contact_sheet(
    w: int, h: int, ref_rgb: bytearray, act_rgb: bytearray, out_png: pathlib.Path, ds: int = 2
) -> None:
    """Writes a 3-panel contact sheet: [LibreOffice Calc | xlsx6 | 6x Amplified Diff] downsampled by `ds`."""
    sw = max(1, w // ds)
    sh = max(1, h // ds)
    gap = 6
    cw = sw * 3 + gap * 2
    out = bytearray(b"\xd0" * (cw * sh * 3))
    stride = w * 3
    cstride = cw * 3

    for y in range(sh):
        sy = y * ds
        srow = sy * stride
        drow = y * cstride
        for x in range(sw):
            sx = x * ds
            si = srow + sx * 3
            r1, g1, b1 = ref_rgb[si], ref_rgb[si + 1], ref_rgb[si + 2]
            r2, g2, b2 = act_rgb[si], act_rgb[si + 1], act_rgb[si + 2]
            # Panel 1: LibreOffice Calc
            p1 = drow + x * 3
            out[p1], out[p1 + 1], out[p1 + 2] = r1, g1, b1
            # Panel 2: xlsx6
            p2 = drow + (sw + gap + x) * 3
            out[p2], out[p2 + 1], out[p2 + 2] = r2, g2, b2
            # Panel 3: 6x amplified diff (red = ref only, blue = xlsx6 only, magenta = shifted)
            p3 = drow + (2 * sw + 2 * gap + x) * 3
            dr = min(255, abs(r1 - r2) * 6)
            dg = min(255, abs(g1 - g2) * 6)
            db = min(255, abs(b1 - b2) * 6)
            out[p3], out[p3 + 1], out[p3 + 2] = dr, dg, db

    out_png.write_bytes(encode_png_rgb(cw, sh, bytes(out)))


def render_lo_calc_pages(
    soffice: str, pdftoppm: str, xlsx_path: pathlib.Path, dpi: int, work_dir: pathlib.Path
) -> list[pathlib.Path]:
    lo_profile = work_dir / "lo_profile"
    lo_out = work_dir / "lo_pdf"
    lo_out.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [
            soffice,
            f"-env:UserInstallation=file://{lo_profile}",
            "--headless",
            "--norestore",
            "--nolockcheck",
            "--convert-to",
            "pdf",
            "--outdir",
            str(lo_out),
            str(xlsx_path),
        ],
        check=True,
        capture_output=True,
        text=True,
        timeout=90,
    )
    pdfs = sorted(lo_out.glob("*.pdf"))
    if not pdfs:
        raise RuntimeError(f"LibreOffice produced no PDF for {xlsx_path}")
    lo_pngs = work_dir / "lo_pngs"
    lo_pngs.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [pdftoppm, "-png", "-r", str(dpi), str(pdfs[0]), str(lo_pngs / "page")],
        check=True,
        capture_output=True,
        text=True,
        timeout=90,
    )
    return sorted(lo_pngs.glob("page-*.png"))


def run_benchmark_file(
    cli: pathlib.Path,
    soffice: str,
    pdftoppm: str,
    xlsx_path: pathlib.Path,
    dpi: int,
    out_dir: pathlib.Path,
) -> dict:
    slug = xlsx_path.stem
    with tempfile.TemporaryDirectory(prefix=f"xlsx6_vp_{slug}_") as td:
        tmp = pathlib.Path(td)
        lo_pages = render_lo_calc_pages(soffice, pdftoppm, xlsx_path, dpi, tmp)

        # 1. xlsx6 native pure-Rust TrueType PNG renderer
        x6_png_dir = tmp / "x6_png"
        subprocess.run(
            [str(cli), "render", str(xlsx_path), "--out-dir", str(x6_png_dir), "--dpi", str(dpi)],
            check=True,
            capture_output=True,
            text=True,
            timeout=90,
        )
        x6_pages = sorted(x6_png_dir.glob("page_*.png"))

        # 2. xlsx6 native pure-Rust TrueType-embedded PDF 1.7 exporter -> pdftoppm
        x6_pdf = tmp / f"{slug}_xlsx6.pdf"
        subprocess.run(
            [str(cli), "pdf", str(xlsx_path), "--out", str(x6_pdf)],
            check=True,
            capture_output=True,
            text=True,
            timeout=90,
        )
        x6_pdf_png_dir = tmp / "x6_pdf_png"
        x6_pdf_png_dir.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            [pdftoppm, "-png", "-r", str(dpi), str(x6_pdf), str(x6_pdf_png_dir / "page")],
            check=True,
            capture_output=True,
            text=True,
            timeout=90,
        )
        x6_pdf_pages = sorted(x6_pdf_png_dir.glob("page-*.png"))

        pair_count = min(len(lo_pages), len(x6_pages))
        png_results = []
        pdf_results = []

        for idx in range(pair_count):
            lw, lh, lrgb = decode_png_rgb(lo_pages[idx])
            xw, xh, xrgb = decode_png_rgb(x6_pages[idx])
            tw, th = max(lw, xw), max(lh, xh)
            lpad = pad_or_crop_rgb(lw, lh, lrgb, tw, th)
            xpad = pad_or_crop_rgb(xw, xh, xrgb, tw, th)
            m_png = compute_visual_metrics(tw, th, lpad, xpad, sample_step=1)
            m_png["page"] = idx + 1
            png_results.append(m_png)

            if idx < 3:
                contact = out_dir / f"{slug}_p{idx + 1}_png_vs_calc.png"
                make_contact_sheet(tw, th, lpad, xpad, contact, ds=2)

            if idx < len(x6_pdf_pages):
                pw, ph, prgb = decode_png_rgb(x6_pdf_pages[idx])
                ptw, pth = max(lw, pw), max(lh, ph)
                lpad2 = pad_or_crop_rgb(lw, lh, lrgb, ptw, pth)
                ppad = pad_or_crop_rgb(pw, ph, prgb, ptw, pth)
                m_pdf = compute_visual_metrics(ptw, pth, lpad2, ppad, sample_step=1)
                m_pdf["page"] = idx + 1
                pdf_results.append(m_pdf)
                if idx == 0:
                    contact_pdf = out_dir / f"{slug}_p1_pdf_vs_calc.png"
                    make_contact_sheet(ptw, pth, lpad2, ppad, contact_pdf, ds=2)

        return {
            "workbook": str(xlsx_path.relative_to(ROOT)) if xlsx_path.is_relative_to(ROOT) else str(xlsx_path),
            "lo_page_count": len(lo_pages),
            "xlsx6_png_page_count": len(x6_pages),
            "xlsx6_pdf_page_count": len(x6_pdf_pages),
            "xlsx6_pdf_bytes": x6_pdf.stat().st_size,
            "png_vs_calc": png_results,
            "pdf_vs_calc": pdf_results,
        }


def main() -> int:
    ap = argparse.ArgumentParser(description="Honest visual parity verifier: xlsx6 vs LibreOffice Calc")
    ap.add_argument("--cli", default=str(ROOT / "target/release/xlsx6"), help="Path to xlsx6 CLI binary")
    ap.add_argument("--dpi", type=int, default=96, help="Rasterization DPI (default 96)")
    ap.add_argument("--out-dir", default=str(ROOT / "target/visual-regression"), help="Directory for reports & contact sheets")
    ap.add_argument("files", nargs="*", help="Explicit .xlsx files to compare (defaults to showcase + external suite)")
    args = ap.parse_args()

    cli = pathlib.Path(args.cli)
    if not cli.is_file():
        sys.stderr.write(f"FAIL: xlsx6 CLI binary not found at {cli} (build with `cargo build --release -p xlsx6-edit --bin xlsx6`)\n")
        return 1

    soffice = find_soffice()
    pdftoppm = find_pdftoppm()
    out_dir = pathlib.Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    if args.files:
        targets = [pathlib.Path(f).resolve() for f in args.files]
    else:
        defaults = [
            ROOT / "artifacts/phase4_dx.xlsx",
            ROOT / "tests/fixtures/external/excelize/test/Book1.xlsx",
            ROOT / "tests/fixtures/external/ironcalc/xlsx/tests/example.xlsx",
        ]
        targets = [p for p in defaults if p.is_file()]

    reports = []
    for t in targets:
        print(f"Comparing {t.name} at {args.dpi} DPI vs LibreOffice Calc...")
        rep = run_benchmark_file(cli, soffice, pdftoppm, t, args.dpi, out_dir)
        reports.append(rep)
        for p in rep["png_vs_calc"]:
            print(
                f"  [PNG p{p['page']}] whole: exact={p['exact_0lsb_pct']:.2f}% w16={p['within16_pct']:.2f}% "
                f"MAE={p['mae_rgb']:.2f} SSIM={p['ssim']:.4f} | "
                f"FG({p['fg_pct_of_page']:.1f}%): exact={p['fg_exact_0lsb_pct']:.2f}% w16={p['fg_within16_pct']:.2f}% MAE={p['fg_mae_rgb']:.2f}"
            )
        for p in rep["pdf_vs_calc"]:
            print(
                f"  [PDF p{p['page']}] whole: exact={p['exact_0lsb_pct']:.2f}% w16={p['within16_pct']:.2f}% "
                f"MAE={p['mae_rgb']:.2f} SSIM={p['ssim']:.4f} | "
                f"FG({p['fg_pct_of_page']:.1f}%): exact={p['fg_exact_0lsb_pct']:.2f}% w16={p['fg_within16_pct']:.2f}% MAE={p['fg_mae_rgb']:.2f}"
            )

    summary_path = out_dir / "visual_parity_summary.json"
    summary_path.write_text(json.dumps({"dpi": args.dpi, "reports": reports}, indent=2), encoding="utf-8")
    print(f"Wrote honest visual parity report -> {summary_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
