use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_logic_info_text(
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
        _ => super::stat_cjk::eval_stat_cjk(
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
