//! Symbolic Formula Algebra, Automatic Differentiation, Interval Arithmetic, and
//! Dimensional Unit Consistency Engine operating directly on `crate::ast::Expr`.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.
//! Implements:
//! - Exact symbolic differentiation (`differentiate_expr`, `differentiate_nth`) for arithmetic
//!   operators and spreadsheet mathematical functions (`+ - * / ^`, `EXP`, `LN`, `LOG`, `LOG10`,
//!   `SQRT`, `SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`, `ATAN2`, `SINH`, `COSH`, `TANH`,
//!   `ABS`, `POWER`, `SUM`, `AVERAGE`, `PRODUCT`) plus symbolic Gradient, Jacobian, Hessian,
//!   1D Taylor polynomial expansion, and Newton-Raphson nonlinear system Solver
//! - Bottom-up fixed-point algebraic canonicalizer & simplifier (`simplify_expr`): identity laws,
//!   zero absorption, power folding, associative/commutative term & factor collection, and
//!   constant folding
//! - Outward-rounded IEEE-754 interval arithmetic (`IntervalF64`) and static formula range,
//!   domain, and division-by-zero analyzer (`evaluate_expr_interval`, `refine_interval_subdivision`)
//! - SI dimensional/unit consistency checker (`UnitDim`, `infer_expr_unit`, `parse_unit_with_scale`,
//!   `convert_value_between_units`) for engineering spreadsheets

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{E, LN_10, PI};
use std::fmt;

use xlsx6_grid::{AnchorAddr, CalcError, CellAddr};

use crate::array_engine::Matrix2D;
use crate::ast::{BinOp, Expr, SheetQual};

const MAX_SYMBOLIC_DEPTH: usize = 96;
const MAX_RANGE_EXPAND_CELLS: usize = 4_096;
const ZERO_TOL: f64 = 1e-15;

// ============================================================================
// 1. Canonical Cell Reference Identity, Errors & AST Utilities
// ============================================================================

/// Canonical sheet-qualified cell variable key (anchor locks `$` stripped so `A1` == `$A$1`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CellRefKey {
    pub sheet: SheetQual,
    pub addr: CellAddr,
}

impl Ord for CellRefKey {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_sheet_qual(&self.sheet, &other.sheet).then_with(|| self.addr.cmp(&other.addr))
    }
}

impl PartialOrd for CellRefKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn cmp_sheet_qual(a: &SheetQual, b: &SheetQual) -> Ordering {
    match (a, b) {
        (SheetQual::Local, SheetQual::Local) => Ordering::Equal,
        (SheetQual::Local, SheetQual::Named(_)) => Ordering::Less,
        (SheetQual::Named(_), SheetQual::Local) => Ordering::Greater,
        (SheetQual::Named(sa), SheetQual::Named(sb)) => sa.cmp(sb),
    }
}

impl CellRefKey {
    /// Creates a local-sheet cell variable key from 1-based `(row, col)`.
    pub fn local(row: u32, col: u16) -> Result<Self, CalcError> {
        let addr = CellAddr::new(row, col).map_err(|_| CalcError::Ref)?;
        Ok(Self {
            sheet: SheetQual::Local,
            addr,
        })
    }

    /// Creates a local-sheet cell variable key by parsing an A1 reference string (e.g. `"B2"`).
    pub fn from_a1(a1: &str) -> Result<Self, CalcError> {
        let addr = CellAddr::from_a1(a1).map_err(|_| CalcError::Ref)?;
        Ok(Self {
            sheet: SheetQual::Local,
            addr,
        })
    }

    /// Creates a named-sheet cell variable key.
    pub fn named(sheet: impl Into<String>, row: u32, col: u16) -> Result<Self, CalcError> {
        let addr = CellAddr::new(row, col).map_err(|_| CalcError::Ref)?;
        Ok(Self {
            sheet: SheetQual::Named(sheet.into()),
            addr,
        })
    }

    /// Converts this cell key into an unanchored `Expr::Cell`.
    pub fn to_expr(&self) -> Expr {
        Expr::Cell(
            self.sheet.clone(),
            AnchorAddr {
                addr: self.addr,
                lock_col: false,
                lock_row: false,
            },
        )
    }

    /// Returns `true` if `Expr::Cell(q, a)` denotes this cell (case-insensitive sheet match).
    pub fn matches_cell(&self, q: &SheetQual, a: &AnchorAddr) -> bool {
        if self.addr != a.addr {
            return false;
        }
        sheet_qual_eq_ci(&self.sheet, q)
    }

    /// Returns `true` if this cell lies inside the rectangular range `(q, a1, a2)`.
    pub fn in_range(&self, q: &SheetQual, a1: &AnchorAddr, a2: &AnchorAddr) -> bool {
        if !sheet_qual_eq_ci(&self.sheet, q) {
            return false;
        }
        let r_min = a1.addr.row.min(a2.addr.row);
        let r_max = a1.addr.row.max(a2.addr.row);
        let c_min = a1.addr.col.min(a2.addr.col);
        let c_max = a1.addr.col.max(a2.addr.col);
        self.addr.row >= r_min
            && self.addr.row <= r_max
            && self.addr.col >= c_min
            && self.addr.col <= c_max
    }

    /// Formats the key in standard A1 notation (with sheet prefix if named).
    pub fn format_a1(&self) -> String {
        match &self.sheet {
            SheetQual::Local => self.addr.to_a1(),
            SheetQual::Named(name) => format!("{}!{}", name, self.addr.to_a1()),
        }
    }
}

fn sheet_qual_eq_ci(a: &SheetQual, b: &SheetQual) -> bool {
    match (a, b) {
        (SheetQual::Local, SheetQual::Local) => true,
        (SheetQual::Named(sa), SheetQual::Named(sb)) => sa.eq_ignore_ascii_case(sb),
        _ => false,
    }
}

/// Errors produced by symbolic differentiation, rewriting, or equation solving.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SymbolicError {
    UnsupportedExpression(String),
    UnsupportedFunction(String),
    InvalidArity {
        func: String,
        expected: String,
        got: usize,
    },
    DepthLimitExceeded,
    RangeTooLarge(usize),
    SingularJacobian,
    NonConvergentSolver {
        iterations: usize,
    },
    Calc(CalcError),
}

impl SymbolicError {
    pub fn to_calc_error(&self) -> CalcError {
        match self {
            SymbolicError::Calc(e) => *e,
            SymbolicError::UnsupportedFunction(_) => CalcError::Name,
            SymbolicError::SingularJacobian | SymbolicError::NonConvergentSolver { .. } => {
                CalcError::Num
            }
            _ => CalcError::Value,
        }
    }
}

impl fmt::Display for SymbolicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SymbolicError::UnsupportedExpression(s) => write!(f, "unsupported expression: {}", s),
            SymbolicError::UnsupportedFunction(s) => write!(f, "unsupported function: {}", s),
            SymbolicError::InvalidArity {
                func,
                expected,
                got,
            } => write!(f, "{} expects {} argument(s), got {}", func, expected, got),
            SymbolicError::DepthLimitExceeded => write!(f, "symbolic AST depth limit exceeded"),
            SymbolicError::RangeTooLarge(n) => {
                write!(f, "range contains {} cells (exceeds symbolic limit)", n)
            }
            SymbolicError::SingularJacobian => write!(f, "singular Jacobian matrix"),
            SymbolicError::NonConvergentSolver { iterations } => {
                write!(
                    f,
                    "solver failed to converge after {} iterations",
                    iterations
                )
            }
            SymbolicError::Calc(e) => write!(f, "calculation error: {}", e.as_excel_str()),
        }
    }
}

impl std::error::Error for SymbolicError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SymbolicError::Calc(e) => Some(e),
            _ => None,
        }
    }
}

/// Helper returning the number of cells in a rectangular range `(a1, a2)`.
fn range_cell_count(a1: &AnchorAddr, a2: &AnchorAddr) -> usize {
    let rows = (a1.addr.row.abs_diff(a2.addr.row) as usize) + 1;
    let cols = (a1.addr.col.abs_diff(a2.addr.col) as usize) + 1;
    rows.saturating_mul(cols)
}

/// Expands a rectangular range into `CellRefKey`s (row-major) up to `MAX_RANGE_EXPAND_CELLS`.
fn expand_range_keys(
    q: &SheetQual,
    a1: &AnchorAddr,
    a2: &AnchorAddr,
) -> Result<Vec<CellRefKey>, SymbolicError> {
    let count = range_cell_count(a1, a2);
    if count > MAX_RANGE_EXPAND_CELLS {
        return Err(SymbolicError::RangeTooLarge(count));
    }
    let r_min = a1.addr.row.min(a2.addr.row);
    let r_max = a1.addr.row.max(a2.addr.row);
    let c_min = a1.addr.col.min(a2.addr.col);
    let c_max = a1.addr.col.max(a2.addr.col);
    let mut keys = Vec::with_capacity(count);
    for r in r_min..=r_max {
        for c in c_min..=c_max {
            keys.push(CellRefKey {
                sheet: q.clone(),
                addr: CellAddr { row: r, col: c },
            });
        }
    }
    Ok(keys)
}

/// Returns `true` if `expr` references `target` directly or inside a rectangular range.
pub fn expr_depends_on_cell(expr: &Expr, target: &CellRefKey) -> bool {
    expr_depends_rec(expr, target, 0)
}

fn expr_depends_rec(expr: &Expr, target: &CellRefKey, depth: usize) -> bool {
    if depth > MAX_SYMBOLIC_DEPTH {
        return true;
    }
    match expr {
        Expr::Cell(q, a) | Expr::SpillRef(q, a) => target.matches_cell(q, a),
        Expr::Range(q, a1, a2) => target.in_range(q, a1, a2),
        Expr::FullColRange(q, c1, c2) => {
            let (lo, hi) = ((*c1).min(*c2), (*c1).max(*c2));
            sheet_qual_eq_ci(&target.sheet, q) && target.addr.col >= lo && target.addr.col <= hi
        }
        Expr::FullRowRange(q, r1, r2) => {
            let (lo, hi) = ((*r1).min(*r2), (*r1).max(*r2));
            sheet_qual_eq_ci(&target.sheet, q) && target.addr.row >= lo && target.addr.row <= hi
        }
        Expr::Paren(inner)
        | Expr::ImplicitIntersect(inner)
        | Expr::UnaryNeg(inner)
        | Expr::UnaryPlus(inner)
        | Expr::Percent(inner) => expr_depends_rec(inner, target, depth + 1),
        Expr::Binary(_, l, r) | Expr::RefIntersect(l, r) | Expr::DynamicRange(l, r) => {
            expr_depends_rec(l, target, depth + 1) || expr_depends_rec(r, target, depth + 1)
        }
        Expr::Call(_, args) | Expr::RefUnion(args) => {
            args.iter().any(|a| expr_depends_rec(a, target, depth + 1))
        }
        Expr::Invoke(callee, args) => {
            expr_depends_rec(callee, target, depth + 1)
                || args.iter().any(|a| expr_depends_rec(a, target, depth + 1))
        }
        Expr::ArrayLit(rows) => rows
            .iter()
            .any(|r| r.iter().any(|e| expr_depends_rec(e, target, depth + 1))),
        _ => false,
    }
}

/// Collects all referenced cells (expanding bounded rectangular ranges) into a sorted set.
pub fn collect_referenced_cells(expr: &Expr) -> BTreeSet<CellRefKey> {
    let mut out = BTreeSet::new();
    collect_cells_rec(expr, &mut out, 0);
    out
}

fn collect_cells_rec(expr: &Expr, out: &mut BTreeSet<CellRefKey>, depth: usize) {
    if depth > MAX_SYMBOLIC_DEPTH {
        return;
    }
    match expr {
        Expr::Cell(q, a) | Expr::SpillRef(q, a) => {
            out.insert(CellRefKey {
                sheet: q.clone(),
                addr: a.addr,
            });
        }
        Expr::Range(q, a1, a2) => {
            if let Ok(keys) = expand_range_keys(q, a1, a2) {
                for k in keys {
                    out.insert(k);
                }
            }
        }
        Expr::Paren(e)
        | Expr::ImplicitIntersect(e)
        | Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e) => collect_cells_rec(e, out, depth + 1),
        Expr::Binary(_, l, r) | Expr::RefIntersect(l, r) | Expr::DynamicRange(l, r) => {
            collect_cells_rec(l, out, depth + 1);
            collect_cells_rec(r, out, depth + 1);
        }
        Expr::Call(_, args) | Expr::RefUnion(args) => {
            for a in args {
                collect_cells_rec(a, out, depth + 1);
            }
        }
        Expr::Invoke(callee, args) => {
            collect_cells_rec(callee, out, depth + 1);
            for a in args {
                collect_cells_rec(a, out, depth + 1);
            }
        }
        Expr::ArrayLit(rows) => {
            for row in rows {
                for e in row {
                    collect_cells_rec(e, out, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// Substitutes every occurrence of `target` cell in `expr` with `replacement`.
pub fn substitute_cell(expr: &Expr, target: &CellRefKey, replacement: &Expr) -> Expr {
    let mut map = BTreeMap::new();
    map.insert(target.clone(), replacement.clone());
    substitute_cells(expr, &map)
}

/// Simultaneously substitutes every cell key present in `map` with its corresponding `Expr`.
pub fn substitute_cells(expr: &Expr, map: &BTreeMap<CellRefKey, Expr>) -> Expr {
    substitute_rec(expr, map, 0)
}

fn substitute_rec(expr: &Expr, map: &BTreeMap<CellRefKey, Expr>, depth: usize) -> Expr {
    if depth > MAX_SYMBOLIC_DEPTH {
        return expr.clone();
    }
    match expr {
        Expr::Cell(q, a) => {
            let key = CellRefKey {
                sheet: q.clone(),
                addr: a.addr,
            };
            map.get(&key).cloned().unwrap_or_else(|| expr.clone())
        }
        Expr::Paren(e) => Expr::Paren(Box::new(substitute_rec(e, map, depth + 1))),
        Expr::ImplicitIntersect(e) => {
            Expr::ImplicitIntersect(Box::new(substitute_rec(e, map, depth + 1)))
        }
        Expr::UnaryNeg(e) => Expr::UnaryNeg(Box::new(substitute_rec(e, map, depth + 1))),
        Expr::UnaryPlus(e) => Expr::UnaryPlus(Box::new(substitute_rec(e, map, depth + 1))),
        Expr::Percent(e) => Expr::Percent(Box::new(substitute_rec(e, map, depth + 1))),
        Expr::Binary(op, l, r) => Expr::Binary(
            op.clone(),
            Box::new(substitute_rec(l, map, depth + 1)),
            Box::new(substitute_rec(r, map, depth + 1)),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|a| substitute_rec(a, map, depth + 1))
                .collect(),
        ),
        Expr::Invoke(callee, args) => Expr::Invoke(
            Box::new(substitute_rec(callee, map, depth + 1)),
            args.iter()
                .map(|a| substitute_rec(a, map, depth + 1))
                .collect(),
        ),
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| substitute_rec(e, map, depth + 1))
                        .collect()
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Counts total AST nodes in `expr`.
pub fn ast_expr_size(expr: &Expr) -> usize {
    match expr {
        Expr::Paren(e)
        | Expr::ImplicitIntersect(e)
        | Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e) => 1 + ast_expr_size(e),
        Expr::Binary(_, l, r) | Expr::RefIntersect(l, r) | Expr::DynamicRange(l, r) => {
            1 + ast_expr_size(l) + ast_expr_size(r)
        }
        Expr::Call(_, args) | Expr::RefUnion(args) => {
            1 + args.iter().map(ast_expr_size).sum::<usize>()
        }
        Expr::Invoke(c, args) => {
            1 + ast_expr_size(c) + args.iter().map(ast_expr_size).sum::<usize>()
        }
        Expr::ArrayLit(rows) => {
            1 + rows
                .iter()
                .map(|r| r.iter().map(ast_expr_size).sum::<usize>())
                .sum::<usize>()
        }
        _ => 1,
    }
}

/// Standalone numeric evaluator for symbolic `Expr` trees over a cell-to-value map.
/// Supports arithmetic, comparisons, range aggregates (`SUM`, `AVERAGE`, `PRODUCT`, `MIN`, `MAX`),
/// conditionals (`IF`), and transcendental math functions.
pub fn eval_numeric_expr(
    expr: &Expr,
    values: &BTreeMap<CellRefKey, f64>,
) -> Result<f64, CalcError> {
    eval_numeric_rec(expr, values, 0)
}

fn eval_numeric_rec(
    expr: &Expr,
    values: &BTreeMap<CellRefKey, f64>,
    depth: usize,
) -> Result<f64, CalcError> {
    if depth > MAX_SYMBOLIC_DEPTH {
        return Err(CalcError::Calc);
    }
    match expr {
        Expr::Number(n) => {
            if n.is_finite() {
                Ok(*n)
            } else {
                Err(CalcError::Num)
            }
        }
        Expr::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Expr::ErrorLit(e) => Err(*e),
        Expr::Cell(q, a) => {
            let key = CellRefKey {
                sheet: q.clone(),
                addr: a.addr,
            };
            let v = values.get(&key).copied().unwrap_or(0.0);
            if v.is_finite() {
                Ok(v)
            } else {
                Err(CalcError::Num)
            }
        }
        Expr::Paren(e) | Expr::UnaryPlus(e) | Expr::ImplicitIntersect(e) => {
            eval_numeric_rec(e, values, depth + 1)
        }
        Expr::UnaryNeg(e) => Ok(-eval_numeric_rec(e, values, depth + 1)?),
        Expr::Percent(e) => Ok(eval_numeric_rec(e, values, depth + 1)? * 0.01),
        Expr::Binary(op, l, r) => {
            let lv = eval_numeric_rec(l, values, depth + 1)?;
            let rv = eval_numeric_rec(r, values, depth + 1)?;
            let res = match op {
                BinOp::Add => lv + rv,
                BinOp::Sub => lv - rv,
                BinOp::Mul => lv * rv,
                BinOp::Div => {
                    if rv == 0.0 {
                        return Err(CalcError::DivZero);
                    }
                    lv / rv
                }
                BinOp::Pow => {
                    if lv == 0.0 && rv <= 0.0 {
                        return Err(CalcError::Num);
                    }
                    lv.powf(rv)
                }
                BinOp::Eq => {
                    if (lv - rv).abs() <= 1e-14 {
                        1.0
                    } else {
                        0.0
                    }
                }
                BinOp::Ne => {
                    if (lv - rv).abs() > 1e-14 {
                        1.0
                    } else {
                        0.0
                    }
                }
                BinOp::Lt => {
                    if lv < rv {
                        1.0
                    } else {
                        0.0
                    }
                }
                BinOp::Le => {
                    if lv <= rv {
                        1.0
                    } else {
                        0.0
                    }
                }
                BinOp::Gt => {
                    if lv > rv {
                        1.0
                    } else {
                        0.0
                    }
                }
                BinOp::Ge => {
                    if lv >= rv {
                        1.0
                    } else {
                        0.0
                    }
                }
                BinOp::Concat => return Err(CalcError::Value),
            };
            if res.is_finite() {
                Ok(if res == 0.0 { 0.0 } else { res })
            } else {
                Err(CalcError::Num)
            }
        }
        Expr::Call(name, args) => eval_numeric_call(name, args, values, depth + 1),
        _ => Err(CalcError::Value),
    }
}

fn collect_numeric_args(
    args: &[Expr],
    values: &BTreeMap<CellRefKey, f64>,
    depth: usize,
) -> Result<Vec<f64>, CalcError> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(q, a1, a2) => {
                let keys = expand_range_keys(q, a1, a2).map_err(|e| e.to_calc_error())?;
                for k in keys {
                    out.push(values.get(&k).copied().unwrap_or(0.0));
                }
            }
            Expr::Omitted => {}
            other => out.push(eval_numeric_rec(other, values, depth + 1)?),
        }
    }
    Ok(out)
}

fn eval_numeric_call(
    name: &str,
    args: &[Expr],
    values: &BTreeMap<CellRefKey, f64>,
    depth: usize,
) -> Result<f64, CalcError> {
    let up = name.to_ascii_uppercase();
    let res = match up.as_str() {
        "PI" => {
            if !args.is_empty() {
                return Err(CalcError::Value);
            }
            PI
        }
        "SUM" => collect_numeric_args(args, values, depth)?.into_iter().sum(),
        "AVERAGE" => {
            let nums = collect_numeric_args(args, values, depth)?;
            if nums.is_empty() {
                return Err(CalcError::DivZero);
            }
            nums.iter().sum::<f64>() / (nums.len() as f64)
        }
        "PRODUCT" => {
            let nums = collect_numeric_args(args, values, depth)?;
            if nums.is_empty() {
                0.0
            } else {
                nums.into_iter().product()
            }
        }
        "MIN" => {
            let nums = collect_numeric_args(args, values, depth)?;
            nums.into_iter().reduce(f64::min).unwrap_or(0.0)
        }
        "MAX" => {
            let nums = collect_numeric_args(args, values, depth)?;
            nums.into_iter().reduce(f64::max).unwrap_or(0.0)
        }
        "IF" => {
            if args.len() < 2 || args.len() > 3 {
                return Err(CalcError::Value);
            }
            let cond = eval_numeric_rec(&args[0], values, depth + 1)?;
            if cond != 0.0 {
                eval_numeric_rec(&args[1], values, depth + 1)?
            } else if args.len() == 3 {
                eval_numeric_rec(&args[2], values, depth + 1)?
            } else {
                0.0
            }
        }
        "POWER" => {
            if args.len() != 2 {
                return Err(CalcError::Value);
            }
            let b = eval_numeric_rec(&args[0], values, depth + 1)?;
            let e = eval_numeric_rec(&args[1], values, depth + 1)?;
            b.powf(e)
        }
        "EXP" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.exp()
        }
        "LN" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            let v = eval_numeric_rec(&args[0], values, depth + 1)?;
            if v <= 0.0 {
                return Err(CalcError::Num);
            }
            v.ln()
        }
        "LOG10" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            let v = eval_numeric_rec(&args[0], values, depth + 1)?;
            if v <= 0.0 {
                return Err(CalcError::Num);
            }
            v.log10()
        }
        "LOG" => {
            if args.is_empty() || args.len() > 2 {
                return Err(CalcError::Value);
            }
            let v = eval_numeric_rec(&args[0], values, depth + 1)?;
            if v <= 0.0 {
                return Err(CalcError::Num);
            }
            if args.len() == 1 {
                v.log10()
            } else {
                let base = eval_numeric_rec(&args[1], values, depth + 1)?;
                if base <= 0.0 || (base - 1.0).abs() <= ZERO_TOL {
                    return Err(CalcError::Num);
                }
                v.ln() / base.ln()
            }
        }
        "SQRT" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            let v = eval_numeric_rec(&args[0], values, depth + 1)?;
            if v < 0.0 {
                return Err(CalcError::Num);
            }
            v.sqrt()
        }
        "ABS" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.abs()
        }
        "SIGN" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            let v = eval_numeric_rec(&args[0], values, depth + 1)?;
            if v > 0.0 {
                1.0
            } else if v < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
        "SIN" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.sin()
        }
        "COS" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.cos()
        }
        "TAN" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.tan()
        }
        "ASIN" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            let v = eval_numeric_rec(&args[0], values, depth + 1)?;
            if !(-1.0..=1.0).contains(&v) {
                return Err(CalcError::Num);
            }
            v.asin()
        }
        "ACOS" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            let v = eval_numeric_rec(&args[0], values, depth + 1)?;
            if !(-1.0..=1.0).contains(&v) {
                return Err(CalcError::Num);
            }
            v.acos()
        }
        "ATAN" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.atan()
        }
        "ATAN2" => {
            if args.len() != 2 {
                return Err(CalcError::Value);
            }
            // spreadsheet ATAN2(x_num, y_num) == atan2(y, x)
            let x = eval_numeric_rec(&args[0], values, depth + 1)?;
            let y = eval_numeric_rec(&args[1], values, depth + 1)?;
            if x == 0.0 && y == 0.0 {
                return Err(CalcError::DivZero);
            }
            y.atan2(x)
        }
        "SINH" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.sinh()
        }
        "COSH" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.cosh()
        }
        "TANH" => {
            if args.len() != 1 {
                return Err(CalcError::Value);
            }
            eval_numeric_rec(&args[0], values, depth + 1)?.tanh()
        }
        _ => return Err(CalcError::Name),
    };
    if res.is_finite() {
        Ok(if res == 0.0 { 0.0 } else { res })
    } else {
        Err(CalcError::Num)
    }
}

mod calculus;
mod interval;
mod interval_eval;
mod simplify;
#[cfg(test)]
mod tests;
mod units;

pub use calculus::{
    build_symbolic_gradient, build_symbolic_hessian, build_symbolic_jacobian, differentiate_expr,
    differentiate_nth, newton_raphson_solve_system, taylor_expand_1d, SolverSolution,
    SymbolicGradient, SymbolicHessian, SymbolicJacobian,
};
pub use interval::{
    next_down_f64, next_up_f64, IntervalDivOutcome, IntervalDomainOutcome, IntervalF64,
};
pub use interval_eval::{
    evaluate_expr_interval, refine_interval_subdivision, DomainIssueKind, DomainWarning,
    IntervalEvalReport,
};
pub use simplify::{
    cmp_expr_canonical, expand_expr, expr_structurally_equal, simplify_expr,
    simplify_expr_with_limit,
};
pub use units::{
    convert_value_between_units, infer_expr_unit, parse_unit_with_scale, UnitConflictKind,
    UnitDiagnostic, UnitDim, UnitInferenceReport,
};
