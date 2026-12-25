#!/usr/bin/env python3
"""
Offline-capable wasm32-unknown-unknown builder, native HTML5 Canvas2D Web Studio packager,
and functional Node.js WASM runtime verifier for xlsx6.
"""

import argparse
import base64
import gzip
import os
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WEB_DEMO_DIR = ROOT / "web-demo"


def build_env() -> dict[str, str]:
    env = os.environ.copy()
    extra = [
        "/opt/homebrew/bin",
        "/opt/homebrew/opt/llvm/bin",
        "/usr/local/bin",
    ]
    cur = env.get("PATH", "")
    env["PATH"] = ":".join(extra + ([cur] if cur else []))
    return env


def has_wasm_linker(sysroot: str, env: dict[str, str]) -> str | None:
    for name in ("rust-lld", "wasm-ld"):
        w = shutil.which(name, path=env.get("PATH"))
        if w:
            return w
    for cand in pathlib.Path(sysroot).glob("lib/rustlib/*/bin/rust-lld"):
        if cand.exists():
            return str(cand)
    return None


def compile_wasm32(env: dict[str, str]) -> pathlib.Path:
    sysroot = subprocess.run(
        ["rustc", "--print", "sysroot"],
        capture_output=True,
        text=True,
        check=True,
        env=env,
    ).stdout.strip()
    wasm_target_dir = pathlib.Path(sysroot) / "lib/rustlib/wasm32-unknown-unknown"
    vendor_dir = pathlib.Path(sysroot) / "lib/rustlib/src/rust/library/vendor"
    linker = has_wasm_linker(sysroot, env)
    staged_wasm = WEB_DEMO_DIR / "xlsx6_wasm_bridge.wasm"

    if not wasm_target_dir.exists() and not vendor_dir.exists():
        if staged_wasm.is_file():
            print(
                f"[wasm32] wasm32-unknown-unknown target not installed in {sysroot}; "
                f"reusing staged {staged_wasm} ({staged_wasm.stat().st_size:,} B)"
            )
            return staged_wasm
        raise RuntimeError(
            f"Neither wasm32 target ({wasm_target_dir}), rust-src vendor ({vendor_dir}), "
            f"nor staged {staged_wasm} found. Install with `rustup target add wasm32-unknown-unknown`."
        )

    build_env_vars = env.copy()
    check_cmd = ["cargo", "check", "--target", "wasm32-unknown-unknown", "--workspace", "--bins", "--lib"]
    rlib_cmd = ["cargo", "build", "--release", "--target", "wasm32-unknown-unknown", "--workspace", "--lib"]
    bin_cmd = ["cargo", "build", "--release", "--target", "wasm32-unknown-unknown", "-p", "xlsx6-edit", "--bin", "xlsx6_wasm_bridge"]

    if not wasm_target_dir.exists():
        print(f"[wasm32] Building std+panic_abort offline from {vendor_dir} ...")
        build_env_vars["RUSTC_BOOTSTRAP"] = "1"
        offline_flags = [
            "--offline",
            "--config",
            'source.crates-io.replace-with="vendored-sources"',
            "--config",
            f'source.vendored-sources.directory="{vendor_dir}"',
            "-Z",
            "build-std=std,panic_abort",
        ]
        check_cmd[2:2] = offline_flags
        rlib_cmd[2:2] = offline_flags
        bin_cmd[2:2] = offline_flags
    else:
        print(f"[wasm32] Using pre-installed target sysroot at {wasm_target_dir} ...")

    check_env = build_env_vars.copy()
    check_env["RUSTFLAGS"] = "-D warnings"
    subprocess.run(check_cmd, cwd=str(ROOT), check=True, env=check_env)

    if linker is not None:
        link_flags = "-C link-arg=--export-table -C strip=symbols"
        if os.path.basename(linker) == "wasm-ld":
            link_flags += f" -C linker={linker}"
        bin_env = build_env_vars.copy()
        bin_env["RUSTFLAGS"] = link_flags
        bin_cmd.extend([
            "--config", 'profile.release.lto="fat"',
            "--config", 'profile.release.opt-level="z"',
            "--config", 'profile.release.codegen-units=1',
            "--config", 'profile.release.panic="abort"',
        ])
        subprocess.run(bin_cmd, cwd=str(ROOT), check=True, env=bin_env)
        wasm_out = ROOT / "target/wasm32-unknown-unknown/release/xlsx6_wasm_bridge.wasm"
        if not wasm_out.exists():
            raise RuntimeError(f"Expected Wasm output missing: {wasm_out}")
        return wasm_out

    print(
        "[wasm32] No local wasm-ld/rust-lld found; compiling workspace crates to wasm32 .rlib "
        "and reusing staged web-demo/xlsx6_wasm_bridge.wasm ..."
    )
    rlib_env = build_env_vars.copy()
    rlib_env["RUSTFLAGS"] = "-D warnings"
    subprocess.run(rlib_cmd, cwd=str(ROOT), check=True, env=rlib_env)
    if not staged_wasm.exists():
        raise RuntimeError(f"wasm-ld not installed and {staged_wasm} missing")
    return staged_wasm


JS_NATIVE_CANVAS2D_RENDERER = r"""
const CANVAS_FONT_STACK = 'system-ui, -apple-system, "Segoe UI", Roboto, "Noto Sans KR", "Helvetica Neue", Arial, sans-serif';

function colToLetters(col) {
  let c = col;
  let out = "";
  while (c > 0) {
    const rem = (c - 1) % 26;
    out = String.fromCharCode(65 + rem) + out;
    c = Math.floor((c - 1) / 26);
  }
  return out;
}

function argbToCss(argb) {
  const u = argb >>> 0;
  const a = ((u >>> 24) & 0xFF) / 255;
  const r = (u >>> 16) & 0xFF;
  const g = (u >>> 8) & 0xFF;
  const b = u & 0xFF;
  if (a >= 0.999) {
    return "rgb(" + r + "," + g + "," + b + ")";
  }
  return "rgba(" + r + "," + g + "," + b + "," + a.toFixed(3) + ")";
}

function drawVectorIcon(ctx, shape, colorCss, x, y, size) {
  const cx = x + size * 0.5;
  const cy = y + size * 0.5;
  const r = size * 0.44;
  ctx.save();
  ctx.fillStyle = colorCss;
  ctx.strokeStyle = colorCss;
  ctx.lineWidth = Math.max(1, size * 0.12);
  ctx.lineJoin = "round";

  if (shape === "arrow_up") {
    ctx.beginPath();
    ctx.moveTo(cx, y + size * 0.08);
    ctx.lineTo(x + size * 0.9, y + size * 0.48);
    ctx.lineTo(x + size * 0.64, y + size * 0.48);
    ctx.lineTo(x + size * 0.64, y + size * 0.92);
    ctx.lineTo(x + size * 0.36, y + size * 0.92);
    ctx.lineTo(x + size * 0.36, y + size * 0.48);
    ctx.lineTo(x + size * 0.1, y + size * 0.48);
    ctx.closePath();
    ctx.fill();
  } else if (shape === "arrow_down") {
    ctx.beginPath();
    ctx.moveTo(cx, y + size * 0.92);
    ctx.lineTo(x + size * 0.9, y + size * 0.52);
    ctx.lineTo(x + size * 0.64, y + size * 0.52);
    ctx.lineTo(x + size * 0.64, y + size * 0.08);
    ctx.lineTo(x + size * 0.36, y + size * 0.08);
    ctx.lineTo(x + size * 0.36, y + size * 0.52);
    ctx.lineTo(x + size * 0.1, y + size * 0.52);
    ctx.closePath();
    ctx.fill();
  } else if (shape === "arrow_right") {
    ctx.beginPath();
    ctx.moveTo(x + size * 0.92, cy);
    ctx.lineTo(x + size * 0.52, y + size * 0.12);
    ctx.lineTo(x + size * 0.52, y + size * 0.36);
    ctx.lineTo(x + size * 0.08, y + size * 0.36);
    ctx.lineTo(x + size * 0.08, y + size * 0.64);
    ctx.lineTo(x + size * 0.52, y + size * 0.64);
    ctx.lineTo(x + size * 0.52, y + size * 0.88);
    ctx.closePath();
    ctx.fill();
  } else if (shape === "circle") {
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fill();
  } else if (shape === "tri_up") {
    ctx.beginPath();
    ctx.moveTo(cx, y + size * 0.12);
    ctx.lineTo(x + size * 0.9, y + size * 0.88);
    ctx.lineTo(x + size * 0.1, y + size * 0.88);
    ctx.closePath();
    ctx.fill();
  } else if (shape === "tri_down") {
    ctx.beginPath();
    ctx.moveTo(x + size * 0.1, y + size * 0.12);
    ctx.lineTo(x + size * 0.9, y + size * 0.12);
    ctx.lineTo(cx, y + size * 0.88);
    ctx.closePath();
    ctx.fill();
  } else if (shape === "dash") {
    ctx.fillRect(x + size * 0.12, cy - size * 0.14, size * 0.76, size * 0.28);
  } else if (shape === "flag") {
    ctx.fillRect(x + size * 0.16, y + size * 0.1, size * 0.14, size * 0.82);
    ctx.beginPath();
    ctx.moveTo(x + size * 0.28, y + size * 0.12);
    ctx.lineTo(x + size * 0.88, y + size * 0.28);
    ctx.lineTo(x + size * 0.28, y + size * 0.54);
    ctx.closePath();
    ctx.fill();
  } else if (shape === "star") {
    ctx.beginPath();
    for (let i = 0; i < 10; i++) {
      const ang = -Math.PI / 2 + (i * Math.PI) / 5;
      const rad = i % 2 === 0 ? r : r * 0.44;
      const px = cx + Math.cos(ang) * rad;
      const py = cy + Math.sin(ang) * rad;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.closePath();
    ctx.fill();
  } else if (typeof shape === "string" && shape.startsWith("box_")) {
    const level = Math.max(0, Math.min(4, parseInt(shape.slice(4), 10) || 0));
    const pad = size * 0.1;
    const bw = size - pad * 2;
    const bh = size - pad * 2;
    ctx.strokeRect(x + pad, y + pad, bw, bh);
    if (level > 0) {
      const fillH = (bh * level) / 4;
      ctx.fillRect(x + pad, y + pad + (bh - fillH), bw, fillH);
    }
  }
  ctx.restore();
}

function drawBorderSegment(ctx, seg, s) {
  const colorCss = argbToCss(seg.color_argb);
  ctx.save();
  ctx.strokeStyle = colorCss;
  ctx.lineCap = "butt";
  const snap = 0.5 * s;

  if (seg.style === "double") {
    ctx.lineWidth = s;
    ctx.setLineDash([]);
    ctx.beginPath();
    if (seg.is_horizontal) {
      ctx.moveTo(seg.x1, seg.y1 - s + snap);
      ctx.lineTo(seg.x2, seg.y1 - s + snap);
      ctx.moveTo(seg.x1, seg.y1 + s + snap);
      ctx.lineTo(seg.x2, seg.y1 + s + snap);
    } else {
      ctx.moveTo(seg.x1 - s + snap, seg.y1);
      ctx.lineTo(seg.x1 - s + snap, seg.y2);
      ctx.moveTo(seg.x1 + s + snap, seg.y1);
      ctx.lineTo(seg.x1 + s + snap, seg.y2);
    }
    ctx.stroke();
    ctx.restore();
    return;
  }

  let lw = s;
  if (seg.style === "medium") lw = 2 * s;
  else if (seg.style === "thick") lw = 3 * s;

  ctx.lineWidth = lw;
  if (seg.style === "dashed") ctx.setLineDash([4 * s, 2 * s]);
  else if (seg.style === "dotted") ctx.setLineDash([s, s]);
  else ctx.setLineDash([]);

  ctx.beginPath();
  if (seg.is_horizontal) {
    const y = seg.y1 + snap;
    ctx.moveTo(seg.x1, y);
    ctx.lineTo(seg.x2, y);
  } else {
    const x = seg.x1 + snap;
    ctx.moveTo(x, seg.y1);
    ctx.lineTo(x, seg.y2);
  }
  ctx.stroke();
  ctx.restore();
}

function renderSceneCanvas2D(canvas, scene, zoomFactor) {
  const t0 = performance.now();
  const s = Math.max(1, scene.dpi_scale || 1);
  const dpr = Math.max(1, window.devicePixelRatio || 1);
  const zoom = zoomFactor || 1;
  const W = scene.canvas_width;
  const H = scene.canvas_height;
  const cssW = Math.round((W / s) * zoom);
  const cssH = Math.round((H / s) * zoom);
  const backingW = Math.max(1, Math.round(cssW * dpr));
  const backingH = Math.max(1, Math.round(cssH * dpr));

  if (canvas.width !== backingW || canvas.height !== backingH) {
    canvas.width = backingW;
    canvas.height = backingH;
  }
  canvas.style.width = cssW + "px";
  canvas.style.height = cssH + "px";

  const ctx = canvas.getContext("2d");
  ctx.save();
  ctx.setTransform((dpr * zoom) / s, 0, 0, (dpr * zoom) / s, 0, 0);

  // 1. Sheet paper background
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, W, H);

  const ox = scene.origin_x;
  const oy = scene.origin_y;
  const dataW = Math.max(0, W - ox);
  const dataH = Math.max(0, H - oy);

  // Clip data pane
  ctx.save();
  ctx.beginPath();
  ctx.rect(ox, oy, dataW, dataH);
  ctx.clip();

  // 2. Cell background fills
  for (const c of scene.cells) {
    if (c.bg_argb !== null && c.bg_argb !== undefined) {
      ctx.fillStyle = argbToCss(c.bg_argb);
      ctx.fillRect(c.x, c.y, c.width, c.height);
    }
  }

  // 3. Conditional Formatting DataBars
  for (const c of scene.cells) {
    if (!c.data_bar) continue;
    const db = c.data_bar;
    ctx.save();
    ctx.beginPath();
    ctx.rect(c.x, c.y, c.width, c.height);
    ctx.clip();
    ctx.fillStyle = argbToCss(db.fill_argb);
    ctx.fillRect(db.bar_x, db.bar_y, db.bar_w, db.bar_h);
    if (db.border_argb !== null && db.border_argb !== undefined) {
      ctx.strokeStyle = argbToCss(db.border_argb);
      ctx.lineWidth = s;
      ctx.strokeRect(db.bar_x + 0.5 * s, db.bar_y + 0.5 * s, Math.max(0, db.bar_w - s), Math.max(0, db.bar_h - s));
    }
    if (db.axis_x !== null && db.axis_x !== undefined && db.axis_argb !== null && db.axis_argb !== undefined) {
      ctx.strokeStyle = argbToCss(db.axis_argb);
      ctx.lineWidth = s;
      ctx.setLineDash([2 * s, 2 * s]);
      ctx.beginPath();
      ctx.moveTo(db.axis_x + 0.5 * s, c.y + s);
      ctx.lineTo(db.axis_x + 0.5 * s, c.y + c.height - s);
      ctx.stroke();
      ctx.setLineDash([]);
    }
    ctx.restore();
  }

  // 4. Crisp gridlines
  if (scene.show_gridlines && Array.isArray(scene.gridlines)) {
    ctx.save();
    ctx.strokeStyle = "#e2e8f0";
    ctx.lineWidth = s;
    ctx.beginPath();
    for (const [x1, y1, x2, y2] of scene.gridlines) {
      if (y1 === y2) {
        ctx.moveTo(x1, y1 + 0.5 * s);
        ctx.lineTo(x2, y2 + 0.5 * s);
      } else {
        ctx.moveTo(x1 + 0.5 * s, y1);
        ctx.lineTo(x2 + 0.5 * s, y2);
      }
    }
    ctx.stroke();
    ctx.restore();
  }

  // 5. Cell vector icons and native Canvas2D typography
  const fontPx = Math.round(11 * s);
  const lineH = Math.round(13.5 * s);
  const padX = 5 * s;
  const padY = 2 * s;

  for (const c of scene.cells) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(c.clip_x, c.y, c.clip_width, c.height);
    ctx.clip();

    let iconPad = 0;
    if (c.icon) {
      const [shape, icCol] = c.icon;
      const iconSz = 10 * s;
      const ix = c.x + 4 * s;
      const iy = c.y + (c.height - iconSz) * 0.5;
      drawVectorIcon(ctx, shape, argbToCss(icCol), ix, iy, iconSz);
      iconPad = 14 * s;
    }

    if (c.show_value && Array.isArray(c.text_lines) && c.text_lines.length > 0) {
      const fontStyle = (c.italic ? "italic " : "") + (c.bold ? "700 " : "400 ") + fontPx + "px " + CANVAS_FONT_STACK;
      ctx.font = fontStyle;
      ctx.fillStyle = argbToCss(c.fg_argb);
      ctx.textBaseline = "middle";
      ctx.textAlign = "left";

      const blockH = c.text_lines.length * lineH;
      let startY;
      if (c.v_align === "top") {
        startY = c.y + padY + lineH * 0.5;
      } else if (c.v_align === "center") {
        startY = c.y + (c.height - blockH) * 0.5 + lineH * 0.5;
      } else {
        startY = c.y + c.height - padY - blockH + lineH * 0.5;
      }

      const btnPad = c.autofilter_button !== null && c.autofilter_button !== undefined ? 15 * s : 0;
      const indent = c.indent_px || 0;

      for (let li = 0; li < c.text_lines.length; li++) {
        const line = c.text_lines[li];
        const tw = ctx.measureText(line).width;
        let tx;
        if (c.h_align === "right") {
          tx = c.x + c.width - padX - btnPad - indent - tw;
        } else if (c.h_align === "center") {
          tx = c.x + iconPad + (c.width - iconPad - btnPad - tw) * 0.5;
        } else {
          tx = c.x + padX + iconPad + indent;
        }
        const ty = startY + li * lineH;
        ctx.fillText(line, tx, ty);

        if (tw > 0 && (c.underline || c.strike)) {
          ctx.strokeStyle = argbToCss(c.fg_argb);
          ctx.lineWidth = Math.max(1, s);
          if (c.underline) {
            const uy = Math.round(ty + fontPx * 0.45) + 0.5 * s;
            ctx.beginPath();
            ctx.moveTo(tx, uy);
            ctx.lineTo(tx + tw, uy);
            ctx.stroke();
          }
          if (c.strike) {
            const sy = Math.round(ty) + 0.5 * s;
            ctx.beginPath();
            ctx.moveTo(tx, sy);
            ctx.lineTo(tx + tw, sy);
            ctx.stroke();
          }
        }
      }
    }
    ctx.restore();
  }

  // 6. Crisp cell borders
  if (Array.isArray(scene.borders)) {
    for (const seg of scene.borders) {
      drawBorderSegment(ctx, seg, s);
    }
  }

  // 7. Freeze panes dividers
  if (scene.freeze_x !== null && scene.freeze_x !== undefined) {
    ctx.fillStyle = "#64748b";
    ctx.fillRect(scene.freeze_x - s, oy, 2 * s, dataH);
  }
  if (scene.freeze_y !== null && scene.freeze_y !== undefined) {
    ctx.fillStyle = "#64748b";
    ctx.fillRect(ox, scene.freeze_y - s, dataW, 2 * s);
  }

  // 8. Selection range tint, ring & fill handle
  if (scene.selection) {
    const [rx, ry, rw, rh] = scene.selection.range_box;
    ctx.fillStyle = "rgba(37, 99, 235, 0.11)";
    if (scene.selection.active_box) {
      const [ax, ay, aw, ah] = scene.selection.active_box;
      if (ay > ry) ctx.fillRect(rx, ry, rw, ay - ry);
      if (ry + rh > ay + ah) ctx.fillRect(rx, ay + ah, rw, ry + rh - (ay + ah));
      if (ax > rx) ctx.fillRect(rx, ay, ax - rx, ah);
      if (rx + rw > ax + aw) ctx.fillRect(ax + aw, ay, rx + rw - (ax + aw), ah);
    } else {
      ctx.fillRect(rx, ry, rw, rh);
    }

    ctx.strokeStyle = "#2563eb";
    ctx.lineWidth = 2 * s;
    ctx.strokeRect(rx + s, ry + s, Math.max(0, rw - 2 * s), Math.max(0, rh - 2 * s));

    const hSz = 6 * s;
    const hx = rx + rw - 3 * s;
    const hy = ry + rh - 3 * s;
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(hx - s, hy - s, hSz + 2 * s, hSz + 2 * s);
    ctx.fillStyle = "#2563eb";
    ctx.fillRect(hx, hy, hSz, hSz);
  }

  // 9. Cell note triangles & AutoFilter dropdown buttons
  for (const c of scene.cells) {
    if (!c.has_note && (c.autofilter_button === null || c.autofilter_button === undefined)) continue;
    ctx.save();
    ctx.beginPath();
    ctx.rect(c.x, c.y, c.width, c.height);
    ctx.clip();

    if (c.has_note) {
      const tri = 6 * s;
      ctx.fillStyle = "#dc2626";
      ctx.beginPath();
      ctx.moveTo(c.x + c.width, c.y);
      ctx.lineTo(c.x + c.width - tri, c.y);
      ctx.lineTo(c.x + c.width, c.y + tri);
      ctx.closePath();
      ctx.fill();
    }

    if (c.autofilter_button !== null && c.autofilter_button !== undefined) {
      const btn = 12 * s;
      const bx = c.x + c.width - btn - 2 * s;
      const by = c.y + (c.height - btn) * 0.5;
      ctx.fillStyle = c.autofilter_button ? "#dbeafe" : "#f1f5f9";
      ctx.fillRect(bx, by, btn, btn);
      ctx.strokeStyle = c.autofilter_button ? "#2563eb" : "#cbd5e1";
      ctx.lineWidth = s;
      ctx.strokeRect(bx + 0.5 * s, by + 0.5 * s, btn - s, btn - s);

      ctx.fillStyle = c.autofilter_button ? "#1d4ed8" : "#334155";
      ctx.beginPath();
      ctx.moveTo(bx + 3 * s, by + 4.5 * s);
      ctx.lineTo(bx + btn - 3 * s, by + 4.5 * s);
      ctx.lineTo(bx + btn * 0.5, by + btn - 3.5 * s);
      ctx.closePath();
      ctx.fill();
    }
    ctx.restore();
  }

  ctx.restore(); // end data pane clip

  // 10. Crisp column & row headers
  if (scene.show_headers) {
    const hdrFontPx = Math.round(10.5 * s);
    // Corner box
    ctx.fillStyle = "#f8fafc";
    ctx.fillRect(0, 0, ox, oy);
    ctx.fillStyle = "#cbd5e1";
    ctx.fillRect(ox - s, 0, s, oy);
    ctx.fillRect(0, oy - s, ox, s);

    // Select-all corner triangle
    const tri = 7 * s;
    ctx.fillStyle = "#94a3b8";
    ctx.beginPath();
    ctx.moveTo(ox - 4 * s, oy - 4 * s);
    ctx.lineTo(ox - 4 * s - tri, oy - 4 * s);
    ctx.lineTo(ox - 4 * s, oy - 4 * s - tri);
    ctx.closePath();
    ctx.fill();

    const selColSet = new Set(scene.selected_cols || []);
    for (const slot of scene.cols || []) {
      const isSel = selColSet.has(slot.index);
      ctx.save();
      ctx.beginPath();
      ctx.rect(slot.start_px, 0, slot.size_px, oy);
      ctx.clip();

      ctx.fillStyle = isSel ? "#dbeafe" : "#f8fafc";
      ctx.fillRect(slot.start_px, 0, slot.size_px, oy);
      ctx.fillStyle = "#cbd5e1";
      ctx.fillRect(slot.start_px + slot.size_px - s, 0, s, oy);
      ctx.fillStyle = isSel ? "#2563eb" : "#cbd5e1";
      ctx.fillRect(slot.start_px, oy - (isSel ? 2 * s : s), slot.size_px, isSel ? 2 * s : s);

      const lbl = slot.label || colToLetters(slot.index);
      ctx.font = (isSel ? "700 " : "500 ") + hdrFontPx + "px " + CANVAS_FONT_STACK;
      ctx.fillStyle = isSel ? "#1d4ed8" : "#334155";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(lbl, slot.start_px + slot.size_px * 0.5, oy * 0.5);

      if (slot.hidden_before) {
        ctx.fillStyle = "#0f172a";
        ctx.fillRect(slot.start_px + s, 3 * s, 1.5 * s, oy - 6 * s);
      }
      if (slot.hidden_after) {
        ctx.fillStyle = "#0f172a";
        ctx.fillRect(slot.start_px + slot.size_px - 3.5 * s, 3 * s, 1.5 * s, oy - 6 * s);
      }
      ctx.restore();
    }

    const selRowSet = new Set(scene.selected_rows || []);
    for (const slot of scene.rows || []) {
      const isSel = selRowSet.has(slot.index);
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, slot.start_px, ox, slot.size_px);
      ctx.clip();

      ctx.fillStyle = isSel ? "#dbeafe" : "#f8fafc";
      ctx.fillRect(0, slot.start_px, ox, slot.size_px);
      ctx.fillStyle = "#cbd5e1";
      ctx.fillRect(0, slot.start_px + slot.size_px - s, ox, s);
      ctx.fillStyle = isSel ? "#2563eb" : "#cbd5e1";
      ctx.fillRect(ox - (isSel ? 2 * s : s), slot.start_px, isSel ? 2 * s : s, slot.size_px);

      const lbl = slot.label || String(slot.index);
      ctx.font = (isSel ? "700 " : "500 ") + hdrFontPx + "px " + CANVAS_FONT_STACK;
      ctx.fillStyle = isSel ? "#1d4ed8" : "#334155";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(lbl, ox * 0.5, slot.start_px + slot.size_px * 0.5);

      if (slot.hidden_before) {
        ctx.fillStyle = "#0f172a";
        ctx.fillRect(3 * s, slot.start_px + s, ox - 6 * s, 1.5 * s);
      }
      if (slot.hidden_after) {
        ctx.fillStyle = "#0f172a";
        ctx.fillRect(3 * s, slot.start_px + slot.size_px - 3.5 * s, ox - 6 * s, 1.5 * s);
      }
      ctx.restore();
    }
  }

  ctx.restore();
  return {
    cssW,
    cssH,
    backingW,
    backingH,
    dpr,
    paintMs: performance.now() - t0,
  };
}
"""


HTML_TEMPLATE = r"""<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>xlsx6 WebAssembly Studio — Native HTML5 Canvas2D + wasm32 Engine</title>
<style>
  :root {
    --bg-app: #0b1120;
    --bg-panel: #111827;
    --bg-elev: #1e293b;
    --bg-input: #0f172a;
    --border: #263248;
    --border-hi: #3b82f6;
    --text: #f1f5f9;
    --text-dim: #94a3b8;
    --accent: #2563eb;
    --accent-hi: #3b82f6;
    --ok: #10b981;
    --ok-bg: rgba(16, 185, 129, 0.14);
    --warn: #f59e0b;
    --err: #ef4444;
    --font-ui: system-ui, -apple-system, "Segoe UI", Roboto, "Noto Sans KR", sans-serif;
    --font-mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    background: var(--bg-app);
    color: var(--text);
    font-family: var(--font-ui);
    font-size: 13px;
    line-height: 1.45;
    min-height: 100vh;
    overflow-x: hidden;
  }
  .studio-shell {
    display: flex;
    flex-direction: column;
    min-height: 100vh;
    max-width: 1600px;
    margin: 0 auto;
  }
  .topbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
    background: linear-gradient(180deg, #131c31 0%, #0f172a 100%);
    border-bottom: 1px solid var(--border);
  }
  .brand-group {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .brand-logo {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-weight: 700;
    font-size: 15px;
    letter-spacing: -0.01em;
    color: #ffffff;
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    border: 1px solid var(--border);
    background: var(--bg-elev);
    color: var(--text-dim);
    white-space: nowrap;
  }
  .badge-ok {
    background: var(--ok-bg);
    color: #34d399;
    border-color: rgba(16, 185, 129, 0.35);
  }
  .badge-accent {
    background: rgba(37, 99, 235, 0.18);
    color: #93c5fd;
    border-color: rgba(59, 130, 246, 0.4);
  }
  .toolbar-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 14px;
    background: var(--bg-panel);
    border-bottom: 1px solid var(--border);
  }
  .tool-group {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding-right: 8px;
    border-right: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .tool-group:last-child { border-right: none; padding-right: 0; }
  .tool-label {
    font-size: 11px;
    color: var(--text-dim);
    margin-right: 2px;
    font-weight: 600;
  }
  button, select, .file-label {
    font-family: var(--font-ui);
    font-size: 12px;
    color: var(--text);
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 5px 9px;
    cursor: pointer;
    transition: background 0.14s, border-color 0.14s, color 0.14s;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  button:hover:not(:disabled), select:hover, .file-label:hover {
    background: #27354d;
    border-color: #475569;
  }
  button:disabled {
    opacity: 0.42;
    cursor: not-allowed;
  }
  button.active {
    background: var(--accent);
    border-color: var(--accent-hi);
    color: #ffffff;
    font-weight: 600;
  }
  button.primary {
    background: var(--accent);
    border-color: var(--accent-hi);
    color: #ffffff;
    font-weight: 600;
  }
  button.primary:hover:not(:disabled) {
    background: #1d4ed8;
  }
  .formula-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 14px;
    background: #0d1526;
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .addr-pill {
    min-width: 82px;
    text-align: center;
    font-family: var(--font-mono);
    font-weight: 700;
    font-size: 12px;
    padding: 6px 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
    color: #93c5fd;
  }
  .fx-badge {
    font-family: var(--font-mono);
    font-weight: 700;
    color: var(--text-dim);
    padding: 0 4px;
  }
  .formula-input {
    flex: 1 1 240px;
    min-width: 160px;
    font-family: var(--font-mono);
    font-size: 13px;
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px 10px;
    outline: none;
  }
  .formula-input:focus {
    border-color: var(--border-hi);
    box-shadow: 0 0 0 2px rgba(59, 130, 246, 0.22);
  }
  .workspace-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 370px;
    gap: 12px;
    padding: 12px 14px;
    flex: 1;
    align-items: start;
  }
  @media (max-width: 1024px) {
    .workspace-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .canvas-card, .inspector-card {
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .card-header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 9px 12px;
    background: rgba(15, 23, 42, 0.7);
    border-bottom: 1px solid var(--border);
  }
  .mode-tabs {
    display: inline-flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  .canvas-stage {
    padding: 12px;
    background: #090e1a;
    overflow: auto;
    display: flex;
    justify-content: flex-start;
    align-items: flex-start;
    min-height: 290px;
  }
  canvas#grid-canvas {
    background: #ffffff;
    border-radius: 4px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
    cursor: cell;
    outline: none;
  }
  .sheet-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 12px;
    background: var(--bg-panel);
    border-top: 1px solid var(--border);
  }
  .sheet-tabs {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }
  .inspector-body {
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .kv-grid {
    display: grid;
    grid-template-columns: 98px minmax(0, 1fr);
    gap: 5px 8px;
    font-size: 12px;
  }
  .kv-key {
    color: var(--text-dim);
    font-weight: 500;
  }
  .kv-val {
    font-family: var(--font-mono);
    color: var(--text);
    word-break: break-all;
  }
  .locale-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 11.5px;
  }
  .locale-table th, .locale-table td {
    padding: 4px 6px;
    border-bottom: 1px solid var(--border);
    text-align: left;
  }
  .locale-table th {
    color: var(--text-dim);
    font-weight: 600;
    width: 64px;
  }
  .locale-table td {
    font-family: var(--font-mono);
    color: #cbd5e1;
    word-break: break-all;
  }
  .json-textarea {
    width: 100%;
    min-height: 125px;
    resize: vertical;
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: #e2e8f0;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px;
    outline: none;
  }
  .json-textarea:focus {
    border-color: var(--border-hi);
  }
  .audit-log {
    font-family: var(--font-mono);
    font-size: 11px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px;
    max-height: 190px;
    overflow-y: auto;
    color: #a7f3d0;
    white-space: pre-wrap;
  }
  .toast-banner {
    position: fixed;
    bottom: 16px;
    right: 16px;
    max-width: 420px;
    padding: 10px 14px;
    border-radius: 8px;
    background: #1e293b;
    border: 1px solid var(--border-hi);
    color: var(--text);
    box-shadow: 0 10px 25px rgba(0, 0, 0, 0.5);
    font-size: 12px;
    z-index: 50;
    display: none;
  }
  .toast-banner.show { display: block; }
  .hidden { display: none !important; }
  .swatch-dot {
    display: inline-block;
    width: 11px;
    height: 11px;
    border-radius: 2px;
    border: 1px solid rgba(255,255,255,0.35);
  }
</style>
</head>
<body>
<div class="studio-shell">
  <header class="topbar">
    <div class="brand-group">
      <span class="brand-logo">
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#3b82f6" stroke-width="2.2"><rect x="3" y="3" width="18" height="18" rx="3"/><line x1="3" y1="9" x2="21" y2="9"/><line x1="9" y1="9" x2="9" y2="21"/><line x1="15" y1="9" x2="15" y2="21"/><line x1="3" y1="15" x2="21" y2="15"/></svg>
        xlsx6 WebAssembly Studio
      </span>
      <span id="wasm-status-badge" class="badge badge-accent">WASM32 부팅 중...</span>
      <span id="canvas-badge" class="badge badge-ok">Canvas2D HiDPI 대기</span>
      <span id="latency-badge" class="badge">응답 -- ms</span>
    </div>
    <div class="brand-group">
      <span class="tool-label">예제 워크북</span>
      <button type="button" id="btn-preset-kpi" class="active">KPI·데이터바·아이콘</button>
      <button type="button" id="btn-preset-filter">자동필터·SUBTOTAL</button>
      <button type="button" id="btn-preset-ets">채권·ETS·동적스필</button>
    </div>
  </header>

  <div class="toolbar-row">
    <div class="tool-group">
      <button type="button" id="btn-undo" title="실행 취소 (Ctrl+Z)">↶ 취소</button>
      <button type="button" id="btn-redo" title="다시 실행 (Ctrl+Y)">↷ 재실행</button>
    </div>
    <div class="tool-group">
      <button type="button" id="btn-bold" title="굵게 (EditorAction::ToggleBold)"><b>B</b></button>
      <button type="button" id="btn-italic" title="기울임꼴 (EditorAction::ToggleItalic)"><i>I</i></button>
      <button type="button" id="btn-align-left" title="왼쪽 정렬">좌</button>
      <button type="button" id="btn-align-center" title="가운데 정렬">중</button>
      <button type="button" id="btn-align-right" title="오른쪽 정렬">우</button>
      <button type="button" id="btn-dec-inc" title="소수 자릿수 늘림">+.0</button>
      <button type="button" id="btn-dec-dec" title="소수 자릿수 줄임">-.0</button>
    </div>
    <div class="tool-group">
      <button type="button" id="btn-fmt-comma" title="천 단위 구분 기호">#,##0</button>
      <button type="button" id="btn-fmt-pct" title="백분율 서식">0.0%</button>
      <button type="button" id="btn-fill-hi" title="강조 배경색 적용"><span class="swatch-dot" style="background:#fef08a"></span>배경</button>
      <button type="button" id="btn-fill-clear" title="서식 초기화">서식해제</button>
    </div>
    <div class="tool-group">
      <button type="button" id="btn-filter-toggle">필터 토글</button>
      <button type="button" id="btn-show-formulas">수식 보기</button>
      <button type="button" id="btn-gridlines" class="active">눈금선</button>
      <button type="button" id="btn-zoom-100" class="active">100%</button>
      <button type="button" id="btn-zoom-125">125%</button>
      <button type="button" id="btn-zoom-150">150%</button>
    </div>
    <div class="tool-group">
      <span class="tool-label">로캘</span>
      <select id="select-locale" aria-label="수식 로캘 선택">
        <option value="en-US">en-US (SUM)</option>
        <option value="ko-KR">ko-KR (한국어)</option>
        <option value="ja-JP">ja-JP (日本語)</option>
        <option value="de-DE">de-DE (SUMME)</option>
        <option value="fr-FR">fr-FR (SOMME)</option>
        <option value="es-ES">es-ES (SUMA)</option>
      </select>
    </div>
    <div class="tool-group">
      <span class="tool-label">내보내기</span>
      <button type="button" id="btn-exp-xlsx">XLSX</button>
      <button type="button" id="btn-exp-ods">ODS</button>
      <button type="button" id="btn-exp-xls">XLS</button>
      <button type="button" id="btn-exp-csv">CSV(CP949)</button>
      <button type="button" id="btn-exp-pdf">PDF</button>
      <label class="file-label" for="file-import-input">파일 열기</label>
      <input id="file-import-input" type="file" accept=".xlsx,.ods,.xls,.csv" class="hidden">
    </div>
  </div>

  <div class="formula-bar">
    <div id="active-addr-box" class="addr-pill">D2</div>
    <span class="fx-badge">fx</span>
    <input id="formula-input" class="formula-input" type="text" placeholder="값 또는 수식을 입력하세요 (예: =SUM(B2:C2), =FORECAST.ETS(...))" autocomplete="off" spellcheck="false">
    <button type="button" id="btn-apply-formula" class="primary">입력 적용</button>
    <button type="button" id="btn-clear-cell">지우기</button>
  </div>

  <main class="workspace-grid">
    <section class="canvas-card">
      <div class="card-header">
        <div class="brand-group">
          <span class="badge badge-accent">Native HTML5 Canvas2D (HiDPI)</span>
          <span id="render-timing" class="tool-label">그리기 -- ms</span>
        </div>
        <div class="mode-tabs">
          <button type="button" id="btn-scroll-up" title="위로 스크롤">▲ 행</button>
          <button type="button" id="btn-scroll-down" title="아래로 스크롤">▼ 행</button>
          <button type="button" id="btn-scroll-left" title="왼쪽 스크롤">◀ 열</button>
          <button type="button" id="btn-scroll-right" title="오른쪽 스크롤">▶ 열</button>
          <button type="button" id="btn-scroll-home" title="A1 원점">A1</button>
        </div>
      </div>

      <div class="canvas-stage">
        <canvas id="grid-canvas" width="574" height="231" tabindex="0" aria-label="xlsx6 스프레드시트 Canvas2D 뷰포트"></canvas>
      </div>

      <div class="sheet-footer">
        <div class="sheet-tabs">
          <span id="sheet-tabs-holder" class="sheet-tabs"></span>
          <button type="button" id="btn-add-sheet" title="새 시트 추가 (EditorAction::InsertSheet)">+ 시트 추가</button>
        </div>
        <span id="viewport-meta" class="tool-label">뷰포트: -- | 선택: --</span>
      </div>
    </section>

    <aside class="inspector-card">
      <div class="card-header">
        <div class="mode-tabs">
          <button type="button" id="tab-btn-ast" class="active">다국어 AST·속성</button>
          <button type="button" id="tab-btn-json">JSON 브리지 (121종)</button>
          <button type="button" id="tab-btn-runtime">런타임 진단</button>
        </div>
      </div>

      <div id="tab-panel-ast" class="inspector-body">
        <div class="kv-grid">
          <span class="kv-key">표시 텍스트</span><span id="insp-display" class="kv-val">--</span>
          <span class="kv-key">값 타입</span><span id="insp-kind" class="kv-val">--</span>
          <span class="kv-key">표준 A1 수식</span><span id="insp-a1" class="kv-val">--</span>
          <span class="kv-key">R1C1 표기</span><span id="insp-r1c1" class="kv-val">--</span>
          <span class="kv-key">OOXML _xlfn</span><span id="insp-xlfn" class="kv-val">--</span>
          <span class="kv-key">숫자 서식</span><span id="insp-numfmt" class="kv-val">--</span>
          <span class="kv-key">셀 메모</span><span id="insp-note" class="kv-val">--</span>
          <span class="kv-key">엔진 지표</span><span id="insp-stats" class="kv-val">--</span>
        </div>
        <div class="tool-label" style="margin-top:4px;">6개 로캘 수식 AST 실시간 재작성</div>
        <table class="locale-table">
          <tbody>
            <tr><th>en-US</th><td id="loc-en">--</td></tr>
            <tr><th>ko-KR</th><td id="loc-ko">--</td></tr>
            <tr><th>ja-JP</th><td id="loc-ja">--</td></tr>
            <tr><th>de-DE</th><td id="loc-de">--</td></tr>
            <tr><th>fr-FR</th><td id="loc-fr">--</td></tr>
            <tr><th>es-ES</th><td id="loc-es">--</td></tr>
          </tbody>
        </table>
      </div>

      <div id="tab-panel-json" class="inspector-body hidden">
        <div class="tool-label">최근 실행된 정규화 EditorAction JSON</div>
        <div id="last-action-view" class="audit-log" style="max-height:76px;color:#93c5fd;">--</div>
        <div class="mode-tabs">
          <button type="button" id="btn-tpl-input">값·수식 입력</button>
          <button type="button" id="btn-tpl-bold">굵게 토글</button>
          <button type="button" id="btn-tpl-batch">배치 디스패치</button>
        </div>
        <textarea id="custom-json-input" class="json-textarea" aria-label="EditorAction JSON 페이로드"></textarea>
        <button type="button" id="btn-run-json" class="primary">Wasm JSON 디스패치 실행</button>
      </div>

      <div id="tab-panel-runtime" class="inspector-body hidden">
        <div class="kv-grid">
          <span class="kv-key">Wasm 메모리</span><span id="aud-mem" class="kv-val">--</span>
          <span class="kv-key">디스패치 호출</span><span id="aud-seq" class="kv-val">--</span>
          <span class="kv-key">Canvas DPR</span><span id="aud-dpr" class="kv-val">--</span>
          <span class="kv-key">렌더 셀 수</span><span id="aud-cells" class="kv-val">--</span>
          <span class="kv-key">Canvas 그리기</span><span id="aud-paint" class="kv-val">--</span>
        </div>
        <button type="button" id="btn-run-runtime-check" class="primary">WASM 기능·코덱 자가진단 실행</button>
        <div id="runtime-check-log" class="audit-log">버튼을 누르면 브라우저 안에서 수식 재계산, Undo/Redo, 6개 로캘 번역, AutoFilter, 멀티포맷 코덱(XLSX/ODS/XLS/CSV/PDF) 라운드트립을 실측 검증합니다.</div>
      </div>
    </aside>
  </main>
</div>

<div id="toast-banner" class="toast-banner" role="status" aria-live="polite"></div>

<script id="xlsx6-wasm-gz-b64" type="text/plain">__WASM_GZ_B64__</script>
<script>
(function () {
  "use strict";

  __CANVAS2D_RENDERER_JS__

  async function decodeGzipBase64(b64) {
    const clean = b64.replace(/\s+/g, "");
    const binStr = atob(clean);
    const gzBytes = new Uint8Array(binStr.length);
    for (let i = 0; i < binStr.length; i++) gzBytes[i] = binStr.charCodeAt(i);

    if (typeof DecompressionStream === "function") {
      const ds = new DecompressionStream("gzip");
      const writer = ds.writable.getWriter();
      writer.write(gzBytes);
      writer.close();
      const resp = new Response(ds.readable);
      const ab = await resp.arrayBuffer();
      return new Uint8Array(ab);
    }
    throw new Error("이 브라우저는 DecompressionStream('gzip')을 지원하지 않습니다.");
  }

  let wasmExports = null;
  let wasmDispatch = null;
  let mailboxHdrIdx = -1;
  let currentState = null;
  let currentSeq = 0;
  let zoomFactor = 1.0;
  let scrollRow = 0;
  let scrollCol = 0;
  let isDragging = false;
  let toastTimer = null;
  const textEncoder = new TextEncoder();
  const textDecoder = new TextDecoder("utf-8");

  function showToast(msg, isErr) {
    const el = document.getElementById("toast-banner");
    el.textContent = msg;
    el.style.borderColor = isErr ? "#ef4444" : "#3b82f6";
    el.classList.add("show");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { el.classList.remove("show"); }, 3400);
  }

  function callWasm(cmdObj, binUint8) {
    if (!wasmExports || !wasmDispatch) throw new Error("Wasm 엔진이 아직 초기화되지 않았습니다.");
    const t0 = performance.now();
    cmdObj.clock_ms = Date.now();
    const hdr = new Uint32Array(wasmExports.memory.buffer, mailboxHdrIdx * 4, 24);
    const encoded = textEncoder.encode(JSON.stringify(cmdObj));
    if (encoded.length > hdr[5]) throw new Error("JSON 요청 크기 상한 초과");
    new Uint8Array(wasmExports.memory.buffer, hdr[4], encoded.length).set(encoded);
    hdr[14] = encoded.length;
    if (binUint8 && binUint8.length > 0) {
      if (binUint8.length > hdr[7]) throw new Error("바이너리 입력 크기 상한(1 MiB) 초과");
      new Uint8Array(wasmExports.memory.buffer, hdr[6], binUint8.length).set(binUint8);
      hdr[15] = binUint8.length;
    } else {
      hdr[15] = 0;
    }

    const seq = wasmDispatch(0);
    const elapsedMs = performance.now() - t0;

    const h2 = new Uint32Array(wasmExports.memory.buffer, mailboxHdrIdx * 4, 24);
    const ok = h2[16] === 1;
    const jsonBytes = new Uint8Array(wasmExports.memory.buffer, h2[8], h2[17]);
    const data = JSON.parse(textDecoder.decode(jsonBytes));
    const bLen = h2[21];
    const bin = bLen > 0 ? new Uint8Array(wasmExports.memory.buffer.slice(h2[12], h2[12] + bLen)) : null;
    return { seq, ok, data, bin, elapsedMs };
  }

  function applyAndRender(cmdObj, binUint8) {
    try {
      const res = callWasm(cmdObj, binUint8);
      document.getElementById("latency-badge").textContent = "Wasm " + res.elapsedMs.toFixed(2) + " ms";
      if (res.data && res.data.error) {
        showToast("엔진 알림: " + res.data.error, true);
      }
      if (res.data && res.data.scene) {
        currentState = res.data;
        currentSeq = res.seq;
        paintCanvasAndSyncUi();
      }
      return res;
    } catch (err) {
      showToast("오류: " + (err && err.message ? err.message : String(err)), true);
      return null;
    }
  }

  function paintCanvasAndSyncUi() {
    if (!currentState || !currentState.scene) return;
    const canvas = document.getElementById("grid-canvas");
    const metrics = renderSceneCanvas2D(canvas, currentState.scene, zoomFactor);

    document.getElementById("canvas-badge").textContent =
      "Canvas2D " + metrics.backingW + "×" + metrics.backingH + " (" + metrics.dpr.toFixed(1) + "x DPR)";
    document.getElementById("render-timing").textContent =
      "Canvas2D " + metrics.paintMs.toFixed(2) + " ms";

    document.getElementById("active-addr-box").textContent =
      currentState.selection_range === currentState.active_cell + ":" + currentState.active_cell
        ? currentState.active_cell
        : currentState.selection_range;

    const fInput = document.getElementById("formula-input");
    if (document.activeElement !== fInput) {
      fInput.value = currentState.cell_info.raw_input || "";
    }

    document.getElementById("btn-undo").disabled = !currentState.can_undo;
    document.getElementById("btn-redo").disabled = !currentState.can_redo;
    document.getElementById("btn-bold").classList.toggle("active", !!currentState.cell_info.bold);
    document.getElementById("btn-italic").classList.toggle("active", !!currentState.cell_info.italic);
    document.getElementById("btn-show-formulas").classList.toggle("active", !!currentState.show_formulas);
    document.getElementById("btn-gridlines").classList.toggle("active", !!currentState.show_gridlines);
    document.getElementById("btn-filter-toggle").classList.toggle("active", !!currentState.filter_active);
    document.getElementById("btn-zoom-100").classList.toggle("active", zoomFactor === 1.0);
    document.getElementById("btn-zoom-125").classList.toggle("active", zoomFactor === 1.25);
    document.getElementById("btn-zoom-150").classList.toggle("active", zoomFactor === 1.5);
    document.getElementById("btn-preset-kpi").classList.toggle("active", currentState.preset_id === "revenue_kpi");
    document.getElementById("btn-preset-filter").classList.toggle("active", currentState.preset_id === "autofilter_ops");
    document.getElementById("btn-preset-ets").classList.toggle("active", currentState.preset_id === "finance_ets");
    document.getElementById("select-locale").value = currentState.locale || "en-US";

    document.getElementById("viewport-meta").textContent =
      "뷰포트 " + metrics.cssW + "×" + metrics.cssH + " CSS px (" + Math.round(zoomFactor * 100) + "%) | 선택 " + currentState.selection_range + " | Undo " + currentState.undo_depth;

    const holder = document.getElementById("sheet-tabs-holder");
    holder.innerHTML = "";
    (currentState.sheet_names || []).forEach(function (name, idx) {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = name;
      if (idx === currentState.sheet_idx) b.classList.add("active");
      b.addEventListener("click", function () {
        scrollRow = 0; scrollCol = 0;
        applyAndRender({ cmd: "set_view", sheet_idx: idx, scroll_row: 0, scroll_col: 0 });
      });
      holder.appendChild(b);
    });

    const ci = currentState.cell_info;
    document.getElementById("insp-display").textContent = ci.display_text || "(빈 셀)";
    document.getElementById("insp-kind").textContent = ci.value_kind;
    document.getElementById("insp-a1").textContent = ci.canonical_a1 || "—";
    document.getElementById("insp-r1c1").textContent = ci.r1c1 || "—";
    document.getElementById("insp-xlfn").textContent = ci.ooxml_xlfn || "—";
    document.getElementById("insp-numfmt").textContent = ci.num_fmt || "General";
    document.getElementById("insp-note").textContent = ci.note || "—";
    document.getElementById("insp-stats").textContent =
      "함수 " + currentState.engine_stats.fn_catalog_count + "종 | CSE " + currentState.engine_stats.cse_hits + " | ZoneFast " + currentState.engine_stats.zone_fast_hits;

    const locs = ci.locales || {};
    document.getElementById("loc-en").textContent = locs["en-US"] || "—";
    document.getElementById("loc-ko").textContent = locs["ko-KR"] || "—";
    document.getElementById("loc-ja").textContent = locs["ja-JP"] || "—";
    document.getElementById("loc-de").textContent = locs["de-DE"] || "—";
    document.getElementById("loc-fr").textContent = locs["fr-FR"] || "—";
    document.getElementById("loc-es").textContent = locs["es-ES"] || "—";

    document.getElementById("last-action-view").textContent = currentState.last_action_json || "{}";
    const jsonBox = document.getElementById("custom-json-input");
    if (!jsonBox.value.trim()) {
      jsonBox.value = JSON.stringify({
        cmd: "dispatch_action",
        action: {
          type: "SetUserInput",
          sheet: currentState.sheet_idx,
          addr: currentState.active_cell,
          raw_input: ci.raw_input || "1500"
        }
      }, null, 2);
    }

    const memMb = (wasmExports.memory.buffer.byteLength / (1024 * 1024)).toFixed(2);
    document.getElementById("aud-mem").textContent = memMb + " MiB";
    document.getElementById("aud-seq").textContent = String(currentSeq || 0) + " 회";
    document.getElementById("aud-dpr").textContent = metrics.dpr.toFixed(2) + "x (" + metrics.backingW + "×" + metrics.backingH + ")";
    document.getElementById("aud-cells").textContent = String((currentState.scene.cells || []).length) + " cells";
    document.getElementById("aud-paint").textContent = metrics.paintMs.toFixed(2) + " ms";
  }

  function dispatchEditorAction(actionObj) {
    return applyAndRender({ cmd: "dispatch_action", action: actionObj });
  }

  function commitFormulaBar() {
    if (!currentState) return;
    const raw = document.getElementById("formula-input").value;
    if (raw.trim().startsWith("=") && currentState.locale && currentState.locale !== "en-US") {
      dispatchEditorAction({
        type: "SetCellFormulaLocalized",
        sheet: currentState.sheet_idx,
        addr: currentState.active_cell,
        localized_formula: raw
      });
    } else {
      dispatchEditorAction({
        type: "SetUserInput",
        sheet: currentState.sheet_idx,
        addr: currentState.active_cell,
        raw_input: raw
      });
    }
  }

  function triggerExport(fmt) {
    const res = callWasm({ cmd: "export_file", format: fmt });
    if (!res || !res.ok || !res.bin) {
      showToast("내보내기 실패", true);
      return;
    }
    const blob = new Blob([res.bin], { type: res.data.mime || "application/octet-stream" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = res.data.filename || ("xlsx6_export." + fmt);
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(function () { URL.revokeObjectURL(url); }, 1500);
    showToast(res.data.filename + " (" + res.bin.length.toLocaleString() + " bytes) 생성 완료", false);
  }

  function sceneCoordsFromEvent(ev) {
    const canvas = document.getElementById("grid-canvas");
    const rect = canvas.getBoundingClientRect();
    const sceneW = currentState && currentState.scene ? currentState.scene.canvas_width : canvas.width;
    const sceneH = currentState && currentState.scene ? currentState.scene.canvas_height : canvas.height;
    return {
      x: Math.round(((ev.clientX - rect.left) / Math.max(1, rect.width)) * sceneW),
      y: Math.round(((ev.clientY - rect.top) / Math.max(1, rect.height)) * sceneH)
    };
  }

  function parseA1(a1) {
    const m = /^([A-Z]+)(\d+)$/.exec(a1 || "A1");
    if (!m) return { row: 1, col: 1 };
    let col = 0;
    for (let i = 0; i < m[1].length; i++) col = col * 26 + (m[1].charCodeAt(i) - 64);
    return { row: parseInt(m[2], 10), col: col };
  }

  function wireControls() {
    document.getElementById("btn-preset-kpi").addEventListener("click", function () {
      scrollRow = 0; scrollCol = 0;
      applyAndRender({ cmd: "load_preset", preset: "revenue_kpi" });
    });
    document.getElementById("btn-preset-filter").addEventListener("click", function () {
      scrollRow = 0; scrollCol = 0;
      applyAndRender({ cmd: "load_preset", preset: "autofilter_ops" });
    });
    document.getElementById("btn-preset-ets").addEventListener("click", function () {
      scrollRow = 0; scrollCol = 0;
      applyAndRender({ cmd: "load_preset", preset: "finance_ets" });
    });

    document.getElementById("btn-undo").addEventListener("click", function () { applyAndRender({ cmd: "undo" }); });
    document.getElementById("btn-redo").addEventListener("click", function () { applyAndRender({ cmd: "redo" }); });

    document.getElementById("btn-bold").addEventListener("click", function () {
      if (!currentState) return;
      dispatchEditorAction({ type: "ToggleBold", sheet: currentState.sheet_idx, rect: currentState.selection_range });
    });
    document.getElementById("btn-italic").addEventListener("click", function () {
      if (!currentState) return;
      dispatchEditorAction({ type: "ToggleItalic", sheet: currentState.sheet_idx, rect: currentState.selection_range });
    });

    function patchStyle(patchObj) {
      if (!currentState) return;
      const basePatch = {
        font_name: null, font_size_pt: null, bold: null, italic: null, underline: null, strike: null,
        font_color: null, fill: null, num_fmt: null, h_align: null, v_align: null, wrap_text: null, indent: null
      };
      Object.assign(basePatch, patchObj);
      dispatchEditorAction({
        type: "PatchRangeStyle",
        sheet: currentState.sheet_idx,
        rect: currentState.selection_range,
        patch: basePatch
      });
    }

    document.getElementById("btn-align-left").addEventListener("click", function () { patchStyle({ h_align: "Left" }); });
    document.getElementById("btn-align-center").addEventListener("click", function () { patchStyle({ h_align: "Center" }); });
    document.getElementById("btn-align-right").addEventListener("click", function () { patchStyle({ h_align: "Right" }); });

    document.getElementById("btn-dec-inc").addEventListener("click", function () {
      if (!currentState) return;
      dispatchEditorAction({ type: "AdjustDecimalPlaces", sheet: currentState.sheet_idx, rect: currentState.selection_range, delta: 1 });
    });
    document.getElementById("btn-dec-dec").addEventListener("click", function () {
      if (!currentState) return;
      dispatchEditorAction({ type: "AdjustDecimalPlaces", sheet: currentState.sheet_idx, rect: currentState.selection_range, delta: -1 });
    });

    document.getElementById("btn-fmt-comma").addEventListener("click", function () { patchStyle({ num_fmt: "#,##0" }); });
    document.getElementById("btn-fmt-pct").addEventListener("click", function () { patchStyle({ num_fmt: "0.0%" }); });
    document.getElementById("btn-fill-hi").addEventListener("click", function () {
      patchStyle({ fill: { kind: "Solid", color: { kind: "Argb", val: 0xFFFEF08A } } });
    });
    document.getElementById("btn-fill-clear").addEventListener("click", function () {
      if (!currentState) return;
      dispatchEditorAction({ type: "ClearRangeFormats", sheet: currentState.sheet_idx, rect: currentState.selection_range });
    });

    document.getElementById("btn-filter-toggle").addEventListener("click", function () {
      applyAndRender({ cmd: "toggle_filter" });
    });
    document.getElementById("btn-show-formulas").addEventListener("click", function () {
      if (!currentState) return;
      applyAndRender({ cmd: "set_view", show_formulas: !currentState.show_formulas });
    });
    document.getElementById("btn-gridlines").addEventListener("click", function () {
      if (!currentState) return;
      applyAndRender({ cmd: "set_view", show_gridlines: !currentState.show_gridlines });
    });
    document.getElementById("btn-zoom-100").addEventListener("click", function () {
      zoomFactor = 1.0; paintCanvasAndSyncUi();
    });
    document.getElementById("btn-zoom-125").addEventListener("click", function () {
      zoomFactor = 1.25; paintCanvasAndSyncUi();
    });
    document.getElementById("btn-zoom-150").addEventListener("click", function () {
      zoomFactor = 1.5; paintCanvasAndSyncUi();
    });

    document.getElementById("select-locale").addEventListener("change", function (ev) {
      applyAndRender({ cmd: "set_locale", locale: ev.target.value });
    });

    document.getElementById("btn-exp-xlsx").addEventListener("click", function () { triggerExport("xlsx"); });
    document.getElementById("btn-exp-ods").addEventListener("click", function () { triggerExport("ods"); });
    document.getElementById("btn-exp-xls").addEventListener("click", function () { triggerExport("xls"); });
    document.getElementById("btn-exp-csv").addEventListener("click", function () { triggerExport("csv_cp949"); });
    document.getElementById("btn-exp-pdf").addEventListener("click", function () { triggerExport("pdf"); });

    document.getElementById("file-import-input").addEventListener("change", function (ev) {
      const file = ev.target.files && ev.target.files[0];
      if (!file) return;
      const ext = (file.name.split(".").pop() || "xlsx").toLowerCase();
      const fmt = ext === "ods" ? "ods" : (ext === "xls" ? "xls" : (ext === "csv" ? "csv_utf8" : "xlsx"));
      const reader = new FileReader();
      reader.onload = function () {
        const bytes = new Uint8Array(reader.result);
        const res = applyAndRender({ cmd: "import_file", format: fmt }, bytes);
        if (res && res.data && !res.data.error) {
          showToast(file.name + " (" + bytes.length.toLocaleString() + " B) Wasm 로드 완료", false);
        }
        ev.target.value = "";
      };
      reader.readAsArrayBuffer(file);
    });

    document.getElementById("btn-apply-formula").addEventListener("click", commitFormulaBar);
    document.getElementById("formula-input").addEventListener("keydown", function (ev) {
      if (ev.key === "Enter") {
        ev.preventDefault();
        commitFormulaBar();
      } else if (ev.key === "Escape" && currentState) {
        ev.target.value = currentState.cell_info.raw_input || "";
      }
    });
    document.getElementById("btn-clear-cell").addEventListener("click", function () {
      if (!currentState) return;
      dispatchEditorAction({ type: "ClearRangeContents", sheet: currentState.sheet_idx, rect: currentState.selection_range });
    });

    document.getElementById("btn-scroll-up").addEventListener("click", function () {
      scrollRow = Math.max(0, scrollRow - 1);
      applyAndRender({ cmd: "set_view", scroll_row: scrollRow });
    });
    document.getElementById("btn-scroll-down").addEventListener("click", function () {
      scrollRow = Math.min(200, scrollRow + 1);
      applyAndRender({ cmd: "set_view", scroll_row: scrollRow });
    });
    document.getElementById("btn-scroll-left").addEventListener("click", function () {
      scrollCol = Math.max(0, scrollCol - 1);
      applyAndRender({ cmd: "set_view", scroll_col: scrollCol });
    });
    document.getElementById("btn-scroll-right").addEventListener("click", function () {
      scrollCol = Math.min(50, scrollCol + 1);
      applyAndRender({ cmd: "set_view", scroll_col: scrollCol });
    });
    document.getElementById("btn-scroll-home").addEventListener("click", function () {
      scrollRow = 0; scrollCol = 0;
      applyAndRender({ cmd: "set_view", scroll_row: 0, scroll_col: 0 });
    });

    document.getElementById("btn-add-sheet").addEventListener("click", function () {
      if (!currentState) return;
      const nextNum = (currentState.sheet_names ? currentState.sheet_names.length : 1) + 1;
      dispatchEditorAction({ type: "InsertSheet", at_index: nextNum - 1, name: "Sheet" + nextNum });
    });

    const canvas = document.getElementById("grid-canvas");
    canvas.addEventListener("mousedown", function (ev) {
      canvas.focus();
      isDragging = true;
      const pt = sceneCoordsFromEvent(ev);
      applyAndRender({ cmd: "hit_test", x: pt.x, y: pt.y, extend: ev.shiftKey });
    });
    canvas.addEventListener("mousemove", function (ev) {
      if (!isDragging) return;
      const pt = sceneCoordsFromEvent(ev);
      applyAndRender({ cmd: "hit_test", x: pt.x, y: pt.y, extend: true });
    });
    window.addEventListener("mouseup", function () { isDragging = false; });
    window.addEventListener("resize", function () { paintCanvasAndSyncUi(); });

    canvas.addEventListener("keydown", function (ev) {
      if (!currentState) return;
      if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "z") {
        ev.preventDefault();
        applyAndRender({ cmd: ev.shiftKey ? "redo" : "undo" });
        return;
      }
      if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "y") {
        ev.preventDefault();
        applyAndRender({ cmd: "redo" });
        return;
      }
      const rc = parseA1(currentState.active_cell);
      let nr = rc.row, nc = rc.col;
      if (ev.key === "ArrowUp") nr = Math.max(1, rc.row - 1);
      else if (ev.key === "ArrowDown") nr = rc.row + 1;
      else if (ev.key === "ArrowLeft") nc = Math.max(1, rc.col - 1);
      else if (ev.key === "ArrowRight") nc = rc.col + 1;
      else if (ev.key === "Delete" || ev.key === "Backspace") {
        ev.preventDefault();
        dispatchEditorAction({ type: "ClearRangeContents", sheet: currentState.sheet_idx, rect: currentState.selection_range });
        return;
      } else {
        return;
      }
      ev.preventDefault();
      const targetA1 = colToLetters(nc) + String(nr);
      applyAndRender({
        cmd: "select",
        addr: targetA1,
        range: ev.shiftKey ? (currentState.active_cell + ":" + targetA1) : (targetA1 + ":" + targetA1)
      });
    });

    function switchTab(which) {
      document.getElementById("tab-btn-ast").classList.toggle("active", which === "ast");
      document.getElementById("tab-btn-json").classList.toggle("active", which === "json");
      document.getElementById("tab-btn-runtime").classList.toggle("active", which === "runtime");
      document.getElementById("tab-panel-ast").classList.toggle("hidden", which !== "ast");
      document.getElementById("tab-panel-json").classList.toggle("hidden", which !== "json");
      document.getElementById("tab-panel-runtime").classList.toggle("hidden", which !== "runtime");
    }
    document.getElementById("tab-btn-ast").addEventListener("click", function () { switchTab("ast"); });
    document.getElementById("tab-btn-json").addEventListener("click", function () { switchTab("json"); });
    document.getElementById("tab-btn-runtime").addEventListener("click", function () { switchTab("runtime"); });

    document.getElementById("btn-tpl-input").addEventListener("click", function () {
      const s = currentState ? currentState.sheet_idx : 0;
      const a = currentState ? currentState.active_cell : "B2";
      document.getElementById("custom-json-input").value = JSON.stringify({
        cmd: "dispatch_action",
        action: { type: "SetUserInput", sheet: s, addr: a, raw_input: "=SUM(B2:C2)*1.1" }
      }, null, 2);
    });
    document.getElementById("btn-tpl-bold").addEventListener("click", function () {
      const s = currentState ? currentState.sheet_idx : 0;
      const r = currentState ? currentState.selection_range : "A1:F1";
      document.getElementById("custom-json-input").value = JSON.stringify({
        cmd: "dispatch_action",
        action: { type: "ToggleBold", sheet: s, rect: r }
      }, null, 2);
    });
    document.getElementById("btn-tpl-batch").addEventListener("click", function () {
      const s = currentState ? currentState.sheet_idx : 0;
      document.getElementById("custom-json-input").value = JSON.stringify({
        cmd: "dispatch_batch",
        actions: [
          { type: "SetUserInput", sheet: s, addr: "B2", raw_input: "1850" },
          { type: "SetUserInput", sheet: s, addr: "C2", raw_input: "2150" },
          { type: "ToggleBold", sheet: s, rect: "B2:D2" }
        ]
      }, null, 2);
    });
    document.getElementById("btn-run-json").addEventListener("click", function () {
      try {
        const payload = JSON.parse(document.getElementById("custom-json-input").value);
        applyAndRender(payload);
        showToast("JSON 브리지 디스패치 완료", false);
      } catch (e) {
        showToast("JSON 구문 오류: " + e.message, true);
      }
    });

    document.getElementById("btn-run-runtime-check").addEventListener("click", function () {
      const lines = [];
      const t0 = performance.now();
      let passed = true;

      function check(label, cond, detail) {
        if (!cond) passed = false;
        lines.push((cond ? "[PASS] " : "[FAIL] ") + label + " — " + detail);
      }

      const r1 = applyAndRender({ cmd: "load_preset", preset: "revenue_kpi" });
      check("1. KPI 초기 로드", !!(r1 && r1.ok && r1.data.cell_info.display_text === "3,100"), "D2=" + (r1 ? r1.data.cell_info.display_text : "err"));

      applyAndRender({ cmd: "dispatch_action", action: { type: "SetUserInput", sheet: 0, addr: "B2", raw_input: "2420" } });
      const r2 = applyAndRender({ cmd: "select", addr: "D2" });
      check("2. 수식 실시간 재계산", !!(r2 && r2.data.cell_info.display_text === "4,100"), "B2=2420 -> D2=" + (r2 ? r2.data.cell_info.display_text : "err"));

      const rUndo = applyAndRender({ cmd: "undo" });
      const rRedo = applyAndRender({ cmd: "redo" });
      check("3. Undo / Redo 가역성", !!(rUndo && rUndo.data.cell_info.display_text === "3,100" && rRedo && rRedo.data.cell_info.display_text === "4,100"),
        "undo=" + (rUndo ? rUndo.data.cell_info.display_text : "err") + ", redo=" + (rRedo ? rRedo.data.cell_info.display_text : "err"));

      const locs = (rRedo && rRedo.data.cell_info.locales) || {};
      check("4. 6개 로캘 수식 번역", locs["de-DE"] === "=SUMME(B2:C2)" && locs["fr-FR"] === "=SOMME(B2:C2)" && locs["es-ES"] === "=SUMA(B2:C2)",
        "de=" + locs["de-DE"] + ", fr=" + locs["fr-FR"] + ", es=" + locs["es-ES"]);

      const rAf1 = applyAndRender({ cmd: "load_preset", preset: "autofilter_ops" });
      const rAf2 = applyAndRender({ cmd: "toggle_filter" });
      check("5. AutoFilter + SUBTOTAL", !!(rAf1 && rAf1.data.cell_info.display_text === "25,970" && rAf2 && rAf2.data.cell_info.display_text === "27,260"),
        "필터=" + (rAf1 ? rAf1.data.cell_info.display_text : "err") + " -> 해제=" + (rAf2 ? rAf2.data.cell_info.display_text : "err"));

      const fmtSizes = [];
      let codecsOk = true;
      for (const fmt of ["xlsx", "ods", "xls", "csv_utf8", "pdf"]) {
        const exp = callWasm({ cmd: "export_file", format: fmt });
        if (!exp.ok || !exp.bin || exp.bin.length < 16) codecsOk = false;
        fmtSizes.push(fmt + "=" + (exp.bin ? exp.bin.length : 0) + "B");
        if (fmt !== "pdf" && exp.bin) {
          const imp = callWasm({ cmd: "import_file", format: fmt }, exp.bin);
          if (!imp.ok) codecsOk = false;
        }
      }
      check("6. 5종 파일 코덱 왕복", codecsOk, fmtSizes.join(", "));

      applyAndRender({ cmd: "load_preset", preset: "revenue_kpi" });
      lines.push("총 소요: " + (performance.now() - t0).toFixed(1) + " ms — " + (passed ? "6/6 PASS" : "FAIL"));
      document.getElementById("runtime-check-log").textContent = lines.join("\n");
      showToast(passed ? "WASM 기능·코덱 자가진단 6/6 통과" : "WASM 자가진단 실패 항목 있음", !passed);
    });
  }

  async function bootWasm() {
    try {
      const b64 = document.getElementById("xlsx6-wasm-gz-b64").textContent;
      const t0 = performance.now();
      const wasmBytes = await decodeGzipBase64(b64);
      const instantiated = await WebAssembly.instantiate(wasmBytes, {});
      wasmExports = instantiated.instance.exports;
      wasmExports.main(0, 0);

      const u32 = new Uint32Array(wasmExports.memory.buffer);
      for (let i = 0; i < u32.length - 24; i++) {
        if (u32[i] === 0x584C5358 && u32[i + 1] === 0x365F5742 && u32[i + 2] === i * 4) {
          mailboxHdrIdx = i;
          break;
        }
      }
      if (mailboxHdrIdx < 0) throw new Error("Wasm 메일박스 헤더를 찾을 수 없습니다.");
      const fnIdx = u32[mailboxHdrIdx + 3];
      wasmDispatch = wasmExports.__indirect_function_table.get(fnIdx);

      const bootMs = (performance.now() - t0).toFixed(1);
      const statusBadge = document.getElementById("wasm-status-badge");
      statusBadge.textContent = "WASM32 활성 (" + (wasmBytes.length / (1024 * 1024)).toFixed(2) + " MiB · " + bootMs + " ms)";
      statusBadge.className = "badge badge-ok";

      applyAndRender({ cmd: "init" });
    } catch (err) {
      const statusBadge = document.getElementById("wasm-status-badge");
      statusBadge.textContent = "WASM 부팅 실패";
      showToast("Wasm 초기화 실패: " + (err && err.message ? err.message : String(err)), true);
    }
  }

  window.addEventListener("DOMContentLoaded", function () {
    wireControls();
    bootWasm();
  });
})();
</script>
</body>
</html>
"""


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Build xlsx6 wasm32 bridge, package native HTML5 Canvas2D web-demo/index.html, and run Node runtime verification."
    )
    ap.add_argument(
        "--use-staged-wasm",
        action="store_true",
        help="Skip cargo wasm32 compilation and package directly from web-demo/xlsx6_wasm_bridge.wasm",
    )
    args = ap.parse_args()

    env = build_env()
    WEB_DEMO_DIR.mkdir(parents=True, exist_ok=True)
    dst_wasm = WEB_DEMO_DIR / "xlsx6_wasm_bridge.wasm"
    if args.use_staged_wasm:
        if not dst_wasm.is_file():
            raise RuntimeError(f"--use-staged-wasm requested but {dst_wasm} not found")
        wasm_path = dst_wasm
        print(f"[wasm32] Using staged {dst_wasm} ({dst_wasm.stat().st_size:,} B)")
    else:
        wasm_path = compile_wasm32(env)
    wasm_bytes = wasm_path.read_bytes()

    if wasm_path.resolve() != dst_wasm.resolve():
        shutil.copy2(wasm_path, dst_wasm)

    gz_bytes = gzip.compress(wasm_bytes, compresslevel=9)
    b64_str = base64.b64encode(gz_bytes).decode("ascii")
    wrapped_b64 = "\n".join(b64_str[i : i + 120] for i in range(0, len(b64_str), 120))

    html_out = (
        HTML_TEMPLATE.replace("__WASM_GZ_B64__", wrapped_b64)
        .replace("__CANVAS2D_RENDERER_JS__", JS_NATIVE_CANVAS2D_RENDERER)
    )
    index_html = WEB_DEMO_DIR / "index.html"
    index_html.write_text(html_out, encoding="utf-8")

    print(
        f"[wasm32] Packaged {dst_wasm.name} ({len(wasm_bytes):,} B raw, {len(gz_bytes):,} B gzip) "
        f"-> {index_html} ({len(html_out):,} B)"
    )

    verify_mjs = WEB_DEMO_DIR / "verify_wasm_runtime.mjs"
    if not verify_mjs.is_file():
        raise RuntimeError(f"Runtime verifier missing: {verify_mjs}")
    node_bin = shutil.which("node", path=env.get("PATH"))
    if not node_bin:
        raise RuntimeError("Node.js not found in PATH for WASM runtime verification")
    subprocess.run([node_bin, str(verify_mjs)], check=True, env=env)
    return 0


if __name__ == "__main__":
    sys.exit(main())
