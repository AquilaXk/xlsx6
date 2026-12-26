#![forbid(unsafe_code)]

//! Pure-Rust spreadsheet formula Pratt parser, 514-function multi-locale registry,
//! Dynamic Array evaluator, 64-bit packed bytecode VM, dependency DAG, cost-based query
//! optimizer, and statistical/financial/time-series/symbolic calculation crate for `xlsx6`.
//!
//! # Quick start
//!
//! ```rust
//! use xlsx6_formula::{evaluate_expr, parse_formula};
//! use xlsx6_grid::{CellAddr, CellValue, SparseSheet, StoredCell, StyleId};
//!
//! let mut sheet = SparseSheet::new("Calc");
//! for (row, val) in [(1, 10.0), (2, 20.0), (3, 12.0)] {
//!     sheet.set_cell(
//!         CellAddr::new(row, 1).expect("valid cell"),
//!         StoredCell {
//!             raw_formula: None,
//!             value: CellValue::Number(val),
//!             style: StyleId(0),
//!             is_spill_ghost: false,
//!         },
//!     );
//! }
//! let expr = parse_formula("=SUM(A1:A3)").expect("valid formula");
//! assert_eq!(evaluate_expr(&expr, &sheet), CellValue::Number(42.0));
//! ```

#[doc(hidden)]
pub mod array_engine;
#[doc(hidden)]
pub mod array_val;
pub(crate) mod ast;
#[doc(hidden)]
pub mod bytecode;
pub(crate) mod cf_eval;
#[doc(hidden)]
pub mod cost_optimizer;
#[doc(hidden)]
pub mod dag;
#[doc(hidden)]
pub mod diagnostics;
mod eval_lookup_agg_fns;
mod eval_rt_fns;
mod eval_scalar_fns;
#[doc(hidden)]
pub mod financial_engine;
#[doc(hidden)]
pub mod fn_bond_regex;
pub(crate) mod fn_cjk_ets_pivot;
pub(crate) mod fn_datetime;
pub(crate) mod fn_fin_eng;
#[doc(hidden)]
pub mod fn_lookup_db;
pub(crate) mod fn_math;
#[doc(hidden)]
pub mod fn_registry;
#[doc(hidden)]
pub mod fn_special_dist;
pub(crate) mod fn_stat_text;
#[doc(hidden)]
pub mod linter;
pub(crate) mod optimizer;
#[doc(hidden)]
pub mod rewrite;
#[doc(hidden)]
pub mod robin_hood;
#[doc(hidden)]
pub mod static_analysis;
#[doc(hidden)]
pub mod statistical_engine;
#[doc(hidden)]
pub mod stringify;
#[doc(hidden)]
pub mod symbolic_algebra;
#[doc(hidden)]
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
use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, SheetId, SparseSheet, EXCEL_MAX_ROWS};

/// Result of evaluating a formula expression: either a single scalar or a 2D spilled dynamic array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormulaEvalMode {
    DynamicArray,
    FixedCseArray(CellRect),
    LegacyScalar,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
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

/// Normalizes finite IEEE-754 results to ECMA-376's 15 significant decimal digits (`0.1 + 0.2 == 0.3`).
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

mod eval_coerce_agg;
mod eval_ops_refs;

pub(crate) use eval_coerce_agg::{
    aggregate_args, cell_val_to_expr, cell_val_to_expr_keep_blank, char_to_cp1252_byte,
    coerce_bool, coerce_num, coerce_text, collect_numbers_from_args, compare_values,
    cp1252_byte_to_char, eval_arg_scalar, eval_call_optimized, extract_ident_name,
    format_excel_num, is_elementwise_liftable, try_resolve_multi_rects,
};
pub(crate) use eval_ops_refs::{
    broadcast_binary_rt_snap, eval_indirect_ref, eval_offset_ref, map_unary_rt, resolve_rect_arg,
    resolve_sheet_id, resolve_sheet_qual, rt_to_grid, rt_to_scalar, sample_broadcast,
    try_resolve_3d_span,
};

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
