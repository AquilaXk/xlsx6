#![forbid(unsafe_code)]

use crate::{
    array_val, cell_val_to_expr, cell_val_to_expr_keep_blank, coerce_bool, coerce_num, coerce_text,
    collect_numbers_from_args, compare_values, eval_arg_scalar, eval_env_arg,
    eval_implicit_intersection, eval_indirect_ref, eval_offset_ref, eval_rt, eval_rt_mode,
    eval_scalar_fns, extract_ident_name, fn_bond_regex, fn_cjk_ets_pivot, fn_lookup_db,
    fn_special_dist, intersect_rect_at_caller, invoke_lambda, is_elementwise_liftable,
    map_unary_rt, resolve_rect_arg, rt_to_grid, rt_to_scalar, sample_broadcast,
    try_materialize_sheet_rect, try_resolve_multi_rects, ArrayGrid, Expr, LambdaVal, LexicalEnv,
    QueryPlanContext, RtVal, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

mod cond_stat_array;
mod groupby_pivotby;
mod lambda_array;
mod lookup_ref;

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_function_rt(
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
    lambda_array::eval_lambda_array(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_rt_fallback(
    name: &str,
    args: &[Expr],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
    in_array_ctx: bool,
    date_1904: bool,
) -> RtVal {
    if is_elementwise_liftable(name)
        && args.iter().any(|a| {
            matches!(a, Expr::ArrayLit(_) | Expr::Binary(_, _, _))
                || (in_array_ctx
                    && matches!(
                        a,
                        Expr::SpillRef(_, _)
                            | Expr::Range(_, _, _)
                            | Expr::FullColRange(_, _, _)
                            | Expr::FullRowRange(_, _, _)
                            | Expr::DynamicRange(_, _)
                            | Expr::RefIntersect(_, _)
                            | Expr::TableRef { .. }
                            | Expr::NamedRef(_)
                    ))
                || matches!(a, Expr::Call(fn_n, _) if in_array_ctx || fn_n != "ANCHORARRAY")
        })
    {
        let mut evaled = Vec::with_capacity(args.len());
        let mut has_multi = false;
        let mut max_r = 1u32;
        let mut max_c = 1u16;
        for a in args {
            let rv = eval_rt_mode(
                a,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            );
            if let RtVal::Array(ref g) = rv {
                if g.rows > 1 || g.cols > 1 {
                    has_multi = true;
                    max_r = max_r.max(g.rows);
                    max_c = max_c.max(g.cols);
                }
            }
            evaled.push(rv);
        }
        if has_multi {
            let mut grids: Vec<Option<ArrayGrid>> = Vec::with_capacity(evaled.len());
            for rv in evaled {
                match rv {
                    RtVal::Omitted => grids.push(None),
                    RtVal::Scalar(s) => match ArrayGrid::new(1, 1, vec![s]) {
                        Ok(g) => grids.push(Some(g)),
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    },
                    other => match rt_to_grid(other) {
                        Ok(g) => grids.push(Some(g)),
                        Err(e) => return RtVal::Scalar(CellValue::Error(e)),
                    },
                }
            }
            let mut out_data = Vec::with_capacity((max_r as usize) * (max_c as usize));
            for r in 0..max_r {
                for c in 0..max_c {
                    let mut cell_args = Vec::with_capacity(grids.len());
                    let mut na_hit = false;
                    for g_opt in &grids {
                        match g_opt {
                            None => cell_args.push(Expr::Omitted),
                            Some(g) => {
                                let v = sample_broadcast(g, r, c);
                                if v == CellValue::Error(CalcError::NotAvailable)
                                    && ((g.rows > 1 && r >= g.rows) || (g.cols > 1 && c >= g.cols))
                                {
                                    na_hit = true;
                                }
                                cell_args.push(cell_val_to_expr(&v));
                            }
                        }
                    }
                    if na_hit {
                        out_data.push(CellValue::Error(CalcError::NotAvailable));
                    } else {
                        out_data.push(eval_scalar_fns::eval_scalar_function(
                            name,
                            &cell_args,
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
            }
            return RtVal::Array(ArrayGrid {
                rows: max_r,
                cols: max_c,
                data: out_data,
            });
        }
    }

    RtVal::Scalar(eval_scalar_fns::eval_scalar_function(
        name,
        args,
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth,
        date_1904,
    ))
}
