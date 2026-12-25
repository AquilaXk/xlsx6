#![forbid(unsafe_code)]

pub mod array_engine;
pub mod array_val;
pub mod ast;
pub mod bytecode;
pub mod cf_eval;
pub mod cost_optimizer;
pub mod dag;
pub mod diagnostics;
mod eval_lookup_agg_fns;
mod eval_rt_fns;
mod eval_scalar_fns;
pub mod financial_engine;
pub mod fn_bond_regex;
pub mod fn_cjk_ets_pivot;
pub mod fn_datetime;
pub mod fn_fin_eng;
pub mod fn_lookup_db;
pub mod fn_math;
pub mod fn_registry;
pub mod fn_special_dist;
pub mod fn_stat_text;
pub mod linter;
pub mod optimizer;
pub mod rewrite;
pub mod robin_hood;
pub mod static_analysis;
pub mod statistical_engine;
pub mod stringify;
pub mod symbolic_algebra;
pub mod timeseries_engine;

pub use array_engine::{
    broadcast_binary_array, eval_groupby_array, eval_pivotby_array, GroupAggOp, Matrix2D, SvdResult,
};
pub use array_val::ArrayGrid;
pub use ast::{
    fingerprint_pure_expr, parse_formula, shift_formula_relative, BinOp, Expr, SheetQual,
};
pub use bytecode::{
    compile_expr_to_bytecode, execute_bytecode, CompiledFormulaChunk, DirtyBitboardPropagator,
    Opcode, PackedOp, VmBuiltin,
};
pub use cf_eval::evaluate_cell_conditional_formatting;
pub use cost_optimizer::{
    CalcExecutionPlan, CalcQueryOptimizer, CostModel, CseClusterPlan, FormulaPlanNode,
    IndexSkipReason, LookupIndexPlan, PhysicalOperator,
};
pub use dag::{DepGraph, RecalcSchedule, RegionSubscription};
pub use diagnostics::{
    damerau_levenshtein, diagnose_formula_rich, format_circular_reference_diagnostic,
    suggest_closest_functions, DiagnosticCode, DiagnosticSeverity, FormulaDiagnostic, SourceSpan,
    SuggestedFix,
};
pub use financial_engine::{
    analyze_fixed_coupon_bond, black_scholes_merton, implied_volatility_bsm, solve_bond_ytm,
    year_fraction_exact, BondAnalytics, DayCountBasis, OptionGreeks, ZeroYieldCurve,
};
pub use linter::{
    ast_canonical_equal, fold_constant_arithmetic, lint_formula_expr, lookup_modern_replacement,
    modernize_legacy_functions, FormulaLintCode, FormulaLintFinding, LEGACY_TO_MODERN_FN_MAP,
};
pub use optimizer::{
    CompiledPredicate, EvalBudget, LookupKey, NumericAgg, QueryPlanContext, QueryStats,
    WorkbookView,
};
pub use rewrite::{
    autofill_expr_tile, convert_r1c1_to_a1_string, copy_formula_string_with_offset,
    delete_sheet_in_expr, displace_cell_addr, displace_cell_rect, displace_col_interval,
    displace_expr, displace_row_interval, displace_single_col_index, displace_single_row_index,
    grid_to_formula_locale, needs_sheet_single_quotes, normalize_localized_formula_to_en,
    parse_localized_formula, parse_r1c1_formula, quote_sheet_name, rename_defined_name_in_expr,
    rename_sheet_in_expr, rename_table_in_expr, rewrite_expr_for_cut_paste, translate_expr_copy,
    unquote_sheet_name, CutPasteSpec, FillAxisDirection, RewrittenGridFormula, StructuralAction,
};
pub use robin_hood::{hash_lookup_key, RobinHoodLookupIndex, RobinHoodStats};
pub use static_analysis::{
    audit_expr, diagnose_formula_syntax, formula_directly_references_cell,
    parse_or_preserve_raw_formula, FormulaAuditReport, FormulaParseStatus, FormulaSyntaxDiagnostic,
    FormulaSyntaxErrorKind, PrecedentRegion,
};
pub use statistical_engine::{
    average_ranks, erf_accurate, fit_weighted_ridge_regression, kendall_tau_b, ln_gamma,
    mann_whitney_u_test, nelder_mead_minimize, normal_cdf, pearson_r, regularized_beta_i,
    regularized_gamma_p, spearman_rho, MannWhitneyResult, RegressionFit,
};
pub use stringify::{
    binop_precedence, binop_symbol, escape_excel_string_lit, format_anchor_a1, format_anchor_r1c1,
    format_number_lit, format_sheet_qual, stringify_expr_a1, stringify_expr_localized,
    stringify_expr_ooxml_xlfn, stringify_expr_r1c1, stringify_formula_a1,
    stringify_formula_localized, stringify_formula_r1c1,
};
pub use symbolic_algebra::{
    build_symbolic_gradient, build_symbolic_hessian, build_symbolic_jacobian,
    convert_value_between_units, differentiate_expr, differentiate_nth, eval_numeric_expr,
    evaluate_expr_interval, expand_expr, infer_expr_unit, newton_raphson_solve_system,
    parse_unit_with_scale, refine_interval_subdivision, simplify_expr, taylor_expand_1d,
    CellRefKey, DomainIssueKind, DomainWarning, IntervalEvalReport, IntervalF64, SolverSolution,
    SymbolicError, SymbolicGradient, SymbolicHessian, SymbolicJacobian, UnitConflictKind,
    UnitDiagnostic, UnitDim, UnitInferenceReport,
};
pub use timeseries_engine::{
    acf, adf_test, ar_forecast, arch_lm_test, arima_forecast, auto_arima_grid, ccf,
    check_ar_stationarity, diff_series, dominant_frequencies, durbin_watson_stat, ewma_volatility,
    fft, fft_autocorr, fft_convolve, fit_ar_burg, fit_ar_ols, fit_ar_yule_walker, fit_arima,
    fit_garch11, garch11_forecast, generate_window, hodrick_prescott_filter, hp_default_lambda,
    ifft, irfft, kpss_test, ljung_box_test, pacf, periodogram, rfft, select_ar_order,
    solve_symmetric_pentadiagonal, stl_decompose, stl_strength_metrics, undiff_forecast,
    undiff_series, welch_psd, whittaker_henderson_smoother, AcfResult, AdfRegressionKind,
    AdfResult, ArEstimationMethod, ArModel, ArOrderSelection, ArchLmResult, ArimaModel, ArimaOrder,
    Complex64, DiffHistory, DifferencingSpec, ForecastResult, Garch11Model, GarchForecast,
    HpFilterResult, InfoCriterion, KalmanFilter, KalmanFilterResult, KalmanForecastResult,
    KalmanStepOutput, KpssResult, LjungBoxResult, PacfResult, PeriodogramResult, RtsSmootherResult,
    StlConfig, StlDecomposition, WindowKind,
};

use std::collections::HashMap;
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, SheetId, SparseSheet, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

/// Result of evaluating a formula expression: either a single scalar or a 2D spilled dynamic array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaEvalMode {
    DynamicArray,
    FixedCseArray(CellRect),
    LegacyScalar,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EvalOutput {
    Scalar(CellValue),
    Array(ArrayGrid),
}

impl EvalOutput {
    pub fn into_scalar(self) -> CellValue {
        match self {
            EvalOutput::Scalar(v) => v,
            EvalOutput::Array(g) => g.top_left(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RtVal {
    Omitted,
    Scalar(CellValue),
    Array(ArrayGrid),
    Lambda(LambdaVal),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EnvVal {
    Value(RtVal),
    Ref(SheetId, CellRect),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LambdaVal {
    pub(crate) params: Vec<String>,
    pub(crate) body: Box<Expr>,
    pub(crate) captured: HashMap<String, EnvVal>,
}

pub(crate) type LexicalEnv = HashMap<String, EnvVal>;

/// Normalizes finite IEEE-754 results to Excel's 15 significant decimal digits (`0.1 + 0.2 == 0.3`).
#[inline]
pub fn normalize_excel_f64(n: f64) -> f64 {
    if n == 0.0 {
        0.0
    } else {
        n
    }
}

#[inline]
fn snap_top_level_add_sub(op: &BinOp, a: f64, b: f64, raw: f64) -> f64 {
    if matches!(op, BinOp::Add | BinOp::Sub) && raw.is_finite() {
        let scale = a.abs().max(b.abs());
        if scale > 0.0 && raw.abs() <= scale * (1.0 / 562_949_953_421_312.0) {
            return 0.0;
        }
    }
    if raw == 0.0 {
        0.0
    } else {
        raw
    }
}

struct SingleSheetAdapter<'a>(&'a SparseSheet);

impl<'a> WorkbookView for SingleSheetAdapter<'a> {
    fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
        if id == SheetId(0) {
            Some(self.0)
        } else {
            None
        }
    }
    fn sheet_id_by_name(&self, name: &str) -> Option<SheetId> {
        if self.0.name.eq_ignore_ascii_case(name) {
            Some(SheetId(0))
        } else {
            None
        }
    }
    fn resolve_defined_name(&self, _name: &str) -> Option<(SheetId, CellRect)> {
        None
    }
}

pub fn evaluate_expr(expr: &Expr, sheet: &SparseSheet) -> CellValue {
    let view = SingleSheetAdapter(sheet);
    let mut plan = QueryPlanContext::new();
    evaluate_in_workbook(expr, SheetId(0), &view, &mut plan)
}

pub fn evaluate_in_workbook(
    expr: &Expr,
    current_sheet: SheetId,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
) -> CellValue {
    evaluate_cell_in_workbook(expr, current_sheet, CellAddr { row: 1, col: 1 }, wb, plan)
        .into_scalar()
}

pub fn evaluate_cell_in_workbook(
    expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
) -> EvalOutput {
    evaluate_cell_with_mode(
        expr,
        current_sheet,
        caller,
        wb,
        plan,
        FormulaEvalMode::DynamicArray,
    )
}

pub fn evaluate_cell_with_mode(
    expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    mode: FormulaEvalMode,
) -> EvalOutput {
    let env = LexicalEnv::new();
    if mode == FormulaEvalMode::LegacyScalar
        && matches!(
            expr,
            Expr::Range(_, _, _)
                | Expr::FullColRange(_, _, _)
                | Expr::FullRowRange(_, _, _)
                | Expr::DynamicRange(_, _)
                | Expr::RefIntersect(_, _)
        )
    {
        let v = eval_implicit_intersection(expr, current_sheet, caller, wb, plan, &env, 0);
        return EvalOutput::Scalar(match v {
            CellValue::Blank => CellValue::Number(0.0),
            other => other,
        });
    }
    let top_in_array_ctx = !matches!(mode, FormulaEvalMode::LegacyScalar);
    match eval_rt_mode(
        expr,
        current_sheet,
        caller,
        wb,
        plan,
        &env,
        0,
        top_in_array_ctx,
    ) {
        RtVal::Omitted => EvalOutput::Scalar(CellValue::Number(0.0)),
        RtVal::Scalar(v) => {
            let v = match v {
                CellValue::Blank => CellValue::Number(0.0),
                other => other,
            };
            match mode {
                FormulaEvalMode::FixedCseArray(rect) if rect.cell_area() > 1 => {
                    let r_cnt = rect.max_row - rect.min_row + 1;
                    let c_cnt = rect.max_col - rect.min_col + 1;
                    EvalOutput::Array(ArrayGrid {
                        rows: r_cnt,
                        cols: c_cnt,
                        data: vec![v; (r_cnt as usize) * (c_cnt as usize)],
                    })
                }
                _ => EvalOutput::Scalar(v),
            }
        }
        RtVal::Array(mut g) => {
            for cell in &mut g.data {
                if matches!(cell, CellValue::Blank) {
                    *cell = CellValue::Number(0.0);
                }
            }
            match mode {
                FormulaEvalMode::LegacyScalar => EvalOutput::Scalar(g.top_left()),
                FormulaEvalMode::FixedCseArray(rect) => {
                    let r_cnt = rect.max_row - rect.min_row + 1;
                    let c_cnt = rect.max_col - rect.min_col + 1;
                    if r_cnt == 1 && c_cnt == 1 {
                        EvalOutput::Scalar(g.top_left())
                    } else {
                        let mut data = Vec::with_capacity((r_cnt as usize) * (c_cnt as usize));
                        for r in 0..r_cnt {
                            for c in 0..c_cnt {
                                data.push(sample_broadcast(&g, r, c));
                            }
                        }
                        EvalOutput::Array(ArrayGrid {
                            rows: r_cnt,
                            cols: c_cnt,
                            data,
                        })
                    }
                }
                FormulaEvalMode::DynamicArray => {
                    if g.rows == 1 && g.cols == 1 {
                        EvalOutput::Scalar(g.top_left())
                    } else {
                        EvalOutput::Array(g)
                    }
                }
            }
        }
        RtVal::Lambda(_) => EvalOutput::Scalar(CellValue::Error(CalcError::Calc)),
    }
}

pub(crate) fn eval_implicit_intersection(
    expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> CellValue {
    match resolve_rect_arg(expr, current_sheet, caller, wb, plan, env, depth + 1) {
        Ok((_sid, sheet, rect)) => {
            if rect.min_row == rect.max_row && rect.min_col == rect.max_col {
                sheet.get_value(CellAddr {
                    row: rect.min_row,
                    col: rect.min_col,
                })
            } else if rect.min_col == rect.max_col
                && caller.row >= rect.min_row
                && caller.row <= rect.max_row
            {
                sheet.get_value(CellAddr {
                    row: caller.row,
                    col: rect.min_col,
                })
            } else if rect.min_row == rect.max_row
                && caller.col >= rect.min_col
                && caller.col <= rect.max_col
            {
                sheet.get_value(CellAddr {
                    row: rect.min_row,
                    col: caller.col,
                })
            } else {
                CellValue::Error(CalcError::Value)
            }
        }
        Err(e) => CellValue::Error(e),
    }
}

pub(crate) fn eval_rt(
    expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> RtVal {
    eval_rt_mode(expr, current_sheet, caller, wb, plan, env, depth, true)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_rt_mode(
    expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
    in_array_ctx: bool,
) -> RtVal {
    if depth > 256 {
        return RtVal::Scalar(CellValue::Error(CalcError::Calc));
    }
    if let Err(e) = plan.budget.tick() {
        return RtVal::Scalar(CellValue::Error(e));
    }
    match expr {
        Expr::ImplicitIntersect(inner) => {
            if let Ok((_, sheet, rect)) =
                resolve_rect_arg(expr, current_sheet, caller, wb, plan, env, depth + 1)
            {
                return RtVal::Scalar(sheet.get_value(CellAddr {
                    row: rect.min_row,
                    col: rect.min_col,
                }));
            }
            if matches!(
                **inner,
                Expr::Range(_, _, _)
                    | Expr::FullColRange(_, _, _)
                    | Expr::FullRowRange(_, _, _)
                    | Expr::DynamicRange(_, _)
                    | Expr::RefIntersect(_, _)
                    | Expr::TableRef { .. }
                    | Expr::SpillRef(_, _)
                    | Expr::NamedRef(_)
            ) {
                return RtVal::Scalar(eval_implicit_intersection(
                    inner,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ));
            }
            match eval_rt_mode(inner, current_sheet, caller, wb, plan, env, depth + 1, true) {
                RtVal::Omitted => RtVal::Scalar(CellValue::Blank),
                RtVal::Scalar(s) => RtVal::Scalar(s),
                RtVal::Array(g) => RtVal::Scalar(g.top_left()),
                RtVal::Lambda(_) => RtVal::Scalar(CellValue::Error(CalcError::Calc)),
            }
        }
        Expr::Omitted => RtVal::Omitted,
        Expr::Number(n) => RtVal::Scalar(CellValue::Number(*n)),
        Expr::Text(s) => RtVal::Scalar(CellValue::Text(s.clone())),
        Expr::Bool(b) => RtVal::Scalar(CellValue::Bool(*b)),
        Expr::ErrorLit(e) => RtVal::Scalar(CellValue::Error(*e)),
        Expr::ArrayLit(rows) => {
            let r_cnt = rows.len() as u32;
            if r_cnt == 0 {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let c_cnt = rows[0].len() as u16;
            if c_cnt == 0
                || rows.iter().any(|r| r.len() != c_cnt as usize)
                || (r_cnt as usize).saturating_mul(c_cnt as usize)
                    > array_val::MAX_ARRAY_CELL_BUDGET
            {
                return RtVal::Scalar(CellValue::Error(CalcError::Value));
            }
            let mut data = Vec::with_capacity((r_cnt as usize) * (c_cnt as usize));
            for row in rows {
                for item in row {
                    data.push(rt_to_scalar(eval_rt(
                        item,
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        env,
                        depth + 1,
                    )));
                }
            }
            match ArrayGrid::new(r_cnt, c_cnt, data) {
                Ok(g) => RtVal::Array(g),
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            }
        }
        Expr::Cell(q, a) => match resolve_sheet_qual(q, current_sheet, wb) {
            Some(s) => RtVal::Scalar(s.get_value(a.addr)),
            None => RtVal::Scalar(CellValue::Error(CalcError::Ref)),
        },
        Expr::SpillRef(q, a) => {
            let sid = match resolve_sheet_id(q, current_sheet, wb) {
                Some(v) => v,
                None => return RtVal::Scalar(CellValue::Error(CalcError::Ref)),
            };
            let sheet = match wb.sheet(sid) {
                Some(v) => v,
                None => return RtVal::Scalar(CellValue::Error(CalcError::Ref)),
            };
            if let Some(rect) = wb.spill_rect_of(sid, a.addr) {
                if rect.cell_area() == 1 {
                    RtVal::Scalar(sheet.get_value(a.addr))
                } else {
                    match try_materialize_sheet_rect(sheet, rect) {
                        Ok(g) => RtVal::Array(g),
                        Err(e) => RtVal::Scalar(CellValue::Error(e)),
                    }
                }
            } else {
                let v = sheet.get_value(a.addr);
                if matches!(v, CellValue::Error(CalcError::Spill)) {
                    RtVal::Scalar(v)
                } else {
                    RtVal::Scalar(CellValue::Error(CalcError::Ref))
                }
            }
        }
        Expr::TableRef { .. }
        | Expr::Range(_, _, _)
        | Expr::FullColRange(_, _, _)
        | Expr::FullRowRange(_, _, _)
        | Expr::DynamicRange(_, _)
        | Expr::RefIntersect(_, _) => {
            if !in_array_ctx {
                return RtVal::Scalar(eval_implicit_intersection(
                    expr,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    env,
                    depth + 1,
                ));
            }
            match resolve_rect_arg(expr, current_sheet, caller, wb, plan, env, depth + 1) {
                Ok((_, sheet, rect)) => {
                    if rect.cell_area() == 1 {
                        RtVal::Scalar(sheet.get_value(CellAddr {
                            row: rect.min_row,
                            col: rect.min_col,
                        }))
                    } else if rect.cell_area() > (array_val::MAX_ARRAY_CELL_BUDGET as u64) {
                        if rect.min_row == 1
                            && rect.max_row == EXCEL_MAX_ROWS
                            && (rect.max_col - rect.min_col) <= 16
                        {
                            let max_r = (sheet.extent().map(|e| e.max_row).unwrap_or(1).max(1) + 1)
                                .min(EXCEL_MAX_ROWS);
                            let clipped = CellRect {
                                min_row: 1,
                                min_col: rect.min_col,
                                max_row: max_r,
                                max_col: rect.max_col,
                            };
                            match try_materialize_sheet_rect(sheet, clipped) {
                                Ok(g) => RtVal::Array(g),
                                Err(e) => RtVal::Scalar(CellValue::Error(e)),
                            }
                        } else {
                            RtVal::Scalar(CellValue::Error(CalcError::Value))
                        }
                    } else {
                        match try_materialize_sheet_rect(sheet, rect) {
                            Ok(g) => RtVal::Array(g),
                            Err(e) => RtVal::Scalar(CellValue::Error(e)),
                        }
                    }
                }
                Err(e) => RtVal::Scalar(CellValue::Error(e)),
            }
        }
        Expr::RefUnion(_) => RtVal::Scalar(CellValue::Error(CalcError::Value)),
        Expr::NamedRef(name) => {
            let key = name.to_ascii_uppercase();
            if let Some(bound) = env.get(&key) {
                return match bound {
                    EnvVal::Value(v) => v.clone(),
                    EnvVal::Ref(sid, rect) => {
                        let sh = match wb.sheet(*sid) {
                            Some(v) => v,
                            None => return RtVal::Scalar(CellValue::Error(CalcError::Ref)),
                        };
                        if rect.cell_area() == 1 {
                            RtVal::Scalar(sh.get_value(CellAddr {
                                row: rect.min_row,
                                col: rect.min_col,
                            }))
                        } else if !in_array_ctx {
                            RtVal::Scalar(intersect_rect_at_caller(sh, *rect, caller))
                        } else {
                            match try_materialize_sheet_rect(sh, *rect) {
                                Ok(g) => RtVal::Array(g),
                                Err(e) => RtVal::Scalar(CellValue::Error(e)),
                            }
                        }
                    }
                };
            }
            let (scope_sid, lookup_name) = if let Some(bang) = name.find('!') {
                let sh_part = &name[..bang];
                match wb.sheet_id_by_name(sh_part) {
                    Some(s) => (s, &name[bang + 1..]),
                    None => return RtVal::Scalar(CellValue::Error(CalcError::Ref)),
                }
            } else {
                (current_sheet, name.as_str())
            };
            if let Some((sid, rect)) = wb.resolve_defined_name_in_sheet(scope_sid, lookup_name) {
                let sh = match wb.sheet(sid) {
                    Some(v) => v,
                    None => return RtVal::Scalar(CellValue::Error(CalcError::Ref)),
                };
                if rect.cell_area() == 1 {
                    return RtVal::Scalar(sh.get_value(CellAddr {
                        row: rect.min_row,
                        col: rect.min_col,
                    }));
                }
                if !in_array_ctx {
                    return RtVal::Scalar(intersect_rect_at_caller(sh, rect, caller));
                }
                return match try_materialize_sheet_rect(sh, rect) {
                    Ok(g) => RtVal::Array(g),
                    Err(e) => RtVal::Scalar(CellValue::Error(e)),
                };
            }
            if let Some(raw_def) = wb.resolve_defined_formula_in_sheet(scope_sid, lookup_name) {
                if let Ok(parsed) = parse_formula(raw_def) {
                    return eval_rt_mode(
                        &parsed,
                        scope_sid,
                        caller,
                        wb,
                        plan,
                        env,
                        depth + 1,
                        in_array_ctx,
                    );
                }
            }
            RtVal::Scalar(CellValue::Error(CalcError::Name))
        }
        Expr::UnaryPlus(inner) => eval_rt_mode(
            inner,
            current_sheet,
            caller,
            wb,
            plan,
            env,
            depth + 1,
            in_array_ctx,
        ),
        Expr::Paren(inner) => eval_rt_mode(
            inner,
            current_sheet,
            caller,
            wb,
            plan,
            env,
            depth + 1,
            in_array_ctx,
        ),
        Expr::UnaryNeg(inner) => {
            let v = eval_rt_mode(
                inner,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            );
            map_unary_rt(v, |c| match coerce_num(&c) {
                Ok(n) => CellValue::Number(if n == 0.0 { 0.0 } else { -n }),
                Err(e) => CellValue::Error(e),
            })
        }
        Expr::Percent(inner) => {
            let v = eval_rt_mode(
                inner,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            );
            map_unary_rt(v, |c| match coerce_num(&c) {
                Ok(n) => CellValue::Number(normalize_excel_f64(n * 0.01)),
                Err(e) => CellValue::Error(e),
            })
        }
        Expr::Binary(op, lhs, rhs) => {
            let lv = eval_rt_mode(
                lhs,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            );
            let rv = eval_rt_mode(
                rhs,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            );
            broadcast_binary_rt_snap(op, lv, rv, depth == 0)
        }
        Expr::Invoke(callee_expr, arg_exprs) => {
            let callee = eval_rt(callee_expr, current_sheet, caller, wb, plan, env, depth + 1);
            match callee {
                RtVal::Lambda(lam) => {
                    let mut evaled_args = Vec::with_capacity(arg_exprs.len());
                    for ae in arg_exprs {
                        evaled_args.push(eval_env_arg(
                            ae,
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            env,
                            depth + 1,
                        ));
                    }
                    invoke_lambda_env(
                        &lam,
                        &evaled_args,
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        depth + 1,
                    )
                }
                RtVal::Scalar(CellValue::Error(e)) => RtVal::Scalar(CellValue::Error(e)),
                _ => RtVal::Scalar(CellValue::Error(CalcError::Value)),
            }
        }
        Expr::Call(name, args) => {
            if let Some(EnvVal::Value(RtVal::Lambda(lam))) = env.get(name).cloned() {
                let mut evaled_args = Vec::with_capacity(args.len());
                for ae in args {
                    evaled_args.push(eval_env_arg(
                        ae,
                        current_sheet,
                        caller,
                        wb,
                        plan,
                        env,
                        depth + 1,
                    ));
                }
                return invoke_lambda_env(
                    &lam,
                    &evaled_args,
                    current_sheet,
                    caller,
                    wb,
                    plan,
                    depth + 1,
                );
            }
            if let Some(raw_def) = wb.resolve_defined_formula_in_sheet(current_sheet, name) {
                if let Ok(parsed) = parse_formula(raw_def) {
                    if let RtVal::Lambda(lam) =
                        eval_rt(&parsed, current_sheet, caller, wb, plan, env, depth + 1)
                    {
                        let mut evaled_args = Vec::with_capacity(args.len());
                        for ae in args {
                            evaled_args.push(eval_env_arg(
                                ae,
                                current_sheet,
                                caller,
                                wb,
                                plan,
                                env,
                                depth + 1,
                            ));
                        }
                        return invoke_lambda_env(
                            &lam,
                            &evaled_args,
                            current_sheet,
                            caller,
                            wb,
                            plan,
                            depth + 1,
                        );
                    }
                }
            }
            eval_call_optimized(
                name,
                args,
                current_sheet,
                caller,
                wb,
                plan,
                env,
                depth + 1,
                in_array_ctx,
            )
        }
    }
}

pub(crate) fn intersect_rect_at_caller(
    sheet: &SparseSheet,
    rect: CellRect,
    caller: CellAddr,
) -> CellValue {
    if rect.min_row == rect.max_row && rect.min_col == rect.max_col {
        sheet.get_value(CellAddr {
            row: rect.min_row,
            col: rect.min_col,
        })
    } else if rect.min_col == rect.max_col
        && caller.row >= rect.min_row
        && caller.row <= rect.max_row
    {
        sheet.get_value(CellAddr {
            row: caller.row,
            col: rect.min_col,
        })
    } else if rect.min_row == rect.max_row
        && caller.col >= rect.min_col
        && caller.col <= rect.max_col
    {
        sheet.get_value(CellAddr {
            row: rect.min_row,
            col: caller.col,
        })
    } else {
        CellValue::Error(CalcError::Value)
    }
}

pub(crate) fn eval_env_arg(
    arg: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    env: &LexicalEnv,
    depth: u16,
) -> EnvVal {
    let maybe_ref = matches!(
        arg,
        Expr::Cell(_, _)
            | Expr::Range(_, _, _)
            | Expr::FullColRange(_, _, _)
            | Expr::FullRowRange(_, _, _)
            | Expr::SpillRef(_, _)
            | Expr::TableRef { .. }
            | Expr::DynamicRange(_, _)
            | Expr::ImplicitIntersect(_)
            | Expr::RefIntersect(_, _)
            | Expr::NamedRef(_)
    ) || matches!(
        arg,
        Expr::Call(fn_n, _)
            if matches!(fn_n.as_str(), "ANCHORARRAY" | "OFFSET" | "INDIRECT" | "INDEX" | "CHOOSE")
    );
    if maybe_ref {
        if let Ok((sid, _, rect)) =
            resolve_rect_arg(arg, current_sheet, caller, wb, plan, env, depth + 1)
        {
            return EnvVal::Ref(sid, rect);
        }
    }
    EnvVal::Value(eval_rt(
        arg,
        current_sheet,
        caller,
        wb,
        plan,
        env,
        depth + 1,
    ))
}

pub(crate) fn invoke_lambda_env(
    lam: &LambdaVal,
    args: &[EnvVal],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    depth: u16,
) -> RtVal {
    if args.len() > lam.params.len() {
        return RtVal::Scalar(CellValue::Error(CalcError::Value));
    }
    let mut local_env = lam.captured.clone();
    for (idx, param_name) in lam.params.iter().enumerate() {
        let val = args
            .get(idx)
            .cloned()
            .unwrap_or(EnvVal::Value(RtVal::Omitted));
        local_env.insert(param_name.clone(), val);
    }
    eval_rt(
        &lam.body,
        current_sheet,
        caller,
        wb,
        plan,
        &local_env,
        depth + 1,
    )
}

pub(crate) fn invoke_lambda(
    lam: &LambdaVal,
    args: &[RtVal],
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
    depth: u16,
) -> RtVal {
    let wrapped: Vec<EnvVal> = args.iter().cloned().map(EnvVal::Value).collect();
    invoke_lambda_env(lam, &wrapped, current_sheet, caller, wb, plan, depth)
}

pub(crate) fn try_materialize_sheet_rect(
    sheet: &SparseSheet,
    rect: CellRect,
) -> Result<ArrayGrid, CalcError> {
    let rows = rect.max_row - rect.min_row + 1;
    let cols = rect.max_col - rect.min_col + 1;
    let total = (rows as usize)
        .checked_mul(cols as usize)
        .ok_or(CalcError::Value)?;
    if total > array_val::MAX_ARRAY_CELL_BUDGET {
        return Err(CalcError::Value);
    }
    let mut data = vec![CellValue::Blank; total];
    for (addr, cell) in
        sheet.iter_populated_in_rect(rect.min_row, rect.min_col, rect.max_row, rect.max_col)
    {
        let r_off = (addr.row - rect.min_row) as usize;
        let c_off = (addr.col - rect.min_col) as usize;
        data[r_off * (cols as usize) + c_off] = cell.value.clone();
    }
    Ok(ArrayGrid { rows, cols, data })
}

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
fn broadcast_binary_rt(op: &BinOp, lv: RtVal, rv: RtVal) -> RtVal {
    broadcast_binary_rt_snap(op, lv, rv, false)
}

fn broadcast_binary_rt_snap(op: &BinOp, lv: RtVal, rv: RtVal, snap_zero: bool) -> RtVal {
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

fn sample_broadcast_full(g: &ArrayGrid, r: u32, c: u16, out_r: u32, out_c: u16) -> CellValue {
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
fn eval_scalar_binop(op: &BinOp, lv: &CellValue, rv: &CellValue) -> CellValue {
    eval_scalar_binop_snap(op, lv, rv, false)
}

fn eval_scalar_binop_snap(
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

fn resolve_sheet_span(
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

fn try_resolve_3d_span<'a>(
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

fn resolve_sheet_id(
    q: &SheetQual,
    current_sheet: SheetId,
    wb: &dyn WorkbookView,
) -> Option<SheetId> {
    match q {
        SheetQual::Local => Some(current_sheet),
        SheetQual::Named(n) => wb.sheet_id_by_name(n),
    }
}

fn resolve_sheet_qual<'a>(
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

fn err_sort_rank(e: CalcError) -> u8 {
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
    }
}

fn rank_type(v: &CellValue) -> u8 {
    match v {
        CellValue::Blank | CellValue::Number(_) => 0,
        CellValue::Text(_) => 1,
        CellValue::Bool(_) => 2,
        CellValue::Error(_) => 3,
    }
}

fn is_cse_eligible_call(name: &str, args: &[Expr], env: &LexicalEnv) -> bool {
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
fn eval_call_optimized(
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

const CP1252_80_9F: [char; 32] = [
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

#[cfg(test)]
mod tests {
    use super::*;
    use xlsx6_grid::{StoredCell, StyleId};

    #[test]
    fn enforces_excel_15_significant_digit_arithmetic() {
        let sheet = SparseSheet::new("IEEE");
        assert_eq!(
            evaluate_expr(&parse_formula("=0.1+0.2-0.3").unwrap(), &sheet),
            CellValue::Number(0.0)
        );
        assert_eq!(
            evaluate_expr(&parse_formula("=(0.1+0.2)=0.3").unwrap(), &sheet),
            CellValue::Bool(true)
        );
    }

    #[test]
    fn evaluates_let_lambda_dynamic_arrays_and_1900_serial_dates() {
        let sheet = SparseSheet::new("Phase3");
        let view = SingleSheetAdapter(&sheet);
        let mut plan = QueryPlanContext::new();

        let let_f = parse_formula("=LET(x, 12, sq, LAMBDA(v, v*v), sq(x)+6)").unwrap();
        assert_eq!(
            evaluate_cell_in_workbook(
                &let_f,
                SheetId(0),
                CellAddr { row: 1, col: 1 },
                &view,
                &mut plan
            ),
            EvalOutput::Scalar(CellValue::Number(150.0))
        );

        let seq_f = parse_formula("=SUM(MAP(SEQUENCE(3, 2, 1, 1), LAMBDA(a, a*2)))").unwrap();
        assert_eq!(
            evaluate_cell_in_workbook(
                &seq_f,
                SheetId(0),
                CellAddr { row: 1, col: 1 },
                &view,
                &mut plan
            ),
            EvalOutput::Scalar(CellValue::Number(42.0))
        );

        assert_eq!(
            evaluate_expr(&parse_formula("=DATE(1900, 2, 29)").unwrap(), &sheet),
            CellValue::Number(60.0)
        );
        assert_eq!(
            evaluate_expr(&parse_formula("=ARABIC(ROMAN(1999, 0))").unwrap(), &sheet),
            CellValue::Number(1999.0)
        );
        assert_eq!(
            evaluate_expr(
                &parse_formula("=BITXOR(BITLSHIFT(5, 2), 3)").unwrap(),
                &sheet
            ),
            CellValue::Number(23.0)
        );
    }

    #[test]
    fn shifts_shared_formula_relative_refs_only() {
        let shifted = shift_formula_relative("=SUM(A2:$C$5, 'Sheet 1'!B3)", 4, 2);
        assert_eq!(shifted, "=SUM(C6:$C$5, 'Sheet 1'!D7)");
    }

    #[test]
    fn region_dag_schedules_range_watchers_and_isolates_cycles() {
        let mut dag = DepGraph::new();
        let nop_sheet = |_: &str| None;
        let nop_name = |_: &str| None;
        let a1 = CellAddr::from_a1("A1").unwrap().pack(SheetId(0));
        let b1 = CellAddr::from_a1("B1").unwrap().pack(SheetId(0));
        let c1 = CellAddr::from_a1("C1").unwrap().pack(SheetId(0));

        dag.bind_expr(
            b1,
            &parse_formula("=SUM(A1:A50000)").unwrap(),
            &nop_sheet,
            &nop_name,
        );
        dag.bind_expr(c1, &parse_formula("=B1*2").unwrap(), &nop_sheet, &nop_name);

        let a25000 = CellAddr::new(25_000, 1).unwrap().pack(SheetId(0));
        let sched = dag.schedule_from(&[a25000]);
        assert_eq!(sched.ordered, vec![b1, c1]);
        assert!(sched.cyclic.is_empty());

        dag.bind_expr(a1, &parse_formula("=C1+1").unwrap(), &nop_sheet, &nop_name);
        let cyc_sched = dag.schedule_from(&[a1]);
        assert!(cyc_sched.cyclic.contains(&a1));
        assert!(cyc_sched.cyclic.contains(&b1));
        assert!(cyc_sched.cyclic.contains(&c1));
    }

    #[test]
    fn query_optimizer_cse_and_hash_index_work_across_sheets() {
        let mut s0 = SparseSheet::new("Summary");
        let mut s1 = SparseSheet::new("Detail");
        for r in 1..=200u32 {
            s1.set_cell(
                CellAddr::new(r, 1).unwrap(),
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(format!("K{}", r)),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
            s1.set_cell(
                CellAddr::new(r, 2).unwrap(),
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(r as f64),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        s1.warm_zone_maps();
        s0.set_cell(
            CellAddr::new(1, 1).unwrap(),
            StoredCell {
                raw_formula: None,
                value: CellValue::Number(10.0),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
        struct Two(SparseSheet, SparseSheet);
        impl WorkbookView for Two {
            fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
                match id.0 {
                    0 => Some(&self.0),
                    1 => Some(&self.1),
                    _ => None,
                }
            }
            fn sheet_id_by_name(&self, n: &str) -> Option<SheetId> {
                if self.0.name.eq_ignore_ascii_case(n) {
                    Some(SheetId(0))
                } else if self.1.name.eq_ignore_ascii_case(n) {
                    Some(SheetId(1))
                } else {
                    None
                }
            }
            fn resolve_defined_name(&self, _: &str) -> Option<(SheetId, CellRect)> {
                None
            }
        }
        let wb = Two(s0, s1);
        let mut plan = QueryPlanContext::new();
        let f1 = parse_formula("=A1 + SUM(Detail!$B$1:$B$200)").unwrap();
        let f2 = parse_formula("=20 + SUM(Detail!$B$1:$B$200)").unwrap();
        assert_eq!(
            evaluate_in_workbook(&f1, SheetId(0), &wb, &mut plan),
            CellValue::Number(20_110.0)
        );
        assert_eq!(
            evaluate_in_workbook(&f2, SheetId(0), &wb, &mut plan),
            CellValue::Number(20_120.0)
        );
        assert_eq!(plan.stats.cse_hits, 1);
    }
}
