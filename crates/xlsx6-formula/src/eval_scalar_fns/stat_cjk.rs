use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_stat_cjk(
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
        "MEDIAN" | "MODE.SNGL" | "MODE" | "VAR.P" | "VARP" | "VAR.S" | "VAR" | "STDEV.P"
        | "STDEVP" | "STDEV.S" | "STDEV" | "GEOMEAN" | "HARMEAN" | "AVEDEV" | "DEVSQ" => {
            let nums = match collect_numbers_from_args(
                args,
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
            let res = match name {
                "MEDIAN" => fn_stat_text::fn_median(nums),
                "MODE.SNGL" | "MODE" => fn_stat_text::fn_mode_sngl(&nums),
                "VAR.P" | "VARP" => fn_stat_text::fn_variance(&nums, false),
                "VAR.S" | "VAR" => fn_stat_text::fn_variance(&nums, true),
                "STDEV.P" | "STDEVP" => {
                    fn_stat_text::fn_variance(&nums, false).map(|v| normalize_excel_f64(v.sqrt()))
                }
                "STDEV.S" | "STDEV" => {
                    fn_stat_text::fn_variance(&nums, true).map(|v| normalize_excel_f64(v.sqrt()))
                }
                "GEOMEAN" => {
                    if nums.is_empty() || nums.iter().any(|&x| x <= 0.0) {
                        Err(CalcError::Num)
                    } else {
                        let ln_avg = nums.iter().map(|x| x.ln()).sum::<f64>() / (nums.len() as f64);
                        Ok(normalize_excel_f64(ln_avg.exp()))
                    }
                }
                "HARMEAN" => {
                    if nums.is_empty() || nums.iter().any(|&x| x <= 0.0) {
                        Err(CalcError::Num)
                    } else {
                        let inv_sum: f64 = nums.iter().map(|&x| 1.0 / x).sum();
                        Ok(normalize_excel_f64((nums.len() as f64) / inv_sum))
                    }
                }
                "AVEDEV" => {
                    if nums.is_empty() {
                        Err(CalcError::Num)
                    } else {
                        let m = nums.iter().sum::<f64>() / (nums.len() as f64);
                        Ok(normalize_excel_f64(
                            nums.iter().map(|x| (x - m).abs()).sum::<f64>() / (nums.len() as f64),
                        ))
                    }
                }
                _ => {
                    if nums.is_empty() {
                        Err(CalcError::Num)
                    } else {
                        let m = nums.iter().sum::<f64>() / (nums.len() as f64);
                        let ds: f64 = nums.iter().map(|x| (x - m) * (x - m)).sum();
                        if !ds.is_finite() {
                            Err(CalcError::Num)
                        } else {
                            Ok(normalize_excel_f64(ds))
                        }
                    }
                }
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "LARGE" | "SMALL" | "PERCENTILE.INC" | "PERCENTILE" | "PERCENTILE.EXC" | "QUARTILE.INC"
        | "QUARTILE" | "QUARTILE.EXC" => {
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
            let kv = eval_s(1, plan);
            let k = match coerce_num(&kv) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let res = match name {
                "LARGE" => fn_stat_text::fn_kth_order(nums, k, true),
                "SMALL" => fn_stat_text::fn_kth_order(nums, k, false),
                "PERCENTILE.INC" | "PERCENTILE" => fn_stat_text::fn_percentile(nums, k, false),
                "PERCENTILE.EXC" => fn_stat_text::fn_percentile(nums, k, true),
                "QUARTILE.INC" | "QUARTILE" => {
                    let qi = k.trunc() as i32;
                    if !(0..=4).contains(&qi) {
                        Err(CalcError::Num)
                    } else {
                        fn_stat_text::fn_percentile(nums, (qi as f64) * 0.25, false)
                    }
                }
                _ => {
                    let qi = k.trunc() as i32;
                    if !(1..=3).contains(&qi) {
                        Err(CalcError::Num)
                    } else {
                        fn_stat_text::fn_percentile(nums, (qi as f64) * 0.25, true)
                    }
                }
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "COVARIANCE.P" | "COVARIANCE.S" | "CORREL" | "PEARSON" | "SLOPE" | "INTERCEPT" | "RSQ"
        | "STEYX" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let gy = match rt_to_grid(eval_rt(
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
            let gx = match rt_to_grid(eval_rt(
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
            for v in gy.data.iter().chain(gx.data.iter()) {
                if let CellValue::Error(e) = v {
                    return CellValue::Error(*e);
                }
            }
            if gy.data.len() != gx.data.len() || gy.data.is_empty() {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let mut ys = Vec::new();
            let mut xs = Vec::new();
            for (vy, vx) in gy.data.iter().zip(gx.data.iter()) {
                if let (CellValue::Number(y), CellValue::Number(x)) = (vy, vx) {
                    ys.push(*y);
                    xs.push(*x);
                }
            }
            let res = match name {
                "COVARIANCE.P" => fn_stat_text::fn_covariance(&ys, &xs, false),
                "COVARIANCE.S" => fn_stat_text::fn_covariance(&ys, &xs, true),
                "STEYX" => fn_special_dist::fn_steyx(&gy, &gx),
                "CORREL" | "PEARSON" => fn_special_dist::fn_pearson_correl(&gy, &gx),
                _ => fn_stat_text::fn_linear_fit(&ys, &xs).map(|(sl, ic, r)| match name {
                    "SLOPE" => sl,
                    "INTERCEPT" => ic,
                    _ => normalize_excel_f64(r * r),
                }),
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "FORECAST" | "FORECAST.LINEAR" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let xv = eval_s(0, plan);
            if matches!(xv, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let x0 = match coerce_num(&xv) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let gy = match rt_to_grid(eval_rt(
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
            let gx = match rt_to_grid(eval_rt(
                &args[2],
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
            match fn_special_dist::fn_forecast(x0, &gy, &gx) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "SKEW" | "SKEW.P" | "KURT" => {
            if args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let nums = match collect_numbers_from_args(
                args,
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
            let res = match name {
                "SKEW" => fn_special_dist::fn_skew(&nums, false),
                "SKEW.P" => fn_special_dist::fn_skew(&nums, true),
                _ => fn_special_dist::fn_kurt(&nums),
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "SUMX2MY2" | "SUMX2PY2" | "SUMXMY2" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let gx = match rt_to_grid(eval_rt(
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
            let gy = match rt_to_grid(eval_rt(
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
            let kind = match name {
                "SUMX2MY2" => 0,
                "SUMX2PY2" => 1,
                _ => 2,
            };
            match fn_special_dist::fn_sumx_pair(&gx, &gy, kind) {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "SERIESSUM" => {
            if args.len() != 4 {
                return CellValue::Error(CalcError::Value);
            }
            let (xv, nv, mv) = (eval_s(0, plan), eval_s(1, plan), eval_s(2, plan));
            if matches!(xv, CellValue::Bool(_))
                || matches!(nv, CellValue::Bool(_))
                || matches!(mv, CellValue::Bool(_))
            {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let x = coerce_num(&xv)?;
                let n = coerce_num(&nv)?;
                let m = coerce_num(&mv)?;
                let coeffs = collect_numbers_from_args(
                    &args[3..4],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )?;
                fn_special_dist::fn_seriessum(x, n, m, &coeffs)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "F.TEST" | "FTEST" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let a = collect_numbers_from_args(
                    &args[0..1],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )?;
                let b = collect_numbers_from_args(
                    &args[1..2],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )?;
                fn_special_dist::fn_f_test(&a, &b)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "T.TEST" | "TTEST" => {
            if args.len() != 4 {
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
            let res = (|| {
                let tails = coerce_num(&eval_s(2, plan))?;
                let kind = coerce_num(&eval_s(3, plan))?;
                fn_special_dist::fn_t_test(&g1, &g2, tails, kind)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "Z.TEST" | "ZTEST" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let arr = collect_numbers_from_args(
                    &args[0..1],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth,
                )?;
                let x = coerce_num(&eval_s(1, plan))?;
                let sig = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                    Some(coerce_num(&eval_s(2, plan))?)
                } else {
                    None
                };
                fn_special_dist::fn_z_test(&arr, x, sig)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "RAND" => {
            if !args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let salt = ((current_sheet.0 as u64) << 48)
                ^ ((caller.row as u64) << 16)
                ^ (caller.col as u64);
            CellValue::Number(plan.next_rand_unit(salt))
        }
        "RANDBETWEEN" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let v1 = eval_s(1, plan);
            match (coerce_num(&v0), coerce_num(&v1)) {
                (Ok(a), Ok(b)) => {
                    if !a.is_finite() || !b.is_finite() {
                        return CellValue::Error(CalcError::Num);
                    }
                    let lo = a.ceil() as i64;
                    let hi = b.floor() as i64;
                    if lo > hi {
                        return CellValue::Error(CalcError::Num);
                    }
                    let salt = ((current_sheet.0 as u64) << 48)
                        ^ ((caller.row as u64) << 16)
                        ^ (caller.col as u64);
                    let u = plan.next_rand_unit(salt);
                    let span = ((hi as i128) - (lo as i128) + 1) as f64;
                    let pick =
                        lo.saturating_add(((u * span).floor() as i64).min(hi.saturating_sub(lo)));
                    CellValue::Number(pick as f64)
                }
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        "PERCENTOF" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let sub = match collect_numbers_from_args(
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
            let all = match collect_numbers_from_args(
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
            let s_sub: f64 = sub.into_iter().sum();
            let s_all: f64 = all.into_iter().sum();
            if s_all == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                CellValue::Number(normalize_excel_f64(s_sub / s_all))
            }
        }
        "DOLLAR" | "FIXED" => {
            let max_a = if name == "DOLLAR" { 2 } else { 3 };
            if args.is_empty() || args.len() > max_a {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let num = coerce_num(&eval_s(0, plan))?;
                let dec = if args.len() >= 2 && !matches!(args[1], Expr::Omitted) {
                    coerce_num(&eval_s(1, plan))?.trunc() as i32
                } else {
                    2
                };
                let no_commas =
                    if name == "FIXED" && args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                        coerce_bool(&eval_s(2, plan))?
                    } else {
                        false
                    };
                fn_cjk_ets_pivot::fn_fixed_or_dollar(num, dec, no_commas, name == "DOLLAR")
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "CELL" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let info_v = eval_s(0, plan);
            let info_str = match coerce_text(&info_v) {
                Ok(s) => s,
                Err(e) => return CellValue::Error(e),
            };
            let target = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                match resolve_rect_arg(&args[1], current_sheet, caller, wb, plan, env, depth + 1) {
                    Ok(t) => Some(t),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                None
            };
            match fn_cjk_ets_pivot::fn_cell_info(&info_str, target, current_sheet, caller, wb) {
                Ok(v) => v,
                Err(e) => CellValue::Error(e),
            }
        }
        "INFO" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            match coerce_text(&tv).and_then(|s| fn_cjk_ets_pivot::fn_info_env(&s, wb)) {
                Ok(v) => v,
                Err(e) => CellValue::Error(e),
            }
        }
        "ASC" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            match coerce_text(&tv) {
                Ok(s) => CellValue::Text(fn_cjk_ets_pivot::fn_asc(&s)),
                Err(e) => CellValue::Error(e),
            }
        }
        "DBCS" | "JIS" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            match coerce_text(&tv).and_then(|s| fn_cjk_ets_pivot::fn_jis_or_dbcs(&s)) {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "LENB" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            match coerce_text(&tv) {
                Ok(s) => CellValue::Number(fn_cjk_ets_pivot::fn_lenb(&s) as f64),
                Err(e) => CellValue::Error(e),
            }
        }
        "LEFTB" | "RIGHTB" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let s = coerce_text(&eval_s(0, plan))?;
                let nb = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                    coerce_num(&eval_s(1, plan))?.trunc() as i64
                } else {
                    1
                };
                if name == "LEFTB" {
                    fn_cjk_ets_pivot::fn_leftb(&s, nb)
                } else {
                    fn_cjk_ets_pivot::fn_rightb(&s, nb)
                }
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "MIDB" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let s = coerce_text(&eval_s(0, plan))?;
                let st = coerce_num(&eval_s(1, plan))?.trunc() as i64;
                let nb = coerce_num(&eval_s(2, plan))?.trunc() as i64;
                fn_cjk_ets_pivot::fn_midb(&s, st, nb)
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "REPLACEB" => {
            if args.len() != 4 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let old_s = coerce_text(&eval_s(0, plan))?;
                let st = coerce_num(&eval_s(1, plan))?.trunc() as i64;
                let nb = coerce_num(&eval_s(2, plan))?.trunc() as i64;
                let new_s = coerce_text(&eval_s(3, plan))?;
                fn_cjk_ets_pivot::fn_replaceb(&old_s, st, nb, &new_s)
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "FINDB" | "SEARCHB" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| {
                let needle = coerce_text(&eval_s(0, plan))?;
                let hay = coerce_text(&eval_s(1, plan))?;
                let st = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                    let raw = coerce_num(&eval_s(2, plan))?.trunc() as i64;
                    if raw < 1 {
                        return Err(CalcError::Value);
                    }
                    raw as usize
                } else {
                    1usize
                };
                fn_cjk_ets_pivot::fn_findb_or_searchb(&needle, &hay, st, name == "SEARCHB")
            })();
            match res {
                Ok(n) => CellValue::Number(n),
                Err(e) => CellValue::Error(e),
            }
        }
        "PHONETIC" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                Ok((_, sheet, rect)) => CellValue::Text(fn_cjk_ets_pivot::fn_phonetic(sheet, rect)),
                Err(_) => CellValue::Error(CalcError::Name),
            }
        }
        "BAHTTEXT" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let nv = eval_s(0, plan);
            match coerce_num(&nv).and_then(fn_cjk_ets_pivot::fn_bahttext) {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "WEBSERVICE" | "RTD" => CellValue::Error(CalcError::Blocked),
        _ => eval_lookup_agg_fns::eval_lookup_agg_function(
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
