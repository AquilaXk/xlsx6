//! Pure-Rust anti-aliased Excel chart & sparkline rasterizer + OOXML `xl/charts/chart*.xml` parser.
//!
//! Renders `ChartSpec` (Column, Bar, Line, Area, Scatter, Pie, Doughnut, Radar, Waterfall,
//! Histogram, BoxWhisker + trendlines, legends, nice axis ticks, data labels) and
//! `EvaluatedSparkline` (Line, Column, WinLoss) directly onto `RgbaFrameBuffer` using
//! `vector_canvas` anti-aliased primitives and `FontRegistry` TrueType text.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId};
use xlsx6_ooxml::{get_attr_local, XmlEvent, XmlTokenReader};

use crate::pixel_rasterizer::{ClipRect, RgbaFrameBuffer};
use crate::sparklines_charts::{
    compute_nice_axis_ticks, fit_series_trendline, ChartKind, ChartSpec, EvaluatedSparkline,
    LegendPlacement, SparklineKind,
};
use crate::ttf_engine::FontRegistry;
use crate::vector_canvas::{
    draw_truetype_text_clipped, fill_circle_aa, fill_polygon_aa, fill_rect_f64_aa, fill_wedge_aa,
    stroke_circle_aa, stroke_dashed_line_aa, stroke_line_aa, stroke_polyline_aa,
};
use crate::WorkbookEngine;

/// Standard Office/OOXML accent palette for multi-series charts.
pub const DEFAULT_CHART_PALETTE: [u32; 8] = [
    0xFF44_72C4, // Accent 1 Blue
    0xFFED_7D31, // Accent 2 Orange
    0xFFA5_A5A5, // Accent 3 Gray
    0xFFFF_C000, // Accent 4 Gold
    0xFF5B_9BD5, // Accent 5 Sky
    0xFF70_AD47, // Accent 6 Green
    0xFF26_4478, // Dark Blue
    0xFF9E_480E, // Dark Orange
];

/// Parsed OOXML chart metadata extracted from `xl/charts/chart*.xml` & `xl/drawings/drawing*.xml`.
#[derive(Debug, Clone)]
pub struct ParsedOoxmlChart {
    pub part_path: String,
    pub title: Option<String>,
    pub kind: ChartKind,
    pub series: Vec<ParsedOoxmlSeries>,
    pub anchor_from: (u32, u16),
    pub anchor_to: (u32, u16),
}

#[derive(Debug, Clone)]
pub struct ParsedOoxmlSeries {
    pub name: String,
    pub categories: Vec<String>,
    pub values: Vec<f64>,
    pub formula_ref: Option<String>,
}

/// Parses embedded OOXML chart parts from raw OPC ZIP part map (`xl/charts/chart*.xml`)
/// and binds `<xdr:from>/<xdr:to>` cell anchors from `xl/drawings/drawing*.xml`.
pub fn extract_ooxml_charts_from_parts(parts: &BTreeMap<String, Vec<u8>>) -> Vec<ParsedOoxmlChart> {
    let anchors = parse_drawing_two_cell_anchors(parts);
    let mut charts = Vec::new();
    let mut idx = 0usize;
    for (path, bytes) in parts {
        if !path.starts_with("xl/charts/chart") || !path.ends_with(".xml") {
            continue;
        }
        if let Ok(xml) = std::str::from_utf8(bytes) {
            if let Some(mut parsed) = parse_single_ooxml_chart_xml(path, xml) {
                if let Some(&(from_rc, to_rc)) = anchors.get(idx) {
                    parsed.anchor_from = from_rc;
                    parsed.anchor_to = to_rc;
                }
                charts.push(parsed);
                idx += 1;
            }
        }
    }
    charts
}

fn parse_drawing_two_cell_anchors(
    parts: &BTreeMap<String, Vec<u8>>,
) -> Vec<((u32, u16), (u32, u16))> {
    let mut out = Vec::new();
    for (path, bytes) in parts {
        if !path.starts_with("xl/drawings/drawing") || !path.ends_with(".xml") {
            continue;
        }
        let Ok(xml) = std::str::from_utf8(bytes) else {
            continue;
        };
        let Ok(mut reader) = XmlTokenReader::new(xml) else {
            continue;
        };
        let mut in_anchor = false;
        let mut in_from = false;
        let mut in_to = false;
        let mut cur_tag = "";
        let mut f_col = 1u16;
        let mut f_row = 1u32;
        let mut t_col = 8u16;
        let mut t_row = 16u32;

        while let Ok(ev) = reader.next_event() {
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement { local_name, .. } => match local_name {
                    "twoCellAnchor" => {
                        in_anchor = true;
                        f_col = 1;
                        f_row = 1;
                        t_col = 8;
                        t_row = 16;
                    }
                    "from" if in_anchor => in_from = true,
                    "to" if in_anchor => in_to = true,
                    "col" | "row" if in_from || in_to => cur_tag = local_name,
                    _ => {}
                },
                XmlEvent::Text(txt) => {
                    let t = txt.trim();
                    if cur_tag == "col" {
                        if let Ok(v) = t.parse::<u16>() {
                            if in_from {
                                f_col = v + 1;
                            } else if in_to {
                                t_col = v + 1;
                            }
                        }
                    } else if cur_tag == "row" {
                        if let Ok(v) = t.parse::<u32>() {
                            if in_from {
                                f_row = v + 1;
                            } else if in_to {
                                t_row = v + 1;
                            }
                        }
                    }
                }
                XmlEvent::EndElement { local_name, .. } => match local_name {
                    "col" | "row" => cur_tag = "",
                    "from" => in_from = false,
                    "to" => in_to = false,
                    "twoCellAnchor" => {
                        in_anchor = false;
                        out.push(((f_row, f_col), (t_row, t_col)));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
    out
}

/// Rasterizes a parsed third-party OOXML chart (`ParsedOoxmlChart`) directly onto `RgbaFrameBuffer`.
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
    fill_rect_f64_aa(fb, x, y, width, height, 0xFFF4_F4F4, chart_clip);
    let bw = (0.8 * dpi_scale).max(1.0);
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

    let title_px = (12.0 * dpi_scale).clamp(8.0, 26.0) as f32;
    let mut top_y = y + 10.0 * dpi_scale;
    if let Some(ref title) = och.title {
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
            (y + 6.0 * dpi_scale + title_px as f64) as f32,
            0xFF33_3333,
            chart_clip,
        );
        top_y = y + 12.0 * dpi_scale + (title_px as f64) * 1.4;
    }

    let plot_h = (y + height - top_y - 12.0 * dpi_scale).max(20.0);
    let plot_w = (width - 24.0 * dpi_scale).max(20.0);
    match och.kind {
        ChartKind::Pie | ChartKind::Doughnut => {
            let cx = x + 12.0 * dpi_scale + plot_w * 0.42;
            let cy = top_y + plot_h * 0.5;
            let outer_r = (plot_w.min(plot_h) * 0.45).max(8.0);
            let inner_r = if och.kind == ChartKind::Doughnut {
                outer_r * 0.52
            } else {
                0.0
            };
            let first = &och.series[0];
            let tot: f64 = first.values.iter().map(|v| v.max(0.0)).sum();
            if tot > 0.0 {
                let mut angle = -PI * 0.5;
                for (i, &val) in first.values.iter().enumerate() {
                    let sweep = (val.max(0.0) / tot) * 2.0 * PI;
                    let col = DEFAULT_CHART_PALETTE[i % DEFAULT_CHART_PALETTE.len()];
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
                    angle += sweep;
                }
            }
        }
        _ => {
            let max_v = och
                .series
                .iter()
                .flat_map(|s| s.values.iter().copied())
                .fold(0.0f64, f64::max)
                .max(1.0);
            let pts = och
                .series
                .iter()
                .map(|s| s.values.len())
                .max()
                .unwrap_or(1)
                .max(1);
            let cat_w = plot_w / (pts as f64);
            let bar_w = (cat_w * 0.65 / (och.series.len().max(1) as f64)).max(2.0);
            for (si, ser) in och.series.iter().enumerate() {
                let col = DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()];
                for (ci, &v) in ser.values.iter().enumerate() {
                    let bh = (v.max(0.0) / max_v) * plot_h;
                    let bx = x + 12.0 * dpi_scale + (ci as f64) * cat_w + (si as f64) * bar_w;
                    fill_rect_f64_aa(
                        fb,
                        bx,
                        top_y + plot_h - bh,
                        bar_w,
                        bh.max(1.0),
                        col,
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
    let mut in_title = false;
    let mut in_text_run = false;
    let mut in_ser = false;
    let mut in_tx = false;
    let mut in_cat = false;
    let mut in_val = false;
    let mut in_v = false;
    let mut in_f = false;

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
                        }
                    }
                }
                "lineChart" | "line3DChart" => kind = ChartKind::LineMarkers,
                "areaChart" | "area3DChart" => kind = ChartKind::Area,
                "pieChart" | "pie3DChart" => kind = ChartKind::Pie,
                "doughnutChart" => kind = ChartKind::Doughnut,
                "scatterChart" => kind = ChartKind::Scatter,
                "radarChart" => kind = ChartKind::Radar,
                "title" if !self_closing => in_title = true,
                "t" if in_title && !self_closing => in_text_run = true,
                "ser" if !self_closing => {
                    in_ser = true;
                    cur_ser = Some(ParsedOoxmlSeries {
                        name: format!("Series {}", series.len() + 1),
                        categories: Vec::new(),
                        values: Vec::new(),
                        formula_ref: None,
                    });
                }
                "tx" if in_ser && !self_closing => in_tx = true,
                "cat" | "xVal" if in_ser && !self_closing => in_cat = true,
                "val" | "yVal" if in_ser && !self_closing => in_val = true,
                "v" if in_ser && !self_closing => in_v = true,
                "f" if in_ser && !self_closing => in_f = true,
                _ => {}
            },
            XmlEvent::Text(txt) => {
                let t = txt.trim();
                if t.is_empty() {
                    continue;
                }
                if in_title && in_text_run {
                    title_parts.push(t.to_owned());
                } else if let Some(ref mut s) = cur_ser {
                    if in_v && in_tx {
                        s.name = t.to_owned();
                    } else if in_v && in_cat {
                        s.categories.push(t.to_owned());
                    } else if in_v && in_val {
                        if let Ok(num) = t.parse::<f64>() {
                            if num.is_finite() {
                                s.values.push(num);
                            }
                        }
                    } else if in_f && in_val && s.formula_ref.is_none() {
                        s.formula_ref = Some(t.to_owned());
                    }
                }
            }
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "title" => in_title = false,
                "t" => in_text_run = false,
                "tx" => in_tx = false,
                "cat" | "xVal" => in_cat = false,
                "val" | "yVal" => in_val = false,
                "v" => in_v = false,
                "f" => in_f = false,
                "ser" => {
                    in_ser = false;
                    if let Some(s) = cur_ser.take() {
                        series.push(s);
                    }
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
        title,
        kind,
        series,
        anchor_from: (2, 2),
        anchor_to: (18, 9),
    })
}

/// Evaluates a `ChartSpec` against `WorkbookEngine` and rasterizes it cleanly with anti-aliased
/// vectors and TrueType typography into `(x, y, width, height)` of `fb`.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_chart_to_fb(
    eng: &WorkbookEngine,
    spec: &ChartSpec,
    fb: &mut RgbaFrameBuffer,
    fonts: &mut FontRegistry,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    dpi_scale: f64,
    clip: ClipRect,
) {
    if width < 40.0 || height < 30.0 {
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

    // White chart card background + subtle gray frame
    fill_rect_f64_aa(fb, x, y, width, height, 0xFFFF_FFFF, chart_clip);
    let border_w = (1.0 * dpi_scale).max(1.0);
    stroke_line_aa(fb, x, y, x + width, y, border_w, 0xFFD9_D9D9, chart_clip);
    stroke_line_aa(
        fb,
        x,
        y + height,
        x + width,
        y + height,
        border_w,
        0xFFD9_D9D9,
        chart_clip,
    );
    stroke_line_aa(fb, x, y, x, y + height, border_w, 0xFFD9_D9D9, chart_clip);
    stroke_line_aa(
        fb,
        x + width,
        y,
        x + width,
        y + height,
        border_w,
        0xFFD9_D9D9,
        chart_clip,
    );

    type ChartSeriesTuple = (String, Vec<f64>, Vec<f64>, u32, bool);
    // Collect numeric values & categories per series from WorkbookEngine
    let mut series_data: Vec<ChartSeriesTuple> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
    for (si, ser) in spec.series.iter().enumerate() {
        let vals = read_numeric_rect(eng, ser.values_range.0, ser.values_range.1);
        let xvals = ser
            .x_values_range
            .map(|(sid, rect)| read_numeric_rect(eng, sid, rect))
            .unwrap_or_else(|| (1..=vals.len()).map(|i| i as f64).collect());
        if categories.is_empty() {
            if let Some((csid, crect)) = ser.categories_range {
                categories = read_label_rect(eng, csid, crect);
            }
        }
        let color = ser
            .color
            .and_then(|c| eng.styles_registry().resolve_color_argb(c))
            .unwrap_or(DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]);
        series_data.push((ser.name.clone(), xvals, vals, color, ser.show_data_labels));
    }

    let max_pts = series_data.iter().map(|s| s.2.len()).max().unwrap_or(0);
    if categories.len() < max_pts {
        for i in categories.len()..max_pts {
            categories.push(format!("{}", i + 1));
        }
    }

    let title_font_px = (12.0 * dpi_scale).clamp(9.0, 28.0) as f32;
    let label_font_px = (9.0 * dpi_scale).clamp(7.0, 20.0) as f32;

    let mut top_pad = 12.0 * dpi_scale;
    if let Some(ref title) = spec.title {
        if !title.is_empty() {
            let tw =
                fonts.measure_text_px(title, "Liberation Sans", title_font_px, true, false) as f64;
            let tx = x + (width - tw) * 0.5;
            let ty = y + 6.0 * dpi_scale + (title_font_px as f64);
            draw_truetype_text_clipped(
                fb,
                fonts,
                title,
                "Liberation Sans",
                title_font_px,
                true,
                false,
                false,
                false,
                tx as f32,
                ty as f32,
                0xFF26_2626,
                chart_clip,
            );
            top_pad = 14.0 * dpi_scale + (title_font_px as f64) * 1.35;
        }
    }

    let legend_h = if spec.legend != LegendPlacement::None && !series_data.is_empty() {
        18.0 * dpi_scale
    } else {
        0.0
    };
    let left_pad = if matches!(spec.kind, ChartKind::Pie | ChartKind::Doughnut) {
        16.0 * dpi_scale
    } else {
        48.0 * dpi_scale
    };
    let right_pad = 16.0 * dpi_scale;
    let bottom_pad = if matches!(spec.kind, ChartKind::Pie | ChartKind::Doughnut) {
        12.0 * dpi_scale + legend_h
    } else {
        26.0 * dpi_scale + legend_h
    };

    let plot_x = x + left_pad;
    let plot_y = y + top_pad;
    let plot_w = (width - left_pad - right_pad).max(20.0);
    let plot_h = (height - top_pad - bottom_pad).max(20.0);

    match spec.kind {
        ChartKind::Pie | ChartKind::Doughnut => {
            let cx = plot_x + plot_w * 0.5;
            let cy = plot_y + plot_h * 0.5;
            let outer_r = (plot_w.min(plot_h) * 0.44).max(8.0);
            let inner_r = if spec.kind == ChartKind::Doughnut {
                outer_r * 0.52
            } else {
                0.0
            };
            if let Some(first) = series_data.first() {
                let total: f64 = first.2.iter().map(|v| v.max(0.0)).sum();
                if total > 0.0 {
                    let mut angle = -PI * 0.5;
                    for (idx, &val) in first.2.iter().enumerate() {
                        let frac = val.max(0.0) / total;
                        let sweep = frac * 2.0 * PI;
                        let col = DEFAULT_CHART_PALETTE[idx % DEFAULT_CHART_PALETTE.len()];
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
                        // Crisp white slice separator
                        stroke_line_aa(
                            fb,
                            cx + inner_r * angle.cos(),
                            cy + inner_r * angle.sin(),
                            cx + outer_r * angle.cos(),
                            cy + outer_r * angle.sin(),
                            (1.0 * dpi_scale).max(1.0),
                            0xFFFF_FFFF,
                            chart_clip,
                        );
                        angle += sweep;
                    }
                }
            }
        }
        ChartKind::Radar => {
            let cx = plot_x + plot_w * 0.5;
            let cy = plot_y + plot_h * 0.5;
            let rad = (plot_w.min(plot_h) * 0.42).max(8.0);
            let max_v = series_data
                .iter()
                .flat_map(|s| s.2.iter().copied())
                .fold(0.0f64, f64::max)
                .max(1.0);
            for ring in 1..=4 {
                let rr = rad * (ring as f64 / 4.0);
                stroke_circle_aa(fb, cx, cy, rr, 0.8 * dpi_scale, 0xFFD9_D9D9, chart_clip);
            }
            if max_pts >= 3 {
                for (_, _, vals, color, _) in &series_data {
                    let mut poly = Vec::with_capacity(vals.len() + 1);
                    for (i, &v) in vals.iter().enumerate() {
                        let a = -PI * 0.5 + 2.0 * PI * (i as f64 / max_pts as f64);
                        let r = rad * (v.max(0.0) / max_v).clamp(0.0, 1.0);
                        poly.push((cx + r * a.cos(), cy + r * a.sin()));
                    }
                    if let Some(&first_pt) = poly.first() {
                        poly.push(first_pt);
                        stroke_polyline_aa(
                            fb,
                            &poly,
                            (1.8 * dpi_scale).max(1.2),
                            *color,
                            chart_clip,
                        );
                    }
                }
            }
        }
        _ => {
            // Cartesian plot (Column / Bar / Line / Area / Scatter / Waterfall / Histogram / BoxWhisker)
            let mut min_y = 0.0f64;
            let mut max_y = 1.0f64;
            let is_stacked = matches!(
                spec.kind,
                ChartKind::ColumnStacked | ChartKind::BarStacked | ChartKind::AreaStacked
            );
            let is_pct = matches!(
                spec.kind,
                ChartKind::ColumnPercentStacked | ChartKind::BarPercentStacked
            );
            if is_pct {
                min_y = 0.0;
                max_y = 100.0;
            } else if is_stacked {
                let mut hi = 0.0f64;
                for i in 0..max_pts {
                    let s: f64 = series_data
                        .iter()
                        .map(|ser| ser.2.get(i).copied().unwrap_or(0.0).max(0.0))
                        .sum();
                    hi = hi.max(s);
                }
                max_y = hi.max(1.0);
            } else {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for s in &series_data {
                    for &v in &s.2 {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                if lo.is_finite() && hi.is_finite() {
                    min_y = lo.min(0.0);
                    max_y = hi.max(0.0);
                    if (max_y - min_y).abs() < 1e-9 {
                        max_y = min_y + 1.0;
                    }
                }
            }

            let ticks = compute_nice_axis_ticks(
                spec.y_axis.min_override.unwrap_or(min_y),
                spec.y_axis.max_override.unwrap_or(max_y),
                &spec.y_axis,
                5,
            );
            let y_span = (ticks.max - ticks.min).max(1e-9);
            let y_to_px = |v: f64| -> f64 { plot_y + plot_h - ((v - ticks.min) / y_span) * plot_h };

            // Horizontal gridlines & Y-axis tick labels
            for &tk in &ticks.ticks {
                let gy = y_to_px(tk);
                if spec.y_axis.show_major_gridlines {
                    stroke_line_aa(
                        fb,
                        plot_x,
                        gy,
                        plot_x + plot_w,
                        gy,
                        (0.75 * dpi_scale).max(0.75),
                        0xFFE5_E7EB,
                        chart_clip,
                    );
                }
                let lbl = format_compact_tick(tk);
                let lw = fonts.measure_text_px(&lbl, "Liberation Sans", label_font_px, false, false)
                    as f64;
                draw_truetype_text_clipped(
                    fb,
                    fonts,
                    &lbl,
                    "Liberation Sans",
                    label_font_px,
                    false,
                    false,
                    false,
                    false,
                    (plot_x - lw - 5.0 * dpi_scale) as f32,
                    (gy + (label_font_px as f64) * 0.35) as f32,
                    0xFF59_5959,
                    chart_clip,
                );
            }

            // Plot axes
            let zero_y = y_to_px(0.0).clamp(plot_y, plot_y + plot_h);
            stroke_line_aa(
                fb,
                plot_x,
                zero_y,
                plot_x + plot_w,
                zero_y,
                (1.0 * dpi_scale).max(1.0),
                0xFFBF_BFBF,
                chart_clip,
            );
            stroke_line_aa(
                fb,
                plot_x,
                plot_y,
                plot_x,
                plot_y + plot_h,
                (1.0 * dpi_scale).max(1.0),
                0xFFBF_BFBF,
                chart_clip,
            );

            let n_ser = series_data.len().max(1);
            match spec.kind {
                ChartKind::ColumnClustered
                | ChartKind::ColumnStacked
                | ChartKind::ColumnPercentStacked
                | ChartKind::Waterfall
                | ChartKind::Histogram
                | ChartKind::BoxWhisker => {
                    if max_pts > 0 {
                        let cat_w = plot_w / (max_pts as f64);
                        let mut stacked_acc = vec![0.0f64; max_pts];
                        for (si, (_, _, vals, color, show_lbl)) in series_data.iter().enumerate() {
                            for (ci, &v) in vals.iter().enumerate() {
                                let (bx, bw, y_top, y_bot) = if is_stacked || is_pct {
                                    let denom = if is_pct {
                                        let tot: f64 = series_data
                                            .iter()
                                            .map(|s| s.2.get(ci).copied().unwrap_or(0.0).max(0.0))
                                            .sum();
                                        if tot > 0.0 {
                                            100.0 / tot
                                        } else {
                                            0.0
                                        }
                                    } else {
                                        1.0
                                    };
                                    let val_s = v.max(0.0) * denom;
                                    let base = stacked_acc[ci];
                                    stacked_acc[ci] += val_s;
                                    let bar_w = cat_w * 0.62;
                                    let left = plot_x + (ci as f64) * cat_w + (cat_w - bar_w) * 0.5;
                                    (left, bar_w, y_to_px(base + val_s), y_to_px(base))
                                } else {
                                    let group_w = cat_w * 0.72;
                                    let bar_w = (group_w / (n_ser as f64)).max(2.0);
                                    let left = plot_x
                                        + (ci as f64) * cat_w
                                        + (cat_w - group_w) * 0.5
                                        + (si as f64) * bar_w;
                                    let py = y_to_px(v);
                                    (left, (bar_w - 1.0).max(1.5), py.min(zero_y), py.max(zero_y))
                                };
                                fill_rect_f64_aa(
                                    fb,
                                    bx,
                                    y_top,
                                    bw,
                                    (y_bot - y_top).max(1.0),
                                    *color,
                                    chart_clip,
                                );
                                if *show_lbl {
                                    let dl = format_compact_tick(v);
                                    let dw = fonts.measure_text_px(
                                        &dl,
                                        "Liberation Sans",
                                        label_font_px * 0.9,
                                        false,
                                        false,
                                    ) as f64;
                                    draw_truetype_text_clipped(
                                        fb,
                                        fonts,
                                        &dl,
                                        "Liberation Sans",
                                        label_font_px * 0.9,
                                        false,
                                        false,
                                        false,
                                        false,
                                        (bx + (bw - dw) * 0.5) as f32,
                                        (y_top - 3.0 * dpi_scale) as f32,
                                        0xFF40_4040,
                                        chart_clip,
                                    );
                                }
                            }
                        }
                    }
                }
                ChartKind::BarClustered | ChartKind::BarStacked | ChartKind::BarPercentStacked => {
                    if max_pts > 0 {
                        let row_h = plot_h / (max_pts as f64);
                        for (si, (_, _, vals, color, _)) in series_data.iter().enumerate() {
                            for (ci, &v) in vals.iter().enumerate() {
                                let bar_h = ((row_h * 0.7) / (n_ser as f64)).max(2.0);
                                let by = plot_y
                                    + (ci as f64) * row_h
                                    + row_h * 0.15
                                    + (si as f64) * bar_h;
                                let bw = ((v - ticks.min) / y_span).clamp(0.0, 1.0) * plot_w;
                                fill_rect_f64_aa(
                                    fb,
                                    plot_x,
                                    by,
                                    bw,
                                    (bar_h - 1.0).max(1.5),
                                    *color,
                                    chart_clip,
                                );
                            }
                        }
                    }
                }
                ChartKind::Line
                | ChartKind::LineMarkers
                | ChartKind::Area
                | ChartKind::AreaStacked => {
                    if max_pts > 0 {
                        let step_x = if max_pts > 1 {
                            plot_w / ((max_pts - 1) as f64)
                        } else {
                            plot_w
                        };
                        for (_, _, vals, color, _) in &series_data {
                            let mut pts = Vec::with_capacity(vals.len());
                            for (i, &v) in vals.iter().enumerate() {
                                let px = if max_pts == 1 {
                                    plot_x + plot_w * 0.5
                                } else {
                                    plot_x + (i as f64) * step_x
                                };
                                pts.push((px, y_to_px(v)));
                            }
                            if matches!(spec.kind, ChartKind::Area | ChartKind::AreaStacked)
                                && pts.len() >= 2
                            {
                                let mut poly = pts.clone();
                                if let (Some(last), Some(first)) = (pts.last(), pts.first()) {
                                    poly.push((last.0, zero_y));
                                    poly.push((first.0, zero_y));
                                    let translucent = (*color & 0x00FF_FFFF) | 0x6600_0000;
                                    fill_polygon_aa(fb, &poly, translucent, chart_clip);
                                }
                            }
                            stroke_polyline_aa(
                                fb,
                                &pts,
                                (2.0 * dpi_scale).max(1.5),
                                *color,
                                chart_clip,
                            );
                            if spec.kind == ChartKind::LineMarkers {
                                for &(px, py) in &pts {
                                    fill_circle_aa(fb, px, py, 3.0 * dpi_scale, *color, chart_clip);
                                }
                            }
                        }
                    }
                }
                ChartKind::Scatter => {
                    let mut x_min = f64::INFINITY;
                    let mut x_max = f64::NEG_INFINITY;
                    for s in &series_data {
                        for &xv in &s.1 {
                            x_min = x_min.min(xv);
                            x_max = x_max.max(xv);
                        }
                    }
                    if !x_min.is_finite() || (x_max - x_min).abs() < 1e-9 {
                        x_min = 0.0;
                        x_max = 10.0;
                    }
                    let x_span = x_max - x_min;
                    for (si, (_, xvals, yvals, color, _)) in series_data.iter().enumerate() {
                        let pairs: Vec<(f64, f64)> =
                            xvals.iter().copied().zip(yvals.iter().copied()).collect();
                        for &(xv, yv) in &pairs {
                            let px = plot_x + ((xv - x_min) / x_span) * plot_w;
                            let py = y_to_px(yv);
                            fill_circle_aa(fb, px, py, 3.2 * dpi_scale, *color, chart_clip);
                        }
                        if let Some(ref tl) = spec.series[si].trendline {
                            if let Some(fitted) = fit_series_trendline(&pairs, tl) {
                                let curve_px: Vec<(f64, f64)> = fitted
                                    .sampled_curve
                                    .iter()
                                    .map(|&(xv, yv)| {
                                        (plot_x + ((xv - x_min) / x_span) * plot_w, y_to_px(yv))
                                    })
                                    .collect();
                                for seg in curve_px.windows(2) {
                                    stroke_dashed_line_aa(
                                        fb,
                                        seg[0].0,
                                        seg[0].1,
                                        seg[1].0,
                                        seg[1].1,
                                        (1.4 * dpi_scale).max(1.0),
                                        4.0 * dpi_scale,
                                        3.0 * dpi_scale,
                                        tl.stroke_argb,
                                        chart_clip,
                                    );
                                }
                            }
                        }
                    }
                }
                _ => {}
            }

            // X-axis category labels
            if max_pts > 0
                && !matches!(
                    spec.kind,
                    ChartKind::BarClustered | ChartKind::BarStacked | ChartKind::BarPercentStacked
                )
            {
                let stride = (max_pts / 8).max(1);
                let cat_w = plot_w / (max_pts as f64);
                for (i, cat) in categories.iter().enumerate().take(max_pts) {
                    if i % stride != 0 {
                        continue;
                    }
                    let cx = plot_x + (i as f64 + 0.5) * cat_w;
                    let lw =
                        fonts.measure_text_px(cat, "Liberation Sans", label_font_px, false, false)
                            as f64;
                    draw_truetype_text_clipped(
                        fb,
                        fonts,
                        cat,
                        "Liberation Sans",
                        label_font_px,
                        false,
                        false,
                        false,
                        false,
                        (cx - lw * 0.5) as f32,
                        (plot_y + plot_h + (label_font_px as f64) + 3.0 * dpi_scale) as f32,
                        0xFF59_5959,
                        chart_clip,
                    );
                }
            }
        }
    }

    // Bottom legend strip
    if spec.legend != LegendPlacement::None && !series_data.is_empty() {
        let ly = y + height - 6.0 * dpi_scale;
        let mut lx = plot_x;
        let sw = 8.0 * dpi_scale;
        for (name, _, _, color, _) in &series_data {
            fill_rect_f64_aa(fb, lx, ly - sw, sw, sw, *color, chart_clip);
            lx += sw + 4.0 * dpi_scale;
            let end_x = draw_truetype_text_clipped(
                fb,
                fonts,
                name,
                "Liberation Sans",
                label_font_px,
                false,
                false,
                false,
                false,
                lx as f32,
                ly as f32,
                0xFF40_4040,
                chart_clip,
            );
            lx = (end_x as f64) + 12.0 * dpi_scale;
            if lx > x + width - 20.0 {
                break;
            }
        }
    }
}

/// Rasterizes an `EvaluatedSparkline` cleanly inside a cell bounding box `(x, y, w, h)`.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_sparkline_to_fb(
    sp: &EvaluatedSparkline,
    fb: &mut RgbaFrameBuffer,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    dpi_scale: f64,
    clip: ClipRect,
) {
    if sp.points.is_empty() || w < 6.0 || h < 4.0 {
        return;
    }
    let pad = 2.0 * dpi_scale;
    let ix = x + pad;
    let iy = y + pad;
    let iw = (w - 2.0 * pad).max(2.0);
    let ih = (h - 2.0 * pad).max(2.0);
    let span = (sp.y_max - sp.y_min).max(1e-9);
    let zero_y = iy + sp.zero_y_norm.clamp(0.0, 1.0) * ih;

    match sp.kind {
        SparklineKind::Line => {
            let mut pts = Vec::with_capacity(sp.points.len());
            let mut color = 0xFF37_6092;
            for pt in &sp.points {
                if let Some(v) = pt.value {
                    let px = ix + pt.x_norm * iw;
                    let py = iy + (1.0 - ((v - sp.y_min) / span).clamp(0.0, 1.0)) * ih;
                    pts.push((px, py));
                    color = pt.color_argb;
                }
            }
            stroke_polyline_aa(fb, &pts, (1.2 * dpi_scale).max(1.0), color, clip);
            for pt in &sp.points {
                if pt.is_high || pt.is_low || pt.is_first || pt.is_last {
                    if let Some(v) = pt.value {
                        let px = ix + pt.x_norm * iw;
                        let py = iy + (1.0 - ((v - sp.y_min) / span).clamp(0.0, 1.0)) * ih;
                        fill_circle_aa(fb, px, py, (2.0 * dpi_scale).max(1.5), pt.color_argb, clip);
                    }
                }
            }
        }
        SparklineKind::Column => {
            let bw = (iw / (sp.points.len() as f64) * 0.72).max(1.5);
            for (i, pt) in sp.points.iter().enumerate() {
                if let Some(v) = pt.value {
                    let bx = ix + (i as f64) * (iw / sp.points.len() as f64);
                    let py = iy + (1.0 - ((v - sp.y_min) / span).clamp(0.0, 1.0)) * ih;
                    let top = py.min(zero_y);
                    let bh = (py - zero_y).abs().max(1.0);
                    fill_rect_f64_aa(fb, bx, top, bw, bh, pt.color_argb, clip);
                }
            }
        }
        SparklineKind::WinLoss => {
            let bw = (iw / (sp.points.len() as f64) * 0.72).max(1.5);
            let mid_y = iy + ih * 0.5;
            for (i, pt) in sp.points.iter().enumerate() {
                if let Some(v) = pt.value {
                    let bx = ix + (i as f64) * (iw / sp.points.len() as f64);
                    if v > 0.0 {
                        fill_rect_f64_aa(fb, bx, iy, bw, ih * 0.45, pt.color_argb, clip);
                    } else if v < 0.0 {
                        fill_rect_f64_aa(
                            fb,
                            bx,
                            mid_y + ih * 0.05,
                            bw,
                            ih * 0.45,
                            pt.color_argb,
                            clip,
                        );
                    }
                }
            }
        }
    }
}

fn read_numeric_rect(eng: &WorkbookEngine, sid: SheetId, rect: CellRect) -> Vec<f64> {
    let mut vals = Vec::new();
    for r in rect.min_row..=rect.max_row {
        for c in rect.min_col..=rect.max_col {
            if let Ok(CellValue::Number(n)) = eng.get(sid, CellAddr { row: r, col: c }) {
                if n.is_finite() {
                    vals.push(n);
                }
            }
        }
    }
    vals
}

fn read_label_rect(eng: &WorkbookEngine, sid: SheetId, rect: CellRect) -> Vec<String> {
    let mut labels = Vec::new();
    for r in rect.min_row..=rect.max_row {
        for c in rect.min_col..=rect.max_col {
            if let Ok(v) = eng.get(sid, CellAddr { row: r, col: c }) {
                let s = match v {
                    CellValue::Text(t) => t,
                    CellValue::Number(n) => format_compact_tick(n),
                    CellValue::Bool(b) => if b { "TRUE" } else { "FALSE" }.to_owned(),
                    _ => String::new(),
                };
                labels.push(s);
            }
        }
    }
    labels
}

fn format_compact_tick(v: f64) -> String {
    if v.abs() >= 1_000_000.0 {
        format!("{:.1}M", v / 1_000_000.0)
    } else if v.abs() >= 10_000.0 {
        format!("{:.0}k", v / 1_000.0)
    } else if (v - v.round()).abs() < 1e-6 {
        format!("{:.0}", v.round())
    } else {
        format!("{:.2}", v)
    }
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
}
