use crate::array_val::ArrayGrid;
use crate::fn_stat_text::{
    excel_wildcard_match, fn_kth_order, fn_median, fn_mode_sngl, fn_percentile, fn_variance,
};
use crate::normalize_excel_f64;
use crate::optimizer::CompiledPredicate;
use xlsx6_grid::{
    col_to_letters, CalcError, CellAddr, CellRect, CellValue, SparseSheet, EXCEL_MAX_COLS,
    EXCEL_MAX_ROWS,
};

pub fn fn_address(
    row_f: f64,
    col_f: f64,
    abs_num: i32,
    a1_style: bool,
    sheet_text: Option<&str>,
) -> Result<String, CalcError> {
    if row_f < 1.0 || row_f > EXCEL_MAX_ROWS as f64 || col_f < 1.0 || col_f > EXCEL_MAX_COLS as f64
    {
        return Err(CalcError::Value);
    }
    let r = row_f.trunc() as u32;
    let c = col_f.trunc() as u16;
    let coord = if a1_style {
        let letters = col_to_letters(c);
        match abs_num {
            1 => format!("${}${}", letters, r),
            2 => format!("{}${}", letters, r),
            3 => format!("${}{}", letters, r),
            4 => format!("{}{}", letters, r),
            _ => return Err(CalcError::Value),
        }
    } else {
        match abs_num {
            1 => format!("R{}C{}", r, c),
            2 => format!("R{}C[{}]", r, c),
            3 => format!("R[{}]C{}", r, c),
            4 => format!("R[{}]C[{}]", r, c),
            _ => return Err(CalcError::Value),
        }
    };
    if let Some(sh) = sheet_text {
        if sh.is_empty() {
            Ok(coord)
        } else {
            let needs_quote = if let Some(rest) = sh.strip_prefix('[') {
                if let Some(close) = rest.find(']') {
                    let wb_part = &rest[..close];
                    let sh_part = &rest[close + 1..];
                    wb_part.is_empty()
                        || sh_part.is_empty()
                        || wb_part
                            .chars()
                            .any(|ch| !ch.is_alphanumeric() && ch != '_' && ch != '.')
                        || sh_part.chars().any(|ch| !ch.is_alphanumeric() && ch != '_')
                } else {
                    true
                }
            } else {
                sh.chars().any(|ch| !ch.is_alphanumeric() && ch != '_')
            };
            if needs_quote {
                Ok(format!("'{}'!{}", sh.replace('\'', "''"), coord))
            } else {
                Ok(format!("{}!{}", sh, coord))
            }
        }
    } else {
        Ok(coord)
    }
}

/// Parses R1C1 reference strings (`R3C2`, `R[1]C[-1]`, `R[-4]`, `C2`, `R2C1:R5C3`) relative to `origin`.
fn r1c1_part_kind(s: &str) -> u8 {
    let up = s.trim().to_ascii_uppercase();
    if up.starts_with('R') {
        if up.contains('C') {
            1
        } else {
            2
        }
    } else if up.starts_with('C') {
        3
    } else {
        0
    }
}

pub fn parse_r1c1_rect(text: &str, origin: CellAddr) -> Result<CellRect, CalcError> {
    if let Some(colon) = text.find(':') {
        let left = &text[..colon];
        let right = &text[colon + 1..];
        if r1c1_part_kind(left) != r1c1_part_kind(right) {
            return Err(CalcError::Ref);
        }
        let a = parse_single_r1c1_rect(left, origin)?;
        let b = parse_single_r1c1_rect(right, origin)?;
        CellRect::new(
            a.min_row.min(b.min_row),
            a.min_col.min(b.min_col),
            a.max_row.max(b.max_row),
            a.max_col.max(b.max_col),
        )
        .map_err(|_| CalcError::Ref)
    } else {
        parse_single_r1c1_rect(text, origin)
    }
}

fn parse_single_r1c1_rect(s: &str, origin: CellAddr) -> Result<CellRect, CalcError> {
    let up = s.trim().to_ascii_uppercase();
    if up.is_empty() {
        return Err(CalcError::Ref);
    }
    if let Some(r_after) = up.strip_prefix('R') {
        if let Some(c_pos) = r_after.find('C') {
            let r_part = &r_after[..c_pos];
            let c_part = &r_after[c_pos + 1..];
            let row = resolve_r1c1_axis(r_part, origin.row as i64, EXCEL_MAX_ROWS as i64)? as u32;
            let col = resolve_r1c1_axis(c_part, origin.col as i64, EXCEL_MAX_COLS as i64)? as u16;
            CellRect::new(row, col, row, col).map_err(|_| CalcError::Ref)
        } else {
            let row = resolve_r1c1_axis(r_after, origin.row as i64, EXCEL_MAX_ROWS as i64)? as u32;
            CellRect::new(row, 1, row, EXCEL_MAX_COLS).map_err(|_| CalcError::Ref)
        }
    } else if let Some(c_rest) = up.strip_prefix('C') {
        let col = resolve_r1c1_axis(c_rest, origin.col as i64, EXCEL_MAX_COLS as i64)? as u16;
        CellRect::new(1, col, EXCEL_MAX_ROWS, col).map_err(|_| CalcError::Ref)
    } else {
        Err(CalcError::Ref)
    }
}

fn resolve_r1c1_axis(part: &str, base: i64, max_bound: i64) -> Result<i64, CalcError> {
    if part.is_empty() {
        return Ok(base);
    }
    if part.starts_with('[') && part.ends_with(']') {
        let off: i64 = part[1..part.len() - 1]
            .parse()
            .map_err(|_| CalcError::Ref)?;
        Ok((base - 1 + off).rem_euclid(max_bound) + 1)
    } else {
        let v = part.parse::<i64>().map_err(|_| CalcError::Ref)?;
        if v < 1 || v > max_bound {
            Err(CalcError::Ref)
        } else {
            Ok(v)
        }
    }
}

/// Evaluates `XLOOKUP` and `XMATCH` across 1D vectors with `match_mode` (`0, -1, 1, 2`)
/// and `search_mode` (`1, -1, 2, -2`), returning 1D/2D `ArrayGrid` slices for `XLOOKUP`.
pub fn fn_xmatch_index(
    needle: &CellValue,
    lookup_vec: &[CellValue],
    match_mode: i32,
    search_mode: i32,
) -> Result<usize, CalcError> {
    if let CellValue::Error(e) = needle {
        return Err(*e);
    }
    if !matches!(match_mode, -1..=3) || !matches!(search_mode, 1 | -1 | 2 | -2) {
        return Err(CalcError::Value);
    }
    if matches!(match_mode, 2 | 3) && matches!(search_mode, 2 | -2) {
        return Err(CalcError::Value);
    }
    let indices: Vec<usize> = if search_mode < 0 {
        (0..lookup_vec.len()).rev().collect()
    } else {
        (0..lookup_vec.len()).collect()
    };
    if match_mode == 3 {
        let pat = match needle {
            CellValue::Text(s) => s.clone(),
            CellValue::Number(n) => format!("{}", n),
            CellValue::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).to_owned(),
            CellValue::Blank => return Err(CalcError::NotAvailable),
            CellValue::Error(e) => return Err(*e),
        };
        if pat.is_empty() {
            return Err(CalcError::NotAvailable);
        }
        for idx in indices {
            if let CellValue::Text(cand) = &lookup_vec[idx] {
                if crate::fn_bond_regex::fn_regextest(cand, &pat, 1).unwrap_or(false) {
                    return Ok(idx);
                }
            }
        }
        return Err(CalcError::NotAvailable);
    }
    if match_mode == 2 {
        if matches!(needle, CellValue::Blank) {
            for idx in indices {
                if matches!(lookup_vec[idx], CellValue::Blank) {
                    return Ok(idx);
                }
            }
            return Err(CalcError::NotAvailable);
        }
        let pat = match needle {
            CellValue::Text(s) => s.clone(),
            CellValue::Number(n) => format!("{}", n),
            CellValue::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).to_owned(),
            CellValue::Blank => String::new(),
            CellValue::Error(e) => return Err(*e),
        };
        for idx in indices {
            if let CellValue::Text(cand) = &lookup_vec[idx] {
                if excel_wildcard_match(&pat, cand) {
                    return Ok(idx);
                }
            }
        }
        return Err(CalcError::NotAvailable);
    }
    if matches!(search_mode, 2 | -2) {
        let non_err: Vec<usize> = (0..lookup_vec.len())
            .filter(|&i| !matches!(lookup_vec[i], CellValue::Error(_)))
            .collect();
        if non_err.is_empty() {
            return Err(CalcError::NotAvailable);
        }
        let bsearch_rank = |v: &CellValue| -> u8 {
            match v {
                CellValue::Number(_) => 0,
                CellValue::Text(_) => 1,
                CellValue::Bool(_) => 2,
                CellValue::Blank => 3,
                CellValue::Error(_) => 4,
            }
        };
        let bsearch_cmp = |a: &CellValue, b: &CellValue| -> std::cmp::Ordering {
            if xlookup_eq(a, b) {
                return std::cmp::Ordering::Equal;
            }
            let ra = bsearch_rank(a);
            let rb = bsearch_rank(b);
            if ra != rb {
                return ra.cmp(&rb);
            }
            match (a, b) {
                (CellValue::Number(x), CellValue::Number(y)) => {
                    x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
                }
                (CellValue::Text(x), CellValue::Text(y)) => {
                    x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
                }
                (CellValue::Bool(x), CellValue::Bool(y)) => x.cmp(y),
                _ => std::cmp::Ordering::Equal,
            }
        };
        let mut lo = 0isize;
        let mut hi = (non_err.len() as isize) - 1;
        let mut exact: Option<usize> = None;
        let mut best_le: Option<usize> = None;
        let mut best_ge: Option<usize> = None;
        if search_mode == 2 {
            while lo <= hi {
                let mid = lo + (hi - lo) / 2;
                let idx = non_err[mid as usize];
                let cand = &lookup_vec[idx];
                match bsearch_cmp(cand, needle) {
                    std::cmp::Ordering::Less => {
                        best_le = Some(idx);
                        lo = mid + 1;
                    }
                    std::cmp::Ordering::Equal => {
                        exact = Some(idx);
                        hi = mid - 1;
                    }
                    std::cmp::Ordering::Greater => {
                        best_ge = Some(idx);
                        hi = mid - 1;
                    }
                }
            }
        } else {
            while lo <= hi {
                let mid = lo + (hi - lo) / 2;
                let idx = non_err[mid as usize];
                let cand = &lookup_vec[idx];
                match bsearch_cmp(cand, needle) {
                    std::cmp::Ordering::Greater => {
                        best_ge = Some(idx);
                        lo = mid + 1;
                    }
                    std::cmp::Ordering::Equal => {
                        exact = Some(idx);
                        lo = mid + 1;
                    }
                    std::cmp::Ordering::Less => {
                        best_le = Some(idx);
                        hi = mid - 1;
                    }
                }
            }
        }
        if let Some(ex) = exact {
            return Ok(ex);
        }
        return match match_mode {
            0 => Err(CalcError::NotAvailable),
            -1 => best_le.ok_or(CalcError::NotAvailable),
            1 => best_ge.ok_or(CalcError::NotAvailable),
            _ => Err(CalcError::Value),
        };
    }

    for &idx in &indices {
        if xlookup_eq(&lookup_vec[idx], needle) {
            return Ok(idx);
        }
    }
    if match_mode == 0 {
        return Err(CalcError::NotAvailable);
    }
    let mut best_idx: Option<usize> = None;
    for &idx in &indices {
        let cand = &lookup_vec[idx];
        if !needle.is_blank() && matches!(cand, CellValue::Error(_)) {
            continue;
        }
        if let Some(ord) = xlookup_total_cmp(cand, needle) {
            if match_mode == -1 && ord == std::cmp::Ordering::Less {
                best_idx = match best_idx {
                    None => Some(idx),
                    Some(prev) => {
                        if xlookup_total_cmp(cand, &lookup_vec[prev])
                            == Some(std::cmp::Ordering::Greater)
                        {
                            Some(idx)
                        } else {
                            Some(prev)
                        }
                    }
                };
            } else if match_mode == 1 && ord == std::cmp::Ordering::Greater {
                best_idx = match best_idx {
                    None => Some(idx),
                    Some(prev) => {
                        if xlookup_total_cmp(cand, &lookup_vec[prev])
                            == Some(std::cmp::Ordering::Less)
                        {
                            Some(idx)
                        } else {
                            Some(prev)
                        }
                    }
                };
            }
        }
    }
    best_idx.ok_or(CalcError::NotAvailable)
}

fn xlookup_error_rank(e: CalcError) -> u8 {
    match e {
        CalcError::Null => 0,
        CalcError::DivZero => 1,
        CalcError::Value => 2,
        CalcError::Ref => 3,
        CalcError::Name => 4,
        CalcError::Num => 5,
        CalcError::NotAvailable => 6,
        _ => 7,
    }
}

fn xlookup_type_rank(v: &CellValue) -> Option<u8> {
    match v {
        CellValue::Number(_) => Some(0),
        CellValue::Text(_) => Some(1),
        CellValue::Bool(_) => Some(2),
        CellValue::Error(_) => Some(3),
        CellValue::Blank => Some(4),
    }
}

fn xlookup_total_cmp(a: &CellValue, b: &CellValue) -> Option<std::cmp::Ordering> {
    let ra = xlookup_type_rank(a)?;
    let rb = xlookup_type_rank(b)?;
    if ra != rb {
        return Some(ra.cmp(&rb));
    }
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => x.partial_cmp(y),
        (CellValue::Text(x), CellValue::Text(y)) => {
            Some(x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase()))
        }
        (CellValue::Bool(x), CellValue::Bool(y)) => Some(x.cmp(y)),
        (CellValue::Error(x), CellValue::Error(y)) => {
            Some(xlookup_error_rank(*x).cmp(&xlookup_error_rank(*y)))
        }
        (CellValue::Blank, CellValue::Blank) => Some(std::cmp::Ordering::Equal),
        _ => None,
    }
}

pub fn fn_xmatch_index_ext(
    needle: &CellValue,
    lookup_vec: &[CellValue],
    match_mode: i32,
    search_mode: i32,
    prefer_last_on_tie: bool,
) -> Result<usize, CalcError> {
    if !matches!(match_mode, -1..=2) || !matches!(search_mode, 1 | -1 | 2 | -2) {
        return Err(CalcError::Value);
    }
    if match_mode == 2 && matches!(search_mode, 2 | -2) {
        return Err(CalcError::Value);
    }
    let indices: Vec<usize> = if search_mode < 0 {
        (0..lookup_vec.len()).rev().collect()
    } else {
        (0..lookup_vec.len()).collect()
    };

    if match_mode == 2 {
        let pat = match needle {
            CellValue::Text(s) => s.clone(),
            CellValue::Number(n) => format!("{}", n),
            CellValue::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).to_owned(),
            CellValue::Blank => String::new(),
            CellValue::Error(e) => return Err(*e),
        };
        for idx in indices {
            if let CellValue::Text(cand) = &lookup_vec[idx] {
                if excel_wildcard_match(&pat, cand) {
                    return Ok(idx);
                }
            }
        }
        return Err(CalcError::NotAvailable);
    }

    if match_mode == 0 {
        for &idx in &indices {
            if !lookup_vec[idx].is_blank() && xlookup_eq(&lookup_vec[idx], needle) {
                return Ok(idx);
            }
        }
        return Err(CalcError::NotAvailable);
    }

    // spreadsheet MATCH(..., 1 / -1) / VLOOKUP(..., TRUE): trim trailing blanks, run binary search, then scan equal run
    let mut end_len = lookup_vec.len();
    while end_len > 0 && lookup_vec[end_len - 1].is_blank() {
        end_len -= 1;
    }
    if end_len == 0 {
        return Err(CalcError::NotAvailable);
    }
    let mut lo = 0isize;
    let mut hi = (end_len as isize) - 1;
    let mut cand_pos: Option<usize> = None;
    if match_mode == -1 {
        // Ascending MATCH(..., 1): find largest index with same-type <= needle via binary search
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let cand = &lookup_vec[mid as usize];
            match same_type_cmp(cand, needle) {
                Some(std::cmp::Ordering::Less) | Some(std::cmp::Ordering::Equal) => {
                    cand_pos = Some(mid as usize);
                    lo = mid + 1;
                }
                Some(std::cmp::Ordering::Greater) => {
                    hi = mid - 1;
                }
                None => {
                    // Step left over mismatched types/blanks/errors
                    let mut k = mid - 1;
                    let mut moved = false;
                    while k >= lo {
                        if let Some(ord) = same_type_cmp(&lookup_vec[k as usize], needle) {
                            moved = true;
                            if ord != std::cmp::Ordering::Greater {
                                cand_pos = Some(k as usize);
                                lo = mid + 1;
                            } else {
                                hi = k - 1;
                            }
                            break;
                        }
                        k -= 1;
                    }
                    if !moved {
                        lo = mid + 1;
                    }
                }
            }
        }
        if let Some(mut p) = cand_pos {
            while p + 1 < end_len
                && same_type_cmp(&lookup_vec[p + 1], &lookup_vec[p])
                    == Some(std::cmp::Ordering::Equal)
            {
                p += 1;
            }
            return Ok(p);
        }
        return Err(CalcError::NotAvailable);
    } else if match_mode == 1 {
        let mut exact_pos: Option<usize> = None;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let cand = &lookup_vec[mid as usize];
            match same_type_cmp(cand, needle) {
                Some(std::cmp::Ordering::Equal) => {
                    exact_pos = Some(mid as usize);
                    hi = mid - 1;
                }
                Some(std::cmp::Ordering::Greater) => {
                    cand_pos = Some(mid as usize);
                    lo = mid + 1;
                }
                Some(std::cmp::Ordering::Less) => {
                    hi = mid - 1;
                }
                None => {
                    let mut k = mid - 1;
                    let mut moved = false;
                    while k >= lo {
                        if let Some(ord) = same_type_cmp(&lookup_vec[k as usize], needle) {
                            moved = true;
                            match ord {
                                std::cmp::Ordering::Equal => {
                                    exact_pos = Some(k as usize);
                                    hi = k - 1;
                                }
                                std::cmp::Ordering::Greater => {
                                    cand_pos = Some(k as usize);
                                    lo = mid + 1;
                                }
                                std::cmp::Ordering::Less => {
                                    hi = k - 1;
                                }
                            }
                            break;
                        }
                        k -= 1;
                    }
                    if !moved {
                        lo = mid + 1;
                    }
                }
            }
        }
        if let Some(ex) = exact_pos {
            return Ok(ex);
        }
        if let Some(mut p) = cand_pos {
            while p + 1 < end_len
                && same_type_cmp(&lookup_vec[p + 1], &lookup_vec[p])
                    == Some(std::cmp::Ordering::Equal)
            {
                p += 1;
            }
            return Ok(p);
        }
        return Err(CalcError::NotAvailable);
    }

    let mut best_idx: Option<usize> = None;
    for &idx in &indices {
        let cand = &lookup_vec[idx];
        if cand.is_blank() || matches!(cand, CellValue::Error(_)) {
            continue;
        }
        if let Some(ord) = same_type_cmp(cand, needle) {
            if match_mode == -1 && ord == std::cmp::Ordering::Less {
                best_idx = match best_idx {
                    None => Some(idx),
                    Some(prev) => {
                        let cmp_prev = same_type_cmp(cand, &lookup_vec[prev]);
                        let take = if prefer_last_on_tie {
                            matches!(
                                cmp_prev,
                                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
                            )
                        } else {
                            cmp_prev == Some(std::cmp::Ordering::Greater)
                        };
                        if take {
                            Some(idx)
                        } else {
                            Some(prev)
                        }
                    }
                };
            } else if match_mode == 1 && ord == std::cmp::Ordering::Greater {
                best_idx = match best_idx {
                    None => Some(idx),
                    Some(prev) => {
                        if same_type_cmp(cand, &lookup_vec[prev]) == Some(std::cmp::Ordering::Less)
                        {
                            Some(idx)
                        } else {
                            Some(prev)
                        }
                    }
                };
            }
        }
    }
    best_idx.ok_or(CalcError::NotAvailable)
}

fn xlookup_eq(a: &CellValue, b: &CellValue) -> bool {
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => (x - y).abs() <= 1e-12,
        (CellValue::Text(x), CellValue::Text(y)) => x.eq_ignore_ascii_case(y),
        (CellValue::Bool(x), CellValue::Bool(y)) => x == y,
        (CellValue::Blank, CellValue::Blank) => true,
        _ => false,
    }
}

fn same_type_cmp(a: &CellValue, b: &CellValue) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => x.partial_cmp(y),
        (CellValue::Text(x), CellValue::Text(y)) => {
            Some(x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase()))
        }
        (CellValue::Bool(x), CellValue::Bool(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

pub fn fn_xlookup_slice(
    return_grid: &ArrayGrid,
    lookup_is_vertical: bool,
    idx: usize,
) -> Result<ArrayGrid, CalcError> {
    if lookup_is_vertical {
        if idx >= return_grid.rows as usize {
            return Err(CalcError::Value);
        }
        let r = idx as u32;
        let mut row_vals = Vec::with_capacity(return_grid.cols as usize);
        for c in 0..return_grid.cols {
            row_vals.push(return_grid.get(r, c).clone());
        }
        ArrayGrid::new(1, return_grid.cols, row_vals)
    } else {
        if idx >= return_grid.cols as usize {
            return Err(CalcError::Value);
        }
        let c = idx as u16;
        let mut col_vals = Vec::with_capacity(return_grid.rows as usize);
        for r in 0..return_grid.rows {
            col_vals.push(return_grid.get(r, c).clone());
        }
        ArrayGrid::new(return_grid.rows, 1, col_vals)
    }
}

/// Visibility and error-filtering flags for `SUBTOTAL` / `AGGREGATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtotalOptions {
    pub ignore_nested: bool,
    pub ignore_hidden: bool,
    pub ignore_filter_hidden: bool,
    pub ignore_errors: bool,
}

/// Evaluates `SUBTOTAL(function_num, ref1, ...)` and `AGGREGATE(function_num, options, ref1, [k])`
/// with full awareness of `SparseSheet::is_row_hidden(row)` and error-ignoring option bitmasks.
pub fn eval_subtotal_or_aggregate(
    func_code: i32,
    opts: SubtotalOptions,
    ranges: &[(&SparseSheet, CellRect)],
    extra_scalars: &[CellValue],
    k_opt: Option<f64>,
) -> CellValue {
    let SubtotalOptions {
        ignore_nested,
        ignore_hidden,
        ignore_filter_hidden,
        ignore_errors,
    } = opts;
    let base_fn = if (101..=111).contains(&func_code) {
        func_code - 100
    } else {
        func_code
    };
    if !(1..=19).contains(&base_fn) {
        return CellValue::Error(CalcError::Value);
    }

    let mut nums = Vec::new();
    let mut non_blank_cnt = 0u64;

    for &(sheet, rect) in ranges {
        let mut cached_stripe_id = u32::MAX;
        let mut cached_skip_mask = 0u64;
        for (addr, cell) in
            sheet.iter_populated_in_rect(rect.min_row, rect.min_col, rect.max_row, rect.max_col)
        {
            if ignore_hidden || ignore_filter_hidden {
                let r0 = addr.row.saturating_sub(1);
                let sid = r0 >> 6;
                if sid != cached_stripe_id {
                    cached_stripe_id = sid;
                    let (flt_m, man_m) = sheet.hidden_stripe_masks(sid);
                    cached_skip_mask = if ignore_hidden { flt_m | man_m } else { flt_m };
                }
                if ((cached_skip_mask >> (r0 & 63)) & 1) != 0
                    || (ignore_hidden && sheet.is_row_hidden(addr.row))
                    || (ignore_filter_hidden && sheet.is_row_filter_hidden(addr.row))
                {
                    continue;
                }
            }
            if ignore_nested {
                if let Some(rf) = &cell.raw_formula {
                    let up = rf.to_ascii_uppercase();
                    if up.contains("SUBTOTAL(") || up.contains("AGGREGATE(") {
                        continue;
                    }
                }
            }
            match &cell.value {
                CellValue::Error(e) => {
                    if !ignore_errors && !matches!(base_fn, 2 | 3) {
                        return CellValue::Error(*e);
                    }
                    if base_fn == 3 && !ignore_errors {
                        non_blank_cnt += 1;
                    }
                }
                CellValue::Number(n) => {
                    nums.push(*n);
                    non_blank_cnt += 1;
                }
                CellValue::Blank => {}
                _ => {
                    non_blank_cnt += 1;
                }
            }
        }
    }

    for sc in extra_scalars {
        match sc {
            CellValue::Error(e) => {
                if !ignore_errors && !matches!(base_fn, 2 | 3) {
                    return CellValue::Error(*e);
                }
                if base_fn == 3 && !ignore_errors {
                    non_blank_cnt += 1;
                }
            }
            CellValue::Number(n) => {
                nums.push(*n);
                non_blank_cnt += 1;
            }
            CellValue::Blank => {}
            _ => non_blank_cnt += 1,
        }
    }

    let wrap = |r: Result<f64, CalcError>| match r {
        Ok(v) if v.is_finite() => CellValue::Number(normalize_excel_f64(v)),
        Ok(_) => CellValue::Error(CalcError::Num),
        Err(e) => CellValue::Error(e),
    };

    match base_fn {
        1 => {
            if nums.is_empty() {
                CellValue::Error(CalcError::DivZero)
            } else {
                let c = nums.len() as f64;
                wrap(Ok(nums.into_iter().sum::<f64>() / c))
            }
        }
        2 => CellValue::Number(nums.len() as f64),
        3 => CellValue::Number(non_blank_cnt as f64),
        4 => CellValue::Number(if nums.is_empty() {
            0.0
        } else {
            nums.into_iter().fold(f64::NEG_INFINITY, f64::max)
        }),
        5 => CellValue::Number(if nums.is_empty() {
            0.0
        } else {
            nums.into_iter().fold(f64::INFINITY, f64::min)
        }),
        6 => CellValue::Number(if nums.is_empty() {
            0.0
        } else {
            normalize_excel_f64(nums.into_iter().product())
        }),
        7 => wrap(fn_variance(&nums, true).map(|v| v.sqrt())),
        8 => wrap(fn_variance(&nums, false).map(|v| v.sqrt())),
        9 => wrap(Ok(nums.into_iter().sum())),
        10 => wrap(fn_variance(&nums, true)),
        11 => wrap(fn_variance(&nums, false)),
        12 => wrap(fn_median(nums)),
        13 => wrap(fn_mode_sngl(&nums)),
        14 => match k_opt {
            Some(k) => wrap(fn_kth_order(nums, k, true)),
            None => CellValue::Error(CalcError::Value),
        },
        15 => match k_opt {
            Some(k) => wrap(fn_kth_order(nums, k, false)),
            None => CellValue::Error(CalcError::Value),
        },
        16 => match k_opt {
            Some(k) => wrap(fn_percentile(nums, k, false)),
            None => CellValue::Error(CalcError::Value),
        },
        17 => match k_opt {
            Some(q) => {
                let qi = q.trunc() as i32;
                if !(0..=4).contains(&qi) {
                    CellValue::Error(CalcError::Num)
                } else {
                    wrap(fn_percentile(nums, (qi as f64) * 0.25, false))
                }
            }
            None => CellValue::Error(CalcError::Value),
        },
        18 => match k_opt {
            Some(k) => wrap(fn_percentile(nums, k, true)),
            None => CellValue::Error(CalcError::Value),
        },
        19 => match k_opt {
            Some(q) => {
                let qi = q.trunc() as i32;
                if !(1..=3).contains(&qi) {
                    CellValue::Error(CalcError::Num)
                } else {
                    wrap(fn_percentile(nums, (qi as f64) * 0.25, true))
                }
            }
            None => CellValue::Error(CalcError::Value),
        },
        _ => CellValue::Error(CalcError::Value),
    }
}

/// Evaluates spreadsheet Database functions (`DSUM`, `DAVERAGE`, `DCOUNT`, `DCOUNTA`, `DMIN`, `DMAX`,
/// `DGET`, `DPRODUCT`, `DVAR`, `DVARP`, `DSTDEV`, `DSTDEVP`) with multi-row OR / multi-col AND criteria.
fn fn_lookup_db_parse_num_or_date(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(n) = t.parse::<f64>() {
        if n.is_finite() {
            return Some(n);
        }
    }
    if t.len() >= 6 && (t.contains('-') || t.contains('/')) {
        if let Ok(serial) = crate::fn_datetime::parse_datevalue(t, false) {
            return Some(serial);
        }
    }
    None
}

fn db_header_key(v: &CellValue) -> Option<String> {
    match v {
        CellValue::Text(s) => {
            if s.is_empty() {
                None
            } else {
                Some(s.to_lowercase())
            }
        }
        CellValue::Number(n) => Some(format!("{}", n)),
        CellValue::Bool(b) => Some((if *b { "true" } else { "false" }).to_owned()),
        CellValue::Blank | CellValue::Error(_) => None,
    }
}

pub fn eval_database_fn<F>(
    name: &str,
    db_sheet: &SparseSheet,
    db_rect: CellRect,
    field_val: &CellValue,
    crit_sheet: &SparseSheet,
    crit_rect: CellRect,
    mut eval_computed: F,
) -> CellValue
where
    F: FnMut(&str, CellAddr, i64) -> CellValue,
{
    if db_rect.min_row >= db_rect.max_row || crit_rect.min_row >= crit_rect.max_row {
        return CellValue::Error(CalcError::Value);
    }

    let mut db_headers: Vec<(u16, Option<String>)> = Vec::new();
    let mut any_text_or_bool_header = false;
    for c in db_rect.min_col..=db_rect.max_col {
        let hv = db_sheet.get_value(CellAddr {
            row: db_rect.min_row,
            col: c,
        });
        if matches!(hv, CellValue::Text(_) | CellValue::Bool(_)) {
            any_text_or_bool_header = true;
        }
        db_headers.push((c, db_header_key(&hv)));
    }
    if !any_text_or_bool_header && db_headers.iter().all(|(_, k)| k.is_none()) {
        return CellValue::Error(CalcError::Value);
    }

    let target_col: Option<u16> = match field_val {
        CellValue::Error(e) => return CellValue::Error(*e),
        CellValue::Blank => {
            if matches!(name, "DCOUNT" | "DCOUNTA") {
                None
            } else {
                return CellValue::Error(CalcError::Value);
            }
        }
        CellValue::Bool(b) => {
            let idx = if *b { 1usize } else { 0usize };
            if idx >= 1 && idx <= db_headers.len() {
                Some(db_headers[idx - 1].0)
            } else {
                return CellValue::Error(CalcError::Value);
            }
        }
        CellValue::Number(n) => {
            if !n.is_finite() {
                return CellValue::Error(CalcError::Value);
            }
            let idx = n.trunc() as i64;
            if idx >= 1 && (idx as usize) <= db_headers.len() {
                Some(db_headers[(idx - 1) as usize].0)
            } else {
                return CellValue::Error(CalcError::Value);
            }
        }
        CellValue::Text(s) => {
            if s.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let key = s.to_lowercase();
            match db_headers
                .iter()
                .find(|(_, hk)| hk.as_deref() == Some(key.as_str()))
            {
                Some((col, _)) => Some(*col),
                None => return CellValue::Error(CalcError::Value),
            }
        }
    };

    #[derive(Clone)]
    enum CritColTarget {
        DbCol(u16),
        ComputedBlankHeader,
        UnmatchedHeader,
    }

    let mut crit_cols = Vec::new();
    for cc in crit_rect.min_col..=crit_rect.max_col {
        let ch_val = crit_sheet.get_value(CellAddr {
            row: crit_rect.min_row,
            col: cc,
        });
        let target = if ch_val.is_blank() || matches!(&ch_val, CellValue::Text(s) if s.is_empty()) {
            CritColTarget::ComputedBlankHeader
        } else if let Some(key) = db_header_key(&ch_val) {
            match db_headers
                .iter()
                .find(|(_, hk)| hk.as_deref() == Some(key.as_str()))
            {
                Some((col, _)) => CritColTarget::DbCol(*col),
                None => CritColTarget::UnmatchedHeader,
            }
        } else {
            CritColTarget::UnmatchedHeader
        };
        crit_cols.push((cc, target));
    }

    #[derive(Clone)]
    enum DbPred {
        Standard(CompiledPredicate),
        ExactBool(bool),
        ExactNumOnly(f64),
        TextPrefix(String),
    }

    impl DbPred {
        fn matches(&self, val: &CellValue) -> bool {
            match self {
                DbPred::Standard(p) => p.matches(val),
                DbPred::ExactBool(b) => matches!(val, CellValue::Bool(vb) if *vb == *b),
                DbPred::ExactNumOnly(k) => {
                    matches!(val, CellValue::Number(n) if (*n - *k).abs() <= 1e-12)
                }
                DbPred::TextPrefix(pref_lower) => match val {
                    CellValue::Text(s) => s.to_lowercase().starts_with(pref_lower),
                    _ => false,
                },
            }
        }
    }

    #[derive(Clone)]
    enum RowGate {
        ColPred(u16, DbPred),
        ComputedFormula(String, CellAddr),
    }

    let mut or_clauses: Vec<Vec<RowGate>> = Vec::new();
    for cr in (crit_rect.min_row + 1)..=crit_rect.max_row {
        let mut and_preds = Vec::new();
        let mut impossible_col = false;
        for &(cc, ref target) in &crit_cols {
            let crit_addr = CellAddr { row: cr, col: cc };
            let raw_f = crit_sheet
                .get(crit_addr)
                .and_then(|sc| sc.raw_formula.clone());
            let cv = crit_sheet.get_value(crit_addr);
            if cv.is_blank() && raw_f.is_none() {
                continue;
            }
            match target {
                CritColTarget::DbCol(db_c) => {
                    if cv.is_blank() {
                        continue;
                    }
                    let pred = match &cv {
                        CellValue::Bool(b) => DbPred::ExactBool(*b),
                        CellValue::Number(n) => DbPred::ExactNumOnly(*n),
                        CellValue::Error(e) => DbPred::Standard(CompiledPredicate::EqError(*e)),
                        CellValue::Text(s) => {
                            if s.is_empty() {
                                DbPred::Standard(CompiledPredicate::IsEmptyOrBlank)
                            } else if s.starts_with('>') || s.starts_with('<') || s.starts_with('=')
                            {
                                DbPred::Standard(CompiledPredicate::compile(&cv))
                            } else if s.contains('*') || s.contains('?') || s.contains('~') {
                                DbPred::Standard(CompiledPredicate::Wildcard(s.clone()))
                            } else if let Some(n) = fn_lookup_db_parse_num_or_date(s) {
                                DbPred::ExactNumOnly(n)
                            } else if s.eq_ignore_ascii_case("true") {
                                DbPred::ExactBool(true)
                            } else if s.eq_ignore_ascii_case("false") {
                                DbPred::ExactBool(false)
                            } else {
                                DbPred::TextPrefix(s.to_lowercase())
                            }
                        }
                        CellValue::Blank => unreachable!(),
                    };
                    and_preds.push(RowGate::ColPred(*db_c, pred));
                }
                CritColTarget::ComputedBlankHeader => {
                    if let Some(f_str) = raw_f {
                        and_preds.push(RowGate::ComputedFormula(f_str, crit_addr));
                    } else {
                        match cv {
                            CellValue::Bool(true) => {}
                            CellValue::Number(n) if n != 0.0 => {}
                            _ => impossible_col = true,
                        }
                    }
                }
                CritColTarget::UnmatchedHeader => {
                    impossible_col = true;
                }
            }
        }
        if !impossible_col {
            or_clauses.push(and_preds);
        }
    }

    let first_data_row = (db_rect.min_row + 1) as i64;
    let mut matched_rows = Vec::new();
    for r in (db_rect.min_row + 1)..=db_rect.max_row {
        let dr = (r as i64) - first_data_row;
        let row_ok = or_clauses.iter().any(|and_list| {
            and_list.iter().all(|gate| match gate {
                RowGate::ColPred(db_c, pred) => {
                    let v = db_sheet.get_value(CellAddr { row: r, col: *db_c });
                    pred.matches(&v)
                }
                RowGate::ComputedFormula(f_str, c_addr) => {
                    match eval_computed(f_str, *c_addr, dr) {
                        CellValue::Bool(b) => b,
                        CellValue::Number(n) => n != 0.0,
                        _ => false,
                    }
                }
            })
        });
        if row_ok {
            matched_rows.push(r);
        }
    }

    let t_col = match target_col {
        Some(c) => c,
        None => return CellValue::Number(matched_rows.len() as f64),
    };

    let mut nums = Vec::new();
    let mut non_blanks = Vec::new();
    for r in matched_rows {
        let v = db_sheet.get_value(CellAddr { row: r, col: t_col });
        if !v.is_blank() {
            non_blanks.push(v.clone());
        }
        if let CellValue::Number(n) = v {
            nums.push(n);
        }
    }

    let wrap = |res: Result<f64, CalcError>| match res {
        Ok(x) => CellValue::Number(normalize_excel_f64(x)),
        Err(e) => CellValue::Error(e),
    };

    match name {
        "DSUM" => wrap(Ok(nums.into_iter().sum())),
        "DAVERAGE" => {
            if nums.is_empty() {
                CellValue::Error(CalcError::DivZero)
            } else {
                let c = nums.len() as f64;
                wrap(Ok(nums.into_iter().sum::<f64>() / c))
            }
        }
        "DCOUNT" => CellValue::Number(nums.len() as f64),
        "DCOUNTA" => CellValue::Number(non_blanks.len() as f64),
        "DMIN" => CellValue::Number(if nums.is_empty() {
            0.0
        } else {
            nums.into_iter().fold(f64::INFINITY, f64::min)
        }),
        "DMAX" => CellValue::Number(if nums.is_empty() {
            0.0
        } else {
            nums.into_iter().fold(f64::NEG_INFINITY, f64::max)
        }),
        "DPRODUCT" => {
            if nums.is_empty() {
                CellValue::Number(0.0)
            } else {
                let p: f64 = nums.into_iter().product();
                if !p.is_finite() {
                    CellValue::Error(CalcError::Num)
                } else {
                    CellValue::Number(normalize_excel_f64(p))
                }
            }
        }
        "DGET" => {
            if non_blanks.is_empty() {
                CellValue::Error(CalcError::Value)
            } else if non_blanks.len() > 1 {
                CellValue::Error(CalcError::Num)
            } else {
                non_blanks
                    .into_iter()
                    .next()
                    .unwrap_or(CellValue::Error(CalcError::Value))
            }
        }
        "DVAR" => wrap(fn_variance(&nums, true)),
        "DVARP" => wrap(fn_variance(&nums, false)),
        "DSTDEV" => wrap(fn_variance(&nums, true).map(|v| v.sqrt())),
        "DSTDEVP" => wrap(fn_variance(&nums, false).map(|v| v.sqrt())),
        _ => CellValue::Error(CalcError::Name),
    }
}
