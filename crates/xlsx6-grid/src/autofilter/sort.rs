use std::cmp::Ordering;

use crate::autofilter::matcher::{cell_fill_argb, cell_font_argb, dxf_target_argb};
use crate::autofilter::types::{SortByKind, SortConditionSpec, SortStateSpec};
use crate::bitgrid::{CellValue, RowProps, SparseSheet, StoredCell};
use crate::coord::CellAddr;
use crate::style::StyleRegistry;

fn is_sort_blank(v: &CellValue) -> bool {
    matches!(v, CellValue::Blank)
}

/// Compares two non-blank `CellValue`s following ECMA-376's canonical sort order:
/// `Number < Text < Bool < Error`, while **Blanks ALWAYS sort last** regardless of `descending`!
fn compare_non_blank_excel_sort(
    a: &CellValue,
    b: &CellValue,
    case_sensitive: bool,
    custom_order: Option<&[String]>,
) -> Ordering {
    if let Some(list) = custom_order {
        let pos_of = |v: &CellValue| -> Option<usize> {
            match v {
                CellValue::Text(s) => list.iter().position(|item| {
                    if case_sensitive {
                        item == s
                    } else {
                        item.to_uppercase() == s.to_uppercase()
                    }
                }),
                _ => None,
            }
        };
        match (pos_of(a), pos_of(b)) {
            (Some(ia), Some(ib)) => return ia.cmp(&ib),
            (Some(_), None) => return Ordering::Less,
            (None, Some(_)) => return Ordering::Greater,
            (None, None) => {}
        }
    }

    let rank = |v: &CellValue| -> u8 {
        match v {
            CellValue::Number(_) => 0,
            CellValue::Text(_) => 1,
            CellValue::Bool(_) => 2,
            CellValue::Error(_) => 3,
            CellValue::Blank => 4,
        }
    };

    let ra = rank(a);
    let rb = rank(b);
    if ra != rb {
        return ra.cmp(&rb);
    }

    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (CellValue::Text(x), CellValue::Text(y)) => {
            if case_sensitive {
                x.cmp(y)
            } else {
                x.to_uppercase().cmp(&y.to_uppercase())
            }
        }
        (CellValue::Bool(x), CellValue::Bool(y)) => x.cmp(y),
        (CellValue::Error(_), CellValue::Error(_)) => Ordering::Equal,
        _ => Ordering::Equal,
    }
}

fn compare_rows_on_condition(
    sheet: &SparseSheet,
    row_a: u32,
    row_b: u32,
    cond: &SortConditionSpec,
    case_sensitive: bool,
    styles: &StyleRegistry,
) -> Ordering {
    let col = cond.range.min_col;
    let addr_a = CellAddr { row: row_a, col };
    let addr_b = CellAddr { row: row_b, col };

    match cond.sort_by {
        SortByKind::CellColor | SortByKind::FontColor => {
            let is_cell = cond.sort_by == SortByKind::CellColor;
            let target = dxf_target_argb(cond.dxf_id, is_cell, styles);
            let col_a = if is_cell {
                cell_fill_argb(sheet, addr_a, styles)
            } else {
                cell_font_argb(sheet, addr_a, styles)
            };
            let col_b = if is_cell {
                cell_fill_argb(sheet, addr_b, styles)
            } else {
                cell_font_argb(sheet, addr_b, styles)
            };
            let hit_a = col_a.is_some() && col_a == target;
            let hit_b = col_b.is_some() && col_b == target;
            match (hit_a, hit_b) {
                (true, false) => {
                    if cond.descending {
                        Ordering::Greater
                    } else {
                        Ordering::Less
                    }
                }
                (false, true) => {
                    if cond.descending {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    }
                }
                _ => Ordering::Equal,
            }
        }
        SortByKind::Icon => Ordering::Equal,
        SortByKind::Value => {
            let va = sheet.get_value(addr_a);
            let vb = sheet.get_value(addr_b);
            match (is_sort_blank(&va), is_sort_blank(&vb)) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    let custom_vec: Option<Vec<String>> = cond
                        .custom_list
                        .as_ref()
                        .map(|s| s.split(',').map(|item| item.trim().to_owned()).collect());
                    let ord = compare_non_blank_excel_sort(
                        &va,
                        &vb,
                        case_sensitive,
                        custom_vec.as_deref(),
                    );
                    if cond.descending {
                        ord.reverse()
                    } else {
                        ord
                    }
                }
            }
        }
    }
}

/// Computes the stable sorted order of `old_row` indices for `sort_state.range.min_row..=sort_state.range.max_row`.
pub fn compute_auto_filter_row_order(
    sheet: &SparseSheet,
    sort_state: &SortStateSpec,
    styles: &StyleRegistry,
) -> Vec<u32> {
    let r0 = sort_state.range.min_row;
    let r1 = sort_state.range.max_row;
    if r0 > r1 {
        return Vec::new();
    }
    let mut rows: Vec<u32> = (r0..=r1).collect();
    if sort_state.conditions.is_empty() || rows.len() <= 1 {
        return rows;
    }

    rows.sort_by(|&a, &b| {
        for cond in &sort_state.conditions {
            let ord =
                compare_rows_on_condition(sheet, a, b, cond, sort_state.case_sensitive, styles);
            if ord != Ordering::Equal {
                return ord;
            }
        }
        a.cmp(&b)
    });
    rows
}

/// Permutes cell values, styles, formulas, and row hidden/height properties within `sort_state.range`
/// according to `compute_auto_filter_row_order`, returning `(new_row, old_row)` pairs.
pub fn sort_sheet_rows_in_place(
    sheet: &mut SparseSheet,
    sort_state: &SortStateSpec,
    styles: &StyleRegistry,
) -> Vec<(u32, u32)> {
    let ordered_old_rows = compute_auto_filter_row_order(sheet, sort_state, styles);
    if ordered_old_rows.is_empty() {
        return Vec::new();
    }
    let r0 = sort_state.range.min_row;
    let c0 = sort_state.range.min_col;
    let c1 = sort_state.range.max_col;

    type RowSnapshot = (Vec<(u16, Option<StoredCell>)>, Option<RowProps>, bool, bool);
    let mut row_snapshots: Vec<RowSnapshot> = Vec::with_capacity(ordered_old_rows.len());

    for &old_r in &ordered_old_rows {
        let mut cells = Vec::with_capacity((c1 - c0 + 1) as usize);
        for col in c0..=c1 {
            cells.push((col, sheet.get(CellAddr { row: old_r, col }).cloned()));
        }
        let props = sheet.row_props.get(&old_r).copied();
        let man_hid = sheet.is_row_manual_hidden(old_r);
        let flt_hid = sheet.is_row_filter_hidden(old_r);
        row_snapshots.push((cells, props, man_hid, flt_hid));
    }

    let mut mapping = Vec::with_capacity(ordered_old_rows.len());
    for (offset, (&old_r, (cells, props, man_hid, flt_hid))) in
        ordered_old_rows.iter().zip(row_snapshots).enumerate()
    {
        let new_r = r0 + (offset as u32);
        mapping.push((new_r, old_r));
        for (col, cell_opt) in cells {
            let target = CellAddr { row: new_r, col };
            match cell_opt {
                Some(cell) => sheet.set_cell(target, cell),
                None => sheet.set_cell(target, StoredCell::default()),
            }
        }
        match props {
            Some(p) => {
                sheet.row_props.insert(new_r, p);
            }
            None => {
                sheet.row_props.remove(&new_r);
            }
        }
        sheet.set_row_manual_hidden(new_r, man_hid);
        sheet.set_row_filter_hidden(new_r, flt_hid);
    }

    sheet.warm_zone_maps();
    mapping
}
