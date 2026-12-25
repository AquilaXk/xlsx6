use crate::*;
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, SheetId, SparseSheet, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

pub(crate) fn rt_to_scalar(v: RtVal) -> CellValue {
    match v {
        RtVal::Omitted => CellValue::Blank,
        RtVal::Scalar(s) => s,
        RtVal::Array(g) => g.top_left(),
        RtVal::Lambda(_) => CellValue::Error(CalcError::Calc),
    }
}

pub(crate) fn rt_to_grid(v: RtVal) -> Result<ArrayGrid, CalcError> {
    match v {
        RtVal::Omitted => ArrayGrid::new(1, 1, vec![CellValue::Blank]),
        RtVal::Scalar(CellValue::Error(e)) => Err(e),
        RtVal::Scalar(s) => ArrayGrid::new(1, 1, vec![s]),
        RtVal::Array(g) => Ok(g),
        RtVal::Lambda(_) => Err(CalcError::Calc),
    }
}

pub(crate) fn map_unary_rt<F: Fn(CellValue) -> CellValue>(v: RtVal, f: F) -> RtVal {
    match v {
        RtVal::Omitted => RtVal::Scalar(f(CellValue::Blank)),
        RtVal::Scalar(s) => RtVal::Scalar(f(s)),
        RtVal::Array(g) => {
            let mapped = g.data.into_iter().map(f).collect();
            RtVal::Array(ArrayGrid {
                rows: g.rows,
                cols: g.cols,
                data: mapped,
            })
        }
        RtVal::Lambda(_) => RtVal::Scalar(CellValue::Error(CalcError::Calc)),
    }
}

#[allow(dead_code)]
pub(crate) fn broadcast_binary_rt(op: &BinOp, lv: RtVal, rv: RtVal) -> RtVal {
    broadcast_binary_rt_snap(op, lv, rv, false)
}

pub(crate) fn broadcast_binary_rt_snap(op: &BinOp, lv: RtVal, rv: RtVal, snap_zero: bool) -> RtVal {
    match (lv, rv) {
        (RtVal::Scalar(a), RtVal::Scalar(b)) => {
            RtVal::Scalar(eval_scalar_binop_snap(op, &a, &b, snap_zero))
        }
        (RtVal::Omitted, r) => {
            broadcast_binary_rt_snap(op, RtVal::Scalar(CellValue::Blank), r, snap_zero)
        }
        (l, RtVal::Omitted) => {
            broadcast_binary_rt_snap(op, l, RtVal::Scalar(CellValue::Blank), snap_zero)
        }
        (RtVal::Lambda(_), _) | (_, RtVal::Lambda(_)) => {
            RtVal::Scalar(CellValue::Error(CalcError::Calc))
        }
        (l_any, r_any) => {
            let to_bcast_grid = |v: RtVal| -> Result<ArrayGrid, CalcError> {
                match v {
                    RtVal::Scalar(s) => ArrayGrid::new(1, 1, vec![s]),
                    other => rt_to_grid(other),
                }
            };
            let lg = match to_bcast_grid(l_any) {
                Ok(g) => g,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let rg = match to_bcast_grid(r_any) {
                Ok(g) => g,
                Err(e) => return RtVal::Scalar(CellValue::Error(e)),
            };
            let out_r = lg.rows.max(rg.rows);
            let out_c = lg.cols.max(rg.cols);
            let mut data = Vec::with_capacity((out_r as usize) * (out_c as usize));
            for r in 0..out_r {
                for c in 0..out_c {
                    let a = sample_broadcast_full(&lg, r, c, out_r, out_c);
                    let b = sample_broadcast_full(&rg, r, c, out_r, out_c);
                    data.push(eval_scalar_binop_snap(op, &a, &b, snap_zero));
                }
            }
            RtVal::Array(ArrayGrid {
                rows: out_r,
                cols: out_c,
                data,
            })
        }
    }
}

pub(crate) fn sample_broadcast(g: &ArrayGrid, r: u32, c: u16) -> CellValue {
    sample_broadcast_full(g, r, c, 0, 0)
}

pub(crate) fn sample_broadcast_full(
    g: &ArrayGrid,
    r: u32,
    c: u16,
    out_r: u32,
    out_c: u16,
) -> CellValue {
    let gr = if g.rows == 1 {
        0
    } else if r >= g.rows && out_r == EXCEL_MAX_ROWS && g.rows > 1 {
        g.rows - 1
    } else {
        r
    };
    let gc = if g.cols == 1 {
        0
    } else if c >= g.cols && out_c == EXCEL_MAX_COLS && g.cols > 1 {
        g.cols - 1
    } else {
        c
    };
    if gr >= g.rows || gc >= g.cols {
        CellValue::Error(CalcError::NotAvailable)
    } else {
        g.get(gr, gc).clone()
    }
}

#[allow(dead_code)]
pub(crate) fn eval_scalar_binop(op: &BinOp, lv: &CellValue, rv: &CellValue) -> CellValue {
    eval_scalar_binop_snap(op, lv, rv, false)
}

pub(crate) fn eval_scalar_binop_snap(
    op: &BinOp,
    lv: &CellValue,
    rv: &CellValue,
    snap_zero: bool,
) -> CellValue {
    if let CellValue::Error(e) = lv {
        return CellValue::Error(*e);
    }
    match op {
        BinOp::Concat => {
            if let CellValue::Error(e) = rv {
                return CellValue::Error(*e);
            }
            match (coerce_text(lv), coerce_text(rv)) {
                (Ok(a), Ok(b)) => {
                    if a.chars().count().saturating_add(b.chars().count())
                        > array_val::MAX_CELL_TEXT_CHARS
                    {
                        CellValue::Error(CalcError::Value)
                    } else {
                        CellValue::Text(format!("{}{}", a, b))
                    }
                }
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if let CellValue::Error(e) = rv {
                return CellValue::Error(*e);
            }
            let ord = compare_values(lv, rv);
            let res = match op {
                BinOp::Eq => ord == std::cmp::Ordering::Equal,
                BinOp::Ne => ord != std::cmp::Ordering::Equal,
                BinOp::Lt => ord == std::cmp::Ordering::Less,
                BinOp::Le => ord != std::cmp::Ordering::Greater,
                BinOp::Gt => ord == std::cmp::Ordering::Greater,
                BinOp::Ge => ord != std::cmp::Ordering::Less,
                _ => false,
            };
            CellValue::Bool(res)
        }
        _ => {
            let a = match coerce_num(lv) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let b = match coerce_num(rv) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let out = match op {
                BinOp::Add => {
                    if snap_zero {
                        snap_top_level_add_sub(op, a, b, a + b)
                    } else {
                        a + b
                    }
                }
                BinOp::Sub => {
                    if snap_zero {
                        snap_top_level_add_sub(op, a, b, a - b)
                    } else {
                        a - b
                    }
                }
                BinOp::Mul => a * b,
                BinOp::Div => {
                    if b == 0.0 {
                        return CellValue::Error(CalcError::DivZero);
                    }
                    a / b
                }
                BinOp::Pow => {
                    if a == 0.0 {
                        if b == 0.0 {
                            return CellValue::Error(CalcError::Num);
                        } else if b < 0.0 {
                            return CellValue::Error(CalcError::DivZero);
                        } else {
                            return CellValue::Number(0.0);
                        }
                    }
                    let p = if a < 0.0 && b.fract() != 0.0 {
                        let inv = 1.0 / b;
                        let inv_r = inv.round();
                        if (inv - inv_r).abs() <= 1e-12 * inv_r.abs().max(1.0)
                            && (inv_r as i64) % 2 != 0
                        {
                            -((-a).powf(b))
                        } else {
                            f64::NAN
                        }
                    } else {
                        a.powf(b)
                    };
                    if p.is_infinite() && b < 0.0 {
                        return CellValue::Error(CalcError::DivZero);
                    }
                    p
                }
                _ => unreachable!(),
            };
            if out.is_nan() || out.is_infinite() {
                CellValue::Error(CalcError::Num)
            } else {
                CellValue::Number(normalize_excel_f64(out))
            }
        }
    }
}

pub(crate) fn resolve_sheet_span(
    q: &SheetQual,
    current_sheet: SheetId,
    wb: &dyn WorkbookView,
) -> Option<Vec<SheetId>> {
    match q {
        SheetQual::Local => Some(vec![current_sheet]),
        SheetQual::Named(n) => {
            if let Some(id) = wb.sheet_id_by_name(n) {
                return Some(vec![id]);
            }
            if let Some(colon) = n.find(':') {
                let s1 = n[..colon].trim_matches('\'');
                let s2 = n[colon + 1..].trim_matches('\'');
                let id1 = wb.sheet_id_by_name(s1)?;
                let id2 = wb.sheet_id_by_name(s2)?;
                let lo = id1.0.min(id2.0);
                let hi = id1.0.max(id2.0);
                return Some((lo..=hi).map(SheetId).collect());
            }
            None
        }
    }
}

pub(crate) fn try_resolve_3d_span<'a>(
    arg: &Expr,
    current_sheet: SheetId,
    wb: &'a dyn WorkbookView,
) -> Option<Result<Vec<(&'a SparseSheet, CellRect)>, CalcError>> {
    match arg {
        Expr::Cell(q @ SheetQual::Named(n), a)
            if n.contains(':') && wb.sheet_id_by_name(n).is_none() =>
        {
            let ids = match resolve_sheet_span(q, current_sheet, wb) {
                Some(v) => v,
                None => return Some(Err(CalcError::Ref)),
            };
            let rect = CellRect {
                min_row: a.addr.row,
                min_col: a.addr.col,
                max_row: a.addr.row,
                max_col: a.addr.col,
            };
            let mut out = Vec::with_capacity(ids.len());
            for sid in ids {
                match wb.sheet(sid) {
                    Some(sh) => out.push((sh, rect)),
                    None => return Some(Err(CalcError::Ref)),
                }
            }
            Some(Ok(out))
        }
        Expr::Range(q @ SheetQual::Named(n), a, b)
            if n.contains(':') && wb.sheet_id_by_name(n).is_none() =>
        {
            let ids = match resolve_sheet_span(q, current_sheet, wb) {
                Some(v) => v,
                None => return Some(Err(CalcError::Ref)),
            };
            let rect = match CellRect::new(a.addr.row, a.addr.col, b.addr.row, b.addr.col) {
                Ok(r) => r,
                Err(_) => return Some(Err(CalcError::Ref)),
            };
            let mut out = Vec::with_capacity(ids.len());
            for sid in ids {
                match wb.sheet(sid) {
                    Some(sh) => out.push((sh, rect)),
                    None => return Some(Err(CalcError::Ref)),
                }
            }
            Some(Ok(out))
        }
        _ => None,
    }
}

pub(crate) fn resolve_sheet_id(
    q: &SheetQual,
    current_sheet: SheetId,
    wb: &dyn WorkbookView,
) -> Option<SheetId> {
    match q {
        SheetQual::Local => Some(current_sheet),
        SheetQual::Named(n) => wb.sheet_id_by_name(n),
    }
}

pub(crate) fn resolve_sheet_qual<'a>(
    q: &SheetQual,
    current_sheet: SheetId,
    wb: &'a dyn WorkbookView,
) -> Option<&'a SparseSheet> {
    let sid = resolve_sheet_id(q, current_sheet, wb)?;
    wb.sheet(sid)
}

pub(crate) fn resolve_rect_arg<'a>(
    mut expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &'a dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> Result<(SheetId, &'a SparseSheet, CellRect), CalcError> {
    while let Expr::Paren(p) = expr {
        expr = p;
    }
    match expr {
        Expr::ImplicitIntersect(inner) => {
            let (sid, sheet, rect) =
                resolve_rect_arg(inner, current_sheet, caller, wb, plan, env, depth + 1)?;
            if rect.min_row == rect.max_row && rect.min_col == rect.max_col {
                Ok((sid, sheet, rect))
            } else if rect.min_col == rect.max_col
                && caller.row >= rect.min_row
                && caller.row <= rect.max_row
            {
                let r = CellRect::new(caller.row, rect.min_col, caller.row, rect.min_col)
                    .map_err(|_| CalcError::Value)?;
                Ok((sid, sheet, r))
            } else if rect.min_row == rect.max_row
                && caller.col >= rect.min_col
                && caller.col <= rect.max_col
            {
                let r = CellRect::new(rect.min_row, caller.col, rect.min_row, caller.col)
                    .map_err(|_| CalcError::Value)?;
                Ok((sid, sheet, r))
            } else {
                Err(CalcError::Value)
            }
        }
        Expr::Range(q, a, b) => {
            let sid = resolve_sheet_id(q, current_sheet, wb).ok_or(CalcError::Ref)?;
            let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
            let rect = CellRect::new(a.addr.row, a.addr.col, b.addr.row, b.addr.col)
                .map_err(|_| CalcError::Ref)?;
            Ok((sid, sheet, rect))
        }
        Expr::FullColRange(q, c1, c2) => {
            let sid = resolve_sheet_id(q, current_sheet, wb).ok_or(CalcError::Ref)?;
            let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
            let rect = CellRect::new(1, *c1, EXCEL_MAX_ROWS, *c2).map_err(|_| CalcError::Ref)?;
            Ok((sid, sheet, rect))
        }
        Expr::FullRowRange(q, r1, r2) => {
            let sid = resolve_sheet_id(q, current_sheet, wb).ok_or(CalcError::Ref)?;
            let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
            let rect = CellRect::new(*r1, 1, *r2, EXCEL_MAX_COLS).map_err(|_| CalcError::Ref)?;
            Ok((sid, sheet, rect))
        }
        Expr::Cell(q, a) => {
            let sid = resolve_sheet_id(q, current_sheet, wb).ok_or(CalcError::Ref)?;
            let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
            let rect = CellRect::new(a.addr.row, a.addr.col, a.addr.row, a.addr.col)
                .map_err(|_| CalcError::Ref)?;
            Ok((sid, sheet, rect))
        }
        Expr::SpillRef(q, a) => {
            let sid = resolve_sheet_id(q, current_sheet, wb).ok_or(CalcError::Ref)?;
            let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
            let rect = wb.spill_rect_of(sid, a.addr).ok_or(CalcError::Ref)?;
            Ok((sid, sheet, rect))
        }
        Expr::NamedRef(name) => {
            if let Some(bound) = env.get(&name.to_ascii_uppercase()) {
                return match bound {
                    EnvVal::Ref(sid, rect) => {
                        let sheet = wb.sheet(*sid).ok_or(CalcError::Ref)?;
                        Ok((*sid, sheet, *rect))
                    }
                    EnvVal::Value(_) => Err(CalcError::Value),
                };
            }
            let (scope_sid, lookup_name) = if let Some(bang) = name.find('!') {
                let sh_part = &name[..bang];
                let s = wb.sheet_id_by_name(sh_part).ok_or(CalcError::Ref)?;
                (s, &name[bang + 1..])
            } else {
                (current_sheet, name.as_str())
            };
            if let Some((sid, rect)) = wb.resolve_defined_name_in_sheet(scope_sid, lookup_name) {
                let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
                return Ok((sid, sheet, rect));
            }
            if depth < 48 {
                if let Some(raw_def) = wb.resolve_defined_formula_in_sheet(scope_sid, lookup_name) {
                    if let Ok(parsed) = parse_formula(raw_def) {
                        return resolve_rect_arg(
                            &parsed,
                            scope_sid,
                            caller,
                            wb,
                            plan,
                            env,
                            depth + 1,
                        );
                    }
                }
            }
            Err(CalcError::Name)
        }
        Expr::RefIntersect(lhs, rhs) => {
            let (s1, sheet, r1) =
                resolve_rect_arg(lhs, current_sheet, caller, wb, plan, env, depth + 1)?;
            let (s2, _, r2) =
                resolve_rect_arg(rhs, current_sheet, caller, wb, plan, env, depth + 1)?;
            if s1 != s2 {
                return Err(CalcError::Value);
            }
            let min_r = r1.min_row.max(r2.min_row);
            let max_r = r1.max_row.min(r2.max_row);
            let min_c = r1.min_col.max(r2.min_col);
            let max_c = r1.max_col.min(r2.max_col);
            if min_r > max_r || min_c > max_c {
                return Err(CalcError::Null);
            }
            let rect = CellRect::new(min_r, min_c, max_r, max_c).map_err(|_| CalcError::Null)?;
            Ok((s1, sheet, rect))
        }
        Expr::Call(fn_name, fn_args) if fn_name == "INDIRECT" => {
            eval_indirect_ref(fn_args, current_sheet, caller, wb, plan, env, depth + 1)
        }
        Expr::Call(fn_name, fn_args) if fn_name == "OFFSET" => {
            eval_offset_ref(fn_args, current_sheet, caller, wb, plan, env, depth + 1)
        }
        Expr::DynamicRange(lhs, rhs) => {
            let (s1, sheet, r1) =
                resolve_rect_arg(lhs, current_sheet, caller, wb, plan, env, depth + 1)?;
            let (s2, _, r2) =
                resolve_rect_arg(rhs, current_sheet, caller, wb, plan, env, depth + 1)?;
            if s1 != s2 {
                return Err(CalcError::Ref);
            }
            let rect = CellRect::new(
                r1.min_row.min(r2.min_row),
                r1.min_col.min(r2.min_col),
                r1.max_row.max(r2.max_row),
                r1.max_col.max(r2.max_col),
            )
            .map_err(|_| CalcError::Ref)?;
            Ok((s1, sheet, rect))
        }
        Expr::TableRef { table, spec } => {
            let ts = wb
                .resolve_table(current_sheet, caller, table.as_deref())
                .ok_or(CalcError::Ref)?;
            let (sid, rect) = ts.resolve_spec(current_sheet, caller, spec)?;
            let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
            Ok((sid, sheet, rect))
        }
        Expr::Call(fn_name, fn_args) if fn_name == "CHOOSE" && fn_args.len() >= 2 => {
            let iv = eval_arg_scalar(&fn_args[0], current_sheet, caller, wb, plan, env, depth + 1);
            let idx = coerce_num(&iv)?.trunc() as i32;
            if idx < 1 || (idx as usize) >= fn_args.len() {
                return Err(CalcError::Value);
            }
            resolve_rect_arg(
                &fn_args[idx as usize],
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
            )
        }
        Expr::Call(fn_name, fn_args) if fn_name == "INDEX" && (2..=4).contains(&fn_args.len()) => {
            let target_expr = if fn_args.len() == 4 {
                let av = if matches!(fn_args[3], Expr::Omitted) {
                    1
                } else {
                    coerce_num(&eval_arg_scalar(
                        &fn_args[3],
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        env,
                        depth + 1,
                    ))?
                    .trunc() as i32
                };
                match &fn_args[0] {
                    Expr::RefUnion(items) => {
                        if av < 1 || (av as usize) > items.len() {
                            return Err(CalcError::Ref);
                        }
                        &items[(av - 1) as usize]
                    }
                    other => {
                        if av != 1 {
                            return Err(CalcError::Ref);
                        }
                        other
                    }
                }
            } else {
                &fn_args[0]
            };
            let (sid, sheet, base) =
                resolve_rect_arg(target_expr, current_sheet, caller, wb, plan, env, depth + 1)?;
            let r_idx = if matches!(fn_args[1], Expr::Omitted) {
                0i64
            } else {
                coerce_num(&eval_arg_scalar(
                    &fn_args[1],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ))?
                .trunc() as i64
            };
            let c_idx = if fn_args.len() >= 3 && !matches!(fn_args[2], Expr::Omitted) {
                coerce_num(&eval_arg_scalar(
                    &fn_args[2],
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ))?
                .trunc() as i64
            } else if base.min_row == base.max_row
                && base.max_col > base.min_col
                && fn_args.len() == 2
            {
                r_idx
            } else {
                0
            };
            let eff_r = if base.min_row == base.max_row
                && base.max_col > base.min_col
                && fn_args.len() == 2
            {
                1i64
            } else {
                r_idx
            };
            let r_cnt = (base.max_row - base.min_row + 1) as i64;
            let c_cnt = (base.max_col - base.min_col + 1) as i64;
            if eff_r < 0 || eff_r > r_cnt || c_idx < 0 || c_idx > c_cnt {
                return Err(CalcError::Ref);
            }
            let (r1, r2) = if eff_r == 0 {
                (base.min_row, base.max_row)
            } else {
                let rr = base.min_row + (eff_r as u32) - 1;
                (rr, rr)
            };
            let (c1, c2) = if c_idx == 0 {
                (base.min_col, base.max_col)
            } else {
                let cc = base.min_col + (c_idx as u16) - 1;
                (cc, cc)
            };
            let sub = CellRect::new(r1, c1, r2, c2).map_err(|_| CalcError::Ref)?;
            Ok((sid, sheet, sub))
        }
        Expr::Call(fn_name, fn_args) if fn_name == "ANCHORARRAY" && fn_args.len() == 1 => {
            let (sid, sheet, base) =
                resolve_rect_arg(&fn_args[0], current_sheet, caller, wb, plan, env, depth + 1)?;
            let anchor = CellAddr {
                row: base.min_row,
                col: base.min_col,
            };
            let rect = wb.spill_rect_of(sid, anchor).ok_or(CalcError::Ref)?;
            Ok((sid, sheet, rect))
        }
        _ => Err(CalcError::Value),
    }
}

pub(crate) fn eval_indirect_ref<'a>(
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &'a dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> Result<(SheetId, &'a SparseSheet, CellRect), CalcError> {
    if args.is_empty() || args.len() > 2 {
        return Err(CalcError::Value);
    }
    let ref_str = coerce_text(&rt_to_scalar(eval_rt(
        &args[0],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )))?;
    let a1_style = if args.len() == 2 {
        match eval_rt(&args[1], current_sheet, caller, wb, plan, env, depth + 1) {
            RtVal::Omitted => false,
            other => coerce_bool(&rt_to_scalar(other))?,
        }
    } else {
        true
    };
    let trimmed = ref_str.trim();
    if trimmed.is_empty() {
        return Err(CalcError::Ref);
    }
    if trimmed.contains('|')
        || trimmed.contains("://")
        || trimmed.starts_with('\\')
        || (trimmed.contains('[') && trimmed.contains('!') && a1_style)
    {
        return Err(CalcError::Blocked);
    }
    let (sid, range_part) = if let Some(bang) = trimmed.find('!') {
        let sh_raw = trimmed[..bang].trim();
        let sh_unquoted = if sh_raw.starts_with('\'') && sh_raw.ends_with('\'') && sh_raw.len() >= 2
        {
            sh_raw[1..sh_raw.len() - 1].replace("''", "'")
        } else {
            sh_raw.to_owned()
        };
        let s = wb.sheet_id_by_name(&sh_unquoted).ok_or(CalcError::Ref)?;
        (s, &trimmed[bang + 1..])
    } else if let Some((ns, nrect)) = wb.resolve_defined_name_in_sheet(current_sheet, trimmed) {
        let sh = wb.sheet(ns).ok_or(CalcError::Ref)?;
        return Ok((ns, sh, nrect));
    } else {
        (current_sheet, trimmed)
    };
    let sheet = wb.sheet(sid).ok_or(CalcError::Ref)?;
    let rect = if a1_style {
        CellRect::from_a1_range_lenient(range_part).map_err(|_| CalcError::Ref)?
    } else {
        fn_lookup_db::parse_r1c1_rect(range_part, caller)?
    };
    Ok((sid, sheet, rect))
}

pub(crate) fn eval_offset_ref<'a>(
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &'a dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> Result<(SheetId, &'a SparseSheet, CellRect), CalcError> {
    if args.len() < 3 || args.len() > 5 {
        return Err(CalcError::Value);
    }
    let (sid, sheet, base_rect) =
        resolve_rect_arg(&args[0], current_sheet, caller, wb, plan, env, depth + 1)?;
    let dr = coerce_num(&rt_to_scalar(eval_rt(
        &args[1],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )))?
    .trunc() as i64;
    let dc = coerce_num(&rt_to_scalar(eval_rt(
        &args[2],
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    )))?
    .trunc() as i64;

    let base_h = (base_rect.max_row - base_rect.min_row + 1) as i64;
    let base_w = (base_rect.max_col - base_rect.min_col + 1) as i64;

    let parse_dim = |val: CellValue| -> Result<i64, CalcError> {
        let nf = coerce_num(&val)?;
        if nf < 0.0 {
            return Err(CalcError::Value);
        }
        let d = if nf > 0.0 && nf < 1.0 {
            nf.round() as i64
        } else {
            nf.trunc() as i64
        };
        if d == 0 {
            Err(CalcError::Ref)
        } else {
            Ok(d)
        }
    };
    let h = if args.len() >= 4 {
        match eval_rt(&args[3], current_sheet, caller, wb, plan, env, depth + 1) {
            RtVal::Omitted => base_h,
            other => parse_dim(rt_to_scalar(other))?,
        }
    } else {
        base_h
    };
    let w = if args.len() == 5 {
        match eval_rt(&args[4], current_sheet, caller, wb, plan, env, depth + 1) {
            RtVal::Omitted => base_w,
            other => parse_dim(rt_to_scalar(other))?,
        }
    } else {
        base_w
    };
    let r_start = (base_rect.min_row as i64) + dr + if h < 0 { h + 1 } else { 0 };
    let r_end = r_start + h.abs() - 1;
    let c_start = (base_rect.min_col as i64) + dc + if w < 0 { w + 1 } else { 0 };
    let c_end = c_start + w.abs() - 1;

    if r_start < 1 || r_end > EXCEL_MAX_ROWS as i64 || c_start < 1 || c_end > EXCEL_MAX_COLS as i64
    {
        return Err(CalcError::Ref);
    }
    let rect = CellRect::new(r_start as u32, c_start as u16, r_end as u32, c_end as u16)
        .map_err(|_| CalcError::Ref)?;
    Ok((sid, sheet, rect))
}
