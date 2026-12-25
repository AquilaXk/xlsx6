use super::groupby_pivotby::{eval_groupby_rt, eval_pivotby_rt};
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_cond_stat_array(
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
        "COUNTIFS" | "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" | "COUNTIF" | "SUMIF"
        | "AVERAGEIF" => {
            // Broadcast array criteria arguments (e.g. `SUM(COUNTIFS(A1:F1, {"bar","baz"}))`)
            let crit_indices: Vec<usize> = match name {
                "COUNTIF" | "SUMIF" | "AVERAGEIF" => {
                    if args.len() >= 2 {
                        vec![1]
                    } else {
                        Vec::new()
                    }
                }
                "COUNTIFS" => (1..args.len()).step_by(2).collect(),
                _ => (2..args.len()).step_by(2).collect(),
            };
            let mut crit_evals: Vec<(usize, ArrayGrid)> = Vec::new();
            let mut max_r = 1u32;
            let mut max_c = 1u16;
            for &ci in &crit_indices {
                let rv = eval_rt_mode(
                    &args[ci],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                    true,
                );
                if let RtVal::Array(g) = rv {
                    if g.rows > 1 || g.cols > 1 {
                        max_r = max_r.max(g.rows);
                        max_c = max_c.max(g.cols);
                        crit_evals.push((ci, g));
                    }
                }
            }
            if !crit_evals.is_empty() {
                let total = (max_r as usize).saturating_mul(max_c as usize);
                if total > array_val::MAX_ARRAY_CELL_BUDGET {
                    return RtVal::Scalar(CellValue::Error(CalcError::Value));
                }
                let mut out_data = Vec::with_capacity(total);
                for r in 0..max_r {
                    for c in 0..max_c {
                        let mut sub_args = args.to_vec();
                        for (ci, g) in &crit_evals {
                            let cv = sample_broadcast(g, r, c);
                            sub_args[*ci] = cell_val_to_expr(&cv);
                        }
                        out_data.push(eval_scalar_fns::eval_scalar_function(
                            name,
                            &sub_args,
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
                return RtVal::Array(ArrayGrid {
                    rows: max_r,
                    cols: max_c,
                    data: out_data,
                });
            }
            return RtVal::Scalar(eval_scalar_fns::eval_scalar_function(
                name,
                args,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                date_1904,
            ));
        }
        "GROUPBY" => {
            return eval_groupby_rt(args, current_sheet, caller, wb, plan, env, depth, date_1904);
        }
        "PIVOTBY" => {
            return eval_pivotby_rt(args, current_sheet, caller, wb, plan, env, depth, date_1904);
        }
        _ => {
            return super::eval_rt_fallback(
                name,
                args,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                in_array_ctx,
                date_1904,
            )
        }
    }
    #[allow(unreachable_code)]
    super::eval_rt_fallback(
        name,
        args,
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth,
        in_array_ctx,
        date_1904,
    )
}
