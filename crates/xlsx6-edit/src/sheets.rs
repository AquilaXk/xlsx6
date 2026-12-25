use std::collections::HashMap;

use xlsx6_formula::{
    delete_sheet_in_expr, parse_formula, quote_sheet_name, rename_sheet_in_expr,
    stringify_formula_a1,
};
use xlsx6_grid::{
    CellAddr, ColorSpec, FreezePane, HyperlinkTarget, PaneQuadrant, PaneSelectionSpec, PaneState,
    SheetId, SheetPaneSpec, SheetVisibility, SparseSheet, Sqref,
};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Validates and trims a spreadsheet worksheet name against length and forbidden-character rules.
pub fn validate_excel_sheet_name(raw: &str) -> Result<String, EngineError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(EngineError::InvalidSheetName(
            "worksheet name cannot be empty".to_owned(),
        ));
    }
    let char_cnt = raw.chars().count();
    if char_cnt > 31 {
        return Err(EngineError::InvalidSheetName(format!(
            "worksheet name '{}' exceeds 31 characters ({})",
            raw, char_cnt
        )));
    }
    if raw.starts_with('\'') || raw.ends_with('\'') {
        return Err(EngineError::InvalidSheetName(format!(
            "worksheet name '{}' cannot start or end with a single quote",
            raw
        )));
    }
    for ch in raw.chars() {
        if matches!(ch, ':' | '\\' | '/' | '?' | '*' | '[' | ']') {
            return Err(EngineError::InvalidSheetName(format!(
                "worksheet name '{}' contains forbidden character '{}'",
                raw, ch
            )));
        }
    }
    if raw.eq_ignore_ascii_case("History") {
        return Err(EngineError::InvalidSheetName(
            "'History' is a reserved spreadsheet worksheet name".to_owned(),
        ));
    }
    Ok(raw.to_owned())
}

impl WorkbookEngine {
    /// Inserts a new empty worksheet at 0-based tab `index` and returns its `SheetId`.
    pub fn insert_sheet_at(
        &mut self,
        index: usize,
        name: impl Into<String>,
    ) -> Result<SheetId, EngineError> {
        let valid_name = validate_excel_sheet_name(&name.into())?;
        if self
            .sheets
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&valid_name))
        {
            return Err(EngineError::DuplicateSheetName(valid_name));
        }
        let insert_idx = index.min(self.sheets.len());
        self.run_checkpointed_edit(|eng| {
            eng.sheets.insert(insert_idx, SparseSheet::new(valid_name));
            let shift_sid = |sid: SheetId| -> SheetId {
                if (sid.0 as usize) >= insert_idx {
                    SheetId(sid.0 + 1)
                } else {
                    sid
                }
            };
            eng.remap_sheet_ids_after_reorder(&shift_sid);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(SheetId(insert_idx as u16))
        })
    }

    /// Renames `sheet` to `new_name` and rewrites cross-sheet formula references across the workbook.
    pub fn rename_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        new_name: impl Into<String>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let valid = validate_excel_sheet_name(&new_name.into())?;
        let old_name = self.sheets[sid.0 as usize].name.clone();
        if old_name == valid {
            return Ok(());
        }
        if self
            .sheets
            .iter()
            .enumerate()
            .any(|(idx, s)| idx != (sid.0 as usize) && s.name.eq_ignore_ascii_case(&valid))
        {
            return Err(EngineError::DuplicateSheetName(valid));
        }

        self.run_checkpointed_edit(|eng| {
            eng.sheets[sid.0 as usize].name = valid.clone();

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
                        let rw = rename_sheet_in_expr(&ast, &old_name, &valid);
                        let new_str = stringify_formula_a1(&rw);
                        if new_str != rf {
                            if let Some(mut cell) = eng.sheets[s_idx].get(addr).cloned() {
                                cell.raw_formula = Some(new_str);
                                eng.sheets[s_idx].set_cell(addr, cell);
                            }
                        }
                    }
                }

                for hl in &mut eng.sheets[s_idx].hyperlinks {
                    if let HyperlinkTarget::InternalLocation(ref mut loc) = hl.target {
                        if let Some(bang) = loc.find('!') {
                            let sh_part = loc[..bang].trim().trim_matches('\'').replace("''", "'");
                            if sh_part.eq_ignore_ascii_case(&old_name) {
                                *loc = format!("{}!{}", quote_sheet_name(&valid), &loc[bang + 1..]);
                            }
                        }
                    }
                }
            }

            for rec in &mut eng.defined_name_records {
                let f_eq = if rec.formula.starts_with('=') {
                    rec.formula.clone()
                } else {
                    format!("={}", rec.formula)
                };
                if let Ok(ast) = parse_formula(&f_eq) {
                    let rw = rename_sheet_in_expr(&ast, &old_name, &valid);
                    let s = stringify_formula_a1(&rw);
                    rec.formula = s.strip_prefix('=').unwrap_or(&s).to_owned();
                }
            }
            eng.scoped_defined_names = eng
                .defined_name_records
                .iter()
                .map(|r| (r.name.clone(), r.local_sheet_id, r.formula.clone()))
                .collect();

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Deletes `sheet` (preventing deletion of the last visible sheet) and updates sheet indices and formulas.
    pub fn delete_sheet(&mut self, sheet: impl IntoSheetSelector) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if self.sheets.len() <= 1 {
            return Err(EngineError::CannotDeleteLastVisibleSheet);
        }
        let visible_remaining = self
            .sheets
            .iter()
            .enumerate()
            .filter(|&(idx, s)| idx != (sid.0 as usize) && s.visibility == SheetVisibility::Visible)
            .count();
        if visible_remaining == 0 {
            return Err(EngineError::CannotDeleteLastVisibleSheet);
        }

        let deleted_idx = sid.0 as usize;
        let deleted_name = self.sheets[deleted_idx].name.clone();

        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();
            eng.sheets.remove(deleted_idx);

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
                        let rw = delete_sheet_in_expr(&ast, &deleted_name);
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

            eng.tables.retain(|t| t.sheet_id != sid);
            for t in &mut eng.tables {
                if (t.sheet_id.0 as usize) > deleted_idx {
                    t.sheet_id = SheetId(t.sheet_id.0 - 1);
                }
            }

            eng.defined_name_records
                .retain(|r| r.local_sheet_id != Some(sid.0));
            for r in &mut eng.defined_name_records {
                if let Some(lsid) = r.local_sheet_id {
                    if (lsid as usize) > deleted_idx {
                        r.local_sheet_id = Some(lsid - 1);
                    }
                }
                let f_eq = if r.formula.starts_with('=') {
                    r.formula.clone()
                } else {
                    format!("={}", r.formula)
                };
                if let Ok(ast) = parse_formula(&f_eq) {
                    let rw = delete_sheet_in_expr(&ast, &deleted_name);
                    let s = stringify_formula_a1(&rw);
                    r.formula = s.strip_prefix('=').unwrap_or(&s).to_owned();
                }
            }
            eng.scoped_defined_names = eng
                .defined_name_records
                .iter()
                .map(|r| (r.name.clone(), r.local_sheet_id, r.formula.clone()))
                .collect();

            let mut next_def_ranges = HashMap::new();
            for ((scope_opt, key), (target_sid, rect)) in eng.defined_ranges.drain() {
                if scope_opt == Some(sid) || target_sid == sid {
                    continue;
                }
                let mapped_scope = scope_opt.map(|sc| {
                    if (sc.0 as usize) > deleted_idx {
                        SheetId(sc.0 - 1)
                    } else {
                        sc
                    }
                });
                let mapped_target = if (target_sid.0 as usize) > deleted_idx {
                    SheetId(target_sid.0 - 1)
                } else {
                    target_sid
                };
                next_def_ranges.insert((mapped_scope, key), (mapped_target, rect));
            }
            eng.defined_ranges = next_def_ranges;

            let mut next_modes = HashMap::new();
            for (pk, fm) in eng.formula_modes.drain() {
                if pk.sheet() == sid {
                    continue;
                }
                let ns = if (pk.sheet().0 as usize) > deleted_idx {
                    SheetId(pk.sheet().0 - 1)
                } else {
                    pk.sheet()
                };
                next_modes.insert(pk.addr().pack(ns), fm);
            }
            eng.formula_modes = next_modes;
            eng.editor_meta.remove_and_shift_sheet(sid);

            if (eng.workbook_view.active_tab as usize) >= eng.sheets.len() {
                eng.workbook_view.active_tab = (eng.sheets.len() - 1) as u16;
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Duplicates `sheet` (cells, styles, and metadata) into a new worksheet and returns its `SheetId`.
    pub fn duplicate_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        explicit_name: Option<&str>,
    ) -> Result<SheetId, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let src_name = self.sheets[sid.0 as usize].name.clone();
        let target_name = match explicit_name {
            Some(n) => {
                let valid = validate_excel_sheet_name(n)?;
                if self
                    .sheets
                    .iter()
                    .any(|s| s.name.eq_ignore_ascii_case(&valid))
                {
                    return Err(EngineError::DuplicateSheetName(valid));
                }
                valid
            }
            None => {
                let base_stem: String = src_name.chars().take(25).collect();
                let mut seq = 2usize;
                loop {
                    let cand = format!("{} ({})", base_stem, seq);
                    if !self
                        .sheets
                        .iter()
                        .any(|s| s.name.eq_ignore_ascii_case(&cand))
                    {
                        break cand;
                    }
                    seq += 1;
                }
            }
        };

        let insert_idx = (sid.0 as usize) + 1;
        self.run_checkpointed_edit(|eng| {
            let mut cloned = eng.sheets[sid.0 as usize].clone();
            cloned.name = target_name;
            cloned.sheet_view.tab_selected = false;
            eng.sheets.insert(insert_idx, cloned);

            let shift_sid = |s: SheetId| -> SheetId {
                if (s.0 as usize) >= insert_idx {
                    SheetId(s.0 + 1)
                } else {
                    s
                }
            };
            eng.remap_sheet_ids_after_reorder(&shift_sid);
            eng.editor_meta
                .clone_sheet_metadata(sid, SheetId(insert_idx as u16));
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(SheetId(insert_idx as u16))
        })
    }

    /// Moves `sheet` to 0-based tab `target_index` and remaps all sheet-indexed references.
    pub fn reorder_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        target_index: usize,
    ) -> Result<SheetId, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let from_idx = sid.0 as usize;
        let to_idx = target_index.min(self.sheets.len().saturating_sub(1));
        if from_idx == to_idx {
            return Ok(sid);
        }
        self.run_checkpointed_edit(|eng| {
            let moved = eng.sheets.remove(from_idx);
            eng.sheets.insert(to_idx, moved);
            let map_fn = |old: SheetId| -> SheetId {
                let idx = old.0 as usize;
                let mapped = if idx == from_idx {
                    to_idx
                } else if from_idx < to_idx && idx > from_idx && idx <= to_idx {
                    idx - 1
                } else if to_idx < from_idx && idx >= to_idx && idx < from_idx {
                    idx + 1
                } else {
                    idx
                };
                SheetId(mapped as u16)
            };
            eng.remap_sheet_ids_after_reorder(&map_fn);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(SheetId(to_idx as u16))
        })
    }

    pub(crate) fn remap_sheet_ids_after_reorder(&mut self, map_fn: &dyn Fn(SheetId) -> SheetId) {
        for t in &mut self.tables {
            t.sheet_id = map_fn(t.sheet_id);
        }
        for r in &mut self.defined_name_records {
            if let Some(lsid) = r.local_sheet_id {
                r.local_sheet_id = Some(map_fn(SheetId(lsid)).0);
            }
        }
        self.scoped_defined_names = self
            .defined_name_records
            .iter()
            .map(|r| (r.name.clone(), r.local_sheet_id, r.formula.clone()))
            .collect();

        let mut next_def_ranges = HashMap::with_capacity(self.defined_ranges.len());
        for ((sc_opt, k), (tsid, rect)) in self.defined_ranges.drain() {
            next_def_ranges.insert((sc_opt.map(map_fn), k), (map_fn(tsid), rect));
        }
        self.defined_ranges = next_def_ranges;

        let mut next_modes = HashMap::with_capacity(self.formula_modes.len());
        for (pk, fm) in self.formula_modes.drain() {
            next_modes.insert(pk.addr().pack(map_fn(pk.sheet())), fm);
        }
        self.formula_modes = next_modes;
        self.editor_meta.remap_sheets(map_fn);
    }

    /// Sets or clears the worksheet tab color on `sheet`.
    pub fn set_sheet_tab_color(
        &mut self,
        sheet: impl IntoSheetSelector,
        color: Option<ColorSpec>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            eng.sheets[sid.0 as usize].tab_color = color;
            Ok(())
        })
    }

    /// Sets the view zoom percentage (clamped to valid spreadsheet bounds) on `sheet`.
    pub fn set_sheet_zoom(
        &mut self,
        sheet: impl IntoSheetSelector,
        zoom_pct: u16,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let clamped = zoom_pct.clamp(10, 400);
        self.run_checkpointed_edit(|eng| {
            eng.sheets[sid.0 as usize].sheet_view.zoom_scale = Some(clamped);
            eng.sheets[sid.0 as usize].sheet_view.zoom_scale_normal = Some(clamped);
            Ok(())
        })
    }

    /// Freezes the top `frozen_rows` rows and leftmost `frozen_cols` columns on `sheet`.
    pub fn freeze_rows_and_cols(
        &mut self,
        sheet: impl IntoSheetSelector,
        frozen_rows: u32,
        frozen_cols: u16,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let tlc = CellAddr::new(frozen_rows.saturating_add(1), frozen_cols.saturating_add(1))?;
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            if frozen_rows == 0 && frozen_cols == 0 {
                eng.sheets[s_idx].freeze_pane = None;
                eng.sheets[s_idx].sheet_view.pane = None;
            } else {
                let quad = match (frozen_cols > 0, frozen_rows > 0) {
                    (true, true) => PaneQuadrant::BottomRight,
                    (false, true) => PaneQuadrant::BottomLeft,
                    (true, false) => PaneQuadrant::TopRight,
                    (false, false) => PaneQuadrant::TopLeft,
                };
                eng.sheets[s_idx].freeze_pane = Some(FreezePane {
                    top_left_cell: tlc,
                    x_split: frozen_cols,
                    y_split: frozen_rows,
                });
                eng.sheets[s_idx].sheet_view.pane = Some(SheetPaneSpec {
                    x_split: frozen_cols as f64,
                    y_split: frozen_rows as f64,
                    top_left_cell: Some(tlc),
                    active_pane: quad,
                    state: PaneState::Frozen,
                });
            }
            Ok(())
        })
    }

    /// Updates the active cell and selection `Sqref` recorded on `sheet`.
    pub fn set_active_selection(
        &mut self,
        sheet: impl IntoSheetSelector,
        active_cell: CellAddr,
        sqref: Sqref,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let sv = &mut eng.sheets[sid.0 as usize].sheet_view;
            let quad = sv.pane.map(|p| p.active_pane);
            sv.selections.retain(|s| s.pane != quad);
            sv.selections.push(PaneSelectionSpec {
                pane: quad,
                active_cell: Some(active_cell),
                sqref: Some(sqref),
            });
            Ok(())
        })
    }
}
