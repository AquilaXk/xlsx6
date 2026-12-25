use std::collections::BTreeMap;

use xlsx6_formula::quote_sheet_name;
use xlsx6_grid::{CellRect, DefinedNameRecord, PageOrientation, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Maximum nested row or column outline grouping level supported by spreadsheet (`7`).
pub const MAX_EXCEL_OUTLINE_LEVEL: u8 = 7;

/// Per-sheet row and column outline grouping levels and collapse states.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetOutlineSpec {
    pub summary_below: bool,
    pub summary_right: bool,
    pub row_levels: BTreeMap<u32, u8>,
    pub row_collapsed: BTreeMap<u32, bool>,
    pub col_levels: BTreeMap<u16, u8>,
    pub col_collapsed: BTreeMap<u16, bool>,
}

impl SheetOutlineSpec {
    /// Creates an empty `SheetOutlineSpec` with summary rows below and summary columns to the right.
    pub fn new() -> Self {
        Self {
            summary_below: true,
            summary_right: true,
            row_levels: BTreeMap::new(),
            row_collapsed: BTreeMap::new(),
            col_levels: BTreeMap::new(),
            col_collapsed: BTreeMap::new(),
        }
    }
}

/// Per-sheet print area, repeating title rows/columns, and manual page breaks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetPrintLayoutSpec {
    pub print_area: Option<CellRect>,
    pub repeat_rows: Option<(u32, u32)>,
    pub repeat_cols: Option<(u16, u16)>,
    pub manual_row_breaks: Vec<u32>,
    pub manual_col_breaks: Vec<u16>,
}

/// Single paginated print page tile with its 1-based page number and cell rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaginatedPageTile {
    pub page_number: usize,
    pub rect: CellRect,
}

fn paper_dimensions_inches(paper_size: u16, orient: PageOrientation) -> (f64, f64) {
    let (w, h) = match paper_size {
        9 => (8.27, 11.69),  // ISO A4
        8 => (11.69, 16.54), // ISO A3
        5 => (8.5, 14.0),    // US Legal
        3 => (11.0, 17.0),   // US Tabloid
        _ => (8.5, 11.0),    // US Letter default
    };
    match orient {
        PageOrientation::Portrait => (w, h),
        PageOrientation::Landscape => (h, w),
    }
}

impl WorkbookEngine {
    /// Increments the outline grouping level (up to `MAX_EXCEL_OUTLINE_LEVEL`) for rows `min_row..=max_row`.
    pub fn group_rows(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_row: u32,
        max_row: u32,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if min_row == 0 || max_row > EXCEL_MAX_ROWS || min_row > max_row {
            return Err(EngineError::Grid(
                xlsx6_grid::CellAddr::new(min_row.max(max_row), 1).unwrap_err(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            let outline = eng
                .editor_meta
                .sheet_outlines
                .entry(sid)
                .or_insert_with(SheetOutlineSpec::new);
            for r in min_row..=max_row {
                let cur = outline.row_levels.get(&r).copied().unwrap_or(0);
                outline
                    .row_levels
                    .insert(r, (cur + 1).min(MAX_EXCEL_OUTLINE_LEVEL));
            }
            Ok(())
        })
    }

    /// Decrements the outline grouping level for rows `min_row..=max_row`.
    pub fn ungroup_rows(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_row: u32,
        max_row: u32,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if min_row == 0 || max_row > EXCEL_MAX_ROWS || min_row > max_row {
            return Err(EngineError::Grid(
                xlsx6_grid::CellAddr::new(min_row.max(max_row), 1).unwrap_err(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            if let Some(outline) = eng.editor_meta.sheet_outlines.get_mut(&sid) {
                for r in min_row..=max_row {
                    let cur = outline.row_levels.get(&r).copied().unwrap_or(0);
                    if cur <= 1 {
                        outline.row_levels.remove(&r);
                        outline.row_collapsed.remove(&r);
                    } else {
                        outline.row_levels.insert(r, cur - 1);
                    }
                }
            }
            Ok(())
        })
    }

    /// Collapses or expands an outlined row range `min_row..=max_row`.
    pub fn set_row_group_collapsed(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_row: u32,
        max_row: u32,
        collapsed: bool,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let outline = eng
                .editor_meta
                .sheet_outlines
                .entry(sid)
                .or_insert_with(SheetOutlineSpec::new);
            for r in min_row..=max_row {
                if outline.row_levels.get(&r).copied().unwrap_or(0) > 0 {
                    outline.row_collapsed.insert(r, collapsed);
                    eng.sheets[sid.0 as usize].set_row_manual_hidden(r, collapsed);
                }
            }
            eng.recalculate_visibility_sensitive_formulas(sid);
            Ok(())
        })
    }

    /// Returns the 0-based outline grouping level of `row` on `sheet`.
    pub fn row_outline_level(
        &self,
        sheet: impl IntoSheetSelector,
        row: u32,
    ) -> Result<u8, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self
            .editor_meta
            .sheet_outlines
            .get(&sid)
            .and_then(|o| o.row_levels.get(&row).copied())
            .unwrap_or(0))
    }

    /// Increments the outline grouping level (up to `MAX_EXCEL_OUTLINE_LEVEL`) for columns `min_col..=max_col`.
    pub fn group_cols(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_col: u16,
        max_col: u16,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if min_col == 0 || max_col > EXCEL_MAX_COLS || min_col > max_col {
            return Err(EngineError::Grid(
                xlsx6_grid::CellAddr::new(1, min_col.max(max_col)).unwrap_err(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            let outline = eng
                .editor_meta
                .sheet_outlines
                .entry(sid)
                .or_insert_with(SheetOutlineSpec::new);
            for c in min_col..=max_col {
                let cur = outline.col_levels.get(&c).copied().unwrap_or(0);
                outline
                    .col_levels
                    .insert(c, (cur + 1).min(MAX_EXCEL_OUTLINE_LEVEL));
            }
            Ok(())
        })
    }

    /// Decrements the outline grouping level for columns `min_col..=max_col`.
    pub fn ungroup_cols(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_col: u16,
        max_col: u16,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            if let Some(outline) = eng.editor_meta.sheet_outlines.get_mut(&sid) {
                for c in min_col..=max_col {
                    let cur = outline.col_levels.get(&c).copied().unwrap_or(0);
                    if cur <= 1 {
                        outline.col_levels.remove(&c);
                        outline.col_collapsed.remove(&c);
                    } else {
                        outline.col_levels.insert(c, cur - 1);
                    }
                }
            }
            Ok(())
        })
    }

    /// Sets or clears the explicit print area rectangle on `sheet`.
    pub fn set_print_area(
        &mut self,
        sheet: impl IntoSheetSelector,
        area: Option<CellRect>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta
                .print_layouts
                .entry(sid)
                .or_default()
                .print_area = area;
            let sh_name = quote_sheet_name(&eng.sheets[sid.0 as usize].name);
            eng.defined_name_records.retain(|r| {
                !(r.local_sheet_id == Some(sid.0)
                    && r.name.eq_ignore_ascii_case("_xlnm.Print_Area"))
            });
            if let Some(r) = area {
                let start = xlsx6_grid::AnchorAddr {
                    addr: xlsx6_grid::CellAddr {
                        row: r.min_row,
                        col: r.min_col,
                    },
                    lock_row: true,
                    lock_col: true,
                };
                let end = xlsx6_grid::AnchorAddr {
                    addr: xlsx6_grid::CellAddr {
                        row: r.max_row,
                        col: r.max_col,
                    },
                    lock_row: true,
                    lock_col: true,
                };
                eng.defined_name_records.push(DefinedNameRecord {
                    name: "_xlnm.Print_Area".to_owned(),
                    local_sheet_id: Some(sid.0),
                    formula: format!("{}!{}:{}", sh_name, start.to_a1(), end.to_a1()),
                    hidden: false,
                    comment: None,
                });
            }
            eng.sync_defined_name_caches_from_records();
            Ok(())
        })
    }

    /// Inserts a manual horizontal and/or vertical page break on `sheet`.
    pub fn insert_manual_page_break(
        &mut self,
        sheet: impl IntoSheetSelector,
        after_row: Option<u32>,
        after_col: Option<u16>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let pl = eng.editor_meta.print_layouts.entry(sid).or_default();
            if let Some(r) = after_row {
                if !pl.manual_row_breaks.contains(&r) {
                    pl.manual_row_breaks.push(r);
                    pl.manual_row_breaks.sort_unstable();
                }
            }
            if let Some(c) = after_col {
                if !pl.manual_col_breaks.contains(&c) {
                    pl.manual_col_breaks.push(c);
                    pl.manual_col_breaks.sort_unstable();
                }
            }
            Ok(())
        })
    }

    /// Computes the ordered list of `PaginatedPageTile` regions for printing `sheet`.
    pub fn compute_print_pagination(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<Vec<PaginatedPageTile>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let pl = self.editor_meta.print_layouts.get(&sid);
        let bounds = match pl.and_then(|p| p.print_area) {
            Some(r) => r,
            None => match sh.extent() {
                Some(ext) => CellRect {
                    min_row: ext.min_row,
                    min_col: ext.min_col,
                    max_row: ext.max_row,
                    max_col: ext.max_col,
                },
                None => return Ok(Vec::new()),
            },
        };

        let (orient, paper_sz, fit_page, fit_w, fit_h) = match sh.page_setup {
            Some(ps) => (
                ps.orientation,
                ps.paper_size,
                ps.fit_to_page,
                ps.fit_to_width,
                ps.fit_to_height,
            ),
            None => (PageOrientation::Portrait, 1, false, 1, 1),
        };
        if fit_page && fit_w == 1 && fit_h == 1 {
            return Ok(vec![PaginatedPageTile {
                page_number: 1,
                rect: bounds,
            }]);
        }

        let (pw_in, ph_in) = paper_dimensions_inches(paper_sz, orient);
        let avail_w_pt = ((pw_in - sh.page_margins.left - sh.page_margins.right).max(1.0)) * 72.0;
        let avail_h_pt = ((ph_in - sh.page_margins.top - sh.page_margins.bottom).max(1.0)) * 72.0;

        let manual_rb = pl.map(|p| p.manual_row_breaks.as_slice()).unwrap_or(&[]);
        let manual_cb = pl.map(|p| p.manual_col_breaks.as_slice()).unwrap_or(&[]);

        let mut row_bands: Vec<(u32, u32)> = Vec::new();
        let mut band_start_r = bounds.min_row;
        let mut acc_h = 0.0;
        for r in bounds.min_row..=bounds.max_row {
            let rh = if sh.is_row_hidden(r) {
                0.0
            } else {
                sh.row_props
                    .get(&r)
                    .and_then(|p| p.height)
                    .unwrap_or(sh.default_row_height)
            };
            if acc_h > 0.0 && (acc_h + rh > avail_h_pt) {
                row_bands.push((band_start_r, r - 1));
                band_start_r = r;
                acc_h = rh;
            } else {
                acc_h += rh;
            }
            if manual_rb.contains(&r) && r < bounds.max_row {
                row_bands.push((band_start_r, r));
                band_start_r = r + 1;
                acc_h = 0.0;
            }
        }
        if band_start_r <= bounds.max_row {
            row_bands.push((band_start_r, bounds.max_row));
        }

        let def_cw = sh.default_col_width.unwrap_or(8.43);
        let mut col_bands: Vec<(u16, u16)> = Vec::new();
        let mut band_start_c = bounds.min_col;
        let mut acc_w = 0.0;
        for c in bounds.min_col..=bounds.max_col {
            let cw_pt = match sh
                .col_widths
                .iter()
                .find(|sp| c >= sp.min_col && c <= sp.max_col)
            {
                Some(sp) if sp.hidden => 0.0,
                Some(sp) => sp.width * 5.25 + 3.75,
                None => def_cw * 5.25 + 3.75,
            };
            if acc_w > 0.0 && (acc_w + cw_pt > avail_w_pt) {
                col_bands.push((band_start_c, c - 1));
                band_start_c = c;
                acc_w = cw_pt;
            } else {
                acc_w += cw_pt;
            }
            if manual_cb.contains(&c) && c < bounds.max_col {
                col_bands.push((band_start_c, c));
                band_start_c = c + 1;
                acc_w = 0.0;
            }
        }
        if band_start_c <= bounds.max_col {
            col_bands.push((band_start_c, bounds.max_col));
        }

        let mut pages = Vec::with_capacity(row_bands.len() * col_bands.len());
        let mut page_no = 1usize;
        for &(r0, r1) in &row_bands {
            for &(c0, c1) in &col_bands {
                pages.push(PaginatedPageTile {
                    page_number: page_no,
                    rect: CellRect {
                        min_row: r0,
                        min_col: c0,
                        max_row: r1,
                        max_col: c1,
                    },
                });
                page_no += 1;
            }
        }
        Ok(pages)
    }
}
