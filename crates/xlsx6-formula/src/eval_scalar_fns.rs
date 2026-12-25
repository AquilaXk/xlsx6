#![forbid(unsafe_code)]

use crate::{
    aggregate_args, array_val, char_to_cp1252_byte, coerce_bool, coerce_num, coerce_text,
    collect_numbers_from_args, compare_values, cp1252_byte_to_char, eval_arg_scalar,
    eval_lookup_agg_fns, eval_rt, fn_cjk_ets_pivot, fn_datetime, fn_lookup_db, fn_math,
    fn_special_dist, fn_stat_text, format_excel_num, normalize_excel_f64, resolve_rect_arg,
    rt_to_grid, rt_to_scalar, try_resolve_multi_rects, Expr, LexicalEnv, NumericAgg,
    QueryPlanContext, RtVal, WorkbookView,
};
use xlsx6_grid::{
    current_now_serial_with_system, serial_to_ymd_with_system, CalcError, CellAddr, CellValue,
    SheetId,
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_scalar_function(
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
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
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
        "IF" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let c0 = eval_s(0, plan);
            let cond = match coerce_bool(&c0) {
                Ok(b) => b,
                Err(e) => return CellValue::Error(e),
            };
            if cond {
                if matches!(args[1], Expr::Omitted) {
                    CellValue::Number(0.0)
                } else {
                    eval_s(1, plan)
                }
            } else if args.len() == 3 {
                if matches!(args[2], Expr::Omitted) {
                    CellValue::Number(0.0)
                } else {
                    eval_s(2, plan)
                }
            } else {
                CellValue::Bool(false)
            }
        }
        "IFERROR" | "IFNA" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let primary = eval_s(0, plan);
            let catch = if name == "IFNA" {
                matches!(primary, CellValue::Error(CalcError::NotAvailable))
            } else {
                matches!(primary, CellValue::Error(_))
            };
            if catch {
                eval_s(1, plan)
            } else {
                primary
            }
        }
        "IFS" => {
            if args.len() < 2 || args.len() % 2 != 0 {
                return CellValue::Error(CalcError::Value);
            }
            for idx in (0..args.len()).step_by(2) {
                let cv = eval_s(idx, plan);
                match coerce_bool(&cv) {
                    Ok(true) => return eval_s(idx + 1, plan),
                    Ok(false) => {}
                    Err(e) => return CellValue::Error(e),
                }
            }
            CellValue::Error(CalcError::NotAvailable)
        }
        "SWITCH" => {
            if args.len() < 3 {
                return CellValue::Error(CalcError::Value);
            }
            let target = eval_s(0, plan);
            if let CellValue::Error(e) = target {
                return CellValue::Error(e);
            }
            let mut idx = 1usize;
            while idx + 1 < args.len() {
                let cand = eval_s(idx, plan);
                if compare_values(&target, &cand) == std::cmp::Ordering::Equal {
                    return eval_s(idx + 1, plan);
                }
                idx += 2;
            }
            if idx < args.len() {
                eval_s(idx, plan)
            } else {
                CellValue::Error(CalcError::NotAvailable)
            }
        }
        "AND" | "OR" | "XOR" => {
            if args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let mut bools = Vec::new();
            for arg in args {
                if let Ok((_, sheet, rect)) =
                    resolve_rect_arg(arg, current_sheet, caller, wb, plan, env, depth + 1)
                {
                    for (_, c) in sheet.iter_populated_in_rect(
                        rect.min_row,
                        rect.min_col,
                        rect.max_row,
                        rect.max_col,
                    ) {
                        match &c.value {
                            CellValue::Bool(b) => bools.push(*b),
                            CellValue::Number(n) => bools.push(*n != 0.0),
                            CellValue::Error(e) => return CellValue::Error(*e),
                            _ => {}
                        }
                    }
                } else {
                    match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                        RtVal::Omitted => {}
                        RtVal::Scalar(v) => match &v {
                            CellValue::Error(e) => return CellValue::Error(*e),
                            CellValue::Bool(b) => bools.push(*b),
                            CellValue::Number(n) => bools.push(*n != 0.0),
                            CellValue::Text(s) => {
                                if s.eq_ignore_ascii_case("true") {
                                    bools.push(true);
                                } else if s.eq_ignore_ascii_case("false") {
                                    bools.push(false);
                                }
                            }
                            CellValue::Blank => {}
                        },
                        RtVal::Array(g) => {
                            for v in &g.data {
                                match v {
                                    CellValue::Bool(b) => bools.push(*b),
                                    CellValue::Number(n) => bools.push(*n != 0.0),
                                    CellValue::Error(e) => return CellValue::Error(*e),
                                    _ => {}
                                }
                            }
                        }
                        RtVal::Lambda(_) => return CellValue::Error(CalcError::Calc),
                    }
                }
            }
            if bools.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            let res = match name {
                "AND" => bools.into_iter().all(|b| b),
                "OR" => bools.into_iter().any(|b| b),
                _ => (bools.into_iter().filter(|&b| b).count() % 2) == 1,
            };
            CellValue::Bool(res)
        }
        "NOT" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_bool(&v) {
                Ok(b) => CellValue::Bool(!b),
                Err(e) => CellValue::Error(e),
            }
        }
        "NA" => {
            if !args.is_empty() {
                CellValue::Error(CalcError::Value)
            } else {
                CellValue::Error(CalcError::NotAvailable)
            }
        }
        "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISNONTEXT" | "ISLOGICAL" | "ISERROR" | "ISERR"
        | "ISNA" | "ISODD" | "ISEVEN" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            let res = match name {
                "ISBLANK" => v.is_blank(),
                "ISNUMBER" => matches!(v, CellValue::Number(_)),
                "ISTEXT" => matches!(v, CellValue::Text(_)),
                "ISNONTEXT" => !matches!(v, CellValue::Text(_)),
                "ISLOGICAL" => matches!(v, CellValue::Bool(_)),
                "ISERROR" => matches!(v, CellValue::Error(_)),
                "ISNA" => matches!(v, CellValue::Error(CalcError::NotAvailable)),
                "ISERR" => {
                    matches!(v, CellValue::Error(e) if e != CalcError::NotAvailable)
                }
                "ISODD" | "ISEVEN" => {
                    if matches!(v, CellValue::Bool(_)) {
                        return CellValue::Error(CalcError::Value);
                    }
                    match coerce_num(&v) {
                        Ok(n) => {
                            let t = n.trunc().abs();
                            let is_even = (t % 2.0) == 0.0;
                            if name == "ISODD" {
                                !is_even
                            } else {
                                is_even
                            }
                        }
                        Err(e) => return CellValue::Error(e),
                    }
                }
                _ => false,
            };
            CellValue::Bool(res)
        }
        "HYPERLINK" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let loc = eval_s(0, plan);
            if let CellValue::Error(e) = loc {
                return CellValue::Error(e);
            }
            if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                let fn_v = eval_s(1, plan);
                if matches!(fn_v, CellValue::Blank) {
                    CellValue::Number(0.0)
                } else {
                    fn_v
                }
            } else {
                match coerce_text(&loc) {
                    Ok(s) => CellValue::Text(s),
                    Err(e) => CellValue::Error(e),
                }
            }
        }
        "ISREF" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let ok =
                resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1).is_ok();
            CellValue::Bool(ok)
        }
        "ISFORMULA" | "FORMULATEXT" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                Ok((_, sheet, rect)) => {
                    let rf = sheet
                        .get(CellAddr {
                            row: rect.min_row,
                            col: rect.min_col,
                        })
                        .and_then(|c| c.raw_formula.clone());
                    if name == "ISFORMULA" {
                        CellValue::Bool(rf.is_some())
                    } else {
                        match rf {
                            Some(f) => {
                                let clean = f
                                    .replace("_xlfn._xlws.", "")
                                    .replace("_XLFN._XLWS.", "")
                                    .replace("_xlfn.", "")
                                    .replace("_XLFN.", "")
                                    .replace("_xlpm.", "")
                                    .replace("_XLPM.", "");
                                CellValue::Text(clean)
                            }
                            None => CellValue::Error(CalcError::NotAvailable),
                        }
                    }
                }
                Err(_) => {
                    if name == "ISFORMULA" {
                        CellValue::Bool(false)
                    } else {
                        CellValue::Error(CalcError::NotAvailable)
                    }
                }
            }
        }
        "TYPE" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Array(_) => CellValue::Number(64.0),
                other => {
                    let code = match rt_to_scalar(other) {
                        CellValue::Blank | CellValue::Number(_) => 1.0,
                        CellValue::Text(_) => 2.0,
                        CellValue::Bool(_) => 4.0,
                        CellValue::Error(_) => 16.0,
                    };
                    CellValue::Number(code)
                }
            }
        }
        "ERROR.TYPE" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match eval_s(0, plan) {
                CellValue::Error(CalcError::Null) => CellValue::Number(1.0),
                CellValue::Error(CalcError::DivZero) => CellValue::Number(2.0),
                CellValue::Error(CalcError::Value) => CellValue::Number(3.0),
                CellValue::Error(CalcError::Ref) => CellValue::Number(4.0),
                CellValue::Error(CalcError::Name) => CellValue::Number(5.0),
                CellValue::Error(CalcError::Num) => CellValue::Number(6.0),
                CellValue::Error(CalcError::NotAvailable) => CellValue::Number(7.0),
                CellValue::Error(CalcError::Spill) => CellValue::Number(9.0),
                CellValue::Error(CalcError::Calc) => CellValue::Number(14.0),
                CellValue::Error(_) => CellValue::Number(8.0),
                _ => CellValue::Error(CalcError::NotAvailable),
            }
        }
        "N" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match eval_s(0, plan) {
                CellValue::Number(n) => CellValue::Number(n),
                CellValue::Bool(b) => CellValue::Number(if b { 1.0 } else { 0.0 }),
                CellValue::Error(e) => CellValue::Error(e),
                CellValue::Text(_) | CellValue::Blank => CellValue::Number(0.0),
            }
        }
        "T" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match eval_s(0, plan) {
                CellValue::Text(s) => CellValue::Text(s),
                CellValue::Error(e) => CellValue::Error(e),
                _ => CellValue::Text(String::new()),
            }
        }
        "ROW" | "COLUMN" => {
            if args.is_empty() {
                return CellValue::Number(if name == "ROW" {
                    caller.row as f64
                } else {
                    caller.col as f64
                });
            }
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                Ok((_, _, rect)) => CellValue::Number(if name == "ROW" {
                    rect.min_row as f64
                } else {
                    rect.min_col as f64
                }),
                Err(e) => CellValue::Error(e),
            }
        }
        "ROWS" | "COLUMNS" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            if let Ok((_, _, rect)) =
                resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                return CellValue::Number(if name == "ROWS" {
                    (rect.max_row - rect.min_row + 1) as f64
                } else {
                    (rect.max_col - rect.min_col + 1) as f64
                });
            }
            match rt_to_grid(eval_rt(
                &args[0],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )) {
                Ok(g) => CellValue::Number(if name == "ROWS" {
                    g.rows as f64
                } else {
                    g.cols as f64
                }),
                Err(e) => CellValue::Error(e),
            }
        }
        "SHEET" => {
            if args.is_empty() {
                return CellValue::Number((current_sheet.0 + 1) as f64);
            }
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            if let Ok((sid, _, _)) =
                resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                return CellValue::Number((sid.0 + 1) as f64);
            }
            match eval_s(0, plan) {
                CellValue::Text(sn) => match wb.sheet_id_by_name(&sn) {
                    Some(sid) => CellValue::Number((sid.0 + 1) as f64),
                    None => CellValue::Error(CalcError::NotAvailable),
                },
                CellValue::Error(e) => CellValue::Error(e),
                _ => CellValue::Error(CalcError::NotAvailable),
            }
        }
        "SHEETS" => {
            if args.is_empty() {
                CellValue::Number(wb.sheet_count() as f64)
            } else if args.len() == 1 {
                if resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
                    .is_ok()
                {
                    CellValue::Number(1.0)
                } else {
                    CellValue::Error(CalcError::Value)
                }
            } else {
                CellValue::Error(CalcError::Value)
            }
        }
        "CHOOSE" => {
            if args.len() < 2 {
                return CellValue::Error(CalcError::Value);
            }
            let iv = eval_s(0, plan);
            let idx = match coerce_num(&iv) {
                Ok(n) => n.trunc() as i32,
                Err(e) => return CellValue::Error(e),
            };
            if idx < 1 || (idx as usize) >= args.len() {
                return CellValue::Error(CalcError::Value);
            }
            eval_s(idx as usize, plan)
        }
        "ADDRESS" => {
            if args.len() < 2 || args.len() > 5 {
                return CellValue::Error(CalcError::Value);
            }
            let rv = eval_s(0, plan);
            let cv = eval_s(1, plan);
            let abs_n = if args.len() >= 3 && !matches!(args[2], Expr::Omitted) {
                let av = eval_s(2, plan);
                match coerce_num(&av) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                1
            };
            let a1 = if args.len() >= 4 && !matches!(args[3], Expr::Omitted) {
                let sv = eval_s(3, plan);
                match coerce_bool(&sv) {
                    Ok(b) => b,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                true
            };
            let sh_opt = if args.len() == 5 && !matches!(args[4], Expr::Omitted) {
                let shv = eval_s(4, plan);
                match coerce_text(&shv) {
                    Ok(s) => Some(s),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                None
            };
            let res = (|| {
                fn_lookup_db::fn_address(
                    coerce_num(&rv)?,
                    coerce_num(&cv)?,
                    abs_n,
                    a1,
                    sh_opt.as_deref(),
                )
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "CONCATENATE" => {
            let mut buf = String::new();
            for (i, arg_e) in args.iter().enumerate() {
                if matches!(arg_e, Expr::Omitted) {
                    continue;
                }
                let v = eval_s(i, plan);
                match coerce_text(&v) {
                    Ok(t) => buf.push_str(&t),
                    Err(e) => return CellValue::Error(e),
                }
            }
            if buf.chars().count() > 32_767 {
                CellValue::Error(CalcError::Value)
            } else {
                CellValue::Text(buf)
            }
        }
        "CONCAT" => {
            let mut buf = String::new();
            for arg in args {
                match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                    RtVal::Omitted => {}
                    RtVal::Scalar(v) => match coerce_text(&v) {
                        Ok(t) => buf.push_str(&t),
                        Err(e) => return CellValue::Error(e),
                    },
                    RtVal::Array(g) => {
                        for v in &g.data {
                            match coerce_text(v) {
                                Ok(t) => buf.push_str(&t),
                                Err(e) => return CellValue::Error(e),
                            }
                        }
                    }
                    RtVal::Lambda(_) => return CellValue::Error(CalcError::Calc),
                }
                if buf.chars().count() > array_val::MAX_CELL_TEXT_CHARS {
                    return CellValue::Error(CalcError::Value);
                }
            }
            CellValue::Text(buf)
        }
        "TEXTJOIN" => {
            if args.len() < 3 {
                return CellValue::Error(CalcError::Value);
            }
            let mut delims = Vec::new();
            match eval_rt(&args[0], current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Omitted => delims.push(String::new()),
                RtVal::Scalar(v) => match coerce_text(&v) {
                    Ok(d) => delims.push(d),
                    Err(e) => return CellValue::Error(e),
                },
                RtVal::Array(g) => {
                    for v in &g.data {
                        match coerce_text(v) {
                            Ok(d) => delims.push(d),
                            Err(e) => return CellValue::Error(e),
                        }
                    }
                    if delims.is_empty() {
                        delims.push(String::new());
                    }
                }
                RtVal::Lambda(_) => return CellValue::Error(CalcError::Calc),
            }
            let ignore_empty = if matches!(args[1], Expr::Omitted) {
                true
            } else {
                let iv = eval_s(1, plan);
                match coerce_bool(&iv) {
                    Ok(b) => b,
                    Err(e) => return CellValue::Error(e),
                }
            };
            let mut pieces = Vec::new();
            for arg in &args[2..] {
                match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                    RtVal::Omitted => {
                        if !ignore_empty {
                            pieces.push(String::new());
                        }
                    }
                    RtVal::Scalar(v) => match coerce_text(&v) {
                        Ok(t) => {
                            if !(ignore_empty && t.is_empty()) {
                                pieces.push(t);
                            }
                        }
                        Err(e) => return CellValue::Error(e),
                    },
                    RtVal::Array(g) => {
                        for v in &g.data {
                            match coerce_text(v) {
                                Ok(t) => {
                                    if !(ignore_empty && t.is_empty()) {
                                        pieces.push(t);
                                    }
                                }
                                Err(e) => return CellValue::Error(e),
                            }
                        }
                    }
                    RtVal::Lambda(_) => return CellValue::Error(CalcError::Calc),
                }
            }
            let mut out = String::new();
            for (idx, p) in pieces.iter().enumerate() {
                if idx > 0 {
                    out.push_str(&delims[(idx - 1) % delims.len()]);
                }
                out.push_str(p);
            }
            if out.chars().count() > 32_767 {
                CellValue::Error(CalcError::Calc)
            } else {
                CellValue::Text(out)
            }
        }
        "LEN" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v) {
                Ok(t) => CellValue::Number(t.chars().count() as f64),
                Err(e) => CellValue::Error(e),
            }
        }
        "UPPER" | "LOWER" | "TRIM" | "PROPER" | "CLEAN" | "ENCODEURL" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v) {
                Ok(t) => {
                    let char_up = |c: char| -> char {
                        let mut it = c.to_uppercase();
                        match (it.next(), it.next()) {
                            (Some(u), None) => u,
                            _ => c,
                        }
                    };
                    let char_lo = |c: char| -> char {
                        if c == '\u{0130}' {
                            return 'i';
                        }
                        let mut it = c.to_lowercase();
                        match (it.next(), it.next()) {
                            (Some(l), None) => l,
                            _ => c,
                        }
                    };
                    if name == "ENCODEURL" {
                        if t.chars().count() >= 32_767 {
                            return CellValue::Error(CalcError::Value);
                        }
                        let enc = fn_stat_text::fn_encode_url(&t);
                        if enc.chars().count() >= 32_767 {
                            return CellValue::Error(CalcError::Value);
                        }
                        return CellValue::Text(enc);
                    }
                    let s = match name {
                        "UPPER" => t.chars().map(char_up).collect(),
                        "LOWER" => {
                            let chs: Vec<char> = t.chars().collect();
                            let mut out = String::with_capacity(t.len());
                            for i in 0..chs.len() {
                                let c = chs[i];
                                if c == '\u{03A3}' {
                                    let prev_cased =
                                        chs[..i].iter().rev().any(|x| x.is_alphabetic());
                                    let next_cased = chs[i + 1..].iter().any(|x| x.is_alphabetic());
                                    if prev_cased && !next_cased {
                                        out.push('\u{03C2}');
                                        continue;
                                    }
                                }
                                out.push(char_lo(c));
                            }
                            out
                        }
                        "TRIM" => t.split_whitespace().collect::<Vec<_>>().join(" "),
                        "CLEAN" => t.chars().filter(|&c| (c as u32) >= 32).collect(),
                        _ => {
                            let mut out = String::with_capacity(t.len());
                            let mut cap_next = true;
                            for ch in t.chars() {
                                if ch.is_alphabetic() {
                                    if cap_next {
                                        out.push(char_up(ch));
                                        cap_next = false;
                                    } else {
                                        out.push(char_lo(ch));
                                    }
                                } else {
                                    out.push(ch);
                                    cap_next = true;
                                }
                            }
                            out
                        }
                    };
                    CellValue::Text(s)
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "LEFT" | "RIGHT" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let s = match coerce_text(&tv) {
                Ok(t) => t,
                Err(e) => return CellValue::Error(e),
            };
            let n = if args.len() == 2 && !matches!(args[1], Expr::Omitted) {
                let nv = eval_s(1, plan);
                match coerce_num(&nv) {
                    Ok(x) if x >= 0.0 => x.trunc() as usize,
                    Ok(_) => return CellValue::Error(CalcError::Value),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                1
            };
            let chars: Vec<char> = s.chars().collect();
            let take = n.min(chars.len());
            let sub: String = if name == "LEFT" {
                chars[..take].iter().collect()
            } else {
                chars[chars.len() - take..].iter().collect()
            };
            CellValue::Text(sub)
        }
        "MID" => {
            if args.len() != 3 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let sv = eval_s(1, plan);
            let lv = eval_s(2, plan);
            let res = (|| -> Result<String, CalcError> {
                let s = coerce_text(&tv)?;
                let st = coerce_num(&sv)?.trunc() as i64;
                let ln = coerce_num(&lv)?.trunc() as i64;
                if st < 1 || ln < 0 {
                    return Err(CalcError::Value);
                }
                let chars: Vec<char> = s.chars().collect();
                let start0 = ((st - 1) as usize).min(chars.len());
                let end0 = (start0 + (ln as usize)).min(chars.len());
                Ok(chars[start0..end0].iter().collect())
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "FIND" | "SEARCH" => {
            if args.len() < 2 || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let nv = eval_s(0, plan);
            let hv = eval_s(1, plan);
            let st = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let sv = eval_s(2, plan);
                match coerce_num(&sv) {
                    Ok(n) if n >= 1.0 => n.trunc() as usize,
                    Ok(_) => return CellValue::Error(CalcError::Value),
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                1
            };
            let res = (|| {
                fn_stat_text::fn_find_or_search(
                    &coerce_text(&nv)?,
                    &coerce_text(&hv)?,
                    st,
                    name == "SEARCH",
                )
            })();
            match res {
                Ok(pos) => CellValue::Number(pos),
                Err(e) => CellValue::Error(e),
            }
        }
        "SUBSTITUTE" => {
            if args.len() < 3 || args.len() > 4 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let ov = eval_s(1, plan);
            let nv = eval_s(2, plan);
            let res = (|| -> Result<String, CalcError> {
                let txt = coerce_text(&tv)?;
                let old_s = coerce_text(&ov)?;
                let new_s = coerce_text(&nv)?;
                if args.len() == 4 && matches!(args[3], Expr::Omitted) {
                    return Err(CalcError::Value);
                }
                let inst_opt = if args.len() == 4 {
                    let iv = eval_s(3, plan);
                    if matches!(iv, CellValue::Bool(_)) {
                        return Err(CalcError::Value);
                    }
                    let inst = coerce_num(&iv)?.trunc() as i64;
                    if inst < 1 {
                        return Err(CalcError::Value);
                    }
                    Some(inst)
                } else {
                    None
                };
                if old_s.is_empty() {
                    return Ok(txt);
                }
                if let Some(inst) = inst_opt {
                    let mut out = String::with_capacity(txt.len());
                    let mut cursor = txt.as_str();
                    let mut seen = 0i64;
                    while let Some(pos) = cursor.find(&old_s) {
                        seen += 1;
                        out.push_str(&cursor[..pos]);
                        if seen == inst {
                            out.push_str(&new_s);
                            out.push_str(&cursor[pos + old_s.len()..]);
                            return Ok(out);
                        } else {
                            out.push_str(&old_s);
                            cursor = &cursor[pos + old_s.len()..];
                        }
                    }
                    out.push_str(cursor);
                    Ok(out)
                } else {
                    Ok(txt.replace(&old_s, &new_s))
                }
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "REPLACE" => {
            if args.len() != 4 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let sv = eval_s(1, plan);
            let nv = eval_s(2, plan);
            let rv = eval_s(3, plan);
            let res = (|| -> Result<String, CalcError> {
                let txt = coerce_text(&tv)?;
                let st = coerce_num(&sv)?.trunc() as i64;
                let num_c = coerce_num(&nv)?.trunc() as i64;
                let rep = coerce_text(&rv)?;
                if st < 1 || num_c < 0 {
                    return Err(CalcError::Value);
                }
                let chars: Vec<char> = txt.chars().collect();
                let s0 = ((st - 1) as usize).min(chars.len());
                let e0 = (s0 + (num_c as usize)).min(chars.len());
                let mut out: String = chars[..s0].iter().collect();
                out.push_str(&rep);
                out.extend(chars[e0..].iter());
                Ok(out)
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "REPT" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let nv = eval_s(1, plan);
            let res = (|| -> Result<String, CalcError> {
                let s = coerce_text(&tv)?;
                let nf = coerce_num(&nv)?;
                if !nf.is_finite() || nf < 0.0 || nf > (array_val::MAX_CELL_TEXT_CHARS as f64) + 1.0
                {
                    if nf < 0.0 || !nf.is_finite() {
                        return Err(CalcError::Value);
                    }
                    if !s.is_empty() {
                        return Err(CalcError::Value);
                    }
                    return Ok(String::new());
                }
                let n = nf.trunc() as usize;
                let char_cnt = s.chars().count();
                match char_cnt.checked_mul(n) {
                    Some(tot) if tot <= array_val::MAX_CELL_TEXT_CHARS => {}
                    _ => return Err(CalcError::Value),
                }
                Ok(s.repeat(n))
            })();
            match res {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "EXACT" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let a = eval_s(0, plan);
            let b = eval_s(1, plan);
            match (coerce_text(&a), coerce_text(&b)) {
                (Ok(sa), Ok(sb)) => CellValue::Bool(sa == sb),
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        "CHAR" | "UNICHAR" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            if matches!(v, CellValue::Blank) {
                return CellValue::Error(CalcError::Value);
            }
            match coerce_num(&v) {
                Ok(n) => {
                    let c = n.trunc() as i64;
                    if name == "CHAR" {
                        if !(1..=255).contains(&c) {
                            return CellValue::Error(CalcError::Value);
                        }
                        let ch = cp1252_byte_to_char(c as u8);
                        CellValue::Text(ch.to_string())
                    } else {
                        if !(1..=0x10_FFFF).contains(&c) {
                            return CellValue::Error(CalcError::Value);
                        }
                        if (0xD800..=0xDFFF).contains(&c) {
                            return CellValue::Error(CalcError::NotAvailable);
                        }
                        match char::from_u32(c as u32) {
                            Some(ch) => CellValue::Text(ch.to_string()),
                            None => CellValue::Error(CalcError::Value),
                        }
                    }
                }
                Err(e) => CellValue::Error(e),
            }
        }
        "CODE" | "UNICODE" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            match coerce_text(&v) {
                Ok(s) => match s.chars().next() {
                    Some(ch) => {
                        let code = if name == "CODE" {
                            char_to_cp1252_byte(ch) as u32
                        } else {
                            ch as u32
                        };
                        CellValue::Number(code as f64)
                    }
                    None => CellValue::Error(CalcError::Value),
                },
                Err(e) => CellValue::Error(e),
            }
        }
        "TRUE" | "FALSE" => {
            if !args.is_empty() {
                return CellValue::Error(CalcError::Value);
            }
            CellValue::Bool(name == "TRUE")
        }
        "AREAS" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match try_resolve_multi_rects(&args[0], current_sheet, caller, wb, plan, env, depth + 1)
            {
                Some(Ok(rects)) => CellValue::Number(rects.len() as f64),
                Some(Err(e)) => CellValue::Error(e),
                None => CellValue::Error(CalcError::Value),
            }
        }
        "VALUETOTEXT" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let fmt_mode = match args.get(1) {
                None | Some(Expr::Omitted) => 0i32,
                Some(_) => {
                    let fv = eval_s(1, plan);
                    match coerce_num(&fv) {
                        Ok(n) => n.trunc() as i32,
                        Err(e) => return CellValue::Error(e),
                    }
                }
            };
            if !matches!(fmt_mode, 0 | 1) {
                return CellValue::Error(CalcError::Value);
            }
            let v = eval_s(0, plan);
            let out = match v {
                CellValue::Blank => String::new(),
                CellValue::Text(s) => {
                    if fmt_mode == 1 {
                        format!("\"{}\"", s.replace('"', "\"\""))
                    } else {
                        s
                    }
                }
                CellValue::Bool(b) => (if b { "TRUE" } else { "FALSE" }).to_owned(),
                CellValue::Error(e) => e.as_excel_str().to_owned(),
                CellValue::Number(n) => format_excel_num(n),
            };
            CellValue::Text(out)
        }
        "ARRAYTOTEXT" => {
            if args.is_empty() || args.len() > 2 {
                return CellValue::Error(CalcError::Value);
            }
            let fmt_mode = match args.get(1) {
                None | Some(Expr::Omitted) => 0i32,
                Some(_) => match coerce_num(&eval_s(1, plan)) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                },
            };
            if !matches!(fmt_mode, 0 | 1) {
                return CellValue::Error(CalcError::Value);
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
                Err(e) => return CellValue::Error(e),
            };
            let fmt_one = |v: &CellValue| -> String {
                match v {
                    CellValue::Blank => String::new(),
                    CellValue::Text(s) => {
                        if fmt_mode == 1 {
                            format!("\"{}\"", s.replace('"', "\"\""))
                        } else {
                            s.clone()
                        }
                    }
                    CellValue::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).to_owned(),
                    CellValue::Error(e) => e.as_excel_str().to_owned(),
                    CellValue::Number(n) => {
                        fn_stat_text::fn_text_format(&CellValue::Number(*n), "General", date_1904)
                            .unwrap_or_else(|_| format_excel_num(*n))
                    }
                }
            };
            if fmt_mode == 0 {
                let parts: Vec<String> = g.data.iter().map(fmt_one).collect();
                CellValue::Text(parts.join(", "))
            } else {
                let mut rows_s = Vec::with_capacity(g.rows as usize);
                for r in 0..g.rows {
                    let mut cols_s = Vec::with_capacity(g.cols as usize);
                    for c in 0..g.cols {
                        cols_s.push(fmt_one(g.get(r, c)));
                    }
                    rows_s.push(cols_s.join(","));
                }
                CellValue::Text(format!("{{{}}}", rows_s.join(";")))
            }
        }
        "VALUE" => {
            if args.len() != 1 {
                return CellValue::Error(CalcError::Value);
            }
            match eval_s(0, plan) {
                CellValue::Blank => CellValue::Number(0.0),
                CellValue::Number(n) => CellValue::Number(n),
                CellValue::Text(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        return CellValue::Error(CalcError::Value);
                    }
                    let stripped = trimmed
                        .trim_start_matches(['$', '€', '£', '¥'])
                        .trim_end_matches(['$', '€', '£', '¥'])
                        .trim();
                    let cand = if !stripped.is_empty() && stripped.len() != trimmed.len() {
                        stripped
                    } else {
                        trimmed
                    };
                    let valid_comma_groups = {
                        let no_ws = cand.trim();
                        if no_ws.contains(',') {
                            let int_part = no_ws
                                .split('.')
                                .next()
                                .unwrap_or(no_ws)
                                .trim_start_matches(['+', '-']);
                            let segs: Vec<&str> = int_part.split(',').collect();
                            !segs.is_empty()
                                && !segs[0].is_empty()
                                && segs[0].len() <= 3
                                && segs[0].bytes().all(|b| b.is_ascii_digit())
                                && segs[1..]
                                    .iter()
                                    .all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
                        } else {
                            true
                        }
                    };
                    let dmy_locale = wb
                        .sheet_id_by_name("Metadata")
                        .and_then(|sid| wb.sheet(sid))
                        .map(|sh| {
                            let k = sh.get_value(CellAddr { row: 1, col: 1 });
                            let v = sh.get_value(CellAddr { row: 1, col: 2 });
                            matches!(k, CellValue::Text(ref ks) if ks.eq_ignore_ascii_case("locale"))
                                && matches!(v, CellValue::Text(ref vs) if {
                                    let vl = vs.to_ascii_lowercase();
                                    vl.starts_with("en-gb") || vl.starts_with("en-au") || vl.starts_with("de") || vl.starts_with("fr") || vl.starts_with("es") || vl.starts_with("it") || vl.starts_with("pt")
                                })
                        })
                        .unwrap_or(false);
                    let num_try = if valid_comma_groups {
                        fn_stat_text::fn_numbervalue(cand, '.', ',')
                    } else {
                        Err(CalcError::Value)
                    };
                    match num_try
                        .or_else(|_| {
                            fn_datetime::parse_datevalue_with_order(trimmed, date_1904, dmy_locale)
                        })
                        .or_else(|_| fn_datetime::parse_timevalue(trimmed))
                    {
                        Ok(n) => CellValue::Number(n),
                        Err(e) => CellValue::Error(e),
                    }
                }
                CellValue::Error(e) => CellValue::Error(e),
                _ => CellValue::Error(CalcError::Value),
            }
        }
        "NUMBERVALUE" => {
            if args.is_empty() || args.len() > 3 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let dec = if args.len() >= 2 && !matches!(args[1], Expr::Omitted) {
                let dv = eval_s(1, plan);
                match coerce_text(&dv).ok().and_then(|s| s.chars().next()) {
                    Some(c) => c,
                    None => return CellValue::Error(CalcError::Value),
                }
            } else {
                '.'
            };
            let grp = if args.len() == 3 && !matches!(args[2], Expr::Omitted) {
                let gv = eval_s(2, plan);
                match coerce_text(&gv).ok().and_then(|s| s.chars().next()) {
                    Some(c) => c,
                    None => return CellValue::Error(CalcError::Value),
                }
            } else {
                ','
            };
            match coerce_text(&tv).and_then(|s| fn_stat_text::fn_numbervalue(&s, dec, grp)) {
                Ok(n) => CellValue::Number(n),
                Err(e) => CellValue::Error(e),
            }
        }
        "TEXT" => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            let vv = eval_s(0, plan);
            let fv = eval_s(1, plan);
            match coerce_text(&fv)
                .and_then(|fmt| fn_stat_text::fn_text_format_sys(&vv, &fmt, wb.date_system()))
            {
                Ok(s) => CellValue::Text(s),
                Err(e) => CellValue::Error(e),
            }
        }
        "TEXTBEFORE" | "TEXTAFTER" => {
            if args.len() < 2 || args.len() > 6 {
                return CellValue::Error(CalcError::Value);
            }
            let tv = eval_s(0, plan);
            let dv = eval_s(1, plan);
            let inst = if args.len() >= 3 && !matches!(args[2], Expr::Omitted) {
                let iv = eval_s(2, plan);
                if matches!(iv, CellValue::Bool(false)) {
                    1
                } else {
                    match coerce_num(&iv) {
                        Ok(n) => {
                            let fi = if n >= 0.0 {
                                n.trunc() as i32
                            } else {
                                n.floor() as i32
                            };
                            if fi == 0 {
                                return CellValue::Error(CalcError::Value);
                            }
                            fi
                        }
                        Err(e) => return CellValue::Error(e),
                    }
                }
            } else {
                1
            };
            let match_mode = if args.len() >= 4 && !matches!(args[3], Expr::Omitted) {
                match coerce_num(&eval_s(3, plan)) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0
            };
            let match_end = if args.len() >= 5 && !matches!(args[4], Expr::Omitted) {
                match coerce_num(&eval_s(4, plan)) {
                    Ok(n) => n.trunc() as i32,
                    Err(e) => return CellValue::Error(e),
                }
            } else {
                0
            };
            if !matches!(match_mode, 0 | 1) || !matches!(match_end, 0 | 1) {
                return CellValue::Error(CalcError::Value);
            }
            let res = (|| -> Result<CellValue, CalcError> {
                let txt = coerce_text(&tv)?;
                let delim = coerce_text(&dv)?;
                let has_explicit_inst = args.len() >= 3 && !matches!(args[2], Expr::Omitted);
                if has_explicit_inst
                    && !delim.is_empty()
                    && delim.chars().count() > txt.chars().count()
                {
                    return Err(CalcError::Value);
                }
                let t_chars: Vec<char> = txt.chars().collect();
                let d_chars: Vec<char> = delim.chars().collect();
                if d_chars.is_empty() {
                    return Ok(CellValue::Text(if (name == "TEXTBEFORE") ^ (inst < 0) {
                        String::new()
                    } else {
                        txt
                    }));
                }
                if d_chars.len() > t_chars.len() {
                    return Err(CalcError::NotAvailable);
                }
                let mut spans: Vec<(usize, usize)> = Vec::new();
                let mut ci = 0usize;
                while ci + d_chars.len() <= t_chars.len() {
                    let ok = if match_mode == 1 {
                        t_chars[ci..ci + d_chars.len()]
                            .iter()
                            .zip(d_chars.iter())
                            .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
                    } else {
                        t_chars[ci..ci + d_chars.len()] == d_chars[..]
                    };
                    if ok {
                        spans.push((ci, ci + d_chars.len()));
                        ci += d_chars.len();
                    } else {
                        ci += 1;
                    }
                }
                let chosen = if inst > 0 {
                    let k = (inst as usize) - 1;
                    if k < spans.len() {
                        Some(spans[k])
                    } else if match_end == 1 && k == spans.len() {
                        Some((t_chars.len(), t_chars.len()))
                    } else {
                        None
                    }
                } else {
                    let rev = (-inst) as usize;
                    if rev <= spans.len() {
                        Some(spans[spans.len() - rev])
                    } else if match_end == 1 && rev == spans.len() + 1 {
                        Some((0, 0))
                    } else {
                        None
                    }
                };
                match chosen {
                    Some((s_idx, e_idx)) => {
                        let out_s: String = if name == "TEXTBEFORE" {
                            t_chars[..s_idx].iter().collect()
                        } else {
                            t_chars[e_idx..].iter().collect()
                        };
                        Ok(CellValue::Text(out_s))
                    }
                    None => Err(CalcError::NotAvailable),
                }
            })();
            match res {
                Ok(v) => v,
                Err(CalcError::NotAvailable)
                    if args.len() == 6 && !matches!(args[5], Expr::Omitted) =>
                {
                    match eval_s(5, plan) {
                        CellValue::Blank => CellValue::Text(String::new()),
                        other => other,
                    }
                }
                Err(e) => CellValue::Error(e),
            }
        }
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
                        Ok(0.0)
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
