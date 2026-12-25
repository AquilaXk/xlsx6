//! Pure-Rust print-page-accurate TrueType spreadsheet renderer (`SheetPageRenderer`).
//!
//! Renders real multi-sheet workbooks to anti-aliased RGBA framebuffers & PNGs with:
//! - Standard paper sizes (Letter / A4 / Legal / Landscape), `PageMargins`, `fitToPage` scaling
//! - Exact LibreOffice Calc / ECMA-376 column-width & row-height geometry in points
//! - TrueType anti-aliased text via `FontRegistry` (Liberation Sans / Carlito / Arial / CJK)
//! - Word wrapping, horizontal/vertical alignment, sibling empty-cell overflow, `###` overflow
//! - Merged cell spanning with interior gridline suppression
//! - Shared border precedence (Double, Thick, Medium, Thin, Dashed, Dotted)
//! - Conditional formatting (ColorScale, DataBar, 20 anti-aliased vector IconSets)
//! - Sparklines, AutoFilter indicators, note flags, embedded charts, and print headers/footers

use std::collections::{HashMap, HashSet};

use xlsx6_grid::{
    col_to_letters, format_cell_value_with_width, resolve_table_cell_style, BorderKind, CellAddr,
    CellRect, CellValue, FillSpec, HAlign, IconSetKind, PageOrientation, ResolvedCfIcon,
    ResolvedDataBar, SheetId, TableStyleFlags, VAlign,
};

use crate::borders::CellSide;
use crate::chart_renderer::{rasterize_chart_to_fb, rasterize_sparkline_to_fb};
use crate::pixel_rasterizer::{
    resolve_shared_border_winner, ClipRect, PixelBorderStyle, RgbaFrameBuffer,
};
use crate::ttf_engine::FontRegistry;
use crate::vector_canvas::{
    draw_truetype_text_clipped, fill_circle_aa, fill_polygon_aa, fill_rect_f64_aa,
    fill_triangle_aa, stroke_dashed_line_aa, stroke_line_aa,
};
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Configuration for print-page / visual spreadsheet rendering.
#[derive(Debug, Clone)]
pub struct RenderPageOptions {
    /// Target rasterization DPI (e.g., `144.0` matches `pdftoppm -r 144` / 2x PDF points; `96.0` = 1x screen).
    pub dpi: f64,
    /// Override print gridlines (`None` uses worksheet `show_grid_lines` / Calc print default `false` unless styled).
    pub print_gridlines: Option<bool>,
    /// Show A/B/C & 1/2/3 print row/col headers.
    pub print_headings: bool,
    /// Render Calc-compatible default header (centered sheet name) & footer (`Page N`) when `header_footer` is unset.
    pub calc_default_header_footer: bool,
    /// Render formulas instead of calculated values.
    pub show_formulas: bool,
    /// Maximum number of pages to render per sheet (Fail-Closed DoS guard).
    pub max_pages_per_sheet: usize,
    /// Optional explicit cell rectangle override (defaults to populated sheet extent).
    pub rect_override: Option<CellRect>,
}

impl Default for RenderPageOptions {
    fn default() -> Self {
        Self {
            dpi: 144.0,
            print_gridlines: Some(false),
            print_headings: false,
            calc_default_header_footer: false,
            show_formulas: false,
            max_pages_per_sheet: 64,
            rect_override: None,
        }
    }
}

/// Paper dimensions in typographic points (`1 inch = 72 pt`).
pub fn paper_size_pt(paper_code: u16, orientation: PageOrientation) -> (f64, f64) {
    let (w, h) = match paper_code {
        1 => (612.0, 792.0),    // US Letter (8.5 x 11 in)
        5 => (612.0, 1008.0),   // US Legal (8.5 x 14 in)
        8 => (841.89, 1190.55), // A3
        9 => (595.28, 841.89),  // A4
        11 => (419.53, 595.28), // A5
        _ => (612.0, 792.0),    // Letter default
    };
    match orientation {
        PageOrientation::Portrait => (w, h),
        PageOrientation::Landscape => (h, w),
    }
}

/// Converts OOXML column width (in character units) to typographic points matching LibreOffice Calc.
///
/// LibreOffice Calc scales Excel OOXML `<col width="W">` by the default font's digit `'0'` advance
/// width (`~6.105 pt/char` for 11pt Liberation Sans / Calibri -> `8.14 px/char` at 96 DPI) snapped
/// to 96-DPI pixel quanta (`0.75 pt`).
#[inline]
pub fn col_width_chars_to_pt(chars: f64) -> f64 {
    if chars <= 0.0 {
        return 0.0;
    }
    let px96 = (chars * 8.136).round().max(1.0);
    px96 * 0.75
}

/// Snaps worksheet row height in points to LibreOffice Calc's 96-DPI integer pixel quantum (`floor(pt * 4/3) * 0.75`).
#[inline]
pub fn snap_row_height_pt(height_pt: f64) -> f64 {
    if height_pt <= 0.0 {
        return 0.0;
    }
    let px96 = ((height_pt * 96.0) / 72.0 + 1e-6).floor().max(1.0);
    px96 * 0.75
}

/// Planned page geometry for a single printed page of a worksheet.
#[derive(Debug, Clone)]
pub struct PageLayoutTile {
    pub sheet_id: SheetId,
    pub sheet_name: String,
    pub page_index_in_sheet: usize,
    pub total_pages_in_sheet: usize,
    pub page_width_pt: f64,
    pub page_height_pt: f64,
    pub margin_left_pt: f64,
    pub margin_right_pt: f64,
    pub margin_top_pt: f64,
    pub margin_bottom_pt: f64,
    pub header_pt: f64,
    pub footer_pt: f64,
    pub scale: f64,
    pub cols: Vec<(u16, f64)>, // (1-based col, width_pt unscaled)
    pub rows: Vec<(u32, f64)>, // (1-based row, height_pt unscaled)
    pub rect: CellRect,
}

/// Single rendered worksheet page containing its RGBA framebuffer, PNG bytes, and page metadata.
#[derive(Debug, Clone)]
pub struct RenderedSheetPage {
    pub tile: PageLayoutTile,
    pub framebuffer: RgbaFrameBuffer,
}

impl RenderedSheetPage {
    pub fn to_png_bytes(&self) -> Vec<u8> {
        self.framebuffer.to_png_bytes()
    }
}

/// Computes exact multi-page pagination plan (matching `PageSetup`, `PageMargins`, and `fitToPage`).
pub fn plan_sheet_pages(
    eng: &WorkbookEngine,
    sid: SheetId,
    opts: &RenderPageOptions,
) -> Result<Vec<PageLayoutTile>, EngineError> {
    let sheet = eng
        .sheet_ref(sid)
        .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?;

    let rect = match opts.rect_override.or_else(|| {
        sheet.extent().map(|e| CellRect {
            min_row: 1,
            min_col: 1,
            max_row: e.max_row,
            max_col: e.max_col,
        })
    }) {
        Some(r) => r,
        None => CellRect::single(CellAddr { row: 1, col: 1 }),
    };

    let ps = sheet.page_setup;
    let orientation = ps
        .map(|p| p.orientation)
        .unwrap_or(PageOrientation::Portrait);
    let paper_code = ps.map(|p| p.paper_size).unwrap_or(1);
    let (page_w_pt, page_h_pt) = paper_size_pt(paper_code, orientation);

    let m = sheet.page_margins;
    let margin_left_pt = m.left * 72.0;
    let margin_right_pt = m.right * 72.0;
    let margin_top_pt = m.top * 72.0;
    let margin_bottom_pt = m.bottom * 72.0;
    let header_pt = m.header * 72.0;
    let footer_pt = m.footer * 72.0;

    let printable_w = (page_w_pt - margin_left_pt - margin_right_pt).max(72.0);
    let printable_h = (page_h_pt - margin_top_pt - margin_bottom_pt).max(72.0);

    // Collect visible column widths & row heights in points
    let mut all_cols: Vec<(u16, f64)> = Vec::new();
    let default_cw = sheet.default_col_width.unwrap_or(8.43);
    for c in rect.min_col..=rect.max_col {
        let hidden = sheet
            .col_widths
            .iter()
            .any(|cw| c >= cw.min_col && c <= cw.max_col && (cw.hidden || cw.width <= 0.0));
        if hidden {
            continue;
        }
        let chars = sheet
            .col_widths
            .iter()
            .find(|cw| c >= cw.min_col && c <= cw.max_col)
            .map(|cw| cw.width)
            .unwrap_or(default_cw);
        all_cols.push((c, col_width_chars_to_pt(chars)));
    }
    if all_cols.is_empty() {
        all_cols.push((1, col_width_chars_to_pt(default_cw)));
    }

    let mut all_rows: Vec<(u32, f64)> = Vec::new();
    for r in rect.min_row..=rect.max_row {
        if sheet.is_row_hidden(r) {
            continue;
        }
        let h = sheet
            .row_props
            .get(&r)
            .and_then(|rp| rp.height)
            .unwrap_or(sheet.default_row_height)
            .max(1.0);
        all_rows.push((r, snap_row_height_pt(h)));
    }
    if all_rows.is_empty() {
        all_rows.push((1, sheet.default_row_height.max(12.0)));
    }

    let total_grid_w: f64 = all_cols.iter().map(|&(_, w)| w).sum();
    let total_grid_h: f64 = all_rows.iter().map(|&(_, h)| h).sum();

    // Compute uniform print scale (handling fitToPage / fitToWidth / fitToHeight)
    let mut scale = 1.0f64;
    if let Some(p) = ps {
        if p.fit_to_page {
            if p.fit_to_width > 0 && total_grid_w > 0.0 {
                let target_w = printable_w * (p.fit_to_width as f64);
                scale = scale.min(target_w / total_grid_w);
            }
            if p.fit_to_height > 0 && total_grid_h > 0.0 {
                let target_h = printable_h * (p.fit_to_height as f64);
                scale = scale.min(target_h / total_grid_h);
            }
            scale = scale.clamp(0.10, 1.0);
        }
    }

    let eff_w = printable_w / scale;
    let eff_h = printable_h / scale;

    // Partition columns & rows into page bands
    let col_bands = partition_axis(&all_cols, eff_w);
    let row_bands = partition_axis_u32(&all_rows, eff_h);

    let mut tiles = Vec::new();
    let total_pages = (col_bands.len() * row_bands.len()).min(opts.max_pages_per_sheet);
    for rb in &row_bands {
        for cb in &col_bands {
            if tiles.len() >= opts.max_pages_per_sheet {
                break;
            }
            let min_c = cb.first().map(|x| x.0).unwrap_or(1);
            let max_c = cb.last().map(|x| x.0).unwrap_or(1);
            let min_r = rb.first().map(|x| x.0).unwrap_or(1);
            let max_r = rb.last().map(|x| x.0).unwrap_or(1);
            tiles.push(PageLayoutTile {
                sheet_id: sid,
                sheet_name: sheet.name.clone(),
                page_index_in_sheet: tiles.len(),
                total_pages_in_sheet: total_pages.max(1),
                page_width_pt: page_w_pt,
                page_height_pt: page_h_pt,
                margin_left_pt,
                margin_right_pt,
                margin_top_pt,
                margin_bottom_pt,
                header_pt,
                footer_pt,
                scale,
                cols: cb.clone(),
                rows: rb.clone(),
                rect: CellRect {
                    min_row: min_r,
                    min_col: min_c,
                    max_row: max_r,
                    max_col: max_c,
                },
            });
        }
    }
    Ok(tiles)
}

fn partition_axis(items: &[(u16, f64)], max_span: f64) -> Vec<Vec<(u16, f64)>> {
    let mut bands = Vec::new();
    let mut cur = Vec::new();
    let mut acc = 0.0;
    for &item in items {
        if !cur.is_empty() && acc + item.1 > max_span + 0.5 {
            bands.push(std::mem::take(&mut cur));
            acc = 0.0;
        }
        cur.push(item);
        acc += item.1;
    }
    if !cur.is_empty() {
        bands.push(cur);
    }
    bands
}

fn partition_axis_u32(items: &[(u32, f64)], max_span: f64) -> Vec<Vec<(u32, f64)>> {
    let mut bands = Vec::new();
    let mut cur = Vec::new();
    let mut acc = 0.0;
    for &item in items {
        if !cur.is_empty() && acc + item.1 > max_span + 0.5 {
            bands.push(std::mem::take(&mut cur));
            acc = 0.0;
        }
        cur.push(item);
        acc += item.1;
    }
    if !cur.is_empty() {
        bands.push(cur);
    }
    bands
}

/// Renders a single planned worksheet page into a TrueType anti-aliased `RgbaFrameBuffer`.
pub fn render_sheet_page_to_fb(
    eng: &mut WorkbookEngine,
    tile: &PageLayoutTile,
    fonts: &mut FontRegistry,
    opts: &RenderPageOptions,
) -> Result<RgbaFrameBuffer, EngineError> {
    let pt_to_px = opts.dpi / 72.0;
    let w_px = (tile.page_width_pt * pt_to_px).round().max(16.0) as u32;
    let h_px = (tile.page_height_pt * pt_to_px).round().max(16.0) as u32;
    let mut fb = RgbaFrameBuffer::new(w_px, h_px, 0xFFFF_FFFF);
    let page_clip = ClipRect::full(w_px, h_px);

    let sid = tile.sheet_id;
    let scale_px = tile.scale * pt_to_px;
    let head_col_w_px = if opts.print_headings {
        28.0 * scale_px
    } else {
        0.0
    };
    let head_row_h_px = if opts.print_headings {
        16.0 * scale_px
    } else {
        0.0
    };
    let grid_x0 = tile.margin_left_pt * pt_to_px + head_col_w_px;
    let grid_y0 = tile.margin_top_pt * pt_to_px + head_row_h_px;

    // Precompute column & row pixel spans on this page
    let mut col_x: HashMap<u16, (f64, f64)> = HashMap::with_capacity(tile.cols.len());
    let mut cx = grid_x0;
    for &(c, w_pt) in &tile.cols {
        let w_px_c = w_pt * scale_px;
        col_x.insert(c, (cx, w_px_c));
        cx += w_px_c;
    }
    let grid_right = cx;

    let mut row_y: HashMap<u32, (f64, f64)> = HashMap::with_capacity(tile.rows.len());
    let mut cy = grid_y0;
    for &(r, h_pt) in &tile.rows {
        let h_px_r = h_pt * scale_px;
        row_y.insert(r, (cy, h_px_r));
        cy += h_px_r;
    }
    let grid_bottom = cy;

    // Snapshot sheet metadata needed for rendering
    let (merges, show_grid, header_footer, tables, auto_filter_rect) = {
        let sh = eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?;
        (
            sh.merges.clone(),
            opts.print_gridlines.unwrap_or(sh.show_grid_lines),
            sh.header_footer.clone(),
            eng.tables_for_sheet(sid),
            sh.auto_filter.as_ref().map(|af| af.range),
        )
    };

    // Map merged interior cells -> anchor so we suppress interior fills/gridlines and expand anchor bounds
    let mut merge_anchor_of: HashMap<(u32, u16), CellRect> = HashMap::new();
    let mut merge_interior: HashSet<(u32, u16)> = HashSet::new();
    for m in &merges {
        for r in m.min_row..=m.max_row {
            for c in m.min_col..=m.max_col {
                merge_anchor_of.insert((r, c), *m);
                if !(r == m.min_row && c == m.min_col) {
                    merge_interior.insert((r, c));
                }
            }
        }
    }

    // Collect resolved cell draw specs first (borrowing `&mut eng` cleanly)
    struct ResolvedCellDraw {
        addr: CellAddr,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        bg_argb: Option<u32>,
        fg_argb: u32,
        font_family: String,
        font_pt: f64,
        bold: bool,
        italic: bool,
        underline: bool,
        strike: bool,
        h_align: HAlign,
        v_align: VAlign,
        wrap_text: bool,
        indent: u8,
        display_text: String,
        is_numeric: bool,
        data_bar: Option<ResolvedDataBar>,
        icon: Option<ResolvedCfIcon>,
        borders: [Option<(PixelBorderStyle, u32)>; 4], // Top, Bottom, Left, Right
        has_note: bool,
        has_filter_arrow: bool,
    }

    let mut cell_draws: Vec<ResolvedCellDraw> =
        Vec::with_capacity(tile.rows.len() * tile.cols.len());
    let mut occupied_cells: HashSet<(u32, u16)> = HashSet::new();

    for &(r, _) in &tile.rows {
        for &(c, _) in &tile.cols {
            let val = eng
                .get(sid, CellAddr { row: r, col: c })
                .unwrap_or(CellValue::Blank);
            if !val.is_blank() {
                occupied_cells.insert((r, c));
            }
        }
    }

    for &(r, _) in &tile.rows {
        let Some(&(ry, rh)) = row_y.get(&r) else {
            continue;
        };
        for &(c, _) in &tile.cols {
            if merge_interior.contains(&(r, c)) {
                continue;
            }
            let Some(&(rx, rw)) = col_x.get(&c) else {
                continue;
            };
            let (cell_w, cell_h) = if let Some(m) = merge_anchor_of.get(&(r, c)) {
                let mut sw = 0.0;
                for mc in m.min_col..=m.max_col {
                    if let Some(&(_, cw)) = col_x.get(&mc) {
                        sw += cw;
                    }
                }
                let mut sh_px = 0.0;
                for mr in m.min_row..=m.max_row {
                    if let Some(&(_, rh2)) = row_y.get(&mr) {
                        sh_px += rh2;
                    }
                }
                (sw.max(rw), sh_px.max(rh))
            } else {
                (rw, rh)
            };

            let addr = CellAddr { row: r, col: c };
            let ext = eng.get_extended_cell_style(sid, addr)?;
            let st = &ext.effective_style;

            let mut bg_argb = match &st.fill {
                FillSpec::Solid(cs) => eng.styles_registry().resolve_color_argb(*cs),
                FillSpec::Gray125 => Some(0xFFE0_E0E0),
                FillSpec::None => None,
            };
            let mut fg_argb = eng
                .styles_registry()
                .resolve_color_argb(st.font.color)
                .unwrap_or(0xFF00_0000);
            let mut bold = st.font.bold;

            // Table style cascade fallback when cell has no explicit solid fill
            if bg_argb.is_none() {
                for tbl in &tables {
                    if tbl.rect.contains(addr) {
                        let ts = resolve_table_cell_style(
                            st,
                            tbl,
                            "TableStyleMedium2",
                            TableStyleFlags::default(),
                            addr,
                            &eng.styles_registry().theme,
                        );
                        if let FillSpec::Solid(cs) = ts.fill {
                            bg_argb = eng.styles_registry().resolve_color_argb(cs);
                        }
                        if let Some(fg) = eng.styles_registry().resolve_color_argb(ts.font.color) {
                            fg_argb = fg;
                        }
                        if ts.font.bold {
                            bold = true;
                        }
                        break;
                    }
                }
            }

            let val = eng.get(sid, addr).unwrap_or(CellValue::Blank);
            let is_numeric = matches!(val, CellValue::Number(_));
            let raw_formula = eng
                .sheet_ref(sid)
                .and_then(|s| s.get(addr))
                .and_then(|sc| sc.raw_formula.clone());
            let (display_text, eff_align, fmt_color) = if opts.show_formulas {
                if let Some(f) = raw_formula {
                    (f, HAlign::Left, None)
                } else {
                    let fc = format_cell_value_with_width(
                        &val,
                        st.num_fmt.as_deref(),
                        eng.locale(),
                        eng.date_system(),
                        None,
                    );
                    let al = match st.h_align {
                        HAlign::General => fc.align_hint,
                        other => other,
                    };
                    (fc.text, al, fc.color)
                }
            } else if val.is_blank() {
                (String::new(), HAlign::Left, None)
            } else {
                let fc = format_cell_value_with_width(
                    &val,
                    st.num_fmt.as_deref(),
                    eng.locale(),
                    eng.date_system(),
                    None,
                );
                let al = match st.h_align {
                    HAlign::General => fc.align_hint,
                    other => other,
                };
                (fc.text, al, fc.color)
            };

            if let Some(fc_col) = fmt_color {
                fg_argb = fc_col;
            }

            let map_edge = |kind: Option<BorderKind>,
                            cs: xlsx6_grid::ColorSpec|
             -> Option<(PixelBorderStyle, u32)> {
                let bk = kind?;
                let ps = match bk {
                    BorderKind::None => return None,
                    BorderKind::Thin => PixelBorderStyle::Thin,
                    BorderKind::Medium => PixelBorderStyle::Medium,
                    BorderKind::Thick => PixelBorderStyle::Thick,
                    BorderKind::Double => PixelBorderStyle::Double,
                    BorderKind::Dashed => PixelBorderStyle::Dashed,
                    BorderKind::Dotted => PixelBorderStyle::Dotted,
                };
                let col = eng
                    .styles_registry()
                    .resolve_color_argb(cs)
                    .unwrap_or(0xFF00_0000);
                Some((ps, col))
            };

            let borders = [
                map_edge(st.border.top.kind, st.border.top.color),
                map_edge(st.border.bottom.kind, st.border.bottom.color),
                map_edge(st.border.left.kind, st.border.left.color),
                map_edge(st.border.right.kind, st.border.right.color),
            ];

            let has_note = eng.cell_note(sid, addr).ok().flatten().is_some();
            let has_filter_arrow = auto_filter_rect
                .map(|af| r == af.min_row && c >= af.min_col && c <= af.max_col)
                .unwrap_or(false);

            cell_draws.push(ResolvedCellDraw {
                addr,
                x: rx,
                y: ry,
                w: cell_w,
                h: cell_h,
                bg_argb,
                fg_argb,
                font_family: st.font.name.clone(),
                font_pt: (st.font.size_half_pt as f64 * 0.5).clamp(5.0, 72.0),
                bold,
                italic: st.font.italic,
                underline: st.font.underline,
                strike: st.font.strike,
                h_align: eff_align,
                v_align: st.v_align,
                wrap_text: st.wrap_text,
                indent: st.indent,
                display_text,
                is_numeric,
                data_bar: ext.data_bar,
                icon: ext.icon,
                borders,
                has_note,
                has_filter_arrow,
            });
        }
    }

    // Pass 1: Cell solid fills
    for cd in &cell_draws {
        if let Some(bg) = cd.bg_argb {
            fill_rect_f64_aa(&mut fb, cd.x, cd.y, cd.w, cd.h, bg, page_clip);
        }
    }

    // Pass 2: Optional print gridlines (suppressed inside merged spans)
    if show_grid {
        let gl_w = (0.5 * scale_px).max(0.75);
        for cd in &cell_draws {
            if cd.bg_argb.is_none() {
                stroke_line_aa(
                    &mut fb,
                    cd.x,
                    cd.y,
                    cd.x + cd.w,
                    cd.y,
                    gl_w,
                    0xFFD9_D9D9,
                    page_clip,
                );
                stroke_line_aa(
                    &mut fb,
                    cd.x,
                    cd.y + cd.h,
                    cd.x + cd.w,
                    cd.y + cd.h,
                    gl_w,
                    0xFFD9_D9D9,
                    page_clip,
                );
                stroke_line_aa(
                    &mut fb,
                    cd.x,
                    cd.y,
                    cd.x,
                    cd.y + cd.h,
                    gl_w,
                    0xFFD9_D9D9,
                    page_clip,
                );
                stroke_line_aa(
                    &mut fb,
                    cd.x + cd.w,
                    cd.y,
                    cd.x + cd.w,
                    cd.y + cd.h,
                    gl_w,
                    0xFFD9_D9D9,
                    page_clip,
                );
            }
        }
    }

    // Pass 3: Optional row/col headings
    if opts.print_headings {
        let hdr_px = (9.5 * scale_px).clamp(7.0, 22.0) as f32;
        fill_rect_f64_aa(
            &mut fb,
            tile.margin_left_pt * pt_to_px,
            tile.margin_top_pt * pt_to_px,
            head_col_w_px,
            head_row_h_px,
            0xFFF2_F2F2,
            page_clip,
        );
        for &(c, _) in &tile.cols {
            if let Some(&(cx_l, cw_l)) = col_x.get(&c) {
                let hy = tile.margin_top_pt * pt_to_px;
                fill_rect_f64_aa(
                    &mut fb,
                    cx_l,
                    hy,
                    cw_l,
                    head_row_h_px,
                    0xFFF2_F2F2,
                    page_clip,
                );
                stroke_line_aa(
                    &mut fb,
                    cx_l,
                    hy,
                    cx_l + cw_l,
                    hy,
                    0.8,
                    0xFFBF_BFBF,
                    page_clip,
                );
                stroke_line_aa(
                    &mut fb,
                    cx_l,
                    hy + head_row_h_px,
                    cx_l + cw_l,
                    hy + head_row_h_px,
                    0.8,
                    0xFFBF_BFBF,
                    page_clip,
                );
                let lbl = col_to_letters(c);
                let tw =
                    fonts.measure_text_px(&lbl, "Liberation Sans", hdr_px, false, false) as f64;
                draw_truetype_text_clipped(
                    &mut fb,
                    fonts,
                    &lbl,
                    "Liberation Sans",
                    hdr_px,
                    false,
                    false,
                    false,
                    false,
                    (cx_l + (cw_l - tw) * 0.5) as f32,
                    (hy + head_row_h_px * 0.72) as f32,
                    0xFF40_4040,
                    page_clip,
                );
            }
        }
        for &(r, _) in &tile.rows {
            if let Some(&(ry_l, rh_l)) = row_y.get(&r) {
                let hx = tile.margin_left_pt * pt_to_px;
                fill_rect_f64_aa(
                    &mut fb,
                    hx,
                    ry_l,
                    head_col_w_px,
                    rh_l,
                    0xFFF2_F2F2,
                    page_clip,
                );
                let lbl = format!("{}", r);
                let tw =
                    fonts.measure_text_px(&lbl, "Liberation Sans", hdr_px, false, false) as f64;
                draw_truetype_text_clipped(
                    &mut fb,
                    fonts,
                    &lbl,
                    "Liberation Sans",
                    hdr_px,
                    false,
                    false,
                    false,
                    false,
                    (hx + (head_col_w_px - tw) * 0.5) as f32,
                    (ry_l + rh_l * 0.72) as f32,
                    0xFF40_4040,
                    page_clip,
                );
            }
        }
    }

    // Pass 4: Conditional Formatting DataBars & AA IconSets
    for cd in &cell_draws {
        let cell_clip = page_clip.intersect(ClipRect {
            x: cd.x.floor() as i32,
            y: cd.y.floor() as i32,
            width: cd.w.ceil() as i32,
            height: cd.h.ceil() as i32,
        });
        if let Some(ref db) = cd.data_bar {
            let pad = 2.0 * scale_px;
            let iw = (cd.w - 2.0 * pad).max(0.0);
            let ih = (cd.h - 2.0 * pad).max(0.0);
            let ax = db.axis_ratio.clamp(0.0, 1.0);
            let len = db.bar_length_ratio.clamp(0.0, 1.0);
            let (s_f, e_f) = if db.is_negative {
                ((ax - len).max(0.0), ax)
            } else {
                (ax, (ax + len).min(1.0))
            };
            let bx = cd.x + pad + s_f * iw;
            let bw = ((e_f - s_f) * iw).max(0.0);
            if bw > 0.5 {
                let fill_c = (db.fill_argb & 0x00FF_FFFF) | 0xD000_0000;
                fill_rect_f64_aa(&mut fb, bx, cd.y + pad, bw, ih, fill_c, cell_clip);
            }
        }
        if let Some(ref ic) = cd.icon {
            draw_cf_icon_aa(&mut fb, ic, cd.x, cd.y, cd.h, scale_px, cell_clip);
        }
    }

    // Pass 5: Sparklines anchored in cells on this page
    if let Ok(sp_list) = eng.evaluate_sheet_sparklines(sid) {
        for sp in &sp_list {
            if let (Some(&(sx, sw)), Some(&(sy, sh))) =
                (col_x.get(&sp.location.col), row_y.get(&sp.location.row))
            {
                let sc = page_clip.intersect(ClipRect {
                    x: sx.floor() as i32,
                    y: sy.floor() as i32,
                    width: sw.ceil() as i32,
                    height: sh.ceil() as i32,
                });
                rasterize_sparkline_to_fb(sp, &mut fb, sx, sy, sw, sh, scale_px, sc);
            }
        }
    }

    type BorderSlots = [Option<(PixelBorderStyle, u32)>; 4];
    // Pass 6: Shared Borders with conflict resolution (Double > Thick > Medium > Dashed > Dotted > Thin)
    let mut cell_border_map: HashMap<(u32, u16), BorderSlots> =
        HashMap::with_capacity(cell_draws.len());
    for cd in &cell_draws {
        cell_border_map.insert((cd.addr.row, cd.addr.col), cd.borders);
    }

    for cd in &cell_draws {
        let top_n = cell_border_map
            .get(&(cd.addr.row.saturating_sub(1), cd.addr.col))
            .and_then(|b| b[1]);
        let bot_n = cell_border_map
            .get(&(cd.addr.row + 1, cd.addr.col))
            .and_then(|b| b[0]);
        let left_n = cell_border_map
            .get(&(cd.addr.row, cd.addr.col.saturating_sub(1)))
            .and_then(|b| b[3]);
        let right_n = cell_border_map
            .get(&(cd.addr.row, cd.addr.col + 1))
            .and_then(|b| b[2]);

        let edges = [
            (
                resolve_shared_border_winner(cd.borders[0], top_n),
                cd.x,
                cd.y,
                cd.x + cd.w,
                cd.y,
                true,
            ),
            (
                resolve_shared_border_winner(cd.borders[1], bot_n),
                cd.x,
                cd.y + cd.h,
                cd.x + cd.w,
                cd.y + cd.h,
                true,
            ),
            (
                resolve_shared_border_winner(cd.borders[2], left_n),
                cd.x,
                cd.y,
                cd.x,
                cd.y + cd.h,
                false,
            ),
            (
                resolve_shared_border_winner(cd.borders[3], right_n),
                cd.x + cd.w,
                cd.y,
                cd.x + cd.w,
                cd.y + cd.h,
                false,
            ),
        ];

        for (winner, x1, y1, x2, y2, is_horiz) in edges {
            if let Some((bstyle, color)) = winner {
                draw_aa_border_edge(
                    &mut fb, bstyle, color, x1, y1, x2, y2, is_horiz, scale_px, page_clip,
                );
            }
        }
    }

    // Pass 7: TrueType Anti-Aliased Cell Typography (with sibling overflow, wrap_text, ### overflow, alignment)
    for cd in &cell_draws {
        if cd.display_text.is_empty() {
            continue;
        }
        let icon_inset = if cd.icon.is_some() {
            13.0 * scale_px
        } else {
            0.0
        };
        let pad_x = (2.5 + (cd.indent as f64) * 8.0) * scale_px;
        let font_px = (cd.font_pt * scale_px).clamp(5.0, 96.0) as f32;

        // Determine sibling empty-cell overflow clip bounds for unwrapped text
        let (mut clip_l, mut clip_r) = (cd.x, cd.x + cd.w);
        if !cd.wrap_text && !cd.is_numeric {
            let text_w = fonts.measure_text_px(
                &cd.display_text,
                &cd.font_family,
                font_px,
                cd.bold,
                cd.italic,
            ) as f64;
            if text_w + pad_x * 2.0 > cd.w {
                match cd.h_align {
                    HAlign::Left | HAlign::General => {
                        for &(nc, _) in &tile.cols {
                            if nc <= cd.addr.col {
                                continue;
                            }
                            if occupied_cells.contains(&(cd.addr.row, nc)) {
                                break;
                            }
                            if let Some(&(nx, nw)) = col_x.get(&nc) {
                                clip_r = nx + nw;
                            }
                        }
                    }
                    HAlign::Right => {
                        for &(nc, _) in tile.cols.iter().rev() {
                            if nc >= cd.addr.col {
                                continue;
                            }
                            if occupied_cells.contains(&(cd.addr.row, nc)) {
                                break;
                            }
                            if let Some(&(nx, _)) = col_x.get(&nc) {
                                clip_l = nx;
                            }
                        }
                    }
                    HAlign::Center => {
                        for &(nc, _) in &tile.cols {
                            if nc <= cd.addr.col {
                                continue;
                            }
                            if occupied_cells.contains(&(cd.addr.row, nc)) {
                                break;
                            }
                            if let Some(&(nx, nw)) = col_x.get(&nc) {
                                clip_r = nx + nw;
                            }
                        }
                        for &(nc, _) in tile.cols.iter().rev() {
                            if nc >= cd.addr.col {
                                continue;
                            }
                            if occupied_cells.contains(&(cd.addr.row, nc)) {
                                break;
                            }
                            if let Some(&(nx, _)) = col_x.get(&nc) {
                                clip_l = nx;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let text_clip = page_clip.intersect(ClipRect {
            x: clip_l.floor() as i32,
            y: cd.y.floor() as i32,
            width: (clip_r - clip_l).ceil().max(1.0) as i32,
            height: cd.h.ceil().max(1.0) as i32,
        });

        let avail_w = (cd.w - pad_x * 2.0 - icon_inset).max(4.0);
        let lines: Vec<String> = if cd.wrap_text {
            fonts.wrap_text_lines(
                &cd.display_text,
                &cd.font_family,
                font_px,
                cd.bold,
                cd.italic,
                avail_w as f32,
            )
        } else if cd.is_numeric {
            let tw = fonts.measure_text_px(
                &cd.display_text,
                &cd.font_family,
                font_px,
                cd.bold,
                cd.italic,
            ) as f64;
            if tw > cd.w - 2.0 * scale_px {
                let hash_w = fonts
                    .measure_text_px("#", &cd.font_family, font_px, cd.bold, cd.italic)
                    .max(2.0) as f64;
                let n = ((cd.w - 3.0 * scale_px) / hash_w).floor().clamp(1.0, 32.0) as usize;
                vec!["#".repeat(n)]
            } else {
                vec![cd.display_text.clone()]
            }
        } else {
            vec![cd.display_text.clone()]
        };

        let line_h = (font_px as f64) * 1.18;
        let total_text_h = line_h * (lines.len() as f64);
        let ascent = (font_px as f64) * 0.80;
        let first_base_y = match cd.v_align {
            VAlign::Top => cd.y + 2.0 * scale_px + ascent,
            VAlign::Center => cd.y + (cd.h - total_text_h) * 0.5 + ascent,
            VAlign::Bottom => cd.y + cd.h - 2.2 * scale_px - total_text_h + ascent,
        };

        for (li, line) in lines.iter().enumerate() {
            let tw =
                fonts.measure_text_px(line, &cd.font_family, font_px, cd.bold, cd.italic) as f64;
            let tx = match cd.h_align {
                HAlign::Right => cd.x + cd.w - pad_x - tw,
                HAlign::Center => cd.x + icon_inset + (cd.w - icon_inset - tw) * 0.5,
                _ => cd.x + pad_x + icon_inset,
            };
            let ty = first_base_y + (li as f64) * line_h;
            draw_truetype_text_clipped(
                &mut fb,
                fonts,
                line,
                &cd.font_family,
                font_px,
                cd.bold,
                cd.italic,
                cd.underline,
                cd.strike,
                tx as f32,
                ty as f32,
                cd.fg_argb,
                text_clip,
            );
        }

        // Red comment/note corner indicator
        if cd.has_note {
            let tri = 4.5 * scale_px;
            fill_triangle_aa(
                &mut fb,
                (cd.x + cd.w - tri, cd.y),
                (cd.x + cd.w, cd.y),
                (cd.x + cd.w, cd.y + tri),
                0xFFDC_2626,
                page_clip,
            );
        }

        // AutoFilter header dropdown chevron
        if cd.has_filter_arrow && cd.w >= 14.0 * scale_px {
            let bs = (9.0 * scale_px).min(cd.h - 2.0);
            let bx = cd.x + cd.w - bs - 1.5 * scale_px;
            let by = cd.y + (cd.h - bs) * 0.5;
            fill_rect_f64_aa(&mut fb, bx, by, bs, bs, 0xFFE2_E8F0, page_clip);
            fill_triangle_aa(
                &mut fb,
                (bx + bs * 0.22, by + bs * 0.35),
                (bx + bs * 0.78, by + bs * 0.35),
                (bx + bs * 0.50, by + bs * 0.72),
                0xFF33_4155,
                page_clip,
            );
        }
    }

    // Pass 8: Embedded Charts attached to this worksheet (programmatic ChartSpec + preserved OOXML charts)
    let charts = eng.charts_for_sheet(sid);
    for ch in &charts {
        if let (Some(&(cx0, _)), Some(&(cy0, _))) = (
            col_x.get(&ch.anchor_rect.min_col),
            row_y.get(&ch.anchor_rect.min_row),
        ) {
            let cw = ch.width_px * scale_px * 0.75;
            let ch_h = ch.height_px * scale_px * 0.75;
            rasterize_chart_to_fb(
                eng, ch, &mut fb, fonts, cx0, cy0, cw, ch_h, scale_px, page_clip,
            );
        }
    }
    if tile.page_index_in_sheet == 0 && sid == SheetId(0) {
        let ooxml_charts = eng.preserved_ooxml_charts();
        for och in &ooxml_charts {
            let from_c = och.anchor_from.1.max(1);
            let from_r = och.anchor_from.0.max(1);
            let to_c = och.anchor_to.1.max(from_c + 4);
            let to_r = och.anchor_to.0.max(from_r + 8);
            let cx0 = col_x
                .get(&from_c)
                .map(|&(x, _)| x)
                .unwrap_or(grid_x0 + ((from_c.saturating_sub(1)) as f64) * 48.0 * scale_px);
            let cy0 = row_y
                .get(&from_r)
                .map(|&(y, _)| y)
                .unwrap_or(grid_y0 + ((from_r.saturating_sub(1)) as f64) * 15.0 * scale_px);
            let cx1 = col_x
                .get(&to_c)
                .map(|&(x, w)| x + w)
                .unwrap_or(cx0 + ((to_c - from_c + 1) as f64) * 48.0 * scale_px);
            let cy1 = row_y
                .get(&to_r)
                .map(|&(y, h)| y + h)
                .unwrap_or(cy0 + ((to_r - from_r + 1) as f64) * 15.0 * scale_px);
            crate::chart_renderer::rasterize_parsed_ooxml_chart_to_fb(
                och,
                &mut fb,
                fonts,
                cx0,
                cy0,
                (cx1 - cx0).max(160.0 * scale_px),
                (cy1 - cy0).max(120.0 * scale_px),
                scale_px,
                page_clip,
            );
        }
    }

    // Pass 9: Print Header & Footer (LibreOffice Calc parity: centered sheet name + "Page N")
    let hf_px = (10.0 * pt_to_px).clamp(8.0, 24.0) as f32;
    let expand_hf = |raw: &str| -> String {
        raw.replace("&P", &(tile.page_index_in_sheet + 1).to_string())
            .replace("&N", &tile.total_pages_in_sheet.to_string())
            .replace("&A", &tile.sheet_name)
            .replace("&F", "workbook.xlsx")
            .replace("&C", "")
            .replace("&L", "")
            .replace("&R", "")
            .trim()
            .to_owned()
    };

    let (hdr_text, ftr_text) = if let Some(ref hf) = header_footer {
        let h = hf.odd_header.as_deref().map(expand_hf).unwrap_or_default();
        let f = hf.odd_footer.as_deref().map(expand_hf).unwrap_or_default();
        (h, f)
    } else if opts.calc_default_header_footer {
        (
            tile.sheet_name.clone(),
            format!("Page {}", tile.page_index_in_sheet + 1),
        )
    } else {
        (String::new(), String::new())
    };

    if !hdr_text.is_empty() {
        let tw = fonts.measure_text_px(&hdr_text, "Liberation Sans", hf_px, false, false) as f64;
        let tx = (w_px as f64 - tw) * 0.5;
        let ty = tile.header_pt * pt_to_px + (hf_px as f64) * 0.9;
        draw_truetype_text_clipped(
            &mut fb,
            fonts,
            &hdr_text,
            "Liberation Sans",
            hf_px,
            false,
            false,
            false,
            false,
            tx as f32,
            ty as f32,
            0xFF00_0000,
            page_clip,
        );
    }
    if !ftr_text.is_empty() {
        let tw = fonts.measure_text_px(&ftr_text, "Liberation Sans", hf_px, false, false) as f64;
        let tx = (w_px as f64 - tw) * 0.5;
        let ty = (h_px as f64) - tile.footer_pt * pt_to_px;
        draw_truetype_text_clipped(
            &mut fb,
            fonts,
            &ftr_text,
            "Liberation Sans",
            hf_px,
            false,
            false,
            false,
            false,
            tx as f32,
            ty as f32,
            0xFF00_0000,
            page_clip,
        );
    }

    let _ = (grid_right, grid_bottom, CellSide::Top);
    Ok(fb)
}

#[allow(clippy::too_many_arguments)]
fn draw_aa_border_edge(
    fb: &mut RgbaFrameBuffer,
    style: PixelBorderStyle,
    color: u32,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    is_horiz: bool,
    scale_px: f64,
    clip: ClipRect,
) {
    match style {
        PixelBorderStyle::Thin => {
            stroke_line_aa(fb, x1, y1, x2, y2, (0.75 * scale_px).max(1.0), color, clip);
        }
        PixelBorderStyle::Medium => {
            stroke_line_aa(fb, x1, y1, x2, y2, (1.5 * scale_px).max(1.5), color, clip);
        }
        PixelBorderStyle::Thick => {
            stroke_line_aa(fb, x1, y1, x2, y2, (2.25 * scale_px).max(2.0), color, clip);
        }
        PixelBorderStyle::Dashed => {
            stroke_dashed_line_aa(
                fb,
                x1,
                y1,
                x2,
                y2,
                (0.9 * scale_px).max(1.0),
                4.0 * scale_px,
                2.5 * scale_px,
                color,
                clip,
            );
        }
        PixelBorderStyle::Dotted => {
            stroke_dashed_line_aa(
                fb,
                x1,
                y1,
                x2,
                y2,
                (0.9 * scale_px).max(1.0),
                1.5 * scale_px,
                1.8 * scale_px,
                color,
                clip,
            );
        }
        PixelBorderStyle::Double => {
            let w = (0.7 * scale_px).max(0.9);
            let off = (1.1 * scale_px).max(1.2);
            if is_horiz {
                stroke_line_aa(fb, x1, y1 - off, x2, y2 - off, w, color, clip);
                stroke_line_aa(fb, x1, y1 + off, x2, y2 + off, w, color, clip);
            } else {
                stroke_line_aa(fb, x1 - off, y1, x2 - off, y2, w, color, clip);
                stroke_line_aa(fb, x1 + off, y1, x2 + off, y2, w, color, clip);
            }
        }
    }
}

fn draw_cf_icon_aa(
    fb: &mut RgbaFrameBuffer,
    icon: &ResolvedCfIcon,
    cell_x: f64,
    cell_y: f64,
    cell_h: f64,
    scale_px: f64,
    clip: ClipRect,
) {
    let r = (4.2 * scale_px).min(cell_h * 0.34).max(2.5);
    let cx = cell_x + 3.0 * scale_px + r;
    let cy = cell_y + cell_h * 0.5;
    let color = icon.accent_argb;

    match icon.icon_set {
        IconSetKind::Arrows3
        | IconSetKind::Arrows3Gray
        | IconSetKind::Arrows4
        | IconSetKind::Arrows4Gray
        | IconSetKind::Arrows5
        | IconSetKind::Arrows5Gray => {
            if icon.icon_id == 0 {
                // Down arrow
                fill_triangle_aa(
                    fb,
                    (cx, cy + r),
                    (cx - r, cy - r * 0.4),
                    (cx + r, cy - r * 0.4),
                    color,
                    clip,
                );
            } else if icon.icon_id >= 2 {
                // Up arrow
                fill_triangle_aa(
                    fb,
                    (cx, cy - r),
                    (cx - r, cy + r * 0.4),
                    (cx + r, cy + r * 0.4),
                    color,
                    clip,
                );
            } else {
                // Right arrow
                fill_triangle_aa(
                    fb,
                    (cx + r, cy),
                    (cx - r * 0.5, cy - r * 0.8),
                    (cx - r * 0.5, cy + r * 0.8),
                    color,
                    clip,
                );
            }
        }
        IconSetKind::Triangles3 => {
            if icon.icon_id == 0 {
                fill_triangle_aa(
                    fb,
                    (cx, cy + r),
                    (cx - r, cy - r * 0.6),
                    (cx + r, cy - r * 0.6),
                    color,
                    clip,
                );
            } else if icon.icon_id == 1 {
                fill_rect_f64_aa(fb, cx - r, cy - r * 0.35, r * 2.0, r * 0.7, color, clip);
            } else {
                fill_triangle_aa(
                    fb,
                    (cx, cy - r),
                    (cx - r, cy + r * 0.6),
                    (cx + r, cy + r * 0.6),
                    color,
                    clip,
                );
            }
        }
        IconSetKind::Rating4 | IconSetKind::Rating5 => {
            let bars = if icon.icon_set == IconSetKind::Rating4 {
                4
            } else {
                5
            };
            let bw = (r * 2.0 / bars as f64).max(1.2);
            for b in 0..bars {
                let bh = (r * 2.0) * ((b + 1) as f64 / bars as f64);
                let col = if b <= icon.icon_id as usize {
                    color
                } else {
                    0xFFCB_D5E1
                };
                fill_rect_f64_aa(
                    fb,
                    cx - r + (b as f64) * bw,
                    cy + r - bh,
                    (bw - 0.5).max(1.0),
                    bh,
                    col,
                    clip,
                );
            }
        }
        IconSetKind::Boxes5 => {
            let pts = [
                (cx - r, cy - r),
                (cx + r, cy - r),
                (cx + r, cy + r),
                (cx - r, cy + r),
            ];
            fill_polygon_aa(fb, &pts, color, clip);
        }
        _ => {
            fill_circle_aa(fb, cx, cy, r, color, clip);
        }
    }
}

impl WorkbookEngine {
    /// Renders a worksheet to one or more print-paginated TrueType anti-aliased RGBA pages.
    pub fn render_sheet_pages(
        &mut self,
        sheet: impl IntoSheetSelector,
        fonts: &mut FontRegistry,
        opts: &RenderPageOptions,
    ) -> Result<Vec<RenderedSheetPage>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let tiles = plan_sheet_pages(self, sid, opts)?;
        let mut pages = Vec::with_capacity(tiles.len());
        for tile in tiles {
            let framebuffer = render_sheet_page_to_fb(self, &tile, fonts, opts)?;
            pages.push(RenderedSheetPage { tile, framebuffer });
        }
        Ok(pages)
    }

    /// Renders all visible worksheets in the workbook into a flat sequence of print pages.
    pub fn render_workbook_pages(
        &mut self,
        fonts: &mut FontRegistry,
        opts: &RenderPageOptions,
    ) -> Result<Vec<RenderedSheetPage>, EngineError> {
        let count = self.sheet_count();
        let mut all_pages = Vec::new();
        for i in 0..count {
            let sid = SheetId(i as u16);
            if let Some(sh) = self.sheet_ref(sid) {
                if sh.visibility != xlsx6_grid::SheetVisibility::Visible {
                    continue;
                }
            }
            let pages = self.render_sheet_pages(sid, fonts, opts)?;
            all_pages.extend(pages);
        }
        Ok(all_pages)
    }
}
