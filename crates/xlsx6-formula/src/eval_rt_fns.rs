#![forbid(unsafe_code)]

use crate::{
    array_val, cell_val_to_expr, cell_val_to_expr_keep_blank, coerce_bool, coerce_num, coerce_text,
    collect_numbers_from_args, compare_values, eval_arg_scalar, eval_env_arg,
    eval_implicit_intersection, eval_indirect_ref, eval_offset_ref, eval_rt, eval_rt_mode,
    eval_scalar_fns, extract_ident_name, fn_bond_regex, fn_cjk_ets_pivot, fn_lookup_db,
    fn_special_dist, intersect_rect_at_caller, invoke_lambda, is_elementwise_liftable,
    map_unary_rt, resolve_rect_arg, rt_to_grid, rt_to_scalar, sample_broadcast,
    try_materialize_sheet_rect, try_resolve_multi_rects, ArrayGrid, Expr, LambdaVal, LexicalEnv,
    QueryPlanContext, RtVal, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_function_rt(
    name: &str,
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
    in_array_ctx: bool,
) -> RtVal {
    let date_1904 = wb.date_1904();

    match name {
        "LET" => {
            if args.len() < 3 || args.len() % 2 == 0 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut local_env = env.clone();
            for pair in args[..args.len() - 1].chunks(2) {
                let var_name = match extract_ident_name(&pair[0]) {
                    Some(v) => v,
                    None => return RtVal::Scalar(CellValue::Error(CalcError::Name)),
                };
                let bound = eval_env_arg(
                    &pair[1],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    &local_env,
                    depth + 1,
                );
                local_env.insert(var_name, bound);
            }
            let body_expr = match args.last() {
                Some(e) => e,
                None => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            return eval_rt(
                body_expr,
                current_sheet,
                caller,
                wb,
                plan,
                &local_env,
                depth + 1,
            );
        }
        "LAMBDA" => {
            if args.is_empty() {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut params = Vec::with_capacity(args.len() - 1);
            for p in &args[..args.len() - 1] {
                let pname = match extract_ident_name(p) {
                    Some(v) => v,
                    None => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                };
                params.push(pname);
            }
            let body_expr = match args.last() {
                Some(e) => e.clone(),
                None => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            return RtVal::Lambda(LambdaVal {
                params,
                body: Box::new(body_expr),
                captured: env.clone(),
            });
        }
        "ISOMITTED" => {
            if args.len() != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let v = eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1);
            return RtVal::Scalar(CellValue::Bool(matches!(v, RtVal::Omitted)));
        }
        "MAP" => {
            if args.len() < 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let last_arg = match args.last() {
                Some(e) => e,
                None => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            let lam = match eval_rt(last_arg, current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Lambda(l) => l,
                _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            let mut grids = Vec::with_capacity(args.len() - 1);
            for a in &args[..args.len() - 1] {
                match rt_to_grid(eval_rt(a, current_sheet, caller, wb, plan, env, depth + 1)) {
                    Ok(g) => grids.push(g),
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                }
            }
            let r_cnt = grids[0].rows;
            let c_cnt = grids[0].cols;
            if grids.iter().any(|g| g.rows != r_cnt || g.cols != c_cnt) {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut out = Vec::with_capacity((r_cnt as usize) * (c_cnt as usize));
            for r in 0..r_cnt {
                for c in 0..c_cnt {
                    let call_args: Vec<RtVal> = grids
                        .iter()
                        .map(|g| RtVal::Scalar(g.get(r, c).clone()))
                        .collect();
                    out.push(rt_to_scalar(invoke_lambda(
                        &lam,
                        &call_args,
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        depth + 1,
                    )));
                }
            }
            return RtVal::Array(ArrayGrid {
                rows: r_cnt,
                cols: c_cnt,
                data: out,
            });
        }
        "REDUCE" | "SCAN" => {
            if args.len() != 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut acc = match eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Omitted => RtVal::Scalar(CellValue::Blank),
                other => other,
            };
            let grid = match rt_to_grid(eval_rt(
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
            let lam = match eval_rt(&args[2], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Lambda(l) => l,
                _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            let mut scan_out = Vec::with_capacity(grid.data.len());
            for item in &grid.data {
                acc = invoke_lambda(
                    &lam,
                    &[acc, RtVal::Scalar(item.clone())],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    depth + 1,
                );
                if name == "SCAN" {
                    scan_out.push(rt_to_scalar(acc.clone()));
                }
            }
            return if name == "SCAN" {
                RtVal::Array(ArrayGrid {
                    rows: grid.rows,
                    cols: grid.cols,
                    data: scan_out,
                })
            } else {
                acc
            };
        }
        "BYROW" | "BYCOL" => {
            if args.len() != 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let grid = match rt_to_grid(eval_rt(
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
            let lam = match eval_rt(&args[1], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Lambda(l) => l,
                _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            if name == "BYROW" {
                let mut out = Vec::with_capacity(grid.rows as usize);
                for r in 0..grid.rows {
                    let mut row_vals = Vec::with_capacity(grid.cols as usize);
                    for c in 0..grid.cols {
                        row_vals.push(grid.get(r, c).clone());
                    }
                    let slice = ArrayGrid {
                        rows: 1,
                        cols: grid.cols,
                        data: row_vals,
                    };
                    out.push(rt_to_scalar(invoke_lambda(
                        &lam,
                        &[RtVal::Array(slice)],
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        depth + 1,
                    )));
                }
                return RtVal::Array(ArrayGrid {
                    rows: grid.rows,
                    cols: 1,
                    data: out,
                });
            } else {
                let mut out = Vec::with_capacity(grid.cols as usize);
                for c in 0..grid.cols {
                    let mut col_vals = Vec::with_capacity(grid.rows as usize);
                    for r in 0..grid.rows {
                        col_vals.push(grid.get(r, c).clone());
                    }
                    let slice = ArrayGrid {
                        rows: grid.rows,
                        cols: 1,
                        data: col_vals,
                    };
                    out.push(rt_to_scalar(invoke_lambda(
                        &lam,
                        &[RtVal::Array(slice)],
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        depth + 1,
                    )));
                }
                return RtVal::Array(ArrayGrid {
                    rows: 1,
                    cols: grid.cols,
                    data: out,
                });
            }
        }
        "MAKEARRAY" => {
            if args.len() != 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let r_cnt = match coerce_num(&eval_arg_scalar(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            )) {
                Ok(n) if n.is_finite() && n >= 1.0 && n.trunc() <= (EXCEL_MAX_ROWS as f64) => {
                    n.trunc() as u32
                }
                Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let c_cnt = match coerce_num(&eval_arg_scalar(
                &args[1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            )) {
                Ok(n) if n.is_finite() && n >= 1.0 && n.trunc() <= (EXCEL_MAX_COLS as f64) => {
                    n.trunc() as u16
                }
                Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let total_cells = match (r_cnt as usize).checked_mul(c_cnt as usize) {
                Some(t) if t <= array_val::MAX_ARRAY_CELL_BUDGET => t,
                _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            let lam = match eval_rt(&args[2], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Lambda(l) => l,
                _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            let mut out = Vec::with_capacity(total_cells);
            for r in 1..=r_cnt {
                for c in 1..=c_cnt {
                    out.push(rt_to_scalar(invoke_lambda(
                        &lam,
                        &[
                            RtVal::Scalar(CellValue::Number(r as f64)),
                            RtVal::Scalar(CellValue::Number(c as f64)),
                        ],
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        depth + 1,
                    )));
                }
            }
            return RtVal::Array(ArrayGrid {
                rows: r_cnt,
                cols: c_cnt,
                data: out,
            });
        }
        "SEQUENCE" => {
            if args.is_empty() || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut get_opt = |idx: usize, def: f64| -> Result<f64, CalcError> {
                match args.get(idx) {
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
                let r = get_opt(0, 1.0)?;
                let c = get_opt(1, 1.0)?;
                let start = get_opt(2, 1.0)?;
                let step = get_opt(3, 1.0)?;
                array_val::fn_sequence(r, c, start, step)
            })();
            return match res {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "TRANSPOSE" => {
            if args.len() != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            return match rt_to_grid(eval_rt(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => match g.try_transpose() {
                    Ok(t) => RtVal::Array(t),
                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                },
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "VSTACK" | "HSTACK" => {
            if args.is_empty() {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut grids = Vec::with_capacity(args.len());
            for a in args {
                match rt_to_grid(eval_rt(a, current_sheet, caller, wb, plan, env, depth + 1)) {
                    Ok(g) => grids.push(g),
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                }
            }
            let res = if name == "VSTACK" {
                array_val::fn_vstack(&grids)
            } else {
                array_val::fn_hstack(&grids)
            };
            return match res {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "TOCOL" | "TOROW" => {
            if args.is_empty() || args.len() > 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let grid = match rt_to_grid(eval_rt(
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
            let ignore = match args.get(1) {
                None | Some(Expr::Omitted) => 0,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let by_col = match args.get(2) {
                None | Some(Expr::Omitted) => false,
                Some(e) => match coerce_bool(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(b) => b,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            return match array_val::fn_tocol_torow(&grid, ignore, by_col, name == "TOROW") {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "TAKE" | "DROP" => {
            if args.len() < 2 || args.len() > 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let grid = match rt_to_grid(eval_rt(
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
            let rp = match args.get(1) {
                None | Some(Expr::Omitted) => None,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => Some(n.trunc() as i32),
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let cp = match args.get(2) {
                None | Some(Expr::Omitted) => None,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => Some(n.trunc() as i32),
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            return match array_val::fn_take_or_drop(&grid, rp, cp, name == "DROP") {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "UNIQUE" => {
            if args.is_empty() || args.len() > 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let grid = match rt_to_grid(eval_rt(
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
            let by_col = match args.get(1) {
                None | Some(Expr::Omitted) => false,
                Some(e) => match coerce_bool(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(b) => b,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let once = match args.get(2) {
                None | Some(Expr::Omitted) => false,
                Some(e) => match coerce_bool(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(b) => b,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            return match array_val::fn_unique(&grid, by_col, once) {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "FILTER" => {
            if args.len() < 2 || args.len() > 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let arr = match rt_to_grid(eval_rt(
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
            let inc = match rt_to_grid(eval_rt(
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
            if inc.rows == arr.rows && inc.cols == 1 {
                let mut kept = Vec::new();
                for r in 0..arr.rows {
                    match coerce_bool(inc.get(r, 0)) {
                        Ok(true) => {
                            for c in 0..arr.cols {
                                kept.push(arr.get(r, c).clone());
                            }
                        }
                        Ok(false) => {}
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    }
                }
                if kept.is_empty() {
                    return if args.len() == 3 {
                        eval_rt(&args[2], current_sheet, caller, wb, plan, env, depth + 1)
                    } else {
                        RtVal::Scalar(CellValue::Error(CalcError::Calc))
                    };
                }
                let out_r = (kept.len() / (arr.cols as usize)) as u32;
                return RtVal::Array(ArrayGrid {
                    rows: out_r,
                    cols: arr.cols,
                    data: kept,
                });
            } else if inc.cols == arr.cols && inc.rows == 1 {
                let tr_arr = match arr.try_transpose() {
                    Ok(t) => t,
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                };
                let tr_inc = match inc.try_transpose() {
                    Ok(t) => t,
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                };
                let mut kept = Vec::new();
                for r in 0..tr_arr.rows {
                    match coerce_bool(tr_inc.get(r, 0)) {
                        Ok(true) => {
                            for c in 0..tr_arr.cols {
                                kept.push(tr_arr.get(r, c).clone());
                            }
                        }
                        Ok(false) => {}
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    }
                }
                if kept.is_empty() {
                    return if args.len() == 3 {
                        eval_rt(&args[2], current_sheet, caller, wb, plan, env, depth + 1)
                    } else {
                        RtVal::Scalar(CellValue::Error(CalcError::Calc))
                    };
                }
                let out_r = (kept.len() / (tr_arr.cols as usize)) as u32;
                return RtVal::Array(
                    ArrayGrid {
                        rows: out_r,
                        cols: tr_arr.cols,
                        data: kept,
                    }
                    .transpose(),
                );
            }
            return RtVal::Scalar(CellValue::Error(CalcError::Value));
        }
        "SORT" => {
            if args.is_empty() || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let arr = match rt_to_grid(eval_rt(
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
            let sort_idx = match args.get(1) {
                None | Some(Expr::Omitted) => 1usize,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) if n >= 1.0 => n.trunc() as usize,
                    _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                },
            };
            let order = match args.get(2) {
                None | Some(Expr::Omitted) => 1i32,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let by_col = match args.get(3) {
                None | Some(Expr::Omitted) => false,
                Some(e) => match coerce_bool(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(b) => b,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let work = if by_col {
                match arr.try_transpose() {
                    Ok(t) => t,
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                }
            } else {
                arr
            };
            if !matches!(order, 1 | -1) || sort_idx > work.cols as usize {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut rows_vec: Vec<Vec<CellValue>> = (0..work.rows)
                .map(|r| (0..work.cols).map(|c| work.get(r, c).clone()).collect())
                .collect();
            let k = sort_idx - 1;
            rows_vec.sort_by(|ra, rb| {
                let ord = compare_values(&ra[k], &rb[k]);
                if order < 0 {
                    ord.reverse()
                } else {
                    ord
                }
            });
            let data: Vec<CellValue> = rows_vec.into_iter().flatten().collect();
            let res_grid = ArrayGrid {
                rows: work.rows,
                cols: work.cols,
                data,
            };
            return if by_col {
                match res_grid.try_transpose() {
                    Ok(t) => RtVal::Array(t),
                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                }
            } else {
                RtVal::Array(res_grid)
            };
        }
        "SORTBY" => {
            if args.len() < 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let arr = match rt_to_grid(eval_rt(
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
            let first_by = match rt_to_grid(eval_rt(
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
            let by_col = if first_by.rows == 1 && first_by.cols == arr.cols && arr.rows != 1 {
                true
            } else if first_by.cols == 1 && first_by.rows == arr.rows {
                false
            } else if first_by.rows == 1 && first_by.cols == arr.cols {
                true
            } else {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            };
            let work = if by_col {
                match arr.try_transpose() {
                    Ok(t) => t,
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                }
            } else {
                arr
            };
            let n_len = work.rows as usize;

            let mut keys_and_orders: Vec<(Vec<CellValue>, i32)> = Vec::new();
            let mut idx = 1usize;
            while idx < args.len() {
                let bg = match rt_to_grid(eval_rt(
                    &args[idx],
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
                if (by_col && (bg.rows != 1 || bg.cols as usize != n_len))
                    || (!by_col && (bg.cols != 1 || bg.rows as usize != n_len))
                {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                let ord = if idx + 1 < args.len() {
                    match &args[idx + 1] {
                        Expr::Omitted => 1i32,
                        e => match coerce_num(&eval_arg_scalar(
                            e,
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            env,
                            depth,
                        )) {
                            Ok(n) => n.trunc() as i32,
                            Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                        },
                    }
                } else {
                    1i32
                };
                if !matches!(ord, 1 | -1) {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                keys_and_orders.push((bg.data, ord));
                idx += 2;
            }

            let mut perm: Vec<usize> = (0..n_len).collect();
            perm.sort_by(|&ia, &ib| {
                for (kvec, ord) in &keys_and_orders {
                    let c = compare_values(&kvec[ia], &kvec[ib]);
                    if c != std::cmp::Ordering::Equal {
                        return if *ord < 0 { c.reverse() } else { c };
                    }
                }
                std::cmp::Ordering::Equal
            });
            let mut data = Vec::with_capacity((work.rows as usize) * (work.cols as usize));
            for r_i in perm {
                for c in 0..work.cols {
                    data.push(work.get(r_i as u32, c).clone());
                }
            }
            let res_grid = ArrayGrid {
                rows: work.rows,
                cols: work.cols,
                data,
            };
            return if by_col {
                match res_grid.try_transpose() {
                    Ok(t) => RtVal::Array(t),
                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                }
            } else {
                RtVal::Array(res_grid)
            };
        }
        "MMULT" => {
            if args.len() != 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let a = match rt_to_grid(eval_rt(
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
            let b = match rt_to_grid(eval_rt(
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
            return match array_val::fn_mmult(&a, &b) {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "MUNIT" => {
            if args.len() != 1 || matches!(args[0], Expr::Omitted) {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let v = eval_arg_scalar(&args[0], current_sheet, caller, wb, plan, env, depth);
            if v.is_blank() {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let dim = match coerce_num(&v) {
                Ok(n) => n,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            return match array_val::fn_munit(dim) {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "MINVERSE" => {
            if args.len() != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let g = match rt_to_grid(eval_rt(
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
            return match array_val::fn_minverse(&g) {
                Ok(inv) => RtVal::Array(inv),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "MDETERM" => {
            if args.len() != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let g = match rt_to_grid(eval_rt(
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
            return match array_val::fn_mdeterm(&g) {
                Ok(d) => RtVal::Scalar(CellValue::Number(d)),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "WRAPROWS" | "WRAPCOLS" => {
            if args.len() < 2
                || args.len() > 3
                || matches!(args[0], Expr::Omitted)
                || matches!(args[1], Expr::Omitted)
            {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let g = match rt_to_grid(eval_rt(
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
            let wv = eval_arg_scalar(&args[1], current_sheet, caller, wb, plan, env, depth);
            let wf = match coerce_num(&wv) {
                Ok(n) => n,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let pad = match args.get(2) {
                None | Some(Expr::Omitted) => CellValue::Error(CalcError::NotAvailable),
                Some(pe) => eval_arg_scalar(pe, current_sheet, caller, wb, plan, env, depth),
            };
            return match array_val::fn_wraprows_wrapcols(&g, wf, pad, name == "WRAPCOLS") {
                Ok(out) => RtVal::Array(out),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "CHOOSECOLS" | "CHOOSEROWS" => {
            if args.len() < 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let g = match rt_to_grid(eval_rt(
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
            let mut idxs = Vec::new();
            for a in &args[1..] {
                match eval_rt(a, current_sheet, caller, wb, plan, env, depth + 1) {
                    RtVal::Omitted => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                    RtVal::Scalar(v) => match coerce_num(&v) {
                        Ok(n) => idxs.push(n.trunc() as i32),
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    },
                    RtVal::Array(ig) => {
                        for v in &ig.data {
                            match coerce_num(v) {
                                Ok(n) => idxs.push(n.trunc() as i32),
                                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                            }
                        }
                    }
                    RtVal::Lambda(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                }
            }
            return match array_val::fn_choosecols_chooserows(&g, &idxs, name == "CHOOSECOLS") {
                Ok(out) => RtVal::Array(out),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "EXPAND" => {
            if args.len() < 2 || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let g = match rt_to_grid(eval_rt(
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
            let rows_opt = match args.get(1) {
                None | Some(Expr::Omitted) => None,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => Some(n.trunc() as i64),
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let cols_opt = match args.get(2) {
                None | Some(Expr::Omitted) => None,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => Some(n.trunc() as i64),
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let pad = match args.get(3) {
                None | Some(Expr::Omitted) => CellValue::Error(CalcError::NotAvailable),
                Some(pe) => eval_arg_scalar(pe, current_sheet, caller, wb, plan, env, depth),
            };
            return match array_val::fn_expand(&g, rows_opt, cols_opt, pad) {
                Ok(out) => RtVal::Array(out),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "TRIMRANGE" => {
            if args.is_empty() || args.len() > 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let trim_r = match args.get(1) {
                None | Some(Expr::Omitted) => 3i32,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let trim_c = match args.get(2) {
                None | Some(Expr::Omitted) => 3i32,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            if !(0..=3).contains(&trim_r) || !(0..=3).contains(&trim_c) {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            if let Ok((_, sh, rect)) =
                resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                let mut min_r = u32::MAX;
                let mut max_r = 0u32;
                let mut min_c = u16::MAX;
                let mut max_c = 0u16;
                for (addr, cell) in sh.iter_populated_in_rect(
                    rect.min_row,
                    rect.min_col,
                    rect.max_row,
                    rect.max_col,
                ) {
                    if !cell.value.is_blank() {
                        min_r = min_r.min(addr.row);
                        max_r = max_r.max(addr.row);
                        min_c = min_c.min(addr.col);
                        max_c = max_c.max(addr.col);
                    }
                }
                if max_r == 0 {
                    return RtVal::Scalar(CellValue::Error(CalcError::Calc));
                }
                let r1 = if (trim_r & 1) != 0 {
                    min_r
                } else {
                    rect.min_row
                };
                let r2 = if (trim_r & 2) != 0 {
                    max_r
                } else {
                    rect.max_row
                };
                let c1 = if (trim_c & 1) != 0 {
                    min_c
                } else {
                    rect.min_col
                };
                let c2 = if (trim_c & 2) != 0 {
                    max_c
                } else {
                    rect.max_col
                };
                if let Ok(tr) = CellRect::new(r1, c1, r2, c2) {
                    return match try_materialize_sheet_rect(sh, tr) {
                        Ok(g) => RtVal::Array(g),
                        Err(e) => RtVal::Scalar(CellValue::Error(e)),
                    };
                }
            }
            return RtVal::Scalar(CellValue::Error(CalcError::Value));
        }
        "MODE.MULT" => {
            if args.is_empty() {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            return match collect_numbers_from_args(
                args,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            )
            .and_then(|nums| fn_special_dist::fn_mode_mult(&nums))
            {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "FREQUENCY" => {
            if args.len() != 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let data = match collect_numbers_from_args(
                &args[0..1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(v) => v,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let bins = match collect_numbers_from_args(
                &args[1..2],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            ) {
                Ok(v) => v,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            return match fn_special_dist::fn_frequency(&data, &bins) {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "INDEX" => {
            if args.len() < 2 || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let r_idx = match args.get(1) {
                None | Some(Expr::Omitted) => 0i64,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) if n >= 0.0 => n.trunc() as i64,
                    Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let c_opt = match args.get(2) {
                None | Some(Expr::Omitted) => None,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) if n >= 0.0 => Some(n.trunc() as i64),
                    Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let area_idx = match args.get(3) {
                None | Some(Expr::Omitted) => 1i64,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) if n >= 1.0 => n.trunc() as i64,
                    Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            if let Some(m_res) =
                try_resolve_multi_rects(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                let areas = match m_res {
                    Ok(a) => a,
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                };
                if area_idx < 1 || (area_idx as usize) > areas.len() {
                    return RtVal::Scalar(CellValue::Error(CalcError::Ref));
                }
                let (sheet, base) = areas[(area_idx - 1) as usize];
                let (eff_r, eff_c) = if base.min_row == base.max_row
                    && base.max_col > base.min_col
                    && args.len() == 2
                {
                    (1i64, r_idx)
                } else {
                    (
                        r_idx,
                        c_opt.unwrap_or(if base.min_col == base.max_col { 1 } else { 0 }),
                    )
                };
                let r_cnt = (base.max_row - base.min_row + 1) as i64;
                let c_cnt = (base.max_col - base.min_col + 1) as i64;
                if eff_r < 0 || eff_r > r_cnt || eff_c < 0 || eff_c > c_cnt {
                    return RtVal::Scalar(CellValue::Error(CalcError::Ref));
                }
                let (r1, r2) = if eff_r == 0 {
                    (base.min_row, base.max_row)
                } else {
                    let rr = base.min_row + (eff_r as u32) - 1;
                    (rr, rr)
                };
                let (c1, c2) = if eff_c == 0 {
                    (base.min_col, base.max_col)
                } else {
                    let cc = base.min_col + (eff_c as u16) - 1;
                    (cc, cc)
                };
                return match CellRect::new(r1, c1, r2, c2) {
                    Ok(sub) if sub.cell_area() == 1 => RtVal::Scalar(sheet.get_value(CellAddr {
                        row: sub.min_row,
                        col: sub.min_col,
                    })),
                    Ok(sub) => {
                        if !in_array_ctx {
                            RtVal::Scalar(intersect_rect_at_caller(sheet, sub, caller))
                        } else {
                            match try_materialize_sheet_rect(sheet, sub) {
                                Ok(g) => RtVal::Array(g),
                                Err(e) => RtVal::Scalar(CellValue::Error(e)),
                            }
                        }
                    }
                    Err(_) => RtVal::Scalar(CellValue::Error(CalcError::Ref)),
                };
            }
            if area_idx != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Ref));
            }
            let g = match rt_to_grid(eval_rt(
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
            let (eff_r, eff_c) = if g.rows == 1 && g.cols > 1 && args.len() == 2 {
                (1i64, r_idx)
            } else {
                (r_idx, c_opt.unwrap_or(if g.cols == 1 { 1 } else { 0 }))
            };
            if eff_r < 0 || eff_r > (g.rows as i64) || eff_c < 0 || eff_c > (g.cols as i64) {
                return RtVal::Scalar(CellValue::Error(CalcError::Ref));
            }
            let r_range = if eff_r == 0 {
                0..g.rows
            } else {
                (eff_r as u32 - 1)..(eff_r as u32)
            };
            let c_range = if eff_c == 0 {
                0..g.cols
            } else {
                (eff_c as u16 - 1)..(eff_c as u16)
            };
            let out_r = r_range.end - r_range.start;
            let out_c = c_range.end - c_range.start;
            let mut data = Vec::with_capacity((out_r as usize) * (out_c as usize));
            for r in r_range {
                for c in c_range.clone() {
                    data.push(g.get(r, c).clone());
                }
            }
            if out_r == 1 && out_c == 1 {
                return RtVal::Scalar(data.into_iter().next().unwrap_or(CellValue::Blank));
            }
            return RtVal::Array(ArrayGrid {
                rows: out_r,
                cols: out_c,
                data,
            });
        }
        "XLOOKUP" => {
            if args.len() < 3 || args.len() > 6 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let needle_rt = match eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                RtVal::Omitted => RtVal::Scalar(CellValue::Blank),
                other => other,
            };
            let fast_mm_zero = match args.get(4) {
                None | Some(Expr::Omitted) => true,
                Some(Expr::Number(n)) => *n == 0.0,
                _ => false,
            };
            let fast_sm_one = match args.get(5) {
                None | Some(Expr::Omitted) => true,
                Some(Expr::Number(n)) => *n == 1.0,
                _ => false,
            };
            if fast_mm_zero && fast_sm_one {
                if let RtVal::Scalar(ref nv) = needle_rt {
                    if !nv.is_blank() && !matches!(nv, CellValue::Error(_)) {
                        if let (Ok((l_sid, l_sh, l_r)), Ok((_, r_sh, r_r))) = (
                            resolve_rect_arg(
                                &args[1],
                                current_sheet,
                                caller,
                                wb,
                                plan,
                                env,
                                depth + 1,
                            ),
                            resolve_rect_arg(
                                &args[2],
                                current_sheet,
                                caller,
                                wb,
                                plan,
                                env,
                                depth + 1,
                            ),
                        ) {
                            let l_h = l_r.max_row - l_r.min_row + 1;
                            let l_w = l_r.max_col - l_r.min_col + 1;
                            let r_h = r_r.max_row - r_r.min_row + 1;
                            if l_w == 1 && l_h > 1 && l_h == r_h {
                                return match plan.probe_exact_col_match(
                                    l_sid,
                                    l_sh,
                                    l_r.min_col,
                                    l_r.min_row,
                                    l_r.max_row,
                                    nv,
                                ) {
                                    Ok(found_row) => {
                                        let target_row = r_r.min_row + (found_row - l_r.min_row);
                                        let row_rect = CellRect {
                                            min_row: target_row,
                                            max_row: target_row,
                                            min_col: r_r.min_col,
                                            max_col: r_r.max_col,
                                        };
                                        match try_materialize_sheet_rect(r_sh, row_rect) {
                                            Ok(mut sl) => {
                                                for cell in &mut sl.data {
                                                    if matches!(cell, CellValue::Blank) {
                                                        *cell = CellValue::Number(0.0);
                                                    }
                                                }
                                                RtVal::Array(sl)
                                            }
                                            Err(e) => RtVal::Scalar(CellValue::Error(e)),
                                        }
                                    }
                                    Err(CalcError::NotAvailable) => match args.get(3) {
                                        None | Some(Expr::Omitted) => {
                                            RtVal::Scalar(CellValue::Error(CalcError::NotAvailable))
                                        }
                                        Some(fe) => eval_rt(
                                            fe,
                                            current_sheet,
                                            caller,
                                            wb,
                                            plan,
                                            env,
                                            depth + 1,
                                        ),
                                    },
                                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                                };
                            }
                        }
                    }
                }
            }
            let (look_grid, ret_grid) = if let (Ok((_, l_sh, mut l_r)), Ok((_, r_sh, mut r_r))) = (
                resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1),
                resolve_rect_arg(&args[2], current_sheet, caller, wb, plan, env, depth + 1),
            ) {
                let l_h = l_r.max_row - l_r.min_row + 1;
                let l_w = l_r.max_col - l_r.min_col + 1;
                if l_h != 1 && l_w != 1 {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                let r_h = r_r.max_row - r_r.min_row + 1;
                let r_w = r_r.max_col - r_r.min_col + 1;
                let vert = if l_h == 1 && l_w == 1 {
                    r_h >= r_w as u32
                } else {
                    l_w == 1
                };
                if vert && l_h != r_h {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                if !vert && l_w != r_w {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                if vert && l_r.min_row == 1 && l_r.max_row == EXCEL_MAX_ROWS {
                    let e1 = l_sh.extent().map(|e| e.max_row).unwrap_or(1);
                    let e2 = r_sh.extent().map(|e| e.max_row).unwrap_or(1);
                    let cap = (e1.max(e2) + 1).min(EXCEL_MAX_ROWS);
                    l_r.max_row = cap;
                    r_r.max_row = cap;
                } else if !vert && l_r.min_col == 1 && l_r.max_col == EXCEL_MAX_COLS {
                    let e1 = l_sh.extent().map(|e| e.max_col).unwrap_or(1);
                    let e2 = r_sh.extent().map(|e| e.max_col).unwrap_or(1);
                    let cap = (e1.max(e2) + 1).min(EXCEL_MAX_COLS);
                    l_r.max_col = cap;
                    r_r.max_col = cap;
                }
                {
                    let lg = match try_materialize_sheet_rect(l_sh, l_r) {
                        Ok(g) => g,
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    };
                    let rg = match try_materialize_sheet_rect(r_sh, r_r) {
                        Ok(g) => g,
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    };
                    (lg, rg)
                }
            } else {
                let lg = match rt_to_grid(eval_rt(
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
                let rg = match rt_to_grid(eval_rt(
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
                if lg.rows != 1 && lg.cols != 1 {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                let vert = if lg.rows == 1 && lg.cols == 1 {
                    rg.rows >= rg.cols as u32
                } else {
                    lg.cols == 1
                };
                if (vert && lg.rows != rg.rows) || (!vert && lg.cols != rg.cols) {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                (lg, rg)
            };
            let is_vert = if look_grid.rows == 1 && look_grid.cols == 1 {
                ret_grid.rows >= ret_grid.cols as u32
            } else {
                look_grid.cols == 1
            };
            let match_mode = match args.get(4) {
                None | Some(Expr::Omitted) => 0,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let search_mode = match args.get(5) {
                None | Some(Expr::Omitted) => 1,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };

            if let RtVal::Array(ng) = needle_rt {
                let mut out = Vec::with_capacity(ng.data.len());
                for nv in &ng.data {
                    match fn_lookup_db::fn_xmatch_index(
                        nv,
                        &look_grid.data,
                        match_mode,
                        search_mode,
                    )
                    .and_then(|idx| fn_lookup_db::fn_xlookup_slice(&ret_grid, is_vert, idx))
                    {
                        Ok(sl) => out.push(sl.top_left()),
                        Err(CalcError::NotAvailable) => {
                            let fb = match args.get(3) {
                                None | Some(Expr::Omitted) => {
                                    CellValue::Error(CalcError::NotAvailable)
                                }
                                Some(fe) => {
                                    eval_arg_scalar(fe, current_sheet, caller, wb, plan, env, depth)
                                }
                            };
                            out.push(fb);
                        }
                        Err(e) => out.push(CellValue::Error(e)),
                    }
                }
                return RtVal::Array(ArrayGrid {
                    rows: ng.rows,
                    cols: ng.cols,
                    data: out,
                });
            }

            let needle = rt_to_scalar(needle_rt);
            return match fn_lookup_db::fn_xmatch_index(
                &needle,
                &look_grid.data,
                match_mode,
                search_mode,
            ) {
                Ok(idx) => match fn_lookup_db::fn_xlookup_slice(&ret_grid, is_vert, idx) {
                    Ok(sl) => RtVal::Array(sl),
                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                },
                Err(CalcError::NotAvailable) => match args.get(3) {
                    None | Some(Expr::Omitted) => {
                        RtVal::Scalar(CellValue::Error(CalcError::NotAvailable))
                    }
                    Some(fe) => eval_rt(fe, current_sheet, caller, wb, plan, env, depth + 1),
                },
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "XMATCH" => {
            if args.len() < 2 || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let needle_rt = match eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                RtVal::Omitted => RtVal::Scalar(CellValue::Blank),
                other => other,
            };
            let fast_mm_zero = match args.get(2) {
                None | Some(Expr::Omitted) => true,
                Some(Expr::Number(n)) => *n == 0.0,
                _ => false,
            };
            let fast_sm_one = match args.get(3) {
                None | Some(Expr::Omitted) => true,
                Some(Expr::Number(n)) => *n == 1.0,
                _ => false,
            };
            if fast_mm_zero && fast_sm_one {
                if let RtVal::Scalar(ref nv) = needle_rt {
                    if !nv.is_blank() && !matches!(nv, CellValue::Error(_)) {
                        if let Ok((l_sid, l_sh, l_r)) = resolve_rect_arg(
                            &args[1],
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            env,
                            depth + 1,
                        ) {
                            if l_r.min_col == l_r.max_col && l_r.max_row > l_r.min_row {
                                return match plan.probe_exact_col_match(
                                    l_sid,
                                    l_sh,
                                    l_r.min_col,
                                    l_r.min_row,
                                    l_r.max_row,
                                    nv,
                                ) {
                                    Ok(found_row) => RtVal::Scalar(CellValue::Number(
                                        (found_row - l_r.min_row + 1) as f64,
                                    )),
                                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                                };
                            }
                        }
                    }
                }
            }
            let look_grid = if let Ok((_, l_sh, mut l_r)) =
                resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1)
            {
                let l_h = l_r.max_row - l_r.min_row + 1;
                let l_w = l_r.max_col - l_r.min_col + 1;
                if l_h != 1 && l_w != 1 {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                if l_w == 1 && l_r.min_row == 1 && l_r.max_row == EXCEL_MAX_ROWS {
                    let cap =
                        (l_sh.extent().map(|e| e.max_row).unwrap_or(1) + 1).min(EXCEL_MAX_ROWS);
                    l_r.max_row = cap;
                } else if l_h == 1 && l_r.min_col == 1 && l_r.max_col == EXCEL_MAX_COLS {
                    let cap =
                        (l_sh.extent().map(|e| e.max_col).unwrap_or(1) + 1).min(EXCEL_MAX_COLS);
                    l_r.max_col = cap;
                }
                match try_materialize_sheet_rect(l_sh, l_r) {
                    Ok(g) => g,
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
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
                    Ok(g) => g,
                    Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                }
            };
            if look_grid.rows != 1 && look_grid.cols != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let match_mode = match args.get(2) {
                None | Some(Expr::Omitted) => 0,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let search_mode = match args.get(3) {
                None | Some(Expr::Omitted) => 1,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            return map_unary_rt(needle_rt, |nv| {
                match fn_lookup_db::fn_xmatch_index(&nv, &look_grid.data, match_mode, search_mode) {
                    Ok(idx) => CellValue::Number((idx + 1) as f64),
                    Err(e) => CellValue::Error(e),
                }
            });
        }
        "INDIRECT" => {
            return match eval_indirect_ref(args, current_sheet, caller, wb, plan, env, depth + 1) {
                Ok((_, sh, rect)) => {
                    if rect.cell_area() == 1 {
                        RtVal::Scalar(sh.get_value(CellAddr {
                            row: rect.min_row,
                            col: rect.min_col,
                        }))
                    } else if !in_array_ctx {
                        RtVal::Scalar(intersect_rect_at_caller(sh, rect, caller))
                    } else {
                        match try_materialize_sheet_rect(sh, rect) {
                            Ok(g) => RtVal::Array(g),
                            Err(e) => RtVal::Scalar(CellValue::Error(e)),
                        }
                    }
                }
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "OFFSET" => {
            return match eval_offset_ref(args, current_sheet, caller, wb, plan, env, depth + 1) {
                Ok((_, sh, rect)) => {
                    if rect.cell_area() == 1 {
                        RtVal::Scalar(sh.get_value(CellAddr {
                            row: rect.min_row,
                            col: rect.min_col,
                        }))
                    } else if !in_array_ctx {
                        RtVal::Scalar(intersect_rect_at_caller(sh, rect, caller))
                    } else {
                        match try_materialize_sheet_rect(sh, rect) {
                            Ok(g) => RtVal::Array(g),
                            Err(e) => RtVal::Scalar(CellValue::Error(e)),
                        }
                    }
                }
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "TEXTSPLIT" => {
            if args.len() < 2 || args.len() > 6 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let text = match coerce_text(&eval_arg_scalar(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            )) {
                Ok(s) => s,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let mut collect_delims = |idx: usize| -> Result<Option<Vec<String>>, CalcError> {
                match args.get(idx) {
                    None | Some(Expr::Omitted) => Ok(None),
                    Some(e) => {
                        let g = rt_to_grid(eval_rt(
                            e,
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            env,
                            depth + 1,
                        ))?;
                        let mut ds = Vec::with_capacity(g.data.len());
                        for v in &g.data {
                            let s = coerce_text(v)?;
                            if s.is_empty() {
                                return Err(CalcError::Value);
                            }
                            ds.push(s);
                        }
                        Ok(Some(ds))
                    }
                }
            };
            let col_delims = match collect_delims(1) {
                Ok(v) => v,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let row_delims = match collect_delims(2) {
                Ok(v) => v,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            if col_delims.is_none() && row_delims.is_none() {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let split_multi = |input: &str, delims: &[String]| -> Vec<String> {
                let mut parts = Vec::new();
                let mut cur_start = 0usize;
                let mut i = 0usize;
                while i < input.len() {
                    let mut matched_len = None;
                    for d in delims {
                        if input[i..].starts_with(d.as_str()) {
                            let l = d.len();
                            if matched_len.map(|m| l > m).unwrap_or(true) {
                                matched_len = Some(l);
                            }
                        }
                    }
                    if let Some(ml) = matched_len {
                        parts.push(input[cur_start..i].to_owned());
                        i += ml;
                        cur_start = i;
                    } else if let Some(ch) = input[i..].chars().next() {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                parts.push(input[cur_start..].to_owned());
                parts
            };
            let raw_rows: Vec<String> = match &row_delims {
                Some(rds) => split_multi(&text, rds),
                None => vec![text],
            };
            let split_rows: Vec<Vec<CellValue>> = raw_rows
                .into_iter()
                .map(|r_str| match &col_delims {
                    Some(cds) => split_multi(&r_str, cds)
                        .into_iter()
                        .map(CellValue::Text)
                        .collect(),
                    None => vec![CellValue::Text(r_str)],
                })
                .collect();
            let r_cnt = split_rows.len() as u32;
            let c_cnt = split_rows.iter().map(|r| r.len()).max().unwrap_or(1) as u16;
            let mut data = Vec::with_capacity((r_cnt as usize) * (c_cnt as usize));
            for r in split_rows {
                for c in 0..(c_cnt as usize) {
                    data.push(
                        r.get(c)
                            .cloned()
                            .unwrap_or(CellValue::Error(CalcError::NotAvailable)),
                    );
                }
            }
            return RtVal::Array(ArrayGrid {
                rows: r_cnt,
                cols: c_cnt,
                data,
            });
        }
        "ROW" | "COLUMN" if args.len() == 1 && in_array_ctx => {
            if let Ok((_, _, rect)) =
                resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                if name == "ROW" {
                    let h = rect.max_row - rect.min_row + 1;
                    if h > 1 {
                        let data: Vec<CellValue> = (rect.min_row..=rect.max_row)
                            .map(|r| CellValue::Number(r as f64))
                            .collect();
                        return RtVal::Array(ArrayGrid {
                            rows: h,
                            cols: 1,
                            data,
                        });
                    }
                } else {
                    let w = rect.max_col - rect.min_col + 1;
                    if w > 1 {
                        let data: Vec<CellValue> = (rect.min_col..=rect.max_col)
                            .map(|c| CellValue::Number(c as f64))
                            .collect();
                        return RtVal::Array(ArrayGrid {
                            rows: 1,
                            cols: w,
                            data,
                        });
                    }
                }
            }
        }
        "ANCHORARRAY" => {
            if args.len() != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            return match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                Ok((sid, sheet, base)) => {
                    let anchor = CellAddr {
                        row: base.min_row,
                        col: base.min_col,
                    };
                    match wb.spill_rect_of(sid, anchor) {
                        Some(rect) => {
                            if rect.cell_area() == 1 {
                                RtVal::Scalar(sheet.get_value(anchor))
                            } else {
                                match try_materialize_sheet_rect(sheet, rect) {
                                    Ok(g) => RtVal::Array(g),
                                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                                }
                            }
                        }
                        None => {
                            let v = sheet.get_value(anchor);
                            if matches!(v, CellValue::Error(CalcError::Spill)) {
                                RtVal::Scalar(v)
                            } else {
                                RtVal::Scalar(CellValue::Error(CalcError::Ref))
                            }
                        }
                    }
                }
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "SINGLE" => {
            if args.len() != 1 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            if matches!(
                args[0],
                Expr::Range(_, _, _)
                    | Expr::FullColRange(_, _, _)
                    | Expr::FullRowRange(_, _, _)
                    | Expr::SpillRef(_, _)
                    | Expr::NamedRef(_)
            ) {
                return RtVal::Scalar(eval_implicit_intersection(
                    &args[0],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ));
            }
            return match eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Scalar(s) => RtVal::Scalar(s),
                RtVal::Array(g) => RtVal::Scalar(g.top_left()),
                RtVal::Omitted => RtVal::Scalar(CellValue::Blank),
                RtVal::Lambda(_) => RtVal::Scalar(CellValue::Error(CalcError::Calc)),
            };
        }
        "IF" => {
            if args.len() < 2 || args.len() > 3 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let cond_rt = if matches!(
                args[0],
                Expr::Range(_, _, _)
                    | Expr::FullColRange(_, _, _)
                    | Expr::FullRowRange(_, _, _)
                    | Expr::DynamicRange(_, _)
            ) {
                RtVal::Scalar(eval_implicit_intersection(
                    &args[0],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ))
            } else {
                eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            };
            let eval_branch = |b_idx: usize, plan: &mut QueryPlanContext| -> RtVal {
                match args.get(b_idx) {
                    None => RtVal::Scalar(CellValue::Bool(false)),
                    Some(Expr::Omitted) => RtVal::Scalar(CellValue::Number(0.0)),
                    Some(e) => eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1),
                }
            };
            return match cond_rt {
                RtVal::Array(cg) if cg.rows > 1 || cg.cols > 1 => {
                    let need_t = cg.data.iter().any(|v| matches!(coerce_bool(v), Ok(true)));
                    let need_f = cg.data.iter().any(|v| matches!(coerce_bool(v), Ok(false)));
                    let t_grid = if need_t {
                        Some(eval_branch(1, plan))
                    } else {
                        None
                    };
                    let f_grid = if need_f {
                        Some(eval_branch(2, plan))
                    } else {
                        None
                    };
                    let mut max_r = cg.rows;
                    let mut max_c = cg.cols;
                    if let Some(RtVal::Array(ref tg)) = t_grid {
                        max_r = max_r.max(tg.rows);
                        max_c = max_c.max(tg.cols);
                    }
                    if let Some(RtVal::Array(ref fg)) = f_grid {
                        max_r = max_r.max(fg.rows);
                        max_c = max_c.max(fg.cols);
                    }
                    let sample_rv = |rv: &RtVal, r: u32, c: u16| -> CellValue {
                        match rv {
                            RtVal::Omitted => CellValue::Number(0.0),
                            RtVal::Scalar(s) => s.clone(),
                            RtVal::Array(g) => sample_broadcast(g, r, c),
                            RtVal::Lambda(_) => CellValue::Error(CalcError::Calc),
                        }
                    };
                    let mut out = Vec::with_capacity((max_r as usize) * (max_c as usize));
                    for r in 0..max_r {
                        for c in 0..max_c {
                            let cv = sample_broadcast(&cg, r, c);
                            match coerce_bool(&cv) {
                                Ok(true) => match t_grid.as_ref() {
                                    Some(tg) => out.push(sample_rv(tg, r, c)),
                                    None => out.push(CellValue::Number(0.0)),
                                },
                                Ok(false) => match f_grid.as_ref() {
                                    Some(fg) => out.push(sample_rv(fg, r, c)),
                                    None => out.push(CellValue::Bool(false)),
                                },
                                Err(e) => out.push(CellValue::Error(e)),
                            }
                        }
                    }
                    RtVal::Array(ArrayGrid {
                        rows: max_r,
                        cols: max_c,
                        data: out,
                    })
                }
                other => {
                    let cv = rt_to_scalar(other);
                    match coerce_bool(&cv) {
                        Ok(true) => eval_branch(1, plan),
                        Ok(false) => eval_branch(2, plan),
                        Err(e) => RtVal::Scalar(CellValue::Error(e)),
                    }
                }
            };
        }
        "IFERROR" | "IFNA" => {
            if args.len() != 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let p_rt = eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1);
            let is_caught = |v: &CellValue| -> bool {
                if name == "IFNA" {
                    matches!(v, CellValue::Error(CalcError::NotAvailable))
                } else {
                    matches!(v, CellValue::Error(_))
                }
            };
            return match p_rt {
                RtVal::Array(pg) if pg.rows > 1 || pg.cols > 1 => {
                    let any_err = pg.data.iter().any(is_caught);
                    if !any_err {
                        return RtVal::Array(pg);
                    }
                    let fb_rt = if matches!(args[1], Expr::Omitted) {
                        RtVal::Scalar(CellValue::Number(0.0))
                    } else {
                        eval_rt(&args[1], current_sheet, caller, wb, plan, env, depth + 1)
                    };
                    let max_r = match &fb_rt {
                        RtVal::Array(fg) => pg.rows.max(fg.rows),
                        _ => pg.rows,
                    };
                    let max_c = match &fb_rt {
                        RtVal::Array(fg) => pg.cols.max(fg.cols),
                        _ => pg.cols,
                    };
                    let mut out = Vec::with_capacity((max_r as usize) * (max_c as usize));
                    for r in 0..max_r {
                        for c in 0..max_c {
                            let pv = sample_broadcast(&pg, r, c);
                            if is_caught(&pv) {
                                let fv = match &fb_rt {
                                    RtVal::Omitted => CellValue::Number(0.0),
                                    RtVal::Scalar(s) => s.clone(),
                                    RtVal::Array(fg) => sample_broadcast(fg, r, c),
                                    RtVal::Lambda(_) => CellValue::Error(CalcError::Calc),
                                };
                                out.push(fv);
                            } else {
                                out.push(pv);
                            }
                        }
                    }
                    RtVal::Array(ArrayGrid {
                        rows: max_r,
                        cols: max_c,
                        data: out,
                    })
                }
                other => {
                    let pv = rt_to_scalar(other);
                    if is_caught(&pv) {
                        if matches!(args[1], Expr::Omitted) {
                            RtVal::Scalar(CellValue::Number(0.0))
                        } else {
                            eval_rt(&args[1], current_sheet, caller, wb, plan, env, depth + 1)
                        }
                    } else {
                        RtVal::Scalar(pv)
                    }
                }
            };
        }
        "LINEST" | "LOGEST" => {
            if args.is_empty() || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let yg = match rt_to_grid(eval_rt(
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
            let xg_opt = match args.get(1) {
                None | Some(Expr::Omitted) => None,
                Some(e) => {
                    match rt_to_grid(eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1)) {
                        Ok(g) => Some(g),
                        Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                    }
                }
            };
            let eval_flag_grid = |opt_e: Option<&Expr>,
                                  default_b: bool,
                                  plan: &mut QueryPlanContext|
             -> Result<ArrayGrid, CalcError> {
                match opt_e {
                    None | Some(Expr::Omitted) => Ok(ArrayGrid {
                        rows: 1,
                        cols: 1,
                        data: vec![CellValue::Bool(default_b)],
                    }),
                    Some(e) => {
                        if let Some(m_res) = try_resolve_multi_rects(
                            e,
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            env,
                            depth + 1,
                        ) {
                            let rects = m_res?;
                            let (sh, r0) = rects[0];
                            let tl = sh.get_value(CellAddr {
                                row: r0.min_row,
                                col: r0.min_col,
                            });
                            return Ok(ArrayGrid {
                                rows: 1,
                                cols: 1,
                                data: vec![tl],
                            });
                        }
                        match eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1) {
                            RtVal::Omitted => Ok(ArrayGrid {
                                rows: 1,
                                cols: 1,
                                data: vec![CellValue::Bool(default_b)],
                            }),
                            RtVal::Scalar(v) => Ok(ArrayGrid {
                                rows: 1,
                                cols: 1,
                                data: vec![v],
                            }),
                            RtVal::Array(g) => Ok(g),
                            RtVal::Lambda(_) => Err(CalcError::Calc),
                        }
                    }
                }
            };
            let cg = match eval_flag_grid(args.get(2), true, plan) {
                Ok(g) => g,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let sg = match eval_flag_grid(args.get(3), false, plan) {
                Ok(g) => g,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            if cg.data.len() > 1 || sg.data.len() > 1 {
                let out_r = cg.rows.max(sg.rows);
                let out_c = cg.cols.max(sg.cols);
                let mut out = Vec::with_capacity((out_r as usize) * (out_c as usize));
                for r in 0..out_r {
                    for c in 0..out_c {
                        let cv = if cg.rows == 1 && cg.cols == 1 {
                            cg.get(0, 0)
                        } else if r < cg.rows && c < cg.cols {
                            cg.get(r, c)
                        } else {
                            &CellValue::Error(CalcError::NotAvailable)
                        };
                        let sv = if sg.rows == 1 && sg.cols == 1 {
                            sg.get(0, 0)
                        } else if r < sg.rows && c < sg.cols {
                            sg.get(r, c)
                        } else {
                            &CellValue::Error(CalcError::NotAvailable)
                        };
                        let cell_res = coerce_bool(cv).and_then(|hc| {
                            coerce_bool(sv).and_then(|st| {
                                fn_special_dist::fn_linest_logest(
                                    &yg,
                                    xg_opt.as_ref(),
                                    hc,
                                    st,
                                    name == "LOGEST",
                                )
                            })
                        });
                        match cell_res {
                            Ok(g1) => out.push(g1.top_left()),
                            Err(err) => out.push(CellValue::Error(err)),
                        }
                    }
                }
                return RtVal::Array(ArrayGrid {
                    rows: out_r,
                    cols: out_c,
                    data: out,
                });
            }
            let has_const = match coerce_bool(&cg.top_left()) {
                Ok(b) => b,
                Err(err) => return RtVal::Scalar(CellValue::Error(err)),
            };
            let stats = match coerce_bool(&sg.top_left()) {
                Ok(b) => b,
                Err(err) => return RtVal::Scalar(CellValue::Error(err)),
            };
            return match fn_special_dist::fn_linest_logest(
                &yg,
                xg_opt.as_ref(),
                has_const,
                stats,
                name == "LOGEST",
            ) {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "TREND" | "GROWTH" => {
            if args.is_empty() || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let yg = match rt_to_grid(eval_rt(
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
            let xg_opt = match args.get(1) {
                None | Some(Expr::Omitted) => None,
                Some(e) => {
                    match rt_to_grid(eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1)) {
                        Ok(g) => Some(g),
                        Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                    }
                }
            };
            let nxg_opt = match args.get(2) {
                None | Some(Expr::Omitted) => None,
                Some(e) => {
                    match rt_to_grid(eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1)) {
                        Ok(g) => Some(g),
                        Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                    }
                }
            };
            let has_const = match args.get(3) {
                None | Some(Expr::Omitted) => true,
                Some(e) => {
                    if let Some(m_res) =
                        try_resolve_multi_rects(e, current_sheet, caller, wb, plan, env, depth + 1)
                    {
                        let rects = match m_res {
                            Ok(r) => r,
                            Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                        };
                        let (sh, r0) = rects[0];
                        let tl = sh.get_value(CellAddr {
                            row: r0.min_row,
                            col: r0.min_col,
                        });
                        match coerce_bool(&tl) {
                            Ok(b) => b,
                            Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                        }
                    } else {
                        match eval_rt(e, current_sheet, caller, wb, plan, env, depth + 1) {
                            RtVal::Omitted => true,
                            RtVal::Scalar(v) => match coerce_bool(&v) {
                                Ok(b) => b,
                                Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                            },
                            RtVal::Array(cg) => {
                                if cg.data.len() > 1 {
                                    let mut out = Vec::with_capacity(cg.data.len());
                                    for cv in &cg.data {
                                        match coerce_bool(cv).and_then(|hc| {
                                            fn_special_dist::fn_trend_growth(
                                                &yg,
                                                xg_opt.as_ref(),
                                                nxg_opt.as_ref(),
                                                hc,
                                                name == "GROWTH",
                                            )
                                        }) {
                                            Ok(g1) => out.push(g1.top_left()),
                                            Err(err) => out.push(CellValue::Error(err)),
                                        }
                                    }
                                    return RtVal::Array(ArrayGrid {
                                        rows: cg.rows,
                                        cols: cg.cols,
                                        data: out,
                                    });
                                }
                                match coerce_bool(&cg.top_left()) {
                                    Ok(b) => b,
                                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                                }
                            }
                            RtVal::Lambda(_) => {
                                return RtVal::Scalar(CellValue::Error(CalcError::Calc))
                            }
                        }
                    }
                }
            };
            return match fn_special_dist::fn_trend_growth(
                &yg,
                xg_opt.as_ref(),
                nxg_opt.as_ref(),
                has_const,
                name == "GROWTH",
            ) {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "COUNTIF" | "SUMIF" | "AVERAGEIF" if args.len() >= 2 => {
            let crit_rv = eval_rt_mode(
                &args[1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            );
            if let RtVal::Array(cg) = crit_rv {
                {
                    if cg.data.len() > 1 {
                        let mut out = Vec::with_capacity(cg.data.len());
                        for cv in &cg.data {
                            let mut call_args =
                                vec![args[0].clone(), cell_val_to_expr_keep_blank(cv)];
                            if args.len() == 3 {
                                call_args.push(args[2].clone());
                            }
                            out.push(eval_scalar_fns::eval_scalar_function(
                                name,
                                &call_args,
                                current_sheet,
                                caller,
                                wb,
                                plan,
                                env,
                                depth + 1,
                                date_1904,
                            ));
                        }
                        return RtVal::Array(ArrayGrid {
                            rows: cg.rows,
                            cols: cg.cols,
                            data: out,
                        });
                    }
                }
            }
        }
        "REGEXEXTRACT" => {
            if args.len() < 2 || args.len() > 4 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let txt = match coerce_text(&eval_arg_scalar(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            )) {
                Ok(s) => s,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let pat = match coerce_text(&eval_arg_scalar(
                &args[1],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
            )) {
                Ok(s) => s,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let ret_mode = match args.get(2) {
                None | Some(Expr::Omitted) => 0,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            let case_opt = match args.get(3) {
                None | Some(Expr::Omitted) => 0,
                Some(e) => match coerce_num(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(n) => n.trunc() as i32,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            return match fn_bond_regex::fn_regexextract(&txt, &pat, ret_mode, case_opt) {
                Ok(g) if g.rows == 1 && g.cols == 1 => RtVal::Scalar(g.top_left()),
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "RANDARRAY" => {
            if args.len() > 5 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut opt_num = |idx: usize, def: f64| -> Result<f64, CalcError> {
                match args.get(idx) {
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
            let rows_f = match opt_num(0, 1.0) {
                Ok(v) if v.is_finite() && v >= 1.0 && v.trunc() <= (EXCEL_MAX_ROWS as f64) => {
                    v.trunc() as u32
                }
                Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let cols_f = match opt_num(1, 1.0) {
                Ok(v) if v.is_finite() && v >= 1.0 && v.trunc() <= (EXCEL_MAX_COLS as f64) => {
                    v.trunc() as u16
                }
                Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let min_v = match opt_num(2, 0.0) {
                Ok(v) if v.is_finite() => v,
                Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let max_v = match opt_num(3, 1.0) {
                Ok(v) if v.is_finite() => v,
                Ok(_) => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let whole = match args.get(4) {
                None | Some(Expr::Omitted) => false,
                Some(e) => match coerce_bool(&eval_arg_scalar(
                    e,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )) {
                    Ok(b) => b,
                    Err(err) => return RtVal::Scalar(CellValue::Error(err)),
                },
            };
            if min_v > max_v {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            if whole && (min_v.fract() != 0.0 || max_v.fract() != 0.0) {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let total = match (rows_f as usize).checked_mul(cols_f as usize) {
                Some(t) if t <= array_val::MAX_ARRAY_CELL_BUDGET => t,
                _ => return RtVal::Scalar(CellValue::Error(CalcError::Value)),
            };
            let salt_base = ((current_sheet.0 as u64) << 48)
                ^ ((caller.row as u64) << 16)
                ^ (caller.col as u64);
            let mut data = Vec::with_capacity(total);
            for i in 0..total {
                let u = plan.next_rand_unit(salt_base.wrapping_add(i as u64));
                let val = if whole {
                    let lo = min_v as i64;
                    let hi = max_v as i64;
                    let span = ((hi as i128) - (lo as i128) + 1) as f64;
                    (lo.saturating_add(((u * span).floor() as i64).min(hi.saturating_sub(lo))))
                        as f64
                } else {
                    min_v + u * (max_v - min_v)
                };
                data.push(CellValue::Number(val));
            }
            return RtVal::Array(ArrayGrid {
                rows: rows_f,
                cols: cols_f,
                data,
            });
        }
        "FILTERXML" => {
            if args.len() != 2 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let xml_v = eval_arg_scalar(&args[0], current_sheet, caller, wb, plan, env, depth);
            let xp_v = eval_arg_scalar(&args[1], current_sheet, caller, wb, plan, env, depth);
            let res = (|| {
                let xml = coerce_text(&xml_v)?;
                let xp = coerce_text(&xp_v)?;
                fn_cjk_ets_pivot::fn_filterxml(&xml, &xp)
            })();
            return match res {
                Ok(g) if g.rows == 1 && g.cols == 1 => RtVal::Scalar(g.top_left()),
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            };
        }
        "GROUPBY" => {
            return eval_groupby_rt(args, current_sheet, caller, wb, plan, env, depth, date_1904);
        }
        "PIVOTBY" => {
            return eval_pivotby_rt(args, current_sheet, caller, wb, plan, env, depth, date_1904);
        }
        _ => {}
    }

    if is_elementwise_liftable(name)
        && args.iter().any(|a| {
            matches!(a, Expr::ArrayLit(_) | Expr::Binary(_, _, _))
                || (in_array_ctx
                    && matches!(
                        a,
                        Expr::SpillRef(_, _)
                            | Expr::Range(_, _, _)
                            | Expr::FullColRange(_, _, _)
                            | Expr::FullRowRange(_, _, _)
                            | Expr::DynamicRange(_, _)
                            | Expr::RefIntersect(_, _)
                            | Expr::TableRef { .. }
                            | Expr::NamedRef(_)
                    ))
                || matches!(a, Expr::Call(fn_n, _) if in_array_ctx || fn_n != "ANCHORARRAY")
        })
    {
        let mut evaled = Vec::with_capacity(args.len());
        let mut has_multi = false;
        let mut max_r = 1u32;
        let mut max_c = 1u16;
        for a in args {
            let rv = eval_rt_mode(
                a,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            );
            if let RtVal::Array(ref g) = rv {
                if g.rows > 1 || g.cols > 1 {
                    has_multi = true;
                    max_r = max_r.max(g.rows);
                    max_c = max_c.max(g.cols);
                }
            }
            evaled.push(rv);
        }
        if has_multi {
            let mut grids: Vec<Option<ArrayGrid>> = Vec::with_capacity(evaled.len());
            for rv in evaled {
                match rv {
                    RtVal::Omitted => grids.push(None),
                    RtVal::Scalar(s) => match ArrayGrid::new(1, 1, vec![s]) {
                        Ok(g) => grids.push(Some(g)),
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    },
                    other => match rt_to_grid(other) {
                        Ok(g) => grids.push(Some(g)),
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    },
                }
            }
            let mut out_data = Vec::with_capacity((max_r as usize) * (max_c as usize));
            for r in 0..max_r {
                for c in 0..max_c {
                    let mut cell_args = Vec::with_capacity(grids.len());
                    let mut na_hit = false;
                    for g_opt in &grids {
                        match g_opt {
                            None => cell_args.push(Expr::Omitted),
                            Some(g) => {
                                let v = sample_broadcast(g, r, c);
                                if v == CellValue::Error(CalcError::NotAvailable)
                                    && ((g.rows > 1 && r >= g.rows) || (g.cols > 1 && c >= g.cols))
                                {
                                    na_hit = true;
                                }
                                cell_args.push(cell_val_to_expr(&v));
                            }
                        }
                    }
                    if na_hit {
                        out_data.push(CellValue::Error(CalcError::NotAvailable));
                    } else {
                        out_data.push(eval_scalar_fns::eval_scalar_function(
                            name,
                            &cell_args,
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            env,
                            depth + 1,
                            date_1904,
                        ));
                    }
                }
            }
            return RtVal::Array(ArrayGrid {
                rows: max_r,
                cols: max_c,
                data: out_data,
            });
        }
    }

    RtVal::Scalar(eval_scalar_fns::eval_scalar_function(
        name,
        args,
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth,
        date_1904,
    ))
}

enum AggReducer {
    Lambda(LambdaVal),
    Builtin(String),
}

fn resolve_agg_reducer(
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
fn apply_agg_reducer(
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

fn group_key_norm(row: &[CellValue]) -> Vec<String> {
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
fn eval_groupby_rt(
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
fn eval_pivotby_rt(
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
