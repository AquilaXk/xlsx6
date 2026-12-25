use crate::autofilter::types::{
    AutoFilterSpec, FilterColumnSpec, SortConditionSpec, SortStateSpec,
};
use crate::cf::displace::{displace_rect_grid, GridRectAction};

pub fn displace_auto_filter(af: &AutoFilterSpec, action: GridRectAction) -> Option<AutoFilterSpec> {
    let old_min_col = af.range.min_col;
    let new_range = displace_rect_grid(af.range, action)?;

    let mut new_cols: Vec<FilterColumnSpec> = Vec::with_capacity(af.columns.len());
    for fc in &af.columns {
        let abs_col = old_min_col.saturating_add(fc.col_id);
        let mapped_abs_col = match action {
            GridRectAction::InsertRows { .. } | GridRectAction::DeleteRows { .. } => Some(abs_col),
            GridRectAction::InsertCols { at_col, count } => {
                if abs_col >= at_col {
                    Some(abs_col.saturating_add(count))
                } else {
                    Some(abs_col)
                }
            }
            GridRectAction::DeleteCols { at_col, count } => {
                if count == 0 {
                    Some(abs_col)
                } else {
                    let del_end = at_col.saturating_add(count - 1);
                    if abs_col >= at_col && abs_col <= del_end {
                        None
                    } else if abs_col > del_end {
                        Some(abs_col - count)
                    } else {
                        Some(abs_col)
                    }
                }
            }
        };
        if let Some(nc) = mapped_abs_col {
            if nc >= new_range.min_col && nc <= new_range.max_col {
                let mut cloned = fc.clone();
                cloned.col_id = nc - new_range.min_col;
                new_cols.push(cloned);
            }
        }
    }

    let new_sort_state = af.sort_state.as_ref().and_then(|ss| {
        let sr = displace_rect_grid(ss.range, action)?;
        let conds: Vec<SortConditionSpec> = ss
            .conditions
            .iter()
            .filter_map(|c| {
                let cr = displace_rect_grid(c.range, action)?;
                let mut cloned = c.clone();
                cloned.range = cr;
                Some(cloned)
            })
            .collect();
        Some(SortStateSpec {
            range: sr,
            case_sensitive: ss.case_sensitive,
            column_sort: ss.column_sort,
            conditions: conds,
        })
    });

    Some(AutoFilterSpec {
        range: new_range,
        filter_mode: af.filter_mode,
        columns: new_cols,
        sort_state: new_sort_state,
        uid: af.uid.clone(),
    })
}
