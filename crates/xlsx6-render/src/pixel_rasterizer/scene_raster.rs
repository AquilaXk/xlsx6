use super::*;
use std::fmt::Write;

pub fn rasterize_pixel_canvas_scene(scene: &PixelCanvasScene) -> RgbaFrameBuffer {
    const BG_WHITE: u32 = 0xFFFF_FFFF;
    const GRID_ARGB: u32 = 0xFFE2_E8F0;
    const HDR_BG: u32 = 0xFFF8_FAFC;
    const HDR_SEL_BG: u32 = 0xFFDB_EAFE;
    const HDR_BORDER: u32 = 0xFFCB_D5E1;
    const HDR_TEXT: u32 = 0xFF33_4155;
    const HDR_SEL_TEXT: u32 = 0xFF1D_4ED8;
    const HIDDEN_MARK: u32 = 0xFF0F_172A;
    const NOTE_RED: u32 = 0xFFDC_2626;
    const FREEZE_BAR: u32 = 0xFF64_748B;
    const SEL_RING: u32 = 0xFF25_63EB;
    const SEL_TINT: u32 = 0x1825_63EB;

    let s = scene.dpi_scale.max(1) as i32;
    let mut fb = RgbaFrameBuffer::new(scene.canvas_width, scene.canvas_height, BG_WHITE);
    let full_clip = ClipRect::full(scene.canvas_width, scene.canvas_height);
    let data_clip = ClipRect {
        x: scene.origin_x,
        y: scene.origin_y,
        width: (scene.canvas_width as i32 - scene.origin_x).max(0),
        height: (scene.canvas_height as i32 - scene.origin_y).max(0),
    };

    // Layer 1: Cell background fills
    for cell in &scene.cells {
        if let Some(bg) = cell.bg_argb {
            fb.fill_rect_clipped(cell.x, cell.y, cell.width, cell.height, bg, data_clip);
        }
    }

    // Layer 2: Conditional Formatting DataBars
    for cell in &scene.cells {
        if let Some(ref db) = cell.data_bar {
            let cell_clip = data_clip.intersect(ClipRect {
                x: cell.x,
                y: cell.y,
                width: cell.width,
                height: cell.height,
            });
            fb.fill_rect_clipped(
                db.bar_x,
                db.bar_y,
                db.bar_w,
                db.bar_h,
                db.fill_argb,
                cell_clip,
            );
            if let Some(bcol) = db.border_argb {
                fb.stroke_rect_inside_clipped(
                    db.bar_x, db.bar_y, db.bar_w, db.bar_h, s, bcol, cell_clip,
                );
            }
            if let (Some(ax), Some(acol)) = (db.axis_x, db.axis_argb) {
                fb.fill_rect_clipped(
                    ax,
                    cell.y + s,
                    s,
                    (cell.height - 2 * s).max(0),
                    acol,
                    cell_clip,
                );
            }
        }
    }

    // Layer 3: Gridlines (suppressed under filled/merged/bordered edges)
    if scene.show_gridlines {
        for &(x1, y1, x2, y2) in &scene.gridlines {
            if y1 == y2 {
                fb.fill_rect_clipped(x1, y1, (x2 - x1).max(0), s, GRID_ARGB, data_clip);
            } else {
                fb.fill_rect_clipped(x1, y1, s, (y2 - y1).max(0), GRID_ARGB, data_clip);
            }
        }
    }

    // Layer 4: Conditional Formatting Icons + Clipped Cell Text
    for cell in &scene.cells {
        let cell_clip = data_clip.intersect(ClipRect {
            x: cell.clip_x,
            y: cell.y,
            width: cell.clip_width,
            height: cell.height,
        });
        let mut icon_pad_left = 0i32;
        if let Some((shape, ic_argb)) = cell.icon {
            let iy = cell.y + (cell.height - 9 * s) / 2;
            let ix = cell.x + 3 * s;
            draw_cf_icon_glyph(&mut fb, shape, ix, iy, scene.dpi_scale, ic_argb, cell_clip);
            icon_pad_left = 12 * s;
        }
        if cell.show_value && !cell.text_lines.is_empty() {
            let line_h = 10 * s;
            let glyph_h = 8 * s;
            let block_h = (cell.text_lines.len() as i32) * line_h - (2 * s);
            let pad_x = 3 * s;
            let pad_y = 2 * s;
            let start_y = match cell.v_align {
                VAlign::Top => cell.y + pad_y,
                VAlign::Center => cell.y + (cell.height - block_h) / 2,
                VAlign::Bottom => cell.y + cell.height - pad_y - block_h,
            };
            let btn_pad_right = if cell.autofilter_button.is_some() {
                14 * s
            } else {
                0
            };
            for (li, line) in cell.text_lines.iter().enumerate() {
                let lw = measure_bitmap_text_px(line, scene.dpi_scale, cell.bold);
                let tx = match cell.h_align {
                    HAlign::Right => {
                        cell.x + cell.width - pad_x - btn_pad_right - cell.indent_px - lw
                    }
                    HAlign::Center => {
                        cell.x
                            + icon_pad_left
                            + (cell.width - icon_pad_left - btn_pad_right - lw) / 2
                    }
                    _ => cell.x + pad_x + icon_pad_left + cell.indent_px,
                };
                let ty = start_y + (li as i32) * line_h + (line_h - glyph_h) / 2;
                draw_bitmap_text_line(
                    &mut fb,
                    line,
                    tx,
                    ty,
                    cell.fg_argb,
                    scene.dpi_scale,
                    cell.bold,
                    cell.italic,
                    cell.underline,
                    cell.strike,
                    cell_clip,
                );
            }
        }
    }

    // Layer 5: Shared-edge ECMA-376 resolved borders
    for seg in &scene.borders {
        draw_border_segment(&mut fb, seg, scene.dpi_scale, data_clip);
    }

    // Layer 7: Frozen-pane split bars & active selection ring + autofill handle
    if let Some(fx) = scene.freeze_x {
        fb.fill_rect_clipped(
            fx - s,
            scene.origin_y,
            2 * s,
            scene.canvas_height as i32 - scene.origin_y,
            FREEZE_BAR,
            data_clip,
        );
    }
    if let Some(fy) = scene.freeze_y {
        fb.fill_rect_clipped(
            scene.origin_x,
            fy - s,
            scene.canvas_width as i32 - scene.origin_x,
            2 * s,
            FREEZE_BAR,
            data_clip,
        );
    }
    if let Some(ref sel) = scene.selection {
        let (rx, ry, rw, rh) = sel.range_box;
        if let Some((ax, ay, aw, ah)) = sel.active_box {
            // Tint range outside the active anchor cell
            fb.fill_rect_clipped(rx, ry, rw, (ay - ry).max(0), SEL_TINT, data_clip);
            fb.fill_rect_clipped(
                rx,
                ay + ah,
                rw,
                (ry + rh - (ay + ah)).max(0),
                SEL_TINT,
                data_clip,
            );
            fb.fill_rect_clipped(rx, ay, (ax - rx).max(0), ah, SEL_TINT, data_clip);
            fb.fill_rect_clipped(
                ax + aw,
                ay,
                (rx + rw - (ax + aw)).max(0),
                ah,
                SEL_TINT,
                data_clip,
            );
        } else {
            fb.fill_rect_clipped(rx, ry, rw, rh, SEL_TINT, data_clip);
        }
        let ring = 2 * s;
        fb.stroke_rect_inside_clipped(rx, ry, rw, rh, ring, SEL_RING, data_clip);
        let h_sz = 5 * s;
        let hx = rx + rw - 3 * s;
        let hy = ry + rh - 3 * s;
        fb.fill_rect_clipped(
            hx - s,
            hy - s,
            h_sz + 2 * s,
            h_sz + 2 * s,
            BG_WHITE,
            data_clip,
        );
        fb.fill_rect_clipped(hx, hy, h_sz, h_sz, SEL_RING, data_clip);
    }

    // Layer 6: Cell note triangles & AutoFilter dropdown buttons
    for cell in &scene.cells {
        let cell_clip = data_clip.intersect(ClipRect {
            x: cell.x,
            y: cell.y,
            width: cell.width,
            height: cell.height,
        });
        if cell.has_note {
            let tri = 5 * s;
            for dy in 0..tri {
                let span = tri - dy;
                fb.fill_rect_clipped(
                    cell.x + cell.width - span,
                    cell.y + dy,
                    span,
                    1,
                    NOTE_RED,
                    cell_clip,
                );
            }
        }
        if let Some(is_filtered) = cell.autofilter_button {
            let btn = 12 * s;
            let bx = cell.x + cell.width - btn - 2 * s;
            let by = cell.y + (cell.height - btn) / 2;
            fb.fill_rect_clipped(bx, by, btn, btn, 0xFFF1_F5F9, cell_clip);
            fb.stroke_rect_inside_clipped(bx, by, btn, btn, s, HDR_BORDER, cell_clip);
            for step in 0..3 {
                let cw = (5 - 2 * step) * s;
                let cx = bx + (btn - cw) / 2;
                let cy = by + (4 + step) * s;
                fb.fill_rect_clipped(cx, cy, cw, s, HDR_TEXT, cell_clip);
            }
            if is_filtered {
                fb.fill_rect_clipped(bx + 2 * s, by + 2 * s, 2 * s, 2 * s, SEL_RING, cell_clip);
            }
        }
    }

    // Layer 8: Column & Row Headers + Corner Select-All + Hidden Double-Line Markers
    if scene.show_headers {
        // Top-left corner box
        fb.fill_rect_clipped(0, 0, scene.origin_x, scene.origin_y, HDR_BG, full_clip);
        fb.fill_rect_clipped(
            scene.origin_x - s,
            0,
            s,
            scene.origin_y,
            HDR_BORDER,
            full_clip,
        );
        fb.fill_rect_clipped(
            0,
            scene.origin_y - s,
            scene.origin_x,
            s,
            HDR_BORDER,
            full_clip,
        );
        let tri = 6 * s;
        let tx0 = scene.origin_x - 4 * s - tri;
        let ty0 = scene.origin_y - 4 * s - tri;
        for dy in 0..tri {
            let w = dy + 1;
            fb.fill_rect_clipped(tx0 + tri - w, ty0 + dy, w, 1, 0xFF94_A3B8, full_clip);
        }

        for slot in &scene.cols {
            let is_sel = scene.selected_cols.contains(&(slot.index as u16));
            let bg = if is_sel { HDR_SEL_BG } else { HDR_BG };
            let fg = if is_sel { HDR_SEL_TEXT } else { HDR_TEXT };
            let hclip = ClipRect {
                x: slot.start_px,
                y: 0,
                width: slot.size_px,
                height: scene.origin_y,
            };
            fb.fill_rect_clipped(slot.start_px, 0, slot.size_px, scene.origin_y, bg, hclip);
            fb.fill_rect_clipped(
                slot.start_px + slot.size_px - s,
                0,
                s,
                scene.origin_y,
                HDR_BORDER,
                hclip,
            );
            fb.fill_rect_clipped(
                slot.start_px,
                scene.origin_y - s,
                slot.size_px,
                s,
                if is_sel { SEL_RING } else { HDR_BORDER },
                hclip,
            );
            let lbl = col_to_letters(slot.index as u16);
            let lw = measure_bitmap_text_px(&lbl, scene.dpi_scale, is_sel);
            let lx = slot.start_px + (slot.size_px - lw) / 2;
            let ly = (scene.origin_y - 8 * s) / 2;
            draw_bitmap_text_line(
                &mut fb,
                &lbl,
                lx,
                ly,
                fg,
                scene.dpi_scale,
                is_sel,
                false,
                false,
                false,
                hclip,
            );
            if slot.hidden_before {
                fb.fill_rect_clipped(
                    slot.start_px + s,
                    2 * s,
                    s,
                    scene.origin_y - 4 * s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
            if slot.hidden_after {
                fb.fill_rect_clipped(
                    slot.start_px + slot.size_px - 3 * s,
                    2 * s,
                    s,
                    scene.origin_y - 4 * s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
        }

        for slot in &scene.rows {
            let is_sel = scene.selected_rows.contains(&slot.index);
            let bg = if is_sel { HDR_SEL_BG } else { HDR_BG };
            let fg = if is_sel { HDR_SEL_TEXT } else { HDR_TEXT };
            let hclip = ClipRect {
                x: 0,
                y: slot.start_px,
                width: scene.origin_x,
                height: slot.size_px,
            };
            fb.fill_rect_clipped(0, slot.start_px, scene.origin_x, slot.size_px, bg, hclip);
            fb.fill_rect_clipped(
                0,
                slot.start_px + slot.size_px - s,
                scene.origin_x,
                s,
                HDR_BORDER,
                hclip,
            );
            fb.fill_rect_clipped(
                scene.origin_x - s,
                slot.start_px,
                s,
                slot.size_px,
                if is_sel { SEL_RING } else { HDR_BORDER },
                hclip,
            );
            let lbl = slot.index.to_string();
            let lw = measure_bitmap_text_px(&lbl, scene.dpi_scale, is_sel);
            let lx = (scene.origin_x - lw) / 2;
            let ly = slot.start_px + (slot.size_px - 8 * s) / 2;
            draw_bitmap_text_line(
                &mut fb,
                &lbl,
                lx,
                ly,
                fg,
                scene.dpi_scale,
                is_sel,
                false,
                false,
                false,
                hclip,
            );
            if slot.hidden_before {
                fb.fill_rect_clipped(
                    2 * s,
                    slot.start_px + s,
                    scene.origin_x - 4 * s,
                    s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
            if slot.hidden_after {
                fb.fill_rect_clipped(
                    2 * s,
                    slot.start_px + slot.size_px - 3 * s,
                    scene.origin_x - 4 * s,
                    s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
        }
    }

    fb
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn h_align_code(h: HAlign) -> &'static str {
    match h {
        HAlign::Right => "right",
        HAlign::Center => "center",
        _ => "left",
    }
}

fn v_align_code(v: VAlign) -> &'static str {
    match v {
        VAlign::Top => "top",
        VAlign::Center => "center",
        VAlign::Bottom => "bottom",
    }
}

impl PixelCanvasScene {
    pub fn to_json(&self) -> String {
        let mut j = String::with_capacity(8192);
        let _ = write!(
            j,
            "{{\"sheet_name\":\"{}\",\"dpi_scale\":{},\"canvas_width\":{},\"canvas_height\":{},\"origin_x\":{},\"origin_y\":{},\"show_headers\":{},\"show_gridlines\":{},",
            json_escape(&self.sheet_name),
            self.dpi_scale,
            self.canvas_width,
            self.canvas_height,
            self.origin_x,
            self.origin_y,
            self.show_headers,
            self.show_gridlines
        );
        match self.freeze_x {
            Some(v) => {
                let _ = write!(j, "\"freeze_x\":{},", v);
            }
            None => j.push_str("\"freeze_x\":null,"),
        }
        match self.freeze_y {
            Some(v) => {
                let _ = write!(j, "\"freeze_y\":{},", v);
            }
            None => j.push_str("\"freeze_y\":null,"),
        }

        j.push_str("\"selected_cols\":[");
        for (i, c) in self.selected_cols.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(j, "{}", c);
        }
        j.push_str("],\"selected_rows\":[");
        for (i, r) in self.selected_rows.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(j, "{}", r);
        }
        j.push_str("],\"cols\":[");
        for (i, s) in self.cols.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"index\":{},\"start_px\":{},\"size_px\":{},\"label\":\"{}\",\"hidden_before\":{},\"hidden_after\":{}}}",
                s.index,
                s.start_px,
                s.size_px,
                col_to_letters(s.index as u16),
                s.hidden_before,
                s.hidden_after
            );
        }
        j.push_str("],\"rows\":[");
        for (i, s) in self.rows.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"index\":{},\"start_px\":{},\"size_px\":{},\"label\":\"{}\",\"hidden_before\":{},\"hidden_after\":{}}}",
                s.index, s.start_px, s.size_px, s.index, s.hidden_before, s.hidden_after
            );
        }
        j.push_str("],\"gridlines\":[");
        for (i, &(x1, y1, x2, y2)) in self.gridlines.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(j, "[{},{},{},{}]", x1, y1, x2, y2);
        }
        j.push_str("],\"cells\":[");
        for (i, c) in self.cells.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"row\":{},\"col\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{},\"clip_x\":{},\"clip_width\":{},",
                c.row, c.col, c.x, c.y, c.width, c.height, c.clip_x, c.clip_width
            );
            match c.bg_argb {
                Some(bg) => {
                    let _ = write!(j, "\"bg_argb\":{},", bg);
                }
                None => j.push_str("\"bg_argb\":null,"),
            }
            let _ = write!(
                j,
                "\"fg_argb\":{},\"bold\":{},\"italic\":{},\"underline\":{},\"strike\":{},\"h_align\":\"{}\",\"v_align\":\"{}\",\"wrap_text\":{},\"indent_px\":{},\"show_value\":{},\"has_note\":{},",
                c.fg_argb,
                c.bold,
                c.italic,
                c.underline,
                c.strike,
                h_align_code(c.h_align),
                v_align_code(c.v_align),
                c.wrap_text,
                c.indent_px,
                c.show_value,
                c.has_note
            );
            match c.autofilter_button {
                Some(flt) => {
                    let _ = write!(j, "\"autofilter_button\":{},", flt);
                }
                None => j.push_str("\"autofilter_button\":null,"),
            }
            match c.icon {
                Some((sh, argb)) => {
                    let _ = write!(j, "\"icon\":[\"{}\",{}],", sh.as_code(), argb);
                }
                None => j.push_str("\"icon\":null,"),
            }
            match c.data_bar {
                Some(ref db) => {
                    let _ = write!(
                        j,
                        "\"data_bar\":{{\"bar_x\":{},\"bar_y\":{},\"bar_w\":{},\"bar_h\":{},\"fill_argb\":{},",
                        db.bar_x, db.bar_y, db.bar_w, db.bar_h, db.fill_argb
                    );
                    match db.border_argb {
                        Some(bc) => {
                            let _ = write!(j, "\"border_argb\":{},", bc);
                        }
                        None => j.push_str("\"border_argb\":null,"),
                    }
                    match (db.axis_x, db.axis_argb) {
                        (Some(ax), Some(ac)) => {
                            let _ = write!(j, "\"axis_x\":{},\"axis_argb\":{}}},", ax, ac);
                        }
                        _ => j.push_str("\"axis_x\":null,\"axis_argb\":null},"),
                    }
                }
                None => j.push_str("\"data_bar\":null,"),
            }
            j.push_str("\"text_lines\":[");
            for (li, ln) in c.text_lines.iter().enumerate() {
                if li > 0 {
                    j.push(',');
                }
                let _ = write!(j, "\"{}\"", json_escape(ln));
            }
            j.push_str("]}");
        }
        j.push_str("],\"borders\":[");
        for (i, b) in self.borders.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"is_horizontal\":{},\"x1\":{},\"y1\":{},\"x2\":{},\"y2\":{},\"style\":\"{}\",\"color_argb\":{}}}",
                b.is_horizontal,
                b.x1,
                b.y1,
                b.x2,
                b.y2,
                b.style.as_code(),
                b.color_argb
            );
        }
        j.push_str("],\"selection\":");
        match self.selection {
            Some(ref sel) => {
                let (rx, ry, rw, rh) = sel.range_box;
                j.push_str("{\"active_box\":");
                match sel.active_box {
                    Some((ax, ay, aw, ah)) => {
                        let _ = write!(j, "[{},{},{},{}],", ax, ay, aw, ah);
                    }
                    None => j.push_str("null,"),
                }
                let _ = write!(j, "\"range_box\":[{},{},{},{}]}}", rx, ry, rw, rh);
            }
            None => j.push_str("null"),
        }
        j.push('}');
        j
    }
}

pub(super) fn effective_h_align(
    h: HAlign,
    val: &CellValue,
    show_formulas: bool,
    has_formula: bool,
) -> HAlign {
    if show_formulas && has_formula {
        return HAlign::Left;
    }
    match h {
        HAlign::General => match val {
            CellValue::Number(_) => HAlign::Right,
            CellValue::Bool(_) | CellValue::Error(_) => HAlign::Center,
            _ => HAlign::Left,
        },
        explicit => explicit,
    }
}

pub(super) fn build_data_bar_draw(
    db: &ResolvedDataBar,
    cell_x: i32,
    cell_y: i32,
    cell_w: i32,
    cell_h: i32,
    dpi_scale: u32,
) -> PixelDataBarDraw {
    let s = dpi_scale.max(1) as i32;
    let pad = 2 * s;
    let inner_x = cell_x + pad;
    let inner_w = (cell_w - 2 * pad).max(1);
    let bar_y = cell_y + pad;
    let bar_h = (cell_h - 2 * pad).max(1);

    let axis_offset = ((db.axis_ratio.clamp(0.0, 1.0)) * (inner_w as f64)).round() as i32;
    let bar_span = ((db.bar_length_ratio.clamp(0.0, 1.0)) * (inner_w as f64)).round() as i32;

    let (bx, bw) = if db.is_negative {
        let end = inner_x + axis_offset;
        let start = (end - bar_span).max(inner_x);
        (start, (end - start).max(1))
    } else {
        let start = inner_x + axis_offset;
        let end = (start + bar_span).min(inner_x + inner_w);
        (start, (end - start).max(1))
    };

    let axis_x = if db.axis_ratio > 0.0 && db.axis_ratio < 1.0 && db.axis_argb.is_some() {
        Some(inner_x + axis_offset)
    } else {
        None
    };

    PixelDataBarDraw {
        bar_x: bx,
        bar_y,
        bar_w: bw,
        bar_h,
        fill_argb: db.fill_argb,
        border_argb: db.border_argb,
        axis_x,
        axis_argb: db.axis_argb,
    }
}
