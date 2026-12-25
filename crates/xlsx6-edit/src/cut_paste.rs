use xlsx6_formula::{
    parse_formula, rewrite_expr_for_cut_paste, stringify_formula_a1, CutPasteSpec,
};
use xlsx6_grid::{CellAddr, CellRect, SheetId, StoredCell, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

impl WorkbookEngine {
    /// Moves values, formulas, styles, and merges from `(source_sheet, source_rect)` to `(dest_sheet, dest_top_left)` and rewrites dependent formulas.
    pub fn cut_paste_range(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<CellRect, EngineError> {
        let src_sid = source_sheet.resolve_sheet(self)?;
        let dst_sid = dest_sheet.resolve_sheet(self)?;
        let rows = source_rect.max_row - source_rect.min_row + 1;
        let cols = source_rect.max_col - source_rect.min_col + 1;
        let end_r = dest_top_left.row.saturating_add(rows - 1);
        let end_c = dest_top_left.col.saturating_add(cols - 1);
        if end_r > EXCEL_MAX_ROWS || end_c > EXCEL_MAX_COLS {
            return Err(EngineError::Grid(
                CellAddr::new(EXCEL_MAX_ROWS + 1, 1).unwrap_err(),
            ));
        }
        let dst_rect = CellRect {
            min_row: dest_top_left.row,
            min_col: dest_top_left.col,
            max_row: end_r,
            max_col: end_c,
        };
        if src_sid == dst_sid && source_rect == dst_rect {
            return Ok(dst_rect);
        }

        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();

            let sheet_names: Vec<String> = eng.sheets.iter().map(|s| s.name.clone()).collect();
            let resolve_s = |nm: &str| -> Option<SheetId> {
                sheet_names
                    .iter()
                    .position(|sn| sn.eq_ignore_ascii_case(nm))
                    .map(|i| SheetId(i as u16))
            };
            let name_of = |s: SheetId| -> Option<String> { sheet_names.get(s.0 as usize).cloned() };
            let cut_spec = CutPasteSpec {
                src_sheet: src_sid,
                src_rect: source_rect,
                dst_sheet: dst_sid,
                dst_top_left: dest_top_left,
            };

            let mut moved_cells: Vec<(u32, u16, StoredCell)> =
                Vec::with_capacity((rows as usize) * (cols as usize));
            for r in source_rect.min_row..=source_rect.max_row {
                for c in source_rect.min_col..=source_rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    let mut cell = eng.sheets[src_sid.0 as usize]
                        .get(addr)
                        .cloned()
                        .unwrap_or_default();
                    cell.is_spill_ghost = false;
                    if let Some(ref rf) = cell.raw_formula {
                        if let Ok(ast) = parse_formula(rf) {
                            let rw = rewrite_expr_for_cut_paste(
                                &ast, src_sid, true, &cut_spec, &resolve_s, &name_of,
                            );
                            cell.raw_formula = Some(stringify_formula_a1(&rw));
                        }
                    }
                    moved_cells.push((r - source_rect.min_row, c - source_rect.min_col, cell));
                    eng.sheets[src_sid.0 as usize].set_cell(addr, StoredCell::default());
                }
            }

            let mut moved_merges = Vec::new();
            eng.sheets[src_sid.0 as usize].merges.retain(|m| {
                if m.min_row >= source_rect.min_row
                    && m.max_row <= source_rect.max_row
                    && m.min_col >= source_rect.min_col
                    && m.max_col <= source_rect.max_col
                {
                    moved_merges.push((
                        m.min_row - source_rect.min_row,
                        m.min_col - source_rect.min_col,
                        m.max_row - source_rect.min_row,
                        m.max_col - source_rect.min_col,
                    ));
                    false
                } else {
                    !m.intersects(source_rect)
                }
            });

            for (dr, dc, cell) in moved_cells {
                let target = CellAddr {
                    row: dest_top_left.row + dr,
                    col: dest_top_left.col + dc,
                };
                eng.sheets[dst_sid.0 as usize].set_cell(target, cell);
            }

            eng.sheets[dst_sid.0 as usize]
                .merges
                .retain(|m| !m.intersects(dst_rect));
            for (r0, c0, r1, c1) in moved_merges {
                eng.sheets[dst_sid.0 as usize].add_merge(CellRect {
                    min_row: dest_top_left.row + r0,
                    min_col: dest_top_left.col + c0,
                    max_row: dest_top_left.row + r1,
                    max_col: dest_top_left.col + c1,
                });
            }

            for s_idx in 0..eng.sheets.len() {
                let host_sid = SheetId(s_idx as u16);
                let formulas: Vec<(CellAddr, String)> = eng.sheets[s_idx]
                    .iter_all_rows()
                    .into_iter()
                    .flat_map(|(r, cells)| {
                        cells.into_iter().filter_map(move |(c, cell)| {
                            let addr = CellAddr { row: r, col: c };
                            if host_sid == dst_sid && dst_rect.contains(addr) {
                                return None;
                            }
                            cell.raw_formula.as_ref().map(|rf| (addr, rf.clone()))
                        })
                    })
                    .collect();

                for (addr, rf) in formulas {
                    if let Ok(ast) = parse_formula(&rf) {
                        let rw = rewrite_expr_for_cut_paste(
                            &ast, host_sid, false, &cut_spec, &resolve_s, &name_of,
                        );
                        let new_str = stringify_formula_a1(&rw);
                        if new_str != rf {
                            if let Some(mut existing) = eng.sheets[s_idx].get(addr).cloned() {
                                existing.raw_formula = Some(new_str);
                                eng.sheets[s_idx].set_cell(addr, existing);
                            }
                        }
                    }
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(dst_rect)
        })
    }
}
