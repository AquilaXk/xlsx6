use super::*;

pub(super) enum AggReducer {
    Lambda(LambdaVal),
    Builtin(String),
}

pub(super) fn resolve_agg_reducer(
    expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> Result<AggReducer, CalcError> {
    if let Expr::NamedRef(name) = expr {
        let up = name
            .trim()
            .trim_start_matches("_xlfn.")
            .trim_start_matches("_XLFN.")
            .to_ascii_uppercase();
        if let Some(crate::EnvVal::Value(RtVal::Lambda(l))) = env.get(&up) {
            return Ok(AggReducer::Lambda(l.clone()));
        }
        return Ok(AggReducer::Builtin(up));
    }
    match eval_rt(expr, current_sheet, caller, wb, plan, env, depth + 1) {
        RtVal::Lambda(l) => Ok(AggReducer::Lambda(l)),
        RtVal::Scalar(CellValue::Error(e)) => Err(e),
        _ => Err(CalcError::Value),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_agg_reducer(
    reducer: &AggReducer,
    subset: &[CellValue],
    all_col: &[CellValue],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
    date_1904: bool,
) -> CellValue {
    match reducer {
        AggReducer::Lambda(lam) => {
            let sub_grid = ArrayGrid {
                rows: (subset.len() as u32).max(1),
                cols: 1,
                data: if subset.is_empty() {
                    vec![CellValue::Blank]
                } else {
                    subset.to_vec()
                },
            };
            let call_args = if lam.params.len() >= 2 {
                let all_grid = ArrayGrid {
                    rows: (all_col.len() as u32).max(1),
                    cols: 1,
                    data: if all_col.is_empty() {
                        vec![CellValue::Blank]
                    } else {
                        all_col.to_vec()
                    },
                };
                vec![RtVal::Array(sub_grid), RtVal::Array(all_grid)]
            } else {
                vec![RtVal::Array(sub_grid)]
            };
            rt_to_scalar(invoke_lambda(
                lam,
                &call_args,
                current_sheet,
                caller,
                wb,
                plan,
                depth + 1,
            ))
        }
        AggReducer::Builtin(fn_name) => {
            if fn_name == "PERCENTOF" {
                let mut sub_sum = 0.0f64;
                for v in subset {
                    match v {
                        CellValue::Error(e) => return CellValue::Error(*e),
                        CellValue::Number(n) => sub_sum += *n,
                        _ => {}
                    }
                }
                let mut all_sum = 0.0f64;
                for v in all_col {
                    match v {
                        CellValue::Error(e) => return CellValue::Error(*e),
                        CellValue::Number(n) => all_sum += *n,
                        _ => {}
                    }
                }
                return if all_sum == 0.0 {
                    CellValue::Error(CalcError::DivZero)
                } else {
                    CellValue::Number(crate::normalize_excel_f64(sub_sum / all_sum))
                };
            }
            if subset.is_empty() {
                return match fn_name.as_str() {
                    "COUNT" | "COUNTA" => CellValue::Number(0.0),
                    _ => CellValue::Blank,
                };
            }
            let expr_args: Vec<Expr> = subset.iter().map(cell_val_to_expr_keep_blank).collect();
            eval_scalar_fns::eval_scalar_function(
                fn_name,
                &expr_args,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                date_1904,
            )
        }
    }
}

pub(super) fn group_key_norm(row: &[CellValue]) -> Vec<String> {
    row.iter()
        .map(|v| match v {
            CellValue::Blank => "B:".to_owned(),
            CellValue::Number(n) => {
                let clean = if *n == 0.0 { 0.0 } else { *n };
                format!("N:{:016x}", clean.to_bits())
            }
            CellValue::Text(s) => format!("T:{}", s.to_lowercase()),
            CellValue::Bool(b) => format!("L:{}", b),
            CellValue::Error(e) => format!("E:{}", e.as_excel_str()),
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_groupby_rt(
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
    date_1904: bool,
) -> RtVal {
    if args.len() < 3 || args.len() > 8 {
        return RtVal::Scalar(CellValue::Error(CalcError::Value));
    }
    let rf = match rt_to_grid(eval_rt(
        &args[0],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )) {
        Ok(g) => g,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let vf = match rt_to_grid(eval_rt(
        &args[1],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )) {
        Ok(g) => g,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    if rf.rows != vf.rows || rf.rows == 0 {
        return RtVal::Scalar(CellValue::Error(CalcError::Value));
    }
    let reducer = match resolve_agg_reducer(&args[2], current_sheet, caller, wb, plan, env, depth) {
        Ok(r) => r,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let mut opt_i32 = |idx: usize, def: i32| -> Result<i32, CalcError> {
        match args.get(idx) {
            None | Some(Expr::Omitted) => Ok(def),
            Some(e) => Ok(coerce_num(&eval_arg_scalar(
                e,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ))?
            .trunc() as i32),
        }
    };
    let field_headers = match opt_i32(3, 0) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let total_depth = match opt_i32(4, 1) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let sort_order = match opt_i32(5, 0) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let filter_grid = match args.get(6) {
        None | Some(Expr::Omitted) => None,
        Some(e) => match rt_to_grid(eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1)) {
            Ok(g) => {
                if g.rows != rf.rows || g.cols != 1 {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                Some(g)
            }
            Err(err) => return RtVal::Scalar(CellValue::Error(err)),
        },
    };

    let auto_has_hdr = rf.rows >= 2
        && matches!(vf.get(0, 0), CellValue::Text(_))
        && matches!(vf.get(1, 0), CellValue::Number(_));
    let (has_hdr, show_hdr) = match field_headers {
        0 => (auto_has_hdr, false),
        1 => (true, false),
        2 => (false, true),
        3 => (true, true),
        _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
    };
    let start_r = if has_hdr { 1u32 } else { 0u32 };
    let mut group_order: Vec<(Vec<CellValue>, Vec<u32>)> = Vec::new();
    let mut key_map: std::collections::HashMap<Vec<String>, usize> =
        std::collections::HashMap::new();
    let mut all_valid_rows: Vec<u32> = Vec::new();

    for r in start_r..rf.rows {
        if let Some(ref fg) = filter_grid {
            match coerce_bool(fg.get(r, 0)) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            }
        }
        let k_vals: Vec<CellValue> = (0..rf.cols).map(|c| rf.get(r, c).clone()).collect();
        if k_vals.iter().all(|v| v.is_blank()) {
            continue;
        }
        all_valid_rows.push(r);
        let nk = group_key_norm(&k_vals);
        if let Some(&gi) = key_map.get(&nk) {
            group_order[gi].1.push(r);
        } else {
            let gi = group_order.len();
            key_map.insert(nk, gi);
            group_order.push((k_vals, vec![r]));
        }
    }

    let out_cols = (rf.cols as usize) + (vf.cols as usize);
    if out_cols > EXCEL_MAX_COLS as usize {
        return RtVal::Scalar(CellValue::Error(CalcError::Value));
    }

    let all_cols_data: Vec<Vec<CellValue>> = (0..vf.cols)
        .map(|vc| {
            all_valid_rows
                .iter()
                .map(|&r| vf.get(r, vc).clone())
                .collect()
        })
        .collect();

    let mut body_rows: Vec<Vec<CellValue>> = Vec::with_capacity(group_order.len());
    for (k_vals, row_idxs) in &group_order {
        let mut row_cells = k_vals.clone();
        for vc in 0..vf.cols {
            let subset: Vec<CellValue> = row_idxs.iter().map(|&r| vf.get(r, vc).clone()).collect();
            let agg = apply_agg_reducer(
                &reducer,
                &subset,
                &all_cols_data[vc as usize],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                date_1904,
            );
            row_cells.push(agg);
        }
        body_rows.push(row_cells);
    }

    if sort_order == 0 {
        body_rows.sort_by(|a, b| {
            for c in 0..(rf.cols as usize) {
                let ord = compare_values(&a[c], &b[c]);
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            std::cmp::Ordering::Equal
        });
    } else {
        let col_idx = (sort_order.unsigned_abs() as usize).saturating_sub(1);
        if col_idx >= out_cols {
            return RtVal::Scalar(CellValue::Error(CalcError::Value));
        }
        let desc = sort_order < 0;
        body_rows.sort_by(|a, b| {
            let ord = compare_values(&a[col_idx], &b[col_idx]);
            if desc {
                ord.reverse()
            } else {
                ord
            }
        });
    }

    let mut final_rows: Vec<Vec<CellValue>> = Vec::new();
    if show_hdr {
        let mut hdr = Vec::with_capacity(out_cols);
        for c in 0..rf.cols {
            hdr.push(if has_hdr {
                rf.get(0, c).clone()
            } else {
                CellValue::Text(format!("Row Field {}", c + 1))
            });
        }
        for c in 0..vf.cols {
            hdr.push(if has_hdr {
                vf.get(0, c).clone()
            } else {
                CellValue::Text(format!("Value {}", c + 1))
            });
        }
        final_rows.push(hdr);
    }

    let build_total_row = |plan: &mut QueryPlanContext| -> Vec<CellValue> {
        let mut tr = vec![CellValue::Blank; rf.cols as usize];
        tr[0] = CellValue::Text("Total".to_owned());
        for vc in 0..vf.cols {
            let agg = apply_agg_reducer(
                &reducer,
                &all_cols_data[vc as usize],
                &all_cols_data[vc as usize],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                date_1904,
            );
            tr.push(agg);
        }
        tr
    };

    if total_depth < 0 {
        final_rows.push(build_total_row(plan));
    }
    final_rows.extend(body_rows);
    if total_depth > 0 {
        final_rows.push(build_total_row(plan));
    }

    if final_rows.is_empty() {
        return RtVal::Scalar(CellValue::Error(CalcError::Calc));
    }
    let r_out = final_rows.len() as u32;
    let c_out = out_cols as u16;
    let mut flat = Vec::with_capacity(final_rows.len() * out_cols);
    for r in final_rows {
        flat.extend(r);
    }
    match ArrayGrid::new(r_out, c_out, flat) {
        Ok(g) => RtVal::Array(g),
        Err(e) => RtVal::Scalar(CellValue::Error(e)),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_pivotby_rt(
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
    date_1904: bool,
) -> RtVal {
    if args.len() < 4 || args.len() > 11 {
        return RtVal::Scalar(CellValue::Error(CalcError::Value));
    }
    let rf = match rt_to_grid(eval_rt(
        &args[0],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )) {
        Ok(g) => g,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let cf = match rt_to_grid(eval_rt(
        &args[1],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )) {
        Ok(g) => g,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let vf = match rt_to_grid(eval_rt(
        &args[2],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )) {
        Ok(g) => g,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    if rf.rows != cf.rows || rf.rows != vf.rows || rf.rows == 0 || cf.cols != 1 || vf.cols != 1 {
        return RtVal::Scalar(CellValue::Error(CalcError::Value));
    }
    let reducer = match resolve_agg_reducer(&args[3], current_sheet, caller, wb, plan, env, depth) {
        Ok(r) => r,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let mut opt_i32 = |idx: usize, def: i32| -> Result<i32, CalcError> {
        match args.get(idx) {
            None | Some(Expr::Omitted) => Ok(def),
            Some(e) => Ok(coerce_num(&eval_arg_scalar(
                e,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ))?
            .trunc() as i32),
        }
    };
    let field_headers = match opt_i32(4, 0) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let row_total_depth = match opt_i32(5, 1) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let _row_sort = match opt_i32(6, 0) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let col_total_depth = match opt_i32(7, 1) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let _col_sort = match opt_i32(8, 0) {
        Ok(v) => v,
        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
    };
    let filter_grid = match args.get(9) {
        None | Some(Expr::Omitted) => None,
        Some(e) => match rt_to_grid(eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1)) {
            Ok(g) => {
                if g.rows != rf.rows || g.cols != 1 {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                Some(g)
            }
            Err(err) => return RtVal::Scalar(CellValue::Error(err)),
        },
    };

    let auto_has_hdr = rf.rows >= 2
        && matches!(vf.get(0, 0), CellValue::Text(_))
        && matches!(vf.get(1, 0), CellValue::Number(_));
    let has_hdr = match field_headers {
        0 => auto_has_hdr,
        1 | 3 => true,
        2 => false,
        _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
    };
    let start_r = if has_hdr { 1u32 } else { 0u32 };

    let mut row_keys: Vec<Vec<CellValue>> = Vec::new();
    let mut row_map: std::collections::HashMap<Vec<String>, usize> =
        std::collections::HashMap::new();
    let mut col_keys: Vec<CellValue> = Vec::new();
    let mut col_map: std::collections::HashMap<Vec<String>, usize> =
        std::collections::HashMap::new();
    let mut valid_records: Vec<(usize, usize, CellValue)> = Vec::new();
    let mut all_vals: Vec<CellValue> = Vec::new();

    for r in start_r..rf.rows {
        if let Some(ref fg) = filter_grid {
            match coerce_bool(fg.get(r, 0)) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            }
        }
        let rk: Vec<CellValue> = (0..rf.cols).map(|c| rf.get(r, c).clone()).collect();
        let ck = cf.get(r, 0).clone();
        if rk.iter().all(|v| v.is_blank()) && ck.is_blank() {
            continue;
        }
        let r_norm = group_key_norm(&rk);
        let ri = if let Some(&idx) = row_map.get(&r_norm) {
            idx
        } else {
            let idx = row_keys.len();
            row_map.insert(r_norm, idx);
            row_keys.push(rk);
            idx
        };
        let c_norm = group_key_norm(std::slice::from_ref(&ck));
        let ci = if let Some(&idx) = col_map.get(&c_norm) {
            idx
        } else {
            let idx = col_keys.len();
            col_map.insert(c_norm, idx);
            col_keys.push(ck);
            idx
        };
        let v = vf.get(r, 0).clone();
        all_vals.push(v.clone());
        valid_records.push((ri, ci, v));
    }

    let mut r_perm: Vec<usize> = (0..row_keys.len()).collect();
    r_perm.sort_by(|&a, &b| {
        for (ka, kb) in row_keys[a]
            .iter()
            .zip(row_keys[b].iter())
            .take(rf.cols as usize)
        {
            let ord = compare_values(ka, kb);
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
        std::cmp::Ordering::Equal
    });
    let mut c_perm: Vec<usize> = (0..col_keys.len()).collect();
    c_perm.sort_by(|&a, &b| compare_values(&col_keys[a], &col_keys[b]));

    let show_col_tot = col_total_depth != 0;
    let show_row_tot = row_total_depth != 0;
    let out_cols = (rf.cols as usize) + c_perm.len() + if show_col_tot { 1 } else { 0 };
    if out_cols == 0 || out_cols > EXCEL_MAX_COLS as usize {
        return RtVal::Scalar(CellValue::Error(CalcError::Value));
    }

    let mut grid_rows: Vec<Vec<CellValue>> = Vec::new();
    let mut top_hdr = Vec::with_capacity(out_cols);
    for c in 0..rf.cols {
        top_hdr.push(if field_headers == 3 && has_hdr {
            rf.get(0, c).clone()
        } else {
            CellValue::Blank
        });
    }
    for &ci in &c_perm {
        top_hdr.push(col_keys[ci].clone());
    }
    if show_col_tot {
        top_hdr.push(CellValue::Text("Total".to_owned()));
    }
    grid_rows.push(top_hdr);

    for &ri in &r_perm {
        let mut row_cells = row_keys[ri].clone();
        let mut row_all: Vec<CellValue> = Vec::new();
        for &ci in &c_perm {
            let bucket: Vec<CellValue> = valid_records
                .iter()
                .filter(|(r_i, c_i, _)| *r_i == ri && *c_i == ci)
                .map(|(_, _, v)| v.clone())
                .collect();
            row_all.extend(bucket.iter().cloned());
            if bucket.is_empty() {
                row_cells.push(CellValue::Blank);
            } else {
                row_cells.push(apply_agg_reducer(
                    &reducer,
                    &bucket,
                    &all_vals,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                    date_1904,
                ));
            }
        }
        if show_col_tot {
            row_cells.push(apply_agg_reducer(
                &reducer,
                &row_all,
                &all_vals,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                date_1904,
            ));
        }
        grid_rows.push(row_cells);
    }

    if show_row_tot {
        let mut tot_row = vec![CellValue::Blank; rf.cols as usize];
        tot_row[0] = CellValue::Text("Total".to_owned());
        for &ci in &c_perm {
            let col_bucket: Vec<CellValue> = valid_records
                .iter()
                .filter(|(_, c_i, _)| *c_i == ci)
                .map(|(_, _, v)| v.clone())
                .collect();
            tot_row.push(apply_agg_reducer(
                &reducer,
                &col_bucket,
                &all_vals,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                date_1904,
            ));
        }
        if show_col_tot {
            tot_row.push(apply_agg_reducer(
                &reducer,
                &all_vals,
                &all_vals,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                date_1904,
            ));
        }
        grid_rows.push(tot_row);
    }

    let r_out = grid_rows.len() as u32;
    let c_out = out_cols as u16;
    let mut flat = Vec::with_capacity(grid_rows.len() * out_cols);
    for r in grid_rows {
        flat.extend(r);
    }
    match ArrayGrid::new(r_out, c_out, flat) {
        Ok(g) => RtVal::Array(g),
        Err(e) => RtVal::Scalar(CellValue::Error(e)),
    }
}
