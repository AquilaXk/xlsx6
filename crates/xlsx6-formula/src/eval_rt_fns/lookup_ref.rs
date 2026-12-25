use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_lookup_ref(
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
        _ => {
            return super::cond_stat_array::eval_cond_stat_array(
                name,
                args,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth,
                in_array_ctx,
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
