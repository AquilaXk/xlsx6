use xlsx6_grid::{
    adjust_format_decimal_places, CellAddr, CellRect, ColorSpec, FillSpec, HAlign, StoredCell,
    Style, StyleId, VAlign,
};

use crate::{EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

/// Partial style delta whose `Some(...)` fields overwrite corresponding attributes on an existing `Style`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StylePatch {
    pub font_name: Option<String>,
    pub font_size_pt: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub font_color: Option<ColorSpec>,
    pub fill: Option<FillSpec>,
    pub num_fmt: Option<Option<String>>,
    pub h_align: Option<HAlign>,
    pub v_align: Option<VAlign>,
    pub wrap_text: Option<bool>,
    pub indent: Option<u8>,
}

impl StylePatch {
    /// Creates an empty `StylePatch` with no fields set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies all populated fields in this patch onto a clone of `base`.
    pub fn apply_to(&self, base: &Style) -> Style {
        let mut out = base.clone();
        if let Some(ref nm) = self.font_name {
            out.font.name = nm.clone();
        }
        if let Some(sz) = self.font_size_pt {
            out.font.size_half_pt = (sz * 2.0).round().max(2.0) as u16;
        }
        if let Some(b) = self.bold {
            out.font.bold = b;
        }
        if let Some(it) = self.italic {
            out.font.italic = it;
        }
        if let Some(u) = self.underline {
            out.font.underline = u;
        }
        if let Some(st) = self.strike {
            out.font.strike = st;
        }
        if let Some(fc) = self.font_color {
            out.font.color = fc;
        }
        if let Some(fl) = self.fill {
            out.fill = fl;
        }
        if let Some(ref nf_opt) = self.num_fmt {
            out.num_fmt = nf_opt.clone();
        }
        if let Some(ha) = self.h_align {
            out.h_align = ha;
        }
        if let Some(va) = self.v_align {
            out.v_align = va;
        }
        if let Some(w) = self.wrap_text {
            out.wrap_text = w;
        }
        if let Some(ind) = self.indent {
            out.indent = ind.min(15);
        }
        out
    }
}

/// Captured 2D grid of cell styles copied by the Format Painter for tiled re-application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatBrush {
    pub rows: u32,
    pub cols: u16,
    pub style_grid: Vec<Style>,
}

impl WorkbookEngine {
    /// Resolves the 4-tier style cascade (`Workbook Normal -> Column Default -> Row Default -> Explicit Cell Style`).
    pub fn resolve_cascaded_cell_style(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Style, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let s_idx = sid.0 as usize;

        if let Some(cell) = self.sheets[s_idx].get(addr) {
            if cell.style != StyleId(0) {
                if let Some(st) = self.styles.resolve_style(cell.style) {
                    return Ok(st);
                }
            }
        }
        if let Some(&row_sid) = self.editor_meta.row_default_styles.get(&(sid, addr.row)) {
            if let Some(st) = self.styles.resolve_style(row_sid) {
                return Ok(st);
            }
        }
        if let Some(&col_sid) = self.editor_meta.col_default_styles.get(&(sid, addr.col)) {
            if let Some(st) = self.styles.resolve_style(col_sid) {
                return Ok(st);
            }
        }
        Ok(self.styles.resolve_style(StyleId(0)).unwrap_or_default())
    }

    /// Sets or clears the default fallback style for a 1-based row on `sheet`.
    pub fn set_row_default_style(
        &mut self,
        sheet: impl IntoSheetSelector,
        row: u32,
        style: Option<&Style>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            match style {
                Some(st) => {
                    let st_id = eng.styles.intern_style(st);
                    eng.editor_meta.row_default_styles.insert((sid, row), st_id);
                }
                None => {
                    eng.editor_meta.row_default_styles.remove(&(sid, row));
                }
            }
            Ok(())
        })
    }

    /// Sets or clears the default fallback style for a 1-based column on `sheet`.
    pub fn set_col_default_style(
        &mut self,
        sheet: impl IntoSheetSelector,
        col: u16,
        style: Option<&Style>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            match style {
                Some(st) => {
                    let st_id = eng.styles.intern_style(st);
                    eng.editor_meta.col_default_styles.insert((sid, col), st_id);
                }
                None => {
                    eng.editor_meta.col_default_styles.remove(&(sid, col));
                }
            }
            Ok(())
        })
    }

    /// Applies a partial `StylePatch` to every cell within `rect` on `sheet`.
    pub fn apply_style_patch_to_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        patch: &StylePatch,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    let cur_base = eng.resolve_cascaded_cell_style(sid, addr)?;
                    let patched = patch.apply_to(&cur_base);
                    let new_sid = eng.styles.intern_style(&patched);
                    let existing = eng.sheets[s_idx].get(addr).cloned().unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            style: new_sid,
                            ..existing
                        },
                    );
                }
            }
            Ok(())
        })
    }

    /// Toggles bold font weight across `rect` based on the top-left cell and returns the new bold state.
    pub fn toggle_range_bold(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let anchor_style = self.resolve_cascaded_cell_style(
            sid,
            CellAddr {
                row: rect.min_row,
                col: rect.min_col,
            },
        )?;
        let next_bold = !anchor_style.font.bold;
        let mut patch = StylePatch::new();
        patch.bold = Some(next_bold);
        self.apply_style_patch_to_range(sid, rect, &patch)?;
        Ok(next_bold)
    }

    /// Toggles italic font style across `rect` based on the top-left cell and returns the new italic state.
    pub fn toggle_range_italic(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let anchor_style = self.resolve_cascaded_cell_style(
            sid,
            CellAddr {
                row: rect.min_row,
                col: rect.min_col,
            },
        )?;
        let next_it = !anchor_style.font.italic;
        let mut patch = StylePatch::new();
        patch.italic = Some(next_it);
        self.apply_style_patch_to_range(sid, rect, &patch)?;
        Ok(next_it)
    }

    /// Adjusts numeric format decimal precision across `rect` by `delta` places.
    pub fn adjust_range_decimal_places(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        delta: i8,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    let mut st = eng.resolve_cascaded_cell_style(sid, addr)?;
                    let val = eng.sheets[s_idx].get_value(addr);
                    let cur_code = st.num_fmt.as_deref().unwrap_or("General");
                    let sample_num = match val {
                        xlsx6_grid::CellValue::Number(n) if n.is_finite() => Some(n),
                        _ => None,
                    };
                    let adjusted = adjust_format_decimal_places(
                        Some(cur_code),
                        sample_num,
                        delta as i32,
                        eng.locale,
                    );
                    st.num_fmt = Some(adjusted);
                    let new_sid = eng.styles.intern_style(&st);
                    let existing = eng.sheets[s_idx].get(addr).cloned().unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            style: new_sid,
                            ..existing
                        },
                    );
                }
            }
            Ok(())
        })
    }

    /// Adjusts horizontal alignment indentation across `rect` by `delta` steps.
    pub fn adjust_range_indent(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        delta: i8,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    let mut st = eng.resolve_cascaded_cell_style(sid, addr)?;
                    let next_ind = ((st.indent as i16) + (delta as i16)).clamp(0, 15) as u8;
                    st.indent = next_ind;
                    let new_sid = eng.styles.intern_style(&st);
                    let existing = eng.sheets[s_idx].get(addr).cloned().unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            style: new_sid,
                            ..existing
                        },
                    );
                }
            }
            Ok(())
        })
    }

    /// Captures the styles of `source_rect` into a reusable `FormatBrush`.
    pub fn copy_format_brush(
        &self,
        sheet: impl IntoSheetSelector,
        source_rect: CellRect,
    ) -> Result<FormatBrush, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let rows = source_rect.max_row - source_rect.min_row + 1;
        let cols = source_rect.max_col - source_rect.min_col + 1;
        let mut grid = Vec::with_capacity((rows as usize) * (cols as usize));
        for r in source_rect.min_row..=source_rect.max_row {
            for c in source_rect.min_col..=source_rect.max_col {
                grid.push(self.resolve_cascaded_cell_style(sid, CellAddr { row: r, col: c })?);
            }
        }
        Ok(FormatBrush {
            rows,
            cols,
            style_grid: grid,
        })
    }

    /// Tiles and applies a `FormatBrush` over `dest_rect` on `sheet`.
    pub fn apply_format_brush(
        &mut self,
        sheet: impl IntoSheetSelector,
        dest_rect: CellRect,
        brush: &FormatBrush,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if brush.rows == 0 || brush.cols == 0 || brush.style_grid.is_empty() {
            return Ok(());
        }
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for r in dest_rect.min_row..=dest_rect.max_row {
                let sr = (r - dest_rect.min_row) % brush.rows;
                for c in dest_rect.min_col..=dest_rect.max_col {
                    let sc = (c - dest_rect.min_col) % brush.cols;
                    let idx = (sr as usize) * (brush.cols as usize) + (sc as usize);
                    let st = &brush.style_grid[idx];
                    let st_id = eng.styles.intern_style(st);
                    let addr = CellAddr { row: r, col: c };
                    let existing = eng.sheets[s_idx].get(addr).cloned().unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            style: st_id,
                            ..existing
                        },
                    );
                }
            }
            Ok(())
        })
    }
}
