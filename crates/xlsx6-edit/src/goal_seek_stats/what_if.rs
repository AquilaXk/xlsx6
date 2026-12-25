use xlsx6_grid::{col_to_letters, CellAddr, CellRect, CellValue, SheetId, StoredCell, Style};

use crate::{CellInput, EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

use super::{
    clamp_bounds, DataTable1DResult, DataTable2DResult, GoalSeekOptions, GoalSeekReport,
    ScenarioSpec,
};

impl WorkbookEngine {
    pub(super) fn read_numeric_cell(&self, sid: SheetId, addr: CellAddr) -> Option<f64> {
        match self.sheets.get(sid.0 as usize)?.get_value(addr) {
            CellValue::Number(n) if n.is_finite() => Some(n),
            CellValue::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
            CellValue::Blank => Some(0.0),
            _ => None,
        }
    }

    pub(super) fn set_trial_number(&mut self, sid: SheetId, addr: CellAddr, val: f64) {
        let s_idx = sid.0 as usize;
        let existing_style = self.sheets[s_idx]
            .get(addr)
            .map(|sc| sc.style)
            .unwrap_or_default();
        self.sheets[s_idx].set_cell(
            addr,
            StoredCell {
                raw_formula: None,
                value: CellValue::Number(val),
                style: existing_style,
                is_spill_ghost: false,
            },
        );
        let pk = addr.pack(sid);
        self.dag.clear_target(pk);
        self.asts.remove(&pk);
        self.recalc_from(&[pk]);
    }

    /// Numerically solves for the changing cell value that drives the target formula cell to `desired_value`.
    pub fn goal_seek(
        &mut self,
        target_sheet: impl IntoSheetSelector,
        target_coord: impl IntoCellCoord,
        desired_value: f64,
        changing_sheet: impl IntoSheetSelector,
        changing_coord: impl IntoCellCoord,
        options: GoalSeekOptions,
    ) -> Result<GoalSeekReport, EngineError> {
        let t_sid = target_sheet.resolve_sheet(self)?;
        let t_addr = target_coord.resolve_addr()?;
        let c_sid = changing_sheet.resolve_sheet(self)?;
        let c_addr = changing_coord.resolve_addr()?;

        if options.commit_solution {
            self.verify_sheet_cell_write_allowed(c_sid, c_addr)?;
        }

        let before_cp = self.capture_checkpoint();
        let x0_raw = self.read_numeric_cell(c_sid, c_addr).unwrap_or(0.0);
        let mut x_prev = clamp_bounds(x0_raw, options.lower_bound, options.upper_bound);

        let eval_f = |eng: &mut Self, x: f64| -> Option<(f64, f64)> {
            eng.set_trial_number(c_sid, c_addr, x);
            let y = eng.read_numeric_cell(t_sid, t_addr)?;
            Some((y, y - desired_value))
        };

        let (mut best_y, mut f_prev) = match eval_f(self, x_prev) {
            Some(pair) => pair,
            None => {
                self.restore_checkpoint(before_cp);
                return Err(EngineError::GoalSeekDidNotConverge {
                    iterations: 0,
                    residual: f64::NAN,
                });
            }
        };
        let mut best_x = x_prev;
        let mut best_abs_err = f_prev.abs();

        if best_abs_err <= options.tolerance {
            self.restore_checkpoint(before_cp);
            if options.commit_solution {
                self.put_cell(
                    c_sid,
                    c_addr,
                    CellInput::Value(CellValue::Number(best_x)),
                    None,
                );
            }
            return Ok(GoalSeekReport {
                converged: true,
                solution_input: best_x,
                achieved_target: best_y,
                residual: f_prev,
                iterations: 0,
            });
        }

        let step = if options.initial_step.abs() > 1e-12 {
            options.initial_step
        } else {
            (x_prev.abs() * 0.1).max(1.0)
        };
        let mut x_curr = clamp_bounds(x_prev + step, options.lower_bound, options.upper_bound);
        if (x_curr - x_prev).abs() < 1e-14 {
            x_curr = clamp_bounds(x_prev - step, options.lower_bound, options.upper_bound);
        }

        let (mut y_curr, mut f_curr) = eval_f(self, x_curr).unwrap_or((best_y, f_prev));
        if f_curr.abs() < best_abs_err {
            best_abs_err = f_curr.abs();
            best_x = x_curr;
            best_y = y_curr;
        }

        let mut bracket: Option<(f64, f64, f64, f64)> =
            if (f_prev > 0.0 && f_curr < 0.0) || (f_prev < 0.0 && f_curr > 0.0) {
                Some((x_prev, f_prev, x_curr, f_curr))
            } else {
                None
            };

        let mut iter = 1u32;
        while iter < options.max_iterations && best_abs_err > options.tolerance {
            iter += 1;

            let next_x = if let Some((a, fa, b, fb)) = bracket {
                let sec = if (fb - fa).abs() > 1e-15 {
                    b - fb * (b - a) / (fb - fa)
                } else {
                    0.5 * (a + b)
                };
                let lo = a.min(b);
                let hi = a.max(b);
                let margin = 0.05 * (hi - lo);
                if sec > lo + margin && sec < hi - margin {
                    sec
                } else {
                    0.5 * (a + b)
                }
            } else {
                let df = f_curr - f_prev;
                if df.abs() > 1e-14 {
                    let raw_step = -f_curr * (x_curr - x_prev) / df;
                    let max_jump = ((x_curr - x_prev).abs() * 16.0).max(100.0);
                    x_curr + raw_step.clamp(-max_jump, max_jump)
                } else {
                    let probe = (iter as f64) * step * (if iter % 2 == 0 { 1.5 } else { -1.5 });
                    x_curr + probe
                }
            };

            let cand_x = clamp_bounds(next_x, options.lower_bound, options.upper_bound);
            if let Some((yc, fc)) = eval_f(self, cand_x) {
                if fc.abs() < best_abs_err {
                    best_abs_err = fc.abs();
                    best_x = cand_x;
                    best_y = yc;
                }

                if let Some((a, fa, b, fb)) = bracket {
                    if (fa > 0.0 && fc < 0.0) || (fa < 0.0 && fc > 0.0) {
                        bracket = Some((a, fa, cand_x, fc));
                    } else {
                        bracket = Some((cand_x, fc, b, fb));
                    }
                } else if (f_curr > 0.0 && fc < 0.0) || (f_curr < 0.0 && fc > 0.0) {
                    bracket = Some((x_curr, f_curr, cand_x, fc));
                }

                x_prev = x_curr;
                f_prev = f_curr;
                x_curr = cand_x;
                y_curr = yc;
                f_curr = fc;
                let _ = y_curr;
            } else {
                x_curr = 0.5 * (x_curr + best_x);
            }
        }

        let residual = best_y - desired_value;
        let converged = residual.abs() <= options.tolerance;
        self.restore_checkpoint(before_cp);

        if converged && options.commit_solution {
            self.put_cell(
                c_sid,
                c_addr,
                CellInput::Value(CellValue::Number(best_x)),
                None,
            );
        }

        if !converged {
            return Err(EngineError::GoalSeekDidNotConverge {
                iterations: iter,
                residual,
            });
        }

        Ok(GoalSeekReport {
            converged,
            solution_input: best_x,
            achieved_target: best_y,
            residual,
            iterations: iter,
        })
    }

    /// Evaluates a one-variable What-If Data Table across `input_values` without permanently mutating the workbook.
    pub fn evaluate_data_table_1d(
        &mut self,
        input_sheet: impl IntoSheetSelector,
        input_coord: impl IntoCellCoord,
        input_values: &[f64],
        formula_coords: &[(SheetId, CellAddr)],
    ) -> Result<DataTable1DResult, EngineError> {
        let in_sid = input_sheet.resolve_sheet(self)?;
        let in_addr = input_coord.resolve_addr()?;
        let cp = self.capture_checkpoint();

        let mut rows = Vec::with_capacity(input_values.len());
        for &val in input_values {
            self.set_trial_number(in_sid, in_addr, val);
            let mut row_out = Vec::with_capacity(formula_coords.len());
            for &(fsid, faddr) in formula_coords {
                let v = self
                    .sheets
                    .get(fsid.0 as usize)
                    .map(|sh| sh.get_value(faddr))
                    .unwrap_or(CellValue::Blank);
                row_out.push(v);
            }
            rows.push(row_out);
        }

        self.restore_checkpoint(cp);
        Ok(DataTable1DResult {
            input_values: input_values.to_vec(),
            formula_outputs: rows,
        })
    }

    /// Evaluates a two-variable What-If Data Table across `row_values` and `col_values` without permanently mutating the workbook.
    pub fn evaluate_data_table_2d(
        &mut self,
        row_input: (impl IntoSheetSelector, impl IntoCellCoord),
        row_values: &[f64],
        col_input: (impl IntoSheetSelector, impl IntoCellCoord),
        col_values: &[f64],
        formula_cell: (impl IntoSheetSelector, impl IntoCellCoord),
    ) -> Result<DataTable2DResult, EngineError> {
        let (row_input_sheet, row_input_coord) = row_input;
        let (col_input_sheet, col_input_coord) = col_input;
        let (formula_sheet, formula_coord) = formula_cell;
        let r_sid = row_input_sheet.resolve_sheet(self)?;
        let r_addr = row_input_coord.resolve_addr()?;
        let c_sid = col_input_sheet.resolve_sheet(self)?;
        let c_addr = col_input_coord.resolve_addr()?;
        let f_sid = formula_sheet.resolve_sheet(self)?;
        let f_addr = formula_coord.resolve_addr()?;

        let cp = self.capture_checkpoint();
        let mut grid = Vec::with_capacity(row_values.len());

        for &rv in row_values {
            self.set_trial_number(r_sid, r_addr, rv);
            let mut row_cells = Vec::with_capacity(col_values.len());
            for &cv in col_values {
                self.set_trial_number(c_sid, c_addr, cv);
                row_cells.push(self.sheets[f_sid.0 as usize].get_value(f_addr));
            }
            grid.push(row_cells);
        }

        self.restore_checkpoint(cp);
        Ok(DataTable2DResult {
            row_inputs: row_values.to_vec(),
            col_inputs: col_values.to_vec(),
            grid,
        })
    }

    /// Evaluates a 2D What-If Data Table and writes its computed results directly into `table_rect`.
    pub fn materialize_data_table_2d(
        &mut self,
        table_sheet: impl IntoSheetSelector,
        table_rect: CellRect,
        row_header_input_coord: impl IntoCellCoord,
        col_side_input_coord: impl IntoCellCoord,
    ) -> Result<DataTable2DResult, EngineError> {
        let sid = table_sheet.resolve_sheet(self)?;
        let col_hdr_input = row_header_input_coord.resolve_addr()?;
        let row_side_input = col_side_input_coord.resolve_addr()?;
        if table_rect.max_row <= table_rect.min_row || table_rect.max_col <= table_rect.min_col {
            return Err(EngineError::InvalidActionPayload(
                "2D data table requires at least 2 rows and 2 columns".to_owned(),
            ));
        }

        for r in (table_rect.min_row + 1)..=table_rect.max_row {
            for c in (table_rect.min_col + 1)..=table_rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }

        let top_left_formula = CellAddr {
            row: table_rect.min_row,
            col: table_rect.min_col,
        };
        let mut side_vals = Vec::new();
        for r in (table_rect.min_row + 1)..=table_rect.max_row {
            let v = self
                .read_numeric_cell(
                    sid,
                    CellAddr {
                        row: r,
                        col: table_rect.min_col,
                    },
                )
                .unwrap_or(0.0);
            side_vals.push(v);
        }
        let mut hdr_vals = Vec::new();
        for c in (table_rect.min_col + 1)..=table_rect.max_col {
            let v = self
                .read_numeric_cell(
                    sid,
                    CellAddr {
                        row: table_rect.min_row,
                        col: c,
                    },
                )
                .unwrap_or(0.0);
            hdr_vals.push(v);
        }

        let computed = self.evaluate_data_table_2d(
            (sid, row_side_input),
            &side_vals,
            (sid, col_hdr_input),
            &hdr_vals,
            (sid, top_left_formula),
        )?;

        let grid_clone = computed.grid.clone();
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for (ri, row_out) in grid_clone.into_iter().enumerate() {
                for (ci, val) in row_out.into_iter().enumerate() {
                    let addr = CellAddr {
                        row: table_rect.min_row + 1 + (ri as u32),
                        col: table_rect.min_col + 1 + (ci as u16),
                    };
                    let st = eng.sheets[s_idx]
                        .get(addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            raw_formula: None,
                            value: val,
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok(computed)
    }

    /// Inserts or replaces a named What-If `ScenarioSpec`.
    pub fn upsert_scenario(&mut self, spec: ScenarioSpec) -> Result<(), EngineError> {
        if spec.name.trim().is_empty() {
            return Err(EngineError::InvalidActionPayload(
                "scenario name cannot be empty".to_owned(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            let key = spec.name.to_uppercase();
            eng.editor_meta.scenarios.insert(key, spec);
            Ok(())
        })
    }

    /// Deletes a named What-If scenario, returning `true` if one existed.
    pub fn delete_scenario(&mut self, name: &str) -> Result<bool, EngineError> {
        let key = name.trim().to_uppercase();
        self.run_checkpointed_edit(|eng| Ok(eng.editor_meta.scenarios.remove(&key).is_some()))
    }

    /// Returns all What-If scenarios registered in the workbook.
    pub fn scenarios(&self) -> Vec<&ScenarioSpec> {
        self.editor_meta.scenarios.values().collect()
    }

    /// Applies the cell values stored in the named scenario and recalculates formulas.
    pub fn apply_scenario(&mut self, name: &str) -> Result<(), EngineError> {
        let key = name.trim().to_uppercase();
        let spec = self
            .editor_meta
            .scenarios
            .get(&key)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidActionPayload(format!("scenario '{}' not found", name))
            })?;

        for entry in &spec.changing_cells {
            self.verify_sheet_cell_write_allowed(entry.sheet, entry.addr)?;
        }

        self.run_checkpointed_edit(|eng| {
            for entry in spec.changing_cells {
                let s_idx = entry.sheet.0 as usize;
                if s_idx < eng.sheets.len() {
                    let st = eng.sheets[s_idx]
                        .get(entry.addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        entry.addr,
                        StoredCell {
                            raw_formula: None,
                            value: entry.value,
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Evaluates every registered scenario and writes a comparative summary table to a new worksheet.
    pub fn generate_scenario_summary_sheet(
        &mut self,
        summary_sheet_name: &str,
        result_cells: &[(SheetId, CellAddr)],
    ) -> Result<SheetId, EngineError> {
        let scenarios: Vec<ScenarioSpec> = self.editor_meta.scenarios.values().cloned().collect();
        if scenarios.is_empty() {
            return Err(EngineError::InvalidActionPayload(
                "no scenarios registered for scenario summary".to_owned(),
            ));
        }

        let mut all_changing: Vec<(SheetId, CellAddr)> = Vec::new();
        for sc in &scenarios {
            for entry in &sc.changing_cells {
                if !all_changing.contains(&(entry.sheet, entry.addr)) {
                    all_changing.push((entry.sheet, entry.addr));
                }
            }
        }

        let base_cp = self.capture_checkpoint();
        let current_changing: Vec<CellValue> = all_changing
            .iter()
            .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
            .collect();
        let current_results: Vec<CellValue> = result_cells
            .iter()
            .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
            .collect();

        let mut sc_changing_cols: Vec<Vec<CellValue>> = Vec::with_capacity(scenarios.len());
        let mut sc_result_cols: Vec<Vec<CellValue>> = Vec::with_capacity(scenarios.len());

        for sc in &scenarios {
            self.restore_checkpoint(base_cp.clone());
            for entry in &sc.changing_cells {
                let s_idx = entry.sheet.0 as usize;
                if s_idx < self.sheets.len() {
                    let st = self.sheets[s_idx]
                        .get(entry.addr)
                        .map(|c| c.style)
                        .unwrap_or_default();
                    self.sheets[s_idx].set_cell(
                        entry.addr,
                        StoredCell {
                            raw_formula: None,
                            value: entry.value.clone(),
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            self.rebuild_all_formula_bindings_and_recalc();
            sc_changing_cols.push(
                all_changing
                    .iter()
                    .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
                    .collect(),
            );
            sc_result_cols.push(
                result_cells
                    .iter()
                    .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
                    .collect(),
            );
        }
        self.restore_checkpoint(base_cp);

        let sum_sid = self.insert_sheet_at(self.sheets.len(), summary_sheet_name)?;
        let hdr_style = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .color("#FFFFFF")
            .fill("#2F5597");
        let sub_style = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .fill("#D9E1F2");

        let hdr_sid = self.styles.intern_style(&hdr_style);
        let sub_sid = self.styles.intern_style(&sub_style);

        let s_idx = sum_sid.0 as usize;
        self.sheets[s_idx].set_cell(
            CellAddr { row: 1, col: 1 },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Scenario Summary".to_owned()),
                style: hdr_sid,
                is_spill_ghost: false,
            },
        );
        self.sheets[s_idx].set_cell(
            CellAddr { row: 2, col: 2 },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Current Values".to_owned()),
                style: hdr_sid,
                is_spill_ghost: false,
            },
        );
        for (idx, sc) in scenarios.iter().enumerate() {
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: 2,
                    col: 3 + (idx as u16),
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(sc.name.clone()),
                    style: hdr_sid,
                    is_spill_ghost: false,
                },
            );
        }

        let mut cur_row = 3u32;
        self.sheets[s_idx].set_cell(
            CellAddr {
                row: cur_row,
                col: 1,
            },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Changing Cells:".to_owned()),
                style: sub_sid,
                is_spill_ghost: false,
            },
        );
        cur_row += 1;

        for (c_idx, &(csid, caddr)) in all_changing.iter().enumerate() {
            let label = format!(
                "{}!${}${}",
                self.sheets[csid.0 as usize].name,
                col_to_letters(caddr.col),
                caddr.row
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 1,
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(label),
                    style: sub_sid,
                    is_spill_ghost: false,
                },
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 2,
                },
                StoredCell {
                    raw_formula: None,
                    value: current_changing[c_idx].clone(),
                    style: Default::default(),
                    is_spill_ghost: false,
                },
            );
            for (sc_idx, col_vals) in sc_changing_cols.iter().enumerate() {
                self.sheets[s_idx].set_cell(
                    CellAddr {
                        row: cur_row,
                        col: 3 + (sc_idx as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: col_vals[c_idx].clone(),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
            cur_row += 1;
        }

        self.sheets[s_idx].set_cell(
            CellAddr {
                row: cur_row,
                col: 1,
            },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Result Cells:".to_owned()),
                style: sub_sid,
                is_spill_ghost: false,
            },
        );
        cur_row += 1;

        for (r_idx, &(rsid, raddr)) in result_cells.iter().enumerate() {
            let label = format!(
                "{}!${}${}",
                self.sheets[rsid.0 as usize].name,
                col_to_letters(raddr.col),
                raddr.row
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 1,
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(label),
                    style: sub_sid,
                    is_spill_ghost: false,
                },
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 2,
                },
                StoredCell {
                    raw_formula: None,
                    value: current_results[r_idx].clone(),
                    style: Default::default(),
                    is_spill_ghost: false,
                },
            );
            for (sc_idx, col_vals) in sc_result_cols.iter().enumerate() {
                self.sheets[s_idx].set_cell(
                    CellAddr {
                        row: cur_row,
                        col: 3 + (sc_idx as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: col_vals[r_idx].clone(),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
            cur_row += 1;
        }

        Ok(sum_sid)
    }
}
