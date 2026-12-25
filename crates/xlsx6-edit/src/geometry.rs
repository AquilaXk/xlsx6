use xlsx6_grid::{CellAddr, CellRect, PaneState, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Default maximum digit width (MDW) in pixels at 96 DPI for spreadsheet column-width conversion.
pub const DEFAULT_MDW_PX_96DPI: f64 = 7.0;
/// Default horizontal cell padding in pixels used when converting spreadsheet character widths.
pub const DEFAULT_CELL_PADDING_PX: f64 = 5.0;

/// Axis-aligned rectangle in viewport or sheet pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl PixelRect {
    /// Returns `true` if pixel coordinate `(px, py)` lies inside this half-open rectangle.
    pub fn contains_point(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < (self.x + self.width) && py >= self.y && py < (self.y + self.height)
    }
}

/// Semantic UI element identified by a viewport hit-test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTestRegion {
    CornerSelectAll,
    ColumnHeader(u16),
    ColumnResizeHandle(u16),
    RowHeader(u32),
    RowResizeHandle(u32),
    GridCell {
        addr: CellAddr,
        merged_master: Option<CellRect>,
        in_frozen_rows: bool,
        in_frozen_cols: bool,
    },
    AutoFilterDropdownButton {
        col: u16,
        header_row: u32,
    },
    OutOfBounds,
}

/// Rendering metrics (DPI, zoom, header sizes, and resize tolerances) for sheet viewport geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportConfig {
    pub dpi: f64,
    pub zoom_pct: u16,
    pub row_header_width_px: f64,
    pub col_header_height_px: f64,
    pub resize_grab_tolerance_px: f64,
}

impl Default for ViewportConfig {
    fn default() -> Self {
        Self {
            dpi: 96.0,
            zoom_pct: 100,
            row_header_width_px: 46.0,
            col_header_height_px: 24.0,
            resize_grab_tolerance_px: 4.0,
        }
    }
}

/// Precomputed prefix-sum pixel layout for fast hit-testing, scrolling, and visibility queries on a sheet.
#[derive(Debug, Clone)]
pub struct SheetGeometry {
    pub sheet_id: SheetId,
    pub config: ViewportConfig,
    pub frozen_rows: u32,
    pub frozen_cols: u16,
    pub frozen_width_px: f64,
    pub frozen_height_px: f64,
    col_x_prefix: Vec<f64>,
    row_y_prefix: Vec<f64>,
    merges: Vec<CellRect>,
    autofilter_header: Option<(u32, u16, u16)>,
}

/// Converts spreadsheet character-unit column width (`width`) to screen pixels using ECMA-376 MDW formula.
pub fn col_width_chars_to_px(width_chars: f64, mdw_px: f64, scale: f64) -> f64 {
    if width_chars <= 0.0 {
        return 0.0;
    }
    let raw_px = if width_chars < 1.0 {
        (width_chars * (mdw_px + DEFAULT_CELL_PADDING_PX)).round()
    } else {
        ((width_chars * mdw_px + DEFAULT_CELL_PADDING_PX).floor()).max(1.0)
    };
    (raw_px * scale).round()
}

/// Converts screen pixels back to spreadsheet character-unit column width (`width`).
pub fn px_to_col_width_chars(px: f64, mdw_px: f64, scale: f64) -> f64 {
    if px <= 0.0 || scale <= 0.0 {
        return 0.0;
    }
    let unscaled = px / scale;
    if unscaled <= mdw_px + DEFAULT_CELL_PADDING_PX {
        (unscaled / (mdw_px + DEFAULT_CELL_PADDING_PX)).max(0.0)
    } else {
        (((unscaled - DEFAULT_CELL_PADDING_PX) / mdw_px) * 256.0).round() / 256.0
    }
}

/// Converts a row height in typographic points to scaled pixels at the given DPI.
pub fn row_height_pt_to_px(height_pt: f64, dpi: f64, scale: f64) -> f64 {
    if height_pt <= 0.0 {
        return 0.0;
    }
    ((height_pt * dpi / 72.0) * scale).round().max(1.0)
}

impl SheetGeometry {
    /// Returns the number of columns indexed in this geometry table.
    #[inline]
    pub fn max_indexed_cols(&self) -> u16 {
        (self.col_x_prefix.len().saturating_sub(1)) as u16
    }

    /// Returns the number of rows indexed in this geometry table.
    #[inline]
    pub fn max_indexed_rows(&self) -> u32 {
        (self.row_y_prefix.len().saturating_sub(1)) as u32
    }

    /// Returns the `(start_x, end_x)` pixel span of 1-based column `col` in sheet space.
    pub fn col_x_span(&self, col: u16) -> (f64, f64) {
        let idx = (col.saturating_sub(1) as usize).min(self.col_x_prefix.len().saturating_sub(2));
        let x0 = self.col_x_prefix[idx];
        let x1 = self.col_x_prefix[idx + 1];
        (x0, (x1 - x0).max(0.0))
    }

    /// Returns the `(start_y, end_y)` pixel span of 1-based row `row` in sheet space.
    pub fn row_y_span(&self, row: u32) -> (f64, f64) {
        let idx = (row.saturating_sub(1) as usize).min(self.row_y_prefix.len().saturating_sub(2));
        let y0 = self.row_y_prefix[idx];
        let y1 = self.row_y_prefix[idx + 1];
        (y0, (y1 - y0).max(0.0))
    }

    /// Returns the sheet-space `PixelRect` of `addr`, expanding to its enclosing merge if merged.
    pub fn cell_sheet_rect_px(&self, addr: CellAddr) -> PixelRect {
        if let Some(&m) = self.merges.iter().find(|m| m.contains(addr)) {
            let (x0, _) = self.col_x_span(m.min_col);
            let (x_end, w_end) = self.col_x_span(m.max_col);
            let (y0, _) = self.row_y_span(m.min_row);
            let (y_end, h_end) = self.row_y_span(m.max_row);
            return PixelRect {
                x: x0,
                y: y0,
                width: (x_end + w_end - x0).max(0.0),
                height: (y_end + h_end - y0).max(0.0),
            };
        }
        let (x, w) = self.col_x_span(addr.col);
        let (y, h) = self.row_y_span(addr.row);
        PixelRect {
            x,
            y,
            width: w,
            height: h,
        }
    }

    fn binary_search_col(&self, sheet_x: f64) -> Option<u16> {
        if sheet_x < 0.0 || self.col_x_prefix.len() < 2 {
            return None;
        }
        let max_x = match self.col_x_prefix.last() {
            Some(&v) => v,
            None => return None,
        };
        if sheet_x >= max_x {
            return None;
        }
        let pos = self
            .col_x_prefix
            .partition_point(|&offset| offset <= sheet_x);
        if pos == 0 {
            Some(1)
        } else {
            Some((pos as u16).min(self.max_indexed_cols()))
        }
    }

    fn binary_search_row(&self, sheet_y: f64) -> Option<u32> {
        if sheet_y < 0.0 || self.row_y_prefix.len() < 2 {
            return None;
        }
        let max_y = match self.row_y_prefix.last() {
            Some(&v) => v,
            None => return None,
        };
        if sheet_y >= max_y {
            return None;
        }
        let pos = self
            .row_y_prefix
            .partition_point(|&offset| offset <= sheet_y);
        if pos == 0 {
            Some(1)
        } else {
            Some((pos as u32).min(self.max_indexed_rows()))
        }
    }

    /// Resolves which `HitTestRegion` lies under `(viewport_x, viewport_y)` at the given scroll offset.
    pub fn hit_test_viewport(
        &self,
        viewport_x: f64,
        viewport_y: f64,
        scroll_x: f64,
        scroll_y: f64,
    ) -> HitTestRegion {
        if viewport_x < 0.0 || viewport_y < 0.0 {
            return HitTestRegion::OutOfBounds;
        }
        let hdr_w = if self.config.row_header_width_px > 0.0 {
            self.config.row_header_width_px
        } else {
            0.0
        };
        let hdr_h = if self.config.col_header_height_px > 0.0 {
            self.config.col_header_height_px
        } else {
            0.0
        };

        if viewport_x < hdr_w && viewport_y < hdr_h {
            return HitTestRegion::CornerSelectAll;
        }

        let in_frozen_cols = self.frozen_cols > 0 && (viewport_x - hdr_w) < self.frozen_width_px;
        let in_frozen_rows = self.frozen_rows > 0 && (viewport_y - hdr_h) < self.frozen_height_px;

        let sheet_x = if in_frozen_cols {
            viewport_x - hdr_w
        } else {
            (viewport_x - hdr_w) + scroll_x.max(0.0)
        };
        let sheet_y = if in_frozen_rows {
            viewport_y - hdr_h
        } else {
            (viewport_y - hdr_h) + scroll_y.max(0.0)
        };

        if viewport_y < hdr_h {
            if let Some(col) = self.binary_search_col(sheet_x) {
                let (cx, cw) = self.col_x_span(col);
                if ((cx + cw) - sheet_x).abs() <= self.config.resize_grab_tolerance_px {
                    return HitTestRegion::ColumnResizeHandle(col);
                }
                return HitTestRegion::ColumnHeader(col);
            }
            return HitTestRegion::OutOfBounds;
        }

        if viewport_x < hdr_w {
            if let Some(row) = self.binary_search_row(sheet_y) {
                let (ry, rh) = self.row_y_span(row);
                if ((ry + rh) - sheet_y).abs() <= self.config.resize_grab_tolerance_px {
                    return HitTestRegion::RowResizeHandle(row);
                }
                return HitTestRegion::RowHeader(row);
            }
            return HitTestRegion::OutOfBounds;
        }

        let col = match self.binary_search_col(sheet_x) {
            Some(c) => c,
            None => return HitTestRegion::OutOfBounds,
        };
        let row = match self.binary_search_row(sheet_y) {
            Some(r) => r,
            None => return HitTestRegion::OutOfBounds,
        };
        let addr = CellAddr { row, col };

        if let Some((af_row, af_c0, af_c1)) = self.autofilter_header {
            if row == af_row && col >= af_c0 && col <= af_c1 {
                let (cx, cw) = self.col_x_span(col);
                let (ry, rh) = self.row_y_span(row);
                let btn_size = 16.0_f64.min(cw * 0.5).min(rh);
                if sheet_x >= (cx + cw - btn_size) && sheet_y >= (ry + rh - btn_size) {
                    return HitTestRegion::AutoFilterDropdownButton {
                        col,
                        header_row: af_row,
                    };
                }
            }
        }

        let merged_master = self.merges.iter().find(|m| m.contains(addr)).copied();
        HitTestRegion::GridCell {
            addr,
            merged_master,
            in_frozen_rows,
            in_frozen_cols,
        }
    }

    /// Returns the `CellRect` of scrollable cells intersecting the visible viewport rectangle.
    pub fn visible_scrollable_cell_window(
        &self,
        scroll_x: f64,
        scroll_y: f64,
        viewport_width_px: f64,
        viewport_height_px: f64,
    ) -> Option<CellRect> {
        let grid_w =
            (viewport_width_px - self.config.row_header_width_px - self.frozen_width_px).max(1.0);
        let grid_h =
            (viewport_height_px - self.config.col_header_height_px - self.frozen_height_px)
                .max(1.0);
        let x0 = self.frozen_width_px + scroll_x.max(0.0);
        let y0 = self.frozen_height_px + scroll_y.max(0.0);
        let c0 = self.binary_search_col(x0)?;
        let r0 = self.binary_search_row(y0)?;
        let c1 = self
            .binary_search_col(x0 + grid_w)
            .unwrap_or_else(|| self.max_indexed_cols())
            .max(c0);
        let r1 = self
            .binary_search_row(y0 + grid_h)
            .unwrap_or_else(|| self.max_indexed_rows())
            .max(r0);
        Some(CellRect {
            min_row: r0,
            min_col: c0,
            max_row: r1,
            max_col: c1,
        })
    }

    /// Computes the minimal `(scroll_x, scroll_y)` adjustment required to bring `addr` into the viewport.
    pub fn scroll_offset_to_reveal_cell(
        &self,
        addr: CellAddr,
        cur_scroll_x: f64,
        cur_scroll_y: f64,
        viewport_width_px: f64,
        viewport_height_px: f64,
    ) -> (f64, f64) {
        let rect = self.cell_sheet_rect_px(addr);
        let mut next_sx = cur_scroll_x.max(0.0);
        let mut next_sy = cur_scroll_y.max(0.0);

        if addr.col > self.frozen_cols {
            let vis_w =
                (viewport_width_px - self.config.row_header_width_px - self.frozen_width_px)
                    .max(1.0);
            let rel_left = rect.x - self.frozen_width_px;
            let rel_right = rel_left + rect.width;
            if rel_left < next_sx {
                next_sx = rel_left.max(0.0);
            } else if rel_right > next_sx + vis_w {
                next_sx = (rel_right - vis_w).max(0.0);
            }
        }

        if addr.row > self.frozen_rows {
            let vis_h =
                (viewport_height_px - self.config.col_header_height_px - self.frozen_height_px)
                    .max(1.0);
            let rel_top = rect.y - self.frozen_height_px;
            let rel_bot = rel_top + rect.height;
            if rel_top < next_sy {
                next_sy = rel_top.max(0.0);
            } else if rel_bot > next_sy + vis_h {
                next_sy = (rel_bot - vis_h).max(0.0);
            }
        }

        (next_sx, next_sy)
    }
}

fn display_visual_char_units(text: &str) -> f64 {
    let mut max_line = 0.0_f64;
    for line in text.split('\n') {
        let units: f64 = line
            .chars()
            .map(|ch| {
                let u = ch as u32;
                if (0x1100..=0x11FF).contains(&u)
                    || (0x2E80..=0x9FFF).contains(&u)
                    || (0xAC00..=0xD7AF).contains(&u)
                    || (0xFF01..=0xFF60).contains(&u)
                {
                    1.85
                } else {
                    1.0
                }
            })
            .sum();
        if units > max_line {
            max_line = units;
        }
    }
    max_line
}

impl WorkbookEngine {
    /// Builds a prefix-sum `SheetGeometry` for `sheet` covering `bound_rows` by `bound_cols`.
    pub fn build_sheet_geometry(
        &self,
        sheet: impl IntoSheetSelector,
        mut config: ViewportConfig,
        bound_rows: u32,
        bound_cols: u16,
    ) -> Result<SheetGeometry, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        if let Some(zs) = sh.sheet_view.zoom_scale {
            if config.zoom_pct == 100 {
                config.zoom_pct = zs;
            }
        }
        if !sh.sheet_view.show_row_col_headers {
            config.row_header_width_px = 0.0;
            config.col_header_height_px = 0.0;
        }

        let zoom_scale = (config.zoom_pct.clamp(10, 400) as f64) / 100.0;
        let dpi_scale = (config.dpi / 96.0) * zoom_scale;

        let ext_opt = sh.extent();
        let max_c = bound_cols
            .max(ext_opt.map(|e| e.max_col + 8).unwrap_or(32))
            .min(EXCEL_MAX_COLS);
        let max_r = bound_rows
            .max(ext_opt.map(|e| e.max_row + 32).unwrap_or(128))
            .min(EXCEL_MAX_ROWS);

        let def_w = sh.default_col_width.unwrap_or(8.43);
        let mut col_x_prefix = Vec::with_capacity((max_c as usize) + 1);
        let mut cur_x = 0.0;
        col_x_prefix.push(0.0);
        for c in 1..=max_c {
            let px = match sh
                .col_widths
                .iter()
                .find(|sp| c >= sp.min_col && c <= sp.max_col)
            {
                Some(sp) if sp.hidden => 0.0,
                Some(sp) => col_width_chars_to_px(sp.width, DEFAULT_MDW_PX_96DPI, dpi_scale),
                None => col_width_chars_to_px(def_w, DEFAULT_MDW_PX_96DPI, dpi_scale),
            };
            cur_x += px;
            col_x_prefix.push(cur_x);
        }

        let mut row_y_prefix = Vec::with_capacity((max_r as usize) + 1);
        let mut cur_y = 0.0;
        row_y_prefix.push(0.0);
        for r in 1..=max_r {
            let px = if sh.is_row_hidden(r) {
                0.0
            } else {
                let pt = sh
                    .row_props
                    .get(&r)
                    .and_then(|p| p.height)
                    .unwrap_or(sh.default_row_height);
                row_height_pt_to_px(pt, config.dpi, zoom_scale)
            };
            cur_y += px;
            row_y_prefix.push(cur_y);
        }

        let (frozen_rows, frozen_cols) = match sh.sheet_view.pane {
            Some(p) if matches!(p.state, PaneState::Frozen | PaneState::FrozenSplit) => (
                (p.y_split.round() as u32).min(max_r),
                (p.x_split.round() as u16).min(max_c),
            ),
            _ => match sh.freeze_pane {
                Some(fp) => (fp.y_split.min(max_r), fp.x_split.min(max_c)),
                None => (0, 0),
            },
        };

        let frozen_width_px = col_x_prefix[frozen_cols as usize];
        let frozen_height_px = row_y_prefix[frozen_rows as usize];
        let autofilter_header = sh
            .auto_filter
            .as_ref()
            .map(|af| (af.range.min_row, af.range.min_col, af.range.max_col));

        Ok(SheetGeometry {
            sheet_id: sid,
            config,
            frozen_rows,
            frozen_cols,
            frozen_width_px,
            frozen_height_px,
            col_x_prefix,
            row_y_prefix,
            merges: sh.merges.clone(),
            autofilter_header,
        })
    }

    /// Auto-fits column widths across `min_col..=max_col` based on cell text and returns applied widths.
    pub fn autofit_columns(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_col: u16,
        max_col: u16,
    ) -> Result<Vec<(u16, f64)>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if min_col == 0 || max_col > EXCEL_MAX_COLS || min_col > max_col {
            return Err(EngineError::Grid(
                CellAddr::new(1, min_col.max(max_col)).unwrap_err(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let ext_max_r = eng.sheets[s_idx].extent().map(|e| e.max_row).unwrap_or(1);
            let af_opt = eng.sheets[s_idx].auto_filter.as_ref().map(|a| a.range);

            let mut computed = Vec::with_capacity((max_col - min_col + 1) as usize);
            for c in min_col..=max_col {
                let mut best_chars = 8.43_f64;
                for r in 1..=ext_max_r {
                    if eng.sheets[s_idx].is_row_hidden(r) {
                        continue;
                    }
                    let addr = CellAddr { row: r, col: c };
                    if eng.sheets[s_idx]
                        .merges
                        .iter()
                        .any(|m| m.contains(addr) && m.min_col != m.max_col)
                    {
                        continue;
                    }
                    if eng.sheets[s_idx].get_value(addr).is_blank() {
                        continue;
                    }
                    let fmt = eng.get_formatted_cell(sid, addr)?;
                    let st = eng.resolve_cascaded_cell_style(sid, addr)?;
                    let font_scale = ((st.font.size_half_pt as f64) * 0.5 / 11.0).max(0.7);
                    let bold_boost = if st.font.bold { 1.08 } else { 1.0 };
                    let indent_chars = (st.indent as f64) * 2.0;
                    let af_pad = match af_opt {
                        Some(afr) if r == afr.min_row && c >= afr.min_col && c <= afr.max_col => {
                            3.0
                        }
                        _ => 0.0,
                    };
                    let est = (display_visual_char_units(&fmt.text) * font_scale * bold_boost)
                        + indent_chars
                        + af_pad
                        + 1.5;
                    if est > best_chars {
                        best_chars = est;
                    }
                }
                let clamped = (best_chars.min(255.0) * 100.0).round() / 100.0;
                eng.set_col_width(sid, c, c, clamped);
                computed.push((c, clamped));
            }
            Ok(computed)
        })
    }

    /// Auto-fits row heights across `min_row..=max_row` based on font size and wrapped lines.
    pub fn autofit_rows(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_row: u32,
        max_row: u32,
    ) -> Result<Vec<(u32, f64)>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if min_row == 0 || max_row > EXCEL_MAX_ROWS || min_row > max_row {
            return Err(EngineError::Grid(
                CellAddr::new(min_row.max(max_row), 1).unwrap_err(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let ext_max_c = eng.sheets[s_idx].extent().map(|e| e.max_col).unwrap_or(1);
            let def_rh = eng.sheets[s_idx].default_row_height;
            let def_cw = eng.sheets[s_idx].default_col_width.unwrap_or(8.43);

            let mut computed = Vec::with_capacity((max_row - min_row + 1) as usize);
            for r in min_row..=max_row {
                let mut best_pt = def_rh;
                for c in 1..=ext_max_c {
                    let addr = CellAddr { row: r, col: c };
                    if eng.sheets[s_idx].get_value(addr).is_blank() {
                        continue;
                    }
                    let fmt = eng.get_formatted_cell(sid, addr)?;
                    let st = eng.resolve_cascaded_cell_style(sid, addr)?;
                    let font_pt = ((st.font.size_half_pt as f64) * 0.5).max(6.0);
                    let line_h = (font_pt * 1.35).max(12.0);
                    let explicit_lines = fmt.text.split('\n').count().max(1);
                    let wrapped_lines = if st.wrap_text {
                        let cw = eng.sheets[s_idx]
                            .col_widths
                            .iter()
                            .find(|sp| c >= sp.min_col && c <= sp.max_col)
                            .map(|sp| sp.width)
                            .unwrap_or(def_cw)
                            .max(2.0);
                        fmt.text
                            .split('\n')
                            .map(|ln| {
                                let units = display_visual_char_units(ln);
                                ((units / cw).ceil() as usize).max(1)
                            })
                            .sum::<usize>()
                    } else {
                        explicit_lines
                    };
                    let est_pt = (wrapped_lines as f64) * line_h + 2.0;
                    if est_pt > best_pt {
                        best_pt = est_pt;
                    }
                }
                let clamped = (best_pt.min(409.5) * 4.0).round() / 4.0;
                eng.sheets[s_idx].set_row_height(r, clamped);
                computed.push((r, clamped));
            }
            Ok(computed)
        })
    }
}
