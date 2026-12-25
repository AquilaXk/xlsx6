use xlsx6_formula::{autofill_expr_tile, parse_formula, FillAxisDirection};
use xlsx6_grid::{CellAddr, CellRect, CellValue, StoredCell, StyleId};

use crate::sequence_detector::{generate_autofill_values, FillSeriesMode, SeedSample};
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

impl WorkbookEngine {
    /// Extends `seed_rect` by `step_count` cells in `direction` using sequence detection or `mode`.
    pub fn autofill_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        seed_rect: CellRect,
        direction: FillAxisDirection,
        step_count: u32,
        mode: FillSeriesMode,
    ) -> Result<CellRect, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if step_count == 0 {
            return Ok(seed_rect);
        }

        let target_rect = match direction {
            FillAxisDirection::Down => CellRect {
                min_row: seed_rect.max_row + 1,
                min_col: seed_rect.min_col,
                max_row: seed_rect.max_row.saturating_add(step_count),
                max_col: seed_rect.max_col,
            },
            FillAxisDirection::Up => {
                if seed_rect.min_row <= step_count {
                    return Err(EngineError::Grid(CellAddr::new(0, 1).unwrap_err()));
                }
                CellRect {
                    min_row: seed_rect.min_row - step_count,
                    min_col: seed_rect.min_col,
                    max_row: seed_rect.min_row - 1,
                    max_col: seed_rect.max_col,
                }
            }
            FillAxisDirection::Right => CellRect {
                min_row: seed_rect.min_row,
                min_col: seed_rect.max_col + 1,
                max_row: seed_rect.max_row,
                max_col: seed_rect.max_col.saturating_add(step_count as u16),
            },
            FillAxisDirection::Left => {
                if (seed_rect.min_col as u32) <= step_count {
                    return Err(EngineError::Grid(CellAddr::new(1, 0).unwrap_err()));
                }
                CellRect {
                    min_row: seed_rect.min_row,
                    min_col: seed_rect.min_col - (step_count as u16),
                    max_row: seed_rect.max_row,
                    max_col: seed_rect.min_col - 1,
                }
            }
        };
        let _ = CellAddr::new(target_rect.max_row, target_rect.max_col)?;

        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let ds = eng.date_system;
            let seed_rows = seed_rect.max_row - seed_rect.min_row + 1;
            let seed_cols = seed_rect.max_col - seed_rect.min_col + 1;
            let is_vertical = matches!(direction, FillAxisDirection::Down | FillAxisDirection::Up);
            let is_forward = matches!(
                direction,
                FillAxisDirection::Down | FillAxisDirection::Right
            );

            if is_vertical {
                for c in seed_rect.min_col..=seed_rect.max_col {
                    let mut all_formulas = true;
                    let mut samples = Vec::with_capacity(seed_rows as usize);
                    let mut style_ids = Vec::with_capacity(seed_rows as usize);
                    let mut asts = Vec::with_capacity(seed_rows as usize);

                    for r in seed_rect.min_row..=seed_rect.max_row {
                        let addr = CellAddr { row: r, col: c };
                        let cell_opt = eng.sheets[s_idx].get(addr);
                        let st_id = cell_opt.map(|sc| sc.style).unwrap_or(StyleId(0));
                        let nf = eng.styles.resolve_style(st_id).and_then(|st| st.num_fmt);
                        style_ids.push(st_id);
                        samples.push(SeedSample {
                            value: eng.sheets[s_idx].get_value(addr),
                            num_fmt: nf,
                        });
                        match cell_opt.and_then(|sc| sc.raw_formula.as_deref()) {
                            Some(rf)
                                if mode != FillSeriesMode::CopyCells || rf.starts_with('=') =>
                            {
                                if let Ok(ast) = parse_formula(rf) {
                                    asts.push(Some(ast));
                                } else {
                                    all_formulas = false;
                                    asts.push(None);
                                }
                            }
                            _ => {
                                all_formulas = false;
                                asts.push(None);
                            }
                        }
                    }

                    if all_formulas && !asts.is_empty() {
                        let src_col_rect = CellRect {
                            min_row: seed_rect.min_row,
                            min_col: c,
                            max_row: seed_rect.max_row,
                            max_col: c,
                        };
                        let tgt_col_rect = CellRect {
                            min_row: seed_rect.min_row.min(target_rect.min_row),
                            min_col: c,
                            max_row: seed_rect.max_row.max(target_rect.max_row),
                            max_col: c,
                        };
                        let src_grid: Vec<Vec<Option<xlsx6_formula::Expr>>> =
                            asts.into_iter().map(|a| vec![a]).collect();
                        let rewritten =
                            autofill_expr_tile(src_col_rect, &src_grid, tgt_col_rect, direction);
                        for rg in rewritten {
                            let src_idx = (rg.source_addr.row - seed_rect.min_row) as usize;
                            eng.sheets[s_idx].set_cell(
                                rg.target_addr,
                                StoredCell {
                                    raw_formula: Some(rg.formula_a1),
                                    value: CellValue::Blank,
                                    style: style_ids[src_idx],
                                    is_spill_ghost: false,
                                },
                            );
                        }
                    } else {
                        let generated = generate_autofill_values(
                            &samples,
                            step_count as usize,
                            is_forward,
                            mode,
                            ds,
                        );
                        for (k, (val, src_idx)) in generated.into_iter().enumerate() {
                            let target_r = if is_forward {
                                seed_rect.max_row + 1 + (k as u32)
                            } else {
                                seed_rect.min_row - 1 - (k as u32)
                            };
                            eng.sheets[s_idx].set_cell(
                                CellAddr {
                                    row: target_r,
                                    col: c,
                                },
                                StoredCell {
                                    raw_formula: None,
                                    value: val,
                                    style: style_ids[src_idx],
                                    is_spill_ghost: false,
                                },
                            );
                        }
                    }
                }
            } else {
                for r in seed_rect.min_row..=seed_rect.max_row {
                    let mut all_formulas = true;
                    let mut samples = Vec::with_capacity(seed_cols as usize);
                    let mut style_ids = Vec::with_capacity(seed_cols as usize);
                    let mut asts = Vec::with_capacity(seed_cols as usize);

                    for c in seed_rect.min_col..=seed_rect.max_col {
                        let addr = CellAddr { row: r, col: c };
                        let cell_opt = eng.sheets[s_idx].get(addr);
                        let st_id = cell_opt.map(|sc| sc.style).unwrap_or(StyleId(0));
                        let nf = eng.styles.resolve_style(st_id).and_then(|st| st.num_fmt);
                        style_ids.push(st_id);
                        samples.push(SeedSample {
                            value: eng.sheets[s_idx].get_value(addr),
                            num_fmt: nf,
                        });
                        match cell_opt.and_then(|sc| sc.raw_formula.as_deref()) {
                            Some(rf) => {
                                if let Ok(ast) = parse_formula(rf) {
                                    asts.push(Some(ast));
                                } else {
                                    all_formulas = false;
                                    asts.push(None);
                                }
                            }
                            None => {
                                all_formulas = false;
                                asts.push(None);
                            }
                        }
                    }

                    if all_formulas && !asts.is_empty() {
                        let src_row_rect = CellRect {
                            min_row: r,
                            min_col: seed_rect.min_col,
                            max_row: r,
                            max_col: seed_rect.max_col,
                        };
                        let tgt_row_rect = CellRect {
                            min_row: r,
                            min_col: seed_rect.min_col.min(target_rect.min_col),
                            max_row: r,
                            max_col: seed_rect.max_col.max(target_rect.max_col),
                        };
                        let src_grid: Vec<Vec<Option<xlsx6_formula::Expr>>> = vec![asts];
                        let rewritten =
                            autofill_expr_tile(src_row_rect, &src_grid, tgt_row_rect, direction);
                        for rg in rewritten {
                            let src_idx = (rg.source_addr.col - seed_rect.min_col) as usize;
                            eng.sheets[s_idx].set_cell(
                                rg.target_addr,
                                StoredCell {
                                    raw_formula: Some(rg.formula_a1),
                                    value: CellValue::Blank,
                                    style: style_ids[src_idx],
                                    is_spill_ghost: false,
                                },
                            );
                        }
                    } else {
                        let generated = generate_autofill_values(
                            &samples,
                            step_count as usize,
                            is_forward,
                            mode,
                            ds,
                        );
                        for (k, (val, src_idx)) in generated.into_iter().enumerate() {
                            let target_c = if is_forward {
                                seed_rect.max_col + 1 + (k as u16)
                            } else {
                                seed_rect.min_col - 1 - (k as u16)
                            };
                            eng.sheets[s_idx].set_cell(
                                CellAddr {
                                    row: r,
                                    col: target_c,
                                },
                                StoredCell {
                                    raw_formula: None,
                                    value: val,
                                    style: style_ids[src_idx],
                                    is_spill_ghost: false,
                                },
                            );
                        }
                    }
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(CellRect {
                min_row: seed_rect.min_row.min(target_rect.min_row),
                min_col: seed_rect.min_col.min(target_rect.min_col),
                max_row: seed_rect.max_row.max(target_rect.max_row),
                max_col: seed_rect.max_col.max(target_rect.max_col),
            })
        })
    }

    /// Copies top-row cells downward across `rect`, adjusting relative formula references.
    pub fn fill_down(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<(), EngineError> {
        if rect.min_row == rect.max_row {
            return Ok(());
        }
        let seed = CellRect {
            min_row: rect.min_row,
            min_col: rect.min_col,
            max_row: rect.min_row,
            max_col: rect.max_col,
        };
        let steps = rect.max_row - rect.min_row;
        let _ = self.autofill_range(
            sheet,
            seed,
            FillAxisDirection::Down,
            steps,
            FillSeriesMode::CopyCells,
        )?;
        Ok(())
    }

    /// Copies leftmost-column cells rightward across `rect`, adjusting relative formula references.
    pub fn fill_right(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<(), EngineError> {
        if rect.min_col == rect.max_col {
            return Ok(());
        }
        let seed = CellRect {
            min_row: rect.min_row,
            min_col: rect.min_col,
            max_row: rect.max_row,
            max_col: rect.min_col,
        };
        let steps = (rect.max_col - rect.min_col) as u32;
        let _ = self.autofill_range(
            sheet,
            seed,
            FillAxisDirection::Right,
            steps,
            FillSeriesMode::CopyCells,
        )?;
        Ok(())
    }
}
