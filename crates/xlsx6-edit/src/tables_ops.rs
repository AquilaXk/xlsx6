use xlsx6_formula::{parse_formula, rename_table_in_expr, stringify_formula_a1};
use xlsx6_grid::{CellAddr, CellRect, CellValue, StoredCell, StyleId, TableSpec};

use crate::defined_names::validate_excel_defined_name_identifier;
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Summary function applied to a column in a spreadsheet table totals row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableTotalsFn {
    None,
    Sum,
    Average,
    Count,
    CountNums,
    Max,
    Min,
    StdDev,
    Var,
}

impl TableTotalsFn {
    /// Returns the spreadsheet `SUBTOTAL` function code (`101..=109`) for this totals function, or `None`.
    pub fn subtotal_code(self) -> Option<u32> {
        match self {
            TableTotalsFn::None => None,
            TableTotalsFn::Average => Some(101),
            TableTotalsFn::CountNums => Some(102),
            TableTotalsFn::Count => Some(103),
            TableTotalsFn::Max => Some(104),
            TableTotalsFn::Min => Some(105),
            TableTotalsFn::StdDev => Some(107),
            TableTotalsFn::Sum => Some(109),
            TableTotalsFn::Var => Some(110),
        }
    }
}

impl WorkbookEngine {
    /// Creates a named structured table over `rect` on `sheet`, generating headers if `has_headers` is `false`.
    pub fn create_table_from_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        name: &str,
        rect: CellRect,
        has_headers: bool,
    ) -> Result<u32, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let valid_name = validate_excel_defined_name_identifier(name)?;
        if self.tables.iter().any(|t| {
            t.name.eq_ignore_ascii_case(&valid_name)
                || t.display_name.eq_ignore_ascii_case(&valid_name)
        }) {
            return Err(EngineError::DuplicateTableName(valid_name));
        }
        if self
            .tables
            .iter()
            .any(|t| t.sheet_id == sid && t.rect.intersects(rect))
        {
            return Err(EngineError::OverlappingTable(rect));
        }

        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let actual_rect = if has_headers {
                rect
            } else {
                CellRect {
                    min_row: rect.min_row,
                    min_col: rect.min_col,
                    max_row: rect.max_row.max(rect.min_row + 1),
                    max_col: rect.max_col,
                }
            };

            let col_cnt = (actual_rect.max_col - actual_rect.min_col + 1) as usize;
            let mut cols: Vec<String> = Vec::with_capacity(col_cnt);
            for offset in 0..col_cnt {
                let c = actual_rect.min_col + (offset as u16);
                let hdr_addr = CellAddr {
                    row: actual_rect.min_row,
                    col: c,
                };
                let raw_hdr = if has_headers {
                    match eng.sheets[s_idx].get_value(hdr_addr) {
                        CellValue::Text(s) if !s.trim().is_empty() => s.trim().to_owned(),
                        CellValue::Number(n) if n.is_finite() => format!("{}", n),
                        _ => format!("Column{}", offset + 1),
                    }
                } else {
                    format!("Column{}", offset + 1)
                };

                let mut unique_hdr = raw_hdr.clone();
                let mut suffix = 2usize;
                while cols
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&unique_hdr))
                {
                    unique_hdr = format!("{}{}", raw_hdr, suffix);
                    suffix += 1;
                }
                let existing_sid = eng.sheets[s_idx]
                    .get(hdr_addr)
                    .map(|sc| sc.style)
                    .unwrap_or(StyleId(0));
                eng.sheets[s_idx].set_cell(
                    hdr_addr,
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text(unique_hdr.clone()),
                        style: existing_sid,
                        is_spill_ghost: false,
                    },
                );
                cols.push(unique_hdr);
            }

            let next_id = eng.tables.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            eng.tables.push(TableSpec {
                id: next_id,
                name: valid_name.clone(),
                display_name: valid_name,
                sheet_id: sid,
                rect: actual_rect,
                header_rows: 1,
                totals_rows: 0,
                columns: cols,
            });
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(next_id)
        })
    }

    /// Renames an existing structured table and updates all structured-reference formulas across the workbook.
    pub fn rename_table_everywhere(
        &mut self,
        old_name: &str,
        new_name: &str,
    ) -> Result<(), EngineError> {
        let valid_new = validate_excel_defined_name_identifier(new_name)?;
        if self.tables.iter().any(|t| {
            !t.name.eq_ignore_ascii_case(old_name)
                && (t.name.eq_ignore_ascii_case(&valid_new)
                    || t.display_name.eq_ignore_ascii_case(&valid_new))
        }) {
            return Err(EngineError::DuplicateTableName(valid_new));
        }
        let exists = self.tables.iter().any(|t| {
            t.name.eq_ignore_ascii_case(old_name) || t.display_name.eq_ignore_ascii_case(old_name)
        });
        if !exists {
            return Err(EngineError::TableNotFound(old_name.to_owned()));
        }

        self.run_checkpointed_edit(|eng| {
            for t in &mut eng.tables {
                if t.name.eq_ignore_ascii_case(old_name)
                    || t.display_name.eq_ignore_ascii_case(old_name)
                {
                    t.name = valid_new.clone();
                    t.display_name = valid_new.clone();
                }
            }

            for s_idx in 0..eng.sheets.len() {
                let formulas: Vec<(CellAddr, String)> = eng.sheets[s_idx]
                    .iter_all_rows()
                    .into_iter()
                    .flat_map(|(r, cells)| {
                        cells.into_iter().filter_map(move |(c, cell)| {
                            cell.raw_formula
                                .as_ref()
                                .map(|rf| (CellAddr { row: r, col: c }, rf.clone()))
                        })
                    })
                    .collect();

                for (addr, rf) in formulas {
                    if let Ok(ast) = parse_formula(&rf) {
                        let rw = rename_table_in_expr(&ast, old_name, &valid_new);
                        let new_str = stringify_formula_a1(&rw);
                        if new_str != rf {
                            if let Some(mut cell) = eng.sheets[s_idx].get(addr).cloned() {
                                cell.raw_formula = Some(new_str);
                                eng.sheets[s_idx].set_cell(addr, cell);
                            }
                        }
                    }
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Resizes a structured table to `new_rect` and updates its column list and auto-filter range.
    pub fn resize_table(
        &mut self,
        table_name: &str,
        new_rect: CellRect,
    ) -> Result<(), EngineError> {
        let pos = self
            .tables
            .iter()
            .position(|t| {
                t.name.eq_ignore_ascii_case(table_name)
                    || t.display_name.eq_ignore_ascii_case(table_name)
            })
            .ok_or_else(|| EngineError::TableNotFound(table_name.to_owned()))?;

        let min_rows = 1 + self.tables[pos].header_rows + self.tables[pos].totals_rows;
        if (new_rect.max_row - new_rect.min_row + 1) < min_rows {
            return Err(EngineError::OverlappingTable(new_rect));
        }

        self.run_checkpointed_edit(|eng| {
            let sid = eng.tables[pos].sheet_id;
            let s_idx = sid.0 as usize;
            let col_cnt = (new_rect.max_col - new_rect.min_col + 1) as usize;
            let mut new_cols = Vec::with_capacity(col_cnt);
            for i in 0..col_cnt {
                let c = new_rect.min_col + (i as u16);
                let hdr_addr = CellAddr {
                    row: new_rect.min_row,
                    col: c,
                };
                let name = if let Some(existing_col) = eng.tables[pos].columns.get(i) {
                    existing_col.clone()
                } else {
                    match eng.sheets[s_idx].get_value(hdr_addr) {
                        CellValue::Text(s) if !s.trim().is_empty() => s.trim().to_owned(),
                        _ => format!("Column{}", i + 1),
                    }
                };
                eng.sheets[s_idx].set_cell(
                    hdr_addr,
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text(name.clone()),
                        style: StyleId(0),
                        is_spill_ghost: false,
                    },
                );
                new_cols.push(name);
            }
            eng.tables[pos].rect = new_rect;
            eng.tables[pos].columns = new_cols;
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Enables or disables a table's totals row and populates `SUBTOTAL` formulas for `column_fns`.
    pub fn set_table_totals_row(
        &mut self,
        table_name: &str,
        enabled: bool,
        column_fns: &[(usize, TableTotalsFn)],
    ) -> Result<(), EngineError> {
        let pos = self
            .tables
            .iter()
            .position(|t| {
                t.name.eq_ignore_ascii_case(table_name)
                    || t.display_name.eq_ignore_ascii_case(table_name)
            })
            .ok_or_else(|| EngineError::TableNotFound(table_name.to_owned()))?;

        self.run_checkpointed_edit(|eng| {
            let sid = eng.tables[pos].sheet_id;
            let s_idx = sid.0 as usize;
            let had_totals = eng.tables[pos].totals_rows > 0;
            if enabled && !had_totals {
                eng.tables[pos].rect.max_row += 1;
                eng.tables[pos].totals_rows = 1;
            } else if !enabled && had_totals {
                let tot_r = eng.tables[pos].rect.max_row;
                for c in eng.tables[pos].rect.min_col..=eng.tables[pos].rect.max_col {
                    eng.sheets[s_idx]
                        .set_cell(CellAddr { row: tot_r, col: c }, StoredCell::default());
                }
                eng.tables[pos].rect.max_row -= 1;
                eng.tables[pos].totals_rows = 0;
            }

            if enabled {
                let tot_r = eng.tables[pos].rect.max_row;
                let tname = eng.tables[pos].name.clone();
                let min_c = eng.tables[pos].rect.min_col;
                let cols_snapshot = eng.tables[pos].columns.clone();

                if !cols_snapshot.is_empty() && !column_fns.iter().any(|&(ix, _)| ix == 0) {
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: tot_r,
                            col: min_c,
                        },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text("Total".to_owned()),
                            style: StyleId(0),
                            is_spill_ghost: false,
                        },
                    );
                }

                for &(col_idx, fn_kind) in column_fns {
                    if let Some(col_name) = cols_snapshot.get(col_idx) {
                        let c = min_c + (col_idx as u16);
                        let cell = match fn_kind.subtotal_code() {
                            Some(code) => StoredCell {
                                raw_formula: Some(format!(
                                    "=SUBTOTAL({},{}[{}])",
                                    code, tname, col_name
                                )),
                                value: CellValue::Blank,
                                style: StyleId(0),
                                is_spill_ghost: false,
                            },
                            None => StoredCell::default(),
                        };
                        eng.sheets[s_idx].set_cell(CellAddr { row: tot_r, col: c }, cell);
                    }
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Fills a structured table column with a calculated formula propagated across every data row.
    pub fn set_table_calculated_column(
        &mut self,
        table_name: &str,
        col_index: usize,
        structured_formula: &str,
    ) -> Result<(), EngineError> {
        let pos = self
            .tables
            .iter()
            .position(|t| {
                t.name.eq_ignore_ascii_case(table_name)
                    || t.display_name.eq_ignore_ascii_case(table_name)
            })
            .ok_or_else(|| EngineError::TableNotFound(table_name.to_owned()))?;
        if col_index >= self.tables[pos].columns.len() {
            return Err(EngineError::TableNotFound(format!(
                "{}[col {}]",
                table_name, col_index
            )));
        }

        let clean_f = if structured_formula.trim().starts_with('=') {
            structured_formula.trim().to_owned()
        } else {
            format!("={}", structured_formula.trim())
        };

        self.run_checkpointed_edit(|eng| {
            let sid = eng.tables[pos].sheet_id;
            let s_idx = sid.0 as usize;
            let rect = eng.tables[pos].rect;
            let start_r = rect.min_row + eng.tables[pos].header_rows;
            let end_r = rect.max_row - eng.tables[pos].totals_rows;
            let target_c = rect.min_col + (col_index as u16);

            for r in start_r..=end_r {
                let addr = CellAddr {
                    row: r,
                    col: target_c,
                };
                let cur_sid = eng.sheets[s_idx]
                    .get(addr)
                    .map(|c| c.style)
                    .unwrap_or(StyleId(0));
                eng.sheets[s_idx].set_cell(
                    addr,
                    StoredCell {
                        raw_formula: Some(clean_f.clone()),
                        value: CellValue::Blank,
                        style: cur_sid,
                        is_spill_ghost: false,
                    },
                );
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Deletes a structured table definition by name (preserving cell values), returning `true` if found.
    pub fn delete_table(&mut self, table_name: &str) -> Result<bool, EngineError> {
        self.run_checkpointed_edit(|eng| {
            let before = eng.tables.len();
            eng.tables.retain(|t| {
                !t.name.eq_ignore_ascii_case(table_name)
                    && !t.display_name.eq_ignore_ascii_case(table_name)
            });
            let removed = eng.tables.len() < before;
            if removed {
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(removed)
        })
    }

    /// Returns all structured `TableSpec` definitions in the workbook.
    pub fn tables(&self) -> &[TableSpec] {
        &self.tables
    }
}
