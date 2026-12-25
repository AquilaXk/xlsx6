use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_lookup_agg(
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
                    fn_bond_regex::BondConvention {
                        freq_raw: freq,
                        basis_raw: basis,
                        date_1904,
                    },
                    name == "MDURATION",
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
                fn_bond_regex::fn_amorlinc(fn_bond_regex::FrenchAmorParams {
                    cost,
                    purchased: purch,
                    first_period: fp,
                    salvage: salv,
                    period_raw: per,
                    rate,
                    basis_raw: basis,
                    date_1904,
                })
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
                    fn_lookup_db::SubtotalOptions {
                        ignore_nested: true,
                        ignore_hidden,
                        ignore_filter_hidden: true,
                        ignore_errors: false,
                    },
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
                    fn_lookup_db::SubtotalOptions {
                        ignore_nested,
                        ignore_hidden,
                        ignore_filter_hidden: ignore_hidden,
                        ignore_errors,
                    },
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
        _ => super::eng_dist::eval_eng_dist(
            name,
            args,
            current_sheet,
            caller,
            wb,
            plan,
            env,
            depth,
            date_1904,
        ),
    }
}
