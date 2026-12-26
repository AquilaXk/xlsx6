use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_math_date(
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
        "SUM" => match aggregate_args(args, current_sheet, caller, wb, plan, env, depth) {
            Ok(a) => {
                if !a.sum.is_finite() {
                    CellValue::Error(CalcError::Num)
                } else {
                    CellValue::Number(normalize_excel_f64(a.sum))
                }
            }
            Err(e) => CellValue::Error(e),
        },
        "AVERAGE" => match aggregate_args(args, current_sheet, caller, wb, plan, env, depth) {
            Ok(a) => {
                if a.count == 0 {
                    CellValue::Error(CalcError::DivZero)
                } else if !a.sum.is_finite() {
                    CellValue::Error(CalcError::Num)
                } else {
                    let avg = a.sum / (a.count as f64);
                    if !avg.is_finite() {
                        CellValue::Error(CalcError::Num)
                    } else {
                        CellValue::Number(normalize_excel_f64(avg))
                    }
                }
            }
            Err(e) => CellValue::Error(e),
        },
        "COUNT" => {
            if args.len() == 1 {
                if let Ok((_, sheet, rect)) =
                    resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
                {
                    if rect.min_row == rect.max_row {
                        if let Ok(cnt) = sheet.fast_popcnt_numeric_in_row_span(
                            rect.min_row,
                            rect.min_col,
                            rect.max_col,
                        ) {
                            return CellValue::Number(cnt as f64);
                        }
                    }
                }
            }
            let mut cnt = 0u64;
            for arg in args {
                if let Some(Ok(rects)) =
                    try_resolve_multi_rects(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    {
                        for (sheet, rect) in rects {
                            let mut sub = NumericAgg::default();
                            if plan.aggregate_rect(sheet, rect, &mut sub).is_ok() {
                                cnt += sub.count;
                            } else {
                                for (_, c) in sheet.iter_populated_in_rect(
                                    rect.min_row,
                                    rect.min_col,
                                    rect.max_row,
                                    rect.max_col,
                                ) {
                                    if matches!(c.value, CellValue::Number(_)) {
                                        cnt += 1;
                                    }
                                }
                            }
                        }
                        continue;
                    }
                }
                if let Ok((_, sheet, rect)) =
                    resolve_rect_arg(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    let mut sub = NumericAgg::default();
                    if plan.aggregate_rect(sheet, rect, &mut sub).is_ok() {
                        cnt += sub.count;
                    } else {
                        for (_, c) in sheet.iter_populated_in_rect(
                            rect.min_row,
                            rect.min_col,
                            rect.max_row,
                            rect.max_col,
                        ) {
                            if matches!(c.value, CellValue::Number(_)) {
                                cnt += 1;
                            }
                        }
                    }
                } else {
                    let v = eval_arg_scalar(arg, current_sheet, caller, wb, plan, env, depth);
                    if coerce_num(&v).is_ok() && !v.is_blank() {
                        cnt += 1;
                    }
                }
            }
            CellValue::Number(cnt as f64)
        }
        "COUNTA" => {
            let mut total = 0u64;
            for arg in args {
                if let Some(m_res) =
                    try_resolve_multi_rects(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    match m_res {
                        Ok(rects) => {
                            for (sheet, rect) in rects {
                                for (_, c) in sheet.iter_populated_in_rect(
                                    rect.min_row,
                                    rect.min_col,
                                    rect.max_row,
                                    rect.max_col,
                                ) {
                                    if !c.value.is_blank() {
                                        total += 1;
                                    }
                                }
                            }
                            continue;
                        }
                        Err(e) => return CellValue::Error(e),
                    }
                }
                if let Ok((_, sheet, rect)) =
                    resolve_rect_arg(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    for (_, c) in sheet.iter_populated_in_rect(
                        rect.min_row,
                        rect.min_col,
                        rect.max_row,
                        rect.max_col,
                    ) {
                        if !c.value.is_blank() {
                            total += 1;
                        }
                    }
                } else {
                    match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                        RtVal::Omitted => total += 1,
                        RtVal::Scalar(v) => {
                            if !v.is_blank() {
                                total += 1;
                            }
                        }
                        RtVal::Array(g) => {
                            total += g.data.iter().filter(|v| !v.is_blank()).count() as u64;
                        }
                        RtVal::Lambda(_) => {}
                    }
                }
            }
            CellValue::Number(total as f64)
        }
        "COUNTBLANK" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                Ok((_, sheet, rect)) => {
                    let mut non_empty = 0u64;
                    for (_, c) in sheet.iter_populated_in_rect(
                        rect.min_row,
                        rect.min_col,
                        rect.max_row,
                        rect.max_col,
                    ) {
                        let empty_str = matches!(&c.value, CellValue::Text(s) if s.is_empty());
                        if !c.value.is_blank() && !empty_str {
                            non_empty += 1;
                        }
                    }
                    CellValue::Number((rect.cell_area().saturating_sub(non_empty)) as f64)
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "MIN" => match aggregate_args(args, current_sheet, caller, wb, plan, env, depth) {
            Ok(a) => CellValue::Number(if a.count == 0 { 0.0 } else { a.min }),
            Err(e) => CellValue::Error(e),
        },
        "MAX" => match aggregate_args(args, current_sheet, caller, wb, plan, env, depth) {
            Ok(a) => CellValue::Number(if a.count == 0 { 0.0 } else { a.max }),
            Err(e) => CellValue::Error(e),
        },
        "PRODUCT" => {
            match collect_numbers_from_args(args, current_sheet, caller, wb, plan, env, depth) {
                Ok(nums) => {
                    if nums.is_empty() {
                        CellValue::Number(0.0)
                    } else {
                        let p: f64 = nums.into_iter().product();
                        if !p.is_finite() {
                            CellValue::Error(CalcError::Num)
                        } else {
                            CellValue::Number(normalize_excel_f64(p))
                        }
                    }
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "SUMSQ" => {
            match collect_numbers_from_args(args, current_sheet, caller, wb, plan, env, depth) {
                Ok(nums) => {
                    let s: f64 = nums.into_iter().map(|x| x * x).sum();
                    if !s.is_finite() {
                        CellValue::Error(CalcError::Num)
                    } else {
                        CellValue::Number(normalize_excel_f64(s))
                    }
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "GCD" | "LCM" => {
            if args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let mut nums = Vec::new();
            let mut saw_multi_cell_range = false;
            for arg in args {
                if let Some(m_res) =
                    try_resolve_multi_rects(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    let rects = match m_res {
                        Ok(r) => r,
                        Err(e) => return CellValue::Error(e),
                    };
                    for (sheet, rect) in rects {
                        if rect.cell_area() > 1 {
                            saw_multi_cell_range = true;
                        }
                        let mut pop_cnt = 0u64;
                        let mut saw_blank_val = false;
                        for (_, cell) in sheet.iter_populated_in_rect(
                            rect.min_row,
                            rect.min_col,
                            rect.max_row,
                            rect.max_col,
                        ) {
                            pop_cnt += 1;
                            if cell.value.is_blank() {
                                saw_blank_val = true;
                            }
                            match &cell.value {
                                CellValue::Blank => {}
                                CellValue::Number(n) => nums.push(*n),
                                CellValue::Bool(_) => return CellValue::Error(CalcError::Value),
                                CellValue::Text(s) => match coerce_num(&CellValue::Text(s.clone()))
                                {
                                    Ok(n) => nums.push(n),
                                    Err(e) => return CellValue::Error(e),
                                },
                                CellValue::Error(e) => return CellValue::Error(*e),
                            }
                        }
                        if rect.cell_area() > 1 && (pop_cnt < rect.cell_area() || saw_blank_val) {
                            nums.push(0.0);
                        }
                    }
                } else {
                    if matches!(arg, Expr::Omitted) {
                        return CellValue::Error(CalcError::NotAvailable);
                    }
                    match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                        RtVal::Omitted => return CellValue::Error(CalcError::NotAvailable),
                        RtVal::Scalar(v) => {
                            if matches!(v, CellValue::Bool(_)) {
                                return CellValue::Error(CalcError::Value);
                            }
                            if !v.is_blank() {
                                match coerce_num(&v) {
                                    Ok(n) => nums.push(n),
                                    Err(e) => return CellValue::Error(e),
                                }
                            }
                        }
                        RtVal::Array(g) => {
                            saw_multi_cell_range = true;
                            for v in &g.data {
                                match v {
                                    CellValue::Blank => {}
                                    CellValue::Number(n) => nums.push(*n),
                                    CellValue::Bool(_) => {
                                        return CellValue::Error(CalcError::Value)
                                    }
                                    CellValue::Text(_) => match coerce_num(v) {
                                        Ok(n) => nums.push(n),
                                        Err(e) => return CellValue::Error(e),
                                    },
                                    CellValue::Error(e) => return CellValue::Error(*e),
                                }
                            }
                        }
                        RtVal::Lambda(_) => return CellValue::Error(CalcError::Calc),
                    }
                }
            }
            if nums.is_empty() {
                if saw_multi_cell_range {
                    return CellValue::Number(0.0);
                }
                return CellValue::Error(CalcError::Value);
            }
            let res = if name == "GCD" {
                fn_math::fn_gcd(&nums)
            } else {
                fn_math::fn_lcm(&nums)
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "FACTDOUBLE" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            if matches!(v0, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            match coerce_num(&v0) {
                Ok(nf) => {
                    let n = nf.trunc() as i64;
                    if !(-1..=300).contains(&n) {
                        CellValue::Error(CalcError::Num)
                    } else if n <= 1 {
                        CellValue::Number(1.0)
                    } else {
                        let mut acc = 1.0f64;
                        let mut k = n;
                        while k > 1 {
                            acc *= k as f64;
                            k -= 2;
                        }
                        if acc.is_finite() {
                            CellValue::Number(normalize_excel_f64(acc))
                        } else {
                            CellValue::Error(CalcError::Num)
                        }
                    }
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "MULTINOMIAL" => {
            if args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let mut vals = Vec::new();
            for arg in args {
                if let Some(m_res) =
                    try_resolve_multi_rects(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    let rects = match m_res {
                        Ok(r) => r,
                        Err(e) => return CellValue::Error(e),
                    };
                    for (sheet, rect) in rects {
                        for (_, cell) in sheet.iter_populated_in_rect(
                            rect.min_row,
                            rect.min_col,
                            rect.max_row,
                            rect.max_col,
                        ) {
                            match &cell.value {
                                CellValue::Blank => {}
                                CellValue::Number(n) => vals.push(*n),
                                CellValue::Bool(_) => return CellValue::Error(CalcError::Value),
                                CellValue::Text(_) => match coerce_num(&cell.value) {
                                    Ok(n) => vals.push(n),
                                    Err(e) => return CellValue::Error(e),
                                },
                                CellValue::Error(e) => return CellValue::Error(*e),
                            }
                        }
                    }
                } else {
                    match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                        RtVal::Omitted => vals.push(0.0),
                        RtVal::Scalar(v) => {
                            if matches!(v, CellValue::Bool(_)) {
                                return CellValue::Error(CalcError::Value);
                            }
                            match coerce_num(&v) {
                                Ok(n) => vals.push(n),
                                Err(e) => return CellValue::Error(e),
                            }
                        }
                        RtVal::Array(g) => {
                            for v in &g.data {
                                if matches!(v, CellValue::Bool(_)) {
                                    return CellValue::Error(CalcError::Value);
                                }
                                if !v.is_blank() {
                                    match coerce_num(v) {
                                        Ok(n) => vals.push(n),
                                        Err(e) => return CellValue::Error(e),
                                    }
                                }
                            }
                        }
                        RtVal::Lambda(_) => return CellValue::Error(CalcError::Calc),
                    }
                }
            }
            let mut sum_n = 0i64;
            let mut log_den = 0.0f64;
            for v in vals {
                let k = v.trunc() as i64;
                if v < 0.0 || k < 0 {
                    return CellValue::Error(CalcError::Num);
                }
                sum_n += k;
                if let Ok(lg) = fn_special_dist::gammaln((k + 1) as f64) {
                    log_den += lg;
                }
            }
            match fn_special_dist::gammaln((sum_n + 1) as f64) {
                Ok(lg_num) => {
                    let out = (lg_num - log_den).exp().round();
                    if out.is_finite() {
                        CellValue::Number(normalize_excel_f64(out))
                    } else {
                        CellValue::Error(CalcError::Num)
                    }
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "AVERAGEA" | "MINA" | "MAXA" | "VARA" | "VARPA" | "STDEVA" | "STDEVPA" => {
            if args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let mut nums = Vec::new();
            for arg in args {
                if let Some(m_res) =
                    try_resolve_multi_rects(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    let rects = match m_res {
                        Ok(r) => r,
                        Err(e) => return CellValue::Error(e),
                    };
                    for (sheet, rect) in rects {
                        for (_, cell) in sheet.iter_populated_in_rect(
                            rect.min_row,
                            rect.min_col,
                            rect.max_row,
                            rect.max_col,
                        ) {
                            match &cell.value {
                                CellValue::Blank => {}
                                CellValue::Number(n) => nums.push(*n),
                                CellValue::Bool(b) => nums.push(if *b { 1.0 } else { 0.0 }),
                                CellValue::Text(_) => nums.push(0.0),
                                CellValue::Error(e) => return CellValue::Error(*e),
                            }
                        }
                    }
                } else {
                    match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                        RtVal::Omitted => nums.push(0.0),
                        RtVal::Scalar(v) => match coerce_num(&v) {
                            Ok(n) => nums.push(n),
                            Err(e) => return CellValue::Error(e),
                        },
                        RtVal::Array(g) => {
                            for v in &g.data {
                                match v {
                                    CellValue::Blank => {}
                                    CellValue::Number(n) => nums.push(*n),
                                    CellValue::Bool(b) => nums.push(if *b { 1.0 } else { 0.0 }),
                                    CellValue::Text(_) => nums.push(0.0),
                                    CellValue::Error(e) => return CellValue::Error(*e),
                                }
                            }
                        }
                        RtVal::Lambda(_) => return CellValue::Error(CalcError::Calc),
                    }
                }
            }
            match name {
                "AVERAGEA" => {
                    if nums.is_empty() {
                        CellValue::Error(CalcError::DivZero)
                    } else {
                        let s: f64 = nums.iter().sum();
                        CellValue::Number(normalize_excel_f64(s / (nums.len() as f64)))
                    }
                }
                "MINA" => CellValue::Number(if nums.is_empty() {
                    0.0
                } else {
                    nums.into_iter().fold(f64::INFINITY, f64::min)
                }),
                "MAXA" => CellValue::Number(if nums.is_empty() {
                    0.0
                } else {
                    nums.into_iter().fold(f64::NEG_INFINITY, f64::max)
                }),
                "VARA" => match fn_stat_text::fn_variance(&nums, true) {
                    Ok(v) => CellValue::Number(v),
                    Err(e) => CellValue::Error(e),
                },
                "VARPA" => match fn_stat_text::fn_variance(&nums, false) {
                    Ok(v) => CellValue::Number(v),
                    Err(e) => CellValue::Error(e),
                },
                "STDEVA" => match fn_stat_text::fn_variance(&nums, true) {
                    Ok(v) => CellValue::Number(normalize_excel_f64(v.sqrt())),
                    Err(e) => CellValue::Error(e),
                },
                _ => match fn_stat_text::fn_variance(&nums, false) {
                    Ok(v) => CellValue::Number(normalize_excel_f64(v.sqrt())),
                    Err(e) => CellValue::Error(e),
                },
            }
        }
        "ARABIC" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v).and_then(|s| fn_math::fn_arabic(&s)) {
                Ok(n) => CellValue::Number(n),
                Err(e) => CellValue::Error(e),
            }
        }
        "ROMAN" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let v0 = eval_s(0, plan);
            let n = match coerce_num(&v0) {
                Ok(x) => x.trunc() as i32,
                Err(e) => return CellValue::Error(e),
            };
            let form = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                let v1 = eval_s(1, plan);
                match v1 {
                    CellValue::Bool(true) => 0,
                    CellValue::Bool(false) => 4,
                    other => match coerce_num(&other) {
                        Ok(f) => f.trunc() as i32,
                        Err(e) => return CellValue::Error(e),
                    },
                }
            } else {
                0
            };
            match fn_math::fn_roman(n, form) {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "ABS" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_num(&v) {
                Ok(n) => CellValue::Number(n.abs()),
                Err(e) => CellValue::Error(e),
            }
        }
        "INT" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_num(&v) {
                Ok(n) => CellValue::Number(n.floor()),
                Err(e) => CellValue::Error(e),
            }
        }
        "SQRT" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_num(&v) {
                Ok(n) if n >= 0.0 => CellValue::Number(normalize_excel_f64(n.sqrt())),
                Ok(_) => CellValue::Error(CalcError::Num),
                Err(e) => CellValue::Error(e),
            }
        }
        "MOD" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let a = eval_s(0, plan);
            let b = eval_s(1, plan);
            let n = match coerce_num(&a) {
                Ok(v) => v,
                Err(e) => return CellValue::Error(e),
            };
            let d = match coerce_num(&b) {
                Ok(v) => v,
                Err(e) => return CellValue::Error(e),
            };
            if d == 0.0 {
                return CellValue::Error(CalcError::DivZero);
            }
            CellValue::Number(normalize_excel_f64(n - d * (n / d).floor()))
        }
        "POWER" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let a = eval_s(0, plan);
            let b = eval_s(1, plan);
            let base = match coerce_num(&a) {
                Ok(v) => v,
                Err(e) => return CellValue::Error(e),
            };
            let exp = match coerce_num(&b) {
                Ok(v) => v,
                Err(e) => return CellValue::Error(e),
            };
            if base == 0.0 {
                if exp == 0.0 {
                    return CellValue::Error(CalcError::Num);
                } else if exp < 0.0 {
                    return CellValue::Error(CalcError::DivZero);
                } else {
                    return CellValue::Number(0.0);
                }
            }
            let out = if base < 0.0 && exp.fract() != 0.0 {
                let inv = 1.0 / exp;
                let inv_r = inv.round();
                if (inv - inv_r).abs() <= 1e-12 * inv_r.abs().max(1.0) && (inv_r as i64) % 2 != 0 {
                    -((-base).powf(exp))
                } else {
                    f64::NAN
                }
            } else {
                base.powf(exp)
            };
            if out.is_infinite() && exp < 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else if out.is_nan() || out.is_infinite() {
                CellValue::Error(CalcError::Num)
            } else {
                CellValue::Number(normalize_excel_f64(out))
            }
        }
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "ROUNDBANK" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let a = eval_s(0, plan);
            let b = eval_s(1, plan);
            let val = match coerce_num(&a) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let digits = match coerce_num(&b) {
                Ok(n) => n.trunc() as i32,
                Err(e) => return CellValue::Error(e),
            };
            if val == 0.0 {
                return CellValue::Number(0.0);
            }
            if digits > 308 {
                return CellValue::Number(val);
            }
            if digits < -308 {
                return if name == "ROUNDUP" {
                    CellValue::Error(CalcError::Num)
                } else {
                    CellValue::Number(0.0)
                };
            }
            let out = if digits >= 0 {
                let factor = 10f64.powi(digits);
                let scaled = val * factor;
                if !scaled.is_finite() {
                    val
                } else {
                    let scaled_15: f64 = format!("{:.14e}", scaled).parse().unwrap_or(scaled);
                    let r = match name {
                        "ROUNDUP" => {
                            if scaled_15 >= 0.0 {
                                scaled_15.ceil()
                            } else {
                                scaled_15.floor()
                            }
                        }
                        "ROUNDDOWN" => scaled_15.trunc(),
                        "ROUNDBANK" => scaled_15.round_ties_even(),
                        _ => {
                            let s = if scaled >= 0.0 { 1.0 } else { -1.0 };
                            let half = scaled.abs() + 0.5;
                            let tol = 64.0 * f64::EPSILON * scaled.abs().max(1.0);
                            s * if (half.ceil() - half) <= tol {
                                half.ceil()
                            } else {
                                half.floor()
                            }
                        }
                    };
                    r / factor
                }
            } else {
                let inv_factor = 10f64.powi(-digits);
                if !inv_factor.is_finite() {
                    0.0
                } else {
                    let scaled = val / inv_factor;
                    let r = match name {
                        "ROUNDUP" => {
                            if scaled >= 0.0 {
                                scaled.ceil()
                            } else {
                                scaled.floor()
                            }
                        }
                        "ROUNDDOWN" => scaled.trunc(),
                        "ROUNDBANK" => {
                            let scaled_15: f64 =
                                format!("{:.14e}", scaled).parse().unwrap_or(scaled);
                            scaled_15.round_ties_even()
                        }
                        _ => {
                            let s = if scaled >= 0.0 { 1.0 } else { -1.0 };
                            let half = scaled.abs() + 0.5;
                            let tol = 64.0 * f64::EPSILON * scaled.abs().max(1.0);
                            s * if (half.ceil() - half) <= tol {
                                half.ceil()
                            } else {
                                half.floor()
                            }
                        }
                    };
                    r * inv_factor
                }
            };
            if !out.is_finite() {
                CellValue::Error(CalcError::Num)
            } else {
                CellValue::Number(normalize_excel_f64(out))
            }
        }
        "DATE" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let yv = eval_s(0, plan);
            let mv = eval_s(1, plan);
            let dv = eval_s(2, plan);
            let res = (|| {
                fn_datetime::fn_date_with_system(
                    coerce_num(&yv)?,
                    coerce_num(&mv)?,
                    coerce_num(&dv)?,
                    wb.date_system(),
                )
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "DATEVALUE" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v).and_then(|s| fn_datetime::parse_datevalue(&s, date_1904)) {
                Ok(n) => CellValue::Number(n),
                Err(e) => CellValue::Error(e),
            }
        }
        "TIME" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let hv = eval_s(0, plan);
            let mv = eval_s(1, plan);
            let sv = eval_s(2, plan);
            let res =
                (|| fn_datetime::fn_time(coerce_num(&hv)?, coerce_num(&mv)?, coerce_num(&sv)?))();
            match res {
                Ok(n) => CellValue::Number(n),
                Err(e) => CellValue::Error(e),
            }
        }
        "TIMEVALUE" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v).and_then(|s| fn_datetime::parse_timevalue(&s)) {
                Ok(n) => CellValue::Number(n),
                Err(e) => CellValue::Error(e),
            }
        }
        "YEAR" | "MONTH" | "DAY" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_num(&v).and_then(|s| serial_to_ymd_with_system(s, wb.date_system())) {
                Ok((y, m, d)) => CellValue::Number(match name {
                    "YEAR" => y as f64,
                    "MONTH" => m as f64,
                    _ => d as f64,
                }),
                Err(e) => CellValue::Error(e),
            }
        }
        "HOUR" | "MINUTE" | "SECOND" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_num(&v).and_then(fn_datetime::excel_serial_to_hms) {
                Ok((h, m, s)) => CellValue::Number(match name {
                    "HOUR" => h as f64,
                    "MINUTE" => m as f64,
                    _ => s as f64,
                }),
                Err(e) => CellValue::Error(e),
            }
        }
        "DAYS" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let e_v = eval_s(0, plan);
            let s_v = eval_s(1, plan);
            let max_s = if date_1904 { 2_957_003.0 } else { 2_958_465.0 };
            match (coerce_num(&e_v), coerce_num(&s_v)) {
                (Ok(end_d), Ok(start_d)) => {
                    if end_d < 0.0
                        || start_d < 0.0
                        || end_d.floor() > max_s
                        || start_d.floor() > max_s
                    {
                        CellValue::Error(CalcError::Num)
                    } else {
                        CellValue::Number(end_d.floor() - start_d.floor())
                    }
                }
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        "DAYS360" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let sv = eval_s(0, plan);
            let ev = eval_s(1, plan);
            let eu = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let mv = eval_s(2, plan);
                match coerce_bool(&mv) {
                    Ok(b) => b,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                false
            };
            match (coerce_num(&sv), coerce_num(&ev)) {
                (Ok(s), Ok(e)) => match fn_datetime::fn_days360(s, e, eu, date_1904) {
                    Ok(v) => CellValue::Number(v),
                    Err(err) => CellValue::Error(err),
                },
                (Err(err), _) | (_, Err(err)) => CellValue::Error(err),
            }
        }
        "EDATE" | "EOMONTH" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            if matches!(args[0], Expr::Omitted) || matches!(args[1], Expr::Omitted) {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let sv = eval_s(0, plan);
            if let CellValue::Error(e) = sv {
                return CellValue::Error(e);
            }
            let mv = eval_s(1, plan);
            if let CellValue::Error(e) = mv {
                return CellValue::Error(e);
            }
            if matches!(sv, CellValue::Bool(_)) || matches!(mv, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            match (coerce_num(&sv), coerce_num(&mv)) {
                (Ok(s), Ok(m)) => {
                    let r = if name == "EDATE" {
                        fn_datetime::fn_edate(s, m, date_1904)
                    } else {
                        fn_datetime::fn_eomonth(s, m, date_1904)
                    };
                    match r {
                        Ok(v) => CellValue::Number(v),
                        Err(e) => CellValue::Error(e),
                    }
                }
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        "WEEKDAY" | "WEEKNUM" | "ISOWEEKNUM" => {
            if args.is_empty() || args.len() > 2 || (name == "ISOWEEKNUM" && args.len() != 1) {
                return CellValue::Error(CalcError::Value);
            }
            if name == "WEEKNUM" && matches!(args[0], Expr::Omitted) {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let sv = eval_s(0, plan);
            if let CellValue::Error(e) = sv {
                return CellValue::Error(e);
            }
            if name == "WEEKNUM" && matches!(sv, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let s = match coerce_num(&sv) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let max_s = if date_1904 { 2_957_003.0 } else { 2_958_465.0 };
            if name != "WEEKDAY" && (s < 0.0 || !s.is_finite() || s.floor() > max_s) {
                return CellValue::Error(CalcError::Num);
            }
            let rt = if args.len() == 2 {
                if matches!(args[1], Expr::Omitted) {
                    if name == "WEEKNUM" {
                        return CellValue::Error(CalcError::NotAvailable);
                    }
                    1
                } else {
                    let rv = eval_s(1, plan);
                    if let CellValue::Error(e) = rv {
                        return CellValue::Error(e);
                    }
                    if name == "WEEKNUM" && matches!(rv, CellValue::Bool(_)) {
                        return CellValue::Error(CalcError::Value);
                    }
                    match coerce_num(&rv) {
                        Ok(n) => n.trunc() as i32,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            } else {
                1
            };
            if name == "WEEKDAY" && (s < 0.0 || !s.is_finite() || s.floor() > max_s) {
                return CellValue::Error(CalcError::Num);
            }
            let res = match name {
                "WEEKDAY" => fn_datetime::fn_weekday(s, rt, date_1904),
                "WEEKNUM" => fn_datetime::fn_weeknum(s, rt, date_1904),
                _ => fn_datetime::fn_isoweeknum(s, date_1904),
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "DATEDIF" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let sv = eval_s(0, plan);
            let ev = eval_s(1, plan);
            let uv = eval_s(2, plan);
            let res = (|| {
                fn_datetime::fn_datedif(
                    coerce_num(&sv)?,
                    coerce_num(&ev)?,
                    &coerce_text(&uv)?,
                    date_1904,
                )
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "YEARFRAC" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let sv = eval_s(0, plan);
            let ev = eval_s(1, plan);
            if matches!(sv, CellValue::Bool(_)) || matches!(ev, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let basis = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let bv = eval_s(2, plan);
                if matches!(bv, CellValue::Bool(_)) {
                    return CellValue::Error(CalcError::Value);
                }
                match coerce_num(&bv) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0
            };
            let res = (|| {
                fn_datetime::fn_yearfrac(coerce_num(&sv)?, coerce_num(&ev)?, basis, date_1904)
            })();
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "NETWORKDAYS" | "NETWORKDAYS.INTL" | "WORKDAY" | "WORKDAY.INTL" => {
            let is_intl = name.ends_with(".INTL");
            let is_net = name.starts_with("NETWORKDAYS");
            let max_args = if is_intl { 4 } else { 3 };
            if args.len() < 2 || args.len() > max_args {
                return CellValue::Error(CalcError::Value);
            }
            if matches!(args[0], Expr::Omitted) || matches!(args[1], Expr::Omitted) {
                return CellValue::Error(CalcError::NotAvailable);
            }
            let hol_idx = if is_intl { 3 } else { 2 };
            let mut holidays = Vec::new();
            if args.len() > hol_idx && !matches!(args[hol_idx], Expr::Omitted) {
                let h_grid = match rt_to_grid(eval_rt(
                    &args[hol_idx],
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
                for hv in &h_grid.data {
                    match hv {
                        CellValue::Blank => {}
                        CellValue::Error(e) => return CellValue::Error(*e),
                        CellValue::Bool(_) => return CellValue::Error(CalcError::Value),
                        CellValue::Number(n) => {
                            if *n < 0.0 || n.floor() > 2_958_465.0 {
                                return CellValue::Error(CalcError::Num);
                            }
                            holidays.push(*n);
                        }
                        CellValue::Text(s) => {
                            if s.trim().is_empty() {
                                return CellValue::Error(CalcError::Value);
                            }
                            match coerce_num(hv) {
                                Ok(n) => {
                                    if n < 0.0 || n.floor() > 2_958_465.0 {
                                        return CellValue::Error(CalcError::Num);
                                    }
                                    holidays.push(n);
                                }
                                Err(e) => return CellValue::Error(e),
                            }
                        }
                    }
                }
            }
            let a0 = eval_s(0, plan);
            if let CellValue::Error(e) = a0 {
                return CellValue::Error(e);
            }
            let a1 = eval_s(1, plan);
            if let CellValue::Error(e) = a1 {
                return CellValue::Error(e);
            }
            if matches!(a0, CellValue::Bool(_)) || matches!(a1, CellValue::Bool(_)) {
                return CellValue::Error(CalcError::Value);
            }
            let (s_num, second_num) = match (coerce_num(&a0), coerce_num(&a1)) {
                (Ok(x), Ok(y)) => (x, y),
                (Err(e), _) | (_, Err(e)) => return CellValue::Error(e),
            };
            let w_mask = if is_intl && args.len() >= 3 && !matches!(args[2], Expr::Omitted) {
                let wv = eval_s(2, plan);
                let res = match wv {
                    CellValue::Text(s) => {
                        fn_datetime::compile_weekend_bitmask(None, Some(&s), is_net)
                    }
                    other => coerce_num(&other).and_then(|n| {
                        fn_datetime::compile_weekend_bitmask(Some(n.trunc() as i32), None, is_net)
                    }),
                };
                match res {
                    Ok(m) => m,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                (1 << 5) | (1 << 6)
            };
            let res = if name.starts_with("NETWORKDAYS") {
                fn_datetime::fn_networkdays_bitmask(s_num, second_num, w_mask, &holidays, date_1904)
            } else {
                fn_datetime::fn_workday_bitmask(s_num, second_num, w_mask, &holidays, date_1904)
            };
            match res {
                Ok(v) => CellValue::Number(v),
                Err(e) => CellValue::Error(e),
            }
        }
        "TODAY" => CellValue::Number(
            wb.now_serial()
                .unwrap_or_else(|| current_now_serial_with_system(wb.date_system()))
                .trunc(),
        ),
        "NOW" => CellValue::Number(
            wb.now_serial()
                .unwrap_or_else(|| current_now_serial_with_system(wb.date_system())),
        ),
        _ => super::logic_info_text::eval_logic_info_text(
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
