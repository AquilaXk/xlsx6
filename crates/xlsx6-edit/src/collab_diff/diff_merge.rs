use std::collections::{BTreeMap, HashMap};

use xlsx6_grid::{CellAddr, CellValue, DefinedNameRecord, StoredCell, StyleId};

use crate::{CellInput, EngineError, WorkbookEngine};

use super::{
    CellDiffHunk, CollabOp, ConflictResolutionPolicy, MergeConflictRecord, ThreeWayMergeReport,
    WorkbookPatch,
};

fn fnv1a_feed(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn cell_semantic_repr(formula: Option<&str>, val: &CellValue) -> String {
    if let Some(f) = formula {
        return format!("F:{}", f.trim());
    }
    match val {
        CellValue::Blank => "B:".to_owned(),
        CellValue::Number(n) => format!("N:{:.12}", n + 0.0),
        CellValue::Text(s) => format!("T:{}", s),
        CellValue::Bool(b) => format!("L:{}", b),
        CellValue::Error(e) => format!("E:{}", e.as_excel_str()),
    }
}

impl WorkbookEngine {
    /// Applies a collaborative `CollabOp` directly to this workbook engine.
    pub fn apply_collab_op(&mut self, op: &CollabOp) -> Result<(), EngineError> {
        match op {
            CollabOp::NoOp => Ok(()),
            CollabOp::SetCellValue { sheet, addr, value } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Ok(());
                }
                self.put_cell(*sheet, *addr, CellInput::Value(value.clone()), None);
                Ok(())
            }
            CollabOp::SetCellFormula {
                sheet,
                addr,
                formula,
            } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Ok(());
                }
                let f = if formula.starts_with('=') {
                    formula.clone()
                } else {
                    format!("={}", formula)
                };
                self.put_cell(*sheet, *addr, CellInput::Formula(f), None);
                Ok(())
            }
            CollabOp::ClearRange { sheet, rect } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Ok(());
                }
                self.run_checkpointed_edit(|eng| {
                    let s_idx = sheet.0 as usize;
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let addr = CellAddr { row: r, col: c };
                            let st = eng.sheets[s_idx]
                                .get(addr)
                                .map(|sc| sc.style)
                                .unwrap_or(StyleId(0));
                            if st.0 > 0 {
                                eng.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        raw_formula: None,
                                        value: CellValue::Blank,
                                        style: st,
                                        is_spill_ghost: false,
                                    },
                                );
                            } else {
                                eng.sheets[s_idx].set_cell(addr, StoredCell::default());
                            }
                        }
                    }
                    eng.rebuild_all_formula_bindings_and_recalc();
                    Ok(())
                })
            }
            CollabOp::PatchRangeStyle { sheet, rect, patch } => {
                self.apply_style_patch_to_range(*sheet, *rect, patch)
            }
            CollabOp::InsertRows {
                sheet,
                at_row,
                count,
            } => self.insert_rows(*sheet, *at_row, *count),
            CollabOp::DeleteRows {
                sheet,
                at_row,
                count,
            } => self.delete_rows(*sheet, *at_row, *count),
            CollabOp::InsertCols {
                sheet,
                at_col,
                count,
            } => self.insert_cols(*sheet, *at_col, *count),
            CollabOp::DeleteCols {
                sheet,
                at_col,
                count,
            } => self.delete_cols(*sheet, *at_col, *count),
            CollabOp::SetRowHeight {
                sheet,
                row,
                height_pt,
            } => {
                self.set_row_height(*sheet, *row, *height_pt);
                Ok(())
            }
            CollabOp::SetColWidth {
                sheet,
                col,
                width_chars,
            } => {
                self.set_col_width(*sheet, *col, *col, *width_chars);
                Ok(())
            }
            CollabOp::SetRowsHidden {
                sheet,
                min_row,
                max_row,
                hidden,
            } => {
                for r in *min_row..=*max_row {
                    self.set_row_hidden(*sheet, r, *hidden)?;
                }
                Ok(())
            }
            CollabOp::SetColsHidden {
                sheet,
                min_col,
                max_col,
                hidden,
            } => self.set_cols_hidden(*sheet, *min_col, *max_col, *hidden),
            CollabOp::AddMerge { sheet, rect } => {
                if (sheet.0 as usize) < self.sheets.len() {
                    self.sheets[sheet.0 as usize].add_merge(*rect);
                }
                Ok(())
            }
            CollabOp::RemoveMerge { sheet, rect } => {
                let _ = self.unmerge_range(*sheet, *rect);
                Ok(())
            }
            CollabOp::InsertSheet { at_index, name } => {
                let clamped = (*at_index).min(self.sheets.len());
                let _ = self.insert_sheet_at(clamped, name)?;
                Ok(())
            }
            CollabOp::RenameSheet { sheet, new_name } => self.rename_sheet(*sheet, new_name),
            CollabOp::DeleteSheet { sheet } => self.delete_sheet(*sheet),
            CollabOp::UpsertDefinedName {
                name,
                local_sheet,
                formula,
            } => self.upsert_defined_name_record(DefinedNameRecord {
                name: name.clone(),
                local_sheet_id: local_sheet.map(|s| s.0),
                formula: formula.clone(),
                hidden: false,
                comment: None,
            }),
            CollabOp::DeleteDefinedName { name, local_sheet } => {
                let _ = self.delete_defined_name_record(name, local_sheet.map(|s| s.0))?;
                Ok(())
            }
            CollabOp::SetCellNoteText {
                sheet,
                addr,
                author,
                text,
            } => match text {
                Some(body) => {
                    self.set_cell_note(*sheet, *addr, crate::CellNote::plain(author, body))
                }
                None => {
                    let _ = self.remove_cell_note(*sheet, *addr)?;
                    Ok(())
                }
            },
            CollabOp::Batch(list) => {
                for item in list {
                    self.apply_collab_op(item)?;
                }
                Ok(())
            }
        }
    }

    /// Computes a deterministic 64-bit FNV-1a digest over sheet names, cell formulas, values, and merges.
    pub fn workbook_canonical_digest_fnv1a(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        h = fnv1a_feed(h, &(self.sheets.len() as u64).to_le_bytes());

        for sh in &self.sheets {
            h = fnv1a_feed(h, sh.name.as_bytes());
            h = fnv1a_feed(h, &[0xFF]);

            let mut rows = sh.iter_all_rows();
            rows.sort_by_key(|(r, _)| *r);
            for (r, mut cells) in rows {
                cells.sort_by_key(|(c, _)| *c);
                for (c, sc) in cells {
                    if sc.is_spill_ghost {
                        continue;
                    }
                    let repr = cell_semantic_repr(sc.raw_formula.as_deref(), &sc.value);
                    if repr == "B:" && sc.style.0 == 0 {
                        continue;
                    }
                    h = fnv1a_feed(h, &r.to_le_bytes());
                    h = fnv1a_feed(h, &c.to_le_bytes());
                    h = fnv1a_feed(h, repr.as_bytes());
                    h = fnv1a_feed(h, &[0xFE]);
                }
            }

            let mut merges = sh.merges.clone();
            merges.sort_by_key(|m| (m.min_row, m.min_col, m.max_row, m.max_col));
            for m in merges {
                h = fnv1a_feed(h, &m.min_row.to_le_bytes());
                h = fnv1a_feed(h, &m.min_col.to_le_bytes());
                h = fnv1a_feed(h, &m.max_row.to_le_bytes());
                h = fnv1a_feed(h, &m.max_col.to_le_bytes());
            }
        }
        h
    }
}

/// Computes a structural and cell-level `WorkbookPatch` transforming `base` into `target`.
pub fn diff_workbooks_to_patch(base: &WorkbookEngine, target: &WorkbookEngine) -> WorkbookPatch {
    let base_names: Vec<&str> = base.sheet_names();
    let target_names: Vec<&str> = target.sheet_names();

    let mut deleted_sheets = Vec::new();
    for &bn in &base_names {
        if !target_names.iter().any(|tn| tn.eq_ignore_ascii_case(bn)) {
            deleted_sheets.push(bn.to_owned());
        }
    }

    let mut added_sheets = Vec::new();
    for (idx, &tn) in target_names.iter().enumerate() {
        if !base_names.iter().any(|bn| bn.eq_ignore_ascii_case(tn)) {
            added_sheets.push((idx, tn.to_owned()));
        }
    }

    let mut cell_hunks = Vec::new();
    let mut added_merges = Vec::new();
    let mut removed_merges = Vec::new();

    for t_sh in &target.sheets {
        let b_sh_opt = base
            .sheets
            .iter()
            .find(|bs| bs.name.eq_ignore_ascii_case(&t_sh.name));

        let mut coords: BTreeMap<CellAddr, (Option<String>, CellValue, Option<String>, CellValue)> =
            BTreeMap::new();

        if let Some(b_sh) = b_sh_opt {
            for (r, cells) in b_sh.iter_all_rows() {
                for (c, sc) in cells {
                    if sc.is_spill_ghost {
                        continue;
                    }
                    let addr = CellAddr { row: r, col: c };
                    coords.insert(
                        addr,
                        (
                            sc.raw_formula.clone(),
                            sc.value.clone(),
                            None,
                            CellValue::Blank,
                        ),
                    );
                }
            }
            for bm in &b_sh.merges {
                if !t_sh.merges.contains(bm) {
                    removed_merges.push((t_sh.name.clone(), *bm));
                }
            }
            for tm in &t_sh.merges {
                if !b_sh.merges.contains(tm) {
                    added_merges.push((t_sh.name.clone(), *tm));
                }
            }
        } else {
            for tm in &t_sh.merges {
                added_merges.push((t_sh.name.clone(), *tm));
            }
        }

        for (r, cells) in t_sh.iter_all_rows() {
            for (c, sc) in cells {
                if sc.is_spill_ghost {
                    continue;
                }
                let addr = CellAddr { row: r, col: c };
                let entry =
                    coords
                        .entry(addr)
                        .or_insert((None, CellValue::Blank, None, CellValue::Blank));
                entry.2 = sc.raw_formula.clone();
                entry.3 = sc.value.clone();
            }
        }

        for (addr, (bf, bv, af, av)) in coords {
            let b_repr = cell_semantic_repr(bf.as_deref(), &bv);
            let a_repr = cell_semantic_repr(af.as_deref(), &av);
            if b_repr != a_repr {
                cell_hunks.push(CellDiffHunk {
                    sheet_name: t_sh.name.clone(),
                    addr,
                    before_formula: bf,
                    before_value: bv,
                    after_formula: af,
                    after_value: av,
                });
            }
        }
    }

    WorkbookPatch {
        added_sheets,
        deleted_sheets,
        cell_hunks,
        added_merges,
        removed_merges,
    }
}

/// Applies a `WorkbookPatch` atomically onto `engine` inside a checkpointed edit.
pub fn apply_workbook_patch(
    engine: &mut WorkbookEngine,
    patch: &WorkbookPatch,
) -> Result<(), EngineError> {
    engine.run_checkpointed_edit(|eng| {
        for (idx, name) in &patch.added_sheets {
            if eng.sheet_id(name).is_none() {
                let pos = (*idx).min(eng.sheets.len());
                let _ = eng.insert_sheet_at(pos, name)?;
            }
        }

        for (sh_name, m) in &patch.removed_merges {
            if let Some(sid) = eng.sheet_id(sh_name) {
                eng.sheets[sid.0 as usize].merges.retain(|x| x != m);
            }
        }

        for hunk in &patch.cell_hunks {
            if let Some(sid) = eng.sheet_id(&hunk.sheet_name) {
                let s_idx = sid.0 as usize;
                let st = eng.sheets[s_idx]
                    .get(hunk.addr)
                    .map(|sc| sc.style)
                    .unwrap_or_default();
                if let Some(ref rf) = hunk.after_formula {
                    eng.sheets[s_idx].set_cell(
                        hunk.addr,
                        StoredCell {
                            raw_formula: Some(rf.clone()),
                            value: CellValue::Blank,
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                } else if hunk.after_value.is_blank() && st.0 == 0 {
                    eng.sheets[s_idx].set_cell(hunk.addr, StoredCell::default());
                } else {
                    eng.sheets[s_idx].set_cell(
                        hunk.addr,
                        StoredCell {
                            raw_formula: None,
                            value: hunk.after_value.clone(),
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
        }

        for (sh_name, m) in &patch.added_merges {
            if let Some(sid) = eng.sheet_id(sh_name) {
                eng.sheets[sid.0 as usize].add_merge(*m);
            }
        }

        for del_name in &patch.deleted_sheets {
            if eng.sheets.len() > 1 {
                if let Some(sid) = eng.sheet_id(del_name) {
                    let _ = eng.delete_sheet(sid);
                }
            }
        }

        eng.rebuild_all_formula_bindings_and_recalc();
        Ok(())
    })
}

/// Performs a three-way merge of `ours` and `theirs` against common ancestor `base` using `policy`.
pub fn three_way_merge_workbooks(
    base: &WorkbookEngine,
    ours: &WorkbookEngine,
    theirs: &WorkbookEngine,
    policy: ConflictResolutionPolicy,
) -> Result<(WorkbookEngine, ThreeWayMergeReport), EngineError> {
    let patch_ours = diff_workbooks_to_patch(base, ours);
    let patch_theirs = diff_workbooks_to_patch(base, theirs);

    let mut merged = WorkbookEngine::from_xlsx_bytes(&base.to_xlsx_bytes())?;

    for (idx, nm) in &patch_ours.added_sheets {
        if merged.sheet_id(nm).is_none() {
            let pos = (*idx).min(merged.sheets.len());
            let _ = merged.insert_sheet_at(pos, nm)?;
        }
    }
    for (_, nm) in &patch_theirs.added_sheets {
        if merged.sheet_id(nm).is_none() {
            let pos = merged.sheets.len();
            let _ = merged.insert_sheet_at(pos, nm)?;
        }
    }

    let mut ours_map: HashMap<(String, CellAddr), &CellDiffHunk> = HashMap::new();
    for h in &patch_ours.cell_hunks {
        ours_map.insert((h.sheet_name.to_uppercase(), h.addr), h);
    }

    let mut theirs_map: HashMap<(String, CellAddr), &CellDiffHunk> = HashMap::new();
    for h in &patch_theirs.cell_hunks {
        theirs_map.insert((h.sheet_name.to_uppercase(), h.addr), h);
    }

    let mut all_keys: Vec<(String, CellAddr)> = ours_map.keys().cloned().collect();
    for k in theirs_map.keys() {
        if !ours_map.contains_key(k) {
            all_keys.push(k.clone());
        }
    }
    all_keys.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| (a.1.row, a.1.col).cmp(&(b.1.row, b.1.col)))
    });

    let mut applied_ours = 0usize;
    let mut applied_theirs = 0usize;
    let mut conflicts = Vec::new();

    for key in all_keys {
        match (ours_map.get(&key), theirs_map.get(&key)) {
            (Some(&oh), None) => {
                apply_single_hunk_raw(&mut merged, oh);
                applied_ours += 1;
            }
            (None, Some(&th)) => {
                apply_single_hunk_raw(&mut merged, th);
                applied_theirs += 1;
            }
            (Some(&oh), Some(&th)) => {
                let o_rep = cell_semantic_repr(oh.after_formula.as_deref(), &oh.after_value);
                let t_rep = cell_semantic_repr(th.after_formula.as_deref(), &th.after_value);
                if o_rep == t_rep {
                    apply_single_hunk_raw(&mut merged, oh);
                    applied_ours += 1;
                } else {
                    let b_rep = cell_semantic_repr(oh.before_formula.as_deref(), &oh.before_value);
                    conflicts.push(MergeConflictRecord {
                        sheet_name: oh.sheet_name.clone(),
                        addr: oh.addr,
                        base_repr: b_rep,
                        ours_repr: o_rep.clone(),
                        theirs_repr: t_rep.clone(),
                    });
                    match policy {
                        ConflictResolutionPolicy::PreferOurs => {
                            apply_single_hunk_raw(&mut merged, oh);
                            applied_ours += 1;
                        }
                        ConflictResolutionPolicy::PreferTheirs => {
                            apply_single_hunk_raw(&mut merged, th);
                            applied_theirs += 1;
                        }
                        ConflictResolutionPolicy::KeepConflictMarkers => {
                            if let Some(sid) = merged.sheet_id(&oh.sheet_name) {
                                merged.sheets[sid.0 as usize].set_cell(
                                    oh.addr,
                                    StoredCell {
                                        raw_formula: None,
                                        value: CellValue::Text(format!(
                                            "<<<<<<< OURS: {} | THEIRS: {} >>>>>>>",
                                            o_rep, t_rep
                                        )),
                                        style: Default::default(),
                                        is_spill_ghost: false,
                                    },
                                );
                            }
                        }
                    }
                }
            }
            (None, None) => {}
        }
    }

    merged.rebuild_all_formula_bindings_and_recalc();
    merged.clear_undo_history();

    Ok((
        merged,
        ThreeWayMergeReport {
            applied_ours_hunks: applied_ours,
            applied_theirs_hunks: applied_theirs,
            conflicts,
        },
    ))
}

fn apply_single_hunk_raw(eng: &mut WorkbookEngine, hunk: &CellDiffHunk) {
    if let Some(sid) = eng.sheet_id(&hunk.sheet_name) {
        let s_idx = sid.0 as usize;
        let st = eng.sheets[s_idx]
            .get(hunk.addr)
            .map(|sc| sc.style)
            .unwrap_or_default();
        if let Some(ref rf) = hunk.after_formula {
            eng.sheets[s_idx].set_cell(
                hunk.addr,
                StoredCell {
                    raw_formula: Some(rf.clone()),
                    value: CellValue::Blank,
                    style: st,
                    is_spill_ghost: false,
                },
            );
        } else {
            eng.sheets[s_idx].set_cell(
                hunk.addr,
                StoredCell {
                    raw_formula: None,
                    value: hunk.after_value.clone(),
                    style: st,
                    is_spill_ghost: false,
                },
            );
        }
    }
}
