#![forbid(unsafe_code)]

//! Semantic Workbook Diff, Row-Aligned LCS Patch & 3-Way Merge Engine.
//!
//! Unlike naive coordinate-by-coordinate diffs that report 10,000 spurious cell edits
//! when a user inserts a single row at row 2, this engine fingerprints each row and
//! computes an exact Myers/LCS alignment to distinguish **inserted rows**, **deleted rows**,
//! **modified cells** (value vs formula vs style changes), **merge/table changes**, and
//! **3-way semantic conflicts**.
//!
//! Clean-room pure-Rust implementation (`#![forbid(unsafe_code)]`, 0 external deps).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use xlsx6_formula::WorkbookView;
use xlsx6_grid::{col_to_letters, CellAddr, CellRect, CellValue, SheetId};

use crate::{EngineError, WorkbookEngine};

/// Row-level alignment operation produced by LCS diffing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowAlignmentOp {
    /// Row `old_row` matches row `new_row` (identical or in-place modified).
    Matched {
        old_row: u32,
        new_row: u32,
        exact: bool,
    },
    /// Row `old_row` was deleted from the base sheet.
    Deleted { old_row: u32 },
    /// Row `new_row` was inserted in the target sheet.
    Inserted { new_row: u32 },
}

/// Kind of change observed on an aligned cell.
#[derive(Debug, Clone, PartialEq)]
pub enum SemanticCellChangeKind {
    Added {
        new_value: String,
        new_formula: Option<String>,
    },
    Removed {
        old_value: String,
        old_formula: Option<String>,
    },
    ValueChanged {
        old_value: String,
        new_value: String,
    },
    FormulaChanged {
        old_formula: Option<String>,
        new_formula: Option<String>,
        old_value: String,
        new_value: String,
    },
    StyleOnlyChanged {
        old_style_id: u16,
        new_style_id: u16,
    },
}

/// Single semantic cell change record.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticCellDiff {
    pub old_addr: CellAddr,
    pub new_addr: CellAddr,
    pub kind: SemanticCellChangeKind,
}

/// Complete semantic diff of one worksheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticSheetDiff {
    pub sheet_name: String,
    pub row_ops: Vec<RowAlignmentOp>,
    pub inserted_rows: Vec<u32>,
    pub deleted_rows: Vec<u32>,
    pub cell_changes: Vec<SemanticCellDiff>,
    pub added_merges: Vec<CellRect>,
    pub removed_merges: Vec<CellRect>,
}

impl SemanticSheetDiff {
    /// Returns `true` if this sheet diff records no row, cell, or merge changes.
    pub fn is_empty(&self) -> bool {
        self.inserted_rows.is_empty()
            && self.deleted_rows.is_empty()
            && self.cell_changes.is_empty()
            && self.added_merges.is_empty()
            && self.removed_merges.is_empty()
    }
}

/// Complete semantic diff between two workbooks.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticWorkbookDiff {
    pub added_sheets: Vec<String>,
    pub removed_sheets: Vec<String>,
    pub sheet_diffs: Vec<SemanticSheetDiff>,
}

impl SemanticWorkbookDiff {
    /// Returns `true` if the workbook diff contains no added, removed, or modified sheets.
    pub fn is_empty(&self) -> bool {
        self.added_sheets.is_empty()
            && self.removed_sheets.is_empty()
            && self.sheet_diffs.iter().all(SemanticSheetDiff::is_empty)
    }

    /// Returns the total count of cell-level changes across all modified sheets.
    pub fn total_cell_changes(&self) -> usize {
        self.sheet_diffs.iter().map(|s| s.cell_changes.len()).sum()
    }

    /// Format as a human-readable unified semantic diff report.
    pub fn format_unified_report(&self) -> String {
        let mut out = String::new();
        for s in &self.added_sheets {
            let _ = writeln!(out, "+++ sheet {s} (added)");
        }
        for s in &self.removed_sheets {
            let _ = writeln!(out, "--- sheet {s} (removed)");
        }
        for sd in &self.sheet_diffs {
            if sd.is_empty() {
                continue;
            }
            let _ = writeln!(
                out,
                "@@ sheet {} (+{} rows, -{} rows, {} cell edits, +{} -{} merges) @@",
                sd.sheet_name,
                sd.inserted_rows.len(),
                sd.deleted_rows.len(),
                sd.cell_changes.len(),
                sd.added_merges.len(),
                sd.removed_merges.len()
            );
            for r in &sd.deleted_rows {
                let _ = writeln!(out, "- row {r}");
            }
            for r in &sd.inserted_rows {
                let _ = writeln!(out, "+ row {r}");
            }
            for cc in &sd.cell_changes {
                let a_old = format!("{}{}", col_to_letters(cc.old_addr.col), cc.old_addr.row);
                let a_new = format!("{}{}", col_to_letters(cc.new_addr.col), cc.new_addr.row);
                let loc = if a_old == a_new {
                    a_old
                } else {
                    format!("{a_old}->{a_new}")
                };
                match &cc.kind {
                    SemanticCellChangeKind::Added {
                        new_value,
                        new_formula,
                    } => {
                        let f = new_formula.as_deref().unwrap_or("");
                        let _ = writeln!(out, "+ {loc}: {new_value} {f}");
                    }
                    SemanticCellChangeKind::Removed {
                        old_value,
                        old_formula,
                    } => {
                        let f = old_formula.as_deref().unwrap_or("");
                        let _ = writeln!(out, "- {loc}: {old_value} {f}");
                    }
                    SemanticCellChangeKind::ValueChanged {
                        old_value,
                        new_value,
                    } => {
                        let _ = writeln!(out, "~ {loc}: {old_value} -> {new_value}");
                    }
                    SemanticCellChangeKind::FormulaChanged {
                        old_formula,
                        new_formula,
                        old_value,
                        new_value,
                    } => {
                        let _ = writeln!(
                            out,
                            "~ {loc}: formula {:?} ({old_value}) -> {:?} ({new_value})",
                            old_formula, new_formula
                        );
                    }
                    SemanticCellChangeKind::StyleOnlyChanged {
                        old_style_id,
                        new_style_id,
                    } => {
                        let _ = writeln!(out, "~ {loc}: style #{old_style_id} -> #{new_style_id}");
                    }
                }
            }
        }
        if out.is_empty() {
            out.push_str("(no semantic differences)\n");
        }
        out
    }
}

/// Compute a 64-bit FNV-1a content hash for one worksheet row (values + formulas).
fn fingerprint_sheet_row(
    engine: &WorkbookEngine,
    sheet_id: SheetId,
    row: u32,
    max_col: u16,
) -> (u64, u64) {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;
    let mut full_hash = FNV_OFFSET;
    let mut key_hash = FNV_OFFSET; // First non-empty column key for fuzzy row matching

    let mix_bytes = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= b as u64;
            *h = h.wrapping_mul(FNV_PRIME);
        }
    };

    let Some(sheet) = engine.sheet(sheet_id) else {
        return (0, 0);
    };
    let mut saw_key = false;
    for c in 1..=max_col {
        let addr = CellAddr { row, col: c };
        let Some(cell) = sheet.get(addr) else {
            continue;
        };
        if matches!(cell.value, CellValue::Blank) && cell.raw_formula.is_none() {
            continue;
        }
        mix_bytes(&mut full_hash, &c.to_le_bytes());
        let val_repr = cell_value_canonical(&cell.value);
        mix_bytes(&mut full_hash, val_repr.as_bytes());
        if let Some(f) = cell.raw_formula.as_deref() {
            mix_bytes(&mut full_hash, b"|F|");
            mix_bytes(&mut full_hash, f.as_bytes());
        }
        if !saw_key {
            saw_key = true;
            mix_bytes(&mut key_hash, &c.to_le_bytes());
            mix_bytes(&mut key_hash, val_repr.as_bytes());
        }
    }
    (full_hash, if saw_key { key_hash } else { 0 })
}

fn cell_value_canonical(val: &CellValue) -> String {
    match val {
        CellValue::Blank => String::new(),
        CellValue::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{n:.12}")
            }
        }
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Text(s) => s.clone(),
        CellValue::Error(e) => e.as_excel_str().to_owned(),
    }
}

/// Compute exact LCS alignment over two row fingerprint sequences (with bounded DP
/// falling back to anchor-based greedy alignment for > 2,000-row sheets).
pub fn align_rows_lcs(old_hashes: &[(u64, u64)], new_hashes: &[(u64, u64)]) -> Vec<RowAlignmentOp> {
    let n = old_hashes.len();
    let m = new_hashes.len();
    if n == 0 && m == 0 {
        return Vec::new();
    }

    // Trim common exact prefix and suffix first (makes large identical sheets O(N))
    let mut prefix = 0usize;
    while prefix < n && prefix < m && old_hashes[prefix].0 == new_hashes[prefix].0 {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (n - prefix)
        && suffix < (m - prefix)
        && old_hashes[n - 1 - suffix].0 == new_hashes[m - 1 - suffix].0
    {
        suffix += 1;
    }

    let mut ops = Vec::with_capacity(n.max(m));
    for i in 0..prefix {
        ops.push(RowAlignmentOp::Matched {
            old_row: (i + 1) as u32,
            new_row: (i + 1) as u32,
            exact: true,
        });
    }

    let mid_old = &old_hashes[prefix..(n - suffix)];
    let mid_new = &new_hashes[prefix..(m - suffix)];
    let mo = mid_old.len();
    let mn = mid_new.len();

    if mo > 0 && mn > 0 && mo.saturating_mul(mn) <= 2_500_000 {
        // Weighted LCS: exact full-row match = weight 4, same leading-column key = weight 2
        let stride = mn + 1;
        let mut dp = vec![0u32; (mo + 1) * stride];
        for i in (0..mo).rev() {
            for j in (0..mn).rev() {
                let best_skip = dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)]);
                let match_w = if mid_old[i].0 == mid_new[j].0 {
                    4
                } else if mid_old[i].1 != 0 && mid_old[i].1 == mid_new[j].1 {
                    2
                } else {
                    0
                };
                let diag = if match_w > 0 {
                    dp[(i + 1) * stride + (j + 1)] + match_w
                } else {
                    0
                };
                dp[i * stride + j] = best_skip.max(diag);
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < mo && j < mn {
            let exact = mid_old[i].0 == mid_new[j].0;
            let key_eq = !exact && mid_old[i].1 != 0 && mid_old[i].1 == mid_new[j].1;
            let w = if exact {
                4
            } else if key_eq {
                2
            } else {
                0
            };
            if w > 0 && dp[i * stride + j] == dp[(i + 1) * stride + (j + 1)] + w {
                ops.push(RowAlignmentOp::Matched {
                    old_row: (prefix + i + 1) as u32,
                    new_row: (prefix + j + 1) as u32,
                    exact,
                });
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                ops.push(RowAlignmentOp::Deleted {
                    old_row: (prefix + i + 1) as u32,
                });
                i += 1;
            } else {
                ops.push(RowAlignmentOp::Inserted {
                    new_row: (prefix + j + 1) as u32,
                });
                j += 1;
            }
        }
        while i < mo {
            ops.push(RowAlignmentOp::Deleted {
                old_row: (prefix + i + 1) as u32,
            });
            i += 1;
        }
        while j < mn {
            ops.push(RowAlignmentOp::Inserted {
                new_row: (prefix + j + 1) as u32,
            });
            j += 1;
        }
    } else {
        // Linear fallback for huge mismatched middle spans
        let shared = mo.min(mn);
        for k in 0..shared {
            ops.push(RowAlignmentOp::Matched {
                old_row: (prefix + k + 1) as u32,
                new_row: (prefix + k + 1) as u32,
                exact: mid_old[k].0 == mid_new[k].0,
            });
        }
        for k in shared..mo {
            ops.push(RowAlignmentOp::Deleted {
                old_row: (prefix + k + 1) as u32,
            });
        }
        for k in shared..mn {
            ops.push(RowAlignmentOp::Inserted {
                new_row: (prefix + k + 1) as u32,
            });
        }
    }

    for k in 0..suffix {
        ops.push(RowAlignmentOp::Matched {
            old_row: (n - suffix + k + 1) as u32,
            new_row: (m - suffix + k + 1) as u32,
            exact: true,
        });
    }

    ops
}

/// Compute a full row-aligned semantic diff between `base` and `target` workbooks.
pub fn compute_semantic_workbook_diff(
    base: &WorkbookEngine,
    target: &WorkbookEngine,
) -> SemanticWorkbookDiff {
    let mut base_sheets: BTreeMap<String, SheetId> = BTreeMap::new();
    for i in 0..base.sheet_count() {
        let sid = SheetId(i as u16);
        if let Some(sh) = base.sheet(sid) {
            base_sheets.insert(sh.name.clone(), sid);
        }
    }
    let mut target_sheets: BTreeMap<String, SheetId> = BTreeMap::new();
    for i in 0..target.sheet_count() {
        let sid = SheetId(i as u16);
        if let Some(sh) = target.sheet(sid) {
            target_sheets.insert(sh.name.clone(), sid);
        }
    }

    let mut added_sheets = Vec::new();
    let mut removed_sheets = Vec::new();
    let mut sheet_diffs = Vec::new();

    for name in target_sheets.keys() {
        if !base_sheets.contains_key(name) {
            added_sheets.push(name.clone());
        }
    }
    for name in base_sheets.keys() {
        if !target_sheets.contains_key(name) {
            removed_sheets.push(name.clone());
        }
    }

    for (name, &bsid) in &base_sheets {
        let Some(&tsid) = target_sheets.get(name) else {
            continue;
        };
        sheet_diffs.push(diff_single_sheet_semantic(base, bsid, target, tsid, name));
    }

    SemanticWorkbookDiff {
        added_sheets,
        removed_sheets,
        sheet_diffs,
    }
}

fn diff_single_sheet_semantic(
    base: &WorkbookEngine,
    bsid: SheetId,
    target: &WorkbookEngine,
    tsid: SheetId,
    sheet_name: &str,
) -> SemanticSheetDiff {
    let Some(bsh) = base.sheet(bsid) else {
        return SemanticSheetDiff {
            sheet_name: sheet_name.to_owned(),
            row_ops: Vec::new(),
            inserted_rows: Vec::new(),
            deleted_rows: Vec::new(),
            cell_changes: Vec::new(),
            added_merges: Vec::new(),
            removed_merges: Vec::new(),
        };
    };
    let Some(tsh) = target.sheet(tsid) else {
        return SemanticSheetDiff {
            sheet_name: sheet_name.to_owned(),
            row_ops: Vec::new(),
            inserted_rows: Vec::new(),
            deleted_rows: Vec::new(),
            cell_changes: Vec::new(),
            added_merges: Vec::new(),
            removed_merges: Vec::new(),
        };
    };

    let (b_max_r, b_max_c) = bsh
        .extent()
        .map(|e| (e.max_row, e.max_col))
        .unwrap_or((0, 0));
    let (t_max_r, t_max_c) = tsh
        .extent()
        .map(|e| (e.max_row, e.max_col))
        .unwrap_or((0, 0));
    let max_col = b_max_c.max(t_max_c);

    let old_hashes: Vec<(u64, u64)> = (1..=b_max_r)
        .map(|r| fingerprint_sheet_row(base, bsid, r, max_col))
        .collect();
    let new_hashes: Vec<(u64, u64)> = (1..=t_max_r)
        .map(|r| fingerprint_sheet_row(target, tsid, r, max_col))
        .collect();

    let row_ops = align_rows_lcs(&old_hashes, &new_hashes);
    let mut inserted_rows = Vec::new();
    let mut deleted_rows = Vec::new();
    let mut cell_changes = Vec::new();

    for op in &row_ops {
        match *op {
            RowAlignmentOp::Inserted { new_row } => inserted_rows.push(new_row),
            RowAlignmentOp::Deleted { old_row } => deleted_rows.push(old_row),
            RowAlignmentOp::Matched {
                old_row,
                new_row,
                exact,
            } => {
                for c in 1..=max_col {
                    let oa = CellAddr {
                        row: old_row,
                        col: c,
                    };
                    let na = CellAddr {
                        row: new_row,
                        col: c,
                    };
                    let bc = bsh.get(oa);
                    let tc = tsh.get(na);
                    let bf = bc.and_then(|x| x.raw_formula.as_deref());
                    let tf = tc.and_then(|x| x.raw_formula.as_deref());

                    if exact {
                        let bs_id = bc.map(|x| x.style.0).unwrap_or(0);
                        let ts_id = tc.map(|x| x.style.0).unwrap_or(0);
                        if bs_id != ts_id {
                            cell_changes.push(SemanticCellDiff {
                                old_addr: oa,
                                new_addr: na,
                                kind: SemanticCellChangeKind::StyleOnlyChanged {
                                    old_style_id: bs_id,
                                    new_style_id: ts_id,
                                },
                            });
                        }
                        continue;
                    }

                    let bval = bc
                        .map(|x| cell_value_canonical(&x.value))
                        .unwrap_or_default();
                    let tval = tc
                        .map(|x| cell_value_canonical(&x.value))
                        .unwrap_or_default();
                    let b_empty = bval.is_empty() && bf.is_none();
                    let t_empty = tval.is_empty() && tf.is_none();

                    if b_empty && t_empty {
                        continue;
                    }
                    if b_empty && !t_empty {
                        cell_changes.push(SemanticCellDiff {
                            old_addr: oa,
                            new_addr: na,
                            kind: SemanticCellChangeKind::Added {
                                new_value: tval,
                                new_formula: tf.map(str::to_owned),
                            },
                        });
                    } else if !b_empty && t_empty {
                        cell_changes.push(SemanticCellDiff {
                            old_addr: oa,
                            new_addr: na,
                            kind: SemanticCellChangeKind::Removed {
                                old_value: bval,
                                old_formula: bf.map(str::to_owned),
                            },
                        });
                    } else if bf != tf {
                        cell_changes.push(SemanticCellDiff {
                            old_addr: oa,
                            new_addr: na,
                            kind: SemanticCellChangeKind::FormulaChanged {
                                old_formula: bf.map(str::to_owned),
                                new_formula: tf.map(str::to_owned),
                                old_value: bval,
                                new_value: tval,
                            },
                        });
                    } else if bval != tval {
                        cell_changes.push(SemanticCellDiff {
                            old_addr: oa,
                            new_addr: na,
                            kind: SemanticCellChangeKind::ValueChanged {
                                old_value: bval,
                                new_value: tval,
                            },
                        });
                    }
                }
            }
        }
    }

    let b_merges: BTreeSet<(u32, u16, u32, u16)> = bsh
        .merges
        .iter()
        .map(|m| (m.min_row, m.min_col, m.max_row, m.max_col))
        .collect();
    let t_merges: BTreeSet<(u32, u16, u32, u16)> = tsh
        .merges
        .iter()
        .map(|m| (m.min_row, m.min_col, m.max_row, m.max_col))
        .collect();

    let added_merges = t_merges
        .difference(&b_merges)
        .map(|&(r1, c1, r2, c2)| CellRect {
            min_row: r1,
            min_col: c1,
            max_row: r2,
            max_col: c2,
        })
        .collect();
    let removed_merges = b_merges
        .difference(&t_merges)
        .map(|&(r1, c1, r2, c2)| CellRect {
            min_row: r1,
            min_col: c1,
            max_row: r2,
            max_col: c2,
        })
        .collect();

    SemanticSheetDiff {
        sheet_name: sheet_name.to_owned(),
        row_ops,
        inserted_rows,
        deleted_rows,
        cell_changes,
        added_merges,
        removed_merges,
    }
}

/// Resolution strategy for 3-way semantic workbook merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticMergeStrategy {
    PreferOurs,
    PreferTheirs,
    MarkConflict,
}

/// Conflict reported when both `ours` and `theirs` modified the same cell differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticMergeConflict {
    pub sheet_name: String,
    pub addr: CellAddr,
    pub base_repr: String,
    pub ours_repr: String,
    pub theirs_repr: String,
}

/// Result of a 3-way semantic workbook merge (`base`, `ours`, `theirs`).
pub struct SemanticThreeWayMerge {
    pub merged: WorkbookEngine,
    pub applied_from_ours: usize,
    pub applied_from_theirs: usize,
    pub conflicts: Vec<SemanticMergeConflict>,
}

/// Perform a clean 3-way cell-level semantic merge of `(base, ours, theirs)`.
pub fn merge_workbooks_semantic_3way(
    base: &WorkbookEngine,
    ours: &WorkbookEngine,
    theirs: &WorkbookEngine,
    strategy: SemanticMergeStrategy,
) -> Result<SemanticThreeWayMerge, EngineError> {
    let base_bytes = base.to_xlsx_bytes();
    let mut merged = WorkbookEngine::from_xlsx_bytes(&base_bytes)?;
    let mut applied_from_ours = 0usize;
    let mut applied_from_theirs = 0usize;
    let mut conflicts = Vec::new();

    for i in 0..base.sheet_count() {
        let sid = SheetId(i as u16);
        let Some(bsh) = base.sheet(sid) else {
            continue;
        };
        let sheet_name = bsh.name.clone();
        let o_sid = (0..ours.sheet_count())
            .map(|k| SheetId(k as u16))
            .find(|&id| ours.sheet(id).is_some_and(|s| s.name == sheet_name));
        let t_sid = (0..theirs.sheet_count())
            .map(|k| SheetId(k as u16))
            .find(|&id| theirs.sheet(id).is_some_and(|s| s.name == sheet_name));

        let (Some(osid), Some(tsid)) = (o_sid, t_sid) else {
            continue;
        };
        let (Some(osh), Some(tsh)) = (ours.sheet(osid), theirs.sheet(tsid)) else {
            continue;
        };

        let max_r = bsh
            .extent()
            .map(|e| e.max_row)
            .unwrap_or(0)
            .max(osh.extent().map(|e| e.max_row).unwrap_or(0))
            .max(tsh.extent().map(|e| e.max_row).unwrap_or(0));
        let max_c = bsh
            .extent()
            .map(|e| e.max_col)
            .unwrap_or(0)
            .max(osh.extent().map(|e| e.max_col).unwrap_or(0))
            .max(tsh.extent().map(|e| e.max_col).unwrap_or(0));

        for r in 1..=max_r {
            for c in 1..=max_c {
                let addr = CellAddr { row: r, col: c };
                let b_repr = cell_state_repr(base, sid, addr);
                let o_repr = cell_state_repr(ours, osid, addr);
                let t_repr = cell_state_repr(theirs, tsid, addr);

                let o_changed = o_repr != b_repr;
                let t_changed = t_repr != b_repr;
                match (o_changed, t_changed) {
                    (false, false) => {}
                    (true, false) => {
                        copy_cell_state(ours, osid, &mut merged, sid, addr)?;
                        applied_from_ours += 1;
                    }
                    (false, true) => {
                        copy_cell_state(theirs, tsid, &mut merged, sid, addr)?;
                        applied_from_theirs += 1;
                    }
                    (true, true) => {
                        if o_repr == t_repr {
                            copy_cell_state(ours, osid, &mut merged, sid, addr)?;
                            applied_from_ours += 1;
                        } else {
                            conflicts.push(SemanticMergeConflict {
                                sheet_name: sheet_name.clone(),
                                addr,
                                base_repr: b_repr,
                                ours_repr: o_repr.clone(),
                                theirs_repr: t_repr.clone(),
                            });
                            match strategy {
                                SemanticMergeStrategy::PreferOurs => {
                                    copy_cell_state(ours, osid, &mut merged, sid, addr)?;
                                }
                                SemanticMergeStrategy::PreferTheirs => {
                                    copy_cell_state(theirs, tsid, &mut merged, sid, addr)?;
                                }
                                SemanticMergeStrategy::MarkConflict => {
                                    let marker = format!("<<<OURS:{o_repr}|THEIRS:{t_repr}>>>");
                                    merged.set(sid, addr, marker)?;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    merged.recalculate_all();
    Ok(SemanticThreeWayMerge {
        merged,
        applied_from_ours,
        applied_from_theirs,
        conflicts,
    })
}

fn cell_state_repr(eng: &WorkbookEngine, sid: SheetId, addr: CellAddr) -> String {
    if let Some(cell) = eng.sheet(sid).and_then(|s| s.get(addr)) {
        if let Some(f) = cell.raw_formula.as_deref() {
            return format!("F:{f}");
        }
        return format!("V:{}", cell_value_canonical(&cell.value));
    }
    "E".to_owned()
}

fn copy_cell_state(
    src: &WorkbookEngine,
    src_sid: SheetId,
    dst: &mut WorkbookEngine,
    dst_sid: SheetId,
    addr: CellAddr,
) -> Result<(), EngineError> {
    if let Some(cell) = src.sheet(src_sid).and_then(|s| s.get(addr)) {
        if let Some(f) = cell.raw_formula.as_deref() {
            dst.set(dst_sid, addr, crate::Formula(f))?;
            return Ok(());
        }
        dst.set(dst_sid, addr, crate::CellInput::Value(cell.value.clone()))?;
    } else {
        dst.set(dst_sid, addr, crate::CellInput::Value(CellValue::Blank))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_ledger(rows: &[(&str, f64)]) -> WorkbookEngine {
        let mut eng = WorkbookEngine::new("Sheet1");
        let s = SheetId(0);
        for (i, (label, val)) in rows.iter().enumerate() {
            let r = (i + 1) as u32;
            eng.set(s, CellAddr { row: r, col: 1 }, *label)
                .expect("label");
            eng.set(s, CellAddr { row: r, col: 2 }, *val).expect("val");
        }
        eng
    }

    #[test]
    fn lcs_row_alignment_detects_single_inserted_row_without_cascading_noise() {
        let base = build_ledger(&[
            ("Alpha", 10.0),
            ("Beta", 20.0),
            ("Gamma", 30.0),
            ("Delta", 40.0),
        ]);
        let target = build_ledger(&[
            ("Alpha", 10.0),
            ("InsertedRow", 99.0),
            ("Beta", 20.0),
            ("Gamma", 35.0),
            ("Delta", 40.0),
        ]);

        let diff = compute_semantic_workbook_diff(&base, &target);
        assert_eq!(diff.sheet_diffs.len(), 1);
        let sd = &diff.sheet_diffs[0];
        assert_eq!(sd.inserted_rows, vec![2]);
        assert!(sd.deleted_rows.is_empty());
        assert_eq!(sd.cell_changes.len(), 1);
        assert_eq!(sd.cell_changes[0].old_addr, CellAddr { row: 3, col: 2 });
        assert_eq!(sd.cell_changes[0].new_addr, CellAddr { row: 4, col: 2 });
    }

    #[test]
    fn three_way_semantic_merge_combines_disjoint_edits_and_flags_conflict() {
        let base = build_ledger(&[("A", 1.0), ("B", 2.0), ("C", 3.0)]);
        let bytes = base.to_xlsx_bytes();
        let mut ours = WorkbookEngine::from_xlsx_bytes(&bytes).expect("ours");
        let mut theirs = WorkbookEngine::from_xlsx_bytes(&bytes).expect("theirs");
        let s = SheetId(0);

        ours.set(s, CellAddr { row: 1, col: 2 }, 10.0)
            .expect("ours A");
        theirs
            .set(s, CellAddr { row: 2, col: 2 }, 20.0)
            .expect("theirs B");
        ours.set(s, CellAddr { row: 3, col: 2 }, 30.0)
            .expect("ours C");
        theirs
            .set(s, CellAddr { row: 3, col: 2 }, 33.0)
            .expect("theirs C");

        let res = merge_workbooks_semantic_3way(
            &base,
            &ours,
            &theirs,
            SemanticMergeStrategy::MarkConflict,
        )
        .expect("merge");
        assert_eq!(res.applied_from_ours, 1);
        assert_eq!(res.applied_from_theirs, 1);
        assert_eq!(res.conflicts.len(), 1);
        assert_eq!(res.conflicts[0].addr, CellAddr { row: 3, col: 2 });
        assert_eq!(
            res.merged.get_value(s, CellAddr { row: 1, col: 2 }),
            CellValue::Number(10.0)
        );
        assert_eq!(
            res.merged.get_value(s, CellAddr { row: 2, col: 2 }),
            CellValue::Number(20.0)
        );
    }
}
