use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use xlsx6_grid::{
    argb_to_rgb_hex, col_to_letters, format_cell_value_with_width, resolve_table_cell_style,
    BorderEdge, BorderKind, CellAddr, CellRect, CellValue, FillSpec, HAlign, IconSetKind,
    ResolvedCfIcon, ResolvedDataBar, SheetId, Style, TableStyleFlags, VAlign,
};

use xlsx6_edit::borders::CellSide;
use xlsx6_edit::geometry::{col_width_chars_to_px, row_height_pt_to_px};
use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Configuration for headless SVG/DOM worksheet scene generation.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct HeadlessRenderConfig {
    pub dpi_scale: f64,
    pub show_headers: bool,
    pub show_gridlines_override: Option<bool>,
    pub show_formulas: bool,
    pub show_notes_indicators: bool,
    pub header_width_px: f64,
    pub header_height_px: f64,
    pub default_table_style: &'static str,
}

impl HeadlessRenderConfig {
    /// Returns default headless rendering configuration (`1.0` DPI scale, headers visible).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the viewport DPI scale factor.
    pub fn with_dpi_scale(mut self, dpi_scale: f64) -> Self {
        self.dpi_scale = dpi_scale;
        self
    }

    /// Controls whether row and column headers are drawn.
    pub fn with_show_headers(mut self, show_headers: bool) -> Self {
        self.show_headers = show_headers;
        self
    }

    /// Overrides worksheet gridline visibility.
    pub fn with_show_gridlines_override(mut self, override_gridlines: Option<bool>) -> Self {
        self.show_gridlines_override = override_gridlines;
        self
    }

    /// Controls whether raw formulas are shown instead of evaluated values.
    pub fn with_show_formulas(mut self, show_formulas: bool) -> Self {
        self.show_formulas = show_formulas;
        self
    }

    /// Controls whether note corner indicators are rendered.
    pub fn with_show_notes_indicators(mut self, show_notes: bool) -> Self {
        self.show_notes_indicators = show_notes;
        self
    }

    /// Sets the header column width and header row height in base pixels.
    pub fn with_header_dimensions(mut self, width_px: f64, height_px: f64) -> Self {
        self.header_width_px = width_px;
        self.header_height_px = height_px;
        self
    }

    /// Sets the fallback built-in table style name.
    pub fn with_default_table_style(mut self, style_name: &'static str) -> Self {
        self.default_table_style = style_name;
        self
    }
}

impl Default for HeadlessRenderConfig {
    fn default() -> Self {
        Self {
            dpi_scale: 1.0,
            show_headers: true,
            show_gridlines_override: None,
            show_formulas: false,
            show_notes_indicators: true,
            header_width_px: 44.0,
            header_height_px: 22.0,
            default_table_style: "TableStyleMedium2",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderedBorderLine {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width_px: f64,
    pub color_argb: u32,
    pub dash_pattern: Option<&'static str>,
    pub is_double: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderedCellBox {
    pub addr: CellAddr,
    pub merge_span: (u32, u16),
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text_clip_x: f64,
    pub text_clip_width: f64,
    pub bg_argb: Option<u32>,
    pub fg_argb: u32,
    pub font_family: String,
    pub font_size_px: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub wrap_text: bool,
    pub indent_px: f64,
    pub display_text: String,
    pub data_bar: Option<ResolvedDataBar>,
    pub icon: Option<ResolvedCfIcon>,
    pub has_note_indicator: bool,
    pub has_hyperlink: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderedHeaderCell {
    pub label: String,
    pub is_column_header: bool,
    pub index: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderedSheetScene {
    pub sheet_name: String,
    pub rect: CellRect,
    pub total_width_px: f64,
    pub total_height_px: f64,
    pub gridlines: Vec<(f64, f64, f64, f64)>,
    pub headers: Vec<RenderedHeaderCell>,
    pub cells: Vec<RenderedCellBox>,
    pub borders: Vec<RenderedBorderLine>,
}

fn escape_svg_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn estimate_text_pixel_width(text: &str, font_size_px: f64, bold: bool) -> f64 {
    let weight_mult = if bold { 1.08 } else { 1.0 };
    let mut units = 0.0;
    for ch in text.chars() {
        let u = if ch.is_ascii() {
            if matches!(ch, 'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';') {
                0.32
            } else if matches!(ch, 'm' | 'w' | 'M' | 'W' | '@' | '%') {
                0.86
            } else {
                0.56
            }
        } else {
            1.05
        };
        units += u;
    }
    units * font_size_px * weight_mult
}

fn border_edge_visual_props(
    edge: &BorderEdge,
    theme: &xlsx6_grid::ThemePalette,
    scale: f64,
) -> Option<(f64, u32, Option<&'static str>, bool)> {
    let kind = edge.kind?;
    if kind == BorderKind::None {
        return None;
    }
    let color = edge.color.resolve_argb(theme).unwrap_or(0xFF00_0000);
    let (w, dash, is_dbl) = match kind {
        BorderKind::None => return None,
        BorderKind::Thin => (1.0 * scale, None, false),
        BorderKind::Medium => (2.0 * scale, None, false),
        BorderKind::Thick => (3.0 * scale, None, false),
        BorderKind::Double => (3.0 * scale, None, true),
        BorderKind::Dashed => (1.0 * scale, Some("5,3"), false),
        BorderKind::Dotted => (1.0 * scale, Some("2,2"), false),
    };
    Some((w, color, dash, is_dbl))
}

fn effective_horizontal_alignment(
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
        other => other,
    }
}

pub fn render_scene_to_svg(scene: &RenderedSheetScene) -> String {
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.2}\" height=\"{:.2}\" viewBox=\"0 0 {:.2} {:.2}\">\n",
        scene.total_width_px, scene.total_height_px, scene.total_width_px, scene.total_height_px
    );

    let _ = writeln!(
        svg,
        "  <rect x=\"0\" y=\"0\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#FFFFFF\"/>",
        scene.total_width_px, scene.total_height_px
    );

    svg.push_str("  <defs>\n");
    for (idx, cell) in scene.cells.iter().enumerate() {
        if !cell.display_text.is_empty() || cell.data_bar.is_some() || cell.icon.is_some() {
            let _ = writeln!(svg,
                "    <clipPath id=\"clip_{}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/></clipPath>",
                idx, cell.text_clip_x, cell.y, cell.text_clip_width, cell.height
            );
        }
    }
    svg.push_str("  </defs>\n");

    for cell in &scene.cells {
        if let Some(bg) = cell.bg_argb {
            let _ =
                writeln!(svg,
                "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                cell.x,
                cell.y,
                cell.width,
                cell.height,
                argb_to_rgb_hex(bg)
            );
        }
    }

    for &(x1, y1, x2, y2) in &scene.gridlines {
        let _ = writeln!(svg,
            "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#D9D9D9\" stroke-width=\"0.75\"/>",
            x1, y1, x2, y2
        );
    }

    for hdr in &scene.headers {
        let _ = writeln!(svg,
            "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#F2F2F2\" stroke=\"#BFBFBF\" stroke-width=\"0.75\"/>",
            hdr.x, hdr.y, hdr.width, hdr.height
        );
        if !hdr.label.is_empty() {
            let _ = writeln!(svg,
                "  <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"11\" fill=\"#404040\" text-anchor=\"middle\">{}</text>",
                hdr.x + hdr.width * 0.5,
                hdr.y + hdr.height * 0.5 + 3.8,
                escape_svg_xml(&hdr.label)
            );
        }
    }

    for (idx, cell) in scene.cells.iter().enumerate() {
        if let Some(ref db) = cell.data_bar {
            let pad = 2.0;
            let inner_w = (cell.width - 2.0 * pad).max(0.0);
            let inner_h = (cell.height - 2.0 * pad).max(0.0);
            let ax_r = db.axis_ratio.clamp(0.0, 1.0);
            let len_r = db.bar_length_ratio.clamp(0.0, 1.0);
            let (s_frac, e_frac) = if db.is_negative {
                ((ax_r - len_r).max(0.0), ax_r)
            } else {
                (ax_r, (ax_r + len_r).min(1.0))
            };
            let x0 = cell.x + pad + s_frac * inner_w;
            let x1 = cell.x + pad + e_frac * inner_w;
            let bw = (x1 - x0).abs();
            if bw > 0.5 && inner_h > 0.5 {
                let border_attr = match db.border_argb {
                    Some(ba) => {
                        format!(" stroke=\"#{}\" stroke-width=\"0.8\"", argb_to_rgb_hex(ba))
                    }
                    None => String::new(),
                };
                let _ = writeln!(svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\" fill-opacity=\"0.72\"{}/>",
                    x0.min(x1),
                    cell.y + pad,
                    bw,
                    inner_h,
                    argb_to_rgb_hex(db.fill_argb),
                    border_attr
                );
            }
            if let Some(ax_col) = db.axis_argb {
                let ax_frac = db.axis_ratio;
                let ax = cell.x + pad + ax_frac.clamp(0.0, 1.0) * inner_w;
                let _ = writeln!(svg,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"0.8\" stroke-dasharray=\"2,2\"/>",
                    ax,
                    cell.y + 1.0,
                    ax,
                    cell.y + cell.height - 1.0,
                    argb_to_rgb_hex(ax_col)
                );
            }
        }

        let mut icon_offset_px = 0.0;
        if let Some(ref ic) = cell.icon {
            let r = (cell.height * 0.24).clamp(3.0, 6.5);
            let cx = cell.x + 4.0 + r;
            let cy = cell.y + cell.height * 0.5;
            let icon_col = if ic.accent_argb != 0 {
                ic.accent_argb
            } else {
                choose_cf_icon_color(ic.icon_set, ic.bucket_index)
            };
            let _ = writeln!(
                svg,
                "  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"#{}\"/>",
                cx,
                cy,
                r,
                argb_to_rgb_hex(icon_col)
            );
            icon_offset_px = 2.0 * r + 5.0;
            if !ic.show_value {
                continue;
            }
        }

        if cell.has_note_indicator {
            let tri = 5.5;
            let rx = cell.x + cell.width;
            let ty = cell.y;
            let _ = writeln!(
                svg,
                "  <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#CC0000\"/>",
                rx - tri,
                ty,
                rx,
                ty,
                rx,
                ty + tri
            );
        }

        if !cell.display_text.is_empty() {
            let pad_h = 4.0 + cell.indent_px;
            let (tx, anchor) = match cell.h_align {
                HAlign::Center => (cell.x + (cell.width + icon_offset_px) * 0.5, "middle"),
                HAlign::Right => (cell.x + cell.width - 4.0, "end"),
                _ => (cell.x + pad_h + icon_offset_px, "start"),
            };

            let ty = match cell.v_align {
                VAlign::Top => cell.y + cell.font_size_px + 2.0,
                VAlign::Center => cell.y + cell.height * 0.5 + cell.font_size_px * 0.35,
                VAlign::Bottom => cell.y + cell.height - 4.0,
            };

            let mut attrs = String::new();
            if cell.bold {
                attrs.push_str(" font-weight=\"bold\"");
            }
            if cell.italic {
                attrs.push_str(" font-style=\"italic\"");
            }
            if (cell.underline || cell.has_hyperlink) && cell.strike {
                attrs.push_str(" text-decoration=\"underline line-through\"");
            } else if cell.underline || cell.has_hyperlink {
                attrs.push_str(" text-decoration=\"underline\"");
            } else if cell.strike {
                attrs.push_str(" text-decoration=\"line-through\"");
            }

            let fg_hex = if cell.has_hyperlink && cell.fg_argb == 0xFF00_0000 {
                "0563C1".to_owned()
            } else {
                argb_to_rgb_hex(cell.fg_argb)
            };

            let _ = writeln!(svg,
                "  <text clip-path=\"url(#clip_{})\" x=\"{:.2}\" y=\"{:.2}\" font-family=\"{},sans-serif\" font-size=\"{:.2}\" fill=\"#{}\" text-anchor=\"{}\"{}>{}</text>",
                idx,
                tx,
                ty,
                escape_svg_xml(&cell.font_family),
                cell.font_size_px,
                fg_hex,
                anchor,
                attrs,
                escape_svg_xml(&cell.display_text)
            );
        }
    }

    for bl in &scene.borders {
        let hex = argb_to_rgb_hex(bl.color_argb);
        let dash = match bl.dash_pattern {
            Some(d) => format!(" stroke-dasharray=\"{}\"", d),
            None => String::new(),
        };
        if bl.is_double {
            let is_horiz = (bl.y2 - bl.y1).abs() < 1e-6;
            let off = 1.1;
            if is_horiz {
                let _ = writeln!(svg,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"0.9\"/>",
                    bl.x1, bl.y1 - off, bl.x2, bl.y2 - off, hex
                );
                let _ = writeln!(svg,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"0.9\"/>",
                    bl.x1, bl.y1 + off, bl.x2, bl.y2 + off, hex
                );
            } else {
                let _ = writeln!(svg,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"0.9\"/>",
                    bl.x1 - off, bl.y1, bl.x2 - off, bl.y2, hex
                );
                let _ = writeln!(svg,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"0.9\"/>",
                    bl.x1 + off, bl.y1, bl.x2 + off, bl.y2, hex
                );
            }
        } else {
            let _ = writeln!(svg,
                "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"{:.2}\"{}/>",
                bl.x1, bl.y1, bl.x2, bl.y2, hex, bl.width_px, dash
            );
        }
    }

    svg.push_str("</svg>");
    svg
}

fn choose_cf_icon_color(set: IconSetKind, idx: u8) -> u32 {
    let arity = xlsx6_grid::icon_set_arity(set);
    if arity <= 3 {
        match idx {
            0 => 0xFFD9_534F,
            1 => 0xFFF0_AD4E,
            _ => 0xFF5C_B85C,
        }
    } else if idx == 0 {
        0xFFD9_534F
    } else if idx + 1 >= arity {
        0xFF5C_B85C
    } else {
        0xFFF0_AD4E
    }
}

pub fn compute_horizontal_text_overflow_span(
    eng: &WorkbookEngine,
    sheet: impl IntoSheetSelector,
    addr: CellAddr,
    max_col_bound: u16,
) -> Result<(u16, u16), EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let _s_idx = sid.0 as usize;
    let sh = eng
        .sheet_ref(sid)
        .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?;

    if sh.merges.iter().any(|m| m.contains(addr)) {
        return Ok((addr.col, addr.col));
    }
    let val = sh.get_value(addr);
    if !matches!(val, CellValue::Text(_)) {
        return Ok((addr.col, addr.col));
    }
    let st = eng.resolve_cascaded_cell_style(sid, addr)?;
    if st.wrap_text {
        return Ok((addr.col, addr.col));
    }
    let fmt = format_cell_value_with_width(
        &val,
        st.num_fmt.as_deref(),
        eng.locale(),
        eng.date_system(),
        None,
    );
    if fmt.text.is_empty() {
        return Ok((addr.col, addr.col));
    }

    let font_px = (st.font.size_half_pt as f64) * 0.5 * (96.0 / 72.0);
    let needed_px = estimate_text_pixel_width(&fmt.text, font_px, st.font.bold) + 10.0;

    let col_px = |c: u16| -> f64 {
        for cw in &sh.col_widths {
            if c >= cw.min_col && c <= cw.max_col {
                return if cw.hidden || cw.width <= 0.0 {
                    0.0
                } else {
                    col_width_chars_to_px(cw.width, 7.0, 1.0)
                };
            }
        }
        col_width_chars_to_px(8.43, 7.0, 1.0)
    };

    let mut avail = col_px(addr.col);
    if avail >= needed_px {
        return Ok((addr.col, addr.col));
    }

    let is_empty_neighbor = |c: u16| -> bool {
        let n_addr = CellAddr {
            row: addr.row,
            col: c,
        };
        sh.get_value(n_addr).is_blank()
            && sh
                .get(n_addr)
                .and_then(|sc| sc.raw_formula.as_ref())
                .is_none()
            && !sh.merges.iter().any(|m| m.contains(n_addr))
    };

    let mut left_c = addr.col;
    let mut right_c = addr.col;

    match effective_horizontal_alignment(st.h_align, &val, false, false) {
        HAlign::Right => {
            while avail < needed_px && left_c > 1 && is_empty_neighbor(left_c - 1) {
                left_c -= 1;
                avail += col_px(left_c);
            }
        }
        HAlign::Center => {
            let half_deficit = 0.5 * (needed_px - avail);
            let mut l_acc = 0.0;
            while l_acc < half_deficit && left_c > 1 && is_empty_neighbor(left_c - 1) {
                left_c -= 1;
                l_acc += col_px(left_c);
            }
            let mut r_acc = 0.0;
            while r_acc < half_deficit && right_c < max_col_bound && is_empty_neighbor(right_c + 1)
            {
                right_c += 1;
                r_acc += col_px(right_c);
            }
        }
        _ => {
            while avail < needed_px && right_c < max_col_bound && is_empty_neighbor(right_c + 1) {
                right_c += 1;
                avail += col_px(right_c);
            }
        }
    }

    Ok((left_c, right_c))
}

pub fn render_sheet_scene(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    rect: CellRect,
    config: HeadlessRenderConfig,
) -> Result<RenderedSheetScene, EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let _s_idx = sid.0 as usize;
    let scale = config.dpi_scale.max(0.25);

    let origin_x = if config.show_headers {
        config.header_width_px * scale
    } else {
        0.0
    };
    let origin_y = if config.show_headers {
        config.header_height_px * scale
    } else {
        0.0
    };

    let mut col_geom: Vec<(u16, f64, f64)> = Vec::new();
    let mut cur_x = origin_x;
    for c in rect.min_col..=rect.max_col {
        let mut w_px = col_width_chars_to_px(8.43, 7.0, 1.0) * scale;
        for cw in &eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .col_widths
        {
            if c >= cw.min_col && c <= cw.max_col {
                w_px = if cw.hidden || cw.width <= 0.0 {
                    0.0
                } else {
                    col_width_chars_to_px(cw.width, 7.0, 1.0) * scale
                };
                break;
            }
        }
        col_geom.push((c, cur_x, w_px));
        cur_x += w_px;
    }
    let total_w = cur_x;

    let mut row_geom: Vec<(u32, f64, f64)> = Vec::new();
    let mut cur_y = origin_y;
    for r in rect.min_row..=rect.max_row {
        let h_px = if eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .is_row_hidden(r)
        {
            0.0
        } else {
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
            row_height_pt_to_px(h_pt, 96.0, 1.0) * scale
        };
        row_geom.push((r, cur_y, h_px));
        cur_y += h_px;
    }
    let total_h = cur_y;

    let col_map: HashMap<u16, (f64, f64)> = col_geom.iter().map(|&(c, x, w)| (c, (x, w))).collect();
    let row_map: HashMap<u32, (f64, f64)> = row_geom.iter().map(|&(r, y, h)| (r, (y, h))).collect();

    let mut headers = Vec::new();
    if config.show_headers {
        headers.push(RenderedHeaderCell {
            label: String::new(),
            is_column_header: true,
            index: 0,
            x: 0.0,
            y: 0.0,
            width: origin_x,
            height: origin_y,
        });
        for &(c, x, w) in &col_geom {
            if w > 0.0 {
                headers.push(RenderedHeaderCell {
                    label: col_to_letters(c),
                    is_column_header: true,
                    index: c as u32,
                    x,
                    y: 0.0,
                    width: w,
                    height: origin_y,
                });
            }
        }
        for &(r, y, h) in &row_geom {
            if h > 0.0 {
                headers.push(RenderedHeaderCell {
                    label: format!("{}", r),
                    is_column_header: false,
                    index: r,
                    x: 0.0,
                    y,
                    width: origin_x,
                    height: h,
                });
            }
        }
    }

    let show_grid = config.show_gridlines_override.unwrap_or(
        eng.sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .show_grid_lines,
    );
    let mut gridlines = Vec::new();
    if show_grid {
        for &(_, x, w) in &col_geom {
            if w > 0.0 {
                gridlines.push((x + w, origin_y, x + w, total_h));
            }
        }
        for &(_, y, h) in &row_geom {
            if h > 0.0 {
                gridlines.push((origin_x, y + h, total_w, y + h));
            }
        }
    }

    let mut merge_anchors: HashMap<CellAddr, CellRect> = HashMap::new();
    let mut covered: HashSet<CellAddr> = HashSet::new();
    for m in eng
        .sheet_ref(sid)
        .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
        .merges
        .clone()
    {
        if !m.intersects(rect) {
            continue;
        }
        let clipped = CellRect {
            min_row: m.min_row.max(rect.min_row),
            min_col: m.min_col.max(rect.min_col),
            max_row: m.max_row.min(rect.max_row),
            max_col: m.max_col.min(rect.max_col),
        };
        let anchor = CellAddr {
            row: clipped.min_row,
            col: clipped.min_col,
        };
        merge_anchors.insert(anchor, clipped);
        for mr in clipped.min_row..=clipped.max_row {
            for mc in clipped.min_col..=clipped.max_col {
                let pt = CellAddr { row: mr, col: mc };
                if pt != anchor {
                    covered.insert(pt);
                }
            }
        }
    }

    let sheet_tables: Vec<xlsx6_grid::TableSpec> = eng.tables_for_sheet(sid);

    let mut cells = Vec::new();
    let mut borders = Vec::new();

    for &(r, ry, rh) in &row_geom {
        if rh <= 0.0 {
            continue;
        }
        for &(c, cx, cw) in &col_geom {
            if cw <= 0.0 {
                continue;
            }
            let addr = CellAddr { row: r, col: c };
            if covered.contains(&addr) {
                continue;
            }

            let (box_w, box_h, span_rc) = if let Some(&mrect) = merge_anchors.get(&addr) {
                let mut mw = 0.0;
                for mc in mrect.min_col..=mrect.max_col {
                    if let Some(&(_, w)) = col_map.get(&mc) {
                        mw += w;
                    }
                }
                let mut mh = 0.0;
                for mr in mrect.min_row..=mrect.max_row {
                    if let Some(&(_, h)) = row_map.get(&mr) {
                        mh += h;
                    }
                }
                (
                    mw,
                    mh,
                    (
                        mrect.max_row - mrect.min_row + 1,
                        mrect.max_col - mrect.min_col + 1,
                    ),
                )
            } else {
                (cw, rh, (1, 1))
            };

            let mut base_style: Style = eng.resolve_cascaded_cell_style(sid, addr)?;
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
            let mut eff_style = base_style;
            if !ext.matched_rule_priorities.is_empty() {
                eff_style = ext.effective_style;
            }

            let bg_argb = if let Some(cs_argb) = ext.color_scale_argb {
                Some(cs_argb)
            } else if let FillSpec::Solid(fc) = eff_style.fill {
                fc.resolve_argb(&eng.styles_registry().theme)
            } else {
                None
            };

            let val = eng
                .sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                .get_value(addr);
            let raw_formula = eng
                .sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                .get(addr)
                .and_then(|sc| sc.raw_formula.clone());

            let (display_text, fmt_color) = if config.show_formulas {
                if let Some(ref rf) = raw_formula {
                    let with_eq = if rf.starts_with('=') {
                        rf.clone()
                    } else {
                        format!("={}", rf)
                    };
                    (with_eq, None)
                } else {
                    let approx_chars = ((box_w / (7.0 * scale)).floor() as usize).max(1);
                    let fc = format_cell_value_with_width(
                        &val,
                        eff_style.num_fmt.as_deref(),
                        eng.locale(),
                        eng.date_system(),
                        Some(approx_chars),
                    );
                    (fc.text, fc.color)
                }
            } else {
                let approx_chars = ((box_w / (7.0 * scale)).floor() as usize).max(1);
                let fc = format_cell_value_with_width(
                    &val,
                    eff_style.num_fmt.as_deref(),
                    eng.locale(),
                    eng.date_system(),
                    Some(approx_chars),
                );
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

            let (clip_c0, clip_c1) = if span_rc == (1, 1) {
                compute_horizontal_text_overflow_span(eng, sid, addr, rect.max_col)
                    .unwrap_or((c, c))
            } else {
                (c, c + span_rc.1 - 1)
            };
            let text_clip_x = col_map.get(&clip_c0).map(|p| p.0).unwrap_or(cx);
            let mut text_clip_w = 0.0;
            for cc in clip_c0..=clip_c1 {
                if let Some(&(_, w)) = col_map.get(&cc) {
                    text_clip_w += w;
                }
            }
            if text_clip_w < box_w {
                text_clip_w = box_w;
            }

            let has_note = config.show_notes_indicators && eng.has_cell_note(sid, addr);
            let has_link = eng
                .sheet_ref(sid)
                .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
                .hyperlinks
                .iter()
                .any(|hl| hl.range.contains(addr));

            let resolved_h_align = effective_horizontal_alignment(
                eff_style.h_align,
                &val,
                config.show_formulas,
                raw_formula.is_some(),
            );

            cells.push(RenderedCellBox {
                addr,
                merge_span: span_rc,
                x: cx,
                y: ry,
                width: box_w,
                height: box_h,
                text_clip_x,
                text_clip_width: text_clip_w,
                bg_argb,
                fg_argb,
                font_family: eff_style.font.name.clone(),
                font_size_px: (eff_style.font.size_half_pt as f64) * 0.5 * (96.0 / 72.0) * scale,
                bold: eff_style.font.bold,
                italic: eff_style.font.italic,
                underline: eff_style.font.underline,
                strike: eff_style.font.strike,
                h_align: resolved_h_align,
                v_align: eff_style.v_align,
                wrap_text: eff_style.wrap_text,
                indent_px: (eff_style.indent as f64) * 9.0 * scale,
                display_text,
                data_bar: ext.data_bar,
                icon: ext.icon,
                has_note_indicator: has_note,
                has_hyperlink: has_link,
            });

            let top_e = eng
                .get_effective_cell_border(sid, addr, CellSide::Top)
                .unwrap_or(eff_style.border.top);
            let bot_e = eng
                .get_effective_cell_border(sid, addr, CellSide::Bottom)
                .unwrap_or(eff_style.border.bottom);
            let lft_e = eng
                .get_effective_cell_border(sid, addr, CellSide::Left)
                .unwrap_or(eff_style.border.left);
            let rgt_e = eng
                .get_effective_cell_border(sid, addr, CellSide::Right)
                .unwrap_or(eff_style.border.right);

            if let Some((w, col, dash, dbl)) =
                border_edge_visual_props(&top_e, &eng.styles_registry().theme, scale)
            {
                borders.push(RenderedBorderLine {
                    x1: cx,
                    y1: ry,
                    x2: cx + box_w,
                    y2: ry,
                    width_px: w,
                    color_argb: col,
                    dash_pattern: dash,
                    is_double: dbl,
                });
            }
            if let Some((w, col, dash, dbl)) =
                border_edge_visual_props(&bot_e, &eng.styles_registry().theme, scale)
            {
                borders.push(RenderedBorderLine {
                    x1: cx,
                    y1: ry + box_h,
                    x2: cx + box_w,
                    y2: ry + box_h,
                    width_px: w,
                    color_argb: col,
                    dash_pattern: dash,
                    is_double: dbl,
                });
            }
            if let Some((w, col, dash, dbl)) =
                border_edge_visual_props(&lft_e, &eng.styles_registry().theme, scale)
            {
                borders.push(RenderedBorderLine {
                    x1: cx,
                    y1: ry,
                    x2: cx,
                    y2: ry + box_h,
                    width_px: w,
                    color_argb: col,
                    dash_pattern: dash,
                    is_double: dbl,
                });
            }
            if let Some((w, col, dash, dbl)) =
                border_edge_visual_props(&rgt_e, &eng.styles_registry().theme, scale)
            {
                borders.push(RenderedBorderLine {
                    x1: cx + box_w,
                    y1: ry,
                    x2: cx + box_w,
                    y2: ry + box_h,
                    width_px: w,
                    color_argb: col,
                    dash_pattern: dash,
                    is_double: dbl,
                });
            }
        }
    }

    let _ = SheetId(0);
    Ok(RenderedSheetScene {
        sheet_name: eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?
            .name
            .clone(),
        rect,
        total_width_px: total_w,
        total_height_px: total_h,
        gridlines,
        headers,
        cells,
        borders,
    })
}

pub fn render_worksheet_range_to_svg(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    rect: CellRect,
    config: HeadlessRenderConfig,
) -> Result<String, EngineError> {
    let scene = render_sheet_scene(eng, sheet, rect, config)?;
    Ok(render_scene_to_svg(&scene))
}

pub fn render_print_pages_to_svg_bundle(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    config: HeadlessRenderConfig,
) -> Result<Vec<(usize, String)>, EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let fonts = crate::ttf_engine::FontRegistry::load_system_defaults();
    let opts = crate::sheet_renderer::RenderPageOptions::new()
        .with_dpi(96.0 * config.dpi_scale.max(0.25))
        .with_print_gridlines(config.show_gridlines_override)
        .with_print_headings(config.show_headers)
        .with_show_formulas(config.show_formulas);
    let pages = crate::page_scene::render_sheet_pages_to_svg(eng, sid, &fonts, &opts)?;
    if !pages.is_empty() {
        return Ok(pages);
    }
    let tiles = eng.compute_print_pagination(sid)?;
    let mut out = Vec::with_capacity(tiles.len());
    for tile in tiles {
        let svg = render_worksheet_range_to_svg(eng, sid, tile.rect, config)?;
        out.push((tile.page_number, svg));
    }
    Ok(out)
}
