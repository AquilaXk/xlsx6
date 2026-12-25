use crate::cf::types::{ConditionalFormattingBlock, Sqref};
use crate::coord::{CellRect, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridRectAction {
    InsertRows { at_row: u32, count: u32 },
    DeleteRows { at_row: u32, count: u32 },
    InsertCols { at_col: u16, count: u16 },
    DeleteCols { at_col: u16, count: u16 },
}

fn displace_interval_u32(
    start: u32,
    end: u32,
    at: u32,
    count: u32,
    is_insert: bool,
    max_bound: u32,
) -> Option<(u32, u32)> {
    if count == 0 {
        return Some((start, end));
    }
    let lo = start.min(end);
    let hi = start.max(end);
    if is_insert {
        let new_lo = if lo >= at {
            lo.saturating_add(count).min(max_bound)
        } else {
            lo
        };
        let new_hi = if hi >= at {
            hi.saturating_add(count).min(max_bound)
        } else {
            hi
        };
        Some((new_lo, new_hi))
    } else {
        let del_end = at.saturating_add(count - 1);
        if lo >= at && hi <= del_end {
            return None;
        }
        let new_lo = if lo > del_end {
            lo - count
        } else if lo >= at {
            at
        } else {
            lo
        };
        let new_hi = if hi > del_end {
            hi - count
        } else if hi >= at {
            at.saturating_sub(1)
        } else {
            hi
        };
        if new_lo == 0 || new_hi == 0 || new_lo > new_hi {
            None
        } else {
            Some((new_lo, new_hi))
        }
    }
}

pub fn displace_rect_grid(r: CellRect, action: GridRectAction) -> Option<CellRect> {
    match action {
        GridRectAction::InsertRows { at_row, count } => {
            let (r0, r1) =
                displace_interval_u32(r.min_row, r.max_row, at_row, count, true, EXCEL_MAX_ROWS)?;
            Some(CellRect {
                min_row: r0,
                min_col: r.min_col,
                max_row: r1,
                max_col: r.max_col,
            })
        }
        GridRectAction::DeleteRows { at_row, count } => {
            let (r0, r1) =
                displace_interval_u32(r.min_row, r.max_row, at_row, count, false, EXCEL_MAX_ROWS)?;
            Some(CellRect {
                min_row: r0,
                min_col: r.min_col,
                max_row: r1,
                max_col: r.max_col,
            })
        }
        GridRectAction::InsertCols { at_col, count } => {
            let (c0, c1) = displace_interval_u32(
                r.min_col as u32,
                r.max_col as u32,
                at_col as u32,
                count as u32,
                true,
                EXCEL_MAX_COLS as u32,
            )?;
            Some(CellRect {
                min_row: r.min_row,
                min_col: c0 as u16,
                max_row: r.max_row,
                max_col: c1 as u16,
            })
        }
        GridRectAction::DeleteCols { at_col, count } => {
            let (c0, c1) = displace_interval_u32(
                r.min_col as u32,
                r.max_col as u32,
                at_col as u32,
                count as u32,
                false,
                EXCEL_MAX_COLS as u32,
            )?;
            Some(CellRect {
                min_row: r.min_row,
                min_col: c0 as u16,
                max_row: r.max_row,
                max_col: c1 as u16,
            })
        }
    }
}

pub fn displace_sqref(sqref: &Sqref, action: GridRectAction) -> Option<Sqref> {
    let mut next = Vec::with_capacity(sqref.0.len());
    for rect in &sqref.0 {
        if let Some(nr) = displace_rect_grid(*rect, action) {
            next.push(nr);
        }
    }
    if next.is_empty() {
        None
    } else {
        Some(Sqref(next))
    }
}

pub fn displace_cf_block(
    block: &ConditionalFormattingBlock,
    action: GridRectAction,
) -> Option<ConditionalFormattingBlock> {
    let sqref = displace_sqref(&block.sqref, action)?;
    Some(ConditionalFormattingBlock {
        sqref,
        rules: block.rules.clone(),
        is_x14_only: block.is_x14_only,
    })
}

pub fn displace_cf_blocks(
    blocks: &[ConditionalFormattingBlock],
    action: GridRectAction,
) -> Vec<ConditionalFormattingBlock> {
    blocks
        .iter()
        .filter_map(|b| displace_cf_block(b, action))
        .collect()
}
