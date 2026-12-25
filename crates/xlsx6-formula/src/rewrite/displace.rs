use crate::ast::{Expr, SheetQual};
use xlsx6_grid::{
    AnchorAddr, CalcError, CellAddr, CellRect, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructuralAction {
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
    MoveRows {
        sheet: SheetId,
        src_row: u32,
        count: u32,
        dst_row: u32,
    },
    MoveCols {
        sheet: SheetId,
        src_col: u16,
        count: u16,
        dst_col: u16,
    },
}

impl StructuralAction {
    pub fn target_sheet(&self) -> SheetId {
        match *self {
            StructuralAction::InsertRows { sheet, .. }
            | StructuralAction::DeleteRows { sheet, .. }
            | StructuralAction::InsertCols { sheet, .. }
            | StructuralAction::DeleteCols { sheet, .. }
            | StructuralAction::MoveRows { sheet, .. }
            | StructuralAction::MoveCols { sheet, .. } => sheet,
        }
    }
}

pub fn displace_single_row_index(row: u32, action: &StructuralAction) -> Option<u32> {
    match *action {
        StructuralAction::InsertRows { at_row, count, .. } => {
            if count == 0 || row < at_row {
                Some(row)
            } else {
                let shifted = (row as u64) + (count as u64);
                if shifted > EXCEL_MAX_ROWS as u64 {
                    None
                } else {
                    Some(shifted as u32)
                }
            }
        }
        StructuralAction::DeleteRows { at_row, count, .. } => {
            if count == 0 || row < at_row {
                return Some(row);
            }
            let end_del = at_row.saturating_add(count).saturating_sub(1);
            if row <= end_del {
                None
            } else {
                Some(row - count)
            }
        }
        StructuralAction::MoveRows {
            src_row,
            count,
            dst_row,
            ..
        } => {
            if count == 0 || src_row == dst_row {
                return Some(row);
            }
            let src_end = src_row.saturating_add(count).saturating_sub(1);
            if row >= src_row && row <= src_end {
                let offset = row - src_row;
                let moved = (dst_row as u64) + (offset as u64);
                if moved > EXCEL_MAX_ROWS as u64 || moved == 0 {
                    None
                } else {
                    Some(moved as u32)
                }
            } else if dst_row < src_row {
                if row >= dst_row && row < src_row {
                    let shifted = (row as u64) + (count as u64);
                    if shifted > EXCEL_MAX_ROWS as u64 {
                        None
                    } else {
                        Some(shifted as u32)
                    }
                } else {
                    Some(row)
                }
            } else {
                let dst_end = dst_row.saturating_add(count).saturating_sub(1);
                if row > src_end && row <= dst_end {
                    Some(row - count)
                } else {
                    Some(row)
                }
            }
        }
        _ => Some(row),
    }
}

pub fn displace_single_col_index(col: u16, action: &StructuralAction) -> Option<u16> {
    match *action {
        StructuralAction::InsertCols { at_col, count, .. } => {
            if count == 0 || col < at_col {
                Some(col)
            } else {
                let shifted = (col as u32) + (count as u32);
                if shifted > EXCEL_MAX_COLS as u32 {
                    None
                } else {
                    Some(shifted as u16)
                }
            }
        }
        StructuralAction::DeleteCols { at_col, count, .. } => {
            if count == 0 || col < at_col {
                return Some(col);
            }
            let end_del = at_col.saturating_add(count).saturating_sub(1);
            if col <= end_del {
                None
            } else {
                Some(col - count)
            }
        }
        StructuralAction::MoveCols {
            src_col,
            count,
            dst_col,
            ..
        } => {
            if count == 0 || src_col == dst_col {
                return Some(col);
            }
            let src_end = src_col.saturating_add(count).saturating_sub(1);
            if col >= src_col && col <= src_end {
                let offset = col - src_col;
                let moved = (dst_col as u32) + (offset as u32);
                if moved > EXCEL_MAX_COLS as u32 || moved == 0 {
                    None
                } else {
                    Some(moved as u16)
                }
            } else if dst_col < src_col {
                if col >= dst_col && col < src_col {
                    let shifted = (col as u32) + (count as u32);
                    if shifted > EXCEL_MAX_COLS as u32 {
                        None
                    } else {
                        Some(shifted as u16)
                    }
                } else {
                    Some(col)
                }
            } else {
                let dst_end = dst_col.saturating_add(count).saturating_sub(1);
                if col > src_end && col <= dst_end {
                    Some(col - count)
                } else {
                    Some(col)
                }
            }
        }
        _ => Some(col),
    }
}

pub fn displace_row_interval(r1: u32, r2: u32, action: &StructuralAction) -> Option<(u32, u32)> {
    let min_r = r1.min(r2);
    let max_r = r1.max(r2);
    let inverted = r1 > r2;

    let (nr1, nr2) = match *action {
        StructuralAction::InsertRows { at_row, count, .. } => {
            if count == 0 || max_r < at_row {
                (min_r, max_r)
            } else if at_row <= min_r {
                let s1 = (min_r as u64) + (count as u64);
                let s2 = (max_r as u64) + (count as u64);
                if s1 > EXCEL_MAX_ROWS as u64 || s2 > EXCEL_MAX_ROWS as u64 {
                    return None;
                }
                (s1 as u32, s2 as u32)
            } else {
                let s2 = (max_r as u64) + (count as u64);
                if s2 > EXCEL_MAX_ROWS as u64 {
                    return None;
                }
                (min_r, s2 as u32)
            }
        }
        StructuralAction::DeleteRows { at_row, count, .. } => {
            if count == 0 || max_r < at_row {
                (min_r, max_r)
            } else {
                let end_del = at_row.saturating_add(count).saturating_sub(1);
                if min_r > end_del {
                    (min_r - count, max_r - count)
                } else if min_r >= at_row && max_r <= end_del {
                    return None;
                } else if min_r >= at_row && max_r > end_del {
                    (at_row, max_r - count)
                } else if min_r < at_row && max_r <= end_del {
                    (min_r, at_row - 1)
                } else {
                    (min_r, max_r - count)
                }
            }
        }
        StructuralAction::MoveRows { src_row, count, .. } => {
            let src_end = src_row.saturating_add(count).saturating_sub(1);
            if min_r >= src_row && max_r <= src_end {
                let a = displace_single_row_index(min_r, action)?;
                let b = displace_single_row_index(max_r, action)?;
                (a, b)
            } else {
                (min_r, max_r)
            }
        }
        _ => (min_r, max_r),
    };

    if inverted {
        Some((nr2, nr1))
    } else {
        Some((nr1, nr2))
    }
}

pub fn displace_col_interval(c1: u16, c2: u16, action: &StructuralAction) -> Option<(u16, u16)> {
    let min_c = c1.min(c2);
    let max_c = c1.max(c2);
    let inverted = c1 > c2;

    let (nc1, nc2) = match *action {
        StructuralAction::InsertCols { at_col, count, .. } => {
            if count == 0 || max_c < at_col {
                (min_c, max_c)
            } else if at_col <= min_c {
                let s1 = (min_c as u32) + (count as u32);
                let s2 = (max_c as u32) + (count as u32);
                if s1 > EXCEL_MAX_COLS as u32 || s2 > EXCEL_MAX_COLS as u32 {
                    return None;
                }
                (s1 as u16, s2 as u16)
            } else {
                let s2 = (max_c as u32) + (count as u32);
                if s2 > EXCEL_MAX_COLS as u32 {
                    return None;
                }
                (min_c, s2 as u16)
            }
        }
        StructuralAction::DeleteCols { at_col, count, .. } => {
            if count == 0 || max_c < at_col {
                (min_c, max_c)
            } else {
                let end_del = at_col.saturating_add(count).saturating_sub(1);
                if min_c > end_del {
                    (min_c - count, max_c - count)
                } else if min_c >= at_col && max_c <= end_del {
                    return None;
                } else if min_c >= at_col && max_c > end_del {
                    (at_col, max_c - count)
                } else if min_c < at_col && max_c <= end_del {
                    (min_c, at_col - 1)
                } else {
                    (min_c, max_c - count)
                }
            }
        }
        StructuralAction::MoveCols {
            src_col,
            count,
            dst_col,
            ..
        } => {
            let _ = dst_col;
            let src_end = src_col.saturating_add(count).saturating_sub(1);
            if min_c >= src_col && max_c <= src_end {
                let a = displace_single_col_index(min_c, action)?;
                let b = displace_single_col_index(max_c, action)?;
                (a, b)
            } else {
                (min_c, max_c)
            }
        }
        _ => (min_c, max_c),
    };

    if inverted {
        Some((nc2, nc1))
    } else {
        Some((nc1, nc2))
    }
}

pub fn displace_cell_addr(
    addr: CellAddr,
    addr_sheet: SheetId,
    action: &StructuralAction,
) -> Option<CellAddr> {
    if addr_sheet != action.target_sheet() {
        return Some(addr);
    }
    let nr = displace_single_row_index(addr.row, action)?;
    let nc = displace_single_col_index(addr.col, action)?;
    CellAddr::new(nr, nc).ok()
}

pub fn displace_cell_rect(
    rect: CellRect,
    rect_sheet: SheetId,
    action: &StructuralAction,
) -> Option<CellRect> {
    if rect_sheet != action.target_sheet() {
        return Some(rect);
    }
    let (r1, r2) = displace_row_interval(rect.min_row, rect.max_row, action)?;
    let (c1, c2) = displace_col_interval(rect.min_col, rect.max_col, action)?;
    Some(CellRect::from_addrs(
        CellAddr::new(r1, c1).ok()?,
        CellAddr::new(r2, c2).ok()?,
    ))
}

fn qual_targets_sheet(
    qual: &SheetQual,
    formula_sheet: SheetId,
    target_sheet: SheetId,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
) -> bool {
    match qual {
        SheetQual::Local => formula_sheet == target_sheet,
        SheetQual::Named(name) => resolve_sheet(name) == Some(target_sheet),
    }
}

pub fn displace_expr(
    expr: &Expr,
    formula_sheet: SheetId,
    action: &StructuralAction,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
) -> Expr {
    let target = action.target_sheet();
    match expr {
        Expr::Cell(qual, anchor) => {
            if !qual_targets_sheet(qual, formula_sheet, target, resolve_sheet) {
                return expr.clone();
            }
            match (
                displace_single_row_index(anchor.addr.row, action),
                displace_single_col_index(anchor.addr.col, action),
            ) {
                (Some(nr), Some(nc)) => Expr::Cell(
                    qual.clone(),
                    AnchorAddr {
                        addr: CellAddr { row: nr, col: nc },
                        lock_col: anchor.lock_col,
                        lock_row: anchor.lock_row,
                    },
                ),
                _ => Expr::ErrorLit(CalcError::Ref),
            }
        }
        Expr::SpillRef(qual, anchor) => {
            if !qual_targets_sheet(qual, formula_sheet, target, resolve_sheet) {
                return expr.clone();
            }
            match (
                displace_single_row_index(anchor.addr.row, action),
                displace_single_col_index(anchor.addr.col, action),
            ) {
                (Some(nr), Some(nc)) => Expr::SpillRef(
                    qual.clone(),
                    AnchorAddr {
                        addr: CellAddr { row: nr, col: nc },
                        lock_col: anchor.lock_col,
                        lock_row: anchor.lock_row,
                    },
                ),
                _ => Expr::ErrorLit(CalcError::Ref),
            }
        }
        Expr::Range(qual, a1, a2) => {
            if !qual_targets_sheet(qual, formula_sheet, target, resolve_sheet) {
                return expr.clone();
            }
            match (
                displace_row_interval(a1.addr.row, a2.addr.row, action),
                displace_col_interval(a1.addr.col, a2.addr.col, action),
            ) {
                (Some((nr1, nr2)), Some((nc1, nc2))) => Expr::Range(
                    qual.clone(),
                    AnchorAddr {
                        addr: CellAddr { row: nr1, col: nc1 },
                        lock_col: a1.lock_col,
                        lock_row: a1.lock_row,
                    },
                    AnchorAddr {
                        addr: CellAddr { row: nr2, col: nc2 },
                        lock_col: a2.lock_col,
                        lock_row: a2.lock_row,
                    },
                ),
                _ => Expr::ErrorLit(CalcError::Ref),
            }
        }
        Expr::FullRowRange(qual, r1, r2) => {
            if !qual_targets_sheet(qual, formula_sheet, target, resolve_sheet) {
                return expr.clone();
            }
            match displace_row_interval(*r1, *r2, action) {
                Some((nr1, nr2)) => Expr::FullRowRange(qual.clone(), nr1, nr2),
                None => Expr::ErrorLit(CalcError::Ref),
            }
        }
        Expr::FullColRange(qual, c1, c2) => {
            if !qual_targets_sheet(qual, formula_sheet, target, resolve_sheet) {
                return expr.clone();
            }
            match displace_col_interval(*c1, *c2, action) {
                Some((nc1, nc2)) => Expr::FullColRange(qual.clone(), nc1, nc2),
                None => Expr::ErrorLit(CalcError::Ref),
            }
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| displace_expr(e, formula_sheet, action, resolve_sheet))
                        .collect()
                })
                .collect(),
        ),
        Expr::RefUnion(items) => Expr::RefUnion(
            items
                .iter()
                .map(|e| displace_expr(e, formula_sheet, action, resolve_sheet))
                .collect(),
        ),
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(displace_expr(a, formula_sheet, action, resolve_sheet)),
            Box::new(displace_expr(b, formula_sheet, action, resolve_sheet)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(displace_expr(a, formula_sheet, action, resolve_sheet)),
            Box::new(displace_expr(b, formula_sheet, action, resolve_sheet)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(displace_expr(
            a,
            formula_sheet,
            action,
            resolve_sheet,
        ))),
        Expr::ImplicitIntersect(a) => Expr::ImplicitIntersect(Box::new(displace_expr(
            a,
            formula_sheet,
            action,
            resolve_sheet,
        ))),
        Expr::UnaryNeg(a) => Expr::UnaryNeg(Box::new(displace_expr(
            a,
            formula_sheet,
            action,
            resolve_sheet,
        ))),
        Expr::UnaryPlus(a) => Expr::UnaryPlus(Box::new(displace_expr(
            a,
            formula_sheet,
            action,
            resolve_sheet,
        ))),
        Expr::Percent(a) => Expr::Percent(Box::new(displace_expr(
            a,
            formula_sheet,
            action,
            resolve_sheet,
        ))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(displace_expr(a, formula_sheet, action, resolve_sheet)),
            Box::new(displace_expr(b, formula_sheet, action, resolve_sheet)),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|e| displace_expr(e, formula_sheet, action, resolve_sheet))
                .collect(),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(displace_expr(head, formula_sheet, action, resolve_sheet)),
            args.iter()
                .map(|e| displace_expr(e, formula_sheet, action, resolve_sheet))
                .collect(),
        ),
        other => other.clone(),
    }
}
