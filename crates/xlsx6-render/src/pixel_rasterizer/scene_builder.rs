use super::scene_raster::{build_data_bar_draw, effective_h_align};
use super::*;
use std::collections::{HashMap, HashSet};
use xlsx6_edit::borders::CellSide;
use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};
use xlsx6_grid::{
    format_cell_value_with_width, resolve_table_cell_style, CellAddr, CellRect, CellValue,
    FillSpec, HAlign, IconSetKind, TableStyleFlags,
};

pub fn build_pixel_canvas_scene(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    rect: CellRect,
    config: PixelCanvasConfig,
) -> Result<PixelCanvasScene, EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let _s_idx = sid.0 as usize;
    let scale = config.dpi_scale.max(1);
    let s_i32 = scale as i32;

    let origin_x = if config.show_headers {
        (config.header_width_base_px * scale) as i32
    } else {
        0
    };
    let origin_y = if config.show_headers {
        (config.header_height_base_px * scale) as i32
    } else {
        0
    };

    let freeze_pane = eng
        .sheet_ref(sid)
        .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
        .freeze_pane;
    let freeze_cols = freeze_pane.map(|f| f.x_split).unwrap_or(0);
    let freeze_rows = freeze_pane.map(|f| f.y_split).unwrap_or(0);

    let mut visible_col_indices: Vec<u16> = Vec::new();
    for c in rect.min_col..=rect.max_col {
        if (freeze_cols > 0 && c < rect.min_col + freeze_cols)
            || c >= rect.min_col + freeze_cols + config.scroll_col_offset
        {
            visible_col_indices.push(c);
        }
    }

    let mut visible_row_indices: Vec<u32> = Vec::new();
    for r in rect.min_row..=rect.max_row {
        if (freeze_rows > 0 && r < rect.min_row + freeze_rows)
            || r >= rect.min_row + freeze_rows + config.scroll_row_offset
        {
            visible_row_indices.push(r);
        }
    }

    let is_col_hidden = |sh: &xlsx6_grid::SparseSheet, c: u16| -> (bool, f64) {
        for cw in &sh.col_widths {
            if c >= cw.min_col && c <= cw.max_col {
                return (cw.hidden || cw.width <= 0.0, cw.width);
            }
        }
        (false, 8.43)
    };

    let mut cols = Vec::new();
    let mut col_geom: HashMap<u16, (i32, i32)> = HashMap::new();
    let mut cur_x = origin_x;
    let mut freeze_x = None;

    for &c in &visible_col_indices {
        let (hid, w_chars) = is_col_hidden(
            eng.sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?,
            c,
        );
        if hid {
            continue;
        }
        let w_px = quantize_col_width_px(w_chars, scale);
        let hid_before = c > rect.min_col
            && is_col_hidden(
                eng.sheet_ref(sid)
                    .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?,
                c - 1,
            )
            .0;
        let hid_after = c < rect.max_col
            && is_col_hidden(
                eng.sheet_ref(sid)
                    .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?,
                c + 1,
            )
            .0;
        cols.push(PixelAxisSlot {
            index: c as u32,
            start_px: cur_x,
            size_px: w_px,
            hidden_before: hid_before,
            hidden_after: hid_after,
        });
        col_geom.insert(c, (cur_x, w_px));
        cur_x += w_px;
        if freeze_cols > 0 && c == rect.min_col + freeze_cols - 1 {
            freeze_x = Some(cur_x);
        }
    }
    let canvas_width = (cur_x.max(origin_x + s_i32)) as u32;

    let mut rows = Vec::new();
    let mut row_geom: HashMap<u32, (i32, i32)> = HashMap::new();
    let mut cur_y = origin_y;
    let mut freeze_y = None;

    for &r in &visible_row_indices {
        if eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .is_row_hidden(r)
        {
            continue;
        }
        let h_pt = eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .row_props
            .get(&r)
            .and_then(|rp| rp.height)
            .unwrap_or(
                eng.sheet_ref(sid)
                    .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                    .default_row_height,
            );
        let h_px = quantize_row_height_px(h_pt, scale);
        let hid_before = r > rect.min_row
            && eng
                .sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                .is_row_hidden(r - 1);
        let hid_after = r < rect.max_row
            && eng
                .sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                .is_row_hidden(r + 1);
        rows.push(PixelAxisSlot {
            index: r,
            start_px: cur_y,
            size_px: h_px,
            hidden_before: hid_before,
            hidden_after: hid_after,
        });
        row_geom.insert(r, (cur_y, h_px));
        cur_y += h_px;
        if freeze_rows > 0 && r == rect.min_row + freeze_rows - 1 {
            freeze_y = Some(cur_y);
        }
    }
    let canvas_height = (cur_y.max(origin_y + s_i32)) as u32;

    let mut merge_anchors: HashMap<CellAddr, CellRect> = HashMap::new();
    let mut covered: HashSet<CellAddr> = HashSet::new();
    let mut internal_merge_h_edges: HashSet<(u32, u16)> = HashSet::new();
    let mut internal_merge_v_edges: HashSet<(u32, u16)> = HashSet::new();

    for m in &eng
        .sheet_ref(sid)
        .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
        .merges
    {
        if !m.intersects(rect) {
            continue;
        }
        let anchor = CellAddr {
            row: m.min_row.max(rect.min_row),
            col: m.min_col.max(rect.min_col),
        };
        let clipped = CellRect {
            min_row: anchor.row,
            min_col: anchor.col,
            max_row: m.max_row.min(rect.max_row),
            max_col: m.max_col.min(rect.max_col),
        };
        merge_anchors.insert(anchor, clipped);
        for mr in clipped.min_row..=clipped.max_row {
            for mc in clipped.min_col..=clipped.max_col {
                let pt = CellAddr { row: mr, col: mc };
                if pt != anchor {
                    covered.insert(pt);
                }
                if mr < clipped.max_row {
                    internal_merge_h_edges.insert((mr, mc));
                }
                if mc < clipped.max_col {
                    internal_merge_v_edges.insert((mr, mc));
                }
            }
        }
    }

    let sheet_tables: Vec<xlsx6_grid::TableSpec> = eng.tables_for_sheet(sid);

    let af_spec = eng
        .sheet_ref(sid)
        .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
        .auto_filter
        .clone();

    let mut filled_cells: HashSet<CellAddr> = HashSet::new();
    let mut cell_top_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();
    let mut cell_bot_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();
    let mut cell_lft_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();
    let mut cell_rgt_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();

    for r_slot in &rows {
        let r = r_slot.index;
        for c_slot in &cols {
            let c = c_slot.index as u16;
            let addr = CellAddr { row: r, col: c };
            let mut st = eng.resolve_cascaded_cell_style(sid, addr)?;
            for tbl in &sheet_tables {
                if tbl.rect.contains(addr) {
                    st = resolve_table_cell_style(
                        &st,
                        tbl,
                        config.default_table_style,
                        TableStyleFlags::default(),
                        addr,
                        &eng.styles_registry().theme,
                    );
                    break;
                }
            }
            let ext = eng.get_extended_cell_style(sid, addr)?;
            if !ext.matched_rule_priorities.is_empty() {
                st = ext.effective_style;
            }
            let bg = ext.color_scale_argb.or_else(|| {
                if let FillSpec::Solid(fc) = st.fill {
                    fc.resolve_argb(&eng.styles_registry().theme)
                } else {
                    None
                }
            });
            if let Some(argb) = bg {
                if (argb & 0x00FF_FFFF) != 0x00FF_FFFF {
                    filled_cells.insert(addr);
                }
            }
            let te = eng
                .get_effective_cell_border(sid, addr, CellSide::Top)
                .unwrap_or(st.border.top);
            let be = eng
                .get_effective_cell_border(sid, addr, CellSide::Bottom)
                .unwrap_or(st.border.bottom);
            let le = eng
                .get_effective_cell_border(sid, addr, CellSide::Left)
                .unwrap_or(st.border.left);
            let re = eng
                .get_effective_cell_border(sid, addr, CellSide::Right)
                .unwrap_or(st.border.right);

            if let Some(b) = map_border_edge(&te, &eng.styles_registry().theme) {
                cell_top_b.insert(addr, b);
            }
            if let Some(b) = map_border_edge(&be, &eng.styles_registry().theme) {
                cell_bot_b.insert(addr, b);
            }
            if let Some(b) = map_border_edge(&le, &eng.styles_registry().theme) {
                cell_lft_b.insert(addr, b);
            }
            if let Some(b) = map_border_edge(&re, &eng.styles_registry().theme) {
                cell_rgt_b.insert(addr, b);
            }
        }
    }

    // Propagate merged master fill into covered cells for accurate gridline suppression
    for (&anchor, &mrect) in &merge_anchors {
        if filled_cells.contains(&anchor) {
            for mr in mrect.min_row..=mrect.max_row {
                for mc in mrect.min_col..=mrect.max_col {
                    filled_cells.insert(CellAddr { row: mr, col: mc });
                }
            }
        }
    }

    let mut cells = Vec::new();
    for r_slot in &rows {
        let r = r_slot.index;
        let ry = r_slot.start_px;
        let rh = r_slot.size_px;
        for (ci_pos, c_slot) in cols.iter().enumerate() {
            let c = c_slot.index as u16;
            let cx = c_slot.start_px;
            let cw = c_slot.size_px;
            let addr = CellAddr { row: r, col: c };
            if covered.contains(&addr) {
                continue;
            }

            let (box_w, box_h, is_merged) = if let Some(&mrect) = merge_anchors.get(&addr) {
                let mut mw = 0;
                for mc in mrect.min_col..=mrect.max_col {
                    if let Some(&(_, w)) = col_geom.get(&mc) {
                        mw += w;
                    }
                }
                let mut mh = 0;
                for mr in mrect.min_row..=mrect.max_row {
                    if let Some(&(_, h)) = row_geom.get(&mr) {
                        mh += h;
                    }
                }
                (mw, mh, true)
            } else {
                (cw, rh, false)
            };

            let mut base_style = eng.resolve_cascaded_cell_style(sid, addr)?;
            for tbl in &sheet_tables {
                if tbl.rect.contains(addr) {
                    base_style = resolve_table_cell_style(
                        &base_style,
                        tbl,
                        config.default_table_style,
                        TableStyleFlags::default(),
                        addr,
                        &eng.styles_registry().theme,
                    );
                    break;
                }
            }
            let ext = eng.get_extended_cell_style(sid, addr)?;
            let eff_style = if !ext.matched_rule_priorities.is_empty() {
                ext.effective_style
            } else {
                base_style
            };

            let bg_argb = if let Some(cs) = ext.color_scale_argb {
                Some(cs)
            } else if let FillSpec::Solid(fc) = eff_style.fill {
                fc.resolve_argb(&eng.styles_registry().theme)
            } else {
                None
            };

            let val = eng
                .sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                .get_value(addr);
            let raw_f = eng
                .sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                .get(addr)
                .and_then(|sc| sc.raw_formula.clone());

            let icon_draw = ext.icon.as_ref().and_then(|ic| {
                if ic.icon_set == IconSetKind::NoIcons {
                    None
                } else {
                    Some((map_resolved_icon_to_shape(ic), ic.accent_argb))
                }
            });
            let show_val = ext.data_bar.as_ref().map(|d| d.show_value).unwrap_or(true)
                && ext.icon.as_ref().map(|i| i.show_value).unwrap_or(true);

            let icon_pad = if icon_draw.is_some() { 12 * s_i32 } else { 0 };
            let af_button = af_spec.as_ref().and_then(|af| {
                if r == af.range.min_row && c >= af.range.min_col && c <= af.range.max_col {
                    let rel = c - af.range.min_col;
                    let active = af
                        .columns
                        .iter()
                        .any(|fc| fc.col_id == rel && !fc.hidden_button);
                    Some(active)
                } else {
                    None
                }
            });
            let btn_pad = if af_button.is_some() { 14 * s_i32 } else { 0 };
            let indent_px = (eff_style.indent as i32) * 8 * s_i32;

            let avail_content_px = (box_w - 6 * s_i32 - icon_pad - btn_pad - indent_px).max(1);
            let max_num_chars = (avail_content_px
                / glyph_advance_px(scale, eff_style.font.bold).max(1))
            .max(1) as usize;

            let (raw_display, fmt_color) = if config.show_formulas {
                if let Some(ref rf) = raw_f {
                    let txt = if rf.starts_with('=') {
                        rf.clone()
                    } else {
                        format!("={}", rf)
                    };
                    (txt, None)
                } else {
                    let fc = format_cell_value_with_width(
                        &val,
                        eff_style.num_fmt.as_deref(),
                        eng.locale(),
                        eng.date_system(),
                        Some(max_num_chars),
                    );
                    (fc.text, fc.color)
                }
            } else {
                let width_cap = if matches!(val, CellValue::Number(_)) {
                    Some(max_num_chars)
                } else {
                    None
                };
                let mut fc = format_cell_value_with_width(
                    &val,
                    eff_style.num_fmt.as_deref(),
                    eng.locale(),
                    eng.date_system(),
                    width_cap,
                );
                if matches!(val, CellValue::Number(_)) && fc.text.chars().count() > max_num_chars {
                    fc.text = "#".repeat(max_num_chars);
                }
                (fc.text, fc.color)
            };

            let fg_argb = fmt_color
                .or_else(|| {
                    eff_style
                        .font
                        .color
                        .resolve_argb(&eng.styles_registry().theme)
                })
                .unwrap_or(0xFF00_0000);

            let resolved_h = effective_h_align(
                eff_style.h_align,
                &val,
                config.show_formulas,
                raw_f.is_some(),
            );

            // Compute sibling text overflow across visible contiguous empty unmerged cells
            let (clip_x, clip_w) = if !is_merged
                && !eff_style.wrap_text
                && !raw_display.is_empty()
                && matches!(val, CellValue::Text(_))
            {
                let needed = measure_bitmap_text_px(&raw_display, scale, eff_style.font.bold)
                    + 6 * s_i32
                    + icon_pad
                    + btn_pad
                    + indent_px;
                if needed <= box_w {
                    (cx, box_w)
                } else {
                    let is_empty_vis = |col_idx: u16| -> bool {
                        let na = CellAddr {
                            row: r,
                            col: col_idx,
                        };
                        let Some(sh) = eng.sheet_ref(sid) else {
                            return false;
                        };
                        sh.get_value(na).is_blank()
                            && sh.get(na).and_then(|sc| sc.raw_formula.as_ref()).is_none()
                            && !sh.merges.iter().any(|m| m.contains(na))
                    };
                    let mut l_pos = ci_pos;
                    let mut r_pos = ci_pos;
                    let mut span_w = box_w;
                    match resolved_h {
                        HAlign::Right => {
                            while span_w < needed && l_pos > 0 {
                                let prev_c = cols[l_pos - 1].index as u16;
                                if prev_c + 1 == (cols[l_pos].index as u16) && is_empty_vis(prev_c)
                                {
                                    l_pos -= 1;
                                    span_w += cols[l_pos].size_px;
                                } else {
                                    break;
                                }
                            }
                        }
                        HAlign::Center => {
                            let half = (needed - box_w + 1) / 2;
                            let mut lw = 0;
                            while lw < half && l_pos > 0 {
                                let prev_c = cols[l_pos - 1].index as u16;
                                if prev_c + 1 == (cols[l_pos].index as u16) && is_empty_vis(prev_c)
                                {
                                    l_pos -= 1;
                                    lw += cols[l_pos].size_px;
                                } else {
                                    break;
                                }
                            }
                            let mut rw = 0;
                            while rw < half && r_pos + 1 < cols.len() {
                                let next_c = cols[r_pos + 1].index as u16;
                                if (cols[r_pos].index as u16) + 1 == next_c && is_empty_vis(next_c)
                                {
                                    r_pos += 1;
                                    rw += cols[r_pos].size_px;
                                } else {
                                    break;
                                }
                            }
                            span_w = box_w + lw + rw;
                        }
                        _ => {
                            while span_w < needed && r_pos + 1 < cols.len() {
                                let next_c = cols[r_pos + 1].index as u16;
                                if (cols[r_pos].index as u16) + 1 == next_c && is_empty_vis(next_c)
                                {
                                    r_pos += 1;
                                    span_w += cols[r_pos].size_px;
                                } else {
                                    break;
                                }
                            }
                        }
                    }
                    (cols[l_pos].start_px, span_w)
                }
            } else {
                (cx, box_w)
            };

            let text_lines = if raw_display.is_empty() {
                Vec::new()
            } else if eff_style.wrap_text {
                wrap_bitmap_text_lines(&raw_display, avail_content_px, scale, eff_style.font.bold)
            } else {
                vec![raw_display]
            };

            let db_draw = ext
                .data_bar
                .as_ref()
                .map(|db| build_data_bar_draw(db, cx, ry, box_w, box_h, scale));

            let has_note = config.show_notes_indicators && eng.has_cell_note(sid, addr);

            cells.push(PixelCellDraw {
                row: r,
                col: c,
                x: cx,
                y: ry,
                width: box_w,
                height: box_h,
                clip_x,
                clip_width: clip_w,
                bg_argb,
                fg_argb,
                bold: eff_style.font.bold,
                italic: eff_style.font.italic,
                underline: eff_style.font.underline,
                strike: eff_style.font.strike,
                h_align: resolved_h,
                v_align: eff_style.v_align,
                wrap_text: eff_style.wrap_text,
                indent_px,
                text_lines,
                data_bar: db_draw,
                icon: icon_draw,
                show_value: show_val,
                has_note,
                autofilter_button: af_button,
            });
        }
    }

    // Resolve shared horizontal and vertical border winners + suppressed gridlines
    let show_gridlines = config.show_gridlines_override.unwrap_or(
        eng.sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .show_grid_lines,
    );
    let mut borders = Vec::new();
    let mut gridlines = Vec::new();

    // Horizontal boundaries: top of row 0, shared between rows[i] and rows[i+1], bottom of last row
    for (ri, r_slot) in rows.iter().enumerate() {
        let r = r_slot.index;
        if ri == 0 {
            for c_slot in &cols {
                let c = c_slot.index as u16;
                let addr = CellAddr { row: r, col: c };
                if let Some((st, col_argb)) = cell_top_b.get(&addr).copied() {
                    borders.push(PixelBorderSegment {
                        is_horizontal: true,
                        x1: c_slot.start_px,
                        y1: r_slot.start_px,
                        x2: c_slot.start_px + c_slot.size_px,
                        y2: r_slot.start_px,
                        style: st,
                        color_argb: col_argb,
                    });
                }
            }
        }
        let edge_y = r_slot.start_px + r_slot.size_px - s_i32;
        let next_r = rows.get(ri + 1).map(|s| s.index);
        for c_slot in &cols {
            let c = c_slot.index as u16;
            if internal_merge_h_edges.contains(&(r, c)) {
                continue;
            }
            let addr_above = CellAddr { row: r, col: c };
            let b_above = cell_bot_b.get(&addr_above).copied();
            let b_below = next_r
                .filter(|&nr| nr == r + 1)
                .and_then(|nr| cell_top_b.get(&CellAddr { row: nr, col: c }).copied());

            if let Some((st, col_argb)) = resolve_shared_border_winner(b_above, b_below) {
                borders.push(PixelBorderSegment {
                    is_horizontal: true,
                    x1: c_slot.start_px,
                    y1: edge_y,
                    x2: c_slot.start_px + c_slot.size_px,
                    y2: edge_y,
                    style: st,
                    color_argb: col_argb,
                });
            } else if show_gridlines {
                let below_filled = next_r
                    .map(|nr| filled_cells.contains(&CellAddr { row: nr, col: c }))
                    .unwrap_or(false);
                if !filled_cells.contains(&addr_above) && !below_filled {
                    gridlines.push((
                        c_slot.start_px,
                        edge_y,
                        c_slot.start_px + c_slot.size_px,
                        edge_y,
                    ));
                }
            }
        }
    }

    // Vertical boundaries: left of col 0, shared between cols[j] and cols[j+1], right of last col
    for (ci, c_slot) in cols.iter().enumerate() {
        let c = c_slot.index as u16;
        if ci == 0 {
            for r_slot in &rows {
                let r = r_slot.index;
                let addr = CellAddr { row: r, col: c };
                if let Some((st, col_argb)) = cell_lft_b.get(&addr).copied() {
                    borders.push(PixelBorderSegment {
                        is_horizontal: false,
                        x1: c_slot.start_px,
                        y1: r_slot.start_px,
                        x2: c_slot.start_px,
                        y2: r_slot.start_px + r_slot.size_px,
                        style: st,
                        color_argb: col_argb,
                    });
                }
            }
        }
        let edge_x = c_slot.start_px + c_slot.size_px - s_i32;
        let next_c = cols.get(ci + 1).map(|s| s.index as u16);
        for r_slot in &rows {
            let r = r_slot.index;
            if internal_merge_v_edges.contains(&(r, c)) {
                continue;
            }
            let addr_left = CellAddr { row: r, col: c };
            let b_left = cell_rgt_b.get(&addr_left).copied();
            let b_right = next_c
                .filter(|&nc| nc == c + 1)
                .and_then(|nc| cell_lft_b.get(&CellAddr { row: r, col: nc }).copied());

            if let Some((st, col_argb)) = resolve_shared_border_winner(b_left, b_right) {
                borders.push(PixelBorderSegment {
                    is_horizontal: false,
                    x1: edge_x,
                    y1: r_slot.start_px,
                    x2: edge_x,
                    y2: r_slot.start_px + r_slot.size_px,
                    style: st,
                    color_argb: col_argb,
                });
            } else if show_gridlines {
                let right_filled = next_c
                    .map(|nc| filled_cells.contains(&CellAddr { row: r, col: nc }))
                    .unwrap_or(false);
                if !filled_cells.contains(&addr_left) && !right_filled {
                    gridlines.push((
                        edge_x,
                        r_slot.start_px,
                        edge_x,
                        r_slot.start_px + r_slot.size_px,
                    ));
                }
            }
        }
    }

    // Active selection pixel bounding box
    let mut selected_cols = Vec::new();
    let mut selected_rows = Vec::new();
    let selection = config.active_selection.and_then(|(active_addr, sel_rect)| {
        for sc in sel_rect.min_col..=sel_rect.max_col {
            selected_cols.push(sc);
        }
        for sr in sel_rect.min_row..=sel_rect.max_row {
            selected_rows.push(sr);
        }
        let mut min_px = i32::MAX;
        let mut min_py = i32::MAX;
        let mut max_px = i32::MIN;
        let mut max_py = i32::MIN;
        for sr in sel_rect.min_row..=sel_rect.max_row {
            if let Some(&(ry, rh)) = row_geom.get(&sr) {
                min_py = min_py.min(ry);
                max_py = max_py.max(ry + rh);
            }
        }
        for sc in sel_rect.min_col..=sel_rect.max_col {
            if let Some(&(cx, cw)) = col_geom.get(&sc) {
                min_px = min_px.min(cx);
                max_px = max_px.max(cx + cw);
            }
        }
        if min_px >= max_px || min_py >= max_py {
            return None;
        }
        let active_rect = eng
            .sheet_ref(sid)?
            .merges
            .iter()
            .find(|m| m.contains(active_addr))
            .copied()
            .unwrap_or(CellRect {
                min_row: active_addr.row,
                min_col: active_addr.col,
                max_row: active_addr.row,
                max_col: active_addr.col,
            });
        let mut ax0 = i32::MAX;
        let mut ay0 = i32::MAX;
        let mut ax1 = i32::MIN;
        let mut ay1 = i32::MIN;
        for ar in active_rect.min_row..=active_rect.max_row {
            if let Some(&(ry, rh)) = row_geom.get(&ar) {
                ay0 = ay0.min(ry);
                ay1 = ay1.max(ry + rh);
            }
        }
        for ac in active_rect.min_col..=active_rect.max_col {
            if let Some(&(cx, cw)) = col_geom.get(&ac) {
                ax0 = ax0.min(cx);
                ax1 = ax1.max(cx + cw);
            }
        }
        let active_box = if ax0 < ax1 && ay0 < ay1 {
            Some((ax0, ay0, ax1 - ax0, ay1 - ay0))
        } else {
            None
        };
        Some(PixelSelectionOverlay {
            active_box,
            range_box: (min_px, min_py, max_px - min_px, max_py - min_py),
        })
    });

    let _ = SheetId(0);
    Ok(PixelCanvasScene {
        sheet_name: eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .name
            .clone(),
        dpi_scale: scale,
        canvas_width,
        canvas_height,
        origin_x,
        origin_y,
        show_headers: config.show_headers,
        show_gridlines,
        freeze_x,
        freeze_y,
        cols,
        rows,
        selected_cols,
        selected_rows,
        gridlines,
        cells,
        borders,
        selection,
    })
}

pub fn render_viewport_to_rgba(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    rect: CellRect,
    config: PixelCanvasConfig,
) -> Result<RgbaFrameBuffer, EngineError> {
    let scene = build_pixel_canvas_scene(eng, sheet, rect, config)?;
    Ok(rasterize_pixel_canvas_scene(&scene))
}

pub fn render_viewport_to_png_bytes(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    rect: CellRect,
    config: PixelCanvasConfig,
) -> Result<Vec<u8>, EngineError> {
    let fb = render_viewport_to_rgba(eng, sheet, rect, config)?;
    Ok(fb.to_png_bytes())
}
