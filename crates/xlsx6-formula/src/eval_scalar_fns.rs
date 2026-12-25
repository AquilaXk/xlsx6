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

mod logic_info_text;
mod math_date;
mod stat_cjk;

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
    math_date::eval_math_date(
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
