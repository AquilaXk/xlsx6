use crate::*;
use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, SheetId, SparseSheet};

pub(crate) fn coerce_num(val: &CellValue) -> Result<f64, CalcError> {
    match val {
        CellValue::Blank => Ok(0.0),
        CellValue::Number(n) => Ok(*n),
        CellValue::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        CellValue::Text(s) => {
            let t = s.trim();
            if let Ok(n) = t.parse::<f64>() {
                if n.is_finite() {
                    return Ok(n);
                }
                return Err(CalcError::Value);
            }
            let curr_stripped = t
                .strip_prefix('$')
                .or_else(|| t.strip_prefix('€'))
                .or_else(|| t.strip_suffix('$'))
                .or_else(|| t.strip_suffix('€'))
                .map(|x| x.trim());
            if let Some(cs) = curr_stripped {
                if !cs.is_empty() {
                    let no_commas = cs.replace(',', "");
                    if let Ok(n) = no_commas.parse::<f64>() {
                        if n.is_finite() {
                            return Ok(n);
                        }
                    }
                }
            }
            if t.starts_with("-$") || t.starts_with("-€") {
                let rest = t[1..]
                    .trim_start_matches('$')
                    .trim_start_matches('€')
                    .trim()
                    .replace(',', "");
                if let Ok(n) = rest.parse::<f64>() {
                    if n.is_finite() {
                        return Ok(-n);
                    }
                }
            }
            if let Some(pct_body) = t.strip_suffix('%') {
                if let Ok(n) = pct_body.trim().parse::<f64>() {
                    if n.is_finite() {
                        return Ok(normalize_excel_f64(n * 0.01));
                    }
                }
            }
            if s.as_str() == t {
                if let Ok(d) = fn_datetime::parse_datevalue(t, false) {
                    return Ok(d);
                }
                if let Ok(tm) = fn_datetime::parse_timevalue(t) {
                    return Ok(tm);
                }
            }
            Err(CalcError::Value)
        }
        CellValue::Error(e) => Err(*e),
    }
}

pub(crate) fn coerce_text(val: &CellValue) -> Result<String, CalcError> {
    match val {
        CellValue::Blank => Ok(String::new()),
        CellValue::Number(n) => Ok(format_excel_num(*n)),
        CellValue::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_owned()),
        CellValue::Text(s) => Ok(s.clone()),
        CellValue::Error(e) => Err(*e),
    }
}

pub(crate) fn coerce_bool(val: &CellValue) -> Result<bool, CalcError> {
    match val {
        CellValue::Bool(b) => Ok(*b),
        CellValue::Number(n) => Ok(*n != 0.0),
        CellValue::Blank => Ok(false),
        CellValue::Text(s) => {
            if s.eq_ignore_ascii_case("true") {
                Ok(true)
            } else if s.eq_ignore_ascii_case("false") {
                Ok(false)
            } else {
                Err(CalcError::Value)
            }
        }
        CellValue::Error(e) => Err(*e),
    }
}

pub(crate) fn format_excel_num(n: f64) -> String {
    fn_fin_eng::format_excel_scalar_num(n)
}

pub(crate) fn compare_values(a: &CellValue, b: &CellValue) -> std::cmp::Ordering {
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => {
            let scale = x.abs().max(y.abs());
            if scale > 0.0 && (x - y).abs() <= 1e-15 * scale {
                std::cmp::Ordering::Equal
            } else {
                x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
            }
        }
        (CellValue::Blank, CellValue::Number(y)) => {
            0.0f64.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
        }
        (CellValue::Number(x), CellValue::Blank) => {
            x.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
        }
        (CellValue::Text(x), CellValue::Text(y)) => {
            x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
        }
        (CellValue::Blank, CellValue::Text(y)) => "".cmp(&y.to_ascii_lowercase()),
        (CellValue::Text(x), CellValue::Blank) => x.to_ascii_lowercase().as_str().cmp(""),
        (CellValue::Bool(x), CellValue::Bool(y)) => x.cmp(y),
        (CellValue::Blank, CellValue::Bool(y)) => false.cmp(y),
        (CellValue::Bool(x), CellValue::Blank) => x.cmp(&false),
        (CellValue::Blank, CellValue::Blank) => std::cmp::Ordering::Equal,
        (CellValue::Error(e1), CellValue::Error(e2)) => err_sort_rank(*e1).cmp(&err_sort_rank(*e2)),
        _ => rank_type(a).cmp(&rank_type(b)),
    }
}

pub(crate) fn err_sort_rank(e: CalcError) -> u8 {
    match e {
        CalcError::Null => 1,
        CalcError::DivZero => 2,
        CalcError::Value => 3,
        CalcError::Ref => 4,
        CalcError::Name => 5,
        CalcError::Num => 6,
        CalcError::NotAvailable => 7,
        CalcError::Spill => 9,
        CalcError::Blocked => 10,
        CalcError::Connect => 11,
        CalcError::Calc => 14,
        CalcError::Cycle => 15,
        _ => 16,
    }
}

pub(crate) fn rank_type(v: &CellValue) -> u8 {
    match v {
        CellValue::Blank | CellValue::Number(_) => 0,
        CellValue::Text(_) => 1,
        CellValue::Bool(_) => 2,
        CellValue::Error(_) => 3,
    }
}

pub(crate) fn is_cse_eligible_call(name: &str, args: &[Expr], env: &LexicalEnv) -> bool {
    if !env.is_empty() {
        return false;
    }
    if matches!(name, "SUMIF" | "COUNTIF" | "AVERAGEIF")
        && args.get(1).is_some_and(|c| {
            matches!(
                c,
                Expr::Range(_, _, _)
                    | Expr::FullColRange(_, _, _)
                    | Expr::FullRowRange(_, _, _)
                    | Expr::NamedRef(_)
                    | Expr::SpillRef(_, _)
            )
        })
    {
        return false;
    }
    if matches!(
        name,
        "SUM"
            | "AVERAGE"
            | "COUNT"
            | "COUNTA"
            | "MIN"
            | "MAX"
            | "SUMIF"
            | "SUMIFS"
            | "COUNTIF"
            | "COUNTIFS"
            | "AVERAGEIF"
            | "AVERAGEIFS"
            | "MAXIFS"
            | "MINIFS"
            | "SUMPRODUCT"
            | "MEDIAN"
            | "VAR.P"
            | "VAR.S"
            | "STDEV.P"
            | "STDEV.S"
    ) {
        return args.iter().any(|a| {
            matches!(
                a,
                Expr::Range(_, _, _) | Expr::FullColRange(_, _, _) | Expr::NamedRef(_)
            )
        });
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_call_optimized(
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
    let cse_fp = if is_cse_eligible_call(name, args, env) {
        let expr_wrap = Expr::Call(name.to_owned(), args.to_vec());
        fingerprint_pure_expr(&expr_wrap, current_sheet, &|n| wb.sheet_id_by_name(n))
    } else {
        None
    };

    if let Some(fp) = cse_fp {
        if let Some(cached) = plan.get_cse(fp) {
            return RtVal::Scalar(cached);
        }
    }

    let result = eval_rt_fns::eval_function_rt(
        name,
        args,
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth,
        in_array_ctx,
    );

    if let (Some(fp), RtVal::Scalar(sc)) = (cse_fp, &result) {
        plan.put_cse(fp, sc.clone());
    }
    result
}

pub(crate) fn try_resolve_multi_rects<'a>(
    mut arg: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &'a dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> Option<Result<Vec<(&'a SparseSheet, CellRect)>, CalcError>> {
    while let Expr::Paren(p) = arg {
        arg = p;
    }
    if let Some(span_res) = try_resolve_3d_span(arg, current_sheet, wb) {
        return Some(span_res);
    }
    if depth > 48 {
        return Some(Err(CalcError::Calc));
    }
    if let Expr::RefUnion(items) = arg {
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            match try_resolve_multi_rects(it, current_sheet, caller, wb, plan, env, depth + 1) {
                Some(Ok(sub)) => out.extend(sub),
                Some(Err(e)) => return Some(Err(e)),
                None => return Some(Err(CalcError::Value)),
            }
        }
        if out.windows(2).any(|w| !std::ptr::eq(w[0].0, w[1].0)) {
            return Some(Err(CalcError::Value));
        }
        return Some(Ok(out));
    }
    if let Expr::RefIntersect(lhs, rhs) = arg {
        let left =
            match try_resolve_multi_rects(lhs, current_sheet, caller, wb, plan, env, depth + 1) {
                Some(Ok(v)) => v,
                Some(Err(e)) => return Some(Err(e)),
                None => return Some(Err(CalcError::Value)),
            };
        let right =
            match try_resolve_multi_rects(rhs, current_sheet, caller, wb, plan, env, depth + 1) {
                Some(Ok(v)) => v,
                Some(Err(e)) => return Some(Err(e)),
                None => return Some(Err(CalcError::Value)),
            };
        let mut out = Vec::new();
        for (sh1, r1) in &left {
            for (sh2, r2) in &right {
                if !std::ptr::eq(*sh1, *sh2) {
                    return Some(Err(CalcError::Value));
                }
                let min_r = r1.min_row.max(r2.min_row);
                let max_r = r1.max_row.min(r2.max_row);
                let min_c = r1.min_col.max(r2.min_col);
                let max_c = r1.max_col.min(r2.max_col);
                if min_r <= max_r && min_c <= max_c {
                    if let Ok(ir) = CellRect::new(min_r, min_c, max_r, max_c) {
                        out.push((*sh1, ir));
                    }
                }
            }
        }
        if out.is_empty() {
            return Some(Err(CalcError::Null));
        }
        return Some(Ok(out));
    }
    if let Expr::NamedRef(name) = arg {
        if let Some(bound) = env.get(&name.to_ascii_uppercase()) {
            return match bound {
                EnvVal::Ref(sid, rect) => match wb.sheet(*sid) {
                    Some(sh) => Some(Ok(vec![(sh, *rect)])),
                    None => Some(Err(CalcError::Ref)),
                },
                EnvVal::Value(_) => None,
            };
        }
        {
            if let Some((sid, rect)) = wb.resolve_defined_name_in_sheet(current_sheet, name) {
                if let Some(sh) = wb.sheet(sid) {
                    return Some(Ok(vec![(sh, rect)]));
                }
                return Some(Err(CalcError::Ref));
            }
            if let Some(raw_def) = wb.resolve_defined_formula_in_sheet(current_sheet, name) {
                if let Ok(parsed) = parse_formula(raw_def) {
                    if let Some(res) = try_resolve_multi_rects(
                        &parsed,
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        env,
                        depth + 1,
                    ) {
                        return Some(res);
                    }
                }
            }
        }
    }
    if matches!(
        arg,
        Expr::Range(_, _, _)
            | Expr::FullColRange(_, _, _)
            | Expr::FullRowRange(_, _, _)
            | Expr::Cell(_, _)
            | Expr::SpillRef(_, _)
            | Expr::TableRef { .. }
            | Expr::DynamicRange(_, _)
    ) || matches!(arg, Expr::NamedRef(n) if !env.contains_key(&n.to_ascii_uppercase()))
        || matches!(arg, Expr::Call(fn_n, _) if matches!(fn_n.as_str(), "ANCHORARRAY" | "OFFSET" | "INDIRECT" | "INDEX" | "CHOOSE"))
    {
        match resolve_rect_arg(arg, current_sheet, caller, wb, plan, env, depth + 1) {
            Ok((_, sh, rect)) => return Some(Ok(vec![(sh, rect)])),
            Err(e) if matches!(arg, Expr::TableRef { .. } | Expr::ImplicitIntersect(_)) => {
                return Some(Err(e))
            }
            Err(_) => {}
        }
    }
    None
}

pub(crate) fn collect_numbers_from_args(
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> Result<Vec<f64>, CalcError> {
    let mut nums = Vec::new();
    for arg in args {
        if let Some(m_res) =
            try_resolve_multi_rects(arg, current_sheet, caller, wb, plan, env, depth + 1)
        {
            for (sheet, rect) in m_res? {
                for (_, cell) in sheet.iter_populated_in_rect(
                    rect.min_row,
                    rect.min_col,
                    rect.max_row,
                    rect.max_col,
                ) {
                    match &cell.value {
                        CellValue::Number(n) => nums.push(*n),
                        CellValue::Error(e) => return Err(*e),
                        _ => {}
                    }
                }
            }
        } else {
            match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
                RtVal::Omitted => nums.push(0.0),
                RtVal::Scalar(v) => nums.push(coerce_num(&v)?),
                RtVal::Array(g) => {
                    for v in &g.data {
                        match v {
                            CellValue::Number(n) => nums.push(*n),
                            CellValue::Error(e) => return Err(*e),
                            _ => {}
                        }
                    }
                }
                RtVal::Lambda(_) => return Err(CalcError::Calc),
            }
        }
    }
    Ok(nums)
}

pub(crate) fn aggregate_args(
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> Result<NumericAgg, CalcError> {
    let mut agg = NumericAgg::default();
    for arg in args {
        if let Some(m_res) =
            try_resolve_multi_rects(arg, current_sheet, caller, wb, plan, env, depth + 1)
        {
            let rects = m_res?;
            for (sheet, rect) in rects {
                plan.aggregate_rect(sheet, rect, &mut agg)?;
            }
            continue;
        }
        match eval_rt(arg, current_sheet, caller, wb, plan, env, depth + 1) {
            RtVal::Omitted => {
                agg.count += 1;
                if 0.0 < agg.min {
                    agg.min = 0.0;
                }
                if 0.0 > agg.max {
                    agg.max = 0.0;
                }
            }
            RtVal::Scalar(v) => {
                let n = coerce_num(&v)?;
                agg.count += 1;
                agg.sum += n;
                if n < agg.min {
                    agg.min = n;
                }
                if n > agg.max {
                    agg.max = n;
                }
            }
            RtVal::Array(g) => {
                for v in &g.data {
                    match v {
                        CellValue::Number(n) => {
                            agg.count += 1;
                            agg.sum += *n;
                            if *n < agg.min {
                                agg.min = *n;
                            }
                            if *n > agg.max {
                                agg.max = *n;
                            }
                        }
                        CellValue::Error(e) => return Err(*e),
                        _ => {}
                    }
                }
            }
            RtVal::Lambda(_) => return Err(CalcError::Calc),
        }
    }
    Ok(agg)
}

pub(crate) fn eval_arg_scalar(
    arg: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> CellValue {
    let mut inner = arg;
    while let Expr::Paren(p) = inner {
        inner = p;
    }
    if matches!(
        inner,
        Expr::Range(_, _, _)
            | Expr::FullColRange(_, _, _)
            | Expr::FullRowRange(_, _, _)
            | Expr::SpillRef(_, _)
    ) || matches!(inner, Expr::Call(fn_n, _) if fn_n == "ANCHORARRAY")
    {
        return eval_implicit_intersection(inner, current_sheet, caller, wb, plan, env, depth);
    }
    rt_to_scalar(eval_rt(
        arg,
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    ))
}

pub(crate) fn extract_ident_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::NamedRef(n) => Some(n.to_ascii_uppercase()),
        Expr::Cell(SheetQual::Local, a) if !a.lock_col && !a.lock_row => {
            Some(a.to_a1().to_ascii_uppercase())
        }
        _ => None,
    }
}

pub(crate) fn cell_val_to_expr_keep_blank(v: &CellValue) -> Expr {
    match v {
        CellValue::Blank => Expr::Omitted,
        other => cell_val_to_expr(other),
    }
}

pub(crate) fn cell_val_to_expr(v: &CellValue) -> Expr {
    match v {
        CellValue::Blank => Expr::Number(0.0),
        CellValue::Number(n) => Expr::Number(*n),
        CellValue::Text(s) => Expr::Text(s.clone()),
        CellValue::Bool(b) => Expr::Bool(*b),
        CellValue::Error(e) => Expr::ErrorLit(*e),
    }
}

pub(crate) fn is_elementwise_liftable(name: &str) -> bool {
    matches!(
        name,
        "SIN"
            | "COS"
            | "TAN"
            | "COT"
            | "SEC"
            | "CSC"
            | "ASIN"
            | "ACOS"
            | "ATAN"
            | "ATAN2"
            | "ACOT"
            | "SINH"
            | "COSH"
            | "TANH"
            | "COTH"
            | "SECH"
            | "CSCH"
            | "ASINH"
            | "ACOSH"
            | "ATANH"
            | "ACOTH"
            | "EXP"
            | "LN"
            | "LOG"
            | "LOG10"
            | "SQRT"
            | "SQRTPI"
            | "ABS"
            | "SIGN"
            | "INT"
            | "TRUNC"
            | "ROUND"
            | "ROUNDUP"
            | "ROUNDDOWN"
            | "MROUND"
            | "FLOOR"
            | "FLOOR.MATH"
            | "FLOOR.PRECISE"
            | "CEILING"
            | "CEILING.MATH"
            | "CEILING.PRECISE"
            | "ISO.CEILING"
            | "MOD"
            | "ISERROR"
            | "ISERR"
            | "ISNA"
            | "ISNUMBER"
            | "ISTEXT"
            | "ISLOGICAL"
            | "ISBLANK"
            | "ISEVEN"
            | "ISODD"
            | "QUOTIENT"
            | "POWER"
            | "EVEN"
            | "ODD"
            | "FACT"
            | "RADIANS"
            | "DEGREES"
            | "ARABIC"
            | "ROMAN"
            | "NOT"
            | "LEN"
            | "LEFT"
            | "RIGHT"
            | "MID"
            | "LOWER"
            | "UPPER"
            | "PROPER"
            | "TRIM"
            | "VALUE"
            | "TEXT"
            | "CHAR"
            | "CODE"
            | "UNICODE"
            | "UNICHAR"
            | "CLEAN"
            | "T"
            | "EXACT"
            | "VALUETOTEXT"
            | "ENCODEURL"
            | "NUMBERVALUE"
            | "REPT"
            | "FIND"
            | "SEARCH"
            | "SUBSTITUTE"
            | "REPLACE"
            | "DOLLAR"
            | "FIXED"
            | "ASC"
            | "DBCS"
            | "JIS"
            | "LENB"
            | "LEFTB"
            | "RIGHTB"
            | "MIDB"
            | "FINDB"
            | "SEARCHB"
            | "REPLACEB"
            | "BAHTTEXT"
            | "DATE"
            | "DATEVALUE"
            | "TIME"
            | "TIMEVALUE"
            | "YEAR"
            | "MONTH"
            | "DAY"
            | "HOUR"
            | "MINUTE"
            | "SECOND"
            | "DAYS"
            | "DAYS360"
            | "EDATE"
            | "EOMONTH"
            | "WEEKDAY"
            | "WEEKNUM"
            | "ISOWEEKNUM"
    )
}

pub(crate) const CP1252_80_9F: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

pub(crate) fn cp1252_byte_to_char(b: u8) -> char {
    if (0x80..=0x9F).contains(&b) {
        CP1252_80_9F[(b - 0x80) as usize]
    } else {
        b as char
    }
}

pub(crate) fn char_to_cp1252_byte(ch: char) -> u8 {
    let u = ch as u32;
    if u < 0x80 || (0xA0..=0xFF).contains(&u) {
        return u as u8;
    }
    for (idx, &mapped) in CP1252_80_9F.iter().enumerate() {
        if mapped == ch {
            return (0x80 + idx) as u8;
        }
    }
    b'?'
}
