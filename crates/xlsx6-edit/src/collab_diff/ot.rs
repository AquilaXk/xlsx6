use xlsx6_grid::{CellAddr, CellRect, SheetId};

use super::CollabOp;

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

/// Transforms `incoming` against an already-applied concurrent `CollabOp` to preserve OT convergence.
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

/// Computes the symmetric OT inclusion-transformed pair `(a', b')` for concurrent operations `a` and `b`.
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
