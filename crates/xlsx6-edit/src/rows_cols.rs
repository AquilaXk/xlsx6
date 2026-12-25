use std::collections::{BTreeMap, HashMap};

use xlsx6_formula::{
    displace_cell_rect, displace_expr, parse_formula, stringify_formula_a1, FormulaEvalMode,
    StructuralAction,
};
use xlsx6_grid::GridError;
use xlsx6_grid::{
    displace_auto_filter, displace_cf_blocks, CellAddr, ColSpanWidth, GridRectAction,
    HyperlinkSpec, RowProps, SheetId, StoredCell, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

fn map_row_index_insert(r: u32, at_row: u32, count: u32) -> Option<u32> {
    if r >= at_row {
        let shifted = r.saturating_add(count);
        if shifted <= EXCEL_MAX_ROWS {
            Some(shifted)
        } else {
            None
        }
    } else {
        Some(r)
    }
}

fn map_row_index_delete(r: u32, at_row: u32, count: u32) -> Option<u32> {
    if count == 0 {
        return Some(r);
    }
    let del_end = at_row.saturating_add(count - 1);
    if r >= at_row && r <= del_end {
        None
    } else if r > del_end {
        Some(r - count)
    } else {
        Some(r)
    }
}

fn map_row_index_move(r: u32, src_row: u32, count: u32, dst_row: u32) -> u32 {
    if count == 0 || src_row == dst_row {
        return r;
    }
    let src_end = src_row + count - 1;
    if r >= src_row && r <= src_end {
        if dst_row > src_row {
            let delta = dst_row - src_row;
            (r + delta).min(EXCEL_MAX_ROWS)
        } else {
            let delta = src_row - dst_row;
            r.saturating_sub(delta).max(1)
        }
    } else if dst_row > src_row {
        let moved_end = (dst_row + count - 1).min(EXCEL_MAX_ROWS);
        if r > src_end && r <= moved_end {
            r - count
        } else {
            r
        }
    } else if r >= dst_row && r < src_row {
        (r + count).min(EXCEL_MAX_ROWS)
    } else {
        r
    }
}

fn map_col_index_insert(c: u16, at_col: u16, count: u16) -> Option<u16> {
    if c >= at_col {
        let shifted = (c as u32) + (count as u32);
        if shifted <= (EXCEL_MAX_COLS as u32) {
            Some(shifted as u16)
        } else {
            None
        }
    } else {
        Some(c)
    }
}

fn map_col_index_delete(c: u16, at_col: u16, count: u16) -> Option<u16> {
    if count == 0 {
        return Some(c);
    }
    let del_end = at_col.saturating_add(count - 1);
    if c >= at_col && c <= del_end {
        None
    } else if c > del_end {
        Some(c - count)
    } else {
        Some(c)
    }
}

fn map_col_index_move(c: u16, src_col: u16, count: u16, dst_col: u16) -> u16 {
    if count == 0 || src_col == dst_col {
        return c;
    }
    let src_end = src_col + count - 1;
    if c >= src_col && c <= src_end {
        if dst_col > src_col {
            let delta = dst_col - src_col;
            c.saturating_add(delta).min(EXCEL_MAX_COLS)
        } else {
            let delta = src_col - dst_col;
            c.saturating_sub(delta).max(1)
        }
    } else if dst_col > src_col {
        let moved_end = dst_col.saturating_add(count - 1).min(EXCEL_MAX_COLS);
        if c > src_end && c <= moved_end {
            c - count
        } else {
            c
        }
    } else if c >= dst_col && c < src_col {
        c.saturating_add(count).min(EXCEL_MAX_COLS)
    } else {
        c
    }
}

fn displace_col_spans(spans: &[ColSpanWidth], action: GridRectAction) -> Vec<ColSpanWidth> {
    let mut col_map: BTreeMap<u16, (f64, bool)> = BTreeMap::new();
    for sp in spans {
        for c in sp.min_col..=sp.max_col.min(EXCEL_MAX_COLS) {
            col_map.insert(c, (sp.width, sp.hidden));
        }
    }
    let mut next_map: BTreeMap<u16, (f64, bool)> = BTreeMap::new();
    match action {
        GridRectAction::InsertCols { at_col, count } => {
            let inherited = if at_col > 1 {
                col_map.get(&(at_col - 1)).copied()
            } else {
                col_map.get(&at_col).copied()
            };
            for (&c, &props) in &col_map {
                if let Some(nc) = map_col_index_insert(c, at_col, count) {
                    next_map.insert(nc, props);
                }
            }
            if let Some(inh) = inherited {
                for offset in 0..count {
                    let ic = at_col.saturating_add(offset);
                    if ic <= EXCEL_MAX_COLS {
                        next_map.insert(ic, inh);
                    }
                }
            }
        }
        GridRectAction::DeleteCols { at_col, count } => {
            for (&c, &props) in &col_map {
                if let Some(nc) = map_col_index_delete(c, at_col, count) {
                    next_map.insert(nc, props);
                }
            }
        }
        _ => return spans.to_vec(),
    }

    compress_col_spans(&next_map)
}

fn compress_col_spans(col_map: &BTreeMap<u16, (f64, bool)>) -> Vec<ColSpanWidth> {
    let mut out: Vec<ColSpanWidth> = Vec::new();
    for (&c, &(w, hid)) in col_map {
        if let Some(last) = out.last_mut() {
            if last.max_col + 1 == c && (last.width - w).abs() < 1e-9 && last.hidden == hid {
                last.max_col = c;
                continue;
            }
        }
        out.push(ColSpanWidth {
            min_col: c,
            max_col: c,
            width: w,
            hidden: hid,
        });
    }
    out
}

fn displace_hyperlinks(
    links: &[HyperlinkSpec],
    action: &StructuralAction,
    sid: SheetId,
) -> Vec<HyperlinkSpec> {
    let mut out = Vec::new();
    for hl in links {
        if let Some(nr) = displace_cell_rect(hl.range, sid, action) {
            let mut cloned = hl.clone();
            cloned.range = nr;
            out.push(cloned);
        }
    }
    out
}

impl WorkbookEngine {
    fn rewrite_all_workbook_formulas_for_structural_action(
        &mut self,
        target_sheet: SheetId,
        action: StructuralAction,
    ) {
        let sheet_names: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
        let resolve_s = |nm: &str| -> Option<SheetId> {
            sheet_names
                .iter()
                .position(|sn| sn.eq_ignore_ascii_case(nm))
                .map(|i| SheetId(i as u16))
        };
        for s_idx in 0..self.sheets.len() {
            let host_sid = SheetId(s_idx as u16);
            let coords_and_formulas: Vec<(CellAddr, String)> = self.sheets[s_idx]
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

            for (addr, rf) in coords_and_formulas {
                if let Ok(ast) = parse_formula(&rf) {
                    let rewritten = displace_expr(&ast, host_sid, &action, &resolve_s);
                    let new_str = stringify_formula_a1(&rewritten);
                    if new_str != rf {
                        if let Some(mut existing) = self.sheets[s_idx].get(addr).cloned() {
                            existing.raw_formula = Some(new_str);
                            self.sheets[s_idx].set_cell(addr, existing);
                        }
                    }
                }
            }
        }

        let mut next_def_ranges = HashMap::with_capacity(self.defined_ranges.len());
        for (k, (dsid, rect)) in self.defined_ranges.drain() {
            if dsid == target_sheet {
                if let Some(nr) = displace_cell_rect(rect, target_sheet, &action) {
                    next_def_ranges.insert(k, (dsid, nr));
                }
            } else {
                next_def_ranges.insert(k, (dsid, rect));
            }
        }
        self.defined_ranges = next_def_ranges;

        let mut next_def_formulas = HashMap::with_capacity(self.defined_formulas.len());
        for ((scope_opt, key), raw_f) in self.defined_formulas.drain() {
            let f_with_eq = if raw_f.starts_with('=') {
                raw_f.clone()
            } else {
                format!("={}", raw_f)
            };
            let updated = if let Ok(ast) = parse_formula(&f_with_eq) {
                let host = scope_opt.unwrap_or(target_sheet);
                let rw = displace_expr(&ast, host, &action, &resolve_s);
                stringify_formula_a1(&rw)
            } else {
                f_with_eq
            };
            next_def_formulas.insert((scope_opt, key), updated);
        }
        self.defined_formulas = next_def_formulas;

        for rec in &mut self.defined_name_records {
            let f_with_eq = if rec.formula.starts_with('=') {
                rec.formula.clone()
            } else {
                format!("={}", rec.formula)
            };
            if let Ok(ast) = parse_formula(&f_with_eq) {
                let host = rec.local_sheet_id.map(SheetId).unwrap_or(target_sheet);
                let rw = displace_expr(&ast, host, &action, &resolve_s);
                let s = stringify_formula_a1(&rw);
                rec.formula = s.strip_prefix('=').unwrap_or(&s).to_owned();
            }
        }
        for (nm, lsid, fml) in &mut self.scoped_defined_names {
            let f_with_eq = if fml.starts_with('=') {
                fml.clone()
            } else {
                format!("={}", fml)
            };
            if let Ok(ast) = parse_formula(&f_with_eq) {
                let host = lsid.map(SheetId).unwrap_or(target_sheet);
                let rw = displace_expr(&ast, host, &action, &resolve_s);
                let s = stringify_formula_a1(&rw);
                *fml = s.strip_prefix('=').unwrap_or(&s).to_owned();
            }
            let _ = nm;
        }
        if !self.defined_name_records.is_empty() {
            self.scoped_defined_names = self
                .defined_name_records
                .iter()
                .map(|r| (r.name.clone(), r.local_sheet_id, r.formula.clone()))
                .collect();
        }

        let mut next_tables = Vec::with_capacity(self.tables.len());
        for mut tbl in self.tables.drain(..) {
            if tbl.sheet_id == target_sheet {
                let old_rect = tbl.rect;
                if let Some(nr) = displace_cell_rect(old_rect, target_sheet, &action) {
                    let new_col_cnt = (nr.max_col - nr.min_col + 1) as usize;
                    match action {
                        StructuralAction::DeleteCols { at_col, count, .. } => {
                            let del_end = at_col.saturating_add(count).saturating_sub(1);
                            let mut kept_cols = Vec::with_capacity(new_col_cnt);
                            for (idx, col_name) in tbl.columns.into_iter().enumerate() {
                                let abs_c = old_rect.min_col.saturating_add(idx as u16);
                                if abs_c < at_col || abs_c > del_end {
                                    kept_cols.push(col_name);
                                }
                            }
                            tbl.columns = kept_cols;
                        }
                        StructuralAction::InsertCols { at_col, count, .. }
                            if at_col > old_rect.min_col && at_col <= old_rect.max_col =>
                        {
                            let ins_idx =
                                ((at_col - old_rect.min_col) as usize).min(tbl.columns.len());
                            let mut next_num = tbl.columns.len() + 1;
                            for k in 0..(count as usize) {
                                let mut cand = format!("Column{}", next_num);
                                while tbl.columns.iter().any(|c| c.eq_ignore_ascii_case(&cand)) {
                                    next_num += 1;
                                    cand = format!("Column{}", next_num);
                                }
                                tbl.columns.insert(ins_idx + k, cand);
                                next_num += 1;
                            }
                        }
                        _ => {}
                    }
                    while tbl.columns.len() < new_col_cnt {
                        let mut n = tbl.columns.len() + 1;
                        let mut cand = format!("Column{}", n);
                        while tbl.columns.iter().any(|c| c.eq_ignore_ascii_case(&cand)) {
                            n += 1;
                            cand = format!("Column{}", n);
                        }
                        tbl.columns.push(cand);
                    }
                    tbl.columns.truncate(new_col_cnt);
                    tbl.rect = nr;
                    next_tables.push(tbl);
                }
            } else {
                next_tables.push(tbl);
            }
        }
        self.tables = next_tables;
    }

    /// Inserts `count` blank rows at 1-based `at_row` on `sheet` and shifts formulas, merges, and metadata.
    pub fn insert_rows(
        &mut self,
        sheet: impl IntoSheetSelector,
        at_row: u32,
        count: u32,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if at_row == 0 || at_row > EXCEL_MAX_ROWS {
            return Err(EngineError::Grid(GridError::RowOutOfBounds(at_row)));
        }
        if count == 0 {
            return Ok(());
        }
        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();
            let s_idx = sid.0 as usize;

            let inherited_props = if at_row > 1 {
                eng.sheets[s_idx].row_props.get(&(at_row - 1)).copied()
            } else {
                eng.sheets[s_idx].row_props.get(&at_row).copied()
            };

            let all_rows: Vec<(u32, Vec<(u16, StoredCell)>)> = eng.sheets[s_idx]
                .iter_all_rows()
                .into_iter()
                .map(|(r, cs)| (r, cs.into_iter().map(|(c, sc)| (c, sc.clone())).collect()))
                .collect();
            let old_props = eng.sheets[s_idx].row_props.clone();
            let mut old_man_hid = Vec::new();
            let mut old_flt_hid = Vec::new();
            for &r in old_props.keys() {
                if eng.sheets[s_idx].is_row_manual_hidden(r) {
                    old_man_hid.push(r);
                }
                if eng.sheets[s_idx].is_row_filter_hidden(r) {
                    old_flt_hid.push(r);
                }
            }

            for (r, cells) in &all_rows {
                for (c, _) in cells {
                    eng.sheets[s_idx]
                        .set_cell(CellAddr { row: *r, col: *c }, StoredCell::default());
                }
            }
            eng.sheets[s_idx].row_props.clear();
            eng.sheets[s_idx].sync_hidden_bitboards_from_row_props();

            for (r, cells) in all_rows {
                if let Some(nr) = map_row_index_insert(r, at_row, count) {
                    for (c, mut cell) in cells {
                        cell.is_spill_ghost = false;
                        eng.sheets[s_idx].set_cell(CellAddr { row: nr, col: c }, cell);
                    }
                }
            }

            for (r, rp) in old_props {
                if let Some(nr) = map_row_index_insert(r, at_row, count) {
                    eng.sheets[s_idx].row_props.insert(nr, rp);
                }
            }
            if let Some(inh) = inherited_props {
                if inh.height.is_some() {
                    for off in 0..count {
                        let ir = at_row.saturating_add(off);
                        if ir <= EXCEL_MAX_ROWS {
                            eng.sheets[s_idx].row_props.insert(
                                ir,
                                RowProps {
                                    height: inh.height,
                                    hidden: false,
                                },
                            );
                        }
                    }
                }
            }
            for r in old_man_hid {
                if let Some(nr) = map_row_index_insert(r, at_row, count) {
                    eng.sheets[s_idx].set_row_manual_hidden(nr, true);
                }
            }
            for r in old_flt_hid {
                if let Some(nr) = map_row_index_insert(r, at_row, count) {
                    eng.sheets[s_idx].set_row_filter_hidden(nr, true);
                }
            }

            let grid_act = GridRectAction::InsertRows { at_row, count };
            let ast_act = StructuralAction::InsertRows {
                sheet: sid,
                at_row,
                count,
            };
            let old_merges = std::mem::take(&mut eng.sheets[s_idx].merges);
            for m in old_merges {
                if let Some(nm) = displace_cell_rect(m, sid, &ast_act) {
                    eng.sheets[s_idx].add_merge(nm);
                }
            }
            eng.sheets[s_idx].conditional_formats =
                displace_cf_blocks(&eng.sheets[s_idx].conditional_formats, grid_act);
            eng.sheets[s_idx].auto_filter = eng.sheets[s_idx]
                .auto_filter
                .as_ref()
                .and_then(|af| displace_auto_filter(af, grid_act));
            eng.sheets[s_idx].hyperlinks =
                displace_hyperlinks(&eng.sheets[s_idx].hyperlinks, &ast_act, sid);

            let mut next_modes = HashMap::new();
            for (pk, fm) in eng.formula_modes.drain() {
                if pk.sheet() == sid {
                    if let Some(nr) = map_row_index_insert(pk.row(), at_row, count) {
                        let mapped_fm = match fm {
                            FormulaEvalMode::FixedCseArray(r) => FormulaEvalMode::FixedCseArray(
                                displace_cell_rect(r, sid, &ast_act).unwrap_or(r),
                            ),
                            other => other,
                        };
                        next_modes.insert(
                            CellAddr {
                                row: nr,
                                col: pk.col(),
                            }
                            .pack(sid),
                            mapped_fm,
                        );
                    }
                } else {
                    next_modes.insert(pk, fm);
                }
            }
            eng.formula_modes = next_modes;
            eng.editor_meta.displace_rows(sid, at_row, count, true);

            eng.rewrite_all_workbook_formulas_for_structural_action(sid, ast_act);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Deletes `count` rows starting at 1-based `at_row` on `sheet` and updates formulas, merges, and metadata.
    pub fn delete_rows(
        &mut self,
        sheet: impl IntoSheetSelector,
        at_row: u32,
        count: u32,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if at_row == 0 || at_row > EXCEL_MAX_ROWS {
            return Err(EngineError::Grid(GridError::RowOutOfBounds(at_row)));
        }
        if count == 0 {
            return Ok(());
        }
        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();
            let s_idx = sid.0 as usize;

            let all_rows: Vec<(u32, Vec<(u16, StoredCell)>)> = eng.sheets[s_idx]
                .iter_all_rows()
                .into_iter()
                .map(|(r, cs)| (r, cs.into_iter().map(|(c, sc)| (c, sc.clone())).collect()))
                .collect();
            let old_props = eng.sheets[s_idx].row_props.clone();
            let mut old_man_hid = Vec::new();
            let mut old_flt_hid = Vec::new();
            for &r in old_props.keys() {
                if eng.sheets[s_idx].is_row_manual_hidden(r) {
                    old_man_hid.push(r);
                }
                if eng.sheets[s_idx].is_row_filter_hidden(r) {
                    old_flt_hid.push(r);
                }
            }

            for (r, cells) in &all_rows {
                for (c, _) in cells {
                    eng.sheets[s_idx]
                        .set_cell(CellAddr { row: *r, col: *c }, StoredCell::default());
                }
            }
            eng.sheets[s_idx].row_props.clear();
            eng.sheets[s_idx].sync_hidden_bitboards_from_row_props();

            for (r, cells) in all_rows {
                if let Some(nr) = map_row_index_delete(r, at_row, count) {
                    for (c, mut cell) in cells {
                        cell.is_spill_ghost = false;
                        eng.sheets[s_idx].set_cell(CellAddr { row: nr, col: c }, cell);
                    }
                }
            }
            for (r, rp) in old_props {
                if let Some(nr) = map_row_index_delete(r, at_row, count) {
                    eng.sheets[s_idx].row_props.insert(nr, rp);
                }
            }
            for r in old_man_hid {
                if let Some(nr) = map_row_index_delete(r, at_row, count) {
                    eng.sheets[s_idx].set_row_manual_hidden(nr, true);
                }
            }
            for r in old_flt_hid {
                if let Some(nr) = map_row_index_delete(r, at_row, count) {
                    eng.sheets[s_idx].set_row_filter_hidden(nr, true);
                }
            }

            let grid_act = GridRectAction::DeleteRows { at_row, count };
            let ast_act = StructuralAction::DeleteRows {
                sheet: sid,
                at_row,
                count,
            };
            let old_merges = std::mem::take(&mut eng.sheets[s_idx].merges);
            for m in old_merges {
                if let Some(nm) = displace_cell_rect(m, sid, &ast_act) {
                    eng.sheets[s_idx].add_merge(nm);
                }
            }
            eng.sheets[s_idx].conditional_formats =
                displace_cf_blocks(&eng.sheets[s_idx].conditional_formats, grid_act);
            eng.sheets[s_idx].auto_filter = eng.sheets[s_idx]
                .auto_filter
                .as_ref()
                .and_then(|af| displace_auto_filter(af, grid_act));
            eng.sheets[s_idx].hyperlinks =
                displace_hyperlinks(&eng.sheets[s_idx].hyperlinks, &ast_act, sid);

            let mut next_modes = HashMap::new();
            for (pk, fm) in eng.formula_modes.drain() {
                if pk.sheet() == sid {
                    if let Some(nr) = map_row_index_delete(pk.row(), at_row, count) {
                        let mapped_fm = match fm {
                            FormulaEvalMode::FixedCseArray(r) => {
                                match displace_cell_rect(r, sid, &ast_act) {
                                    Some(nr_rect) => FormulaEvalMode::FixedCseArray(nr_rect),
                                    None => FormulaEvalMode::LegacyScalar,
                                }
                            }
                            other => other,
                        };
                        next_modes.insert(
                            CellAddr {
                                row: nr,
                                col: pk.col(),
                            }
                            .pack(sid),
                            mapped_fm,
                        );
                    }
                } else {
                    next_modes.insert(pk, fm);
                }
            }
            eng.formula_modes = next_modes;
            eng.editor_meta.displace_rows(sid, at_row, count, false);

            eng.rewrite_all_workbook_formulas_for_structural_action(sid, ast_act);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Moves `count` rows starting at `src_row` to `dst_row` on `sheet`, adjusting dependent formulas.
    pub fn move_rows(
        &mut self,
        sheet: impl IntoSheetSelector,
        src_row: u32,
        count: u32,
        dst_row: u32,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if src_row == 0 || src_row > EXCEL_MAX_ROWS {
            return Err(EngineError::Grid(GridError::RowOutOfBounds(src_row)));
        }
        if dst_row == 0 || dst_row > EXCEL_MAX_ROWS {
            return Err(EngineError::Grid(GridError::RowOutOfBounds(dst_row)));
        }
        if count == 0 || src_row == dst_row {
            return Ok(());
        }
        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();
            let s_idx = sid.0 as usize;
            let all_rows: Vec<(u32, Vec<(u16, StoredCell)>)> = eng.sheets[s_idx]
                .iter_all_rows()
                .into_iter()
                .map(|(r, cs)| (r, cs.into_iter().map(|(c, sc)| (c, sc.clone())).collect()))
                .collect();
            let old_props = eng.sheets[s_idx].row_props.clone();

            for (r, cells) in &all_rows {
                for (c, _) in cells {
                    eng.sheets[s_idx]
                        .set_cell(CellAddr { row: *r, col: *c }, StoredCell::default());
                }
            }
            eng.sheets[s_idx].row_props.clear();
            eng.sheets[s_idx].sync_hidden_bitboards_from_row_props();

            for (r, cells) in all_rows {
                let nr = map_row_index_move(r, src_row, count, dst_row);
                for (c, mut cell) in cells {
                    cell.is_spill_ghost = false;
                    eng.sheets[s_idx].set_cell(CellAddr { row: nr, col: c }, cell);
                }
            }
            for (r, rp) in old_props {
                let nr = map_row_index_move(r, src_row, count, dst_row);
                eng.sheets[s_idx].row_props.insert(nr, rp);
            }
            eng.sheets[s_idx].sync_hidden_bitboards_from_row_props();

            let ast_act = StructuralAction::MoveRows {
                sheet: sid,
                src_row,
                count,
                dst_row,
            };
            eng.rewrite_all_workbook_formulas_for_structural_action(sid, ast_act);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Inserts `count` blank columns at 1-based `at_col` on `sheet` and shifts formulas, merges, and metadata.
    pub fn insert_cols(
        &mut self,
        sheet: impl IntoSheetSelector,
        at_col: u16,
        count: u16,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if at_col == 0 || at_col > EXCEL_MAX_COLS {
            return Err(EngineError::Grid(GridError::ColOutOfBounds(at_col)));
        }
        if count == 0 {
            return Ok(());
        }
        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();
            let s_idx = sid.0 as usize;
            let all_rows: Vec<(u32, Vec<(u16, StoredCell)>)> = eng.sheets[s_idx]
                .iter_all_rows()
                .into_iter()
                .map(|(r, cs)| (r, cs.into_iter().map(|(c, sc)| (c, sc.clone())).collect()))
                .collect();

            for (r, cells) in &all_rows {
                for (c, _) in cells {
                    eng.sheets[s_idx]
                        .set_cell(CellAddr { row: *r, col: *c }, StoredCell::default());
                }
            }
            for (r, cells) in all_rows {
                for (c, mut cell) in cells {
                    if let Some(nc) = map_col_index_insert(c, at_col, count) {
                        cell.is_spill_ghost = false;
                        eng.sheets[s_idx].set_cell(CellAddr { row: r, col: nc }, cell);
                    }
                }
            }

            let grid_act = GridRectAction::InsertCols { at_col, count };
            let ast_act = StructuralAction::InsertCols {
                sheet: sid,
                at_col,
                count,
            };
            eng.sheets[s_idx].col_widths =
                displace_col_spans(&eng.sheets[s_idx].col_widths, grid_act);
            let old_merges = std::mem::take(&mut eng.sheets[s_idx].merges);
            for m in old_merges {
                if let Some(nm) = displace_cell_rect(m, sid, &ast_act) {
                    eng.sheets[s_idx].add_merge(nm);
                }
            }
            eng.sheets[s_idx].conditional_formats =
                displace_cf_blocks(&eng.sheets[s_idx].conditional_formats, grid_act);
            eng.sheets[s_idx].auto_filter = eng.sheets[s_idx]
                .auto_filter
                .as_ref()
                .and_then(|af| displace_auto_filter(af, grid_act));
            eng.sheets[s_idx].hyperlinks =
                displace_hyperlinks(&eng.sheets[s_idx].hyperlinks, &ast_act, sid);

            let mut next_modes = HashMap::new();
            for (pk, fm) in eng.formula_modes.drain() {
                if pk.sheet() == sid {
                    if let Some(nc) = map_col_index_insert(pk.col(), at_col, count) {
                        next_modes.insert(
                            CellAddr {
                                row: pk.row(),
                                col: nc,
                            }
                            .pack(sid),
                            fm,
                        );
                    }
                } else {
                    next_modes.insert(pk, fm);
                }
            }
            eng.formula_modes = next_modes;
            eng.editor_meta.displace_cols(sid, at_col, count, true);

            eng.rewrite_all_workbook_formulas_for_structural_action(sid, ast_act);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Deletes `count` columns starting at 1-based `at_col` on `sheet` and updates formulas, merges, and metadata.
    pub fn delete_cols(
        &mut self,
        sheet: impl IntoSheetSelector,
        at_col: u16,
        count: u16,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if at_col == 0 || at_col > EXCEL_MAX_COLS {
            return Err(EngineError::Grid(GridError::ColOutOfBounds(at_col)));
        }
        if count == 0 {
            return Ok(());
        }
        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();
            let s_idx = sid.0 as usize;
            let all_rows: Vec<(u32, Vec<(u16, StoredCell)>)> = eng.sheets[s_idx]
                .iter_all_rows()
                .into_iter()
                .map(|(r, cs)| (r, cs.into_iter().map(|(c, sc)| (c, sc.clone())).collect()))
                .collect();

            for (r, cells) in &all_rows {
                for (c, _) in cells {
                    eng.sheets[s_idx]
                        .set_cell(CellAddr { row: *r, col: *c }, StoredCell::default());
                }
            }
            for (r, cells) in all_rows {
                for (c, mut cell) in cells {
                    if let Some(nc) = map_col_index_delete(c, at_col, count) {
                        cell.is_spill_ghost = false;
                        eng.sheets[s_idx].set_cell(CellAddr { row: r, col: nc }, cell);
                    }
                }
            }

            let grid_act = GridRectAction::DeleteCols { at_col, count };
            let ast_act = StructuralAction::DeleteCols {
                sheet: sid,
                at_col,
                count,
            };
            eng.sheets[s_idx].col_widths =
                displace_col_spans(&eng.sheets[s_idx].col_widths, grid_act);
            let old_merges = std::mem::take(&mut eng.sheets[s_idx].merges);
            for m in old_merges {
                if let Some(nm) = displace_cell_rect(m, sid, &ast_act) {
                    eng.sheets[s_idx].add_merge(nm);
                }
            }
            eng.sheets[s_idx].conditional_formats =
                displace_cf_blocks(&eng.sheets[s_idx].conditional_formats, grid_act);
            eng.sheets[s_idx].auto_filter = eng.sheets[s_idx]
                .auto_filter
                .as_ref()
                .and_then(|af| displace_auto_filter(af, grid_act));
            eng.sheets[s_idx].hyperlinks =
                displace_hyperlinks(&eng.sheets[s_idx].hyperlinks, &ast_act, sid);

            let mut next_modes = HashMap::new();
            for (pk, fm) in eng.formula_modes.drain() {
                if pk.sheet() == sid {
                    if let Some(nc) = map_col_index_delete(pk.col(), at_col, count) {
                        next_modes.insert(
                            CellAddr {
                                row: pk.row(),
                                col: nc,
                            }
                            .pack(sid),
                            fm,
                        );
                    }
                } else {
                    next_modes.insert(pk, fm);
                }
            }
            eng.formula_modes = next_modes;
            eng.editor_meta.displace_cols(sid, at_col, count, false);

            eng.rewrite_all_workbook_formulas_for_structural_action(sid, ast_act);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Moves `count` columns starting at `src_col` to `dst_col` on `sheet`, adjusting dependent formulas.
    pub fn move_cols(
        &mut self,
        sheet: impl IntoSheetSelector,
        src_col: u16,
        count: u16,
        dst_col: u16,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if src_col == 0 || src_col > EXCEL_MAX_COLS {
            return Err(EngineError::Grid(GridError::ColOutOfBounds(src_col)));
        }
        if dst_col == 0 || dst_col > EXCEL_MAX_COLS {
            return Err(EngineError::Grid(GridError::ColOutOfBounds(dst_col)));
        }
        if count == 0 || src_col == dst_col {
            return Ok(());
        }
        self.run_checkpointed_edit(|eng| {
            eng.clear_all_sheet_spills();
            let s_idx = sid.0 as usize;
            let all_rows: Vec<(u32, Vec<(u16, StoredCell)>)> = eng.sheets[s_idx]
                .iter_all_rows()
                .into_iter()
                .map(|(r, cs)| (r, cs.into_iter().map(|(c, sc)| (c, sc.clone())).collect()))
                .collect();

            for (r, cells) in &all_rows {
                for (c, _) in cells {
                    eng.sheets[s_idx]
                        .set_cell(CellAddr { row: *r, col: *c }, StoredCell::default());
                }
            }
            for (r, cells) in all_rows {
                for (c, mut cell) in cells {
                    let nc = map_col_index_move(c, src_col, count, dst_col);
                    cell.is_spill_ghost = false;
                    eng.sheets[s_idx].set_cell(CellAddr { row: r, col: nc }, cell);
                }
            }

            let ast_act = StructuralAction::MoveCols {
                sheet: sid,
                src_col,
                count,
                dst_col,
            };
            eng.rewrite_all_workbook_formulas_for_structural_action(sid, ast_act);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Sets the hidden flag for columns `min_col..=max_col` on `sheet`.
    pub fn set_cols_hidden(
        &mut self,
        sheet: impl IntoSheetSelector,
        min_col: u16,
        max_col: u16,
        hidden: bool,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if min_col == 0 {
            return Err(EngineError::Grid(GridError::ColOutOfBounds(0)));
        }
        if max_col > EXCEL_MAX_COLS || min_col > max_col {
            return Err(EngineError::Grid(GridError::ColOutOfBounds(max_col)));
        }
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let def_w = eng.sheets[s_idx].default_col_width.unwrap_or(11.5);
            let mut col_map: BTreeMap<u16, (f64, bool)> = BTreeMap::new();
            for sp in &eng.sheets[s_idx].col_widths {
                for c in sp.min_col..=sp.max_col.min(EXCEL_MAX_COLS) {
                    col_map.insert(c, (sp.width, sp.hidden));
                }
            }
            for c in min_col..=max_col {
                let cur_w = col_map.get(&c).map(|p| p.0).unwrap_or(def_w);
                col_map.insert(c, (cur_w, hidden));
            }
            eng.sheets[s_idx].col_widths = compress_col_spans(&col_map);
            Ok(())
        })
    }

    /// Returns `true` if 1-based column `col` on `sheet` is hidden.
    pub fn is_col_hidden(
        &self,
        sheet: impl IntoSheetSelector,
        col: u16,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize]
            .col_widths
            .iter()
            .find(|sp| col >= sp.min_col && col <= sp.max_col)
            .map(|sp| sp.hidden)
            .unwrap_or(false))
    }
}
