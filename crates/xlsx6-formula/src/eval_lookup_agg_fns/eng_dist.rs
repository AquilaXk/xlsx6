use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_eng_dist(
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
        | "IMCSC" | "IMSINH" | "IMCOSH" | "IMTANH" | "IMCOTH" | "IMSECH" | "IMCSCH" | "IMEXP"
        | "IMLN" | "IMLOG10" | "IMLOG2" | "IMSQRT" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v).and_then(|s| fn_fin_eng::eval_unary_complex(name, &s)) {
                Ok(cv) => cv,
                Err(e) => CellValue::Error(e),
            }
        }
        "IMLOG" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let base = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                let v1 = eval_s(1, plan);
                match coerce_num(&v1) {
                    Ok(n) => n,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                10.0
            };
            match coerce_text(&v0).and_then(|s| fn_fin_eng::eval_imlog(&s, base)) {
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
        "AVERAGE.WEIGHTED" => {
            if args.len() < 2 || args.len() > 254 {
                return CellValue::Error(CalcError::Value);
            }
            let mut pairs: Vec<(ArrayGrid, Option<ArrayGrid>)> =
                Vec::with_capacity(args.len().div_ceil(2));
            for chunk in args.chunks(2) {
                let vg = match rt_to_grid(eval_rt(
                    &chunk[0],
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
                for c in &vg.data {
                    if let CellValue::Error(e) = c {
                        return CellValue::Error(*e);
                    }
                }
                let wg = if let Some(w_arg) = chunk.get(1) {
                    let g = match rt_to_grid(eval_rt(
                        w_arg,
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
                    for c in &g.data {
                        if let CellValue::Error(e) = c {
                            return CellValue::Error(*e);
                        }
                    }
                    Some(g)
                } else {
                    None
                };
                pairs.push((vg, wg));
            }
            for (vg, wg) in &pairs {
                if let Some(wg) = wg {
                    if vg.rows != wg.rows || vg.cols != wg.cols {
                        return CellValue::Error(CalcError::Value);
                    }
                }
            }
            if args.len() % 2 == 1 {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let mut weighted_sum = 0.0f64;
            let mut weight_total = 0.0f64;
            for (vg, wg) in &pairs {
                let Some(wg) = wg else { continue };
                for (val_c, w_c) in vg.data.iter().zip(&wg.data) {
                    match (val_c, w_c) {
                        (CellValue::Number(v), CellValue::Number(w)) if *w >= 0.0 => {
                            weighted_sum += v * w;
                            weight_total += w;
                        }
                        (CellValue::Number(_), _) | (_, CellValue::Number(_)) => {
                            return CellValue::Error(CalcError::Value);
                        }
                        _ => {}
                    }
                }
            }
            if weight_total == 0.0 {
                return CellValue::Error(CalcError::DivZero);
            }
            let out = weighted_sum / weight_total;
            if out.is_finite() {
                CellValue::Number(normalize_excel_f64(out))
            } else {
                CellValue::Error(CalcError::Num)
            }
        }
        "MARGINOFERROR" => {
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
            let cv = eval_s(1, plan);
            let conf = match coerce_num(&cv) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            if !conf.is_finite() || conf <= 0.0 || conf >= 1.0 {
                return CellValue::Error(CalcError::Num);
            }
            if nums.len() < 2 {
                return CellValue::Error(CalcError::DivZero);
            }
            let mut mean = 0.0f64;
            let mut m2 = 0.0f64;
            for (i, &x) in nums.iter().enumerate() {
                let k = (i + 1) as f64;
                let delta = x - mean;
                mean += delta / k;
                m2 += delta * (x - mean);
            }
            let n = nums.len() as f64;
            let sd = (m2 / (n - 1.0)).sqrt();
            if sd <= 0.0 || !sd.is_finite() {
                return CellValue::Error(CalcError::Num);
            }
            match fn_special_dist::fn_t_inv_2t(1.0 - conf, n - 1.0) {
                Ok(t) => {
                    let out = t.abs() * sd / n.sqrt();
                    if out.is_finite() {
                        CellValue::Number(normalize_excel_f64(out))
                    } else {
                        CellValue::Error(CalcError::Num)
                    }
                }
                Err(e) => CellValue::Error(e),
            }
        }
        _ => super::bond_regex_ets::eval_bond_regex_ets(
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
