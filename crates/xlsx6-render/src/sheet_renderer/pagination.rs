use crate::chart_renderer::extract_ooxml_charts_from_parts;
use crate::ooxml_drawing_io::{extract_sheet_drawings_from_parts, DrawingAnchorKind};
use crate::pixel_rasterizer::RgbaFrameBuffer;
use xlsx6_edit::{EngineError, WorkbookEngine};
use xlsx6_grid::{CellRect, PageOrientation, SheetId};

/// Configuration for print-page / visual spreadsheet rendering.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RenderPageOptions {
    /// Target rasterization DPI (e.g., `144.0` matches `pdftoppm -r 144` / 2x PDF points; `96.0` = 1x screen).
    pub dpi: f64,
    /// Override print gridlines (`None` uses worksheet `show_grid_lines` / reference print default `false` unless styled).
    pub print_gridlines: Option<bool>,
    /// Show A/B/C & 1/2/3 print row/col headers.
    pub print_headings: bool,
    /// Render reference-compatible default header (centered sheet name) & footer (`Page N`) when `header_footer` is unset.
    pub calc_default_header_footer: bool,
    /// Render formulas instead of calculated values.
    pub show_formulas: bool,
    /// Maximum number of pages to render per sheet (Fail-Closed DoS guard).
    pub max_pages_per_sheet: usize,
    /// Optional explicit cell rectangle override (defaults to populated sheet extent).
    pub rect_override: Option<CellRect>,
}

impl RenderPageOptions {
    /// Returns default print-page rendering options (`144.0` DPI).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets target rasterization DPI.
    pub fn with_dpi(mut self, dpi: f64) -> Self {
        self.dpi = dpi;
        self
    }

    /// Overrides worksheet gridline visibility during print rendering.
    pub fn with_print_gridlines(mut self, print_gridlines: Option<bool>) -> Self {
        self.print_gridlines = print_gridlines;
        self
    }

    /// Enables or disables A/B/C column and 1/2/3 row headings.
    pub fn with_print_headings(mut self, print_headings: bool) -> Self {
        self.print_headings = print_headings;
        self
    }

    /// Enables or disables default header/footer fallback rendering.
    pub fn with_calc_default_header_footer(mut self, enabled: bool) -> Self {
        self.calc_default_header_footer = enabled;
        self
    }

    /// Controls whether raw formulas are rendered instead of calculated values.
    pub fn with_show_formulas(mut self, show_formulas: bool) -> Self {
        self.show_formulas = show_formulas;
        self
    }

    /// Caps the maximum number of pages rendered per worksheet.
    pub fn with_max_pages_per_sheet(mut self, max_pages: usize) -> Self {
        self.max_pages_per_sheet = max_pages;
        self
    }

    /// Overrides the rendered cell rectangle instead of using populated extent.
    pub fn with_rect_override(mut self, rect: Option<CellRect>) -> Self {
        self.rect_override = rect;
        self
    }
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

/// Converts OOXML column width (in character units) to typographic points matching the headless reference spreadsheet engine.
///
/// the headless reference spreadsheet engine scales spreadsheet OOXML `<col width="W">` by the default font's digit `'0'` advance
/// width (`~6.105 pt/char` for 11pt Liberation Sans / Calibri -> `8.14 px/char` at 96 DPI) snapped
/// to 96-DPI pixel quanta (`0.75 pt`).
#[inline]
pub fn col_width_chars_to_pt(chars: f64) -> f64 {
    col_width_chars_to_pt_with_mdw(chars, 8.136)
}

/// Converts OOXML column width (in character units) to typographic points using the workbook's
/// Normal-style font Maximum Digit Width (`px_per_char` at 96 DPI), snapped to 96-DPI pixel quanta.
#[inline]
pub fn col_width_chars_to_pt_with_mdw(chars: f64, px_per_char: f64) -> f64 {
    if chars <= 0.0 {
        return 0.0;
    }
    let px96 = (chars * px_per_char).round().max(1.0);
    px96 * 0.75
}

/// Estimates the headless reference engine's 96-DPI pixels-per-character column width multiplier from the
/// workbook's Normal style font (`StyleId(0)`).
pub fn normal_font_px_per_char(eng: &WorkbookEngine) -> f64 {
    let Some(st) = eng.styles_registry().resolve_style(xlsx6_grid::StyleId(0)) else {
        return 8.136;
    };
    let name_lower = st.font.name.to_ascii_lowercase();
    let pt = (st.font.size_half_pt as f64 * 0.5).clamp(8.0, 16.0);
    if name_lower.contains("aptos")
        || name_lower.contains("narrow")
        || name_lower.contains("dengxian")
        || name_lower.contains("simsun")
        || name_lower.contains("microsoft yahei")
        || st.font.name.chars().any(|c| c as u32 > 0x2E80)
    {
        // the headless reference spreadsheet engine maps Aptos Narrow & CJK fallback normal styles to ~7.455 px/char at 96 DPI
        return 7.455;
    }
    if name_lower.contains("calibri") || name_lower.contains("carlito") {
        return (pt * (96.0 / 72.0) * 0.508).clamp(6.8, 10.0);
    }
    // Liberation Sans / Arial / Helvetica / standard Western sans (`11pt` => `8.136 px/char`)
    (pt * (96.0 / 72.0) * 0.5547).clamp(6.8, 12.0)
}

/// Snaps worksheet row height in points to the headless reference engine's 96-DPI integer pixel quantum (`floor(pt * 4/3) * 0.75`).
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
    /// Cumulative unscaled sheet-space X origin (in points) of this page's first column.
    pub sheet_origin_x_pt: f64,
    /// Cumulative unscaled sheet-space Y origin (in points) of this page's first row.
    pub sheet_origin_y_pt: f64,
    /// Full sheet-space column positions `(1-based col, start_x_pt, width_pt)` for cross-page drawings/charts.
    pub all_col_spans_pt: Vec<(u16, f64, f64)>,
    /// Full sheet-space row positions `(1-based row, start_y_pt, height_pt)` for cross-page drawings/charts.
    pub all_row_spans_pt: Vec<(u32, f64, f64)>,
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

    let ooxml_charts: Vec<_> = extract_ooxml_charts_from_parts(eng.preserved_parts())
        .into_iter()
        .filter(|och| och.sheet_index == sid.0 as usize)
        .collect();
    let prog_charts: Vec<_> = eng
        .charts_for_sheet(sid)
        .into_iter()
        .filter(|ch| {
            let expected = format!("xl/charts/{}.xml", ch.id);
            !eng.preserved_parts()
                .keys()
                .any(|k| k.eq_ignore_ascii_case(&expected))
        })
        .collect();
    let sheet_drawings = extract_sheet_drawings_from_parts(eng.preserved_parts(), sid.0 as usize);

    let mut rect = if let Some(ov) = opts.rect_override {
        ov
    } else {
        // Trim styled-but-empty trailing template rows/columns (matches the headless reference spreadsheet engine print bounds)
        let mut max_r = 0u32;
        let mut max_c = 0u16;
        let mut max_content_r = 0u32;
        let mut border_only_cells: Vec<(u32, u16)> = Vec::new();
        if let Some(ext) = sheet.extent() {
            for (addr, cell) in
                sheet.iter_populated_in_rect(ext.min_row, ext.min_col, ext.max_row, ext.max_col)
            {
                let has_content = !cell.value.is_blank() || cell.raw_formula.is_some();
                if has_content {
                    max_r = max_r.max(addr.row);
                    max_c = max_c.max(addr.col);
                    max_content_r = max_content_r.max(addr.row);
                } else if cell.style.0 != 0 {
                    if let Some(st) = eng.styles_registry().resolve_style(cell.style) {
                        if !matches!(st.fill, xlsx6_grid::FillSpec::None) {
                            max_r = max_r.max(addr.row);
                            max_c = max_c.max(addr.col);
                        } else if st.border.top.kind.is_some()
                            || st.border.bottom.kind.is_some()
                            || st.border.left.kind.is_some()
                            || st.border.right.kind.is_some()
                        {
                            border_only_cells.push((addr.row, addr.col));
                        }
                    }
                }
            }
        }
        // Include empty border-only cells only when contiguous with content (<= 32 rows past last content)
        // or when the worksheet has no text/value cells at all (pure blank form template).
        let border_row_limit = if max_content_r == 0 {
            u32::MAX
        } else {
            max_content_r.saturating_add(32)
        };
        for (br, bc) in border_only_cells {
            if br <= border_row_limit {
                max_r = max_r.max(br);
                max_c = max_c.max(bc);
            }
        }
        for och in &ooxml_charts {
            let (end_r, end_c) = if let Some((cx_emu, cy_emu)) = och.anchor_ext_emu {
                let w_pt = (cx_emu as f64) / 12_700.0;
                let h_pt = (cy_emu as f64) / 12_700.0;
                let span_c = (w_pt / 48.0).ceil().max(1.0) as u16;
                let span_r = (h_pt / 15.0).ceil().max(1.0) as u32;
                (
                    och.anchor_from.0.saturating_add(span_r),
                    och.anchor_from.1.saturating_add(span_c),
                )
            } else {
                (
                    och.anchor_to
                        .0
                        .saturating_add(u32::from(och.anchor_to_off_emu.0 > 0)),
                    och.anchor_to
                        .1
                        .saturating_add(u16::from(och.anchor_to_off_emu.1 > 0)),
                )
            };
            max_r = max_r.max(end_r);
            max_c = max_c.max(end_c);
        }
        for ch in &prog_charts {
            max_r = max_r.max(ch.anchor_rect.max_row);
            max_c = max_c.max(ch.anchor_rect.max_col);
        }
        for dr in &sheet_drawings {
            match &dr.anchor {
                DrawingAnchorKind::TwoCell { from, to } => {
                    max_r = max_r.max(from.row.max(to.row).saturating_add(1));
                    max_c = max_c.max(from.col.max(to.col).saturating_add(1));
                }
                DrawingAnchorKind::OneCell { from, .. } => {
                    max_r = max_r.max(from.row.saturating_add(2));
                    max_c = max_c.max(from.col.saturating_add(2));
                }
                DrawingAnchorKind::Absolute { .. } => {
                    max_r = max_r.max(1);
                    max_c = max_c.max(1);
                }
            }
        }
        if max_r == 0 || max_c == 0 {
            return Ok(Vec::new());
        }
        CellRect {
            min_row: 1,
            min_col: 1,
            max_row: max_r,
            max_col: max_c,
        }
    };
    let _ = &mut rect;

    let ps = sheet.page_setup;
    let orientation = ps
        .map(|p| p.orientation)
        .unwrap_or(PageOrientation::Portrait);
    // ECMA-376 §18.3.1.64: omitted paperSize on <pageSetup> decodes as US Letter (1);
    // explicit paperSize="0" or absent <pageSetup> defaults to A4 (9) matching the headless reference engine.
    let paper_code = match ps {
        Some(p) => {
            if p.paper_size == 0 {
                9
            } else {
                p.paper_size
            }
        }
        None => 9,
    };
    let (page_w_pt, page_h_pt) = paper_size_pt(paper_code, orientation);

    let m = sheet.page_margins;
    let margin_left_pt = m.left * 72.0;
    let margin_right_pt = m.right * 72.0;
    let margin_top_pt = m.top * 72.0;
    let margin_bottom_pt = m.bottom * 72.0;
    let header_pt = m.header * 72.0;
    let footer_pt = m.footer * 72.0;

    let (_, po_headings, _, _) = sheet.print_options_flags();
    let eff_headings = opts.print_headings || po_headings;
    let head_reserve_w = if eff_headings { 28.5 } else { 0.0 };
    let head_reserve_h = if eff_headings { 12.75 } else { 0.0 };

    let printable_w = (page_w_pt - margin_left_pt - margin_right_pt - head_reserve_w).max(72.0);
    let printable_h = (page_h_pt - margin_top_pt - margin_bottom_pt - head_reserve_h).max(72.0);

    // Collect visible column widths & row heights in points
    let px_per_char = normal_font_px_per_char(eng);
    let mut all_cols: Vec<(u16, f64)> = Vec::new();
    let default_cw = sheet
        .default_col_width
        .unwrap_or(if sheet.base_col_width > 0 {
            (sheet.base_col_width as f64) + 0.71
        } else {
            8.43
        });
    for c in rect.min_col..=rect.max_col {
        let col_spec = sheet
            .col_widths
            .iter()
            .find(|cw| c >= cw.min_col && c <= cw.max_col);
        if col_spec.map(|cw| cw.hidden).unwrap_or(false) {
            continue;
        }
        let chars = col_spec
            .and_then(|cw| if cw.width > 0.0 { Some(cw.width) } else { None })
            .unwrap_or(default_cw);
        all_cols.push((c, col_width_chars_to_pt_with_mdw(chars, px_per_char)));
    }
    if all_cols.is_empty() {
        all_cols.push((1, col_width_chars_to_pt_with_mdw(default_cw, px_per_char)));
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
            .filter(|&v| v > 0.0)
            .unwrap_or(sheet.default_row_height)
            .max(1.0);
        all_rows.push((r, snap_row_height_pt(h)));
    }
    if all_rows.is_empty() {
        all_rows.push((1, sheet.default_row_height.max(12.0)));
    }

    let mut all_col_spans_pt = Vec::with_capacity(all_cols.len());
    let mut col_acc_pt = 0.0;
    for &(c, w) in &all_cols {
        all_col_spans_pt.push((c, col_acc_pt, w));
        col_acc_pt += w;
    }
    let mut all_row_spans_pt = Vec::with_capacity(all_rows.len());
    let mut row_acc_pt = 0.0;
    for &(r, h) in &all_rows {
        all_row_spans_pt.push((r, row_acc_pt, h));
        row_acc_pt += h;
    }

    let total_grid_w: f64 = col_acc_pt;
    let total_grid_h: f64 = row_acc_pt;

    // Compute uniform print scale (handling fitToPage / fitToWidth / fitToHeight or explicit scale%)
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
        } else if let Some(sc_pct) = sheet.page_scale_pct {
            scale = (sc_pct as f64 / 100.0).clamp(0.10, 4.0);
        }
    } else if let Some(sc_pct) = sheet.page_scale_pct {
        scale = (sc_pct as f64 / 100.0).clamp(0.10, 4.0);
    }

    let eff_w = printable_w / scale;
    let eff_h = printable_h / scale;

    // Partition columns & rows into page bands (down-then-over order matching reference print default)
    let col_bands = partition_axis(&all_cols, eff_w);
    let row_bands = partition_axis_u32(&all_rows, eff_h);

    let mut col_band_origins = Vec::with_capacity(col_bands.len());
    let mut acc_x = 0.0;
    for cb in &col_bands {
        col_band_origins.push(acc_x);
        acc_x += cb.iter().map(|&(_, w)| w).sum::<f64>();
    }
    let mut row_band_origins = Vec::with_capacity(row_bands.len());
    let mut acc_y = 0.0;
    for rb in &row_bands {
        row_band_origins.push(acc_y);
        acc_y += rb.iter().map(|&(_, h)| h).sum::<f64>();
    }

    let mut tiles = Vec::new();
    for (ci, cb) in col_bands.iter().enumerate() {
        for (ri, rb) in row_bands.iter().enumerate() {
            if tiles.len() >= opts.max_pages_per_sheet {
                break;
            }
            let min_c = cb.first().map(|x| x.0).unwrap_or(1);
            let max_c = cb.last().map(|x| x.0).unwrap_or(1);
            let min_r = rb.first().map(|x| x.0).unwrap_or(1);
            let max_r = rb.last().map(|x| x.0).unwrap_or(1);
            let tile_rect = CellRect {
                min_row: min_r,
                min_col: min_c,
                max_row: max_r,
                max_col: max_c,
            };
            // Skip completely blank tiles (no values, no visual fills/borders, no overlapping charts)
            if opts.rect_override.is_none() {
                let mut has_ink = false;
                for (_, cell) in sheet.iter_populated_in_rect(min_r, min_c, max_r, max_c) {
                    if !cell.value.is_blank() || cell.raw_formula.is_some() {
                        has_ink = true;
                        break;
                    }
                    if cell.style.0 != 0 {
                        if let Some(st) = eng.styles_registry().resolve_style(cell.style) {
                            if !matches!(st.fill, xlsx6_grid::FillSpec::None)
                                || st.border.top.kind.is_some()
                                || st.border.bottom.kind.is_some()
                                || st.border.left.kind.is_some()
                                || st.border.right.kind.is_some()
                            {
                                has_ink = true;
                                break;
                            }
                        }
                    }
                }
                if !has_ink {
                    for och in &ooxml_charts {
                        let ch_r1 = och.anchor_from.0.max(1);
                        let ch_c1 = och.anchor_from.1.max(1);
                        let ch_r2 = och
                            .anchor_to
                            .0
                            .saturating_add(u32::from(och.anchor_to_off_emu.0 > 0));
                        let ch_c2 = och
                            .anchor_to
                            .1
                            .saturating_add(u16::from(och.anchor_to_off_emu.1 > 0));
                        if ch_r1 <= max_r && ch_r2 >= min_r && ch_c1 <= max_c && ch_c2 >= min_c {
                            has_ink = true;
                            break;
                        }
                    }
                }
                if !has_ink {
                    for ch in &prog_charts {
                        if ch.anchor_rect.min_row <= max_r
                            && ch.anchor_rect.max_row >= min_r
                            && ch.anchor_rect.min_col <= max_c
                            && ch.anchor_rect.max_col >= min_c
                        {
                            has_ink = true;
                            break;
                        }
                    }
                }
                if !has_ink {
                    for dr in &sheet_drawings {
                        let (dr1, dc1, dr2, dc2) = match &dr.anchor {
                            DrawingAnchorKind::TwoCell { from, to } => (
                                from.row.saturating_add(1),
                                from.col.saturating_add(1),
                                to.row.saturating_add(1),
                                to.col.saturating_add(1),
                            ),
                            DrawingAnchorKind::OneCell { from, .. } => (
                                from.row.saturating_add(1),
                                from.col.saturating_add(1),
                                from.row.saturating_add(2),
                                from.col.saturating_add(2),
                            ),
                            DrawingAnchorKind::Absolute { .. } => (1, 1, max_r, max_c),
                        };
                        if dr1 <= max_r && dr2 >= min_r && dc1 <= max_c && dc2 >= min_c {
                            has_ink = true;
                            break;
                        }
                    }
                }
                if !has_ink {
                    continue;
                }
            }
            tiles.push(PageLayoutTile {
                sheet_id: sid,
                sheet_name: sheet.name.clone(),
                page_index_in_sheet: tiles.len(),
                total_pages_in_sheet: 1,
                page_width_pt: page_w_pt,
                page_height_pt: page_h_pt,
                margin_left_pt,
                margin_right_pt,
                margin_top_pt,
                margin_bottom_pt,
                header_pt,
                footer_pt,
                scale,
                sheet_origin_x_pt: col_band_origins[ci],
                sheet_origin_y_pt: row_band_origins[ri],
                all_col_spans_pt: all_col_spans_pt.clone(),
                all_row_spans_pt: all_row_spans_pt.clone(),
                cols: cb.clone(),
                rows: rb.clone(),
                rect: tile_rect,
            });
        }
    }
    let total_pages = tiles.len().max(1);
    for (idx, t) in tiles.iter_mut().enumerate() {
        t.page_index_in_sheet = idx;
        t.total_pages_in_sheet = total_pages;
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
