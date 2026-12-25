use std::collections::HashSet;

use xlsx6_formula::{
    evaluate_cell_conditional_formatting, evaluate_cell_with_mode, parse_formula, DepGraph,
    EvalOutput, FormulaEvalMode, QueryPlanContext,
};
use xlsx6_grid::{
    apply_auto_filter_to_sheet, current_now_serial_with_system, sort_sheet_rows_in_place,
    AutoFilterSpec, CalcError, CalcMode, CalcPrSpec, CellAddr, CellRect, CellValue,
    ConditionalFormattingBlock, DefinedNameRecord, DxfId, DxfSpec, ExtendedCellStyle,
    HyperlinkSpec, PackedCoord, SheetId, SheetVisibility, SortStateSpec, StoredCell, StyleId,
    TableSpec, WorkbookViewSpec,
};

use crate::{
    AtomicUndo, EditTransaction, EngineError, IntoCellCoord, IntoSheetSelector, WorkbookCheckpoint,
    WorkbookEngine,
};

impl WorkbookEngine {
    /// Reverts the most recent undoable transaction and returns `true` if one was undone.
    pub fn undo(&mut self) -> bool {
        let mut tx = match self.undo_stack.pop() {
            Some(t) => t,
            None => return false,
        };
        let mut dirty = Vec::new();
        for op in tx.ops.iter_mut().rev() {
            match op {
                AtomicUndo::Cell { coord, before, .. } => {
                    let cleared = self.apply_raw_cell_state(*coord, before.clone());
                    dirty.push(*coord);
                    dirty.extend(cleared);
                }
                AtomicUndo::MergeAdded { sheet, rect } => {
                    if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
                        sh.merges.retain(|m| m != rect);
                    }
                }
                AtomicUndo::FullState(snap) => {
                    let after_snap = Box::new(self.capture_checkpoint());
                    let prev = std::mem::replace(snap, after_snap);
                    self.restore_checkpoint(*prev);
                }
            }
        }
        if !dirty.is_empty() {
            self.recalc_from(&dirty);
        }
        self.redo_stack.push(tx);
        true
    }

    /// Reapplies the most recently undone transaction and returns `true` if one was redone.
    pub fn redo(&mut self) -> bool {
        let mut tx = match self.redo_stack.pop() {
            Some(t) => t,
            None => return false,
        };
        let mut dirty = Vec::new();
        for op in tx.ops.iter_mut() {
            match op {
                AtomicUndo::Cell { coord, after, .. } => {
                    let cleared = self.apply_raw_cell_state(*coord, after.clone());
                    dirty.push(*coord);
                    dirty.extend(cleared);
                }
                AtomicUndo::MergeAdded { sheet, rect } => {
                    if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
                        sh.add_merge(*rect);
                    }
                }
                AtomicUndo::FullState(snap) => {
                    let before_snap = Box::new(self.capture_checkpoint());
                    let next = std::mem::replace(snap, before_snap);
                    self.restore_checkpoint(*next);
                }
            }
        }
        if !dirty.is_empty() {
            self.recalc_from(&dirty);
        }
        self.undo_stack.push(tx);
        true
    }

    fn clear_spill_ghosts_for(&mut self, anchor: PackedCoord) -> Vec<PackedCoord> {
        let mut cleared = Vec::new();
        let clean = anchor.without_anchors();
        if let Some(rect) = self.spill_rects.remove(&clean) {
            let sid = clean.sheet();
            let s_idx = sid.0 as usize;
            let anchor_addr = clean.addr();
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let pos = CellAddr { row: r, col: c };
                    if pos == anchor_addr {
                        continue;
                    }
                    if let Some(existing) = self.sheets[s_idx].get(pos).cloned() {
                        if existing.is_spill_ghost {
                            if existing.style.0 > 0 {
                                self.sheets[s_idx].set_cell(
                                    pos,
                                    StoredCell {
                                        raw_formula: None,
                                        value: CellValue::Blank,
                                        style: existing.style,
                                        is_spill_ghost: false,
                                    },
                                );
                            } else {
                                self.sheets[s_idx].clear_cell(pos);
                            }
                            cleared.push(pos.pack(sid));
                        }
                    }
                }
            }
        }
        cleared
    }

    pub(crate) fn apply_raw_cell_state(
        &mut self,
        coord: PackedCoord,
        state: Option<StoredCell>,
    ) -> Vec<PackedCoord> {
        let clean = coord.without_anchors();
        let s_idx = clean.sheet().0 as usize;
        let addr = clean.addr();
        let cleared_ghosts = self.clear_spill_ghosts_for(clean);
        self.dynamic_anchors.remove(&clean);
        self.dag.clear_target(clean);
        self.asts.remove(&clean);

        match state {
            None => {
                self.sheets[s_idx].clear_cell(addr);
            }
            Some(mut cell) => {
                let parsed_opt = cell.raw_formula.as_deref().map(parse_formula);
                if let Some(res) = parsed_opt {
                    match res {
                        Ok(ast) => {
                            let cur_sid = clean.sheet();
                            let sheets_ref = &self.sheets;
                            let defs_ref = &self.defined_ranges;
                            let tbls_ref = &self.tables;
                            let dag_mut = &mut self.dag;
                            let resolve_s = |name: &str| -> Option<SheetId> {
                                sheets_ref
                                    .iter()
                                    .position(|sn| sn.name.eq_ignore_ascii_case(name))
                                    .map(|i| SheetId(i as u16))
                            };
                            let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
                                let up = name.to_ascii_uppercase();
                                defs_ref
                                    .get(&(Some(cur_sid), up.clone()))
                                    .or_else(|| defs_ref.get(&(None, up)))
                                    .copied()
                            };
                            let resolve_t = |sh: SheetId,
                                             ca: CellAddr,
                                             tn: Option<&str>|
                             -> Option<TableSpec> {
                                match tn {
                                    Some(n) => tbls_ref
                                        .iter()
                                        .find(|t| {
                                            t.name.eq_ignore_ascii_case(n)
                                                || t.display_name.eq_ignore_ascii_case(n)
                                        })
                                        .cloned(),
                                    None => tbls_ref
                                        .iter()
                                        .find(|t| t.sheet_id == sh && t.rect.contains(ca))
                                        .cloned(),
                                }
                            };
                            dag_mut.bind_expr_with_tables(
                                clean, &ast, &resolve_s, &resolve_n, &resolve_t,
                            );
                            self.asts.insert(clean, ast);
                        }
                        Err(e) => {
                            cell.value = CellValue::Error(e);
                        }
                    }
                }
                self.sheets[s_idx].set_cell(addr, cell);
            }
        }
        cleared_ghosts
    }

    /// Recalculates cells reachable from the given dirty root coordinates.
    pub fn recalc_from(&mut self, roots: &[PackedCoord]) {
        self.recalc_from_internal(roots, false);
    }

    pub(crate) fn recalc_from_internal(&mut self, roots: &[PackedCoord], force: bool) {
        if !force && self.calc_pr.calc_mode == CalcMode::Manual {
            return;
        }
        let mut pending_roots = roots.to_vec();
        let mut plan = QueryPlanContext::new();

        for _hop in 0..8 {
            if pending_roots.is_empty() {
                break;
            }
            let touched_sheets: HashSet<SheetId> =
                pending_roots.iter().map(|r| r.sheet()).collect();
            let mut expanded_roots = std::mem::take(&mut pending_roots);
            for &anc in &self.dynamic_anchors {
                if touched_sheets.contains(&anc.sheet()) {
                    expanded_roots.push(anc);
                }
            }

            for sh in &mut self.sheets {
                sh.warm_zone_maps();
            }
            let schedule = self.dag.schedule_from(&expanded_roots);
            let scheduled_set: HashSet<PackedCoord> = schedule.ordered.iter().copied().collect();
            let mut spill_dirty: Vec<PackedCoord> = Vec::new();

            for target in schedule.ordered {
                if let Some(ast) = self.asts.get(&target).cloned() {
                    let old_cleared = self.clear_spill_ghosts_for(target);
                    for gc in old_cleared {
                        if !scheduled_set.contains(&gc.without_anchors()) {
                            spill_dirty.push(gc);
                        }
                    }
                    plan.stats.formulas_evaluated += 1;
                    let sid = target.sheet();
                    let s_idx = sid.0 as usize;
                    let addr = target.addr();
                    let mode = self
                        .formula_modes
                        .get(&target)
                        .copied()
                        .unwrap_or(FormulaEvalMode::DynamicArray);
                    let evaluated = evaluate_cell_with_mode(&ast, sid, addr, self, &mut plan, mode);

                    match evaluated {
                        EvalOutput::Scalar(val) => {
                            if mode == FormulaEvalMode::DynamicArray {
                                if let Ok(rect1) =
                                    CellRect::new(addr.row, addr.col, addr.row, addr.col)
                                {
                                    self.spill_rects.insert(target, rect1);
                                }
                            }
                            if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                self.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        value: val,
                                        is_spill_ghost: false,
                                        ..existing
                                    },
                                );
                            }
                        }
                        EvalOutput::Array(grid) => {
                            self.dynamic_anchors.insert(target);
                            if self.sheets[s_idx].has_spill_blocker(addr, grid.rows, grid.cols) {
                                if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                    self.sheets[s_idx].set_cell(
                                        addr,
                                        StoredCell {
                                            value: CellValue::Error(CalcError::Spill),
                                            is_spill_ghost: false,
                                            ..existing
                                        },
                                    );
                                }
                            } else {
                                if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                    self.sheets[s_idx].set_cell(
                                        addr,
                                        StoredCell {
                                            value: grid.get(0, 0).clone(),
                                            is_spill_ghost: false,
                                            ..existing
                                        },
                                    );
                                }
                                let end_r = addr.row + grid.rows - 1;
                                let end_c = addr.col + grid.cols - 1;
                                for r_off in 0..grid.rows {
                                    for c_off in 0..grid.cols {
                                        if r_off == 0 && c_off == 0 {
                                            continue;
                                        }
                                        let pos = CellAddr {
                                            row: addr.row + r_off,
                                            col: addr.col + c_off,
                                        };
                                        let new_v = grid.get(r_off, c_off).clone();
                                        let prev_v = self.sheets[s_idx].get_value(pos);
                                        let ghost_style = self.sheets[s_idx]
                                            .get(pos)
                                            .map(|c| c.style)
                                            .unwrap_or(StyleId(0));
                                        self.sheets[s_idx].set_cell(
                                            pos,
                                            StoredCell {
                                                raw_formula: None,
                                                value: new_v.clone(),
                                                style: ghost_style,
                                                is_spill_ghost: true,
                                            },
                                        );
                                        if prev_v != new_v {
                                            let gp = pos.pack(sid);
                                            if !scheduled_set.contains(&gp.without_anchors()) {
                                                spill_dirty.push(gp);
                                            }
                                        }
                                    }
                                }
                                if let Ok(rect) = CellRect::new(addr.row, addr.col, end_r, end_c) {
                                    self.spill_rects.insert(target, rect);
                                }
                            }
                            self.sheets[s_idx].warm_zone_maps();
                        }
                        other => {
                            let val = other.into_scalar();
                            if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                self.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        value: val,
                                        is_spill_ghost: false,
                                        ..existing
                                    },
                                );
                            }
                        }
                    }
                }
            }

            if !schedule.cyclic.is_empty() {
                if self.calc_pr.iterate {
                    let max_iters = self.calc_pr.iterate_count.clamp(1, 10_000);
                    let tol = self.calc_pr.iterate_delta.abs();
                    for &cyc in &schedule.cyclic {
                        let s_idx = cyc.sheet().0 as usize;
                        let addr = cyc.addr();
                        let _ = self.clear_spill_ghosts_for(cyc);
                        if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                            if matches!(
                                existing.value,
                                CellValue::Blank | CellValue::Error(CalcError::Cycle)
                            ) {
                                self.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        value: CellValue::Number(0.0),
                                        is_spill_ghost: false,
                                        ..existing
                                    },
                                );
                            }
                        }
                    }
                    for _iter in 0..max_iters {
                        plan.clear_cse_cache();
                        let mut max_change = 0.0f64;
                        let mut any_changed = false;
                        for &cyc in &schedule.cyclic {
                            if let Some(ast) = self.asts.get(&cyc).cloned() {
                                let s_idx = cyc.sheet().0 as usize;
                                let addr = cyc.addr();
                                let prev = self.sheets[s_idx].get_value(addr);
                                plan.stats.formulas_evaluated += 1;
                                let next_v = evaluate_cell_with_mode(
                                    &ast,
                                    cyc.sheet(),
                                    addr,
                                    self,
                                    &mut plan,
                                    FormulaEvalMode::LegacyScalar,
                                )
                                .into_scalar();
                                match (&prev, &next_v) {
                                    (CellValue::Number(a), CellValue::Number(b)) => {
                                        let diff = (*b - *a).abs();
                                        if diff > max_change {
                                            max_change = diff;
                                        }
                                        if diff > 0.0 {
                                            any_changed = true;
                                        }
                                    }
                                    _ if prev != next_v => {
                                        any_changed = true;
                                        max_change = f64::INFINITY;
                                    }
                                    _ => {}
                                }
                                if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                    self.sheets[s_idx].set_cell(
                                        addr,
                                        StoredCell {
                                            value: next_v,
                                            is_spill_ghost: false,
                                            ..existing
                                        },
                                    );
                                }
                            }
                        }
                        if !any_changed || max_change <= tol {
                            break;
                        }
                    }
                    // Evaluate any non-cyclic downstream dependents of converged cyclic cells
                    let cyc_roots: Vec<PackedCoord> = schedule.cyclic.iter().copied().collect();
                    let post_cyc = self.dag.schedule_from(&cyc_roots);
                    for dep in post_cyc.ordered {
                        if let Some(ast) = self.asts.get(&dep).cloned() {
                            let _ = self.clear_spill_ghosts_for(dep);
                            let s_idx = dep.sheet().0 as usize;
                            let addr = dep.addr();
                            let mode = self
                                .formula_modes
                                .get(&dep)
                                .copied()
                                .unwrap_or(FormulaEvalMode::DynamicArray);
                            let val = evaluate_cell_with_mode(
                                &ast,
                                dep.sheet(),
                                addr,
                                self,
                                &mut plan,
                                mode,
                            )
                            .into_scalar();
                            if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                self.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        value: val,
                                        is_spill_ghost: false,
                                        ..existing
                                    },
                                );
                            }
                        }
                    }
                } else {
                    for cyc in schedule.cyclic {
                        let s_idx = cyc.sheet().0 as usize;
                        let addr = cyc.addr();
                        let _ = self.clear_spill_ghosts_for(cyc);
                        if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                            self.sheets[s_idx].set_cell(
                                addr,
                                StoredCell {
                                    value: CellValue::Error(CalcError::Cycle),
                                    is_spill_ghost: false,
                                    ..existing
                                },
                            );
                        }
                    }
                }
            }

            if spill_dirty.is_empty() {
                break;
            }
            plan.clear_cse_cache();
            pending_roots = spill_dirty;
        }
        self.last_stats = plan.stats;
    }

    /// Returns `true` if there is at least one transaction on the undo stack.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` if there is at least one transaction on the redo stack.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Returns the number of transactions currently on the undo stack.
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Returns the number of transactions currently on the redo stack.
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// Clears both the undo and redo history stacks.
    pub fn clear_undo_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Captures a full immutable workbook checkpoint for rollback/what-if simulation.
    pub fn capture_checkpoint(&self) -> WorkbookCheckpoint {
        WorkbookCheckpoint {
            sheets: self.sheets.clone(),
            styles: self.styles.clone(),
            date_1904: self.date_1904,
            date_system: self.date_system,
            workbook_content_kind: self.workbook_content_kind,
            locale: self.locale,
            pinned_now_serial: self.pinned_now_serial,
            defined_ranges: self.defined_ranges.clone(),
            defined_formulas: self.defined_formulas.clone(),
            calc_pr: self.calc_pr,
            workbook_view: self.workbook_view,
            defined_name_records: self.defined_name_records.clone(),
            scoped_defined_names: self.scoped_defined_names.clone(),
            tables: self.tables.clone(),
            formula_modes: self.formula_modes.clone(),
            spill_rects: self.spill_rects.clone(),
            dynamic_anchors: self.dynamic_anchors.clone(),
            editor_meta: self.editor_meta.clone(),
        }
    }

    /// Restores workbook state from a previously captured [`WorkbookCheckpoint`].
    pub fn restore_checkpoint(&mut self, cp: WorkbookCheckpoint) {
        self.sheets = cp.sheets;
        self.styles = cp.styles;
        self.date_1904 = cp.date_1904;
        self.date_system = cp.date_system;
        self.workbook_content_kind = cp.workbook_content_kind;
        self.locale = cp.locale;
        self.pinned_now_serial = cp.pinned_now_serial;
        self.defined_ranges = cp.defined_ranges;
        self.defined_formulas = cp.defined_formulas;
        self.calc_pr = cp.calc_pr;
        self.workbook_view = cp.workbook_view;
        self.defined_name_records = cp.defined_name_records;
        self.scoped_defined_names = cp.scoped_defined_names;
        self.tables = cp.tables;
        self.formula_modes = cp.formula_modes;
        self.spill_rects = cp.spill_rects;
        self.dynamic_anchors = cp.dynamic_anchors;
        self.editor_meta = cp.editor_meta;
        self.rebuild_dag_and_asts_without_recalc();
    }

    /// Executes a transactional mutation closure backed by an atomic full-state undo checkpoint.
    pub fn run_checkpointed_edit<T, F>(&mut self, op: F) -> Result<T, EngineError>
    where
        F: FnOnce(&mut Self) -> Result<T, EngineError>,
    {
        let before = Box::new(self.capture_checkpoint());
        match op(self) {
            Ok(out) => {
                self.undo_stack.push(EditTransaction {
                    ops: vec![AtomicUndo::FullState(before)],
                });
                self.redo_stack.clear();
                Ok(out)
            }
            Err(err) => {
                self.restore_checkpoint(*before);
                Err(err)
            }
        }
    }

    pub(crate) fn clear_all_sheet_spills(&mut self) {
        let anchors: Vec<PackedCoord> = self.spill_rects.keys().copied().collect();
        for anchor in anchors {
            self.clear_spill_ghosts_for(anchor);
        }
        self.dynamic_anchors.clear();
    }

    pub(crate) fn rebuild_dag_and_asts_without_recalc(&mut self) -> Vec<PackedCoord> {
        self.dag = DepGraph::new();
        self.asts.clear();

        let sheet_names: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
        let defs = self.defined_ranges.clone();
        let tbls = self.tables.clone();
        let resolve_s = |name: &str| -> Option<SheetId> {
            sheet_names
                .iter()
                .position(|sn| sn.eq_ignore_ascii_case(name))
                .map(|i| SheetId(i as u16))
        };
        let resolve_t = |sh: SheetId, ca: CellAddr, tn: Option<&str>| -> Option<TableSpec> {
            match tn {
                Some(n) => tbls
                    .iter()
                    .find(|t| {
                        t.name.eq_ignore_ascii_case(n) || t.display_name.eq_ignore_ascii_case(n)
                    })
                    .cloned(),
                None => tbls
                    .iter()
                    .find(|t| t.sheet_id == sh && t.rect.contains(ca))
                    .cloned(),
            }
        };

        let mut formula_roots = Vec::new();
        for idx in 0..self.sheets.len() {
            let sid = SheetId(idx as u16);
            let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
                let up = name.to_ascii_uppercase();
                defs.get(&(Some(sid), up.clone()))
                    .or_else(|| defs.get(&(None, up)))
                    .copied()
            };
            let formulas: Vec<(CellAddr, String)> = self.sheets[idx]
                .iter_all_rows()
                .into_iter()
                .flat_map(|(r, cells)| {
                    cells.into_iter().filter_map(move |(c, cell)| {
                        cell.raw_formula
                            .as_ref()
                            .map(|f| (CellAddr { row: r, col: c }, f.clone()))
                    })
                })
                .collect();

            for (addr, raw_f) in formulas {
                let packed = addr.pack(sid);
                if let Ok(ast) = parse_formula(&raw_f) {
                    self.dag
                        .bind_expr_with_tables(packed, &ast, &resolve_s, &resolve_n, &resolve_t);
                    self.asts.insert(packed, ast);
                    formula_roots.push(packed);
                }
            }
        }
        formula_roots
    }

    /// Rebuilds all formula ASTs and dependency DAG bindings across sheets, then recalculates.
    pub fn rebuild_all_formula_bindings_and_recalc(&mut self) {
        self.clear_all_sheet_spills();
        let roots = self.rebuild_dag_and_asts_without_recalc();
        for idx in 0..self.sheets.len() {
            let sid = SheetId(idx as u16);
            let bad_cells: Vec<(CellAddr, xlsx6_grid::CalcError)> = self.sheets[idx]
                .iter_all_rows()
                .into_iter()
                .flat_map(|(r, cells)| {
                    cells.into_iter().filter_map(move |(c, cell)| {
                        let addr = CellAddr { row: r, col: c };
                        match &cell.raw_formula {
                            Some(raw_f) => match parse_formula(raw_f) {
                                Ok(_) => None,
                                Err(e) => Some((addr, e)),
                            },
                            None => None,
                        }
                    })
                })
                .collect();
            for (addr, err) in bad_cells {
                if let Some(existing) = self.sheets[idx].get(addr).cloned() {
                    self.sheets[idx].set_cell(
                        addr,
                        StoredCell {
                            value: CellValue::Error(err),
                            ..existing
                        },
                    );
                }
            }
            let _ = sid;
        }
        if !roots.is_empty() {
            self.recalc_from(&roots);
        }
    }

    /// Re-evaluates all formula cells across the workbook.
    pub fn recalculate_all(&mut self) {
        if self.asts.is_empty() {
            let has_any_formula = self.sheets.iter().any(|sh| {
                sh.iter_all_rows()
                    .into_iter()
                    .any(|(_, cells)| cells.into_iter().any(|(_, c)| c.raw_formula.is_some()))
            });
            if has_any_formula {
                self.rebuild_dag_and_asts_without_recalc();
            }
        }
        let roots: Vec<PackedCoord> = self.asts.keys().copied().collect();
        if !roots.is_empty() {
            self.recalc_from_internal(&roots, true);
        }
    }

    /// Returns the active `AutoFilterSpec` on `sheet`, if configured.
    pub fn auto_filter(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<Option<&AutoFilterSpec>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].auto_filter.as_ref())
    }

    /// Sets or replaces the `AutoFilterSpec` on `sheet`.
    pub fn set_auto_filter(
        &mut self,
        sheet: impl IntoSheetSelector,
        spec: AutoFilterSpec,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].auto_filter = Some(spec);
        self.apply_auto_filter(sid)
    }

    /// Removes the auto-filter from `sheet` and restores any filter-hidden rows.
    pub fn clear_auto_filter(&mut self, sheet: impl IntoSheetSelector) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].auto_filter = None;
        self.sheets[sid.0 as usize].active_filter_rects.clear();
        self.sheets[sid.0 as usize].clear_filter_hidden_rows();
        self.recalculate_visibility_sensitive_formulas(sid);
        Ok(())
    }

    /// Evaluates the configured auto-filter predicates on `sheet` and updates filter-hidden row flags.
    pub fn apply_auto_filter(&mut self, sheet: impl IntoSheetSelector) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let today = self
            .pinned_now_serial
            .unwrap_or_else(|| current_now_serial_with_system(self.date_system))
            .floor() as i64;
        apply_auto_filter_to_sheet(
            &mut self.sheets[sid.0 as usize],
            &self.styles,
            self.date_system,
            today,
        );
        self.recalculate_visibility_sensitive_formulas(sid);
        Ok(())
    }

    /// Sorts rows inside the range specified by `sort_state` and returns the `(old_row, new_row)` mapping.
    pub fn sort_range_in_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        sort_state: &SortStateSpec,
    ) -> Result<Vec<(u32, u32)>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let mapping =
            sort_sheet_rows_in_place(&mut self.sheets[sid.0 as usize], sort_state, &self.styles);
        let mut dirty = Vec::new();
        for r in sort_state.range.min_row..=sort_state.range.max_row {
            for c in sort_state.range.min_col..=sort_state.range.max_col {
                let addr = CellAddr { row: r, col: c };
                let packed = addr.pack(sid);
                dirty.push(packed);
            }
        }
        self.rebind_sheet_formulas_after_row_permute(sid, sort_state.range);
        if !dirty.is_empty() {
            self.recalc_from(&dirty);
        }
        Ok(mapping)
    }

    fn rebind_sheet_formulas_after_row_permute(&mut self, sid: SheetId, rect: CellRect) {
        let sheet_names: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
        let defs = self.defined_ranges.clone();
        let resolve_s = |name: &str| -> Option<SheetId> {
            sheet_names
                .iter()
                .position(|sn| sn.eq_ignore_ascii_case(name))
                .map(|i| SheetId(i as u16))
        };
        let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
            let up = name.to_ascii_uppercase();
            defs.get(&(Some(sid), up.clone()))
                .or_else(|| defs.get(&(None, up)))
                .copied()
        };
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                let packed = addr.pack(sid);
                let rf_opt = self.sheets[sid.0 as usize]
                    .get(addr)
                    .and_then(|cell| cell.raw_formula.clone());
                match rf_opt {
                    Some(rf) => {
                        if let Ok(ast) = parse_formula(&rf) {
                            self.dag.bind_expr(packed, &ast, &resolve_s, &resolve_n);
                            self.asts.insert(packed, ast);
                        } else {
                            self.dag.clear_target(packed);
                            self.asts.remove(&packed);
                        }
                    }
                    None => {
                        self.dag.clear_target(packed);
                        self.asts.remove(&packed);
                    }
                }
            }
        }
    }

    /// Sets the manual hidden state of a 1-based row on `sheet`.
    pub fn set_row_hidden(
        &mut self,
        sheet: impl IntoSheetSelector,
        row: u32,
        hidden: bool,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].set_row_manual_hidden(row, hidden);
        self.recalculate_visibility_sensitive_formulas(sid);
        Ok(())
    }

    /// Returns `true` if `row` on `sheet` is hidden manually or by an auto-filter.
    pub fn is_row_hidden(
        &self,
        sheet: impl IntoSheetSelector,
        row: u32,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].is_row_hidden(row))
    }

    /// Returns `true` if `row` on `sheet` is currently hidden by an active auto-filter.
    pub fn is_row_filter_hidden(
        &self,
        sheet: impl IntoSheetSelector,
        row: u32,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].is_row_filter_hidden(row))
    }

    pub(crate) fn recalculate_visibility_sensitive_formulas(&mut self, sid: SheetId) {
        let max_r = self.sheets[sid.0 as usize]
            .extent()
            .map(|e| e.max_row)
            .unwrap_or(1);
        let probe = CellAddr {
            row: max_r.max(1),
            col: 1,
        }
        .pack(sid);
        let mut roots: Vec<PackedCoord> = self.asts.keys().copied().collect();
        roots.push(probe);
        self.recalc_from(&roots);
    }

    /// Interns a differential formatting (`DxfSpec`) entry and returns its `DxfId`.
    pub fn register_dxf(&mut self, dxf: DxfSpec) -> DxfId {
        self.styles.intern_dxf(dxf)
    }

    /// Returns all differential formatting (`DxfSpec`) entries registered in the workbook.
    pub fn dxfs(&self) -> &[DxfSpec] {
        self.styles.dxfs()
    }

    /// Appends a conditional formatting block to `sheet`.
    pub fn add_conditional_formatting(
        &mut self,
        sheet: impl IntoSheetSelector,
        block: ConditionalFormattingBlock,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].conditional_formats.push(block);
        Ok(())
    }

    /// Removes all conditional formatting blocks from `sheet`.
    pub fn clear_conditional_formatting(
        &mut self,
        sheet: impl IntoSheetSelector,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].conditional_formats.clear();
        Ok(())
    }

    /// Returns the slice of conditional formatting blocks attached to `sheet`.
    pub fn conditional_formats(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<&[ConditionalFormattingBlock], EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(&self.sheets[sid.0 as usize].conditional_formats)
    }

    /// Resolves a cell's effective style including any matching conditional formatting overlays.
    pub fn get_extended_cell_style(
        &mut self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<ExtendedCellStyle, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let mut plan = QueryPlanContext::new();
        let ext = evaluate_cell_conditional_formatting(self, sid, addr, &self.styles, &mut plan);
        self.last_stats = plan.stats;
        Ok(ext)
    }

    /// Returns the workbook's calculation properties (`CalcPrSpec`).
    pub fn calc_pr(&self) -> &CalcPrSpec {
        &self.calc_pr
    }

    /// Replaces the workbook's calculation properties (`CalcPrSpec`).
    pub fn set_calc_pr(&mut self, spec: CalcPrSpec) {
        self.calc_pr = spec;
    }

    /// Returns the workbook's window and view settings (`WorkbookViewSpec`).
    pub fn workbook_view(&self) -> &WorkbookViewSpec {
        &self.workbook_view
    }

    /// Replaces the workbook's window and view settings (`WorkbookViewSpec`).
    pub fn set_workbook_view(&mut self, view: WorkbookViewSpec) {
        self.workbook_view = view;
    }

    /// Returns all defined-name metadata records stored on the workbook.
    pub fn defined_name_records(&self) -> &[DefinedNameRecord] {
        &self.defined_name_records
    }

    /// Returns all hyperlinks attached to `sheet`.
    pub fn hyperlinks(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<&[HyperlinkSpec], EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(&self.sheets[sid.0 as usize].hyperlinks)
    }

    /// Returns the visibility state (`Visible`, `Hidden`, `VeryHidden`) of `sheet`.
    pub fn sheet_visibility(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<SheetVisibility, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].visibility)
    }

    /// Sets the visibility state of `sheet`.
    pub fn set_sheet_visibility(
        &mut self,
        sheet: impl IntoSheetSelector,
        vis: SheetVisibility,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].visibility = vis;
        Ok(())
    }
}
