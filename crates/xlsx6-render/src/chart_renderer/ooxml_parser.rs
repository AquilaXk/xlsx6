use super::{format_compact_tick, DEFAULT_CHART_PALETTE};
use crate::pixel_rasterizer::{ClipRect, RgbaFrameBuffer};
use crate::ttf_engine::FontRegistry;
use crate::vector_canvas::{
    draw_truetype_text_clipped, fill_circle_aa, fill_polygon_aa, fill_rect_f64_aa, fill_wedge_aa,
    stroke_circle_aa, stroke_line_aa, stroke_polyline_aa,
};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use xlsx6_edit::sparklines_charts::{compute_nice_axis_ticks, ChartKind};
use xlsx6_edit::WorkbookEngine;
use xlsx6_grid::{CellAddr, CellRect, CellValue};
use xlsx6_ooxml::{get_attr_local, XmlEvent, XmlTokenReader};

/// Parsed OOXML chart metadata extracted from `xl/charts/chart*.xml` & `xl/drawings/drawing*.xml`.
#[derive(Debug, Clone)]
pub struct ParsedOoxmlChart {
    pub part_path: String,
    pub sheet_index: usize,
    pub title: Option<String>,
    pub auto_title_deleted: bool,
    pub kind: ChartKind,
    pub series: Vec<ParsedOoxmlSeries>,
    pub anchor_from: (u32, u16),
    pub anchor_from_off_emu: (i64, i64),
    pub anchor_to: (u32, u16),
    pub anchor_to_off_emu: (i64, i64),
    /// Optional explicit extent `(cx_emu, cy_emu)` for `<xdr:oneCellAnchor>` / `<xdr:absoluteAnchor>`.
    pub anchor_ext_emu: Option<(i64, i64)>,
    pub hole_size_pct: u16,
    pub legend_pos: Option<String>,
    pub show_val_labels: bool,
    pub show_pct_labels: bool,
    pub show_major_gridlines: bool,
    pub has_val_axis: bool,
    pub has_cat_axis: bool,
    pub dark_label_badge: bool,
    pub chart_no_fill: bool,
    pub chart_no_border: bool,
    pub first_slice_ang_deg: f64,
}

#[derive(Debug, Clone)]
pub struct ParsedOoxmlSeries {
    pub name: String,
    pub categories: Vec<String>,
    pub values: Vec<f64>,
    pub formula_ref: Option<String>,
    pub tx_formula_ref: Option<String>,
    pub cat_formula_ref: Option<String>,
    pub fill_argb: Option<u32>,
    pub point_fill_argbs: BTreeMap<usize, u32>,
}

#[derive(Debug, Clone)]
struct DrawingChartAnchor {
    sheet_index: usize,
    chart_part: String,
    from_rc: (u32, u16),
    from_off_emu: (i64, i64),
    to_rc: (u32, u16),
    to_off_emu: (i64, i64),
    ext_emu: Option<(i64, i64)>,
}

fn resolve_opc_rel_target(base_part: &str, target: &str) -> String {
    let trimmed = target.trim_start_matches('/');
    if target.starts_with('/') {
        return trimmed.to_owned();
    }
    let mut stack: Vec<&str> = base_part.split('/').collect();
    if !stack.is_empty() {
        stack.pop(); // drop filename
    }
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.join("/")
}

fn parse_rels_xml(xml: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(mut reader) = XmlTokenReader::new(xml) else {
        return map;
    };
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "Relationship",
                attrs_raw,
                ..
            } => {
                if let (Some(id), Some(target)) = (
                    get_attr_local(attrs_raw, "Id"),
                    get_attr_local(attrs_raw, "Target"),
                ) {
                    map.insert(id.to_owned(), target.to_owned());
                }
            }
            _ => {}
        }
    }
    map
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Parses embedded OOXML chart parts from raw OPC ZIP part map (`xl/charts/chart*.xml`)
/// and binds `<xdr:from>/<xdr:to>` cell anchors + EMU offsets + sheet ownership via rels.
pub fn extract_ooxml_charts_from_parts(parts: &BTreeMap<String, Vec<u8>>) -> Vec<ParsedOoxmlChart> {
    let anchors = parse_drawing_chart_anchors(parts);
    let mut charts = Vec::new();
    let mut fallback_idx = 0usize;
    for (path, bytes) in parts {
        if !path.starts_with("xl/charts/chart") || !path.ends_with(".xml") {
            continue;
        }
        if let Ok(xml) = std::str::from_utf8(bytes) {
            if let Some(mut parsed) = parse_single_ooxml_chart_xml(path, xml) {
                if let Some(anc) = anchors
                    .iter()
                    .find(|a| a.chart_part == *path)
                    .or_else(|| anchors.get(fallback_idx))
                {
                    parsed.sheet_index = anc.sheet_index;
                    parsed.anchor_from = anc.from_rc;
                    parsed.anchor_from_off_emu = anc.from_off_emu;
                    parsed.anchor_to = anc.to_rc;
                    parsed.anchor_to_off_emu = anc.to_off_emu;
                    parsed.anchor_ext_emu = anc.ext_emu;
                }
                charts.push(parsed);
                fallback_idx += 1;
            }
        }
    }
    charts
}

fn parse_chart_sheet_range(formula_ref: &str, default_sheet: &str) -> Option<(String, CellRect)> {
    let trimmed = formula_ref.trim().trim_start_matches('=');
    let (sheet_raw, range_raw) = if let Some(bang) = trimmed.rfind('!') {
        let s = trimmed[..bang].trim();
        let unquoted = s
            .strip_prefix('\'')
            .and_then(|u| u.strip_suffix('\''))
            .map(|u| u.replace("''", "'"))
            .unwrap_or_else(|| s.to_owned());
        (unquoted, trimmed[bang + 1..].trim())
    } else {
        (default_sheet.to_owned(), trimmed)
    };
    let clean_range = range_raw.replace('$', "");
    let rect = if clean_range.contains(':') {
        CellRect::from_a1_range(&clean_range).ok()?
    } else {
        let addr = CellAddr::from_a1(&clean_range).ok()?;
        CellRect {
            min_row: addr.row,
            min_col: addr.col,
            max_row: addr.row,
            max_col: addr.col,
        }
    };
    Some((sheet_raw, rect))
}

/// Populates missing OOXML chart series values, categories, and names from live workbook cells
/// when the chart XML omits `<c:numCache>` / `<c:strCache>` (e.g. `<c:numRef><c:f>Sheet!A1:A5</c:f>`).
pub(crate) fn resolve_ooxml_chart_from_workbook(
    och: &mut ParsedOoxmlChart,
    eng: &WorkbookEngine,
    default_sheet: &str,
) {
    for ser in &mut och.series {
        if ser.values.is_empty() {
            if let Some(ref fref) = ser.formula_ref {
                if let Some((sname, rect)) = parse_chart_sheet_range(fref, default_sheet) {
                    if let Some(sid) = eng.sheet_id(&sname) {
                        if let Some(sh) = eng.sheet_ref(sid) {
                            let cells_area = ((rect.max_row - rect.min_row + 1) as u64)
                                .saturating_mul((rect.max_col - rect.min_col + 1) as u64);
                            if cells_area <= 10_000 {
                                for r in rect.min_row..=rect.max_row {
                                    for c in rect.min_col..=rect.max_col {
                                        let v = sh.get_value(CellAddr { row: r, col: c });
                                        match v {
                                            CellValue::Number(n) if n.is_finite() => {
                                                ser.values.push(n);
                                            }
                                            CellValue::Blank => ser.values.push(0.0),
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if ser.categories.is_empty() {
            if let Some(ref cref) = ser.cat_formula_ref {
                if let Some((sname, rect)) = parse_chart_sheet_range(cref, default_sheet) {
                    if let Some(sid) = eng.sheet_id(&sname) {
                        if let Some(sh) = eng.sheet_ref(sid) {
                            let cells_area = ((rect.max_row - rect.min_row + 1) as u64)
                                .saturating_mul((rect.max_col - rect.min_col + 1) as u64);
                            if cells_area <= 10_000 {
                                for r in rect.min_row..=rect.max_row {
                                    for c in rect.min_col..=rect.max_col {
                                        let v = sh.get_value(CellAddr { row: r, col: c });
                                        let lbl = match v {
                                            CellValue::Text(s) => s,
                                            CellValue::Number(n) => format_compact_tick(n),
                                            CellValue::Bool(b) => {
                                                if b {
                                                    "TRUE".to_owned()
                                                } else {
                                                    "FALSE".to_owned()
                                                }
                                            }
                                            _ => String::new(),
                                        };
                                        ser.categories.push(lbl);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if ser.name.starts_with("Series ") {
            if let Some(ref tref) = ser.tx_formula_ref {
                if let Some((sname, rect)) = parse_chart_sheet_range(tref, default_sheet) {
                    if let Some(sid) = eng.sheet_id(&sname) {
                        if let Some(sh) = eng.sheet_ref(sid) {
                            let v = sh.get_value(CellAddr {
                                row: rect.min_row,
                                col: rect.min_col,
                            });
                            if let CellValue::Text(s) = v {
                                if !s.trim().is_empty() {
                                    ser.name = s;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn map_drawing_parts_to_sheet_index(parts: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, usize> {
    let mut map = BTreeMap::new();
    for (path, bytes) in parts {
        let lower = path.to_ascii_lowercase();
        if !lower.starts_with("xl/worksheets/_rels/sheet") || !lower.ends_with(".xml.rels") {
            continue;
        }
        let stem = lower
            .trim_start_matches("xl/worksheets/_rels/sheet")
            .trim_end_matches(".xml.rels");
        let sheet_idx = stem
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .unwrap_or(0);
        let sheet_part = format!("xl/worksheets/sheet{stem}.xml");
        if let Ok(xml) = std::str::from_utf8(bytes) {
            for target in parse_rels_xml(xml).values() {
                if target.to_ascii_lowercase().contains("drawing")
                    && target.to_ascii_lowercase().ends_with(".xml")
                {
                    let resolved = resolve_opc_rel_target(&sheet_part, target);
                    map.insert(resolved, sheet_idx);
                }
            }
        }
    }
    map
}

fn parse_drawing_chart_anchors(parts: &BTreeMap<String, Vec<u8>>) -> Vec<DrawingChartAnchor> {
    let drawing_to_sheet = map_drawing_parts_to_sheet_index(parts);
    let mut out = Vec::new();
    for (path, bytes) in parts {
        if !path.starts_with("xl/drawings/drawing") || !path.ends_with(".xml") {
            continue;
        }
        let Ok(xml) = std::str::from_utf8(bytes) else {
            continue;
        };
        let sheet_index = drawing_to_sheet.get(path).copied().unwrap_or(0);
        let rels_path = path.replace("xl/drawings/", "xl/drawings/_rels/") + ".rels";
        let drawing_rels = parts
            .get(&rels_path)
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(parse_rels_xml)
            .unwrap_or_default();

        let Ok(mut reader) = XmlTokenReader::new(xml) else {
            continue;
        };
        let mut in_anchor = false;
        let mut is_one_cell = false;
        let mut in_from = false;
        let mut in_to = false;
        let mut cur_tag = "";
        let mut f_col = 1u16;
        let mut f_row = 1u32;
        let mut f_col_off = 0i64;
        let mut f_row_off = 0i64;
        let mut t_col = 8u16;
        let mut t_row = 16u32;
        let mut t_col_off = 0i64;
        let mut t_row_off = 0i64;
        let mut ext_emu: Option<(i64, i64)> = None;
        let mut chart_rid: Option<String> = None;

        while let Ok(ev) = reader.next_event() {
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name,
                    attrs_raw,
                    ..
                } => match local_name {
                    "twoCellAnchor" | "oneCellAnchor" => {
                        in_anchor = true;
                        is_one_cell = local_name == "oneCellAnchor";
                        f_col = 1;
                        f_row = 1;
                        f_col_off = 0;
                        f_row_off = 0;
                        t_col = 8;
                        t_row = 16;
                        t_col_off = 0;
                        t_row_off = 0;
                        ext_emu = None;
                        chart_rid = None;
                    }
                    "ext" if in_anchor && is_one_cell && ext_emu.is_none() => {
                        if let (Some(cx), Some(cy)) = (
                            get_attr_local(attrs_raw, "cx").and_then(|s| s.parse::<i64>().ok()),
                            get_attr_local(attrs_raw, "cy").and_then(|s| s.parse::<i64>().ok()),
                        ) {
                            if cx > 0 && cy > 0 {
                                ext_emu = Some((cx, cy));
                            }
                        }
                    }
                    "from" if in_anchor => in_from = true,
                    "to" if in_anchor => in_to = true,
                    "col" | "row" | "colOff" | "rowOff" if in_from || in_to => cur_tag = local_name,
                    "chart" if in_anchor => {
                        if let Some(rid) = get_attr_local(attrs_raw, "id") {
                            chart_rid = Some(rid.to_owned());
                        }
                    }
                    _ => {}
                },
                XmlEvent::Text(txt) => {
                    let t = txt.trim();
                    match cur_tag {
                        "col" => {
                            if let Ok(v) = t.parse::<u16>() {
                                if in_from {
                                    f_col = v + 1;
                                } else if in_to {
                                    t_col = v + 1;
                                }
                            }
                        }
                        "row" => {
                            if let Ok(v) = t.parse::<u32>() {
                                if in_from {
                                    f_row = v + 1;
                                } else if in_to {
                                    t_row = v + 1;
                                }
                            }
                        }
                        "colOff" => {
                            if let Ok(v) = t.parse::<i64>() {
                                if in_from {
                                    f_col_off = v;
                                } else if in_to {
                                    t_col_off = v;
                                }
                            }
                        }
                        "rowOff" => {
                            if let Ok(v) = t.parse::<i64>() {
                                if in_from {
                                    f_row_off = v;
                                } else if in_to {
                                    t_row_off = v;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                XmlEvent::EndElement { local_name, .. } => match local_name {
                    "col" | "row" | "colOff" | "rowOff" => cur_tag = "",
                    "from" => in_from = false,
                    "to" => in_to = false,
                    "twoCellAnchor" | "oneCellAnchor" => {
                        in_anchor = false;
                        if let Some(rid) = chart_rid.take() {
                            let target = drawing_rels
                                .get(&rid)
                                .map(|t| resolve_opc_rel_target(path, t))
                                .unwrap_or_default();
                            out.push(DrawingChartAnchor {
                                sheet_index,
                                chart_part: target,
                                from_rc: (f_row, f_col),
                                from_off_emu: (f_row_off, f_col_off),
                                to_rc: if is_one_cell {
                                    (f_row, f_col)
                                } else {
                                    (t_row, t_col)
                                },
                                to_off_emu: if is_one_cell {
                                    (f_row_off, f_col_off)
                                } else {
                                    (t_row_off, t_col_off)
                                },
                                ext_emu: if is_one_cell { ext_emu } else { None },
                            });
                        }
                        is_one_cell = false;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
    out
}

/// Rasterizes a parsed third-party OOXML chart (`ParsedOoxmlChart`) directly onto `RgbaFrameBuffer`
/// with title (explicit or auto-title), legend, Y-axis ticks & major gridlines, X-axis category
/// labels, and data labels (`showVal` / `showPercent`).
#[allow(clippy::too_many_arguments)]
pub fn rasterize_parsed_ooxml_chart_to_fb(
    och: &ParsedOoxmlChart,
    fb: &mut RgbaFrameBuffer,
    fonts: &mut FontRegistry,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    dpi_scale: f64,
    clip: ClipRect,
) {
    if width < 40.0 || height < 30.0 || och.series.is_empty() {
        return;
    }
    let chart_clip = clip.intersect(ClipRect {
        x: x.floor() as i32,
        y: y.floor() as i32,
        width: width.ceil() as i32,
        height: height.ceil() as i32,
    });
    if chart_clip.width <= 0 || chart_clip.height <= 0 {
        return;
    }

    let bg_color = match och.kind {
        ChartKind::Pie | ChartKind::Doughnut if !och.chart_no_fill => 0xFFF4_F4F4,
        _ => 0xFFFF_FFFF,
    };
    fill_rect_f64_aa(fb, x, y, width, height, bg_color, chart_clip);
    if !och.chart_no_border {
        let bw = (0.75 * dpi_scale).max(1.0);
        stroke_line_aa(fb, x, y, x + width, y, bw, 0xFFD9_D9D9, chart_clip);
        stroke_line_aa(
            fb,
            x,
            y + height,
            x + width,
            y + height,
            bw,
            0xFFD9_D9D9,
            chart_clip,
        );
        stroke_line_aa(fb, x, y, x, y + height, bw, 0xFFD9_D9D9, chart_clip);
        stroke_line_aa(
            fb,
            x + width,
            y,
            x + width,
            y + height,
            bw,
            0xFFD9_D9D9,
            chart_clip,
        );
    }

    let effective_title: Option<&str> = och.title.as_deref().or_else(|| {
        if !och.auto_title_deleted && och.series.len() == 1 && !och.series[0].name.is_empty() {
            Some(och.series[0].name.as_str())
        } else {
            None
        }
    });

    let title_px = (14.0 * dpi_scale).clamp(9.0, 28.0) as f32;
    let label_px = (8.5 * dpi_scale).clamp(6.5, 18.0) as f32;
    let mut top_y = y + 10.0 * dpi_scale;
    if let Some(title) = effective_title {
        let tw = fonts.measure_text_px(title, "Liberation Sans", title_px, true, false) as f64;
        draw_truetype_text_clipped(
            fb,
            fonts,
            title,
            "Liberation Sans",
            title_px,
            true,
            false,
            false,
            false,
            (x + (width - tw) * 0.5) as f32,
            (y + 8.0 * dpi_scale + (title_px as f64) * 0.85) as f32,
            0xFF40_4040,
            chart_clip,
        );
        top_y = y + 14.0 * dpi_scale + (title_px as f64) * 1.3;
    }

    match och.kind {
        ChartKind::Pie | ChartKind::Doughnut => {
            let first = &och.series[0];
            let has_right_legend =
                och.legend_pos.as_deref() == Some("r") && !first.categories.is_empty();
            let legend_w = if has_right_legend {
                (width * 0.28).clamp(72.0 * dpi_scale, 130.0 * dpi_scale)
            } else {
                0.0
            };
            let plot_w = (width - 20.0 * dpi_scale - legend_w).max(20.0);
            let plot_h = (y + height - top_y - 12.0 * dpi_scale).max(20.0);
            let cx = x + 10.0 * dpi_scale + plot_w * 0.5;
            let cy = top_y + plot_h * 0.5;
            let outer_r = (plot_w.min(plot_h) * 0.45).max(8.0);
            let inner_r = if och.kind == ChartKind::Doughnut {
                let hole_frac = (och.hole_size_pct as f64 / 100.0).clamp(0.15, 0.85);
                outer_r * hole_frac
            } else {
                0.0
            };

            let tot: f64 = first.values.iter().map(|v| v.max(0.0)).sum();
            if tot > 0.0 {
                let mut angle = -PI * 0.5 + och.first_slice_ang_deg.to_radians();
                let mut label_positions: Vec<(f64, f64, String)> = Vec::new();
                for (i, &val) in first.values.iter().enumerate() {
                    let frac = val.max(0.0) / tot;
                    let sweep = frac * 2.0 * PI;
                    let col =
                        first.point_fill_argbs.get(&i).copied().unwrap_or_else(|| {
                            DEFAULT_CHART_PALETTE[i % DEFAULT_CHART_PALETTE.len()]
                        });
                    fill_wedge_aa(
                        fb,
                        cx,
                        cy,
                        outer_r,
                        inner_r,
                        angle,
                        angle + sweep,
                        col,
                        chart_clip,
                    );
                    let mid = angle + sweep * 0.5;
                    let lbl_r = if inner_r > 0.0 {
                        (inner_r + outer_r) * 0.5
                    } else {
                        outer_r * 0.65
                    };
                    if och.show_pct_labels {
                        label_positions.push((
                            cx + lbl_r * mid.cos(),
                            cy + lbl_r * mid.sin(),
                            format!("{}%", (frac * 100.0).round() as i32),
                        ));
                    } else if och.show_val_labels {
                        label_positions.push((
                            cx + lbl_r * mid.cos(),
                            cy + lbl_r * mid.sin(),
                            format_compact_tick(val),
                        ));
                    }
                    angle += sweep;
                }

                // Draw data labels on top of slices
                let dl_px = (8.5 * dpi_scale).clamp(6.5, 16.0) as f32;
                for (lx, ly, text) in &label_positions {
                    let tw =
                        fonts.measure_text_px(text, "Liberation Sans", dl_px, true, false) as f64;
                    let pad = 2.5 * dpi_scale;
                    if och.dark_label_badge {
                        fill_rect_f64_aa(
                            fb,
                            lx - tw * 0.5 - pad,
                            ly - (dl_px as f64) * 0.55 - pad * 0.5,
                            tw + pad * 2.0,
                            (dl_px as f64) + pad,
                            0xD040_4040,
                            chart_clip,
                        );
                    }
                    draw_truetype_text_clipped(
                        fb,
                        fonts,
                        text,
                        "Liberation Sans",
                        dl_px,
                        true,
                        false,
                        false,
                        false,
                        (lx - tw * 0.5) as f32,
                        (ly + (dl_px as f64) * 0.32) as f32,
                        if och.dark_label_badge {
                            0xFFFF_FFFF
                        } else {
                            0xFF26_2626
                        },
                        chart_clip,
                    );
                }
            }

            // Right-side legend with color swatches and category labels
            if has_right_legend {
                let n_cats = first.categories.len().min(first.values.len().max(1));
                let item_h = (label_px as f64) * 1.55;
                let total_h = (n_cats as f64) * item_h;
                let start_y = top_y + ((plot_h - total_h) * 0.5).max(4.0 * dpi_scale);
                let lx = x + width - legend_w + 4.0 * dpi_scale;
                let sw = (6.5 * dpi_scale).max(5.0);
                for (i, cat) in first.categories.iter().take(n_cats).enumerate() {
                    let iy = start_y + (i as f64) * item_h;
                    let col =
                        first.point_fill_argbs.get(&i).copied().unwrap_or_else(|| {
                            DEFAULT_CHART_PALETTE[i % DEFAULT_CHART_PALETTE.len()]
                        });
                    fill_rect_f64_aa(fb, lx, iy + 1.0, sw, sw, col, chart_clip);
                    draw_truetype_text_clipped(
                        fb,
                        fonts,
                        cat,
                        "Liberation Sans",
                        label_px,
                        false,
                        false,
                        false,
                        false,
                        (lx + sw + 4.0 * dpi_scale) as f32,
                        (iy + sw + 0.5) as f32,
                        0xFF40_4040,
                        chart_clip,
                    );
                }
            }
        }
        ChartKind::Radar => {
            let cx = x + width * 0.5;
            let cy = top_y + (y + height - top_y) * 0.52;
            let radius = (width.min(y + height - top_y) * 0.36).max(16.0);
            let pts = och
                .series
                .iter()
                .map(|s| s.values.len())
                .max()
                .unwrap_or(3)
                .max(3);
            let max_v = och
                .series
                .iter()
                .flat_map(|s| s.values.iter().copied())
                .fold(0.0f64, f64::max)
                .max(1.0);
            for ring in 1..=4 {
                let r = radius * (ring as f64 / 4.0);
                stroke_circle_aa(
                    fb,
                    cx,
                    cy,
                    r,
                    (0.75 * dpi_scale).max(0.75),
                    0xFFD9_D9D9,
                    chart_clip,
                );
            }
            for k in 0..pts {
                let ang = -PI * 0.5 + (k as f64) * 2.0 * PI / (pts as f64);
                stroke_line_aa(
                    fb,
                    cx,
                    cy,
                    cx + radius * ang.cos(),
                    cy + radius * ang.sin(),
                    (0.75 * dpi_scale).max(0.75),
                    0xFFD9_D9D9,
                    chart_clip,
                );
            }
            for (si, ser) in och.series.iter().enumerate() {
                let col = ser
                    .fill_argb
                    .unwrap_or_else(|| DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]);
                let mut poly = Vec::with_capacity(pts + 1);
                for (k, &v) in ser.values.iter().enumerate().take(pts) {
                    let ang = -PI * 0.5 + (k as f64) * 2.0 * PI / (pts as f64);
                    let r = radius * (v.max(0.0) / max_v).clamp(0.0, 1.0);
                    poly.push((cx + r * ang.cos(), cy + r * ang.sin()));
                }
                if poly.len() >= 3 {
                    let fill_c = (col & 0x00FF_FFFF) | 0x3800_0000;
                    fill_polygon_aa(fb, &poly, fill_c, chart_clip);
                    poly.push(poly[0]);
                    stroke_polyline_aa(fb, &poly, (1.5 * dpi_scale).max(1.2), col, chart_clip);
                }
            }
        }
        ChartKind::BarClustered | ChartKind::BarStacked | ChartKind::BarPercentStacked => {
            let pts = och
                .series
                .iter()
                .map(|s| s.values.len())
                .max()
                .unwrap_or(1)
                .max(1);
            let is_pct = och.kind == ChartKind::BarPercentStacked;
            let is_stacked = matches!(
                och.kind,
                ChartKind::BarStacked | ChartKind::BarPercentStacked
            );
            let max_raw = if is_pct {
                100.0
            } else if is_stacked {
                (0..pts)
                    .map(|ci| {
                        och.series
                            .iter()
                            .map(|s| s.values.get(ci).copied().unwrap_or(0.0).max(0.0))
                            .sum::<f64>()
                    })
                    .fold(0.0f64, f64::max)
                    .max(1.0)
            } else {
                och.series
                    .iter()
                    .flat_map(|s| s.values.iter().copied())
                    .fold(0.0f64, f64::max)
                    .max(1.0)
            };
            let axis_spec = xlsx6_edit::sparklines_charts::ChartAxisSpec::default();
            let ticks = compute_nice_axis_ticks(0.0, max_raw, &axis_spec, 6);
            let x_max = ticks.max.max(1.0);
            let left_pad = 44.0 * dpi_scale;
            let right_pad = 14.0 * dpi_scale;
            let bottom_pad = 22.0 * dpi_scale;
            let plot_x = x + left_pad;
            let plot_y = top_y + 6.0 * dpi_scale;
            let plot_w = (width - left_pad - right_pad).max(20.0);
            let plot_h = (y + height - plot_y - bottom_pad).max(20.0);

            for &tk in &ticks.ticks {
                let gx = plot_x + (tk / x_max).clamp(0.0, 1.0) * plot_w;
                if och.show_major_gridlines {
                    stroke_line_aa(
                        fb,
                        gx,
                        plot_y,
                        gx,
                        plot_y + plot_h,
                        (0.75 * dpi_scale).max(0.75),
                        0xFFD9_D9D9,
                        chart_clip,
                    );
                }
                if och.has_val_axis {
                    let lbl = format_compact_tick(tk);
                    let lw = fonts.measure_text_px(&lbl, "Liberation Sans", label_px, false, false)
                        as f64;
                    draw_truetype_text_clipped(
                        fb,
                        fonts,
                        &lbl,
                        "Liberation Sans",
                        label_px,
                        false,
                        false,
                        false,
                        false,
                        (gx - lw * 0.5) as f32,
                        (plot_y + plot_h + label_px as f64 + 2.0 * dpi_scale) as f32,
                        0xFF59_5959,
                        chart_clip,
                    );
                }
            }
            let cat_h = plot_h / (pts as f64);
            let group_h = cat_h * 0.60;
            let mut stacked_acc = vec![0.0f64; pts];
            for (si, ser) in och.series.iter().enumerate() {
                let col = ser
                    .fill_argb
                    .unwrap_or_else(|| DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]);
                for (ci, acc_slot) in stacked_acc.iter_mut().enumerate().take(pts) {
                    let raw_v = ser.values.get(ci).copied().unwrap_or(0.0).max(0.0);
                    let v = if is_pct {
                        let tot: f64 = och
                            .series
                            .iter()
                            .map(|s| s.values.get(ci).copied().unwrap_or(0.0).max(0.0))
                            .sum();
                        if tot > 0.0 {
                            raw_v * 100.0 / tot
                        } else {
                            0.0
                        }
                    } else {
                        raw_v
                    };
                    if is_stacked {
                        let x0 = plot_x + (*acc_slot / x_max) * plot_w;
                        let bw = (v / x_max) * plot_w;
                        let by = plot_y + (ci as f64) * cat_h + (cat_h - group_h) * 0.5;
                        fill_rect_f64_aa(fb, x0, by, bw.max(1.0), group_h, col, chart_clip);
                        *acc_slot += v;
                    } else {
                        let bar_h = (group_h / (och.series.len().max(1) as f64)).max(2.0);
                        let bw = (v / x_max) * plot_w;
                        let by = plot_y
                            + (ci as f64) * cat_h
                            + (cat_h - group_h) * 0.5
                            + (si as f64) * bar_h;
                        fill_rect_f64_aa(fb, plot_x, by, bw.max(1.0), bar_h, col, chart_clip);
                    }
                }
            }
            if och.has_cat_axis {
                for (ci, cat) in och.series[0].categories.iter().enumerate().take(pts) {
                    let cy_c = plot_y + (ci as f64 + 0.5) * cat_h + (label_px as f64) * 0.35;
                    let lw = fonts.measure_text_px(cat, "Liberation Sans", label_px, false, false)
                        as f64;
                    draw_truetype_text_clipped(
                        fb,
                        fonts,
                        cat,
                        "Liberation Sans",
                        label_px,
                        false,
                        false,
                        false,
                        false,
                        (plot_x - lw - 4.0 * dpi_scale).max(x + 2.0) as f32,
                        cy_c as f32,
                        0xFF59_5959,
                        chart_clip,
                    );
                }
            }
        }
        _ => {
            let pts = och
                .series
                .iter()
                .map(|s| s.values.len())
                .max()
                .unwrap_or(1)
                .max(1);
            let is_pct = och.kind == ChartKind::ColumnPercentStacked;
            let is_stacked = matches!(
                och.kind,
                ChartKind::ColumnStacked | ChartKind::ColumnPercentStacked | ChartKind::AreaStacked
            );
            let max_raw = if is_pct {
                100.0
            } else if is_stacked {
                (0..pts)
                    .map(|ci| {
                        och.series
                            .iter()
                            .map(|s| s.values.get(ci).copied().unwrap_or(0.0).max(0.0))
                            .sum::<f64>()
                    })
                    .fold(0.0f64, f64::max)
                    .max(1.0)
            } else {
                och.series
                    .iter()
                    .flat_map(|s| s.values.iter().copied())
                    .fold(0.0f64, f64::max)
                    .max(1.0)
            };
            let axis_spec = xlsx6_edit::sparklines_charts::ChartAxisSpec::default();
            let ticks = compute_nice_axis_ticks(0.0, max_raw, &axis_spec, 8);
            let y_max = ticks.max.max(1.0);

            let left_pad = if och.has_val_axis {
                34.0 * dpi_scale
            } else {
                14.0 * dpi_scale
            };
            let right_pad = 12.0 * dpi_scale;
            let bottom_pad = if och.has_cat_axis {
                24.0 * dpi_scale
            } else {
                12.0 * dpi_scale
            };
            let plot_x = x + left_pad;
            let plot_y = top_y + 6.0 * dpi_scale;
            let plot_w = (width - left_pad - right_pad).max(20.0);
            let plot_h = (y + height - plot_y - bottom_pad).max(20.0);

            let y_to_px =
                |v: f64| -> f64 { plot_y + plot_h - ((v / y_max).clamp(0.0, 1.0)) * plot_h };

            // Horizontal major gridlines & Y-axis tick labels
            for &tk in &ticks.ticks {
                let gy = y_to_px(tk);
                if och.show_major_gridlines {
                    stroke_line_aa(
                        fb,
                        plot_x,
                        gy,
                        plot_x + plot_w,
                        gy,
                        (0.75 * dpi_scale).max(0.75),
                        0xFFD9_D9D9,
                        chart_clip,
                    );
                }
                if och.has_val_axis {
                    let lbl = format_compact_tick(tk);
                    let lw = fonts.measure_text_px(&lbl, "Liberation Sans", label_px, false, false)
                        as f64;
                    draw_truetype_text_clipped(
                        fb,
                        fonts,
                        &lbl,
                        "Liberation Sans",
                        label_px,
                        false,
                        false,
                        false,
                        false,
                        (plot_x - lw - 5.0 * dpi_scale) as f32,
                        (gy + (label_px as f64) * 0.35) as f32,
                        0xFF59_5959,
                        chart_clip,
                    );
                }
            }

            // Bottom X-axis line
            stroke_line_aa(
                fb,
                plot_x,
                plot_y + plot_h,
                plot_x + plot_w,
                plot_y + plot_h,
                (0.9 * dpi_scale).max(1.0),
                0xFFD9_D9D9,
                chart_clip,
            );

            let cat_w = plot_w / (pts as f64);
            match och.kind {
                ChartKind::Line
                | ChartKind::LineMarkers
                | ChartKind::Area
                | ChartKind::AreaStacked => {
                    let mut stack_base = vec![0.0f64; pts];
                    for (si, ser) in och.series.iter().enumerate() {
                        let col = ser.fill_argb.unwrap_or_else(|| {
                            DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]
                        });
                        let mut line_pts = Vec::with_capacity(ser.values.len());
                        let mut base_pts = Vec::with_capacity(ser.values.len());
                        for (ci, &v) in ser.values.iter().enumerate() {
                            let cx_p = plot_x + (ci as f64 + 0.5) * cat_w;
                            let top_v = if och.kind == ChartKind::AreaStacked {
                                stack_base[ci] + v.max(0.0)
                            } else {
                                v
                            };
                            let bot_v = if och.kind == ChartKind::AreaStacked {
                                stack_base[ci]
                            } else {
                                0.0
                            };
                            line_pts.push((cx_p, y_to_px(top_v)));
                            base_pts.push((cx_p, y_to_px(bot_v)));
                            if och.kind == ChartKind::AreaStacked {
                                stack_base[ci] = top_v;
                            }
                        }
                        if matches!(och.kind, ChartKind::Area | ChartKind::AreaStacked)
                            && line_pts.len() >= 2
                        {
                            let mut poly = line_pts.clone();
                            for bp in base_pts.iter().rev() {
                                poly.push(*bp);
                            }
                            let fill_c = (col & 0x00FF_FFFF) | 0x6000_0000;
                            fill_polygon_aa(fb, &poly, fill_c, chart_clip);
                        }
                        if line_pts.len() >= 2 {
                            stroke_polyline_aa(
                                fb,
                                &line_pts,
                                (1.8 * dpi_scale).max(1.2),
                                col,
                                chart_clip,
                            );
                        }
                        if och.kind == ChartKind::LineMarkers {
                            let mr = (3.2 * dpi_scale).max(2.2);
                            for &(px_m, py_m) in &line_pts {
                                fill_circle_aa(fb, px_m, py_m, mr, col, chart_clip);
                            }
                        }
                    }
                }
                ChartKind::Scatter | ChartKind::Bubble => {
                    let mr = if och.kind == ChartKind::Bubble {
                        (6.0 * dpi_scale).max(4.0)
                    } else {
                        (3.2 * dpi_scale).max(2.2)
                    };
                    for (si, ser) in och.series.iter().enumerate() {
                        let col = ser.fill_argb.unwrap_or_else(|| {
                            DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]
                        });
                        let fill_c = if och.kind == ChartKind::Bubble {
                            (col & 0x00FF_FFFF) | 0x9000_0000
                        } else {
                            col
                        };
                        for (ci, &v) in ser.values.iter().enumerate() {
                            let cx_p = plot_x + (ci as f64 + 0.5) * cat_w;
                            let cy_p = y_to_px(v);
                            fill_circle_aa(fb, cx_p, cy_p, mr, fill_c, chart_clip);
                        }
                    }
                }
                ChartKind::ColumnStacked | ChartKind::ColumnPercentStacked => {
                    let group_w = cat_w * 0.56;
                    let mut acc = vec![0.0f64; pts];
                    for (si, ser) in och.series.iter().enumerate() {
                        let col = ser.fill_argb.unwrap_or_else(|| {
                            DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]
                        });
                        for (ci, acc_slot) in acc.iter_mut().enumerate().take(pts) {
                            let raw_v = ser.values.get(ci).copied().unwrap_or(0.0).max(0.0);
                            let v = if is_pct {
                                let tot: f64 = och
                                    .series
                                    .iter()
                                    .map(|s| s.values.get(ci).copied().unwrap_or(0.0).max(0.0))
                                    .sum();
                                if tot > 0.0 {
                                    raw_v * 100.0 / tot
                                } else {
                                    0.0
                                }
                            } else {
                                raw_v
                            };
                            let y_bot = y_to_px(*acc_slot);
                            let y_top = y_to_px(*acc_slot + v);
                            let bx = plot_x + (ci as f64) * cat_w + (cat_w - group_w) * 0.5;
                            fill_rect_f64_aa(
                                fb,
                                bx,
                                y_top,
                                group_w,
                                (y_bot - y_top).max(1.0),
                                col,
                                chart_clip,
                            );
                            *acc_slot += v;
                        }
                    }
                }
                _ => {
                    let group_w = cat_w * 0.56;
                    let bar_w = (group_w / (och.series.len().max(1) as f64)).max(2.0);
                    for (si, ser) in och.series.iter().enumerate() {
                        let col = ser.fill_argb.unwrap_or_else(|| {
                            DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]
                        });
                        for (ci, &v) in ser.values.iter().enumerate() {
                            let bh = (v.max(0.0) / y_max) * plot_h;
                            let bx = plot_x
                                + (ci as f64) * cat_w
                                + (cat_w - group_w) * 0.5
                                + (si as f64) * bar_w;
                            let by = plot_y + plot_h - bh;
                            fill_rect_f64_aa(fb, bx, by, bar_w, bh.max(1.0), col, chart_clip);

                            if och.show_val_labels {
                                let dl = format_compact_tick(v);
                                let dw = fonts.measure_text_px(
                                    &dl,
                                    "Liberation Sans",
                                    label_px * 0.92,
                                    false,
                                    false,
                                ) as f64;
                                draw_truetype_text_clipped(
                                    fb,
                                    fonts,
                                    &dl,
                                    "Liberation Sans",
                                    label_px * 0.92,
                                    false,
                                    false,
                                    false,
                                    false,
                                    (bx + (bar_w - dw) * 0.5) as f32,
                                    (by - 3.5 * dpi_scale) as f32,
                                    0xFF40_4040,
                                    chart_clip,
                                );
                            }
                        }
                    }
                }
            }

            // X-axis category labels
            if och.has_cat_axis {
                let cats = &och.series[0].categories;
                for (ci, cat) in cats.iter().enumerate().take(pts) {
                    let cx = plot_x + (ci as f64 + 0.5) * cat_w;
                    let lw = fonts.measure_text_px(cat, "Liberation Sans", label_px, false, false)
                        as f64;
                    draw_truetype_text_clipped(
                        fb,
                        fonts,
                        cat,
                        "Liberation Sans",
                        label_px,
                        false,
                        false,
                        false,
                        false,
                        (cx - lw * 0.5) as f32,
                        (plot_y + plot_h + (label_px as f64) + 3.0 * dpi_scale) as f32,
                        0xFF59_5959,
                        chart_clip,
                    );
                }
            }
        }
    }
}

/// Parses a single ECMA-376 DrawingML `c:chartSpace` XML document.
pub fn parse_single_ooxml_chart_xml(part_path: &str, xml: &str) -> Option<ParsedOoxmlChart> {
    let mut reader = XmlTokenReader::new(xml).ok()?;
    let mut kind = ChartKind::ColumnClustered;
    let mut title_parts: Vec<String> = Vec::new();
    let mut auto_title_deleted = false;
    let mut hole_size_pct: u16 = 50;
    let mut legend_pos: Option<String> = None;
    let mut show_val_labels = false;
    let mut show_pct_labels = false;
    let mut show_major_gridlines = false;
    let mut has_val_axis = false;
    let mut has_cat_axis = false;
    let mut dark_label_badge = false;
    let mut first_slice_ang_deg: f64 = 0.0;
    let mut chart_space_has_solid_fill = false;
    let mut chart_space_no_fill = false;
    let mut chart_space_no_border = false;
    let mut plot_area_no_fill = false;

    let mut in_chart = false;
    let mut in_plot_area = false;
    let mut in_chart_space_sp_pr = false;
    let mut in_chart_space_ln = false;
    let mut in_plot_area_sp_pr = false;
    let mut in_title = false;
    let mut in_text_run = false;
    let mut in_ser = false;
    let mut in_ser_sp_pr = false;
    let mut in_ser_ln = false;
    let mut in_ser_solid_fill = false;
    let mut in_ser_grad_fill = false;
    let mut in_ser_ln_solid_fill = false;
    let mut cur_ser_ln_argb: Option<u32> = None;
    let mut in_dpt = false;
    let mut cur_dpt_idx: Option<usize> = None;
    let mut in_dpt_sp_pr = false;
    let mut in_dpt_ln = false;
    let mut in_dpt_solid_fill = false;
    let mut in_tx = false;
    let mut in_cat = false;
    let mut in_val = false;
    let mut in_v = false;
    let mut in_f = false;
    let mut in_dlbls = false;
    let mut in_legend = false;

    let mut series: Vec<ParsedOoxmlSeries> = Vec::new();
    let mut cur_ser: Option<ParsedOoxmlSeries> = None;

    loop {
        match reader.next_event().ok()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "chart" if !self_closing => in_chart = true,
                "plotArea" if !self_closing => in_plot_area = true,
                "firstSliceAng" => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        if let Ok(deg) = v.parse::<f64>() {
                            if deg.is_finite() {
                                first_slice_ang_deg = deg;
                            }
                        }
                    }
                }
                "barChart" | "bar3DChart" => kind = ChartKind::ColumnClustered,
                "barDir" => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        if v == "bar" {
                            kind = ChartKind::BarClustered;
                        }
                    }
                }
                "grouping" => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        if v == "stacked" && kind == ChartKind::ColumnClustered {
                            kind = ChartKind::ColumnStacked;
                        } else if v == "percentStacked" && kind == ChartKind::ColumnClustered {
                            kind = ChartKind::ColumnPercentStacked;
                        } else if v == "stacked" && kind == ChartKind::BarClustered {
                            kind = ChartKind::BarStacked;
                        } else if v == "percentStacked" && kind == ChartKind::BarClustered {
                            kind = ChartKind::BarPercentStacked;
                        } else if v == "stacked" && kind == ChartKind::Area {
                            kind = ChartKind::AreaStacked;
                        }
                    }
                }
                "lineChart" | "line3DChart" => kind = ChartKind::LineMarkers,
                "areaChart" | "area3DChart" => kind = ChartKind::Area,
                "pieChart" | "pie3DChart" => kind = ChartKind::Pie,
                "doughnutChart" => kind = ChartKind::Doughnut,
                "scatterChart" => kind = ChartKind::Scatter,
                "bubbleChart" => kind = ChartKind::Bubble,
                "radarChart" => kind = ChartKind::Radar,
                "autoTitleDeleted" => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        auto_title_deleted = v == "1" || v.eq_ignore_ascii_case("true");
                    }
                }
                "holeSize" => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        if let Ok(n) = v.parse::<u16>() {
                            hole_size_pct = n.clamp(10, 90);
                        }
                    }
                }
                "legend" if !self_closing => {
                    in_legend = true;
                    if legend_pos.is_none() {
                        legend_pos = Some("r".to_owned());
                    }
                }
                "legendPos" if in_legend => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        legend_pos = Some(v.to_owned());
                    }
                }
                "dLbls" if !self_closing => in_dlbls = true,
                "pattFill" if in_dlbls => dark_label_badge = true,
                "showVal" if in_dlbls => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        if v == "1" || v.eq_ignore_ascii_case("true") {
                            show_val_labels = true;
                        }
                    }
                }
                "showPercent" if in_dlbls => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        if v == "1" || v.eq_ignore_ascii_case("true") {
                            show_pct_labels = true;
                        }
                    }
                }
                "majorGridlines" => show_major_gridlines = true,
                "valAx" => has_val_axis = true,
                "catAx" => has_cat_axis = true,
                "title" if !self_closing => in_title = true,
                "t" if in_title && !self_closing => in_text_run = true,
                "ser" if !self_closing => {
                    in_ser = true;
                    in_ser_sp_pr = false;
                    in_ser_ln = false;
                    in_ser_solid_fill = false;
                    in_ser_grad_fill = false;
                    in_ser_ln_solid_fill = false;
                    cur_ser_ln_argb = None;
                    in_dpt = false;
                    cur_dpt_idx = None;
                    cur_ser = Some(ParsedOoxmlSeries {
                        name: format!("Series {}", series.len() + 1),
                        categories: Vec::new(),
                        values: Vec::new(),
                        formula_ref: None,
                        tx_formula_ref: None,
                        cat_formula_ref: None,
                        fill_argb: None,
                        point_fill_argbs: BTreeMap::new(),
                    });
                }
                "dPt" if in_ser && !self_closing => {
                    in_dpt = true;
                    cur_dpt_idx = None;
                    in_dpt_sp_pr = false;
                    in_dpt_ln = false;
                    in_dpt_solid_fill = false;
                }
                "idx" if in_dpt => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        if let Ok(idx) = v.parse::<usize>() {
                            cur_dpt_idx = Some(idx);
                        }
                    }
                }
                "spPr" if !in_chart && !self_closing => {
                    in_chart_space_sp_pr = true;
                }
                "spPr"
                    if in_plot_area
                        && !in_ser
                        && !in_title
                        && !in_dlbls
                        && !in_legend
                        && !self_closing =>
                {
                    in_plot_area_sp_pr = true;
                }
                "spPr" if in_dpt && !self_closing => in_dpt_sp_pr = true,
                "spPr" if in_ser && !in_dpt && !in_dlbls && !self_closing => in_ser_sp_pr = true,
                "ln" if in_chart_space_sp_pr && !self_closing => in_chart_space_ln = true,
                "ln" if in_dpt_sp_pr && !self_closing => in_dpt_ln = true,
                "ln" if in_ser_sp_pr && !self_closing => in_ser_ln = true,
                "noFill" if in_chart_space_ln => chart_space_no_border = true,
                "noFill" if in_chart_space_sp_pr && !in_chart_space_ln => {
                    chart_space_no_fill = true;
                }
                "noFill" if in_plot_area_sp_pr => plot_area_no_fill = true,
                "solidFill" if in_chart_space_sp_pr && !in_chart_space_ln => {
                    chart_space_has_solid_fill = true;
                }
                "solidFill" if in_dpt_sp_pr && !in_dpt_ln && !self_closing => {
                    in_dpt_solid_fill = true;
                }
                "solidFill" if in_ser_sp_pr && !in_ser_ln && !self_closing => {
                    in_ser_solid_fill = true;
                }
                "solidFill" if in_ser_sp_pr && in_ser_ln && !self_closing => {
                    in_ser_ln_solid_fill = true;
                }
                "gradFill" if in_ser_sp_pr && !in_ser_ln && !self_closing => {
                    in_ser_grad_fill = true;
                }
                "srgbClr" if in_dpt_solid_fill => {
                    if let (Some(ref mut s), Some(idx)) = (&mut cur_ser, cur_dpt_idx) {
                        if let Some(hex) = get_attr_local(attrs_raw, "val") {
                            if hex.len() == 6 {
                                if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                                    s.point_fill_argbs.entry(idx).or_insert(0xFF00_0000 | rgb);
                                }
                            }
                        }
                    }
                }
                "srgbClr" if in_ser_solid_fill || in_ser_grad_fill => {
                    if let Some(ref mut s) = cur_ser {
                        if s.fill_argb.is_none() {
                            if let Some(hex) = get_attr_local(attrs_raw, "val") {
                                if hex.len() == 6 {
                                    if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                                        s.fill_argb = Some(0xFF00_0000 | rgb);
                                    }
                                }
                            }
                        }
                    }
                }
                "srgbClr" if in_ser_ln_solid_fill => {
                    if cur_ser_ln_argb.is_none() {
                        if let Some(hex) = get_attr_local(attrs_raw, "val") {
                            if hex.len() == 6 {
                                if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                                    cur_ser_ln_argb = Some(0xFF00_0000 | rgb);
                                }
                            }
                        }
                    }
                }
                "tx" if in_ser && !self_closing => in_tx = true,
                "cat" | "xVal" if in_ser && !self_closing => in_cat = true,
                "val" | "yVal" if in_ser && !self_closing => in_val = true,
                "v" if in_ser && !self_closing => in_v = true,
                "f" if in_ser && !self_closing => in_f = true,
                _ => {}
            },
            XmlEvent::Text(txt) => {
                let t = decode_xml_entities(txt.trim());
                if t.is_empty() {
                    continue;
                }
                if in_title && in_text_run {
                    title_parts.push(t);
                } else if let Some(ref mut s) = cur_ser {
                    if in_v && in_tx {
                        s.name = t;
                    } else if in_v && in_cat {
                        s.categories.push(t);
                    } else if in_v && in_val {
                        if let Ok(num) = t.parse::<f64>() {
                            if num.is_finite() {
                                s.values.push(num);
                            }
                        }
                    } else if in_f && in_val && s.formula_ref.is_none() {
                        s.formula_ref = Some(t);
                    } else if in_f && in_tx && s.tx_formula_ref.is_none() {
                        s.tx_formula_ref = Some(t);
                    } else if in_f && in_cat && s.cat_formula_ref.is_none() {
                        s.cat_formula_ref = Some(t);
                    }
                }
            }
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "chart" => in_chart = false,
                "plotArea" => {
                    in_plot_area = false;
                    in_plot_area_sp_pr = false;
                }
                "title" => in_title = false,
                "t" => in_text_run = false,
                "dPt" => {
                    in_dpt = false;
                    cur_dpt_idx = None;
                    in_dpt_sp_pr = false;
                    in_dpt_ln = false;
                    in_dpt_solid_fill = false;
                }
                "spPr" => {
                    in_chart_space_sp_pr = false;
                    in_chart_space_ln = false;
                    in_plot_area_sp_pr = false;
                    in_dpt_sp_pr = false;
                    in_dpt_ln = false;
                    in_dpt_solid_fill = false;
                    in_ser_sp_pr = false;
                    in_ser_ln = false;
                    in_ser_solid_fill = false;
                    in_ser_grad_fill = false;
                    in_ser_ln_solid_fill = false;
                }
                "ln" => {
                    in_chart_space_ln = false;
                    in_dpt_ln = false;
                    in_ser_ln = false;
                    in_ser_ln_solid_fill = false;
                }
                "solidFill" => {
                    in_dpt_solid_fill = false;
                    in_ser_solid_fill = false;
                    in_ser_ln_solid_fill = false;
                }
                "gradFill" => in_ser_grad_fill = false,
                "tx" => in_tx = false,
                "cat" | "xVal" => in_cat = false,
                "val" | "yVal" => in_val = false,
                "v" => in_v = false,
                "f" => in_f = false,
                "dLbls" => in_dlbls = false,
                "legend" => in_legend = false,
                "ser" => {
                    in_ser = false;
                    in_ser_sp_pr = false;
                    in_ser_ln = false;
                    in_ser_solid_fill = false;
                    in_ser_grad_fill = false;
                    in_ser_ln_solid_fill = false;
                    in_dpt = false;
                    cur_dpt_idx = None;
                    if let Some(mut s) = cur_ser.take() {
                        if s.fill_argb.is_none()
                            && matches!(
                                kind,
                                ChartKind::Line
                                    | ChartKind::LineMarkers
                                    | ChartKind::Scatter
                                    | ChartKind::Radar
                            )
                        {
                            s.fill_argb = cur_ser_ln_argb;
                        }
                        series.push(s);
                    }
                    cur_ser_ln_argb = None;
                }
                _ => {}
            },
            _ => {}
        }
    }

    let title = if title_parts.is_empty() {
        None
    } else {
        Some(title_parts.join(" "))
    };
    Some(ParsedOoxmlChart {
        part_path: part_path.to_owned(),
        sheet_index: 0,
        title,
        auto_title_deleted,
        kind,
        series,
        anchor_from: (2, 2),
        anchor_from_off_emu: (0, 0),
        anchor_to: (18, 9),
        anchor_to_off_emu: (0, 0),
        anchor_ext_emu: None,
        hole_size_pct,
        legend_pos,
        show_val_labels,
        show_pct_labels,
        show_major_gridlines,
        has_val_axis,
        has_cat_axis,
        dark_label_badge,
        chart_no_fill: chart_space_no_fill || (!chart_space_has_solid_fill && plot_area_no_fill),
        chart_no_border: chart_space_no_border,
        first_slice_ang_deg,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ooxml_bar_chart_xml_cleanly() {
        let xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
            <c:chart>
                <c:title><c:tx><c:rich><a:p><a:r><a:t>Quarterly Sales</a:t></a:r></a:p></c:rich></c:tx></c:title>
                <c:plotArea>
                    <c:barChart>
                        <c:barDir val="col"/>
                        <c:grouping val="clustered"/>
                        <c:ser>
                            <c:tx><c:strRef><c:strCache><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx>
                            <c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strCache></c:strRef></c:cat>
                            <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:pt idx="0"><c:v>120</c:v></c:pt><c:pt idx="1"><c:v>180</c:v></c:pt></c:numCache></c:numRef></c:val>
                        </c:ser>
                    </c:barChart>
                </c:plotArea>
            </c:chart>
        </c:chartSpace>"#;
        let parsed =
            parse_single_ooxml_chart_xml("xl/charts/chart1.xml", xml).expect("parsed chart");
        assert_eq!(parsed.title.as_deref(), Some("Quarterly Sales"));
        assert_eq!(parsed.kind, ChartKind::ColumnClustered);
        assert_eq!(parsed.series.len(), 1);
        assert_eq!(parsed.series[0].name, "Revenue");
        assert_eq!(parsed.series[0].values, vec![120.0, 180.0]);
    }

    #[test]
    fn parses_one_cell_anchor_and_resolves_live_workbook_series_and_fill_color() {
        let mut wb = WorkbookEngine::new("Dashboard");
        wb.add_sheet("DataSheet");
        wb.set("DataSheet", "A2", "Q1").expect("A2");
        wb.set("DataSheet", "A3", "Q2").expect("A3");
        wb.set("DataSheet", "B1", "Units").expect("B1");
        wb.set("DataSheet", "B2", 42.0).expect("B2");
        wb.set("DataSheet", "B3", 84.0).expect("B3");

        let drawing_xml = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
            <xdr:oneCellAnchor>
                <xdr:from><xdr:col>1</xdr:col><xdr:colOff>9525</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>9525</xdr:rowOff></xdr:from>
                <xdr:ext cx="3657600" cy="2286000"/>
                <xdr:graphicFrame><a:graphic><a:graphicData><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame>
            </xdr:oneCellAnchor>
        </xdr:wsDr>"#;
        let drawing_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/></Relationships>"#;
        let sheet_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#;
        let chart_xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
            <c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
                <c:ser>
                    <c:tx><c:strRef><c:f>'DataSheet'!$B$1</c:f></c:strRef></c:tx>
                    <c:spPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill><a:ln><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></c:spPr>
                    <c:cat><c:strRef><c:f>DataSheet!A2:A3</c:f></c:strRef></c:cat>
                    <c:val><c:numRef><c:f>DataSheet!B2:B3</c:f></c:numRef></c:val>
                </c:ser>
            </c:barChart></c:plotArea></c:chart>
        </c:chartSpace>"#;

        let mut parts = BTreeMap::new();
        parts.insert(
            "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
            sheet_rels.as_bytes().to_vec(),
        );
        parts.insert(
            "xl/drawings/drawing1.xml".to_owned(),
            drawing_xml.as_bytes().to_vec(),
        );
        parts.insert(
            "xl/drawings/_rels/drawing1.xml.rels".to_owned(),
            drawing_rels.as_bytes().to_vec(),
        );
        parts.insert(
            "xl/charts/chart1.xml".to_owned(),
            chart_xml.as_bytes().to_vec(),
        );

        let mut charts = extract_ooxml_charts_from_parts(&parts);
        assert_eq!(charts.len(), 1);
        assert_eq!(charts[0].anchor_ext_emu, Some((3_657_600, 2_286_000)));
        assert_eq!(charts[0].series[0].fill_argb, Some(0xFF33_6699));
        resolve_ooxml_chart_from_workbook(&mut charts[0], &wb, "Dashboard");
        assert_eq!(charts[0].series[0].name, "Units");
        assert_eq!(charts[0].series[0].categories, vec!["Q1", "Q2"]);
        assert_eq!(charts[0].series[0].values, vec![42.0, 84.0]);
    }

    #[test]
    fn parses_pie_dpt_colors_first_slice_ang_no_fill_grad_and_line_stroke() {
        let pie_xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
            <c:chart><c:plotArea><c:pieChart>
                <c:firstSliceAng val="90"/>
                <c:ser>
                    <c:dPt><c:idx val="0"/><c:spPr><a:solidFill><a:srgbClr val="004586"/></a:solidFill><a:ln><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr></c:dPt>
                    <c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="FF420E"/></a:solidFill></c:spPr></c:dPt>
                    <c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>30</c:v></c:pt><c:pt idx="1"><c:v>70</c:v></c:pt></c:numCache></c:numRef></c:val>
                </c:ser>
            </c:pieChart><c:spPr><a:noFill/></c:spPr></c:plotArea></c:chart>
            <c:spPr><a:noFill/><a:ln w="0"><a:noFill/></a:ln></c:spPr>
        </c:chartSpace>"#;
        let pie = parse_single_ooxml_chart_xml("xl/charts/pie.xml", pie_xml).expect("pie");
        assert!(pie.chart_no_fill);
        assert!(pie.chart_no_border);
        assert!((pie.first_slice_ang_deg - 90.0).abs() < 1e-9);
        assert_eq!(pie.series[0].point_fill_argbs.get(&0), Some(&0xFF00_4586));
        assert_eq!(pie.series[0].point_fill_argbs.get(&1), Some(&0xFFFF_420E));

        let grad_bar = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
            <c:chart><c:plotArea><c:barChart><c:ser>
                <c:spPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="8599D3"/></a:gs></a:gsLst></a:gradFill></c:spPr>
                <c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>10</c:v></c:pt></c:numCache></c:numRef></c:val>
            </c:ser></c:barChart></c:plotArea></c:chart>
        </c:chartSpace>"#;
        let bar = parse_single_ooxml_chart_xml("xl/charts/bar.xml", grad_bar).expect("bar");
        assert!(!bar.chart_no_fill);
        assert_eq!(bar.series[0].fill_argb, Some(0xFF85_99D3));

        let line_xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
            <c:chart><c:plotArea><c:lineChart><c:ser>
                <c:spPr><a:ln w="12700"><a:solidFill><a:srgbClr val="11AA22"/></a:solidFill></a:ln></c:spPr>
                <c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val>
            </c:ser></c:lineChart></c:plotArea></c:chart>
        </c:chartSpace>"#;
        let line = parse_single_ooxml_chart_xml("xl/charts/line.xml", line_xml).expect("line");
        assert_eq!(line.series[0].fill_argb, Some(0xFF11_AA22));
    }
}
