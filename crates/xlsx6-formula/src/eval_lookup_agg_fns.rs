#![forbid(unsafe_code)]

use crate::{
    ast, coerce_bool, coerce_num, coerce_text, collect_numbers_from_args, eval_arg_scalar, eval_rt,
    fn_bond_regex, fn_cjk_ets_pivot, fn_fin_eng, fn_lookup_db, fn_math, fn_special_dist,
    format_excel_num, normalize_excel_f64, parse_formula, resolve_rect_arg, rt_to_grid,
    rt_to_scalar, try_materialize_sheet_rect, try_resolve_multi_rects, ArrayGrid,
    CompiledPredicate, Expr, LexicalEnv, QueryPlanContext, RtVal, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, SheetId, SparseSheet, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_lookup_agg_function(
    name: &str,
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
    date_1904: bool,
) -> CellValue {
    let eval_s = |idx: usize, plan: &mut QueryPlanContext| -> CellValue {
        match args.get(idx) {
            None | Some(Expr::Omitted) => CellValue::Blank,
            Some(e) => eval_arg_scalar(e, current_sheet, caller, wb, plan, env, depth),
        }
    };

    match name {
        "DURATION" | "MDURATION" => {
            if args.len() < 5 || args.len() > 6 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let sett = coerce_num(&eval_s(0, plan))?;
                let mat = coerce_num(&eval_s(1, plan))?;
                let coup = coerce_num(&eval_s(2, plan))?;
                let yld = coerce_num(&eval_s(3, plan))?;
                let freq = coerce_num(&eval_s(4, plan))?;
                let basis = if args.len() == 6 && !matches!(args[5], Expr::Omitted) {
                    coerce_num(&eval_s(5, plan))?
                } else {
                    0.0
                };
                fn_bond_regex::fn_duration_mduration(
                    sett,
                    mat,
                    coup,
                    yld,
                    freq,
                    basis,
                    name == "MDURATION",
                    date_1904,
                )
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "AMORLINC" => {
            if args.len() < 6 || args.len() > 7 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let cost = coerce_num(&eval_s(0, plan))?;
                let purch = coerce_num(&eval_s(1, plan))?;
                let fp = coerce_num(&eval_s(2, plan))?;
                let salv = coerce_num(&eval_s(3, plan))?;
                let per = coerce_num(&eval_s(4, plan))?;
                let rate = coerce_num(&eval_s(5, plan))?;
                let basis = if args.len() == 7 && !matches!(args[6], Expr::Omitted) {
                    coerce_num(&eval_s(6, plan))?
                } else {
                    0.0
                };
                fn_bond_regex::fn_amorlinc(cost, purch, fp, salv, per, rate, basis, date_1904)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "STANDARDIZE" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let xv = eval_s(0, plan);
            let mv = eval_s(1, plan);
            let sv = eval_s(2, plan);
            let res = (|| -> Result<f64, CalcError> {
                let (x, mean, sd) = (coerce_num(&xv)?, coerce_num(&mv)?, coerce_num(&sv)?);
                if sd <= 0.0 {
                    return Err(CalcError::Num);
                }
                Ok(normalize_excel_f64((x - mean) / sd))
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "SUBTOTAL" | "AGGREGATE" => {
            if args.len() < 2 || matches!(args[0], Expr::Omitted) {
                return CellValue::Error(CalcError::Value);
            }
            let fv = eval_s(0, plan);
            if fv.is_blank() {
                return CellValue::Error(CalcError::Value);
            }
            let f_code = match coerce_num(&fv) {
                Ok(n) => n.trunc() as i32,
                Err(e) => return CellValue::Error(e),
            };
            if name == "SUBTOTAL" {
                if !((1..=11).contains(&f_code) || (101..=111).contains(&f_code)) {
                    return CellValue::Error(CalcError::Value);
                }
                let ignore_hidden = (101..=111).contains(&f_code);
                let mut ranges = Vec::new();
                for a in &args[1..] {
                    match try_resolve_multi_rects(
                        a,
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        env,
                        depth + 1,
                    ) {
                        Some(Ok(rs)) => ranges.extend(rs),
                        Some(Err(e)) => return CellValue::Error(e),
                        None => return CellValue::Error(CalcError::Value),
                    }
                }
                fn_lookup_db::eval_subtotal_or_aggregate(
                    f_code,
                    true,
                    ignore_hidden,
                    true,
                    false,
                    &ranges,
                    &[],
                    None,
                )
            } else {
                if args.len() < 3 {
                    return CellValue::Error(CalcError::Value);
                }
                let ov = eval_s(1, plan);
                let opt = match coerce_num(&ov) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                };
                if !(0..=7).contains(&opt) {
                    return CellValue::Error(CalcError::Value);
                }
                let ignore_nested = opt <= 3;
                let ignore_hidden = matches!(opt, 1 | 3 | 5 | 7);
                let ignore_errors = matches!(opt, 2 | 3 | 6 | 7);
                let is_array_form = (14..=19).contains(&f_code);
                let data_end = if is_array_form {
                    args.len() - 1
                } else {
                    args.len()
                };
                if is_array_form && args.len() != 4 {
                    return CellValue::Error(CalcError::Value);
                }
                let mut ranges = Vec::new();
                let mut scalars = Vec::new();
                for a in &args[2..data_end] {
                    if let Some(m_res) =
                        try_resolve_multi_rects(a, current_sheet, caller, wb, plan, env, depth + 1)
                    {
                        match m_res {
                            Ok(rs) => ranges.extend(rs),
                            Err(e) => {
                                if !ignore_errors {
                                    return CellValue::Error(e);
                                }
                            }
                        }
                    } else if !is_array_form {
                        return CellValue::Error(CalcError::Value);
                    } else {
                        match eval_rt(a, current_sheet, caller, wb, plan, env, depth + 1) {
                            RtVal::Array(g) => scalars.extend(g.data),
                            other => scalars.push(rt_to_scalar(other)),
                        }
                    }
                }
                if !ignore_errors && !matches!(f_code, 2 | 3 | 102 | 103) {
                    for &(sh, r) in &ranges {
                        for (addr, cell) in
                            sh.iter_populated_in_rect(r.min_row, r.min_col, r.max_row, r.max_col)
                        {
                            if ignore_hidden
                                && (sh.is_row_hidden(addr.row) || sh.is_row_filter_hidden(addr.row))
                            {
                                continue;
                            }
                            if let CellValue::Error(e) = cell.value {
                                return CellValue::Error(e);
                            }
                        }
                    }
                    for sc in &scalars {
                        if let CellValue::Error(e) = sc {
                            return CellValue::Error(*e);
                        }
                    }
                }
                let k_opt = if is_array_form {
                    let kv = eval_s(args.len() - 1, plan);
                    if matches!(kv, CellValue::Error(_)) || matches!(kv, CellValue::Bool(_)) {
                        return CellValue::Error(CalcError::Value);
                    }
                    match coerce_num(&kv) {
                        Ok(k) => Some(k),
                        Err(_) => return CellValue::Error(CalcError::Value),
                    }
                } else {
                    None
                };
                fn_lookup_db::eval_subtotal_or_aggregate(
                    f_code,
                    ignore_nested,
                    ignore_hidden,
                    ignore_hidden,
                    ignore_errors,
                    &ranges,
                    &scalars,
                    k_opt,
                )
            }
        }
        "DSUM" | "DAVERAGE" | "DCOUNT" | "DCOUNTA" | "DMIN" | "DMAX" | "DGET" | "DPRODUCT"
        | "DVAR" | "DVARP" | "DSTDEV" | "DSTDEVP" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let (_, db_sh, db_r) =
                match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok(v) => v,
                    Err(_) => return CellValue::Error(CalcError::Value),
                };
            if let Ok((_, _, fr)) =
                resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1)
            {
                if fr.cell_area() > 1 {
                    return CellValue::Error(CalcError::Value);
                }
            }
            let field_v = match eval_rt(&args[1], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Omitted => CellValue::Blank,
                RtVal::Scalar(v) => v,
                RtVal::Array(g) => {
                    if g.data.len() != 1 {
                        return CellValue::Error(CalcError::Value);
                    }
                    g.top_left()
                }
                RtVal::Lambda(_) => return CellValue::Error(CalcError::Value),
            };
            let (cr_sid, cr_sh, cr_r) =
                match resolve_rect_arg(&args[2], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok(v) => v,
                    Err(_) => return CellValue::Error(CalcError::Value),
                };
            fn_lookup_db::eval_database_fn(
                name,
                db_sh,
                db_r,
                &field_v,
                cr_sh,
                cr_r,
                |raw_f, crit_addr, dr| {
                    if depth >= 48 {
                        return CellValue::Error(CalcError::Value);
                    }
                    match parse_formula(raw_f) {
                        Ok(parsed) => {
                            let shifted = ast::shift_expr_rows(&parsed, dr);
                            eval_arg_scalar(&shifted, cr_sid, crit_addr, wb, plan, env, depth + 1)
                        }
                        Err(e) => CellValue::Error(e),
                    }
                },
            )
        }
        "COUNTIF" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let (_, sheet, rect) =
                match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok(r) => r,
                    Err(e) => return CellValue::Error(e),
                };
            let crit_val = eval_s(1, plan);
            let pred = CompiledPredicate::compile_with_date_system(&crit_val, date_1904);
            if rect.min_col == rect.max_col {
                match plan.filter_aggregate(
                    None,
                    &[(sheet, rect.min_col, pred)],
                    rect.min_row,
                    rect.max_row,
                ) {
                    Ok((cnt, _)) => CellValue::Number(cnt as f64),
                    Err(e) => CellValue::Error(e),
                }
            } else {
                let mut cnt = 0u64;
                let mut pop_visited = 0u64;
                for (_, cell) in sheet.iter_populated_in_rect(
                    rect.min_row,
                    rect.min_col,
                    rect.max_row,
                    rect.max_col,
                ) {
                    if !cell.value.is_blank() {
                        pop_visited += 1;
                        if pred.matches(&cell.value) {
                            cnt += 1;
                        }
                    }
                }
                if pred.matches(&CellValue::Blank) {
                    cnt += rect.cell_area().saturating_sub(pop_visited);
                }
                CellValue::Number(cnt as f64)
            }
        }
        "SUMIF" | "AVERAGEIF" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let (_, c_sheet, c_rect) =
                match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok(r) => r,
                    Err(e) => return CellValue::Error(e),
                };
            let crit_val = eval_s(1, plan);
            let pred = CompiledPredicate::compile_with_date_system(&crit_val, date_1904);
            let (s_sheet, s_min_r, s_min_c) = if args.len() == 3
                && !matches!(args[2], Expr::Omitted)
            {
                match resolve_rect_arg(&args[2], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok((_, sh, sr)) => (sh, sr.min_row, sr.min_col),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                (c_sheet, c_rect.min_row, c_rect.min_col)
            };
            if c_rect.min_col == c_rect.max_col && s_min_r == c_rect.min_row {
                return match plan.filter_aggregate(
                    Some((s_sheet, s_min_c)),
                    &[(c_sheet, c_rect.min_col, pred)],
                    c_rect.min_row,
                    c_rect.max_row,
                ) {
                    Ok((cnt, sum)) => {
                        if !sum.is_finite() {
                            return CellValue::Error(CalcError::Num);
                        }
                        if name == "AVERAGEIF" {
                            if cnt == 0 {
                                CellValue::Error(CalcError::DivZero)
                            } else {
                                CellValue::Number(normalize_excel_f64(sum / (cnt as f64)))
                            }
                        } else {
                            CellValue::Number(normalize_excel_f64(sum))
                        }
                    }
                    Err(e) => CellValue::Error(e),
                };
            }
            let h = c_rect.max_row - c_rect.min_row + 1;
            let w = c_rect.max_col - c_rect.min_col + 1;
            let s_max_r = (s_min_r + h - 1).min(EXCEL_MAX_ROWS);
            let s_max_c = (s_min_c.saturating_add(w - 1)).min(EXCEL_MAX_COLS);
            let mut sum = 0.0f64;
            let mut cnt = 0u64;
            for (s_addr, s_cell) in
                s_sheet.iter_populated_in_rect(s_min_r, s_min_c, s_max_r, s_max_c)
            {
                if let CellValue::Number(n) = s_cell.value {
                    let dr = s_addr.row - s_min_r;
                    let dc = s_addr.col - s_min_c;
                    let cv = c_sheet.get_value(CellAddr {
                        row: c_rect.min_row + dr,
                        col: c_rect.min_col + dc,
                    });
                    if pred.matches(&cv) {
                        sum += n;
                        cnt += 1;
                    }
                }
            }
            if name == "AVERAGEIF" {
                if cnt == 0 {
                    CellValue::Error(CalcError::DivZero)
                } else {
                    CellValue::Number(normalize_excel_f64(sum / (cnt as f64)))
                }
            } else {
                CellValue::Number(normalize_excel_f64(sum))
            }
        }
        "COUNTIFS" => {
            if args.len() < 2 || args.len() % 2 != 0 {
                return CellValue::Error(CalcError::Value);
            }
            let mut rect_crits: Vec<(&SparseSheet, CellRect, CompiledPredicate)> =
                Vec::with_capacity(args.len() / 2);
            let mut dims: Option<(u32, u16)> = None;
            let mut all_single_col_aligned = true;
            let mut first_min_row = 0u32;

            for pair in args.chunks(2) {
                let (_, sh, rect) = match resolve_rect_arg(
                    &pair[0],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ) {
                    Ok(r) => r,
                    Err(e) => return CellValue::Error(e),
                };
                let h = rect.max_row - rect.min_row + 1;
                let w = rect.max_col - rect.min_col + 1;
                if let Some((ph, pw)) = dims {
                    if h != ph || w != pw {
                        return CellValue::Error(CalcError::Value);
                    }
                    if w != 1 || rect.min_row != first_min_row {
                        all_single_col_aligned = false;
                    }
                } else {
                    dims = Some((h, w));
                    first_min_row = rect.min_row;
                    if w != 1 {
                        all_single_col_aligned = false;
                    }
                }
                let cv = eval_arg_scalar(&pair[1], current_sheet, caller, wb, plan, env, depth);
                rect_crits.push((
                    sh,
                    rect,
                    CompiledPredicate::compile_with_date_system(&cv, date_1904),
                ));
            }

            let (h, w) = match dims {
                Some(d) => d,
                None => return CellValue::Error(CalcError::Value),
            };
            if all_single_col_aligned {
                let col_crits: Vec<(&SparseSheet, u16, CompiledPredicate)> = rect_crits
                    .into_iter()
                    .map(|(sh, r, p)| (sh, r.min_col, p))
                    .collect();
                return match plan.filter_aggregate(
                    None,
                    &col_crits,
                    first_min_row,
                    first_min_row + h - 1,
                ) {
                    Ok((cnt, _)) => CellValue::Number(cnt as f64),
                    Err(e) => CellValue::Error(e),
                };
            }

            let all_match_blank = rect_crits
                .iter()
                .all(|(_, _, p)| p.matches(&CellValue::Blank));
            let mut offsets = std::collections::BTreeSet::new();
            for &(sh, rect, _) in &rect_crits {
                for (addr, cell) in sh.iter_populated_in_rect(
                    rect.min_row,
                    rect.min_col,
                    rect.max_row,
                    rect.max_col,
                ) {
                    if !cell.value.is_blank() {
                        offsets.insert((addr.row - rect.min_row, addr.col - rect.min_col));
                    }
                }
            }
            let mut cnt = 0u64;
            for &(dr, dc) in &offsets {
                let ok = rect_crits.iter().all(|(sh, rect, pred)| {
                    pred.matches(&sh.get_value(CellAddr {
                        row: rect.min_row + dr,
                        col: rect.min_col + dc,
                    }))
                });
                if ok {
                    cnt += 1;
                }
            }
            if all_match_blank {
                let total_area = (h as u64) * (w as u64);
                cnt += total_area.saturating_sub(offsets.len() as u64);
            }
            CellValue::Number(cnt as f64)
        }
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => {
            if args.len() < 3 || args.len() % 2 == 0 {
                return CellValue::Error(CalcError::Value);
            }
            let (_, sum_sh, sum_rect) =
                match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok(r) => r,
                    Err(e) => return CellValue::Error(e),
                };
            let sum_h = sum_rect.max_row - sum_rect.min_row + 1;
            let sum_w = sum_rect.max_col - sum_rect.min_col + 1;
            let mut rect_crits: Vec<(&SparseSheet, CellRect, CompiledPredicate)> =
                Vec::with_capacity((args.len() - 1) / 2);
            let mut all_single_col_aligned = sum_w == 1;

            for pair in args[1..].chunks(2) {
                let (_, sh, rect) = match resolve_rect_arg(
                    &pair[0],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ) {
                    Ok(r) => r,
                    Err(e) => return CellValue::Error(e),
                };
                let h = rect.max_row - rect.min_row + 1;
                let w = rect.max_col - rect.min_col + 1;
                if h != sum_h || w != sum_w {
                    return CellValue::Error(CalcError::Value);
                }
                if w != 1 || rect.min_row != sum_rect.min_row {
                    all_single_col_aligned = false;
                }
                let cv = eval_arg_scalar(&pair[1], current_sheet, caller, wb, plan, env, depth);
                rect_crits.push((
                    sh,
                    rect,
                    CompiledPredicate::compile_with_date_system(&cv, date_1904),
                ));
            }

            if (name == "SUMIFS" || name == "AVERAGEIFS") && all_single_col_aligned {
                let col_crits: Vec<(&SparseSheet, u16, CompiledPredicate)> = rect_crits
                    .into_iter()
                    .map(|(sh, r, p)| (sh, r.min_col, p))
                    .collect();
                return match plan.filter_aggregate(
                    Some((sum_sh, sum_rect.min_col)),
                    &col_crits,
                    sum_rect.min_row,
                    sum_rect.max_row,
                ) {
                    Ok((cnt, sum)) => {
                        if name == "AVERAGEIFS" {
                            if cnt == 0 {
                                CellValue::Error(CalcError::DivZero)
                            } else {
                                CellValue::Number(normalize_excel_f64(sum / (cnt as f64)))
                            }
                        } else {
                            CellValue::Number(normalize_excel_f64(sum))
                        }
                    }
                    Err(e) => CellValue::Error(e),
                };
            }

            let mut vals = Vec::new();
            for (s_addr, s_cell) in sum_sh.iter_populated_in_rect(
                sum_rect.min_row,
                sum_rect.min_col,
                sum_rect.max_row,
                sum_rect.max_col,
            ) {
                let dr = s_addr.row - sum_rect.min_row;
                let dc = s_addr.col - sum_rect.min_col;
                let ok = rect_crits.iter().all(|(sh, rect, pred)| {
                    pred.matches(&sh.get_value(CellAddr {
                        row: rect.min_row + dr,
                        col: rect.min_col + dc,
                    }))
                });
                if ok {
                    match s_cell.value {
                        CellValue::Number(n) => vals.push(n),
                        CellValue::Error(e) => return CellValue::Error(e),
                        _ => {}
                    }
                }
            }
            match name {
                "SUMIFS" => CellValue::Number(normalize_excel_f64(vals.into_iter().sum())),
                "AVERAGEIFS" => {
                    if vals.is_empty() {
                        CellValue::Error(CalcError::DivZero)
                    } else {
                        let c = vals.len() as f64;
                        CellValue::Number(normalize_excel_f64(vals.into_iter().sum::<f64>() / c))
                    }
                }
                "MAXIFS" => CellValue::Number(if vals.is_empty() {
                    0.0
                } else {
                    vals.into_iter().fold(f64::NEG_INFINITY, f64::max)
                }),
                _ => CellValue::Number(if vals.is_empty() {
                    0.0
                } else {
                    vals.into_iter().fold(f64::INFINITY, f64::min)
                }),
            }
        }
        "MATCH" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let needle = match eval_s(0, plan) {
                CellValue::Blank => CellValue::Number(0.0),
                other => other,
            };
            if let CellValue::Error(e) = needle {
                return CellValue::Error(e);
            }
            let match_type = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let mv = eval_s(2, plan);
                match coerce_num(&mv) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                1
            };
            if let Ok((sid, sheet, rect)) =
                resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1)
            {
                let has_wild = matches!(&needle, CellValue::Text(s) if s.contains('*') || s.contains('?') || s.contains('~'));
                if rect.min_col == rect.max_col && match_type == 0 && !has_wild {
                    return match plan.probe_exact_col_match(
                        sid,
                        sheet,
                        rect.min_col,
                        rect.min_row,
                        rect.max_row,
                        &needle,
                    ) {
                        Ok(found_row) => CellValue::Number((found_row - rect.min_row + 1) as f64),
                        Err(e) => CellValue::Error(e),
                    };
                }
                let mut clamped = rect;
                if clamped.min_col == clamped.max_col && clamped.max_row == EXCEL_MAX_ROWS {
                    let cap = (sheet.extent().map(|e| e.max_row).unwrap_or(1) + 1)
                        .max(clamped.min_row)
                        .min(EXCEL_MAX_ROWS);
                    clamped.max_row = cap;
                } else if clamped.min_row == clamped.max_row && clamped.max_col == EXCEL_MAX_COLS {
                    let cap = (sheet.extent().map(|e| e.max_col).unwrap_or(1) + 1)
                        .max(clamped.min_col)
                        .min(EXCEL_MAX_COLS);
                    clamped.max_col = cap;
                }
                let grid = match try_materialize_sheet_rect(sheet, clamped) {
                    Ok(g) => g,
                    Err(e) => return CellValue::Error(e),
                };
                if grid.rows != 1 && grid.cols != 1 {
                    return CellValue::Error(CalcError::NotAvailable);
                }
                let mm = match match_type.cmp(&0) {
                    std::cmp::Ordering::Equal => {
                        if has_wild {
                            2
                        } else {
                            0
                        }
                    }
                    std::cmp::Ordering::Greater => -1,
                    std::cmp::Ordering::Less => 1,
                };
                match fn_lookup_db::fn_xmatch_index_ext(&needle, &grid.data, mm, 1, match_type > 0)
                {
                    Ok(i) => CellValue::Number((i + 1) as f64),
                    Err(e) => CellValue::Error(e),
                }
            } else {
                match rt_to_grid(eval_rt(
                    &args[1],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                )) {
                    Ok(g) if g.rows == 1 || g.cols == 1 => {
                        let mm = match match_type.cmp(&0) {
                            std::cmp::Ordering::Equal => 0,
                            std::cmp::Ordering::Greater => -1,
                            std::cmp::Ordering::Less => 1,
                        };
                        match fn_lookup_db::fn_xmatch_index_ext(
                            &needle,
                            &g.data,
                            mm,
                            1,
                            match_type > 0,
                        ) {
                            Ok(i) => CellValue::Number((i + 1) as f64),
                            Err(e) => CellValue::Error(e),
                        }
                    }
                    Ok(_) => CellValue::Error(CalcError::NotAvailable),
                    Err(e) => CellValue::Error(e),
                }
            }
        }
        "INDEX" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let r_off = match args.get(1) {
                None | Some(Expr::Omitted) => 0u32,
                Some(_) => {
                    let rv = eval_s(1, plan);
                    match coerce_num(&rv) {
                        Ok(n) if n >= 0.0 => n.trunc() as u32,
                        Ok(_) => return CellValue::Error(CalcError::Value),
                        Err(e) => return CellValue::Error(e),
                    }
                }
            };
            let c_off = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let cv = eval_s(2, plan);
                match coerce_num(&cv) {
                    Ok(n) if n >= 0.0 => n.trunc() as u16,
                    Ok(_) => return CellValue::Error(CalcError::Value),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                1
            };
            if let Ok((_, sheet, rect)) =
                resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                let (tr, tc) = if rect.min_row == rect.max_row && args.len() == 2 {
                    (rect.min_row, rect.min_col + (r_off.max(1) as u16) - 1)
                } else {
                    (
                        rect.min_row + r_off.max(1) - 1,
                        rect.min_col + c_off.max(1) - 1,
                    )
                };
                if tr > rect.max_row || tc > rect.max_col {
                    return CellValue::Error(CalcError::Ref);
                }
                sheet.get_value(CellAddr { row: tr, col: tc })
            } else {
                match rt_to_grid(eval_rt(
                    &args[0],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                )) {
                    Ok(g) => {
                        let (tr, tc) = if g.rows == 1 && args.len() == 2 {
                            (0u32, (r_off.max(1) as u16) - 1)
                        } else {
                            (r_off.max(1) - 1, c_off.max(1) - 1)
                        };
                        if tr >= g.rows || tc >= g.cols {
                            CellValue::Error(CalcError::Ref)
                        } else {
                            g.get(tr, tc).clone()
                        }
                    }
                    Err(e) => CellValue::Error(e),
                }
            }
        }
        "VLOOKUP" | "HLOOKUP" => {
            if args.len() < 3 || args.len() > 4 {
                return CellValue::Error(CalcError::Value);
            }
            let needle = match eval_s(0, plan) {
                CellValue::Blank => CellValue::Number(0.0),
                other => other,
            };
            if let CellValue::Error(e) = needle {
                return CellValue::Error(e);
            }
            let iv = eval_s(2, plan);
            let idx_num = match coerce_num(&iv) {
                Ok(n) if n.is_finite() && n >= 1.0 => {
                    if n > (EXCEL_MAX_ROWS as f64) * 2.0 {
                        return CellValue::Error(CalcError::Ref);
                    }
                    n.trunc() as usize
                }
                Ok(_) => return CellValue::Error(CalcError::Value),
                Err(e) => return CellValue::Error(e),
            };
            let approx = if args.len() == 4 && !matches!(args[3], Expr::Omitted) {
                let av = eval_s(3, plan);
                match coerce_bool(&av) {
                    Ok(b) => b,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                true
            };
            let has_wild = !approx
                && matches!(&needle, CellValue::Text(s) if s.contains('*') || s.contains('?') || s.contains('~'));

            if name == "VLOOKUP" && !approx && !has_wild {
                if let Ok((sid, sheet, rect)) =
                    resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1)
                {
                    let target_col_usize = match (rect.min_col as usize).checked_add(idx_num - 1) {
                        Some(tc) if tc <= (rect.max_col as usize) => tc,
                        _ => return CellValue::Error(CalcError::Ref),
                    };
                    let target_col = target_col_usize as u16;
                    return match plan.probe_exact_col_match(
                        sid,
                        sheet,
                        rect.min_col,
                        rect.min_row,
                        rect.max_row,
                        &needle,
                    ) {
                        Ok(found_row) => match sheet.get_value(CellAddr {
                            row: found_row,
                            col: target_col,
                        }) {
                            CellValue::Blank => CellValue::Number(0.0),
                            other => other,
                        },
                        Err(e) => CellValue::Error(e),
                    };
                }
            }

            let grid = if let Ok((_, sheet, mut rect)) =
                resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1)
            {
                if rect.max_row == EXCEL_MAX_ROWS {
                    let cap = (sheet.extent().map(|e| e.max_row).unwrap_or(1) + 1)
                        .max(rect.min_row)
                        .min(EXCEL_MAX_ROWS);
                    rect.max_row = cap;
                }
                if rect.max_col == EXCEL_MAX_COLS {
                    let cap = (sheet.extent().map(|e| e.max_col).unwrap_or(1) + 1)
                        .max(rect.min_col)
                        .min(EXCEL_MAX_COLS);
                    rect.max_col = cap;
                }
                match try_materialize_sheet_rect(sheet, rect) {
                    Ok(g) => g,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                match eval_rt(&args[1], current_sheet, caller, wb, plan, env, depth + 1) {
                    RtVal::Array(g) => g,
                    RtVal::Scalar(CellValue::Error(e)) => return CellValue::Error(e),
                    RtVal::Scalar(CellValue::Text(_)) | RtVal::Scalar(CellValue::Blank) => {
                        return CellValue::Error(CalcError::Value);
                    }
                    RtVal::Scalar(_) => return CellValue::Error(CalcError::NotAvailable),
                    _ => return CellValue::Error(CalcError::Value),
                }
            };
            let mm = if !approx {
                if has_wild {
                    2
                } else {
                    0
                }
            } else {
                -1
            };
            if name == "VLOOKUP" {
                if idx_num > grid.cols as usize {
                    return CellValue::Error(CalcError::Ref);
                }
                let col0: Vec<CellValue> = (0..grid.rows).map(|r| grid.get(r, 0).clone()).collect();
                match fn_lookup_db::fn_xmatch_index_ext(&needle, &col0, mm, 1, approx) {
                    Ok(r) => match grid.get(r as u32, (idx_num - 1) as u16).clone() {
                        CellValue::Blank => CellValue::Number(0.0),
                        other => other,
                    },
                    Err(e) => CellValue::Error(e),
                }
            } else {
                if idx_num > grid.rows as usize {
                    return CellValue::Error(CalcError::Ref);
                }
                let row0: Vec<CellValue> = (0..grid.cols).map(|c| grid.get(0, c).clone()).collect();
                match fn_lookup_db::fn_xmatch_index_ext(&needle, &row0, mm, 1, approx) {
                    Ok(c) => match grid.get((idx_num - 1) as u32, c as u16).clone() {
                        CellValue::Blank => CellValue::Number(0.0),
                        other => other,
                    },
                    Err(e) => CellValue::Error(e),
                }
            }
        }
        "LOOKUP" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let needle = match eval_s(0, plan) {
                CellValue::Blank => CellValue::Number(0.0),
                other => other,
            };
            if let CellValue::Error(e) = needle {
                return CellValue::Error(e);
            }
            let clamp_eval =
                |e: &Expr, plan: &mut QueryPlanContext| -> Result<ArrayGrid, CalcError> {
                    if let Ok((_, sh, mut r)) =
                        resolve_rect_arg(e, current_sheet, caller, wb, plan, env, depth + 1)
                    {
                        if r.max_row == EXCEL_MAX_ROWS {
                            r.max_row = (sh.extent().map(|x| x.max_row).unwrap_or(1) + 1)
                                .max(r.min_row)
                                .min(EXCEL_MAX_ROWS);
                        }
                        if r.max_col == EXCEL_MAX_COLS {
                            r.max_col = (sh.extent().map(|x| x.max_col).unwrap_or(1) + 1)
                                .max(r.min_col)
                                .min(EXCEL_MAX_COLS);
                        }
                        try_materialize_sheet_rect(sh, r)
                    } else {
                        rt_to_grid(eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1))
                    }
                };
            let g1 = match clamp_eval(&args[1], plan) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            let norm_blank = |v: CellValue| match v {
                CellValue::Blank => CellValue::Number(0.0),
                other => other,
            };
            if args.len() == 3 {
                let g2 = match clamp_eval(&args[2], plan) {
                    Ok(g) => g,
                    Err(e) => return CellValue::Error(e),
                };
                match fn_lookup_db::fn_xmatch_index_ext(&needle, &g1.data, -1, 1, true) {
                    Ok(i) => g2
                        .data
                        .get(i)
                        .cloned()
                        .map(norm_blank)
                        .unwrap_or(CellValue::Error(CalcError::NotAvailable)),
                    Err(e) => CellValue::Error(e),
                }
            } else if g1.rows >= (g1.cols as u32) {
                let col0: Vec<CellValue> = (0..g1.rows).map(|r| g1.get(r, 0).clone()).collect();
                match fn_lookup_db::fn_xmatch_index_ext(&needle, &col0, -1, 1, true) {
                    Ok(r) => norm_blank(g1.get(r as u32, g1.cols - 1).clone()),
                    Err(e) => CellValue::Error(e),
                }
            } else {
                let row0: Vec<CellValue> = (0..g1.cols).map(|c| g1.get(0, c).clone()).collect();
                match fn_lookup_db::fn_xmatch_index_ext(&needle, &row0, -1, 1, true) {
                    Ok(c) => norm_blank(g1.get(g1.rows - 1, c as u16).clone()),
                    Err(e) => CellValue::Error(e),
                }
            }
        }
        "SUMPRODUCT" => {
            if args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let mut grids = Vec::with_capacity(args.len());
            for arg in args {
                match rt_to_grid(eval_rt(
                    arg,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                )) {
                    Ok(g) => grids.push(g),
                    Err(e) => return CellValue::Error(e),
                }
            }
            let (r0, c0) = (grids[0].rows, grids[0].cols);
            if grids.iter().any(|g| g.rows != r0 || g.cols != c0) {
                return CellValue::Error(CalcError::Value);
            }
            let mut total = 0.0f64;
            for idx in 0..grids[0].data.len() {
                let mut prod = 1.0f64;
                for g in &grids {
                    match &g.data[idx] {
                        CellValue::Number(n) => prod *= *n,
                        CellValue::Error(e) => return CellValue::Error(*e),
                        _ => prod = 0.0,
                    }
                }
                total += prod;
            }
            if !total.is_finite() {
                CellValue::Error(CalcError::Num)
            } else {
                CellValue::Number(normalize_excel_f64(total))
            }
        }
        "BITAND" | "BITOR" | "BITXOR" | "BITLSHIFT" | "BITRSHIFT" => {
            let mut nums = Vec::with_capacity(args.len());
            for i in 0..args.len() {
                let v = eval_s(i, plan);
                match coerce_num(&v) {
                    Ok(n) => nums.push(n),
                    Err(e) => return CellValue::Error(e),
                }
            }
            match fn_fin_eng::eval_bitwise(name, &nums) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "BASE" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let nv = eval_s(0, plan);
            let rv = eval_s(1, plan);
            let mv_opt = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                Some(eval_s(2, plan))
            } else {
                None
            };
            let res = (|| {
                let n_f = coerce_num(&nv)?;
                let r_f = coerce_num(&rv)?;
                let ml = match mv_opt {
                    Some(mv) => Some(coerce_num(&mv)?),
                    None => None,
                };
                fn_fin_eng::fn_base(n_f, r_f, ml)
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "DECIMAL" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let rv = eval_s(1, plan);
            let res = (|| fn_fin_eng::fn_decimal(&coerce_text(&tv)?, coerce_num(&rv)?))();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "DEC2BIN" | "DEC2OCT" | "DEC2HEX" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            if matches!(args[0], Expr::Omitted) {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let nv = eval_s(0, plan);
            if let CellValue::Error(e) = nv {
                return CellValue::Error(e);
            }
            if matches!(nv, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let pl = if args.len() == 2 {
                if matches!(args[1], Expr::Omitted) {
                    return CellValue::Error(CalcError::NotAvailable);
                }
                let pv = eval_s(1, plan);
                if let CellValue::Error(e) = pv {
                    return CellValue::Error(e);
                }
                if matches!(pv, CellValue::Bool(_)) {
                    return CellValue::Error(CalcError::Value);
                }
                match coerce_num(&pv) {
                    Ok(p) => Some(p),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                None
            };
            let (radix, bits) = match name {
                "DEC2BIN" => (2, 10),
                "DEC2OCT" => (8, 30),
                _ => (16, 40),
            };
            match coerce_num(&nv).and_then(|n| fn_fin_eng::dec_to_twos_radix(n, radix, bits, pl)) {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "BIN2DEC" | "OCT2DEC" | "HEX2DEC" => {
            if args.len() != 1 || matches!(args[0], Expr::Omitted) {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            if matches!(tv, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let (radix, bits) = match name {
                "BIN2DEC" => (2, 10),
                "OCT2DEC" => (8, 30),
                _ => (16, 40),
            };
            match coerce_text(&tv).and_then(|s| fn_fin_eng::twos_radix_to_dec(&s, radix, 10, bits))
            {
                Ok(n) => CellValue::Number(n),
                Err(e) => CellValue::Error(e),
            }
        }
        "BIN2HEX" | "BIN2OCT" | "OCT2BIN" | "OCT2HEX" | "HEX2BIN" | "HEX2OCT" => {
            if args.is_empty() || args.len() > 2 || matches!(args[0], Expr::Omitted) {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            if matches!(tv, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let pl = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                let pv = eval_s(1, plan);
                if matches!(pv, CellValue::Bool(_)) {
                    return CellValue::Error(CalcError::Value);
                }
                match coerce_num(&pv) {
                    Ok(p) => Some(p),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                None
            };
            let (in_r, in_b) = if name.starts_with("BIN") {
                (2, 10)
            } else if name.starts_with("OCT") {
                (8, 30)
            } else {
                (16, 40)
            };
            let (out_r, out_b) = if name.ends_with("BIN") {
                (2, 10)
            } else if name.ends_with("OCT") {
                (8, 30)
            } else {
                (16, 40)
            };
            let res = (if tv.is_blank() {
                Ok("0".to_owned())
            } else {
                coerce_text(&tv)
            })
            .and_then(|s| fn_fin_eng::twos_radix_to_dec(&s, in_r, 10, in_b))
            .and_then(|d| fn_fin_eng::dec_to_twos_radix(d, out_r, out_b, pl));
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "DELTA" | "GESTEP" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            if matches!(v0, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let a = match coerce_num(&v0) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let b = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                let v1 = eval_s(1, plan);
                if matches!(v1, CellValue::Bool(_)) {
                    return CellValue::Error(CalcError::Value);
                }
                match coerce_num(&v1) {
                    Ok(n) => n,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0.0
            };
            let cond = if name == "DELTA" { a == b } else { a >= b };
            CellValue::Number(if cond { 1.0 } else { 0.0 })
        }
        "ERF" | "ERF.PRECISE" | "ERFC" | "ERFC.PRECISE" => {
            if args.is_empty() || args.len() > 2 || (name != "ERF" && args.len() != 1) {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            if matches!(v0, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let lo = match coerce_num(&v0) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            if name == "ERF" && args.len() == 2 {
                let v1 = eval_s(1, plan);
                match coerce_num(&v1) {
                    Ok(hi) => CellValue::Number(normalize_excel_f64(
                        fn_special_dist::erf_exact(hi) - fn_special_dist::erf_exact(lo),
                    )),
                    Err(e) => CellValue::Error(e),
                }
            } else if name.starts_with("ERFC") {
                CellValue::Number(normalize_excel_f64(fn_special_dist::erfc_exact(lo)))
            } else {
                CellValue::Number(normalize_excel_f64(fn_special_dist::erf_exact(lo)))
            }
        }
        "COMPLEX" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let rv = eval_s(0, plan);
            let iv = eval_s(1, plan);
            let suffix = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let sv = eval_s(2, plan);
                if matches!(sv, CellValue::Bool(_)) {
                    return CellValue::Error(CalcError::Value);
                }
                match coerce_text(&sv) {
                    Ok(s) if s.is_empty() => "i".to_owned(),
                    Ok(s) if s == "i" || s == "j" => s,
                    Ok(_) => return CellValue::Error(CalcError::Value),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                "i".to_owned()
            };
            match (coerce_num(&rv), coerce_num(&iv)) {
                (Ok(re), Ok(im)) => {
                    if im == 0.0 {
                        CellValue::Text(format_excel_num(re))
                    } else if re == 0.0 {
                        if (im - 1.0).abs() < 1e-12 {
                            CellValue::Text(suffix)
                        } else if (im + 1.0).abs() < 1e-12 {
                            CellValue::Text(format!("-{}", suffix))
                        } else {
                            CellValue::Text(format!("{}{}", format_excel_num(im), suffix))
                        }
                    } else {
                        let sign = if im > 0.0 { "+" } else { "-" };
                        let im_abs = im.abs();
                        let im_str = if (im_abs - 1.0).abs() < 1e-12 {
                            String::new()
                        } else {
                            format_excel_num(im_abs)
                        };
                        CellValue::Text(format!(
                            "{}{}{}{}",
                            format_excel_num(re),
                            sign,
                            im_str,
                            suffix
                        ))
                    }
                }
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        "IMREAL" | "IMAGINARY" | "IMABS" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v).and_then(|s| fn_fin_eng::parse_complex_str(&s)) {
                Ok((re, im)) => CellValue::Number(normalize_excel_f64(match name {
                    "IMREAL" => re,
                    "IMAGINARY" => im,
                    _ => re.hypot(im),
                })),
                Err(e) => CellValue::Error(e),
            }
        }
        "IMARGUMENT" | "IMCONJUGATE" | "IMSIN" | "IMCOS" | "IMTAN" | "IMCOT" | "IMSEC"
        | "IMCSC" | "IMSINH" | "IMCOSH" | "IMSECH" | "IMCSCH" | "IMEXP" | "IMLN" | "IMLOG10"
        | "IMLOG2" | "IMSQRT" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v).and_then(|s| fn_fin_eng::eval_unary_complex(name, &s)) {
                Ok(cv) => cv,
                Err(e) => CellValue::Error(e),
            }
        }
        "IMSUB" | "IMDIV" | "IMPOWER" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let res = (|| -> Result<CellValue, CalcError> {
                let s0 = if v0.is_blank() {
                    "0".to_owned()
                } else {
                    coerce_text(&v0)?
                };
                let suf = if s0.trim().ends_with('j') { "j" } else { "i" };
                let a = fn_fin_eng::parse_complex_str(&s0)?;
                if name == "IMPOWER" {
                    let p = coerce_num(&v1)?;
                    let r = a.0.hypot(a.1);
                    if r == 0.0 && p <= 0.0 {
                        return Err(CalcError::Num);
                    }
                    let rp = r.powf(p);
                    let th = a.1.atan2(a.0) * p;
                    return Ok(CellValue::Text(fn_fin_eng::format_complex_num(
                        rp * th.cos(),
                        rp * th.sin(),
                        suf,
                    )));
                }
                let s1 = if v1.is_blank() {
                    "0".to_owned()
                } else {
                    coerce_text(&v1)?
                };
                let suf2 = if s1.trim().ends_with('j') { "j" } else { "i" };
                if s0.trim().ends_with(['i', 'j']) && s1.trim().ends_with(['i', 'j']) && suf != suf2
                {
                    return Err(CalcError::Value);
                }
                let b = fn_fin_eng::parse_complex_str(&s1)?;
                let (re, im) = if name == "IMSUB" {
                    (a.0 - b.0, a.1 - b.1)
                } else {
                    fn_fin_eng::c_div(a, b)?
                };
                Ok(CellValue::Text(fn_fin_eng::format_complex_num(
                    re,
                    im,
                    if s0.trim().ends_with(['i', 'j']) {
                        suf
                    } else {
                        suf2
                    },
                )))
            })();
            match res {
                Ok(cv) => cv,
                Err(e) => CellValue::Error(e),
            }
        }
        "IMSUM" | "IMPRODUCT" => {
            if args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let mut acc = if name == "IMSUM" {
                (0.0, 0.0)
            } else {
                (1.0, 0.0)
            };
            let mut suffix = "i";
            for a in args {
                let g =
                    match rt_to_grid(eval_rt(a, current_sheet, caller, wb, plan, env, depth + 1)) {
                        Ok(g) => g,
                        Err(e) => return CellValue::Error(e),
                    };
                let is_single_scalar = g.data.len() == 1
                    && try_resolve_multi_rects(a, current_sheet, caller, wb, plan, env, depth + 1)
                        .map_or(true, |r| {
                            r.map_or(true, |v| v.len() == 1 && v[0].1.cell_area() == 1)
                        });
                for cell in &g.data {
                    if cell.is_blank() {
                        if name == "IMPRODUCT" && is_single_scalar {
                            acc = (0.0, 0.0);
                        }
                        continue;
                    }
                    let st = match coerce_text(cell) {
                        Ok(s) => s,
                        Err(e) => return CellValue::Error(e),
                    };
                    if st.trim().ends_with('j') {
                        suffix = "j";
                    }
                    let z = match fn_fin_eng::parse_complex_str(&st) {
                        Ok(v) => v,
                        Err(e) => return CellValue::Error(e),
                    };
                    if name == "IMSUM" {
                        acc = (acc.0 + z.0, acc.1 + z.1);
                    } else {
                        acc = fn_fin_eng::c_mul(acc, z);
                    }
                }
            }
            CellValue::Text(fn_fin_eng::format_complex_num(acc.0, acc.1, suffix))
        }
        "CONVERT" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let vv = eval_s(0, plan);
            let fv = eval_s(1, plan);
            let tv = eval_s(2, plan);
            let res = (|| {
                fn_fin_eng::fn_convert(coerce_num(&vv)?, &coerce_text(&fv)?, &coerce_text(&tv)?)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "PMT" | "FV" | "PV" | "NPER" => {
            if args.len() < 3 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let get_n =
                |i: usize, def: f64, plan: &mut QueryPlanContext| -> Result<f64, CalcError> {
                    match args.get(i) {
                        None | Some(Expr::Omitted) => Ok(def),
                        Some(e) => coerce_num(&eval_arg_scalar(
                            e,
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            env,
                            depth,
                        )),
                    }
                };
            let res = (|| {
                let a0 = get_n(0, 0.0, plan)?;
                let a1 = get_n(1, 0.0, plan)?;
                let a2 = get_n(2, 0.0, plan)?;
                let a3 = get_n(3, 0.0, plan)?;
                let a4 = get_n(4, 0.0, plan)?;
                match name {
                    "PMT" => fn_fin_eng::fn_pmt(a0, a1, a2, a3, a4),
                    "FV" => fn_fin_eng::fn_fv(a0, a1, a2, a3, a4),
                    "PV" => fn_fin_eng::fn_pv(a0, a1, a2, a3, a4),
                    _ => fn_fin_eng::fn_nper(a0, a1, a2, a3, a4),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "IPMT" | "PPMT" | "RATE" => {
            let min_a = if name == "RATE" { 3 } else { 4 };
            if args.len() < min_a || args.len() > 6 {
                return CellValue::Error(CalcError::Value);
            }
            let mut vals = [0.0f64; 6];
            if name == "RATE" {
                vals[5] = 0.1;
            }
            for i in 0..args.len() {
                if !matches!(args[i], Expr::Omitted) {
                    let v = eval_s(i, plan);
                    match coerce_num(&v) {
                        Ok(n) => vals[i] = n,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            }
            let res = match name {
                "IPMT" => fn_fin_eng::fn_ipmt(vals[0], vals[1], vals[2], vals[3], vals[4], vals[5]),
                "PPMT" => fn_fin_eng::fn_ppmt(vals[0], vals[1], vals[2], vals[3], vals[4], vals[5]),
                _ => fn_fin_eng::fn_rate(vals[0], vals[1], vals[2], vals[3], vals[4], vals[5]),
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "NPV" => {
            if args.len() < 2 {
                return CellValue::Error(CalcError::Value);
            }
            let rv = eval_s(0, plan);
            let rate = match coerce_num(&rv) {
                Ok(r) => r,
                Err(e) => return CellValue::Error(e),
            };
            match collect_numbers_from_args(&args[1..], current_sheet, caller, wb, plan, env, depth)
                .and_then(|flows| fn_fin_eng::fn_npv(rate, &flows))
            {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "IRR" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let flows = match collect_numbers_from_args(
                &args[0..1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(f) => f,
                Err(e) => return CellValue::Error(e),
            };
            let guess = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                let gv = eval_s(1, plan);
                match coerce_num(&gv) {
                    Ok(g) => g,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0.1
            };
            match fn_fin_eng::fn_irr(&flows, guess) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "MIRR" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let flows = match collect_numbers_from_args(
                &args[0..1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(f) => f,
                Err(e) => return CellValue::Error(e),
            };
            let fv = eval_s(1, plan);
            let rv = eval_s(2, plan);
            match (coerce_num(&fv), coerce_num(&rv)) {
                (Ok(fr), Ok(rr)) => match fn_fin_eng::fn_mirr(&flows, fr, rr) {
                    Ok(v) => CellValue::Number(v),
                    Err(e) => CellValue::Error(e),
                },
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        "XNPV" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let rv = eval_s(0, plan);
            let rate = match coerce_num(&rv) {
                Ok(r) => r,
                Err(e) => return CellValue::Error(e),
            };
            let flows = match collect_numbers_from_args(
                &args[1..2],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(f) => f,
                Err(e) => return CellValue::Error(e),
            };
            let dates = match collect_numbers_from_args(
                &args[2..3],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(d) => d,
                Err(e) => return CellValue::Error(e),
            };
            match fn_fin_eng::fn_xnpv(rate, &flows, &dates) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "BESSELI" | "BESSELJ" | "BESSELK" | "BESSELY" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            if matches!(v0, CellValue::Bool(_)) || matches!(v1, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let x = coerce_num(&v0)?;
                let ord = coerce_num(&v1)?;
                match name {
                    "BESSELI" => fn_special_dist::bessel_i(x, ord),
                    "BESSELJ" => fn_special_dist::bessel_j(x, ord),
                    "BESSELK" => fn_special_dist::bessel_k(x, ord),
                    _ => fn_special_dist::bessel_y(x, ord),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "GAMMA" | "GAMMALN" | "GAMMALN.PRECISE" | "PHI" | "GAUSS" | "FISHER" | "FISHERINV"
        | "NORM.S.INV" | "NORMSINV" | "NORMSDIST" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let res = coerce_num(&v0).and_then(|x| match name {
                "GAMMA" => fn_special_dist::gamma_fn(x),
                "GAMMALN" | "GAMMALN.PRECISE" => fn_special_dist::gammaln(x),
                "PHI" => Ok(fn_special_dist::norm_s_pdf(x)),
                "GAUSS" => Ok(fn_special_dist::norm_s_cdf(x) - 0.5),
                "FISHER" => fn_special_dist::fn_fisher(x),
                "FISHERINV" => fn_special_dist::fn_fisherinv(x),
                "NORMSDIST" => Ok(fn_special_dist::norm_s_cdf(x)),
                _ => fn_special_dist::norm_s_inv(x),
            });
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "NORM.S.DIST" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let cum = if args.len() == 2 {
                if matches!(args[1], Expr::Omitted) {
                    false
                } else {
                    match coerce_bool(&eval_s(1, plan)) {
                        Ok(b) => b,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            } else {
                true
            };
            match coerce_num(&v0) {
                Ok(z) => CellValue::Number(normalize_excel_f64(if cum {
                    fn_special_dist::norm_s_cdf(z)
                } else {
                    fn_special_dist::norm_s_pdf(z)
                })),
                Err(e) => CellValue::Error(e),
            }
        }
        "NORM.DIST" | "NORMDIST" | "LOGNORM.DIST" | "GAMMA.DIST" | "GAMMADIST" | "WEIBULL.DIST"
        | "WEIBULL" => {
            let min_a = if name == "LOGNORM.DIST" { 3 } else { 4 };
            if args.len() < min_a || args.len() > 4 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let cum = if args.len() == 4 {
                if matches!(args[3], Expr::Omitted) {
                    false
                } else {
                    match coerce_bool(&eval_s(3, plan)) {
                        Ok(b) => b,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            } else {
                true
            };
            let res = (|| {
                let x = coerce_num(&v0)?;
                let a = coerce_num(&v1)?;
                let b = coerce_num(&v2)?;
                match name {
                    "NORM.DIST" | "NORMDIST" => fn_special_dist::fn_norm_dist(x, a, b, cum),
                    "LOGNORM.DIST" => fn_special_dist::fn_lognorm_dist(x, a, b, cum),
                    "GAMMA.DIST" | "GAMMADIST" => fn_special_dist::fn_gamma_dist(x, a, b, cum),
                    _ => fn_special_dist::fn_weibull_dist(x, a, b, cum),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "LOGNORMDIST" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let res = (|| {
                fn_special_dist::fn_lognorm_dist(
                    coerce_num(&v0)?,
                    coerce_num(&v1)?,
                    coerce_num(&v2)?,
                    true,
                )
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "NORM.INV" | "NORMINV" | "LOGNORM.INV" | "LOGINV" | "GAMMA.INV" | "GAMMAINV"
        | "CONFIDENCE.NORM" | "CONFIDENCE" | "CONFIDENCE.T" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let res = (|| {
                let a0 = coerce_num(&v0)?;
                let a1 = coerce_num(&v1)?;
                let a2 = coerce_num(&v2)?;
                match name {
                    "NORM.INV" | "NORMINV" => fn_special_dist::fn_norm_inv(a0, a1, a2),
                    "LOGNORM.INV" | "LOGINV" => fn_special_dist::fn_lognorm_inv(a0, a1, a2),
                    "GAMMA.INV" | "GAMMAINV" => fn_special_dist::fn_gamma_inv(a0, a1, a2),
                    "CONFIDENCE.T" => fn_special_dist::fn_confidence_t(a0, a1, a2),
                    _ => fn_special_dist::fn_confidence_norm(a0, a1, a2),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "BETA.DIST" | "BETADIST" => {
            let is_modern = name == "BETA.DIST";
            let min_a = if is_modern { 4 } else { 3 };
            let max_a = if is_modern { 6 } else { 5 };
            if args.len() < min_a || args.len() > max_a {
                return CellValue::Error(CalcError::Value);
            }
            let vx = eval_s(0, plan);
            let va = eval_s(1, plan);
            let vb = eval_s(2, plan);
            let v_cum_opt = if is_modern {
                Some(if matches!(args[3], Expr::Omitted) {
                    CellValue::Bool(false)
                } else {
                    eval_s(3, plan)
                })
            } else {
                None
            };
            let bound_idx = if is_modern { 4usize } else { 3usize };
            let lo_v = match args.get(bound_idx) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(bound_idx, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let hi_v = match args.get(bound_idx + 1) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(bound_idx + 1, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let res = (|| {
                let x = coerce_num(&vx)?;
                let alpha = coerce_num(&va)?;
                let beta = coerce_num(&vb)?;
                let cum = match v_cum_opt {
                    Some(vc) => coerce_bool(&vc)?,
                    None => true,
                };
                let a = match lo_v {
                    Some(v) => coerce_num(&v)?,
                    None => 0.0,
                };
                let b = match hi_v {
                    Some(v) => coerce_num(&v)?,
                    None => 1.0,
                };
                fn_special_dist::fn_beta_dist(x, alpha, beta, cum, a, b)
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "BETA.INV" | "BETAINV" => {
            if args.len() < 3 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let vp = eval_s(0, plan);
            let va = eval_s(1, plan);
            let vb = eval_s(2, plan);
            let lo_v = match args.get(3) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(3, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let hi_v = match args.get(4) {
                None | Some(Expr::Omitted) => None,
                Some(_) => Some(eval_s(4, plan)),
            };
            let res = (|| {
                let p = coerce_num(&vp)?;
                let alpha = coerce_num(&va)?;
                let beta = coerce_num(&vb)?;
                let a = match lo_v {
                    Some(v) => coerce_num(&v)?,
                    None => 0.0,
                };
                let b = match hi_v {
                    Some(v) => coerce_num(&v)?,
                    None => 1.0,
                };
                fn_special_dist::fn_beta_inv(p, alpha, beta, a, b)
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "T.DIST" | "CHISQ.DIST" | "EXPON.DIST" | "EXPONDIST" | "POISSON.DIST" | "POISSON" => {
            let min_a = if matches!(name, "POISSON.DIST" | "POISSON") {
                2
            } else {
                3
            };
            if args.len() < min_a || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let cum = if args.len() == 3 {
                if matches!(args[2], Expr::Omitted) {
                    false
                } else {
                    match coerce_bool(&eval_s(2, plan)) {
                        Ok(b) => b,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            } else {
                true
            };
            let res = (|| {
                let a0 = coerce_num(&v0)?;
                let a1 = coerce_num(&v1)?;
                match name {
                    "T.DIST" => fn_special_dist::fn_t_dist(a0, a1, cum),
                    "CHISQ.DIST" => fn_special_dist::fn_chisq_dist(a0, a1, cum),
                    "EXPON.DIST" | "EXPONDIST" => fn_special_dist::fn_expon_dist(a0, a1, cum),
                    _ => fn_special_dist::fn_poisson_dist(a0, a1, cum),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "T.DIST.RT" | "T.DIST.2T" | "T.INV" | "T.INV.2T" | "TINV" | "CHISQ.DIST.RT" | "CHIDIST"
        | "CHISQ.INV" | "CHISQ.INV.RT" | "CHIINV" | "PERMUT" | "PERMUTATIONA" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let res = (|| {
                let a0 = coerce_num(&v0)?;
                let a1 = coerce_num(&v1)?;
                match name {
                    "T.DIST.RT" => fn_special_dist::fn_t_dist_rt(a0, a1),
                    "T.DIST.2T" => fn_special_dist::fn_t_dist_2t(a0, a1),
                    "T.INV" => fn_special_dist::fn_t_inv(a0, a1),
                    "T.INV.2T" | "TINV" => fn_special_dist::fn_t_inv_2t(a0, a1),
                    "CHISQ.DIST.RT" | "CHIDIST" => fn_special_dist::fn_chisq_dist_rt(a0, a1),
                    "CHISQ.INV" => fn_special_dist::fn_chisq_inv(a0, a1),
                    "CHISQ.INV.RT" | "CHIINV" => fn_special_dist::fn_chisq_inv_rt(a0, a1),
                    "PERMUT" => fn_special_dist::fn_permut(a0, a1),
                    _ => fn_special_dist::fn_permutationa(a0, a1),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "TDIST" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let res = (|| {
                let x = coerce_num(&v0)?;
                let df = coerce_num(&v1)?;
                let tails = coerce_num(&v2)?.trunc() as i32;
                if x < 0.0 {
                    return Err(CalcError::Num);
                }
                match tails {
                    1 => fn_special_dist::fn_t_dist_rt(x, df),
                    2 => fn_special_dist::fn_t_dist_2t(x, df),
                    _ => Err(CalcError::Num),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "F.DIST" => {
            if args.len() != 4 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let v3 = eval_s(3, plan);
            let res = (|| {
                fn_special_dist::fn_f_dist(
                    coerce_num(&v0)?,
                    coerce_num(&v1)?,
                    coerce_num(&v2)?,
                    coerce_bool(&v3)?,
                )
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "F.DIST.RT" | "FDIST" | "F.INV" | "F.INV.RT" | "FINV" | "BINOM.INV" | "CRITBINOM" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let res = (|| {
                if matches!(name, "BINOM.INV" | "CRITBINOM") && (v1.is_blank() || v2.is_blank()) {
                    return Err(CalcError::Num);
                }
                let a0 = coerce_num(&v0)?;
                let a1 = coerce_num(&v1)?;
                let a2 = coerce_num(&v2)?;
                match name {
                    "F.DIST.RT" | "FDIST" => fn_special_dist::fn_f_dist_rt(a0, a1, a2),
                    "F.INV" => fn_special_dist::fn_f_inv(a0, a1, a2),
                    "F.INV.RT" | "FINV" => fn_special_dist::fn_f_inv_rt(a0, a1, a2),
                    _ => fn_special_dist::fn_binom_inv(a0, a1, a2),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "BINOM.DIST" | "BINOMDIST" | "NEGBINOM.DIST" | "NEGBINOMDIST" => {
            let min_a = if name == "NEGBINOMDIST" { 3 } else { 4 };
            if args.len() < min_a || args.len() > 4 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let v3_opt = if args.len() == 4 && !matches!(args[3], Expr::Omitted) {
                Some(eval_s(3, plan))
            } else {
                None
            };
            let res = (|| {
                let a0 = coerce_num(&v0)?;
                let a1 = coerce_num(&v1)?;
                let a2 = coerce_num(&v2)?;
                let cum = match v3_opt {
                    Some(vc) => coerce_bool(&vc)?,
                    None => false,
                };
                if name.starts_with("BINOM") {
                    fn_special_dist::fn_binom_dist(a0, a1, a2, cum)
                } else {
                    fn_special_dist::fn_negbinom_dist(a0, a1, a2, cum)
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "BINOM.DIST.RANGE" => {
            if args.len() < 3 || args.len() > 4 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let v3_opt = if args.len() == 4 && !matches!(args[3], Expr::Omitted) {
                Some(eval_s(3, plan))
            } else {
                None
            };
            let res = (|| {
                let n = coerce_num(&v0)?;
                let p = coerce_num(&v1)?;
                let s1 = coerce_num(&v2)?;
                let s2 = match v3_opt {
                    Some(v) => Some(coerce_num(&v)?),
                    None => None,
                };
                fn_special_dist::fn_binom_dist_range(n, p, s1, s2)
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "HYPGEOM.DIST" | "HYPGEOMDIST" => {
            let min_a = if name == "HYPGEOMDIST" { 4 } else { 5 };
            if args.len() < min_a || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let v3 = eval_s(3, plan);
            let cum = if args.len() == 5 && !matches!(args[4], Expr::Omitted) {
                match coerce_bool(&eval_s(4, plan)) {
                    Ok(b) => b,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                false
            };
            let res = (|| {
                fn_special_dist::fn_hypgeom_dist(
                    coerce_num(&v0)?,
                    coerce_num(&v1)?,
                    coerce_num(&v2)?,
                    coerce_num(&v3)?,
                    cum,
                )
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "CHISQ.TEST" | "CHITEST" => {
            if args.len() != 2
                || matches!(args[0], Expr::Omitted)
                || matches!(args[1], Expr::Omitted)
            {
                return CellValue::Error(CalcError::Value);
            }
            let g0 = match rt_to_grid(eval_rt(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            let g1 = match rt_to_grid(eval_rt(
                &args[1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            match fn_special_dist::fn_chisq_test(&g0, &g1) {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "PROB" => {
            if args.len() < 3 || args.len() > 4 {
                return CellValue::Error(CalcError::Value);
            }
            let g0 = match rt_to_grid(eval_rt(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            let g1 = match rt_to_grid(eval_rt(
                &args[1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            let vlo = eval_s(2, plan);
            let vhi_opt = if args.len() == 4 && !matches!(args[3], Expr::Omitted) {
                Some(eval_s(3, plan))
            } else {
                None
            };
            let res = (|| {
                let lo = coerce_num(&vlo)?;
                let hi = match vhi_opt {
                    Some(v) => Some(coerce_num(&v)?),
                    None => None,
                };
                fn_special_dist::fn_prob(&g0, &g1, lo, hi)
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "TRIMMEAN" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let nums = match collect_numbers_from_args(
                &args[0..1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(v) => v,
                Err(e) => return CellValue::Error(e),
            };
            let pv = eval_s(1, plan);
            match coerce_num(&pv).and_then(|p| fn_special_dist::fn_trimmean(&nums, p)) {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "PERCENTRANK.INC" | "PERCENTRANK" | "PERCENTRANK.EXC" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let nums = match collect_numbers_from_args(
                &args[0..1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(v) => v,
                Err(e) => return CellValue::Error(e),
            };
            let xv = eval_s(1, plan);
            let sv_opt = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let sv = eval_s(2, plan);
                if sv.is_blank() {
                    None
                } else {
                    Some(sv)
                }
            } else {
                None
            };
            let res = (|| {
                let x = coerce_num(&xv)?;
                let sig = match sv_opt {
                    Some(v) => Some(coerce_num(&v)?),
                    None => None,
                };
                fn_special_dist::fn_percentrank(&nums, x, sig, name == "PERCENTRANK.EXC")
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "RANK.EQ" | "RANK" | "RANK.AVG" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let xv = eval_s(0, plan);
            let nums = match collect_numbers_from_args(
                &args[1..2],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(v) => v,
                Err(e) => return CellValue::Error(e),
            };
            let ord = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                match coerce_num(&eval_s(2, plan)) {
                    Ok(n) => n != 0.0,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                false
            };
            match coerce_num(&xv)
                .and_then(|x| fn_special_dist::fn_rank(x, &nums, ord, name == "RANK.AVG"))
            {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "ACCRINT" => {
            if args.len() < 6 || args.len() > 8 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let v3 = eval_s(3, plan);
            let v4 = eval_s(4, plan);
            let v5 = eval_s(5, plan);
            let bas_v = match args.get(6) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(6, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let cm_v = match args.get(7) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(7, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let res = (|| {
                let iss = coerce_num(&v0)?;
                let fi = coerce_num(&v1)?;
                let sett = coerce_num(&v2)?;
                let rate = coerce_num(&v3)?;
                let par = coerce_num(&v4)?;
                let freq = coerce_num(&v5)?;
                let basis = match bas_v {
                    Some(v) => coerce_num(&v)?,
                    None => 0.0,
                };
                let cm = match cm_v {
                    Some(v) => coerce_bool(&v)?,
                    None => true,
                };
                fn_bond_regex::fn_accrint(iss, fi, sett, rate, par, freq, basis, cm, date_1904)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "ACCRINTM" => {
            if args.len() < 3 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let par_v = match args.get(3) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(3, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let bas_v = match args.get(4) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(4, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let res = (|| {
                let iss = coerce_num(&v0)?;
                let mat = coerce_num(&v1)?;
                let rate = coerce_num(&v2)?;
                let par = match par_v {
                    Some(v) => coerce_num(&v)?,
                    None => 1000.0,
                };
                let basis = match bas_v {
                    Some(v) => coerce_num(&v)?,
                    None => 0.0,
                };
                fn_bond_regex::fn_accrintm(iss, mat, rate, par, basis, date_1904)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "COUPPCD" | "COUPNCD" | "COUPNUM" | "COUPDAYS" | "COUPDAYBS" | "COUPDAYSNC" => {
            if args.len() < 3 || args.len() > 4 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let bas_v = match args.get(3) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(3, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let res = (|| {
                let s = coerce_num(&v0)?;
                let m = coerce_num(&v1)?;
                let f = coerce_num(&v2)?;
                let b = match bas_v {
                    Some(v) => coerce_num(&v)?,
                    None => 0.0,
                };
                match name {
                    "COUPPCD" => fn_bond_regex::fn_couppcd(s, m, f, b, date_1904),
                    "COUPNCD" => fn_bond_regex::fn_coupncd(s, m, f, b, date_1904),
                    "COUPNUM" => fn_bond_regex::fn_coupnum(s, m, f, b, date_1904),
                    "COUPDAYS" => fn_bond_regex::fn_coupdays(s, m, f, b, date_1904),
                    "COUPDAYBS" => fn_bond_regex::fn_coupdaybs(s, m, f, b, date_1904),
                    _ => fn_bond_regex::fn_coupdaysnc(s, m, f, b, date_1904),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(normalize_excel_f64(v)),
                Err(e) => CellValue::Error(e),
            }
        }
        "PRICE" | "YIELD" => {
            if args.len() < 6 || args.len() > 7 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let v3 = eval_s(3, plan);
            let v4 = eval_s(4, plan);
            let v5 = eval_s(5, plan);
            let bas_v = match args.get(6) {
                None | Some(Expr::Omitted) => None,
                Some(_) => {
                    let v = eval_s(6, plan);
                    if v.is_blank() {
                        None
                    } else {
                        Some(v)
                    }
                }
            };
            let res = (|| {
                let s = coerce_num(&v0)?;
                let m = coerce_num(&v1)?;
                let r = coerce_num(&v2)?;
                let yp = coerce_num(&v3)?;
                let red = coerce_num(&v4)?;
                let f = coerce_num(&v5)?;
                let b = match bas_v {
                    Some(v) => coerce_num(&v)?,
                    None => 0.0,
                };
                if name == "PRICE" {
                    fn_bond_regex::fn_price(s, m, r, yp, red, f, b, date_1904)
                } else {
                    fn_bond_regex::fn_yield(s, m, r, yp, red, f, b, date_1904)
                }
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "ODDFPRICE" | "ODDFYIELD" => {
            if args.len() < 8 || args.len() > 9 {
                return CellValue::Error(CalcError::Value);
            }
            let mut vals = [0.0f64; 9];
            for (i, slot) in vals.iter_mut().enumerate().take(8) {
                match coerce_num(&eval_s(i, plan)) {
                    Ok(n) => *slot = n,
                    Err(e) => return CellValue::Error(e),
                }
            }
            if args.len() == 9 && !matches!(args[8], Expr::Omitted) {
                let bv = eval_s(8, plan);
                if !bv.is_blank() {
                    match coerce_num(&bv) {
                        Ok(n) => vals[8] = n,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            }
            let res = if name == "ODDFPRICE" {
                fn_bond_regex::fn_oddfprice(
                    vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7],
                    vals[8], date_1904,
                )
            } else {
                fn_bond_regex::fn_oddfyield(
                    vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7],
                    vals[8], date_1904,
                )
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "ODDLPRICE" | "ODDLYIELD" => {
            if args.len() < 7 || args.len() > 8 {
                return CellValue::Error(CalcError::Value);
            }
            let mut vals = [0.0f64; 8];
            for (i, slot) in vals.iter_mut().enumerate().take(7) {
                match coerce_num(&eval_s(i, plan)) {
                    Ok(n) => *slot = n,
                    Err(e) => return CellValue::Error(e),
                }
            }
            if args.len() == 8 && !matches!(args[7], Expr::Omitted) {
                let bv = eval_s(7, plan);
                if !bv.is_blank() {
                    match coerce_num(&bv) {
                        Ok(n) => vals[7] = n,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            }
            let res = if name == "ODDLPRICE" {
                fn_bond_regex::fn_oddlprice(
                    vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7],
                    date_1904,
                )
            } else {
                fn_bond_regex::fn_oddlyield(
                    vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7],
                    date_1904,
                )
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "TBILLEQ" | "TBILLPRICE" | "TBILLYIELD" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            if args.iter().any(|a| matches!(a, Expr::Omitted)) {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            if let CellValue::Error(e) = v0 {
                return CellValue::Error(e);
            }
            if let CellValue::Error(e) = v1 {
                return CellValue::Error(e);
            }
            if let CellValue::Error(e) = v2 {
                return CellValue::Error(e);
            }
            if matches!(v0, CellValue::Bool(_))
                || matches!(v1, CellValue::Bool(_))
                || matches!(v2, CellValue::Bool(_))
            {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let s = coerce_num(&v0)?;
                let m = coerce_num(&v1)?;
                let d = coerce_num(&v2)?;
                match name {
                    "TBILLEQ" => fn_bond_regex::fn_tbilleq(s, m, d),
                    "TBILLPRICE" => fn_bond_regex::fn_tbillprice(s, m, d),
                    _ => fn_bond_regex::fn_tbillyield(s, m, d),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "DB" | "DDB" => {
            if args.len() < 4 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            let v2 = eval_s(2, plan);
            let v3 = eval_s(3, plan);
            let opt_v = match args.get(4) {
                None | Some(Expr::Omitted) => None,
                Some(_) => Some(eval_s(4, plan)),
            };
            let res = (|| {
                let c = coerce_num(&v0)?;
                let s = coerce_num(&v1)?;
                let l = coerce_num(&v2)?;
                let p = coerce_num(&v3)?;
                let o = match opt_v {
                    Some(v) => Some(coerce_num(&v)?),
                    None => None,
                };
                if name == "DB" {
                    fn_bond_regex::fn_db(c, s, l, p, o)
                } else {
                    fn_bond_regex::fn_ddb(c, s, l, p, o)
                }
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "CUMIPMT" | "CUMPRINC" => {
            if args.len() != 6 {
                return CellValue::Error(CalcError::Value);
            }
            if args.iter().any(|a| matches!(a, Expr::Omitted)) {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let mut vals = [0.0f64; 6];
            for (i, slot) in vals.iter_mut().enumerate().take(6) {
                let v = eval_s(i, plan);
                if let CellValue::Error(e) = v {
                    return CellValue::Error(e);
                }
                if matches!(v, CellValue::Bool(_)) {
                    return CellValue::Error(CalcError::Value);
                }
                match coerce_num(&v) {
                    Ok(n) => *slot = n,
                    Err(e) => return CellValue::Error(e),
                }
            }
            if vals[5] != 0.0 && vals[5] != 1.0 {
                return CellValue::Error(CalcError::Num);
            }
            match fn_bond_regex::fn_cumipmt_cumprinc(
                vals[0],
                vals[1],
                vals[2],
                vals[3],
                vals[4],
                vals[5],
                name == "CUMPRINC",
            ) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "XIRR" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let fg = match rt_to_grid(eval_rt(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            let dg = match rt_to_grid(eval_rt(
                &args[1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            if fg.data.len() != dg.data.len() {
                return CellValue::Error(CalcError::Num);
            }
            let mut flows = Vec::with_capacity(fg.data.len());
            let mut dates = Vec::with_capacity(dg.data.len());
            for (fv, dv) in fg.data.iter().zip(dg.data.iter()) {
                if let CellValue::Error(e) = fv {
                    return CellValue::Error(*e);
                }
                if let CellValue::Error(e) = dv {
                    return CellValue::Error(*e);
                }
                let fn_v = match fv {
                    CellValue::Number(n) => *n,
                    CellValue::Blank => 0.0,
                    _ => return CellValue::Error(CalcError::Value),
                };
                let dt_v = match dv {
                    CellValue::Number(n) => *n,
                    CellValue::Blank => 0.0,
                    _ => return CellValue::Error(CalcError::Value),
                };
                if dt_v < 0.0 {
                    return CellValue::Error(CalcError::Num);
                }
                flows.push(fn_v);
                dates.push(dt_v);
            }
            let guess = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let gv = eval_s(2, plan);
                if gv.is_blank() {
                    0.1
                } else {
                    match coerce_num(&gv) {
                        Ok(g) => g,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            } else {
                0.1
            };
            match fn_bond_regex::fn_xirr(&flows, &dates, guess) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "REGEXTEST" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let t0 = eval_s(0, plan);
            let t1 = eval_s(1, plan);
            let c_opt = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                match coerce_num(&eval_s(2, plan)) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0
            };
            let res =
                (|| fn_bond_regex::fn_regextest(&coerce_text(&t0)?, &coerce_text(&t1)?, c_opt))();
            match res {
                Ok(b) => CellValue::Bool(b),
                Err(e) => CellValue::Error(e),
            }
        }
        "REGEXREPLACE" => {
            if args.len() < 3 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let t0 = eval_s(0, plan);
            let t1 = eval_s(1, plan);
            let t2 = eval_s(2, plan);
            let occ = if args.len() >= 4 && !matches!(args[3], Expr::Omitted) {
                match coerce_num(&eval_s(3, plan)) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0
            };
            let c_opt = if args.len() == 5 && !matches!(args[4], Expr::Omitted) {
                match coerce_num(&eval_s(4, plan)) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0
            };
            let res = (|| {
                fn_bond_regex::fn_regexreplace(
                    &coerce_text(&t0)?,
                    &coerce_text(&t1)?,
                    &coerce_text(&t2)?,
                    occ,
                    c_opt,
                )
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "FVSCHEDULE" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let pv_v = eval_s(0, plan);
            let mut acc = match coerce_num(&pv_v) {
                Ok(p) => p,
                Err(e) => return CellValue::Error(e),
            };
            match collect_numbers_from_args(
                &args[1..2],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(rates) => {
                    for r in rates {
                        acc *= 1.0 + r;
                    }
                    CellValue::Number(normalize_excel_f64(acc))
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "COVAR" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let g1 = match rt_to_grid(eval_rt(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            let g2 = match rt_to_grid(eval_rt(
                &args[1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => g,
                Err(e) => return CellValue::Error(e),
            };
            if g1.data.len() != g2.data.len() || g1.data.is_empty() {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let mut xs = Vec::new();
            let mut ys = Vec::new();
            for (a, b) in g1.data.iter().zip(g2.data.iter()) {
                if let CellValue::Error(e) = a {
                    return CellValue::Error(*e);
                }
                if let CellValue::Error(e) = b {
                    return CellValue::Error(*e);
                }
                if let (CellValue::Number(nx), CellValue::Number(ny)) = (a, b) {
                    xs.push(*nx);
                    ys.push(*ny);
                }
            }
            match fn_cjk_ets_pivot::fn_covar_pop(&xs, &ys) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "FORECAST.ETS"
        | "FORECAST.ETS.CONFINT"
        | "FORECAST.ETS.SEASONALITY"
        | "FORECAST.ETS.STAT" => {
            let is_seas = name == "FORECAST.ETS.SEASONALITY";
            let is_stat = name == "FORECAST.ETS.STAT";
            let min_a = if is_seas { 2 } else { 3 };
            let max_a = match name {
                "FORECAST.ETS.CONFINT" => 7,
                "FORECAST.ETS.SEASONALITY" => 4,
                _ => 6,
            };
            if args.len() < min_a || args.len() > max_a {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| -> Result<f64, CalcError> {
                let (target_opt, val_idx, time_idx) = if is_seas || is_stat {
                    (None, 0usize, 1usize)
                } else {
                    (Some(coerce_num(&eval_s(0, plan))?), 1usize, 2usize)
                };
                let vg = rt_to_grid(eval_rt(
                    &args[val_idx],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ))?;
                let tg = rt_to_grid(eval_rt(
                    &args[time_idx],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ))?;
                if vg.data.len() != tg.data.len() || tg.data.len() < 2 {
                    return Err(CalcError::NotAvailable);
                }
                let mut raw_vals = Vec::with_capacity(vg.data.len());
                let mut raw_time = Vec::with_capacity(tg.data.len());
                for (vc, tc) in vg.data.iter().zip(tg.data.iter()) {
                    if let CellValue::Error(e) = vc {
                        return Err(*e);
                    }
                    if let CellValue::Error(e) = tc {
                        return Err(*e);
                    }
                    let t_num = match tc {
                        CellValue::Number(n) if n.is_finite() => *n,
                        _ => return Err(CalcError::Value),
                    };
                    let v_opt = match vc {
                        CellValue::Number(n) if n.is_finite() => Some(*n),
                        CellValue::Blank => None,
                        _ => return Err(CalcError::Value),
                    };
                    raw_vals.push(v_opt);
                    raw_time.push(t_num);
                }
                let opt_int =
                    |idx: usize, def: i32, plan: &mut QueryPlanContext| -> Result<i32, CalcError> {
                        match args.get(idx) {
                            None | Some(Expr::Omitted) => Ok(def),
                            Some(_) => Ok(coerce_num(&eval_s(idx, plan))?.trunc() as i32),
                        }
                    };
                if is_seas {
                    let dc = opt_int(2, 1, plan)?;
                    let agg = opt_int(3, 1, plan)?;
                    let fit =
                        fn_cjk_ets_pivot::fit_forecast_ets(None, &raw_vals, &raw_time, 1, dc, agg)?;
                    return Ok(fit.seasonality as f64);
                }
                if is_stat {
                    let stat_type = coerce_num(&eval_s(2, plan))?.trunc() as i32;
                    let seas = opt_int(3, 1, plan)?;
                    let dc = opt_int(4, 1, plan)?;
                    let agg = opt_int(5, 1, plan)?;
                    let fit = fn_cjk_ets_pivot::fit_forecast_ets(
                        None, &raw_vals, &raw_time, seas, dc, agg,
                    )?;
                    return match stat_type {
                        1 => Ok(fit.alpha),
                        2 => Ok(fit.beta),
                        3 => Ok(fit.gamma),
                        4 => Ok(fit.mase),
                        5 => Ok(fit.smape),
                        6 => Ok(fit.mae),
                        7 => Ok(fit.rmse),
                        8 => Ok(fit.step_size),
                        _ => Err(CalcError::Num),
                    };
                }
                if name == "FORECAST.ETS" {
                    let seas = opt_int(3, 1, plan)?;
                    let dc = opt_int(4, 1, plan)?;
                    let agg = opt_int(5, 1, plan)?;
                    let fit = fn_cjk_ets_pivot::fit_forecast_ets(
                        target_opt, &raw_vals, &raw_time, seas, dc, agg,
                    )?;
                    return Ok(fit.forecast);
                }
                let conf = match args.get(3) {
                    None | Some(Expr::Omitted) => 0.95,
                    Some(_) => coerce_num(&eval_s(3, plan))?,
                };
                let seas = opt_int(4, 1, plan)?;
                let dc = opt_int(5, 1, plan)?;
                let agg = opt_int(6, 1, plan)?;
                let fit = fn_cjk_ets_pivot::fit_forecast_ets(
                    target_opt, &raw_vals, &raw_time, seas, dc, agg,
                )?;
                fn_cjk_ets_pivot::fn_forecast_ets_confint(&fit, conf)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "GETPIVOTDATA" => {
            if args.len() < 2 || args.len() % 2 != 0 {
                return CellValue::Error(CalcError::Value);
            }
            let df_v = eval_s(0, plan);
            let data_field = match coerce_text(&df_v) {
                Ok(s) => s,
                Err(e) => return CellValue::Error(e),
            };
            let (_, sheet, rect) =
                match resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok(t) => t,
                    Err(e) => return CellValue::Error(e),
                };
            let mut pairs = Vec::with_capacity((args.len() - 2) / 2);
            let mut idx = 2usize;
            while idx + 1 < args.len() {
                let f = match coerce_text(&eval_s(idx, plan)) {
                    Ok(s) => s,
                    Err(e) => return CellValue::Error(e),
                };
                let it = match coerce_text(&eval_s(idx + 1, plan)) {
                    Ok(s) => s,
                    Err(e) => return CellValue::Error(e),
                };
                pairs.push((f, it));
                idx += 2;
            }
            let tl = CellAddr {
                row: rect.min_row,
                col: rect.min_col,
            };
            match fn_cjk_ets_pivot::fn_getpivotdata(&data_field, sheet, tl, &pairs) {
                Ok(v) => v,
                Err(e) => CellValue::Error(e),
            }
        }
        "AMORDEGRC" => {
            if args.len() < 6 || args.len() > 7 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let cost = coerce_num(&eval_s(0, plan))?;
                let purch = coerce_num(&eval_s(1, plan))?;
                let fp = coerce_num(&eval_s(2, plan))?;
                let salv = coerce_num(&eval_s(3, plan))?;
                let per = coerce_num(&eval_s(4, plan))?;
                let rate = coerce_num(&eval_s(5, plan))?;
                let basis = if args.len() == 7 && !matches!(args[6], Expr::Omitted) {
                    coerce_num(&eval_s(6, plan))?
                } else {
                    0.0
                };
                fn_bond_regex::fn_amordegrc(cost, purch, fp, salv, per, rate, basis, date_1904)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "PRICEDISC" | "YIELDDISC" | "RECEIVED" => {
            if args.len() < 4 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let s = coerce_num(&eval_s(0, plan))?;
                let m = coerce_num(&eval_s(1, plan))?;
                let a2 = coerce_num(&eval_s(2, plan))?;
                let a3 = coerce_num(&eval_s(3, plan))?;
                let basis = if args.len() == 5 && !matches!(args[4], Expr::Omitted) {
                    coerce_num(&eval_s(4, plan))?
                } else {
                    0.0
                };
                match name {
                    "PRICEDISC" => fn_bond_regex::fn_pricedisc(s, m, a2, a3, basis, date_1904),
                    "YIELDDISC" => fn_bond_regex::fn_yielddisc(s, m, a2, a3, basis, date_1904),
                    _ => fn_bond_regex::fn_received(s, m, a2, a3, basis, date_1904),
                }
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "PRICEMAT" | "YIELDMAT" => {
            if args.len() < 5 || args.len() > 6 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let s = coerce_num(&eval_s(0, plan))?;
                let m = coerce_num(&eval_s(1, plan))?;
                let iss = coerce_num(&eval_s(2, plan))?;
                let rate = coerce_num(&eval_s(3, plan))?;
                let a4 = coerce_num(&eval_s(4, plan))?;
                let basis = if args.len() == 6 && !matches!(args[5], Expr::Omitted) {
                    coerce_num(&eval_s(5, plan))?
                } else {
                    0.0
                };
                if name == "PRICEMAT" {
                    fn_bond_regex::fn_pricemat(s, m, iss, rate, a4, basis, date_1904)
                } else {
                    fn_bond_regex::fn_yieldmat(s, m, iss, rate, a4, basis, date_1904)
                }
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "VDB" => {
            if args.len() < 5 || args.len() > 7 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let cost = coerce_num(&eval_s(0, plan))?;
                let salv = coerce_num(&eval_s(1, plan))?;
                let life = coerce_num(&eval_s(2, plan))?;
                let st = coerce_num(&eval_s(3, plan))?;
                let en = coerce_num(&eval_s(4, plan))?;
                let factor = if args.len() >= 6 && !matches!(args[5], Expr::Omitted) {
                    coerce_num(&eval_s(5, plan))?
                } else {
                    2.0
                };
                let no_sw = if args.len() == 7 && !matches!(args[6], Expr::Omitted) {
                    coerce_bool(&eval_s(6, plan))?
                } else {
                    false
                };
                fn_cjk_ets_pivot::fn_vdb(cost, salv, life, st, en, factor, no_sw)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "EUROCONVERT" => {
            if args.len() < 3 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let num = coerce_num(&eval_s(0, plan))?;
                let src = coerce_text(&eval_s(1, plan))?;
                let tgt = coerce_text(&eval_s(2, plan))?;
                let full_p = if args.len() >= 4 && !matches!(args[3], Expr::Omitted) {
                    coerce_bool(&eval_s(3, plan))?
                } else {
                    false
                };
                let tri_p = if args.len() == 5 && !matches!(args[4], Expr::Omitted) {
                    Some(coerce_num(&eval_s(4, plan))?.trunc() as i32)
                } else {
                    None
                };
                fn_cjk_ets_pivot::fn_euroconvert(num, &src, &tgt, full_p, tri_p)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        _ => {
            if name == "MROUND" {
                if args.len() != 2 {
                    return CellValue::Error(CalcError::Value);
                }
                if matches!(args[0], Expr::Omitted) || matches!(args[1], Expr::Omitted) {
                    return CellValue::Error(CalcError::NotAvailable);
                }
            }
            if fn_math::eval_scalar_math(name, &[]).is_none()
                && fn_math::eval_scalar_math(name, &[1.0]).is_none()
                && fn_math::eval_scalar_math(name, &[1.0, 1.0]).is_none()
                && fn_fin_eng::eval_simple_financial(name, &[1.0, 1.0], date_1904).is_none()
                && fn_fin_eng::eval_simple_financial(name, &[1.0, 1.0, 1.0], date_1904).is_none()
                && fn_fin_eng::eval_simple_financial(name, &[1.0, 1.0, 1.0, 1.0], date_1904)
                    .is_none()
                && fn_fin_eng::eval_simple_financial(name, &[1.0, 1.0, 1.0, 1.0, 1.0], date_1904)
                    .is_none()
            {
                return CellValue::Error(CalcError::Name);
            }
            let mut scalar_nums = Vec::with_capacity(args.len());
            for i in 0..args.len() {
                let v = eval_s(i, plan);
                if matches!(
                    name,
                    "MROUND" | "NOMINAL" | "EFFECT" | "DOLLARDE" | "DOLLARFR" | "QUOTIENT"
                ) && matches!(v, CellValue::Bool(_))
                {
                    return CellValue::Error(CalcError::Value);
                }
                match coerce_num(&v) {
                    Ok(n) => scalar_nums.push(n),
                    Err(e) => return CellValue::Error(e),
                }
            }
            if let Some(res) = fn_math::eval_scalar_math(name, &scalar_nums) {
                return res;
            }
            if let Some(res) = fn_fin_eng::eval_simple_financial(name, &scalar_nums, date_1904) {
                return res;
            }
            CellValue::Error(CalcError::Name)
        }
    }
}
