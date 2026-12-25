use crate::ast::{parse_formula, Expr, SheetQual};
use xlsx6_grid::{
    col_to_letters, AnchorAddr, CalcError, CellAddr, CellRect, SheetId, EXCEL_MAX_COLS,
    EXCEL_MAX_ROWS,
};

fn shift_anchor_relative(a: AnchorAddr, d_row: i64, d_col: i64) -> Option<AnchorAddr> {
    let nr = if a.lock_row {
        a.addr.row as i64
    } else {
        (a.addr.row as i64) + d_row
    };
    let nc = if a.lock_col {
        a.addr.col as i64
    } else {
        (a.addr.col as i64) + d_col
    };
    if nr < 1 || nr > EXCEL_MAX_ROWS as i64 || nc < 1 || nc > EXCEL_MAX_COLS as i64 {
        return None;
    }
    Some(AnchorAddr {
        addr: CellAddr {
            row: nr as u32,
            col: nc as u16,
        },
        lock_col: a.lock_col,
        lock_row: a.lock_row,
    })
}

pub fn translate_expr_copy(expr: &Expr, d_row: i64, d_col: i64) -> Expr {
    if d_row == 0 && d_col == 0 {
        return expr.clone();
    }
    match expr {
        Expr::Cell(q, a) => match shift_anchor_relative(*a, d_row, d_col) {
            Some(na) => Expr::Cell(q.clone(), na),
            None => Expr::ErrorLit(CalcError::Ref),
        },
        Expr::SpillRef(q, a) => match shift_anchor_relative(*a, d_row, d_col) {
            Some(na) => Expr::SpillRef(q.clone(), na),
            None => Expr::ErrorLit(CalcError::Ref),
        },
        Expr::Range(q, a1, a2) => match (
            shift_anchor_relative(*a1, d_row, d_col),
            shift_anchor_relative(*a2, d_row, d_col),
        ) {
            (Some(n1), Some(n2)) => Expr::Range(q.clone(), n1, n2),
            _ => Expr::ErrorLit(CalcError::Ref),
        },
        Expr::FullRowRange(q, r1, r2) => {
            let nr1 = (*r1 as i64) + d_row;
            let nr2 = (*r2 as i64) + d_row;
            if nr1 < 1 || nr1 > EXCEL_MAX_ROWS as i64 || nr2 < 1 || nr2 > EXCEL_MAX_ROWS as i64 {
                Expr::ErrorLit(CalcError::Ref)
            } else {
                Expr::FullRowRange(q.clone(), nr1 as u32, nr2 as u32)
            }
        }
        Expr::FullColRange(q, c1, c2) => {
            let nc1 = (*c1 as i64) + d_col;
            let nc2 = (*c2 as i64) + d_col;
            if nc1 < 1 || nc1 > EXCEL_MAX_COLS as i64 || nc2 < 1 || nc2 > EXCEL_MAX_COLS as i64 {
                Expr::ErrorLit(CalcError::Ref)
            } else {
                Expr::FullColRange(q.clone(), nc1 as u16, nc2 as u16)
            }
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| translate_expr_copy(e, d_row, d_col))
                        .collect()
                })
                .collect(),
        ),
        Expr::RefUnion(items) => Expr::RefUnion(
            items
                .iter()
                .map(|e| translate_expr_copy(e, d_row, d_col))
                .collect(),
        ),
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(translate_expr_copy(a, d_row, d_col)),
            Box::new(translate_expr_copy(b, d_row, d_col)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(translate_expr_copy(a, d_row, d_col)),
            Box::new(translate_expr_copy(b, d_row, d_col)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(translate_expr_copy(a, d_row, d_col))),
        Expr::ImplicitIntersect(a) => {
            Expr::ImplicitIntersect(Box::new(translate_expr_copy(a, d_row, d_col)))
        }
        Expr::UnaryNeg(a) => Expr::UnaryNeg(Box::new(translate_expr_copy(a, d_row, d_col))),
        Expr::UnaryPlus(a) => Expr::UnaryPlus(Box::new(translate_expr_copy(a, d_row, d_col))),
        Expr::Percent(a) => Expr::Percent(Box::new(translate_expr_copy(a, d_row, d_col))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(translate_expr_copy(a, d_row, d_col)),
            Box::new(translate_expr_copy(b, d_row, d_col)),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|e| translate_expr_copy(e, d_row, d_col))
                .collect(),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(translate_expr_copy(head, d_row, d_col)),
            args.iter()
                .map(|e| translate_expr_copy(e, d_row, d_col))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CutPasteSpec {
    pub src_sheet: SheetId,
    pub src_rect: CellRect,
    pub dst_sheet: SheetId,
    pub dst_top_left: CellAddr,
}

impl CutPasteSpec {
    pub fn delta(&self) -> (i64, i64) {
        (
            (self.dst_top_left.row as i64) - (self.src_rect.min_row as i64),
            (self.dst_top_left.col as i64) - (self.src_rect.min_col as i64),
        )
    }

    pub fn dst_rect(&self) -> Option<CellRect> {
        let (dr, dc) = self.delta();
        let max_r = (self.src_rect.max_row as i64) + dr;
        let max_c = (self.src_rect.max_col as i64) + dc;
        if max_r < 1 || max_r > EXCEL_MAX_ROWS as i64 || max_c < 1 || max_c > EXCEL_MAX_COLS as i64
        {
            return None;
        }
        Some(CellRect::from_addrs(
            self.dst_top_left,
            CellAddr {
                row: max_r as u32,
                col: max_c as u16,
            },
        ))
    }
}

fn retarget_qual(
    target_sheet: SheetId,
    formula_new_sheet: SheetId,
    was_explicitly_named: bool,
    sheet_name_of: &dyn Fn(SheetId) -> Option<String>,
) -> SheetQual {
    if target_sheet == formula_new_sheet && !was_explicitly_named {
        SheetQual::Local
    } else if let Some(name) = sheet_name_of(target_sheet) {
        SheetQual::Named(name)
    } else {
        SheetQual::Local
    }
}

fn shift_anchor_unconditional(a: AnchorAddr, dr: i64, dc: i64) -> Option<AnchorAddr> {
    let nr = (a.addr.row as i64) + dr;
    let nc = (a.addr.col as i64) + dc;
    if nr < 1 || nr > EXCEL_MAX_ROWS as i64 || nc < 1 || nc > EXCEL_MAX_COLS as i64 {
        return None;
    }
    Some(AnchorAddr {
        addr: CellAddr {
            row: nr as u32,
            col: nc as u16,
        },
        lock_col: a.lock_col,
        lock_row: a.lock_row,
    })
}

pub fn rewrite_expr_for_cut_paste(
    expr: &Expr,
    formula_orig_sheet: SheetId,
    formula_was_cut: bool,
    spec: &CutPasteSpec,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
    sheet_name_of: &dyn Fn(SheetId) -> Option<String>,
) -> Expr {
    let formula_new_sheet = if formula_was_cut {
        spec.dst_sheet
    } else {
        formula_orig_sheet
    };
    let (dr, dc) = spec.delta();
    let dst_rect_opt = spec.dst_rect();

    let resolve_q = |q: &SheetQual| -> Option<SheetId> {
        match q {
            SheetQual::Local => Some(formula_orig_sheet),
            SheetQual::Named(n) => resolve_sheet(n),
        }
    };

    match expr {
        Expr::Cell(q, a) => {
            let was_named = matches!(q, SheetQual::Named(_));
            if let Some(ref_sheet) = resolve_q(q) {
                if ref_sheet == spec.src_sheet && spec.src_rect.contains(a.addr) {
                    return match shift_anchor_unconditional(*a, dr, dc) {
                        Some(na) => Expr::Cell(
                            retarget_qual(
                                spec.dst_sheet,
                                formula_new_sheet,
                                was_named,
                                sheet_name_of,
                            ),
                            na,
                        ),
                        None => Expr::ErrorLit(CalcError::Ref),
                    };
                }
                if !formula_was_cut {
                    if let Some(dst_r) = dst_rect_opt {
                        if ref_sheet == spec.dst_sheet && dst_r.contains(a.addr) {
                            return Expr::ErrorLit(CalcError::Ref);
                        }
                    }
                }
                if formula_was_cut
                    && spec.src_sheet != spec.dst_sheet
                    && matches!(q, SheetQual::Local)
                {
                    return Expr::Cell(
                        retarget_qual(ref_sheet, formula_new_sheet, true, sheet_name_of),
                        *a,
                    );
                }
            }
            expr.clone()
        }
        Expr::SpillRef(q, a) => {
            let was_named = matches!(q, SheetQual::Named(_));
            if let Some(ref_sheet) = resolve_q(q) {
                if ref_sheet == spec.src_sheet && spec.src_rect.contains(a.addr) {
                    return match shift_anchor_unconditional(*a, dr, dc) {
                        Some(na) => Expr::SpillRef(
                            retarget_qual(
                                spec.dst_sheet,
                                formula_new_sheet,
                                was_named,
                                sheet_name_of,
                            ),
                            na,
                        ),
                        None => Expr::ErrorLit(CalcError::Ref),
                    };
                }
                if !formula_was_cut {
                    if let Some(dst_r) = dst_rect_opt {
                        if ref_sheet == spec.dst_sheet && dst_r.contains(a.addr) {
                            return Expr::ErrorLit(CalcError::Ref);
                        }
                    }
                }
                if formula_was_cut
                    && spec.src_sheet != spec.dst_sheet
                    && matches!(q, SheetQual::Local)
                {
                    return Expr::SpillRef(
                        retarget_qual(ref_sheet, formula_new_sheet, true, sheet_name_of),
                        *a,
                    );
                }
            }
            expr.clone()
        }
        Expr::Range(q, a1, a2) => {
            let was_named = matches!(q, SheetQual::Named(_));
            if let Some(ref_sheet) = resolve_q(q) {
                let r_rect = CellRect::from_addrs(a1.addr, a2.addr);
                let fully_in_cut = ref_sheet == spec.src_sheet
                    && r_rect.min_row >= spec.src_rect.min_row
                    && r_rect.max_row <= spec.src_rect.max_row
                    && r_rect.min_col >= spec.src_rect.min_col
                    && r_rect.max_col <= spec.src_rect.max_col;
                if fully_in_cut {
                    return match (
                        shift_anchor_unconditional(*a1, dr, dc),
                        shift_anchor_unconditional(*a2, dr, dc),
                    ) {
                        (Some(n1), Some(n2)) => Expr::Range(
                            retarget_qual(
                                spec.dst_sheet,
                                formula_new_sheet,
                                was_named,
                                sheet_name_of,
                            ),
                            n1,
                            n2,
                        ),
                        _ => Expr::ErrorLit(CalcError::Ref),
                    };
                }
                if !formula_was_cut {
                    if let Some(dst_r) = dst_rect_opt {
                        let fully_overwritten = ref_sheet == spec.dst_sheet
                            && r_rect.min_row >= dst_r.min_row
                            && r_rect.max_row <= dst_r.max_row
                            && r_rect.min_col >= dst_r.min_col
                            && r_rect.max_col <= dst_r.max_col;
                        if fully_overwritten {
                            return Expr::ErrorLit(CalcError::Ref);
                        }
                    }
                }
                if formula_was_cut
                    && spec.src_sheet != spec.dst_sheet
                    && matches!(q, SheetQual::Local)
                {
                    return Expr::Range(
                        retarget_qual(ref_sheet, formula_new_sheet, true, sheet_name_of),
                        *a1,
                        *a2,
                    );
                }
            }
            expr.clone()
        }
        Expr::FullRowRange(q, r1, r2) => {
            if formula_was_cut && spec.src_sheet != spec.dst_sheet && matches!(q, SheetQual::Local)
            {
                if let Some(ref_sheet) = resolve_q(q) {
                    return Expr::FullRowRange(
                        retarget_qual(ref_sheet, formula_new_sheet, true, sheet_name_of),
                        *r1,
                        *r2,
                    );
                }
            }
            expr.clone()
        }
        Expr::FullColRange(q, c1, c2) => {
            if formula_was_cut && spec.src_sheet != spec.dst_sheet && matches!(q, SheetQual::Local)
            {
                if let Some(ref_sheet) = resolve_q(q) {
                    return Expr::FullColRange(
                        retarget_qual(ref_sheet, formula_new_sheet, true, sheet_name_of),
                        *c1,
                        *c2,
                    );
                }
            }
            expr.clone()
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| {
                            rewrite_expr_for_cut_paste(
                                e,
                                formula_orig_sheet,
                                formula_was_cut,
                                spec,
                                resolve_sheet,
                                sheet_name_of,
                            )
                        })
                        .collect()
                })
                .collect(),
        ),
        Expr::RefUnion(items) => Expr::RefUnion(
            items
                .iter()
                .map(|e| {
                    rewrite_expr_for_cut_paste(
                        e,
                        formula_orig_sheet,
                        formula_was_cut,
                        spec,
                        resolve_sheet,
                        sheet_name_of,
                    )
                })
                .collect(),
        ),
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(rewrite_expr_for_cut_paste(
                a,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )),
            Box::new(rewrite_expr_for_cut_paste(
                b,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(rewrite_expr_for_cut_paste(
                a,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )),
            Box::new(rewrite_expr_for_cut_paste(
                b,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(rewrite_expr_for_cut_paste(
            a,
            formula_orig_sheet,
            formula_was_cut,
            spec,
            resolve_sheet,
            sheet_name_of,
        ))),
        Expr::ImplicitIntersect(a) => {
            Expr::ImplicitIntersect(Box::new(rewrite_expr_for_cut_paste(
                a,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )))
        }
        Expr::UnaryNeg(a) => Expr::UnaryNeg(Box::new(rewrite_expr_for_cut_paste(
            a,
            formula_orig_sheet,
            formula_was_cut,
            spec,
            resolve_sheet,
            sheet_name_of,
        ))),
        Expr::UnaryPlus(a) => Expr::UnaryPlus(Box::new(rewrite_expr_for_cut_paste(
            a,
            formula_orig_sheet,
            formula_was_cut,
            spec,
            resolve_sheet,
            sheet_name_of,
        ))),
        Expr::Percent(a) => Expr::Percent(Box::new(rewrite_expr_for_cut_paste(
            a,
            formula_orig_sheet,
            formula_was_cut,
            spec,
            resolve_sheet,
            sheet_name_of,
        ))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(rewrite_expr_for_cut_paste(
                a,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )),
            Box::new(rewrite_expr_for_cut_paste(
                b,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|e| {
                    rewrite_expr_for_cut_paste(
                        e,
                        formula_orig_sheet,
                        formula_was_cut,
                        spec,
                        resolve_sheet,
                        sheet_name_of,
                    )
                })
                .collect(),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(rewrite_expr_for_cut_paste(
                head,
                formula_orig_sheet,
                formula_was_cut,
                spec,
                resolve_sheet,
                sheet_name_of,
            )),
            args.iter()
                .map(|e| {
                    rewrite_expr_for_cut_paste(
                        e,
                        formula_orig_sheet,
                        formula_was_cut,
                        spec,
                        resolve_sheet,
                        sheet_name_of,
                    )
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

pub fn parse_r1c1_formula(raw_r1c1: &str, base: CellAddr) -> Result<Expr, CalcError> {
    let a1_converted = convert_r1c1_to_a1_string(raw_r1c1, base)?;
    parse_formula(&a1_converted)
}

pub fn convert_r1c1_to_a1_string(raw_r1c1: &str, base: CellAddr) -> Result<String, CalcError> {
    let trimmed = raw_r1c1.trim();
    let body = trimmed.strip_prefix('=').unwrap_or(trimmed);
    let chars: Vec<char> = body.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(body.len() + 16);
    let mut i = 0usize;

    while i < n {
        let ch = chars[i];
        if ch == '"' {
            out.push('"');
            i += 1;
            while i < n {
                out.push(chars[i]);
                if chars[i] == '"' {
                    if i + 1 < n && chars[i + 1] == '"' {
                        out.push('"');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if ch == '\'' {
            out.push('\'');
            i += 1;
            while i < n {
                out.push(chars[i]);
                if chars[i] == '\'' {
                    if i + 1 < n && chars[i + 1] == '\'' {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        let prev_is_ident = i > 0
            && (chars[i - 1].is_ascii_alphanumeric()
                || chars[i - 1] == '_'
                || chars[i - 1] == '.'
                || chars[i - 1] == '$');

        if !prev_is_ident && (ch == 'R' || ch == 'r' || ch == 'C' || ch == 'c') {
            let after_colon = i > 0 && chars[i - 1] == ':';
            if let Some((a1_tok, consumed)) =
                try_consume_r1c1_token(&chars[i..], base, after_colon)?
            {
                out.push_str(&a1_tok);
                i += consumed;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }

    Ok(out)
}

fn wrap_excel_row(base_row: u32, delta: i64) -> u32 {
    let max_r = EXCEL_MAX_ROWS as i64;
    (((base_row as i64 - 1 + delta).rem_euclid(max_r)) + 1) as u32
}

fn wrap_excel_col(base_col: u16, delta: i64) -> u16 {
    let max_c = EXCEL_MAX_COLS as i64;
    (((base_col as i64 - 1 + delta).rem_euclid(max_c)) + 1) as u16
}

fn parse_axis_coord(slice: &[char]) -> Result<(Option<(i64, bool)>, usize), CalcError> {
    if slice.is_empty() {
        return Ok((None, 0));
    }
    if slice[0] == '[' {
        let mut end = 1usize;
        while end < slice.len() && slice[end] != ']' {
            end += 1;
        }
        if end >= slice.len() {
            return Err(CalcError::Value);
        }
        let num_s: String = slice[1..end].iter().collect();
        let delta = num_s.trim().parse::<i64>().map_err(|_| CalcError::Value)?;
        Ok((Some((delta, false)), end + 1))
    } else if slice[0].is_ascii_digit() {
        let mut end = 0usize;
        while end < slice.len() && slice[end].is_ascii_digit() {
            end += 1;
        }
        let num_s: String = slice[..end].iter().collect();
        let abs_v = num_s.parse::<i64>().map_err(|_| CalcError::Value)?;
        Ok((Some((abs_v, true)), end))
    } else {
        Ok((None, 0))
    }
}

fn try_consume_r1c1_token(
    slice: &[char],
    base: CellAddr,
    after_colon: bool,
) -> Result<Option<(String, usize)>, CalcError> {
    if slice.is_empty() {
        return Ok(None);
    }
    let first = slice[0].to_ascii_uppercase();
    if first == 'R' {
        let (r_spec, c_after_r) = parse_axis_coord(&slice[1..])?;
        let mut idx = 1 + c_after_r;
        if idx < slice.len() && (slice[idx] == 'C' || slice[idx] == 'c') {
            let (c_spec, c_after_c) = parse_axis_coord(&slice[idx + 1..])?;
            idx += 1 + c_after_c;
            if idx < slice.len()
                && (slice[idx].is_ascii_alphanumeric() || slice[idx] == '_' || slice[idx] == '(')
            {
                return Ok(None);
            }
            let (row_num, lock_r) = match r_spec {
                Some((v, true)) => {
                    if v < 1 || v > EXCEL_MAX_ROWS as i64 {
                        return Err(CalcError::Ref);
                    }
                    (v as u32, true)
                }
                Some((d, false)) => (wrap_excel_row(base.row, d), false),
                None => (base.row, false),
            };
            let (col_num, lock_c) = match c_spec {
                Some((v, true)) => {
                    if v < 1 || v > EXCEL_MAX_COLS as i64 {
                        return Err(CalcError::Ref);
                    }
                    (v as u16, true)
                }
                Some((d, false)) => (wrap_excel_col(base.col, d), false),
                None => (base.col, false),
            };
            let c_str = col_to_letters(col_num);
            let tok = format!(
                "{}{}{}{}",
                if lock_c { "$" } else { "" },
                c_str,
                if lock_r { "$" } else { "" },
                row_num
            );
            return Ok(Some((tok, idx)));
        } else {
            if idx < slice.len()
                && (slice[idx].is_ascii_alphanumeric() || slice[idx] == '_' || slice[idx] == '(')
            {
                return Ok(None);
            }
            if r_spec.is_none() && (idx >= slice.len() || slice[idx] != ':') {
                let next_is_colon_prev = false;
                let _ = next_is_colon_prev;
            }
            let (row_num, lock_r) = match r_spec {
                Some((v, true)) => {
                    if v < 1 || v > EXCEL_MAX_ROWS as i64 {
                        return Err(CalcError::Ref);
                    }
                    (v as u32, true)
                }
                Some((d, false)) => (wrap_excel_row(base.row, d), false),
                None => {
                    if after_colon || (idx < slice.len() && slice[idx] == ':') {
                        (base.row, false)
                    } else {
                        return Ok(None);
                    }
                }
            };
            let r_str = format!("{}{}", if lock_r { "$" } else { "" }, row_num);
            if after_colon || (idx < slice.len() && slice[idx] == ':') {
                return Ok(Some((r_str, idx)));
            }
            return Ok(Some((format!("{}:{}", r_str, r_str), idx)));
        }
    } else if first == 'C' {
        let (c_spec, c_after) = parse_axis_coord(&slice[1..])?;
        let idx = 1 + c_after;
        if idx < slice.len()
            && (slice[idx].is_ascii_alphanumeric() || slice[idx] == '_' || slice[idx] == '(')
        {
            return Ok(None);
        }
        let (col_num, lock_c) = match c_spec {
            Some((v, true)) => {
                if v < 1 || v > EXCEL_MAX_COLS as i64 {
                    return Err(CalcError::Ref);
                }
                (v as u16, true)
            }
            Some((d, false)) => (wrap_excel_col(base.col, d), false),
            None => {
                if after_colon || (idx < slice.len() && slice[idx] == ':') {
                    (base.col, false)
                } else {
                    return Ok(None);
                }
            }
        };
        let c_let = format!(
            "{}{}",
            if lock_c { "$" } else { "" },
            col_to_letters(col_num)
        );
        if after_colon || (idx < slice.len() && slice[idx] == ':') {
            return Ok(Some((c_let, idx)));
        }
        return Ok(Some((format!("{}:{}", c_let, c_let), idx)));
    }
    Ok(None)
}
