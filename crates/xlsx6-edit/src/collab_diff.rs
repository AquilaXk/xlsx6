use std::collections::{BTreeMap, HashMap};

use xlsx6_grid::{CellAddr, CellRect, CellValue, DefinedNameRecord, SheetId, StoredCell, StyleId};

use crate::{CellInput, EngineError, StylePatch, WorkbookEngine};

pub type ReplicaId = u64;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VectorClock {
    pub clocks: BTreeMap<ReplicaId, u64>,
}

impl VectorClock {
    pub fn new() -> Self {
        Self {
            clocks: BTreeMap::new(),
        }
    }

    pub fn tick(&mut self, replica: ReplicaId) -> u64 {
        let entry = self.clocks.entry(replica).or_insert(0);
        *entry += 1;
        *entry
    }

    pub fn get(&self, replica: ReplicaId) -> u64 {
        self.clocks.get(&replica).copied().unwrap_or(0)
    }

    pub fn merge(&mut self, other: &VectorClock) {
        for (&rep, &seq) in &other.clocks {
            let entry = self.clocks.entry(rep).or_insert(0);
            if seq > *entry {
                *entry = seq;
            }
        }
    }

    pub fn dominates_or_equal(&self, other: &VectorClock) -> bool {
        other.clocks.iter().all(|(&rep, &seq)| self.get(rep) >= seq)
    }

    pub fn is_concurrent_with(&self, other: &VectorClock) -> bool {
        !self.dominates_or_equal(other) && !other.dominates_or_equal(self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CollabOp {
    NoOp,
    SetCellValue {
        sheet: SheetId,
        addr: CellAddr,
        value: CellValue,
    },
    SetCellFormula {
        sheet: SheetId,
        addr: CellAddr,
        formula: String,
    },
    ClearRange {
        sheet: SheetId,
        rect: CellRect,
    },
    PatchRangeStyle {
        sheet: SheetId,
        rect: CellRect,
        patch: StylePatch,
    },
    InsertRows {
        sheet: SheetId,
        at_row: u32,
        count: u32,
    },
    DeleteRows {
        sheet: SheetId,
        at_row: u32,
        count: u32,
    },
    InsertCols {
        sheet: SheetId,
        at_col: u16,
        count: u16,
    },
    DeleteCols {
        sheet: SheetId,
        at_col: u16,
        count: u16,
    },
    SetRowHeight {
        sheet: SheetId,
        row: u32,
        height_pt: f64,
    },
    SetColWidth {
        sheet: SheetId,
        col: u16,
        width_chars: f64,
    },
    SetRowsHidden {
        sheet: SheetId,
        min_row: u32,
        max_row: u32,
        hidden: bool,
    },
    SetColsHidden {
        sheet: SheetId,
        min_col: u16,
        max_col: u16,
        hidden: bool,
    },
    AddMerge {
        sheet: SheetId,
        rect: CellRect,
    },
    RemoveMerge {
        sheet: SheetId,
        rect: CellRect,
    },
    InsertSheet {
        at_index: usize,
        name: String,
    },
    RenameSheet {
        sheet: SheetId,
        new_name: String,
    },
    DeleteSheet {
        sheet: SheetId,
    },
    UpsertDefinedName {
        name: String,
        local_sheet: Option<SheetId>,
        formula: String,
    },
    DeleteDefinedName {
        name: String,
        local_sheet: Option<SheetId>,
    },
    SetCellNoteText {
        sheet: SheetId,
        addr: CellAddr,
        author: String,
        text: Option<String>,
    },
    Batch(Vec<CollabOp>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollabEnvelope {
    pub author_replica: ReplicaId,
    pub author_seq: u64,
    pub base_server_rev: u64,
    pub clock: VectorClock,
    pub op: CollabOp,
}

fn transform_row_coord_against_insert(row: u32, at_row: u32, count: u32) -> u32 {
    if count == 0 || row < at_row {
        row
    } else {
        row.saturating_add(count).min(xlsx6_grid::EXCEL_MAX_ROWS)
    }
}

fn transform_row_coord_against_delete(row: u32, at_row: u32, count: u32) -> Option<u32> {
    if count == 0 || row < at_row {
        return Some(row);
    }
    let del_end = at_row.saturating_add(count - 1);
    if row <= del_end {
        None
    } else {
        Some(row - count)
    }
}

fn transform_col_coord_against_insert(col: u16, at_col: u16, count: u16) -> u16 {
    if count == 0 || col < at_col {
        col
    } else {
        col.saturating_add(count).min(xlsx6_grid::EXCEL_MAX_COLS)
    }
}

fn transform_col_coord_against_delete(col: u16, at_col: u16, count: u16) -> Option<u16> {
    if count == 0 || col < at_col {
        return Some(col);
    }
    let del_end = at_col.saturating_add(count - 1);
    if col <= del_end {
        None
    } else {
        Some(col - count)
    }
}

fn transform_rect_rows_insert(rect: CellRect, at_row: u32, count: u32) -> CellRect {
    if count == 0 || rect.max_row < at_row {
        return rect;
    }
    if rect.min_row >= at_row {
        CellRect {
            min_row: rect
                .min_row
                .saturating_add(count)
                .min(xlsx6_grid::EXCEL_MAX_ROWS),
            min_col: rect.min_col,
            max_row: rect
                .max_row
                .saturating_add(count)
                .min(xlsx6_grid::EXCEL_MAX_ROWS),
            max_col: rect.max_col,
        }
    } else {
        CellRect {
            min_row: rect.min_row,
            min_col: rect.min_col,
            max_row: rect
                .max_row
                .saturating_add(count)
                .min(xlsx6_grid::EXCEL_MAX_ROWS),
            max_col: rect.max_col,
        }
    }
}

fn transform_rect_rows_delete(rect: CellRect, at_row: u32, count: u32) -> Option<CellRect> {
    if count == 0 || rect.max_row < at_row {
        return Some(rect);
    }
    let del_end = at_row.saturating_add(count - 1);
    if rect.min_row >= at_row && rect.max_row <= del_end {
        return None;
    }
    let min_r = if rect.min_row > del_end {
        rect.min_row - count
    } else if rect.min_row >= at_row {
        at_row
    } else {
        rect.min_row
    };
    let max_r = if rect.max_row > del_end {
        rect.max_row - count
    } else if rect.max_row >= at_row {
        at_row.saturating_sub(1)
    } else {
        rect.max_row
    };
    if min_r == 0 || max_r == 0 || min_r > max_r {
        None
    } else {
        Some(CellRect {
            min_row: min_r,
            min_col: rect.min_col,
            max_row: max_r,
            max_col: rect.max_col,
        })
    }
}

fn transform_rect_cols_insert(rect: CellRect, at_col: u16, count: u16) -> CellRect {
    if count == 0 || rect.max_col < at_col {
        return rect;
    }
    if rect.min_col >= at_col {
        CellRect {
            min_row: rect.min_row,
            min_col: rect
                .min_col
                .saturating_add(count)
                .min(xlsx6_grid::EXCEL_MAX_COLS),
            max_row: rect.max_row,
            max_col: rect
                .max_col
                .saturating_add(count)
                .min(xlsx6_grid::EXCEL_MAX_COLS),
        }
    } else {
        CellRect {
            min_row: rect.min_row,
            min_col: rect.min_col,
            max_row: rect.max_row,
            max_col: rect
                .max_col
                .saturating_add(count)
                .min(xlsx6_grid::EXCEL_MAX_COLS),
        }
    }
}

fn transform_rect_cols_delete(rect: CellRect, at_col: u16, count: u16) -> Option<CellRect> {
    if count == 0 || rect.max_col < at_col {
        return Some(rect);
    }
    let del_end = at_col.saturating_add(count - 1);
    if rect.min_col >= at_col && rect.max_col <= del_end {
        return None;
    }
    let min_c = if rect.min_col > del_end {
        rect.min_col - count
    } else if rect.min_col >= at_col {
        at_col
    } else {
        rect.min_col
    };
    let max_c = if rect.max_col > del_end {
        rect.max_col - count
    } else if rect.max_col >= at_col {
        at_col.saturating_sub(1)
    } else {
        rect.max_col
    };
    if min_c == 0 || max_c == 0 || min_c > max_c {
        None
    } else {
        Some(CellRect {
            min_row: rect.min_row,
            min_col: min_c,
            max_row: rect.max_row,
            max_col: max_c,
        })
    }
}

fn shift_sheet_for_insert(sid: SheetId, at_index: usize) -> SheetId {
    if (sid.0 as usize) >= at_index {
        SheetId(sid.0.saturating_add(1))
    } else {
        sid
    }
}

fn shift_sheet_for_delete(sid: SheetId, deleted: SheetId) -> Option<SheetId> {
    if sid == deleted {
        None
    } else if sid.0 > deleted.0 {
        Some(SheetId(sid.0 - 1))
    } else {
        Some(sid)
    }
}

fn displace_ot_formula_same_sheet(
    formula: &str,
    sid: SheetId,
    action: &xlsx6_formula::StructuralAction,
) -> String {
    let f_eq = if formula.starts_with('=') {
        formula.to_owned()
    } else {
        format!("={}", formula)
    };
    if let Ok(ast) = xlsx6_formula::parse_formula(&f_eq) {
        let rw = xlsx6_formula::displace_expr(&ast, sid, action, &|_| None);
        let s = xlsx6_formula::stringify_formula_a1(&rw);
        if formula.starts_with('=') {
            s
        } else {
            s.strip_prefix('=').unwrap_or(&s).to_owned()
        }
    } else {
        formula.to_owned()
    }
}

pub fn transform_op_against(
    incoming: &CollabOp,
    applied: &CollabOp,
    incoming_wins_ties: bool,
) -> CollabOp {
    if matches!(incoming, CollabOp::NoOp) || matches!(applied, CollabOp::NoOp) {
        return incoming.clone();
    }
    if let CollabOp::Batch(list) = applied {
        let mut cur = incoming.clone();
        for step in list {
            cur = transform_op_against(&cur, step, incoming_wins_ties);
        }
        return cur;
    }
    if let CollabOp::Batch(list) = incoming {
        let mapped: Vec<CollabOp> = list
            .iter()
            .map(|item| transform_op_against(item, applied, incoming_wins_ties))
            .filter(|op| !matches!(op, CollabOp::NoOp))
            .collect();
        return if mapped.is_empty() {
            CollabOp::NoOp
        } else {
            CollabOp::Batch(mapped)
        };
    }

    match applied {
        CollabOp::InsertSheet {
            at_index,
            name: applied_name,
        } => match incoming {
            CollabOp::InsertSheet {
                at_index: inc_idx,
                name: inc_name,
            } => {
                let adj_idx =
                    if *inc_idx > *at_index || (*inc_idx == *at_index && !incoming_wins_ties) {
                        inc_idx + 1
                    } else {
                        *inc_idx
                    };
                let adj_name = if inc_name.eq_ignore_ascii_case(applied_name) && !incoming_wins_ties
                {
                    format!("{}_2", inc_name)
                } else {
                    inc_name.clone()
                };
                CollabOp::InsertSheet {
                    at_index: adj_idx,
                    name: adj_name,
                }
            }
            other => remap_op_sheet(other, |s| Some(shift_sheet_for_insert(s, *at_index))),
        },

        CollabOp::DeleteSheet { sheet: del_sid } => match incoming {
            CollabOp::InsertSheet { at_index, name } => {
                let adj = if *at_index > (del_sid.0 as usize) {
                    at_index - 1
                } else {
                    *at_index
                };
                CollabOp::InsertSheet {
                    at_index: adj,
                    name: name.clone(),
                }
            }
            other => remap_op_sheet(other, |s| shift_sheet_for_delete(s, *del_sid)),
        },

        CollabOp::RenameSheet {
            sheet: app_sid,
            new_name: _,
        } => match incoming {
            CollabOp::RenameSheet { sheet: inc_sid, .. }
                if inc_sid == app_sid && !incoming_wins_ties =>
            {
                CollabOp::NoOp
            }
            other => other.clone(),
        },

        CollabOp::InsertRows {
            sheet: app_sid,
            at_row: app_at,
            count: app_cnt,
        } => {
            transform_against_insert_rows(incoming, *app_sid, *app_at, *app_cnt, incoming_wins_ties)
        }

        CollabOp::DeleteRows {
            sheet: app_sid,
            at_row: app_at,
            count: app_cnt,
        } => transform_against_delete_rows(incoming, *app_sid, *app_at, *app_cnt),

        CollabOp::InsertCols {
            sheet: app_sid,
            at_col: app_at,
            count: app_cnt,
        } => {
            transform_against_insert_cols(incoming, *app_sid, *app_at, *app_cnt, incoming_wins_ties)
        }

        CollabOp::DeleteCols {
            sheet: app_sid,
            at_col: app_at,
            count: app_cnt,
        } => transform_against_delete_cols(incoming, *app_sid, *app_at, *app_cnt),

        CollabOp::SetCellValue {
            sheet: app_sid,
            addr: app_addr,
            ..
        }
        | CollabOp::SetCellFormula {
            sheet: app_sid,
            addr: app_addr,
            ..
        } => match incoming {
            CollabOp::SetCellValue {
                sheet: inc_sid,
                addr: inc_addr,
                ..
            }
            | CollabOp::SetCellFormula {
                sheet: inc_sid,
                addr: inc_addr,
                ..
            } if inc_sid == app_sid && inc_addr == app_addr => {
                if incoming_wins_ties {
                    incoming.clone()
                } else {
                    CollabOp::NoOp
                }
            }
            CollabOp::ClearRange {
                sheet: inc_sid,
                rect: inc_rect,
            } if inc_sid == app_sid && inc_rect.contains(*app_addr) => {
                if incoming_wins_ties {
                    incoming.clone()
                } else {
                    CollabOp::Batch(vec![incoming.clone(), applied.clone()])
                }
            }
            _ => incoming.clone(),
        },

        CollabOp::ClearRange {
            sheet: app_sid,
            rect: app_rect,
        } => match incoming {
            CollabOp::SetCellValue {
                sheet: inc_sid,
                addr: inc_addr,
                ..
            }
            | CollabOp::SetCellFormula {
                sheet: inc_sid,
                addr: inc_addr,
                ..
            } if inc_sid == app_sid && app_rect.contains(*inc_addr) => {
                if incoming_wins_ties {
                    incoming.clone()
                } else {
                    CollabOp::NoOp
                }
            }
            _ => incoming.clone(),
        },

        CollabOp::AddMerge {
            sheet: app_sid,
            rect: app_rect,
        } => match incoming {
            CollabOp::AddMerge {
                sheet: inc_sid,
                rect: inc_rect,
            } if inc_sid == app_sid && inc_rect.intersects(*app_rect) => {
                if incoming_wins_ties {
                    CollabOp::Batch(vec![
                        CollabOp::RemoveMerge {
                            sheet: *app_sid,
                            rect: *app_rect,
                        },
                        CollabOp::AddMerge {
                            sheet: *inc_sid,
                            rect: *inc_rect,
                        },
                    ])
                } else {
                    CollabOp::NoOp
                }
            }
            _ => incoming.clone(),
        },

        CollabOp::SetCellNoteText {
            sheet: app_sid,
            addr: app_addr,
            ..
        } => match incoming {
            CollabOp::SetCellNoteText {
                sheet: inc_sid,
                addr: inc_addr,
                ..
            } if inc_sid == app_sid && inc_addr == app_addr && !incoming_wins_ties => {
                CollabOp::NoOp
            }
            _ => incoming.clone(),
        },

        CollabOp::SetRowHeight {
            sheet: app_sid,
            row: app_r,
            ..
        } => match incoming {
            CollabOp::SetRowHeight {
                sheet: inc_sid,
                row: inc_r,
                ..
            } if inc_sid == app_sid && inc_r == app_r && !incoming_wins_ties => CollabOp::NoOp,
            _ => incoming.clone(),
        },

        CollabOp::SetColWidth {
            sheet: app_sid,
            col: app_c,
            ..
        } => match incoming {
            CollabOp::SetColWidth {
                sheet: inc_sid,
                col: inc_c,
                ..
            } if inc_sid == app_sid && inc_c == app_c && !incoming_wins_ties => CollabOp::NoOp,
            _ => incoming.clone(),
        },

        CollabOp::UpsertDefinedName {
            name: app_nm,
            local_sheet: app_ls,
            ..
        } => match incoming {
            CollabOp::UpsertDefinedName {
                name: inc_nm,
                local_sheet: inc_ls,
                ..
            } if inc_nm.eq_ignore_ascii_case(app_nm) && inc_ls == app_ls && !incoming_wins_ties => {
                CollabOp::NoOp
            }
            _ => incoming.clone(),
        },

        _ => incoming.clone(),
    }
}

pub fn transform_op_pair(a: &CollabOp, b: &CollabOp) -> (CollabOp, CollabOp) {
    let a_prime = transform_op_against(a, b, true);
    let b_prime = transform_op_against(b, a, false);
    (a_prime, b_prime)
}

fn remap_op_sheet<F>(op: &CollabOp, map_s: F) -> CollabOp
where
    F: Fn(SheetId) -> Option<SheetId>,
{
    match op {
        CollabOp::NoOp => CollabOp::NoOp,
        CollabOp::SetCellValue { sheet, addr, value } => match map_s(*sheet) {
            Some(ns) => CollabOp::SetCellValue {
                sheet: ns,
                addr: *addr,
                value: value.clone(),
            },
            None => CollabOp::NoOp,
        },
        CollabOp::SetCellFormula {
            sheet,
            addr,
            formula,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::SetCellFormula {
                sheet: ns,
                addr: *addr,
                formula: formula.clone(),
            },
            None => CollabOp::NoOp,
        },
        CollabOp::ClearRange { sheet, rect } => match map_s(*sheet) {
            Some(ns) => CollabOp::ClearRange {
                sheet: ns,
                rect: *rect,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::PatchRangeStyle { sheet, rect, patch } => match map_s(*sheet) {
            Some(ns) => CollabOp::PatchRangeStyle {
                sheet: ns,
                rect: *rect,
                patch: patch.clone(),
            },
            None => CollabOp::NoOp,
        },
        CollabOp::InsertRows {
            sheet,
            at_row,
            count,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::InsertRows {
                sheet: ns,
                at_row: *at_row,
                count: *count,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::DeleteRows {
            sheet,
            at_row,
            count,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::DeleteRows {
                sheet: ns,
                at_row: *at_row,
                count: *count,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::InsertCols {
            sheet,
            at_col,
            count,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::InsertCols {
                sheet: ns,
                at_col: *at_col,
                count: *count,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::DeleteCols {
            sheet,
            at_col,
            count,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::DeleteCols {
                sheet: ns,
                at_col: *at_col,
                count: *count,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::SetRowHeight {
            sheet,
            row,
            height_pt,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::SetRowHeight {
                sheet: ns,
                row: *row,
                height_pt: *height_pt,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::SetColWidth {
            sheet,
            col,
            width_chars,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::SetColWidth {
                sheet: ns,
                col: *col,
                width_chars: *width_chars,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::SetRowsHidden {
            sheet,
            min_row,
            max_row,
            hidden,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::SetRowsHidden {
                sheet: ns,
                min_row: *min_row,
                max_row: *max_row,
                hidden: *hidden,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::SetColsHidden {
            sheet,
            min_col,
            max_col,
            hidden,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::SetColsHidden {
                sheet: ns,
                min_col: *min_col,
                max_col: *max_col,
                hidden: *hidden,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::AddMerge { sheet, rect } => match map_s(*sheet) {
            Some(ns) => CollabOp::AddMerge {
                sheet: ns,
                rect: *rect,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::RemoveMerge { sheet, rect } => match map_s(*sheet) {
            Some(ns) => CollabOp::RemoveMerge {
                sheet: ns,
                rect: *rect,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::RenameSheet { sheet, new_name } => match map_s(*sheet) {
            Some(ns) => CollabOp::RenameSheet {
                sheet: ns,
                new_name: new_name.clone(),
            },
            None => CollabOp::NoOp,
        },
        CollabOp::DeleteSheet { sheet } => match map_s(*sheet) {
            Some(ns) => CollabOp::DeleteSheet { sheet: ns },
            None => CollabOp::NoOp,
        },
        CollabOp::UpsertDefinedName {
            name,
            local_sheet,
            formula,
        } => {
            let mapped_ls = match local_sheet {
                Some(s) => match map_s(*s) {
                    Some(ns) => Some(ns),
                    None => return CollabOp::NoOp,
                },
                None => None,
            };
            CollabOp::UpsertDefinedName {
                name: name.clone(),
                local_sheet: mapped_ls,
                formula: formula.clone(),
            }
        }
        CollabOp::DeleteDefinedName { name, local_sheet } => {
            let mapped_ls = match local_sheet {
                Some(s) => match map_s(*s) {
                    Some(ns) => Some(ns),
                    None => return CollabOp::NoOp,
                },
                None => None,
            };
            CollabOp::DeleteDefinedName {
                name: name.clone(),
                local_sheet: mapped_ls,
            }
        }
        CollabOp::SetCellNoteText {
            sheet,
            addr,
            author,
            text,
        } => match map_s(*sheet) {
            Some(ns) => CollabOp::SetCellNoteText {
                sheet: ns,
                addr: *addr,
                author: author.clone(),
                text: text.clone(),
            },
            None => CollabOp::NoOp,
        },
        other => other.clone(),
    }
}

fn transform_against_insert_rows(
    inc: &CollabOp,
    sid: SheetId,
    at_row: u32,
    count: u32,
    incoming_wins_ties: bool,
) -> CollabOp {
    match inc {
        CollabOp::SetCellValue { sheet, addr, value } if *sheet == sid => CollabOp::SetCellValue {
            sheet: *sheet,
            addr: CellAddr {
                row: transform_row_coord_against_insert(addr.row, at_row, count),
                col: addr.col,
            },
            value: value.clone(),
        },
        CollabOp::SetCellFormula {
            sheet,
            addr,
            formula,
        } if *sheet == sid => CollabOp::SetCellFormula {
            sheet: *sheet,
            addr: CellAddr {
                row: transform_row_coord_against_insert(addr.row, at_row, count),
                col: addr.col,
            },
            formula: displace_ot_formula_same_sheet(
                formula,
                sid,
                &xlsx6_formula::StructuralAction::InsertRows {
                    sheet: sid,
                    at_row,
                    count,
                },
            ),
        },
        CollabOp::SetCellNoteText {
            sheet,
            addr,
            author,
            text,
        } if *sheet == sid => CollabOp::SetCellNoteText {
            sheet: *sheet,
            addr: CellAddr {
                row: transform_row_coord_against_insert(addr.row, at_row, count),
                col: addr.col,
            },
            author: author.clone(),
            text: text.clone(),
        },
        CollabOp::ClearRange { sheet, rect } if *sheet == sid => CollabOp::ClearRange {
            sheet: *sheet,
            rect: transform_rect_rows_insert(*rect, at_row, count),
        },
        CollabOp::PatchRangeStyle { sheet, rect, patch } if *sheet == sid => {
            CollabOp::PatchRangeStyle {
                sheet: *sheet,
                rect: transform_rect_rows_insert(*rect, at_row, count),
                patch: patch.clone(),
            }
        }
        CollabOp::AddMerge { sheet, rect } if *sheet == sid => CollabOp::AddMerge {
            sheet: *sheet,
            rect: transform_rect_rows_insert(*rect, at_row, count),
        },
        CollabOp::RemoveMerge { sheet, rect } if *sheet == sid => CollabOp::RemoveMerge {
            sheet: *sheet,
            rect: transform_rect_rows_insert(*rect, at_row, count),
        },
        CollabOp::SetRowHeight {
            sheet,
            row,
            height_pt,
        } if *sheet == sid => CollabOp::SetRowHeight {
            sheet: *sheet,
            row: transform_row_coord_against_insert(*row, at_row, count),
            height_pt: *height_pt,
        },
        CollabOp::SetRowsHidden {
            sheet,
            min_row,
            max_row,
            hidden,
        } if *sheet == sid => {
            let dummy = CellRect {
                min_row: *min_row,
                min_col: 1,
                max_row: *max_row,
                max_col: 1,
            };
            let tr = transform_rect_rows_insert(dummy, at_row, count);
            CollabOp::SetRowsHidden {
                sheet: *sheet,
                min_row: tr.min_row,
                max_row: tr.max_row,
                hidden: *hidden,
            }
        }
        CollabOp::InsertRows {
            sheet,
            at_row: inc_at,
            count: inc_cnt,
        } if *sheet == sid => {
            let new_at = if *inc_at > at_row || (*inc_at == at_row && !incoming_wins_ties) {
                inc_at.saturating_add(count)
            } else {
                *inc_at
            };
            CollabOp::InsertRows {
                sheet: *sheet,
                at_row: new_at,
                count: *inc_cnt,
            }
        }
        CollabOp::DeleteRows {
            sheet,
            at_row: del_at,
            count: del_cnt,
        } if *sheet == sid => {
            let del_end = del_at.saturating_add(*del_cnt - 1);
            if at_row <= *del_at {
                CollabOp::DeleteRows {
                    sheet: *sheet,
                    at_row: del_at.saturating_add(count),
                    count: *del_cnt,
                }
            } else if at_row > del_end {
                inc.clone()
            } else {
                let before_cnt = at_row - *del_at;
                let after_cnt = *del_cnt - before_cnt;
                CollabOp::Batch(vec![
                    CollabOp::DeleteRows {
                        sheet: *sheet,
                        at_row: *del_at,
                        count: before_cnt,
                    },
                    CollabOp::DeleteRows {
                        sheet: *sheet,
                        at_row: (*del_at).saturating_add(count),
                        count: after_cnt,
                    },
                ])
            }
        }
        _ => inc.clone(),
    }
}

fn transform_against_delete_rows(
    inc: &CollabOp,
    sid: SheetId,
    at_row: u32,
    count: u32,
) -> CollabOp {
    let del_end = at_row.saturating_add(count.saturating_sub(1));
    match inc {
        CollabOp::SetCellValue { sheet, addr, value } if *sheet == sid => {
            match transform_row_coord_against_delete(addr.row, at_row, count) {
                Some(nr) => CollabOp::SetCellValue {
                    sheet: *sheet,
                    addr: CellAddr {
                        row: nr,
                        col: addr.col,
                    },
                    value: value.clone(),
                },
                None => CollabOp::NoOp,
            }
        }
        CollabOp::SetCellFormula {
            sheet,
            addr,
            formula,
        } if *sheet == sid => match transform_row_coord_against_delete(addr.row, at_row, count) {
            Some(nr) => CollabOp::SetCellFormula {
                sheet: *sheet,
                addr: CellAddr {
                    row: nr,
                    col: addr.col,
                },
                formula: displace_ot_formula_same_sheet(
                    formula,
                    sid,
                    &xlsx6_formula::StructuralAction::DeleteRows {
                        sheet: sid,
                        at_row,
                        count,
                    },
                ),
            },
            None => CollabOp::NoOp,
        },
        CollabOp::SetCellNoteText {
            sheet,
            addr,
            author,
            text,
        } if *sheet == sid => match transform_row_coord_against_delete(addr.row, at_row, count) {
            Some(nr) => CollabOp::SetCellNoteText {
                sheet: *sheet,
                addr: CellAddr {
                    row: nr,
                    col: addr.col,
                },
                author: author.clone(),
                text: text.clone(),
            },
            None => CollabOp::NoOp,
        },
        CollabOp::ClearRange { sheet, rect } if *sheet == sid => {
            match transform_rect_rows_delete(*rect, at_row, count) {
                Some(nr) => CollabOp::ClearRange {
                    sheet: *sheet,
                    rect: nr,
                },
                None => CollabOp::NoOp,
            }
        }
        CollabOp::PatchRangeStyle { sheet, rect, patch } if *sheet == sid => {
            match transform_rect_rows_delete(*rect, at_row, count) {
                Some(nr) => CollabOp::PatchRangeStyle {
                    sheet: *sheet,
                    rect: nr,
                    patch: patch.clone(),
                },
                None => CollabOp::NoOp,
            }
        }
        CollabOp::AddMerge { sheet, rect } if *sheet == sid => {
            match transform_rect_rows_delete(*rect, at_row, count) {
                Some(nr) if nr.cell_area() > 1 => CollabOp::AddMerge {
                    sheet: *sheet,
                    rect: nr,
                },
                _ => CollabOp::NoOp,
            }
        }
        CollabOp::RemoveMerge { sheet, rect } if *sheet == sid => {
            match transform_rect_rows_delete(*rect, at_row, count) {
                Some(nr) => CollabOp::RemoveMerge {
                    sheet: *sheet,
                    rect: nr,
                },
                None => CollabOp::NoOp,
            }
        }
        CollabOp::SetRowHeight {
            sheet,
            row,
            height_pt,
        } if *sheet == sid => match transform_row_coord_against_delete(*row, at_row, count) {
            Some(nr) => CollabOp::SetRowHeight {
                sheet: *sheet,
                row: nr,
                height_pt: *height_pt,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::InsertRows {
            sheet,
            at_row: inc_at,
            count: inc_cnt,
        } if *sheet == sid => {
            let new_at = if *inc_at <= at_row {
                *inc_at
            } else if *inc_at > del_end {
                *inc_at - count
            } else {
                at_row
            };
            CollabOp::InsertRows {
                sheet: *sheet,
                at_row: new_at,
                count: *inc_cnt,
            }
        }
        CollabOp::DeleteRows {
            sheet,
            at_row: inc_at,
            count: inc_cnt,
        } if *sheet == sid => {
            let inc_end = inc_at.saturating_add(*inc_cnt - 1);
            if inc_end < at_row {
                inc.clone()
            } else if *inc_at > del_end {
                CollabOp::DeleteRows {
                    sheet: *sheet,
                    at_row: *inc_at - count,
                    count: *inc_cnt,
                }
            } else {
                let overlap_start = (*inc_at).max(at_row);
                let overlap_end = inc_end.min(del_end);
                let overlap = overlap_end - overlap_start + 1;
                let rem = inc_cnt.saturating_sub(overlap);
                if rem == 0 {
                    CollabOp::NoOp
                } else {
                    let new_start = (*inc_at).min(at_row);
                    CollabOp::DeleteRows {
                        sheet: *sheet,
                        at_row: new_start,
                        count: rem,
                    }
                }
            }
        }
        _ => inc.clone(),
    }
}

fn transform_against_insert_cols(
    inc: &CollabOp,
    sid: SheetId,
    at_col: u16,
    count: u16,
    incoming_wins_ties: bool,
) -> CollabOp {
    match inc {
        CollabOp::SetCellValue { sheet, addr, value } if *sheet == sid => CollabOp::SetCellValue {
            sheet: *sheet,
            addr: CellAddr {
                row: addr.row,
                col: transform_col_coord_against_insert(addr.col, at_col, count),
            },
            value: value.clone(),
        },
        CollabOp::SetCellFormula {
            sheet,
            addr,
            formula,
        } if *sheet == sid => CollabOp::SetCellFormula {
            sheet: *sheet,
            addr: CellAddr {
                row: addr.row,
                col: transform_col_coord_against_insert(addr.col, at_col, count),
            },
            formula: displace_ot_formula_same_sheet(
                formula,
                sid,
                &xlsx6_formula::StructuralAction::InsertCols {
                    sheet: sid,
                    at_col,
                    count,
                },
            ),
        },
        CollabOp::ClearRange { sheet, rect } if *sheet == sid => CollabOp::ClearRange {
            sheet: *sheet,
            rect: transform_rect_cols_insert(*rect, at_col, count),
        },
        CollabOp::PatchRangeStyle { sheet, rect, patch } if *sheet == sid => {
            CollabOp::PatchRangeStyle {
                sheet: *sheet,
                rect: transform_rect_cols_insert(*rect, at_col, count),
                patch: patch.clone(),
            }
        }
        CollabOp::AddMerge { sheet, rect } if *sheet == sid => CollabOp::AddMerge {
            sheet: *sheet,
            rect: transform_rect_cols_insert(*rect, at_col, count),
        },
        CollabOp::RemoveMerge { sheet, rect } if *sheet == sid => CollabOp::RemoveMerge {
            sheet: *sheet,
            rect: transform_rect_cols_insert(*rect, at_col, count),
        },
        CollabOp::SetColWidth {
            sheet,
            col,
            width_chars,
        } if *sheet == sid => CollabOp::SetColWidth {
            sheet: *sheet,
            col: transform_col_coord_against_insert(*col, at_col, count),
            width_chars: *width_chars,
        },
        CollabOp::InsertCols {
            sheet,
            at_col: inc_at,
            count: inc_cnt,
        } if *sheet == sid => {
            let new_at = if *inc_at > at_col || (*inc_at == at_col && !incoming_wins_ties) {
                inc_at.saturating_add(count)
            } else {
                *inc_at
            };
            CollabOp::InsertCols {
                sheet: *sheet,
                at_col: new_at,
                count: *inc_cnt,
            }
        }
        CollabOp::DeleteCols {
            sheet,
            at_col: del_at,
            count: del_cnt,
        } if *sheet == sid => {
            let del_end = del_at.saturating_add(*del_cnt - 1);
            if at_col <= *del_at {
                CollabOp::DeleteCols {
                    sheet: *sheet,
                    at_col: del_at.saturating_add(count),
                    count: *del_cnt,
                }
            } else if at_col > del_end {
                inc.clone()
            } else {
                let before_cnt = at_col - *del_at;
                let after_cnt = *del_cnt - before_cnt;
                CollabOp::Batch(vec![
                    CollabOp::DeleteCols {
                        sheet: *sheet,
                        at_col: *del_at,
                        count: before_cnt,
                    },
                    CollabOp::DeleteCols {
                        sheet: *sheet,
                        at_col: (*del_at).saturating_add(count),
                        count: after_cnt,
                    },
                ])
            }
        }
        _ => inc.clone(),
    }
}

fn transform_against_delete_cols(
    inc: &CollabOp,
    sid: SheetId,
    at_col: u16,
    count: u16,
) -> CollabOp {
    let del_end = at_col.saturating_add(count.saturating_sub(1));
    match inc {
        CollabOp::SetCellValue { sheet, addr, value } if *sheet == sid => {
            match transform_col_coord_against_delete(addr.col, at_col, count) {
                Some(nc) => CollabOp::SetCellValue {
                    sheet: *sheet,
                    addr: CellAddr {
                        row: addr.row,
                        col: nc,
                    },
                    value: value.clone(),
                },
                None => CollabOp::NoOp,
            }
        }
        CollabOp::SetCellFormula {
            sheet,
            addr,
            formula,
        } if *sheet == sid => match transform_col_coord_against_delete(addr.col, at_col, count) {
            Some(nc) => CollabOp::SetCellFormula {
                sheet: *sheet,
                addr: CellAddr {
                    row: addr.row,
                    col: nc,
                },
                formula: displace_ot_formula_same_sheet(
                    formula,
                    sid,
                    &xlsx6_formula::StructuralAction::DeleteCols {
                        sheet: sid,
                        at_col,
                        count,
                    },
                ),
            },
            None => CollabOp::NoOp,
        },
        CollabOp::ClearRange { sheet, rect } if *sheet == sid => {
            match transform_rect_cols_delete(*rect, at_col, count) {
                Some(nr) => CollabOp::ClearRange {
                    sheet: *sheet,
                    rect: nr,
                },
                None => CollabOp::NoOp,
            }
        }
        CollabOp::PatchRangeStyle { sheet, rect, patch } if *sheet == sid => {
            match transform_rect_cols_delete(*rect, at_col, count) {
                Some(nr) => CollabOp::PatchRangeStyle {
                    sheet: *sheet,
                    rect: nr,
                    patch: patch.clone(),
                },
                None => CollabOp::NoOp,
            }
        }
        CollabOp::AddMerge { sheet, rect } if *sheet == sid => {
            match transform_rect_cols_delete(*rect, at_col, count) {
                Some(nr) if nr.cell_area() > 1 => CollabOp::AddMerge {
                    sheet: *sheet,
                    rect: nr,
                },
                _ => CollabOp::NoOp,
            }
        }
        CollabOp::SetColWidth {
            sheet,
            col,
            width_chars,
        } if *sheet == sid => match transform_col_coord_against_delete(*col, at_col, count) {
            Some(nc) => CollabOp::SetColWidth {
                sheet: *sheet,
                col: nc,
                width_chars: *width_chars,
            },
            None => CollabOp::NoOp,
        },
        CollabOp::InsertCols {
            sheet,
            at_col: inc_at,
            count: inc_cnt,
        } if *sheet == sid => {
            let new_at = if *inc_at <= at_col {
                *inc_at
            } else if *inc_at > del_end {
                *inc_at - count
            } else {
                at_col
            };
            CollabOp::InsertCols {
                sheet: *sheet,
                at_col: new_at,
                count: *inc_cnt,
            }
        }
        CollabOp::DeleteCols {
            sheet,
            at_col: inc_at,
            count: inc_cnt,
        } if *sheet == sid => {
            let inc_end = inc_at.saturating_add(*inc_cnt - 1);
            if inc_end < at_col {
                inc.clone()
            } else if *inc_at > del_end {
                CollabOp::DeleteCols {
                    sheet: *sheet,
                    at_col: *inc_at - count,
                    count: *inc_cnt,
                }
            } else {
                let overlap_start = (*inc_at).max(at_col);
                let overlap_end = inc_end.min(del_end);
                let overlap = overlap_end - overlap_start + 1;
                let rem = inc_cnt.saturating_sub(overlap);
                if rem == 0 {
                    CollabOp::NoOp
                } else {
                    CollabOp::DeleteCols {
                        sheet: *sheet,
                        at_col: (*inc_at).min(at_col),
                        count: rem,
                    }
                }
            }
        }
        _ => inc.clone(),
    }
}

pub struct CollabReplicaSession {
    pub replica_id: ReplicaId,
    pub local_seq: u64,
    pub acknowledged_server_rev: u64,
    pub clock: VectorClock,
    pub unacked_buffer: Vec<CollabEnvelope>,
    pub engine: WorkbookEngine,
}

impl CollabReplicaSession {
    pub fn new(replica_id: ReplicaId, engine: WorkbookEngine) -> Self {
        Self {
            replica_id,
            local_seq: 0,
            acknowledged_server_rev: 0,
            clock: VectorClock::new(),
            unacked_buffer: Vec::new(),
            engine,
        }
    }

    pub fn submit_local_op(&mut self, op: CollabOp) -> Result<CollabEnvelope, EngineError> {
        self.engine.apply_collab_op(&op)?;
        self.local_seq = self.clock.tick(self.replica_id);
        let env = CollabEnvelope {
            author_replica: self.replica_id,
            author_seq: self.local_seq,
            base_server_rev: self.acknowledged_server_rev,
            clock: self.clock.clone(),
            op,
        };
        self.unacked_buffer.push(env.clone());
        Ok(env)
    }

    pub fn receive_server_broadcast(
        &mut self,
        server_rev: u64,
        remote: &CollabEnvelope,
    ) -> Result<(), EngineError> {
        self.clock.merge(&remote.clock);
        self.acknowledged_server_rev = server_rev;

        if remote.author_replica == self.replica_id {
            self.unacked_buffer
                .retain(|pending| pending.author_seq > remote.author_seq);
            return Ok(());
        }

        let mut incoming_op = remote.op.clone();
        let mut next_buffer = Vec::with_capacity(self.unacked_buffer.len());

        for mut pending in self.unacked_buffer.drain(..) {
            let remote_wins = remote.author_replica < self.replica_id;
            let transformed_incoming = transform_op_against(&incoming_op, &pending.op, remote_wins);
            let transformed_pending = transform_op_against(&pending.op, &incoming_op, !remote_wins);
            incoming_op = transformed_incoming;
            pending.op = transformed_pending;
            pending.base_server_rev = server_rev;
            next_buffer.push(pending);
        }

        self.unacked_buffer = next_buffer;
        self.engine.apply_collab_op(&incoming_op)
    }

    pub fn state_digest(&self) -> u64 {
        self.engine.workbook_canonical_digest_fnv1a()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CellDiffHunk {
    pub sheet_name: String,
    pub addr: CellAddr,
    pub before_formula: Option<String>,
    pub before_value: CellValue,
    pub after_formula: Option<String>,
    pub after_value: CellValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkbookPatch {
    pub added_sheets: Vec<(usize, String)>,
    pub deleted_sheets: Vec<String>,
    pub cell_hunks: Vec<CellDiffHunk>,
    pub added_merges: Vec<(String, CellRect)>,
    pub removed_merges: Vec<(String, CellRect)>,
}

impl WorkbookPatch {
    pub fn is_empty(&self) -> bool {
        self.added_sheets.is_empty()
            && self.deleted_sheets.is_empty()
            && self.cell_hunks.is_empty()
            && self.added_merges.is_empty()
            && self.removed_merges.is_empty()
    }

    pub fn invert(&self) -> WorkbookPatch {
        let inv_hunks = self
            .cell_hunks
            .iter()
            .map(|h| CellDiffHunk {
                sheet_name: h.sheet_name.clone(),
                addr: h.addr,
                before_formula: h.after_formula.clone(),
                before_value: h.after_value.clone(),
                after_formula: h.before_formula.clone(),
                after_value: h.before_value.clone(),
            })
            .collect();
        let inv_added: Vec<(usize, String)> = self
            .deleted_sheets
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.clone()))
            .collect();
        let inv_deleted: Vec<String> = self.added_sheets.iter().map(|(_, s)| s.clone()).collect();
        WorkbookPatch {
            added_sheets: inv_added,
            deleted_sheets: inv_deleted,
            cell_hunks: inv_hunks,
            added_merges: self.removed_merges.clone(),
            removed_merges: self.added_merges.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictResolutionPolicy {
    PreferOurs,
    PreferTheirs,
    KeepConflictMarkers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflictRecord {
    pub sheet_name: String,
    pub addr: CellAddr,
    pub base_repr: String,
    pub ours_repr: String,
    pub theirs_repr: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreeWayMergeReport {
    pub applied_ours_hunks: usize,
    pub applied_theirs_hunks: usize,
    pub conflicts: Vec<MergeConflictRecord>,
}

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
