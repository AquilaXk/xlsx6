#![forbid(unsafe_code)]

use crate::{
    ast, coerce_bool, coerce_num, coerce_text, collect_numbers_from_args, eval_arg_scalar, eval_rt,
    fn_bond_regex, fn_cjk_ets_pivot, fn_fin_eng, fn_lookup_db, fn_math, fn_special_dist,
    format_excel_num, normalize_excel_f64, parse_formula, resolve_rect_arg, rt_to_grid,
    rt_to_scalar, try_materialize_sheet_rect, try_resolve_multi_rects, ArrayGrid,
    CompiledPredicate, Expr, LexicalEnv, QueryPlanContext, RtVal, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, SheetId, SparseSheet, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

mod bond_regex_ets;
mod eng_dist;
mod lookup_agg;

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_lookup_agg_function(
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
    lookup_agg::eval_lookup_agg(
        name,
        args,
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth,
        date_1904,
    )
}
