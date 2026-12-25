use super::*;

#[allow(clippy::too_many_arguments, clippy::needless_return)]
pub(super) fn eval_lambda_array(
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
        _ => super::lookup_ref::eval_lookup_ref(
            name,
            args,
            current_sheet,
            caller,
            wb,
            plan,
            env,
            depth,
            in_array_ctx,
        ),
    }
}
