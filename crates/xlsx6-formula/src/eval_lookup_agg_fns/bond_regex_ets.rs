use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_bond_regex_ets(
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
                fn_bond_regex::fn_accrint(
                    iss,
                    fi,
                    sett,
                    rate,
                    par,
                    fn_bond_regex::BondConvention {
                        freq_raw: freq,
                        basis_raw: basis,
                        date_1904,
                    },
                    cm,
                )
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
                let conv = fn_bond_regex::BondConvention {
                    freq_raw: f,
                    basis_raw: b,
                    date_1904,
                };
                if name == "PRICE" {
                    fn_bond_regex::fn_price(s, m, r, yp, red, conv)
                } else {
                    fn_bond_regex::fn_yield(s, m, r, yp, red, conv)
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
            let sched = fn_bond_regex::OddFirstSchedule {
                sett: vals[0],
                mat: vals[1],
                iss: vals[2],
                fc: vals[3],
            };
            let conv = fn_bond_regex::BondConvention {
                freq_raw: vals[7],
                basis_raw: vals[8],
                date_1904,
            };
            let res = if name == "ODDFPRICE" {
                fn_bond_regex::fn_oddfprice(sched, vals[4], vals[5], vals[6], conv)
            } else {
                fn_bond_regex::fn_oddfyield(sched, vals[4], vals[5], vals[6], conv)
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
            let conv = fn_bond_regex::BondConvention {
                freq_raw: vals[6],
                basis_raw: vals[7],
                date_1904,
            };
            let res = if name == "ODDLPRICE" {
                fn_bond_regex::fn_oddlprice(
                    vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], conv,
                )
            } else {
                fn_bond_regex::fn_oddlyield(
                    vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], conv,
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
                fn_bond_regex::fn_amordegrc(fn_bond_regex::FrenchAmorParams {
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
