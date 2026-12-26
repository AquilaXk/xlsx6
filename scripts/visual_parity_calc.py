#!/usr/bin/env python3
"""
Honest, zero-pip-dependency external visual parity verifier for xlsx6 vs a headless reference spreadsheet engine.

Compares BOTH:
  1. xlsx6 native pure-Rust TrueType PNG renderer (`xlsx6 render --dpi <dpi>`)
  2. xlsx6 native pure-Rust TrueType-embedded PDF 1.7 exporter (`xlsx6 pdf` -> `pdftoppm`)
directly against the headless reference spreadsheet engine (`soffice --headless --convert-to pdf` -> `pdftoppm`).

Uses 100% Python stdlib (`zlib`, `struct`, `subprocess`, `math`, `json`) — zero pip packages required.
Reports honest whole-page AND foreground-only (non-white union) metrics:
  - exact_0lsb_pct
  - within16_pct
  - fg_exact_0lsb_pct
  - fg_within16_pct
  - fg_within16_1px_pct (+/- 1px 3x3 neighborhood within 16 LSB)
  - mae_rgb / fg_mae_rgb
  - ssim (8x8 luma structural similarity)
  - page count parity (lo_page_count vs xlsx6_png_page_count vs xlsx6_pdf_page_count)
Enforces real Fail-Closed CLI thresholds (`--strict-pages`, `--min-ssim`, `--min-fg-w16`, `--min-w16`).
"""

import argparse
import json
import os
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent


def find_soffice() -> str:
    env_bin = os.environ.get("XLSX6_SOFFICE_BIN")
    candidates = [c for c in [env_bin, "soffice", "/opt/homebrew/bin/soffice", "/usr/bin/soffice"] if c]
    for cand in candidates:
        p = shutil.which(cand)
        if p:
            return p
        if pathlib.Path(cand).is_file():
            return cand
    raise RuntimeError("soffice headless reference binary not found in PATH")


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
        if ftype == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif ftype == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif ftype == 3:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + paeth(a, b, c)) & 0xFF
        elif ftype != 0:
            raise ValueError(f"Unknown PNG filter type {ftype}")
        prev = row

        if color_type == 2:
            rgb[out_off : out_off + w * 3] = row
        elif color_type == 6:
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
        elif color_type == 0:
            for x in range(w):
                g = row[x]
                di = out_off + x * 3
                rgb[di] = g
                rgb[di + 1] = g
                rgb[di + 2] = g
        elif color_type == 3:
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
        raw_rows.append(0)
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
    """Computes honest whole-page AND foreground-only exact, within16, +/-1px within16, MAE, and 8x8 luma SSIM."""
    total_px = 0
    exact_px = 0
    within16_px = 0
    within32_px = 0
    abs_sum = 0

    fg_total = 0
    ref_fg_px = 0
    act_fg_px = 0
    fg_both = 0
    fg_both_1px = 0
    fg_exact = 0
    fg_within16 = 0
    fg_within16_1px = 0
    fg_abs_sum = 0

    stride = w * 3
    white_row = b"\xff" * stride if sample_step == 1 else None
    for y in range(0, h, sample_step):
        row_off = y * stride
        if (
            white_row is not None
            and ref_rgb[row_off : row_off + stride] == white_row
            and act_rgb[row_off : row_off + stride] == white_row
        ):
            total_px += w
            exact_px += w
            within16_px += w
            within32_px += w
            continue
        y_lo = y - 1 if y > 0 else 0
        y_hi = y + 1 if y + 1 < h else h - 1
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

            ref_fg = r1 < 248 or g1 < 248 or b1 < 248
            act_fg = r2 < 248 or g2 < 248 or b2 < 248
            if ref_fg:
                ref_fg_px += 1
            if act_fg:
                act_fg_px += 1
            is_fg = ref_fg or act_fg
            if is_fg:
                fg_total += 1
                if ref_fg and act_fg:
                    fg_both += 1
                    fg_both_1px += 1
                else:
                    # Check +/-1px 3x3 neighborhood for dilated ink overlap (thin 1px text/borders shifted by 1px)
                    x_lo_i = x - 1 if x > 0 else 0
                    x_hi_i = x + 1 if x + 1 < w else w - 1
                    ref_near = ref_fg
                    act_near = act_fg
                    for ny in range(y_lo, y_hi + 1):
                        nrow = ny * stride
                        for nx in range(x_lo_i, x_hi_i + 1):
                            ni = nrow + nx * 3
                            if not ref_near and (ref_rgb[ni] < 248 or ref_rgb[ni + 1] < 248 or ref_rgb[ni + 2] < 248):
                                ref_near = True
                            if not act_near and (act_rgb[ni] < 248 or act_rgb[ni + 1] < 248 or act_rgb[ni + 2] < 248):
                                act_near = True
                            if ref_near and act_near:
                                break
                        if ref_near and act_near:
                            break
                    if ref_near and act_near:
                        fg_both_1px += 1
                fg_abs_sum += s_err
                if md == 0:
                    fg_exact += 1
                if md <= 16:
                    fg_within16 += 1
                    fg_within16_1px += 1
                else:
                    # Check +/-1px 3x3 neighborhood (true bidirectional symmetric: ref->act AND act->ref)
                    ref_in_act = False
                    act_in_ref = False
                    x_lo = x - 1 if x > 0 else 0
                    x_hi = x + 1 if x + 1 < w else w - 1
                    for ny in range(y_lo, y_hi + 1):
                        nrow = ny * stride
                        for nx in range(x_lo, x_hi + 1):
                            ni = nrow + nx * 3
                            if not ref_in_act and (
                                abs(r1 - act_rgb[ni]) <= 16
                                and abs(g1 - act_rgb[ni + 1]) <= 16
                                and abs(b1 - act_rgb[ni + 2]) <= 16
                            ):
                                ref_in_act = True
                            if not act_in_ref and (
                                abs(r2 - ref_rgb[ni]) <= 16
                                and abs(g2 - ref_rgb[ni + 1]) <= 16
                                and abs(b2 - ref_rgb[ni + 2]) <= 16
                            ):
                                act_in_ref = True
                            if ref_in_act and act_in_ref:
                                break
                        if ref_in_act and act_in_ref:
                            break
                    if ref_in_act and act_in_ref:
                        fg_within16_1px += 1

    # Full-pixel 8x8 block luma SSIM (Wang et al. 2004, all 64 pixels per block — no 2x2 subsampling)
    c1 = 6.5025
    c2 = 58.5225
    ssim_sum = 0.0
    ssim_blocks = 0
    block = 8
    block_bytes = block * 3
    step_b = block * max(1, sample_step)
    for by in range(0, h - block + 1, step_b):
        for bx in range(0, w - block + 1, step_b):
            bx3 = bx * 3
            identical = True
            for dy in range(block):
                row_off = (by + dy) * stride + bx3
                if ref_rgb[row_off : row_off + block_bytes] != act_rgb[row_off : row_off + block_bytes]:
                    identical = False
                    break
            if identical:
                ssim_sum += 1.0
                ssim_blocks += 1
                continue
            s1 = s2 = s11 = s22 = s12 = 0.0
            for dy in range(block):
                row_off = (by + dy) * stride + bx3
                for dx in range(0, block_bytes, 3):
                    i = row_off + dx
                    y1 = 0.299 * ref_rgb[i] + 0.587 * ref_rgb[i + 1] + 0.114 * ref_rgb[i + 2]
                    y2 = 0.299 * act_rgb[i] + 0.587 * act_rgb[i + 1] + 0.114 * act_rgb[i + 2]
                    s1 += y1
                    s2 += y2
                    s11 += y1 * y1
                    s22 += y2 * y2
                    s12 += y1 * y2
            mu1 = s1 * (1.0 / 64.0)
            mu2 = s2 * (1.0 / 64.0)
            v1 = max(0.0, s11 * (1.0 / 64.0) - mu1 * mu1)
            v2 = max(0.0, s22 * (1.0 / 64.0) - mu2 * mu2)
            cov = s12 * (1.0 / 64.0) - mu1 * mu2
            ssim_b = ((2.0 * mu1 * mu2 + c1) * (2.0 * cov + c2)) / ((mu1 * mu1 + mu2 * mu2 + c1) * (v1 + v2 + c2))
            ssim_sum += ssim_b
            ssim_blocks += 1

    fg_pct_of_page = round(100.0 * fg_total / max(1, total_px), 3)
    blank_identical = fg_total == 0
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
        "ref_fg_px": ref_fg_px,
        "act_fg_px": act_fg_px,
        "fg_pct_of_page": fg_pct_of_page,
        "fg_sparse": fg_pct_of_page < 2.0,
        "fg_exact_0lsb_pct": 100.0 if blank_identical else round(100.0 * fg_exact / fg_total, 3),
        "fg_within16_pct": 100.0 if blank_identical else round(100.0 * fg_within16 / fg_total, 3),
        "fg_within16_1px_pct": 100.0 if blank_identical else round(100.0 * fg_within16_1px / fg_total, 3),
        "ink_iou_pct": 100.0 if blank_identical else round(100.0 * fg_both / fg_total, 3),
        "ink_iou_1px_pct": 100.0 if blank_identical else round(100.0 * fg_both_1px / fg_total, 3),
        "fg_mae_rgb": 0.0 if blank_identical else round(fg_abs_sum / (fg_total * 3), 3),
    }


def make_contact_sheet(
    w: int, h: int, ref_rgb: bytearray, act_rgb: bytearray, out_png: pathlib.Path, ds: int = 2
) -> None:
    """Writes a 3-panel contact sheet: [Reference Engine | xlsx6 | 6x Amplified Diff] downsampled by `ds`."""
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
            p1 = drow + x * 3
            out[p1], out[p1 + 1], out[p1 + 2] = r1, g1, b1
            p2 = drow + (sw + gap + x) * 3
            out[p2], out[p2 + 1], out[p2 + 2] = r2, g2, b2
            p3 = drow + (2 * sw + 2 * gap + x) * 3
            out[p3] = min(255, abs(r1 - r2) * 6)
            out[p3 + 1] = min(255, abs(g1 - g2) * 6)
            out[p3 + 2] = min(255, abs(b1 - b2) * 6)

    out_png.write_bytes(encode_png_rgb(cw, sh, bytes(out)))


def _installed_linux_families() -> set[str]:
    """Returns the set of installed Fontconfig family names on Linux (empty set if unavailable)."""
    fc_list = shutil.which("fc-list")
    if not fc_list:
        return set()
    try:
        proc = subprocess.run(
            [fc_list, ":", "family"],
            check=True,
            capture_output=True,
            text=True,
            timeout=15,
        )
    except (OSError, subprocess.SubprocessError):
        return set()
    families: set[str] = set()
    for line in proc.stdout.splitlines():
        for part in line.split(","):
            name = part.strip()
            if name:
                families.add(name)
    return families


def _pick_first_family(installed: set[str], candidates: tuple[str, ...], fallback: str) -> str:
    lower_map = {f.lower(): f for f in installed}
    for cand in candidates:
        matched = lower_map.get(cand.lower())
        if matched:
            return matched
    return fallback


_LINUX_FC_LOGGED = False


def write_linux_fontconfig(work_dir: pathlib.Path) -> pathlib.Path | None:
    """Writes a temporary Fontconfig file on Linux aligning OOXML fonts to metric-compatible open-source families."""
    global _LINUX_FC_LOGGED
    if not sys.platform.startswith("linux"):
        return None
    bundled_fonts = ROOT / "assets" / "fonts"
    extra_dir_xml = f"  <dir>{bundled_fonts}</dir>\n" if bundled_fonts.is_dir() else ""

    installed = _installed_linux_families()
    # Aptos Narrow (12pt) has a narrow digit '0' advance (~7.45px @ 96 DPI). Mapping it to regular-width
    # Carlito (~8.11px) expands columns by ~9% and overflows narrow print pages. Prefer Linux Libertine O/G
    # (~7.44px, matching the macOS reference fallback to <0.75pt) or Liberation Sans Narrow (~7.30px).
    aptos_narrow_target = _pick_first_family(
        installed,
        ("Linux Libertine G", "Linux Libertine O", "Linux Libertine", "Liberation Sans Narrow"),
        "Liberation Sans Narrow",
    )
    arial_narrow_target = _pick_first_family(
        installed,
        ("Liberation Sans Narrow",),
        "Liberation Sans Narrow",
    )
    caladea_target = _pick_first_family(installed, ("Caladea",), "Caladea")

    strong_maps = [
        ("Calibri", "Carlito"),
        ("Calibri Light", "Carlito"),
        ("Aptos", "Carlito"),
        ("Aptos Narrow", aptos_narrow_target),
        ("Aptos Display", "Carlito"),
        ("Arial", "Liberation Sans"),
        ("Arial Narrow", arial_narrow_target),
        ("Cambria", caladea_target),
        # CJK default normal-style fonts (e.g. 宋体/SimSun 12pt in 45540_form_Header/Footer) have
        # half-width ASCII digit advances (~7.45px @ 96 DPI). Mapping them avoids DejaVu Sans (~10.2px)
        # horizontal overflow on Linux CI so Linux matches macOS and xlsx6 pagination 47/47 (100%).
        ("宋体", aptos_narrow_target),
        ("SimSun", aptos_narrow_target),
        ("DengXian", aptos_narrow_target),
        ("Microsoft YaHei", aptos_narrow_target),
    ]
    blocks = []
    for src_fam, dst_fam in strong_maps:
        blocks.append(
            "  <alias>\n"
            f"    <family>{src_fam}</family>\n"
            f"    <prefer><family>{dst_fam}</family></prefer>\n"
            "  </alias>\n"
            "  <match target=\"pattern\">\n"
            f"    <test qual=\"any\" name=\"family\" compare=\"eq\" ignore-blanks=\"true\"><string>{src_fam}</string></test>\n"
            f"    <edit name=\"family\" mode=\"assign\" binding=\"strong\"><string>{dst_fam}</string></edit>\n"
            "  </match>"
        )
    fc_xml = (
        '<?xml version="1.0"?>\n'
        '<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">\n'
        "<fontconfig>\n"
        '  <include ignore_missing="yes">/etc/fonts/fonts.conf</include>\n'
        f"{extra_dir_xml}"
        + "\n".join(blocks)
        + "\n</fontconfig>\n"
    )
    fc_path = work_dir / "xlsx6_fonts.conf"
    fc_path.write_text(fc_xml, encoding="utf-8")

    if not _LINUX_FC_LOGGED:
        _LINUX_FC_LOGGED = True
        fc_match = shutil.which("fc-match")
        if fc_match:
            env = dict(os.environ)
            env["FONTCONFIG_FILE"] = str(fc_path)
            resolved = []
            for probe in ("Aptos Narrow", "Calibri", "Arial", "宋体"):
                try:
                    p = subprocess.run(
                        [fc_match, probe],
                        check=True,
                        capture_output=True,
                        text=True,
                        timeout=10,
                        env=env,
                    )
                    resolved.append(f"{probe} -> {p.stdout.strip()}")
                except (OSError, subprocess.SubprocessError):
                    pass
            if resolved:
                print("Linux Fontconfig active mappings: " + " | ".join(resolved))
    return fc_path


def render_lo_calc_pages(
    soffice: str, pdftoppm: str, xlsx_path: pathlib.Path, dpi: int, work_dir: pathlib.Path
) -> list[pathlib.Path]:
    lo_profile = work_dir / "lo_profile"
    lo_out = work_dir / "lo_pdf"
    lo_out.mkdir(parents=True, exist_ok=True)
    lo_env = dict(os.environ)
    fc_path = write_linux_fontconfig(work_dir)
    if fc_path is not None and "FONTCONFIG_FILE" not in lo_env:
        lo_env["FONTCONFIG_FILE"] = str(fc_path)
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
        timeout=150,
        env=lo_env,
    )
    pdfs = sorted(lo_out.glob("*.pdf"))
    if not pdfs:
        raise RuntimeError(f"Reference engine produced no PDF for {xlsx_path}")
    lo_pngs = work_dir / "lo_pngs"
    lo_pngs.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [pdftoppm, "-png", "-r", str(dpi), str(pdfs[0]), str(lo_pngs / "page")],
        check=True,
        capture_output=True,
        text=True,
        timeout=150,
    )
    return sorted(lo_pngs.glob("page-*.png"))


def run_benchmark_file(
    cli: pathlib.Path,
    soffice: str,
    pdftoppm: str,
    xlsx_path: pathlib.Path,
    dpi: int,
    out_dir: pathlib.Path,
    emit_contacts: bool = True,
) -> dict:
    slug = xlsx_path.stem
    with tempfile.TemporaryDirectory(prefix=f"xlsx6_vp_{slug}_") as td:
        tmp = pathlib.Path(td)
        lo_pages = render_lo_calc_pages(soffice, pdftoppm, xlsx_path, dpi, tmp)

        cli_env = dict(os.environ)
        bundled_fonts = ROOT / "assets" / "fonts"
        if bundled_fonts.is_dir() and "XLSX6_FONT_DIR" not in cli_env:
            cli_env["XLSX6_FONT_DIR"] = str(bundled_fonts)

        x6_png_dir = tmp / "x6_png"
        subprocess.run(
            [str(cli), "render", str(xlsx_path), "--out-dir", str(x6_png_dir), "--dpi", str(dpi)],
            check=True,
            capture_output=True,
            text=True,
            timeout=150,
            env=cli_env,
        )
        x6_pages = sorted(x6_png_dir.glob("page_*.png"))

        x6_pdf = tmp / f"{slug}_xlsx6.pdf"
        subprocess.run(
            [str(cli), "pdf", str(xlsx_path), "--out", str(x6_pdf)],
            check=True,
            capture_output=True,
            text=True,
            timeout=150,
            env=cli_env,
        )
        x6_pdf_png_dir = tmp / "x6_pdf_png"
        x6_pdf_png_dir.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            [pdftoppm, "-png", "-r", str(dpi), str(x6_pdf), str(x6_pdf_png_dir / "page")],
            check=True,
            capture_output=True,
            text=True,
            timeout=150,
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
            m_png["lo_width"] = lw
            m_png["lo_height"] = lh
            m_png["x6_width"] = xw
            m_png["x6_height"] = xh
            m_png["dim_match"] = lw == xw and lh == xh
            png_results.append(m_png)

            if emit_contacts and idx < 3:
                contact = out_dir / f"{slug}_p{idx + 1}_png_vs_calc.png"
                make_contact_sheet(tw, th, lpad, xpad, contact, ds=2)

            if idx < len(x6_pdf_pages):
                pw, ph, prgb = decode_png_rgb(x6_pdf_pages[idx])
                ptw, pth = max(lw, pw), max(lh, ph)
                lpad2 = pad_or_crop_rgb(lw, lh, lrgb, ptw, pth)
                ppad = pad_or_crop_rgb(pw, ph, prgb, ptw, pth)
                m_pdf = compute_visual_metrics(ptw, pth, lpad2, ppad, sample_step=1)
                m_pdf["page"] = idx + 1
                m_pdf["lo_width"] = lw
                m_pdf["lo_height"] = lh
                m_pdf["x6_width"] = pw
                m_pdf["x6_height"] = ph
                m_pdf["dim_match"] = lw == pw and lh == ph
                pdf_results.append(m_pdf)
                if emit_contacts and idx == 0:
                    contact_pdf = out_dir / f"{slug}_p1_pdf_vs_calc.png"
                    make_contact_sheet(ptw, pth, lpad2, ppad, contact_pdf, ds=2)

        return {
            "workbook": str(xlsx_path.relative_to(ROOT)) if xlsx_path.is_relative_to(ROOT) else str(xlsx_path),
            "lo_page_count": len(lo_pages),
            "xlsx6_png_page_count": len(x6_pages),
            "xlsx6_pdf_page_count": len(x6_pdf_pages),
            "page_count_match": len(lo_pages) == len(x6_pages) == len(x6_pdf_pages),
            "xlsx6_pdf_bytes": x6_pdf.stat().st_size,
            "png_vs_calc": png_results,
            "pdf_vs_calc": pdf_results,
        }


DEFAULT_LOCAL_WORKBOOKS = [
    "artifacts/phase4_dx.xlsx",
]

DEFAULT_EXTERNAL_BASENAMES = [
    # Core 9 multi-source showcase & template workbooks (27 pages + phase4_dx 3p = 30p)
    "Book1.xlsx",
    "weekly_timesheet.xlsx",
    "travel_expenses_tracker.xlsx",
    "yearly_calendar.xlsx",
    "crossword.xlsx",
    "event_calendar.xlsx",
    "MergeCell.xlsx",
    "SharedStrings.xlsx",
    "SampleSS.xlsx",
    # Expanded real corpus suite (38 workbooks, 90 pages -> 120 pages total)
    "WithDrawing.xlsx",
    "conditional_formatting_with_formula_on_second_sheet.xlsx",
    "conditional_formatting_cell_is.xlsx",
    "TextFormatTests.xlsx",
    "GeneralFormatTests.xlsx",
    "62629_toMerge.xlsx",
    "customIndexedColors.xlsx",
    "ExcelPivotTableSample.xlsx",
    "simple-monthly-budget.xlsx",
    "NewStyleConditionalFormattings.xlsx",
    "custom_theme_colors.xlsx",
    "123233_charts.xlsx",
    "number_format_colors.xlsx",
    "DateFormatTests.xlsx",
    "50846-border_colours.xlsx",
    "tables_issue_1735.xlsx",
    "FormatKM.xlsx",
    "IS_INFORMATION.xlsx",
    "TablesWithDifferentHeaders.xlsx",
    "tableStyle.xlsx",
    "table-sample.xlsx",
    "WithConditionalFormatting.xlsx",
    "WithChart.xlsx",
    "ExcelTables.xlsx",
    "WithTable.xlsx",
    "styles.xlsx",
    "Formatting.xlsx",
    "DateFormatNumberTests.xlsx",
    "61060-conditional-number-formatting.xlsx",
    "53568.xlsx",
    "47668.xlsx",
    "HeaderFooterComplexFormats.xlsx",
    "45540_form_Header.xlsx",
    "45540_form_Footer.xlsx",
    "48962.xlsx",
    "56702.xlsx",
    "PRICE_YIELD.xlsx",
]


def resolve_default_workbooks() -> list[pathlib.Path]:
    resolved: list[pathlib.Path] = []
    for rel in DEFAULT_LOCAL_WORKBOOKS:
        p = ROOT / rel
        if not p.is_file():
            raise FileNotFoundError(f"missing default benchmark workbook: {rel}")
        resolved.append(p)
    ext_root = ROOT / "tests/fixtures/external"
    manifest = ext_root / "MANIFEST.sha256.tsv"
    by_name: dict[str, pathlib.Path] = {}
    if manifest.is_file():
        for line in manifest.read_text(encoding="utf-8").splitlines()[1:]:
            if not line.strip():
                continue
            rel_path = line.split("\t", 1)[0].strip()
            by_name.setdefault(pathlib.Path(rel_path).name, ext_root / rel_path)
    for name in DEFAULT_EXTERNAL_BASENAMES:
        p = by_name.get(name)
        if p is None or not p.is_file():
            raise FileNotFoundError(f"missing external corpus benchmark workbook: {name}")
        resolved.append(p)
    return resolved


def main() -> int:
    ap = argparse.ArgumentParser(description="Honest visual parity verifier: xlsx6 vs headless reference spreadsheet engine")
    ap.add_argument("--cli", default=str(ROOT / "target/release/xlsx6"), help="Path to xlsx6 CLI binary")
    ap.add_argument("--dpi", type=int, default=96, help="Rasterization DPI (default 96)")
    ap.add_argument("--out-dir", default=str(ROOT / "target/visual-regression"), help="Directory for reports & contact sheets")
    ap.add_argument("--strict-pages", action="store_true", help="Fail non-zero if any workbook page count differs from the reference engine")
    ap.add_argument(
        "--max-page-mismatches",
        type=int,
        default=None,
        help="Fail non-zero if more than N workbooks have a page count difference from the reference engine (0 equals --strict-pages)",
    )
    ap.add_argument("--strict-dims", action="store_true", help="Fail non-zero if any compared page has mismatched pixel dimensions vs the reference engine")
    ap.add_argument(
        "--max-dim-mismatches",
        type=int,
        default=None,
        help="Fail non-zero if more than N compared PNG pages have mismatched pixel dimensions vs the reference engine (0 equals --strict-dims)",
    )
    ap.add_argument("--min-ssim", type=float, default=0.0, help="Fail non-zero if mean PNG whole-page SSIM is below this threshold")
    ap.add_argument("--min-w16", type=float, default=0.0, help="Fail non-zero if mean PNG whole-page within16%% is below this threshold")
    ap.add_argument("--min-fg-exact", type=float, default=0.0, help="Fail non-zero if mean PNG foreground-only exact 0-LSB%% is below this threshold")
    ap.add_argument("--min-fg-w16", type=float, default=0.0, help="Fail non-zero if mean PNG foreground-only within16%% is below this threshold")
    ap.add_argument("--min-fg-w16-1px", type=float, default=0.0, help="Fail non-zero if mean PNG foreground +/-1px within16%% is below this threshold")
    ap.add_argument("--min-ink-iou", type=float, default=0.0, help="Fail non-zero if mean PNG foreground Ink IoU%% is below this threshold")
    ap.add_argument("--min-page-ssim", type=float, default=0.0, help="Fail non-zero if ANY single PNG page SSIM is below this floor")
    ap.add_argument("--min-page-w16", type=float, default=0.0, help="Fail non-zero if ANY single PNG page within16%% is below this floor")
    ap.add_argument("--min-wb-ssim", type=float, default=0.0, help="Fail non-zero if ANY workbook mean PNG SSIM is below this floor")
    ap.add_argument("--min-wb-fg-w16-1px", type=float, default=0.0, help="Fail non-zero if ANY workbook mean PNG FG +/-1px within16%% is below this floor")
    ap.add_argument("--min-wb-ink-iou", type=float, default=0.0, help="Fail non-zero if ANY workbook mean PNG Ink IoU%% is below this floor")
    ap.add_argument("--min-pages", type=int, default=0, help="Fail non-zero if total compared pages is below this count")
    ap.add_argument("--baseline", default=None, help="Path to docs/visual-baseline.json for tight per-page/per-workbook regression ratchet")
    ap.add_argument("--baseline-profile", choices=["auto", "macos", "linux"], default="auto", help="Platform baseline profile inside docs/visual-baseline.json (default: auto)")
    ap.add_argument("--write-baseline", default=None, help="Write per-page/per-workbook baseline JSON to this path (enforces monotonic non-regression guard)")
    ap.add_argument("--allow-regression", action="store_true", help="Explicitly override the monotonic baseline guard when using --write-baseline")
    ap.add_argument("--max-ssim-drop", type=float, default=0.025, help="Max allowed SSIM drop vs baseline per workbook/page (default 0.025)")
    ap.add_argument("--max-fg-drop", type=float, default=4.0, help="Max allowed FG exact/w16 drop (percentage points) vs baseline per workbook (default 4.0)")
    ap.add_argument("--max-iou-drop", type=float, default=4.0, help="Max allowed Ink IoU drop (percentage points) vs baseline per workbook (default 4.0)")
    ap.add_argument("--contact-sheets", type=int, default=10, help="Write contact sheets for first N workbooks (default 10)")
    ap.add_argument("files", nargs="*", help="Explicit .xlsx files to compare (defaults to 47-workbook / 119-page multi-source suite)")
    args = ap.parse_args()

    if args.max_page_mismatches is not None and args.max_page_mismatches < 0:
        sys.stderr.write(f"FAIL: --max-page-mismatches must be >= 0 (got {args.max_page_mismatches})\n")
        return 1
    if args.max_dim_mismatches is not None and args.max_dim_mismatches < 0:
        sys.stderr.write(f"FAIL: --max-dim-mismatches must be >= 0 (got {args.max_dim_mismatches})\n")
        return 1

    cli = pathlib.Path(args.cli)
    if not cli.is_file():
        sys.stderr.write(f"FAIL: xlsx6 CLI binary not found at {cli} (build with `cargo build --release -p xlsx6-cli --bin xlsx6`)\n")
        return 1

    soffice = find_soffice()
    pdftoppm = find_pdftoppm()
    out_dir = pathlib.Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    if args.files:
        targets = [pathlib.Path(f).resolve() for f in args.files]
        missing = [str(p) for p in targets if not p.is_file()]
        if missing:
            sys.stderr.write(f"FAIL: missing requested workbook(s): {missing}\n")
            return 1
    else:
        try:
            targets = resolve_default_workbooks()
        except FileNotFoundError as exc:
            sys.stderr.write(f"FAIL: {exc}\n")
            return 1

    if not targets:
        sys.stderr.write("FAIL: no target .xlsx files found\n")
        return 1

    reports = []
    all_png_pages = []
    page_mismatches = []

    for wb_idx, t in enumerate(targets):
        print(f"Comparing [{wb_idx + 1}/{len(targets)}] {t.name} at {args.dpi} DPI vs headless reference engine...")
        rep = run_benchmark_file(
            cli, soffice, pdftoppm, t, args.dpi, out_dir, emit_contacts=(wb_idx < args.contact_sheets)
        )
        reports.append(rep)
        print(
            f"  [Pages] LO={rep['lo_page_count']} | xlsx6_png={rep['xlsx6_png_page_count']} | "
            f"xlsx6_pdf={rep['xlsx6_pdf_page_count']} | match={rep['page_count_match']}"
        )
        if not rep["page_count_match"]:
            page_mismatches.append(
                f"{rep['workbook']} (LO={rep['lo_page_count']} vs png={rep['xlsx6_png_page_count']} pdf={rep['xlsx6_pdf_page_count']})"
            )
        for p in rep["png_vs_calc"]:
            all_png_pages.append((rep["workbook"], p))
            print(
                f"  [PNG p{p['page']}] whole: exact={p['exact_0lsb_pct']:.2f}% w16={p['within16_pct']:.2f}% "
                f"MAE={p['mae_rgb']:.2f} SSIM={p['ssim']:.4f} | "
                f"FG({p['fg_pct_of_page']:.1f}%, {p['fg_px']}px): exact={p['fg_exact_0lsb_pct']:.2f}% "
                f"w16={p['fg_within16_pct']:.2f}% +/-1px={p['fg_within16_1px_pct']:.2f}% "
                f"IoU={p['ink_iou_pct']:.2f}% IoU±1={p['ink_iou_1px_pct']:.2f}% MAE={p['fg_mae_rgb']:.2f}"
            )
        for p in rep["pdf_vs_calc"]:
            print(
                f"  [PDF p{p['page']}] whole: exact={p['exact_0lsb_pct']:.2f}% w16={p['within16_pct']:.2f}% "
                f"MAE={p['mae_rgb']:.2f} SSIM={p['ssim']:.4f} | "
                f"FG({p['fg_pct_of_page']:.1f}%, {p['fg_px']}px): exact={p['fg_exact_0lsb_pct']:.2f}% "
                f"w16={p['fg_within16_pct']:.2f}% +/-1px={p['fg_within16_1px_pct']:.2f}% "
                f"IoU={p['ink_iou_pct']:.2f}% IoU±1={p['ink_iou_1px_pct']:.2f}% MAE={p['fg_mae_rgb']:.2f}"
            )

    n_pages = max(1, len(all_png_pages))
    wb_summaries = []
    for rep in reports:
        pages = rep["png_vs_calc"]
        if not pages:
            continue
        np_w = len(pages)
        wb_summaries.append({
            "workbook": rep["workbook"],
            "pages": np_w,
            "mean_ssim": round(sum(p["ssim"] for p in pages) / np_w, 5),
            "min_page_ssim": round(min(p["ssim"] for p in pages), 5),
            "mean_within16_pct": round(sum(p["within16_pct"] for p in pages) / np_w, 3),
            "min_page_within16_pct": round(min(p["within16_pct"] for p in pages), 3),
            "mean_fg_exact_0lsb_pct": round(sum(p["fg_exact_0lsb_pct"] for p in pages) / np_w, 3),
            "mean_fg_within16_pct": round(sum(p["fg_within16_pct"] for p in pages) / np_w, 3),
            "mean_fg_within16_1px_pct": round(sum(p["fg_within16_1px_pct"] for p in pages) / np_w, 3),
            "mean_ink_iou_pct": round(sum(p["ink_iou_pct"] for p in pages) / np_w, 3),
            "mean_ink_iou_1px_pct": round(sum(p["ink_iou_1px_pct"] for p in pages) / np_w, 3),
            "mean_fg_px": round(sum(p["fg_px"] for p in pages) / np_w),
            "mean_fg_pct_of_page": round(sum(p["fg_pct_of_page"] for p in pages) / np_w, 3),
        })

    min_page_ssim = round(min((p["ssim"] for _, p in all_png_pages), default=0.0), 5)
    min_page_w16 = round(min((p["within16_pct"] for _, p in all_png_pages), default=0.0), 3)
    min_wb_ssim = round(min((w["mean_ssim"] for w in wb_summaries), default=0.0), 5)
    min_wb_fg_w16_1px = round(min((w["mean_fg_within16_1px_pct"] for w in wb_summaries), default=0.0), 3)
    min_wb_ink_iou = round(min((w["mean_ink_iou_pct"] for w in wb_summaries), default=0.0), 3)

    dim_mismatches = [
        f"{wb} p{p['page']} (LO={p['lo_width']}x{p['lo_height']} vs x6={p['x6_width']}x{p['x6_height']})"
        for wb, p in all_png_pages
        if not p.get("dim_match", True)
    ]
    dim_match_count = len(all_png_pages) - len(dim_mismatches)
    non_blank_png = [p for _, p in all_png_pages if p["fg_px"] > 0]
    fg_exact_sorted = sorted(p["fg_exact_0lsb_pct"] for _, p in all_png_pages)
    median_fg_exact = fg_exact_sorted[len(fg_exact_sorted) // 2] if fg_exact_sorted else 0.0

    all_pdf_pages = [(rep["workbook"], p) for rep in reports for p in rep["pdf_vs_calc"]]
    n_pdf_pages = max(1, len(all_pdf_pages))
    agg_pdf = {
        "pages_compared": len(all_pdf_pages),
        "dim_match_count": sum(1 for _, p in all_pdf_pages if p.get("dim_match", True)),
        "dim_mismatch_count": sum(1 for _, p in all_pdf_pages if not p.get("dim_match", True)),
        "mean_exact_0lsb_pct": round(sum(p["exact_0lsb_pct"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_within16_pct": round(sum(p["within16_pct"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_ssim": round(sum(p["ssim"] for _, p in all_pdf_pages) / n_pdf_pages, 5),
        "mean_mae_rgb": round(sum(p["mae_rgb"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_fg_exact_0lsb_pct": round(sum(p["fg_exact_0lsb_pct"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_fg_within16_pct": round(sum(p["fg_within16_pct"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_fg_within16_1px_pct": round(sum(p["fg_within16_1px_pct"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_ink_iou_pct": round(sum(p["ink_iou_pct"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_ink_iou_1px_pct": round(sum(p["ink_iou_1px_pct"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
        "mean_fg_mae_rgb": round(sum(p["fg_mae_rgb"] for _, p in all_pdf_pages) / n_pdf_pages, 3),
    }

    agg = {
        "workbooks": len(reports),
        "pages_compared": len(all_png_pages),
        "non_blank_pages": len(non_blank_png),
        "page_count_matches": sum(1 for r in reports if r["page_count_match"]),
        "dim_match_count": dim_match_count,
        "dim_mismatch_count": len(dim_mismatches),
        "exact_100pct_pages": sum(1 for _, p in all_png_pages if p["exact_0lsb_pct"] >= 100.0 and p.get("dim_match", True)),
        "zero_iou_pages": sum(1 for _, p in all_png_pages if p["ink_iou_pct"] == 0.0),
        "mean_exact_0lsb_pct": round(sum(p["exact_0lsb_pct"] for _, p in all_png_pages) / n_pages, 3),
        "mean_within16_pct": round(sum(p["within16_pct"] for _, p in all_png_pages) / n_pages, 3),
        "mean_ssim": round(sum(p["ssim"] for _, p in all_png_pages) / n_pages, 5),
        "mean_mae_rgb": round(sum(p["mae_rgb"] for _, p in all_png_pages) / n_pages, 3),
        "mean_fg_exact_0lsb_pct": round(sum(p["fg_exact_0lsb_pct"] for _, p in all_png_pages) / n_pages, 3),
        "median_fg_exact_0lsb_pct": round(median_fg_exact, 3),
        "mean_fg_within16_pct": round(sum(p["fg_within16_pct"] for _, p in all_png_pages) / n_pages, 3),
        "mean_fg_within16_1px_pct": round(sum(p["fg_within16_1px_pct"] for _, p in all_png_pages) / n_pages, 3),
        "mean_ink_iou_pct": round(sum(p["ink_iou_pct"] for _, p in all_png_pages) / n_pages, 3),
        "mean_ink_iou_1px_pct": round(sum(p["ink_iou_1px_pct"] for _, p in all_png_pages) / n_pages, 3),
        "mean_fg_px": round(sum(p["fg_px"] for _, p in all_png_pages) / n_pages),
        "sparse_fg_pages": sum(1 for _, p in all_png_pages if p["fg_sparse"]),
        "mean_fg_mae_rgb": round(sum(p["fg_mae_rgb"] for _, p in all_png_pages) / n_pages, 3),
        "min_page_ssim": min_page_ssim,
        "min_page_within16_pct": min_page_w16,
        "min_wb_ssim": min_wb_ssim,
        "min_wb_fg_within16_1px_pct": min_wb_fg_w16_1px,
        "min_wb_ink_iou_pct": min_wb_ink_iou,
    }

    effective_max_page_mismatches = (
        args.max_page_mismatches
        if args.max_page_mismatches is not None
        else (0 if args.strict_pages else None)
    )
    effective_max_dim_mismatches = (
        args.max_dim_mismatches
        if args.max_dim_mismatches is not None
        else (0 if args.strict_dims else None)
    )

    failures = []
    if args.min_pages > 0 and agg["pages_compared"] < args.min_pages:
        failures.append(f"pages_compared {agg['pages_compared']} < --min-pages {args.min_pages}")
    if effective_max_page_mismatches is not None and len(page_mismatches) > effective_max_page_mismatches:
        failures.append(
            f"page-parity failed ({len(page_mismatches)} mismatch(es) > allowed {effective_max_page_mismatches}): {', '.join(page_mismatches)}"
        )
    if effective_max_dim_mismatches is not None and len(dim_mismatches) > effective_max_dim_mismatches:
        failures.append(
            f"dim-parity failed ({len(dim_mismatches)} mismatch(es) > allowed {effective_max_dim_mismatches}): {', '.join(dim_mismatches[:10])}"
        )
    if agg["mean_ssim"] < args.min_ssim:
        failures.append(f"mean SSIM {agg['mean_ssim']:.5f} < --min-ssim {args.min_ssim:.5f}")
    if agg["mean_within16_pct"] < args.min_w16:
        failures.append(f"mean whole within16 {agg['mean_within16_pct']:.2f}% < --min-w16 {args.min_w16:.2f}%")
    if agg["mean_fg_exact_0lsb_pct"] < args.min_fg_exact:
        failures.append(f"mean FG exact {agg['mean_fg_exact_0lsb_pct']:.2f}% < --min-fg-exact {args.min_fg_exact:.2f}%")
    if agg["mean_fg_within16_pct"] < args.min_fg_w16:
        failures.append(f"mean FG within16 {agg['mean_fg_within16_pct']:.2f}% < --min-fg-w16 {args.min_fg_w16:.2f}%")
    if agg["mean_fg_within16_1px_pct"] < args.min_fg_w16_1px:
        failures.append(
            f"mean FG +/-1px within16 {agg['mean_fg_within16_1px_pct']:.2f}% < --min-fg-w16-1px {args.min_fg_w16_1px:.2f}%"
        )
    if agg["mean_ink_iou_pct"] < args.min_ink_iou:
        failures.append(f"mean Ink IoU {agg['mean_ink_iou_pct']:.2f}% < --min-ink-iou {args.min_ink_iou:.2f}%")
    for wb_name, p in all_png_pages:
        if p["ssim"] < args.min_page_ssim:
            failures.append(
                f"per-page SSIM floor failed on {wb_name} p{p['page']}: {p['ssim']:.5f} < --min-page-ssim {args.min_page_ssim:.5f}"
            )
        if p["within16_pct"] < args.min_page_w16:
            failures.append(
                f"per-page w16 floor failed on {wb_name} p{p['page']}: {p['within16_pct']:.2f}% < --min-page-w16 {args.min_page_w16:.2f}%"
            )
    for w in wb_summaries:
        if w["mean_ssim"] < args.min_wb_ssim:
            failures.append(
                f"per-workbook SSIM floor failed on {w['workbook']}: {w['mean_ssim']:.5f} < --min-wb-ssim {args.min_wb_ssim:.5f}"
            )
        if w["mean_fg_within16_1px_pct"] < args.min_wb_fg_w16_1px:
            failures.append(
                f"per-workbook FG +/-1px floor failed on {w['workbook']}: {w['mean_fg_within16_1px_pct']:.2f}% < --min-wb-fg-w16-1px {args.min_wb_fg_w16_1px:.2f}%"
            )
        if w["mean_ink_iou_pct"] < args.min_wb_ink_iou:
            failures.append(
                f"per-workbook Ink IoU floor failed on {w['workbook']}: {w['mean_ink_iou_pct']:.2f}% < --min-wb-ink-iou {args.min_wb_ink_iou:.2f}%"
            )

    active_profile = (
        ("linux" if sys.platform.startswith("linux") else "macos")
        if args.baseline_profile == "auto"
        else args.baseline_profile
    )

    # Optional per-workbook and per-page regression ratchet against docs/visual-baseline.json
    if args.baseline:
        base_path = pathlib.Path(args.baseline)
        if not base_path.is_file():
            failures.append(f"missing baseline file: {base_path}")
        else:
            base = json.loads(base_path.read_text(encoding="utf-8"))
            profiles = base.get("profiles")
            profile_ssim_mode = None
            if isinstance(profiles, dict) and active_profile in profiles:
                prof_obj = profiles[active_profile]
                base_wb_list = prof_obj.get("workbooks", [])
                profile_ssim_mode = prof_obj.get("ssim_mode")
                print(f"Using visual baseline profile '{active_profile}' ({len(base_wb_list)} workbooks)")
            else:
                base_wb_list = base.get("workbooks", [])
                profile_ssim_mode = base.get("ssim_mode")
                print(f"Using top-level visual baseline ({len(base_wb_list)} workbooks)")
            eff_max_ssim_drop = args.max_ssim_drop
            if profile_ssim_mode != "full_8x8_64px":
                eff_max_ssim_drop = args.max_ssim_drop + 0.10
                print(
                    f"NOTE: baseline profile '{active_profile}' uses legacy 2x2-subsampled SSIM; "
                    f"applying +0.10 metric-migration allowance (effective max_ssim_drop={eff_max_ssim_drop:.3f}) "
                    "until re-baselined with full 64/64 SSIM."
                )
            base_wbs = {wb["workbook"]: wb for wb in base_wb_list}
            cur_wbs = {w["workbook"]: w for w in wb_summaries}
            cur_pages_by_wb = {r["workbook"]: {p["page"]: p for p in r["png_vs_calc"]} for r in reports}
            for wb_name, b_wb in base_wbs.items():
                if wb_name not in cur_wbs:
                    failures.append(f"baseline ratchet: missing workbook {wb_name} in current run")
                    continue
                c_wb = cur_wbs[wb_name]
                if c_wb["mean_ssim"] + eff_max_ssim_drop < b_wb["mean_ssim"]:
                    failures.append(
                        f"ratchet workbook SSIM regression on {wb_name}: {c_wb['mean_ssim']:.5f} < baseline {b_wb['mean_ssim']:.5f} - {eff_max_ssim_drop:.3f}"
                    )
                if c_wb["mean_fg_exact_0lsb_pct"] + args.max_fg_drop < b_wb["mean_fg_exact_0lsb_pct"]:
                    failures.append(
                        f"ratchet workbook FG exact regression on {wb_name}: {c_wb['mean_fg_exact_0lsb_pct']:.2f}% < baseline {b_wb['mean_fg_exact_0lsb_pct']:.2f}% - {args.max_fg_drop:.2f}"
                    )
                if c_wb["mean_fg_within16_pct"] + args.max_fg_drop < b_wb["mean_fg_within16_pct"]:
                    failures.append(
                        f"ratchet workbook FG w16 regression on {wb_name}: {c_wb['mean_fg_within16_pct']:.2f}% < baseline {b_wb['mean_fg_within16_pct']:.2f}% - {args.max_fg_drop:.2f}"
                    )
                if c_wb["mean_ink_iou_pct"] + args.max_iou_drop < b_wb["mean_ink_iou_pct"]:
                    failures.append(
                        f"ratchet workbook Ink IoU regression on {wb_name}: {c_wb['mean_ink_iou_pct']:.2f}% < baseline {b_wb['mean_ink_iou_pct']:.2f}% - {args.max_iou_drop:.2f}"
                    )
                c_pages = cur_pages_by_wb.get(wb_name, {})
                for b_pg in b_wb.get("pages_detail", []):
                    pno = b_pg["page"]
                    if pno not in c_pages:
                        failures.append(f"baseline ratchet: missing {wb_name} p{pno} in current run")
                        continue
                    c_pg = c_pages[pno]
                    if c_pg["ssim"] + eff_max_ssim_drop < b_pg["ssim"]:
                        failures.append(
                            f"ratchet per-page SSIM regression on {wb_name} p{pno}: {c_pg['ssim']:.5f} < baseline {b_pg['ssim']:.5f} - {eff_max_ssim_drop:.3f}"
                        )

    if args.write_baseline:
        new_wbs = [
            {
                **w,
                "pages_detail": [
                    {
                        "page": p["page"],
                        "ssim": p["ssim"],
                        "within16_pct": p["within16_pct"],
                        "fg_exact_0lsb_pct": p["fg_exact_0lsb_pct"],
                        "fg_within16_pct": p["fg_within16_pct"],
                        "fg_within16_1px_pct": p["fg_within16_1px_pct"],
                        "ink_iou_pct": p["ink_iou_pct"],
                        "ink_iou_1px_pct": p["ink_iou_1px_pct"],
                        "fg_px": p["fg_px"],
                        "fg_pct_of_page": p["fg_pct_of_page"],
                        "lo_width": p["lo_width"],
                        "lo_height": p["lo_height"],
                        "x6_width": p["x6_width"],
                        "x6_height": p["x6_height"],
                        "dim_match": p["dim_match"],
                    }
                    for p in next(r["png_vs_calc"] for r in reports if r["workbook"] == w["workbook"])
                ],
            }
            for w in wb_summaries
        ]
        bp = pathlib.Path(args.write_baseline)
        existing_profiles = {}
        if bp.is_file():
            try:
                old = json.loads(bp.read_text(encoding="utf-8"))
                if isinstance(old.get("profiles"), dict):
                    existing_profiles = old["profiles"]
            except (OSError, json.JSONDecodeError):
                pass

        # Monotonic baseline guard: refuse to overwrite an existing profile with regressed aggregates
        if not args.allow_regression and active_profile in existing_profiles:
            prev_agg = existing_profiles[active_profile].get("aggregate_png", {})
            regressions = []
            if prev_agg.get("workbooks") == agg["workbooks"]:
                if agg["page_count_matches"] < prev_agg.get("page_count_matches", 0):
                    regressions.append(
                        f"page_count_matches regressed {agg['page_count_matches']} < {prev_agg['page_count_matches']}"
                    )
                if agg["mean_ssim"] + 1e-4 < prev_agg.get("mean_ssim", 0.0):
                    regressions.append(
                        f"mean_ssim regressed {agg['mean_ssim']:.5f} < {prev_agg['mean_ssim']:.5f}"
                    )
                if agg["mean_fg_within16_pct"] + 0.05 < prev_agg.get("mean_fg_within16_pct", 0.0):
                    regressions.append(
                        f"mean_fg_within16_pct regressed {agg['mean_fg_within16_pct']:.3f}% < {prev_agg['mean_fg_within16_pct']:.3f}%"
                    )
                if agg["mean_ink_iou_pct"] + 0.05 < prev_agg.get("mean_ink_iou_pct", 0.0):
                    regressions.append(
                        f"mean_ink_iou_pct regressed {agg['mean_ink_iou_pct']:.3f}% < {prev_agg['mean_ink_iou_pct']:.3f}%"
                    )
            if regressions:
                for msg in regressions:
                    sys.stderr.write(f"MONOTONIC BASELINE GUARD FAIL ({active_profile}): {msg}\n")
                sys.stderr.write(
                    "Refusing to write regressed baseline JSON (pass --allow-regression only for intentional calibration).\n"
                )
                return 1

        existing_profiles[active_profile] = {
            "reference_engine": f"{active_profile} headless reference engine",
            "ssim_mode": "full_8x8_64px",
            "aggregate_png": agg,
            "workbooks": new_wbs,
        }
        base_out = {
            "schema_version": 2,
            "dpi": args.dpi,
            "ratchet_defaults": {
                "max_ssim_drop": args.max_ssim_drop,
                "max_fg_drop": args.max_fg_drop,
                "max_iou_drop": args.max_iou_drop,
            },
            "profiles": existing_profiles,
            "aggregate_png": existing_profiles.get("macos", {}).get("aggregate_png", agg),
            "workbooks": existing_profiles.get("macos", {}).get("workbooks", new_wbs),
        }
        bp.parent.mkdir(parents=True, exist_ok=True)
        bp.write_text(json.dumps(base_out, indent=2) + "\n", encoding="utf-8")
        print(f"Wrote visual baseline JSON ({active_profile} profile) -> {bp}")

    summary = {
        "dpi": args.dpi,
        "aggregate_png": agg,
        "aggregate_pdf": agg_pdf,
        "dim_mismatches": dim_mismatches,
        "workbook_summaries": wb_summaries,
        "thresholds": {
            "strict_pages": args.strict_pages,
            "max_page_mismatches": effective_max_page_mismatches,
            "strict_dims": args.strict_dims,
            "max_dim_mismatches": effective_max_dim_mismatches,
            "min_ssim": args.min_ssim,
            "min_w16": args.min_w16,
            "min_fg_exact": args.min_fg_exact,
            "min_fg_w16": args.min_fg_w16,
            "min_fg_w16_1px": args.min_fg_w16_1px,
            "min_ink_iou": args.min_ink_iou,
            "min_page_ssim": args.min_page_ssim,
            "min_page_w16": args.min_page_w16,
            "min_wb_ssim": args.min_wb_ssim,
            "min_wb_fg_w16_1px": args.min_wb_fg_w16_1px,
            "min_wb_ink_iou": args.min_wb_ink_iou,
        },
        "failures": failures,
        "reports": reports,
    }
    summary_path = out_dir / "visual_parity_summary.json"
    summary_path.write_text(json.dumps(summary, indent=2), encoding="utf-8")

    print(
        f"\nAGGREGATE ({agg['workbooks']} workbooks, {agg['pages_compared']} pages, "
        f"pages_match={agg['page_count_matches']}/{agg['workbooks']}, "
        f"dims_match={agg['dim_match_count']}/{agg['pages_compared']}, "
        f"exact_100pct={agg['exact_100pct_pages']}/{agg['pages_compared']}): "
        f"whole exact={agg['mean_exact_0lsb_pct']:.2f}% w16={agg['mean_within16_pct']:.2f}% "
        f"SSIM={agg['mean_ssim']:.4f} MAE={agg['mean_mae_rgb']:.2f} | "
        f"FG exact={agg['mean_fg_exact_0lsb_pct']:.2f}% (med={agg['median_fg_exact_0lsb_pct']:.2f}%) "
        f"w16={agg['mean_fg_within16_pct']:.2f}% +/-1px={agg['mean_fg_within16_1px_pct']:.2f}% "
        f"IoU={agg['mean_ink_iou_pct']:.2f}% IoU±1={agg['mean_ink_iou_1px_pct']:.2f}% MAE={agg['mean_fg_mae_rgb']:.2f} "
        f"(mean_fg_px={agg['mean_fg_px']}, sparse_pages={agg['sparse_fg_pages']}, zero_iou={agg['zero_iou_pages']})\n"
        f"PDF AGGREGATE: dims_match={agg_pdf['dim_match_count']}/{agg_pdf['pages_compared']} "
        f"whole exact={agg_pdf['mean_exact_0lsb_pct']:.2f}% w16={agg_pdf['mean_within16_pct']:.2f}% "
        f"SSIM={agg_pdf['mean_ssim']:.4f} | FG exact={agg_pdf['mean_fg_exact_0lsb_pct']:.2f}% "
        f"w16={agg_pdf['mean_fg_within16_pct']:.2f}% IoU={agg_pdf['mean_ink_iou_pct']:.2f}%\n"
        f"FLOORS: min_page_ssim={min_page_ssim:.4f} min_page_w16={min_page_w16:.2f}% "
        f"min_wb_ssim={min_wb_ssim:.4f} min_wb_fg_1px={min_wb_fg_w16_1px:.2f}% min_wb_ink_iou={min_wb_ink_iou:.2f}%"
    )
    print(f"Wrote honest visual parity report -> {summary_path}")

    if failures:
        for f in failures:
            sys.stderr.write(f"VISUAL PARITY GATE FAIL: {f}\n")
        return 1
    print("VISUAL PARITY GATE PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
