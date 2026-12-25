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

impl std::error::Error for SymbolicError {}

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
            // Excel ATAN2(x_num, y_num) == atan2(y, x)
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

// ============================================================================
// 2. Algebraic Canonicalizer & Simplifier (`simplify_expr`)
// ============================================================================

#[inline]
fn clean_num(n: f64) -> f64 {
    if n.abs() <= 1e-15 {
        0.0
    } else {
        n
    }
}

#[inline]
fn num_expr(n: f64) -> Expr {
    Expr::Number(clean_num(n))
}

#[inline]
fn is_num(e: &Expr, target: f64) -> bool {
    matches!(e, Expr::Number(n) if (*n - target).abs() <= ZERO_TOL)
}

#[inline]
fn as_num(e: &Expr) -> Option<f64> {
    match e {
        Expr::Number(n) if n.is_finite() => Some(*n),
        Expr::UnaryNeg(inner) => as_num(inner).map(|v| -v),
        _ => None,
    }
}

#[inline]
fn is_int_f64(x: f64) -> bool {
    x.is_finite() && (x - x.round()).abs() <= 1e-12 && x.abs() <= 1e9
}

#[inline]
fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::Binary(op, Box::new(l), Box::new(r))
}

#[inline]
fn call1(name: &str, arg: Expr) -> Expr {
    Expr::Call(name.to_owned(), vec![arg])
}

#[inline]
fn call2(name: &str, a: Expr, b: Expr) -> Expr {
    Expr::Call(name.to_owned(), vec![a, b])
}

fn expr_rank(e: &Expr) -> u8 {
    match e {
        Expr::Number(_) => 0,
        Expr::Bool(_) => 1,
        Expr::Text(_) => 2,
        Expr::Cell(_, _) => 3,
        Expr::NamedRef(_) => 4,
        Expr::Range(_, _, _) => 5,
        Expr::Call(_, _) => 6,
        Expr::Binary(BinOp::Pow, _, _) => 7,
        Expr::Binary(BinOp::Mul, _, _) => 8,
        Expr::Binary(BinOp::Div, _, _) => 9,
        Expr::Binary(BinOp::Add, _, _) => 10,
        Expr::Binary(BinOp::Sub, _, _) => 11,
        Expr::UnaryNeg(_) => 12,
        _ => 13,
    }
}

fn cmp_binop(a: &BinOp, b: &BinOp) -> Ordering {
    let tag = |op: &BinOp| -> u8 {
        match op {
            BinOp::Add => 0,
            BinOp::Sub => 1,
            BinOp::Mul => 2,
            BinOp::Div => 3,
            BinOp::Pow => 4,
            BinOp::Concat => 5,
            BinOp::Eq => 6,
            BinOp::Ne => 7,
            BinOp::Lt => 8,
            BinOp::Le => 9,
            BinOp::Gt => 10,
            BinOp::Ge => 11,
        }
    };
    tag(a).cmp(&tag(b))
}

/// Deterministic total structural ordering over `Expr` for canonical sorting of
/// commutative sums and products.
pub fn cmp_expr_canonical(a: &Expr, b: &Expr) -> Ordering {
    let ra = expr_rank(a);
    let rb = expr_rank(b);
    if ra != rb {
        return ra.cmp(&rb);
    }
    match (a, b) {
        (Expr::Number(x), Expr::Number(y)) => x.total_cmp(y),
        (Expr::Bool(x), Expr::Bool(y)) => x.cmp(y),
        (Expr::Text(x), Expr::Text(y)) => x.cmp(y),
        (Expr::NamedRef(x), Expr::NamedRef(y)) => x.cmp(y),
        (Expr::Cell(qa, aa), Expr::Cell(qb, ab)) => {
            cmp_sheet_qual(qa, qb).then_with(|| aa.addr.cmp(&ab.addr))
        }
        (Expr::Range(qa, a1, a2), Expr::Range(qb, b1, b2)) => cmp_sheet_qual(qa, qb)
            .then_with(|| a1.addr.cmp(&b1.addr))
            .then_with(|| a2.addr.cmp(&b2.addr)),
        (Expr::UnaryNeg(x), Expr::UnaryNeg(y))
        | (Expr::UnaryPlus(x), Expr::UnaryPlus(y))
        | (Expr::Paren(x), Expr::Paren(y))
        | (Expr::Percent(x), Expr::Percent(y)) => cmp_expr_canonical(x, y),
        (Expr::Binary(oa, la, ra_e), Expr::Binary(ob, lb, rb_e)) => cmp_binop(oa, ob)
            .then_with(|| cmp_expr_canonical(la, lb))
            .then_with(|| cmp_expr_canonical(ra_e, rb_e)),
        (Expr::Call(na, aa), Expr::Call(nb, ab)) => na
            .to_ascii_uppercase()
            .cmp(&nb.to_ascii_uppercase())
            .then_with(|| aa.len().cmp(&ab.len()))
            .then_with(|| {
                for (x, y) in aa.iter().zip(ab.iter()) {
                    let ord = cmp_expr_canonical(x, y);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                Ordering::Equal
            }),
        _ => Ordering::Equal,
    }
}

/// Checks structural canonical equivalence between two expressions (ignoring `$` locks).
pub fn expr_structurally_equal(a: &Expr, b: &Expr) -> bool {
    match (a, b) {
        (Expr::Number(x), Expr::Number(y)) => (x - y).abs() <= ZERO_TOL,
        (Expr::Bool(x), Expr::Bool(y)) => x == y,
        (Expr::Text(x), Expr::Text(y)) => x == y,
        (Expr::ErrorLit(x), Expr::ErrorLit(y)) => x == y,
        (Expr::Omitted, Expr::Omitted) => true,
        (Expr::NamedRef(x), Expr::NamedRef(y)) => x.eq_ignore_ascii_case(y),
        (Expr::Cell(qa, aa), Expr::Cell(qb, ab)) => sheet_qual_eq_ci(qa, qb) && aa.addr == ab.addr,
        (Expr::Range(qa, a1, a2), Expr::Range(qb, b1, b2)) => {
            sheet_qual_eq_ci(qa, qb)
                && a1.addr.row.min(a2.addr.row) == b1.addr.row.min(b2.addr.row)
                && a1.addr.row.max(a2.addr.row) == b1.addr.row.max(b2.addr.row)
                && a1.addr.col.min(a2.addr.col) == b1.addr.col.min(b2.addr.col)
                && a1.addr.col.max(a2.addr.col) == b1.addr.col.max(b2.addr.col)
        }
        (Expr::UnaryNeg(x), Expr::UnaryNeg(y))
        | (Expr::UnaryPlus(x), Expr::UnaryPlus(y))
        | (Expr::Paren(x), Expr::Paren(y))
        | (Expr::Percent(x), Expr::Percent(y)) => expr_structurally_equal(x, y),
        (Expr::Binary(oa, la, ra), Expr::Binary(ob, lb, rb)) => {
            oa == ob && expr_structurally_equal(la, lb) && expr_structurally_equal(ra, rb)
        }
        (Expr::Call(na, aa), Expr::Call(nb, ab)) => {
            na.eq_ignore_ascii_case(nb)
                && aa.len() == ab.len()
                && aa
                    .iter()
                    .zip(ab.iter())
                    .all(|(x, y)| expr_structurally_equal(x, y))
        }
        _ => a == b,
    }
}

/// Simplifies and canonicalizes an `Expr` to a fixed point (bounded to 12 passes).
/// Performs constant folding, identity/zero laws, power folding, transcendental reductions,
/// and associative/commutative term & factor collection.
pub fn simplify_expr(expr: &Expr) -> Expr {
    simplify_expr_with_limit(expr, 12)
}

/// Simplifies an `Expr` running up to `max_passes` bottom-up canonicalization passes.
pub fn simplify_expr_with_limit(expr: &Expr, max_passes: usize) -> Expr {
    let mut curr = expr.clone();
    for _ in 0..max_passes.max(1) {
        let next = simplify_once(&curr, 0);
        if expr_structurally_equal(&curr, &next) {
            return next;
        }
        curr = next;
    }
    curr
}

fn simplify_once(expr: &Expr, depth: usize) -> Expr {
    if depth > MAX_SYMBOLIC_DEPTH {
        return expr.clone();
    }
    match expr {
        Expr::Number(n) => num_expr(*n),
        Expr::Paren(inner) | Expr::UnaryPlus(inner) => simplify_once(inner, depth + 1),
        Expr::Percent(inner) => {
            let s = simplify_once(inner, depth + 1);
            if let Some(v) = as_num(&s) {
                num_expr(v * 0.01)
            } else {
                simplify_mul_div(&bin(BinOp::Mul, num_expr(0.01), s))
            }
        }
        Expr::UnaryNeg(inner) => {
            let s = simplify_once(inner, depth + 1);
            negate_expr(s)
        }
        Expr::Binary(op, l, r) => {
            let sl = simplify_once(l, depth + 1);
            let sr = simplify_once(r, depth + 1);
            match op {
                BinOp::Add | BinOp::Sub => simplify_add_sub(&bin(op.clone(), sl, sr)),
                BinOp::Mul | BinOp::Div => simplify_mul_div(&bin(op.clone(), sl, sr)),
                BinOp::Pow => simplify_pow(sl, sr),
                _ => simplify_other_binary(op, sl, sr),
            }
        }
        Expr::Call(name, args) => {
            let s_args: Vec<Expr> = args.iter().map(|a| simplify_once(a, depth + 1)).collect();
            simplify_call(name, s_args)
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| r.iter().map(|e| simplify_once(e, depth + 1)).collect())
                .collect(),
        ),
        other => other.clone(),
    }
}

fn negate_expr(e: Expr) -> Expr {
    match e {
        Expr::Number(n) => num_expr(-n),
        Expr::UnaryNeg(inner) => *inner,
        Expr::Binary(BinOp::Mul, l, r) => {
            if let Some(c) = as_num(&l) {
                simplify_mul_div(&bin(BinOp::Mul, num_expr(-c), *r))
            } else if let Some(c) = as_num(&r) {
                simplify_mul_div(&bin(BinOp::Mul, num_expr(-c), *l))
            } else {
                Expr::UnaryNeg(Box::new(bin(BinOp::Mul, *l, *r)))
            }
        }
        Expr::Binary(BinOp::Sub, l, r) => bin(BinOp::Sub, *r, *l),
        other => Expr::UnaryNeg(Box::new(other)),
    }
}

/// Splits a multiplicative expression into `(numeric_coeff, remaining_term)` for additive
/// like-term collection (e.g. `3 * A1 -> (3.0, A1)`, `-A1 -> (-1.0, A1)`).
fn split_coeff_and_base(e: &Expr) -> (f64, Option<Expr>) {
    match e {
        Expr::Number(n) => (*n, None),
        Expr::UnaryNeg(inner) => {
            let (c, base) = split_coeff_and_base(inner);
            (-c, base)
        }
        Expr::Binary(BinOp::Mul, l, r) => {
            if let Some(c) = as_num(l) {
                let (c2, base) = split_coeff_and_base(r);
                (c * c2, base)
            } else if let Some(c) = as_num(r) {
                let (c2, base) = split_coeff_and_base(l);
                (c * c2, base)
            } else {
                (1.0, Some(e.clone()))
            }
        }
        Expr::Binary(BinOp::Div, l, r) => {
            if let Some(d) = as_num(r) {
                if d.abs() > ZERO_TOL {
                    let (c, base) = split_coeff_and_base(l);
                    return (c / d, base);
                }
            }
            (1.0, Some(e.clone()))
        }
        other => (1.0, Some(other.clone())),
    }
}

fn flatten_additive(e: &Expr, sign: f64, const_acc: &mut f64, terms: &mut Vec<(f64, Expr)>) {
    match e {
        Expr::Number(n) => *const_acc += sign * (*n),
        Expr::UnaryNeg(inner) => flatten_additive(inner, -sign, const_acc, terms),
        Expr::UnaryPlus(inner) | Expr::Paren(inner) => {
            flatten_additive(inner, sign, const_acc, terms)
        }
        Expr::Binary(BinOp::Add, l, r) => {
            flatten_additive(l, sign, const_acc, terms);
            flatten_additive(r, sign, const_acc, terms);
        }
        Expr::Binary(BinOp::Sub, l, r) => {
            flatten_additive(l, sign, const_acc, terms);
            flatten_additive(r, -sign, const_acc, terms);
        }
        other => {
            let (c, base_opt) = split_coeff_and_base(other);
            let scaled = sign * c;
            match base_opt {
                None => *const_acc += scaled,
                Some(base) => {
                    if scaled.abs() > ZERO_TOL {
                        terms.push((scaled, base));
                    }
                }
            }
        }
    }
}

/// Flattens nested sums/differences, collects identical symbolic terms, folds numeric
/// constants, sorts canonically, and rebuilds a minimal AST.
fn simplify_add_sub(expr: &Expr) -> Expr {
    let mut const_acc = 0.0;
    let mut raw_terms: Vec<(f64, Expr)> = Vec::new();
    flatten_additive(expr, 1.0, &mut const_acc, &mut raw_terms);

    // Combine like bases by structural equality
    let mut merged: Vec<(f64, Expr)> = Vec::new();
    for (c, base) in raw_terms {
        if let Some(slot) = merged
            .iter_mut()
            .find(|(_, existing)| expr_structurally_equal(existing, &base))
        {
            slot.0 += c;
        } else {
            merged.push((c, base));
        }
    }
    merged.retain(|(c, _)| c.abs() > ZERO_TOL);
    merged.sort_by(|a, b| cmp_expr_canonical(&a.1, &b.1));

    const_acc = clean_num(const_acc);

    // Build ordered signed terms (variables first, trailing constant last if non-zero)
    let mut signed_items: Vec<(bool, Expr)> = Vec::with_capacity(merged.len() + 1);
    for (c, base) in merged {
        let is_neg = c < 0.0;
        let abs_c = c.abs();
        let mag_expr = if (abs_c - 1.0).abs() <= ZERO_TOL {
            base
        } else {
            bin(BinOp::Mul, num_expr(abs_c), base)
        };
        signed_items.push((is_neg, mag_expr));
    }
    if const_acc.abs() > ZERO_TOL {
        signed_items.push((const_acc < 0.0, num_expr(const_acc.abs())));
    }

    if signed_items.is_empty() {
        return num_expr(0.0);
    }

    // Prefer a leading positive term if one exists so `B1 - A1` doesn't render as `-A1 + B1`
    if signed_items[0].0 {
        if let Some(pos_idx) = signed_items.iter().position(|(neg, _)| !*neg) {
            let item = signed_items.remove(pos_idx);
            signed_items.insert(0, item);
        }
    }

    let mut iter = signed_items.into_iter();
    let Some((first_neg, first_expr)) = iter.next() else {
        return num_expr(0.0);
    };
    let mut acc = if first_neg {
        negate_expr(first_expr)
    } else {
        first_expr
    };
    for (is_neg, item) in iter {
        if is_neg {
            acc = bin(BinOp::Sub, acc, item);
        } else {
            acc = bin(BinOp::Add, acc, item);
        }
    }
    acc
}

fn flatten_multiplicative(
    e: &Expr,
    exp_sign: f64,
    num_coeff: &mut f64,
    zero_hit: &mut bool,
    div_zero_hit: &mut bool,
    factors: &mut Vec<(Expr, Expr)>,
) {
    if *div_zero_hit {
        return;
    }
    match e {
        Expr::Number(n) => {
            if exp_sign > 0.0 {
                if n.abs() <= ZERO_TOL {
                    *zero_hit = true;
                } else {
                    *num_coeff *= *n;
                }
            } else if n.abs() <= ZERO_TOL {
                *div_zero_hit = true;
            } else {
                *num_coeff /= *n;
            }
        }
        Expr::UnaryNeg(inner) => {
            *num_coeff = -*num_coeff;
            flatten_multiplicative(inner, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::UnaryPlus(inner) | Expr::Paren(inner) => {
            flatten_multiplicative(inner, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::Binary(BinOp::Mul, l, r) => {
            flatten_multiplicative(l, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
            flatten_multiplicative(r, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::Binary(BinOp::Div, l, r) => {
            flatten_multiplicative(l, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
            flatten_multiplicative(r, -exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::Binary(BinOp::Pow, base, exp) => {
            let signed_exp = if exp_sign > 0.0 {
                (**exp).clone()
            } else {
                negate_expr((**exp).clone())
            };
            factors.push(((**base).clone(), signed_exp));
        }
        other => {
            factors.push((other.clone(), num_expr(exp_sign)));
        }
    }
}

/// Flattens nested products/quotients/powers, collects powers of identical bases,
/// cancels common numerator/denominator factors, folds constants, and rebuilds minimal AST.
fn simplify_mul_div(expr: &Expr) -> Expr {
    let mut num_coeff = 1.0;
    let mut zero_hit = false;
    let mut div_zero_hit = false;
    let mut raw_factors: Vec<(Expr, Expr)> = Vec::new();
    flatten_multiplicative(
        expr,
        1.0,
        &mut num_coeff,
        &mut zero_hit,
        &mut div_zero_hit,
        &mut raw_factors,
    );

    if div_zero_hit {
        return expr.clone();
    }
    if zero_hit || num_coeff.abs() <= ZERO_TOL {
        return num_expr(0.0);
    }

    // Merge identical bases by adding their exponents
    let mut merged: Vec<(Expr, Expr)> = Vec::new();
    for (base, exp) in raw_factors {
        if let Some(slot) = merged
            .iter_mut()
            .find(|(existing_base, _)| expr_structurally_equal(existing_base, &base))
        {
            let combined = simplify_add_sub(&bin(BinOp::Add, slot.1.clone(), exp));
            slot.1 = combined;
        } else {
            merged.push((base, exp));
        }
    }

    // Separate numerator (positive/symbolic exponent) vs denominator (negative constant exponent)
    let mut num_factors: Vec<Expr> = Vec::new();
    let mut den_factors: Vec<Expr> = Vec::new();

    for (base, exp) in merged {
        if is_num(&exp, 0.0) {
            continue;
        }
        if let Some(e_num) = as_num(&exp) {
            if e_num < 0.0 {
                let pos = -e_num;
                let term = if (pos - 1.0).abs() <= ZERO_TOL {
                    base
                } else {
                    simplify_pow(base, num_expr(pos))
                };
                den_factors.push(term);
            } else {
                let term = if (e_num - 1.0).abs() <= ZERO_TOL {
                    base
                } else {
                    simplify_pow(base, num_expr(e_num))
                };
                num_factors.push(term);
            }
        } else {
            num_factors.push(simplify_pow(base, exp));
        }
    }

    num_factors.sort_by(cmp_expr_canonical);
    den_factors.sort_by(cmp_expr_canonical);

    let is_neg = num_coeff < 0.0;
    let abs_c = clean_num(num_coeff.abs());

    // Build numerator product
    let mut num_opt: Option<Expr> = None;
    if (abs_c - 1.0).abs() > ZERO_TOL || num_factors.is_empty() {
        num_opt = Some(num_expr(abs_c));
    }
    for f in num_factors {
        num_opt = Some(match num_opt {
            None => f,
            Some(acc) => bin(BinOp::Mul, acc, f),
        });
    }
    let numerator = num_opt.unwrap_or_else(|| num_expr(1.0));

    let combined = if den_factors.is_empty() {
        numerator
    } else {
        let mut den_iter = den_factors.into_iter();
        let mut den = den_iter.next().unwrap_or_else(|| num_expr(1.0));
        for f in den_iter {
            den = bin(BinOp::Mul, den, f);
        }
        bin(BinOp::Div, numerator, den)
    };

    if is_neg {
        negate_expr(combined)
    } else {
        combined
    }
}

/// Simplifies `base ^ exp` using power identity laws, constant folding, and nested power folding.
fn simplify_pow(base: Expr, exp: Expr) -> Expr {
    if is_num(&exp, 0.0) {
        return num_expr(1.0);
    }
    if is_num(&exp, 1.0) {
        return base;
    }
    if is_num(&base, 1.0) {
        return num_expr(1.0);
    }
    if let (Some(b), Some(e)) = (as_num(&base), as_num(&exp)) {
        if !(b == 0.0 && e <= 0.0) {
            let val = b.powf(e);
            if val.is_finite() {
                return num_expr(val);
            }
        }
    }
    if is_num(&base, 0.0) {
        if let Some(e) = as_num(&exp) {
            if e > 0.0 {
                return num_expr(0.0);
            }
        }
    }
    // Fold (a ^ b) ^ c -> a ^ (b * c) when c is an integer (preserves domain/sign semantics)
    if let Expr::Binary(BinOp::Pow, inner_b, inner_e) = &base {
        if let Some(c) = as_num(&exp) {
            if is_int_f64(c) {
                let prod_exp = simplify_mul_div(&bin(BinOp::Mul, (**inner_e).clone(), num_expr(c)));
                return simplify_pow((**inner_b).clone(), prod_exp);
            }
        }
    }
    // SQRT(x) ^ 2 -> x
    if is_num(&exp, 2.0) {
        if let Expr::Call(name, args) = &base {
            if name.eq_ignore_ascii_case("SQRT") && args.len() == 1 {
                return args[0].clone();
            }
        }
    }
    // (-x) ^ (2k) -> x ^ (2k)
    if let Expr::UnaryNeg(inner) = &base {
        if let Some(e) = as_num(&exp) {
            if is_int_f64(e) && (e.round() as i64) % 2 == 0 {
                return simplify_pow((**inner).clone(), exp);
            }
        }
    }
    bin(BinOp::Pow, base, exp)
}

fn simplify_other_binary(op: &BinOp, l: Expr, r: Expr) -> Expr {
    if let (Some(a), Some(b)) = (as_num(&l), as_num(&r)) {
        match op {
            BinOp::Eq => return Expr::Bool((a - b).abs() <= ZERO_TOL),
            BinOp::Ne => return Expr::Bool((a - b).abs() > ZERO_TOL),
            BinOp::Lt => return Expr::Bool(a < b),
            BinOp::Le => return Expr::Bool(a <= b),
            BinOp::Gt => return Expr::Bool(a > b),
            BinOp::Ge => return Expr::Bool(a >= b),
            _ => {}
        }
    }
    bin(op.clone(), l, r)
}

fn simplify_call(name: &str, args: Vec<Expr>) -> Expr {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "POWER" if args.len() == 2 => simplify_pow(args[0].clone(), args[1].clone()),
        "EXP" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.exp();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::Call(inner_fn, inner_args) = &args[0] {
                if inner_fn.eq_ignore_ascii_case("LN") && inner_args.len() == 1 {
                    return inner_args[0].clone();
                }
            }
            call1("EXP", args[0].clone())
        }
        "LN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x > 0.0 {
                    return num_expr(x.ln());
                }
            }
            if let Expr::Call(inner_fn, inner_args) = &args[0] {
                if inner_fn.eq_ignore_ascii_case("EXP") && inner_args.len() == 1 {
                    return inner_args[0].clone();
                }
            }
            call1("LN", args[0].clone())
        }
        "LOG10" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x > 0.0 {
                    return num_expr(x.log10());
                }
            }
            call1("LOG10", args[0].clone())
        }
        "LOG" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x > 0.0 {
                    return num_expr(x.log10());
                }
            }
            call1("LOG", args[0].clone())
        }
        "LOG" if args.len() == 2 => {
            if let (Some(x), Some(b)) = (as_num(&args[0]), as_num(&args[1])) {
                if x > 0.0 && b > 0.0 && (b - 1.0).abs() > ZERO_TOL {
                    return num_expr(x.ln() / b.ln());
                }
            }
            if is_num(&args[0], 1.0) {
                return num_expr(0.0);
            }
            if expr_structurally_equal(&args[0], &args[1]) {
                return num_expr(1.0);
            }
            call2("LOG", args[0].clone(), args[1].clone())
        }
        "SQRT" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x >= 0.0 {
                    return num_expr(x.sqrt());
                }
            }
            if let Expr::Binary(BinOp::Pow, b, e) = &args[0] {
                if is_num(e, 2.0) {
                    return call1("ABS", (**b).clone());
                }
            }
            call1("SQRT", args[0].clone())
        }
        "ABS" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.abs());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return call1("ABS", (**inner).clone());
            }
            if let Expr::Call(inner_fn, _) = &args[0] {
                if inner_fn.eq_ignore_ascii_case("ABS") {
                    return args[0].clone();
                }
            }
            call1("ABS", args[0].clone())
        }
        "SIGN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(if x > 0.0 {
                    1.0
                } else if x < 0.0 {
                    -1.0
                } else {
                    0.0
                });
            }
            call1("SIGN", args[0].clone())
        }
        "SIN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.sin());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("SIN", (**inner).clone()));
            }
            call1("SIN", args[0].clone())
        }
        "COS" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.cos());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return call1("COS", (**inner).clone());
            }
            call1("COS", args[0].clone())
        }
        "TAN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.tan();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("TAN", (**inner).clone()));
            }
            call1("TAN", args[0].clone())
        }
        "ASIN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if (-1.0..=1.0).contains(&x) {
                    return num_expr(x.asin());
                }
            }
            call1("ASIN", args[0].clone())
        }
        "ACOS" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if (-1.0..=1.0).contains(&x) {
                    return num_expr(x.acos());
                }
            }
            call1("ACOS", args[0].clone())
        }
        "ATAN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.atan());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("ATAN", (**inner).clone()));
            }
            call1("ATAN", args[0].clone())
        }
        "SINH" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.sinh();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("SINH", (**inner).clone()));
            }
            call1("SINH", args[0].clone())
        }
        "COSH" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.cosh();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return call1("COSH", (**inner).clone());
            }
            call1("COSH", args[0].clone())
        }
        "TANH" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.tanh());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("TANH", (**inner).clone()));
            }
            call1("TANH", args[0].clone())
        }
        "SUM" => {
            let has_range = args.iter().any(|a| {
                matches!(
                    a,
                    Expr::Range(_, _, _)
                        | Expr::FullColRange(_, _, _)
                        | Expr::FullRowRange(_, _, _)
                )
            });
            if !has_range && !args.is_empty() {
                let mut acc = args[0].clone();
                for a in &args[1..] {
                    acc = bin(BinOp::Add, acc, a.clone());
                }
                return simplify_add_sub(&acc);
            }
            Expr::Call(up, args)
        }
        "AVERAGE" => {
            let has_range = args.iter().any(|a| {
                matches!(
                    a,
                    Expr::Range(_, _, _)
                        | Expr::FullColRange(_, _, _)
                        | Expr::FullRowRange(_, _, _)
                )
            });
            if !has_range && !args.is_empty() {
                let mut acc = args[0].clone();
                for a in &args[1..] {
                    acc = bin(BinOp::Add, acc, a.clone());
                }
                let sum_s = simplify_add_sub(&acc);
                return simplify_mul_div(&bin(BinOp::Div, sum_s, num_expr(args.len() as f64)));
            }
            Expr::Call(up, args)
        }
        _ => Expr::Call(name.to_owned(), args),
    }
}

/// Distributes products and small positive integer powers over sums, then simplifies.
pub fn expand_expr(expr: &Expr) -> Expr {
    let expanded = expand_rec(expr, 0);
    simplify_expr(&expanded)
}

fn expand_rec(expr: &Expr, depth: usize) -> Expr {
    if depth > MAX_SYMBOLIC_DEPTH / 2 {
        return expr.clone();
    }
    match expr {
        Expr::Paren(e) | Expr::UnaryPlus(e) => expand_rec(e, depth + 1),
        Expr::UnaryNeg(e) => negate_expr(expand_rec(e, depth + 1)),
        Expr::Binary(BinOp::Add, l, r) => bin(
            BinOp::Add,
            expand_rec(l, depth + 1),
            expand_rec(r, depth + 1),
        ),
        Expr::Binary(BinOp::Sub, l, r) => bin(
            BinOp::Sub,
            expand_rec(l, depth + 1),
            expand_rec(r, depth + 1),
        ),
        Expr::Binary(BinOp::Mul, l, r) => {
            let el = expand_rec(l, depth + 1);
            let er = expand_rec(r, depth + 1);
            distribute_mul(&el, &er, depth + 1)
        }
        Expr::Binary(BinOp::Pow, base, exp) => {
            let eb = expand_rec(base, depth + 1);
            let ee = expand_rec(exp, depth + 1);
            if let Some(n) = as_num(&ee) {
                if is_int_f64(n) && (2.0..=8.0).contains(&n) {
                    let k = n.round() as usize;
                    let mut acc = eb.clone();
                    for _ in 1..k {
                        acc = distribute_mul(&acc, &eb, depth + 1);
                    }
                    return acc;
                }
            }
            bin(BinOp::Pow, eb, ee)
        }
        other => other.clone(),
    }
}

fn distribute_mul(l: &Expr, r: &Expr, depth: usize) -> Expr {
    if depth > MAX_SYMBOLIC_DEPTH / 2 {
        return bin(BinOp::Mul, l.clone(), r.clone());
    }
    match (l, r) {
        (Expr::Binary(BinOp::Add, a, b), _) => bin(
            BinOp::Add,
            distribute_mul(a, r, depth + 1),
            distribute_mul(b, r, depth + 1),
        ),
        (Expr::Binary(BinOp::Sub, a, b), _) => bin(
            BinOp::Sub,
            distribute_mul(a, r, depth + 1),
            distribute_mul(b, r, depth + 1),
        ),
        (_, Expr::Binary(BinOp::Add, a, b)) => bin(
            BinOp::Add,
            distribute_mul(l, a, depth + 1),
            distribute_mul(l, b, depth + 1),
        ),
        (_, Expr::Binary(BinOp::Sub, a, b)) => bin(
            BinOp::Sub,
            distribute_mul(l, a, depth + 1),
            distribute_mul(l, b, depth + 1),
        ),
        _ => bin(BinOp::Mul, l.clone(), r.clone()),
    }
}

// ============================================================================
// 3. Exact Symbolic Differentiation (`differentiate_expr`, `differentiate_nth`)
// ============================================================================

/// Computes the exact simplified symbolic partial derivative `d(expr) / d(wrt_cell)`.
/// Supports arithmetic operators (`+ - * / ^`), unary `+ - %`, `EXP`, `LN`, `LOG`, `LOG10`,
/// `SQRT`, `SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`, `ATAN2`, `SINH`, `COSH`, `TANH`,
/// `ABS`, `POWER`, `SUM` (including rectangular ranges), `AVERAGE`, `PRODUCT`, and `PI`.
pub fn differentiate_expr(expr: &Expr, wrt_cell: &CellRefKey) -> Result<Expr, SymbolicError> {
    let raw = diff_rec(expr, wrt_cell, 0)?;
    Ok(simplify_expr(&raw))
}

/// Computes the `order`-th repeated symbolic derivative `d^order(expr) / d(wrt_cell)^order`.
pub fn differentiate_nth(
    expr: &Expr,
    wrt_cell: &CellRefKey,
    order: usize,
) -> Result<Expr, SymbolicError> {
    let mut curr = simplify_expr(expr);
    for _ in 0..order {
        curr = differentiate_expr(&curr, wrt_cell)?;
        if is_num(&curr, 0.0) {
            return Ok(num_expr(0.0));
        }
    }
    Ok(curr)
}

fn diff_rec(expr: &Expr, wrt: &CellRefKey, depth: usize) -> Result<Expr, SymbolicError> {
    if depth > MAX_SYMBOLIC_DEPTH {
        return Err(SymbolicError::DepthLimitExceeded);
    }
    // Fast constant shortcut: if expr does not reference wrt anywhere, derivative is 0
    if !expr_depends_on_cell(expr, wrt) {
        return match expr {
            Expr::ErrorLit(e) => Err(SymbolicError::Calc(*e)),
            Expr::Text(_) => Err(SymbolicError::UnsupportedExpression(
                "text literal is not differentiable".to_owned(),
            )),
            _ => Ok(num_expr(0.0)),
        };
    }

    match expr {
        Expr::Number(_) => Ok(num_expr(0.0)),
        Expr::ErrorLit(e) => Err(SymbolicError::Calc(*e)),
        Expr::Cell(q, a) => {
            if wrt.matches_cell(q, a) {
                Ok(num_expr(1.0))
            } else {
                Ok(num_expr(0.0))
            }
        }
        Expr::Paren(inner) | Expr::UnaryPlus(inner) | Expr::ImplicitIntersect(inner) => {
            diff_rec(inner, wrt, depth + 1)
        }
        Expr::UnaryNeg(inner) => Ok(negate_expr(diff_rec(inner, wrt, depth + 1)?)),
        Expr::Percent(inner) => {
            let du = diff_rec(inner, wrt, depth + 1)?;
            Ok(bin(BinOp::Mul, num_expr(0.01), du))
        }
        Expr::Binary(op, l, r) => diff_binary(op, l, r, wrt, depth + 1),
        Expr::Call(name, args) => diff_call(name, args, wrt, depth + 1),
        other => Err(SymbolicError::UnsupportedExpression(format!("{:?}", other))),
    }
}

fn diff_binary(
    op: &BinOp,
    l: &Expr,
    r: &Expr,
    wrt: &CellRefKey,
    depth: usize,
) -> Result<Expr, SymbolicError> {
    match op {
        BinOp::Add => {
            let dl = diff_rec(l, wrt, depth)?;
            let dr = diff_rec(r, wrt, depth)?;
            Ok(bin(BinOp::Add, dl, dr))
        }
        BinOp::Sub => {
            let dl = diff_rec(l, wrt, depth)?;
            let dr = diff_rec(r, wrt, depth)?;
            Ok(bin(BinOp::Sub, dl, dr))
        }
        BinOp::Mul => {
            // Product rule: (u * v)' = u' * v + u * v'
            let dl = diff_rec(l, wrt, depth)?;
            let dr = diff_rec(r, wrt, depth)?;
            Ok(bin(
                BinOp::Add,
                bin(BinOp::Mul, dl, r.clone()),
                bin(BinOp::Mul, l.clone(), dr),
            ))
        }
        BinOp::Div => {
            // Quotient rule: (u / v)' = (u' * v - u * v') / v^2
            let dl = diff_rec(l, wrt, depth)?;
            let dr = diff_rec(r, wrt, depth)?;
            if is_num(&dr, 0.0) {
                return Ok(bin(BinOp::Div, dl, r.clone()));
            }
            let num = bin(
                BinOp::Sub,
                bin(BinOp::Mul, dl, r.clone()),
                bin(BinOp::Mul, l.clone(), dr),
            );
            let den = bin(BinOp::Pow, r.clone(), num_expr(2.0));
            Ok(bin(BinOp::Div, num, den))
        }
        BinOp::Pow => diff_power(l, r, wrt, depth),
        _ => Err(SymbolicError::UnsupportedExpression(format!(
            "non-differentiable binary operator {:?}",
            op
        ))),
    }
}

/// Differentiates `u ^ v` with specialized fast paths for constant exponent and constant base,
/// falling back to the general logarithmic derivative `u^v * (v' * LN(u) + v * u' / u)`.
fn diff_power(u: &Expr, v: &Expr, wrt: &CellRefKey, depth: usize) -> Result<Expr, SymbolicError> {
    let u_dep = expr_depends_on_cell(u, wrt);
    let v_dep = expr_depends_on_cell(v, wrt);

    if !u_dep && !v_dep {
        return Ok(num_expr(0.0));
    }

    if u_dep && !v_dep {
        // Power rule with constant exponent v: v * u^(v - 1) * u'
        let du = diff_rec(u, wrt, depth)?;
        if let Some(c) = as_num(v) {
            if c.abs() <= ZERO_TOL {
                return Ok(num_expr(0.0));
            }
            if (c - 1.0).abs() <= ZERO_TOL {
                return Ok(du);
            }
            let pow_part = bin(BinOp::Pow, u.clone(), num_expr(c - 1.0));
            return Ok(bin(BinOp::Mul, bin(BinOp::Mul, num_expr(c), pow_part), du));
        }
        let exp_minus_one = bin(BinOp::Sub, v.clone(), num_expr(1.0));
        let pow_part = bin(BinOp::Pow, u.clone(), exp_minus_one);
        return Ok(bin(BinOp::Mul, bin(BinOp::Mul, v.clone(), pow_part), du));
    }

    if !u_dep && v_dep {
        // Exponential rule with constant base u: u^v * LN(u) * v'
        let dv = diff_rec(v, wrt, depth)?;
        let ln_u = if let Some(b) = as_num(u) {
            if (b - E).abs() <= 1e-12 {
                num_expr(1.0)
            } else if b > 0.0 {
                num_expr(b.ln())
            } else {
                call1("LN", u.clone())
            }
        } else {
            call1("LN", u.clone())
        };
        let u_pow_v = bin(BinOp::Pow, u.clone(), v.clone());
        return Ok(bin(BinOp::Mul, bin(BinOp::Mul, u_pow_v, ln_u), dv));
    }

    // General u(x)^v(x): u^v * (v' * LN(u) + v * u' / u)
    let du = diff_rec(u, wrt, depth)?;
    let dv = diff_rec(v, wrt, depth)?;
    let u_pow_v = bin(BinOp::Pow, u.clone(), v.clone());
    let term1 = bin(BinOp::Mul, dv, call1("LN", u.clone()));
    let term2 = bin(BinOp::Div, bin(BinOp::Mul, v.clone(), du), u.clone());
    Ok(bin(BinOp::Mul, u_pow_v, bin(BinOp::Add, term1, term2)))
}

fn require_arity(func: &str, args: &[Expr], expected: usize) -> Result<(), SymbolicError> {
    if args.len() != expected {
        Err(SymbolicError::InvalidArity {
            func: func.to_owned(),
            expected: expected.to_string(),
            got: args.len(),
        })
    } else {
        Ok(())
    }
}

fn diff_call(
    name: &str,
    args: &[Expr],
    wrt: &CellRefKey,
    depth: usize,
) -> Result<Expr, SymbolicError> {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "PI" => Ok(num_expr(0.0)),
        "POWER" => {
            require_arity("POWER", args, 2)?;
            diff_power(&args[0], &args[1], wrt, depth)
        }
        "EXP" => {
            require_arity("EXP", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(BinOp::Mul, call1("EXP", u.clone()), du))
        }
        "LN" => {
            require_arity("LN", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(BinOp::Div, du, u.clone()))
        }
        "LOG10" => {
            require_arity("LOG10", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(
                BinOp::Div,
                du,
                bin(BinOp::Mul, u.clone(), num_expr(LN_10)),
            ))
        }
        "LOG" => {
            if args.is_empty() || args.len() > 2 {
                return Err(SymbolicError::InvalidArity {
                    func: "LOG".to_owned(),
                    expected: "1 or 2".to_owned(),
                    got: args.len(),
                });
            }
            let u = &args[0];
            if args.len() == 1 {
                let du = diff_rec(u, wrt, depth)?;
                return Ok(bin(
                    BinOp::Div,
                    du,
                    bin(BinOp::Mul, u.clone(), num_expr(LN_10)),
                ));
            }
            let b = &args[1];
            // LOG(u, b) = LN(u) / LN(b)
            let quotient = bin(BinOp::Div, call1("LN", u.clone()), call1("LN", b.clone()));
            diff_rec(&quotient, wrt, depth)
        }
        "SQRT" => {
            require_arity("SQRT", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(
                BinOp::Div,
                du,
                bin(BinOp::Mul, num_expr(2.0), call1("SQRT", u.clone())),
            ))
        }
        "SIN" => {
            require_arity("SIN", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(BinOp::Mul, call1("COS", u.clone()), du))
        }
        "COS" => {
            require_arity("COS", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(BinOp::Mul, negate_expr(call1("SIN", u.clone())), du))
        }
        "TAN" => {
            require_arity("TAN", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            let cos2 = bin(BinOp::Pow, call1("COS", u.clone()), num_expr(2.0));
            Ok(bin(BinOp::Div, du, cos2))
        }
        "ASIN" => {
            require_arity("ASIN", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            let denom = call1(
                "SQRT",
                bin(
                    BinOp::Sub,
                    num_expr(1.0),
                    bin(BinOp::Pow, u.clone(), num_expr(2.0)),
                ),
            );
            Ok(bin(BinOp::Div, du, denom))
        }
        "ACOS" => {
            require_arity("ACOS", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            let denom = call1(
                "SQRT",
                bin(
                    BinOp::Sub,
                    num_expr(1.0),
                    bin(BinOp::Pow, u.clone(), num_expr(2.0)),
                ),
            );
            Ok(negate_expr(bin(BinOp::Div, du, denom)))
        }
        "ATAN" => {
            require_arity("ATAN", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            let denom = bin(
                BinOp::Add,
                num_expr(1.0),
                bin(BinOp::Pow, u.clone(), num_expr(2.0)),
            );
            Ok(bin(BinOp::Div, du, denom))
        }
        "ATAN2" => {
            // Excel ATAN2(x, y) == atan2(y, x); d/dt atan2(y, x) = (x * y' - y * x') / (x^2 + y^2)
            require_arity("ATAN2", args, 2)?;
            let x = &args[0];
            let y = &args[1];
            let dx = diff_rec(x, wrt, depth)?;
            let dy = diff_rec(y, wrt, depth)?;
            let num = bin(
                BinOp::Sub,
                bin(BinOp::Mul, x.clone(), dy),
                bin(BinOp::Mul, y.clone(), dx),
            );
            let den = bin(
                BinOp::Add,
                bin(BinOp::Pow, x.clone(), num_expr(2.0)),
                bin(BinOp::Pow, y.clone(), num_expr(2.0)),
            );
            Ok(bin(BinOp::Div, num, den))
        }
        "SINH" => {
            require_arity("SINH", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(BinOp::Mul, call1("COSH", u.clone()), du))
        }
        "COSH" => {
            require_arity("COSH", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            Ok(bin(BinOp::Mul, call1("SINH", u.clone()), du))
        }
        "TANH" => {
            require_arity("TANH", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            let cosh2 = bin(BinOp::Pow, call1("COSH", u.clone()), num_expr(2.0));
            Ok(bin(BinOp::Div, du, cosh2))
        }
        "ABS" => {
            require_arity("ABS", args, 1)?;
            let u = &args[0];
            let du = diff_rec(u, wrt, depth)?;
            // Piecewise smooth derivative: SIGN(u) * u' (equals u / ABS(u) * u' for u != 0)
            Ok(bin(BinOp::Mul, call1("SIGN", u.clone()), du))
        }
        "SUM" => {
            let mut sum_acc = num_expr(0.0);
            for arg in args {
                let d_arg = match arg {
                    Expr::Range(q, a1, a2) => {
                        if wrt.in_range(q, a1, a2) {
                            num_expr(1.0)
                        } else {
                            num_expr(0.0)
                        }
                    }
                    Expr::Omitted => num_expr(0.0),
                    other => diff_rec(other, wrt, depth)?,
                };
                sum_acc = bin(BinOp::Add, sum_acc, d_arg);
            }
            Ok(sum_acc)
        }
        "AVERAGE" => {
            let mut sum_d = num_expr(0.0);
            let mut total_count = 0usize;
            for arg in args {
                match arg {
                    Expr::Range(q, a1, a2) => {
                        let cnt = range_cell_count(a1, a2);
                        total_count = total_count.saturating_add(cnt);
                        if wrt.in_range(q, a1, a2) {
                            sum_d = bin(BinOp::Add, sum_d, num_expr(1.0));
                        }
                    }
                    Expr::Omitted => {}
                    other => {
                        total_count = total_count.saturating_add(1);
                        let d_arg = diff_rec(other, wrt, depth)?;
                        sum_d = bin(BinOp::Add, sum_d, d_arg);
                    }
                }
            }
            if total_count == 0 {
                return Err(SymbolicError::Calc(CalcError::DivZero));
            }
            Ok(bin(BinOp::Div, sum_d, num_expr(total_count as f64)))
        }
        "PRODUCT" => {
            let mut factors: Vec<Expr> = Vec::new();
            for arg in args {
                match arg {
                    Expr::Range(q, a1, a2) => {
                        let keys = expand_range_keys(q, a1, a2)?;
                        for k in keys {
                            factors.push(k.to_expr());
                        }
                    }
                    Expr::Omitted => {}
                    other => factors.push(other.clone()),
                }
            }
            if factors.is_empty() {
                return Ok(num_expr(0.0));
            }
            let mut total = num_expr(0.0);
            for i in 0..factors.len() {
                let di = diff_rec(&factors[i], wrt, depth)?;
                if is_num(&di, 0.0) {
                    continue;
                }
                let mut term = di;
                for (j, fj) in factors.iter().enumerate() {
                    if j != i {
                        term = bin(BinOp::Mul, term, fj.clone());
                    }
                }
                total = bin(BinOp::Add, total, term);
            }
            Ok(total)
        }
        _ => Err(SymbolicError::UnsupportedFunction(up)),
    }
}

// ============================================================================
// 4. Symbolic Gradient, Jacobian, Hessian, Taylor Expansion & Solver
// ============================================================================

/// Symbolic gradient vector `[df/dx_1, ..., df/dx_n]` for scalar objective optimization.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolicGradient {
    pub variables: Vec<CellRefKey>,
    pub partials: Vec<Expr>,
}

impl SymbolicGradient {
    /// Evaluates the numeric gradient vector at `point`.
    pub fn evaluate(&self, point: &BTreeMap<CellRefKey, f64>) -> Result<Vec<f64>, CalcError> {
        let mut out = Vec::with_capacity(self.partials.len());
        for p in &self.partials {
            out.push(eval_numeric_expr(p, point)?);
        }
        Ok(out)
    }
}

/// Builds the symbolic gradient of `expr` with respect to `variables`.
pub fn build_symbolic_gradient(
    expr: &Expr,
    variables: &[CellRefKey],
) -> Result<SymbolicGradient, SymbolicError> {
    let mut partials = Vec::with_capacity(variables.len());
    for var in variables {
        partials.push(differentiate_expr(expr, var)?);
    }
    Ok(SymbolicGradient {
        variables: variables.to_vec(),
        partials,
    })
}

/// Symbolic Jacobian matrix `J_{i, j} = d(f_i) / d(x_j)` for spreadsheet Solver and GoalSeek.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolicJacobian {
    pub rows: usize,
    pub cols: usize,
    pub variables: Vec<CellRefKey>,
    pub entries: Vec<Vec<Expr>>,
}

impl SymbolicJacobian {
    /// Returns the symbolic partial derivative at `(row, col)`.
    pub fn get(&self, row: usize, col: usize) -> Option<&Expr> {
        self.entries.get(row).and_then(|r| r.get(col))
    }

    /// Returns `true` if entry `(row, col)` is structurally constant zero (sparsity pattern).
    pub fn is_structural_zero(&self, row: usize, col: usize) -> bool {
        self.get(row, col).map(|e| is_num(e, 0.0)).unwrap_or(true)
    }

    /// Evaluates the Jacobian numerically at `point`, returning a dense `Matrix2D`.
    pub fn evaluate(&self, point: &BTreeMap<CellRefKey, f64>) -> Result<Matrix2D, CalcError> {
        let mut mat = Matrix2D::zeros(self.rows, self.cols);
        for r in 0..self.rows {
            for c in 0..self.cols {
                let val = eval_numeric_expr(&self.entries[r][c], point)?;
                mat.set(r, c, val);
            }
        }
        Ok(mat)
    }

    /// Fraction of non-zero structural entries in `[0.0, 1.0]`.
    pub fn density(&self) -> f64 {
        let total = self.rows.saturating_mul(self.cols);
        if total == 0 {
            return 0.0;
        }
        let mut nnz = 0usize;
        for r in 0..self.rows {
            for c in 0..self.cols {
                if !self.is_structural_zero(r, c) {
                    nnz += 1;
                }
            }
        }
        (nnz as f64) / (total as f64)
    }
}

/// Builds the symbolic Jacobian matrix for a vector of residual/constraint formulas `exprs`
/// with respect to decision-variable cells `variables`.
pub fn build_symbolic_jacobian(
    exprs: &[Expr],
    variables: &[CellRefKey],
) -> Result<SymbolicJacobian, SymbolicError> {
    let rows = exprs.len();
    let cols = variables.len();
    let mut entries = Vec::with_capacity(rows);
    for expr in exprs {
        let mut row = Vec::with_capacity(cols);
        for var in variables {
            row.push(differentiate_expr(expr, var)?);
        }
        entries.push(row);
    }
    Ok(SymbolicJacobian {
        rows,
        cols,
        variables: variables.to_vec(),
        entries,
    })
}

/// Symmetric symbolic Hessian matrix `H_{i, j} = d^2(f) / (dx_i dx_j)` for second-order optimization.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolicHessian {
    pub dim: usize,
    pub variables: Vec<CellRefKey>,
    pub entries: Vec<Vec<Expr>>,
}

impl SymbolicHessian {
    /// Evaluates the Hessian numerically at `point`, returning a symmetric `Matrix2D`.
    pub fn evaluate(&self, point: &BTreeMap<CellRefKey, f64>) -> Result<Matrix2D, CalcError> {
        let mut mat = Matrix2D::zeros(self.dim, self.dim);
        for i in 0..self.dim {
            for j in i..self.dim {
                let v = eval_numeric_expr(&self.entries[i][j], point)?;
                mat.set(i, j, v);
                if i != j {
                    mat.set(j, i, v);
                }
            }
        }
        Ok(mat)
    }
}

/// Builds the symbolic Hessian of `expr` exploiting Schwarz symmetry (`H_{ji} = H_{ij}`).
pub fn build_symbolic_hessian(
    expr: &Expr,
    variables: &[CellRefKey],
) -> Result<SymbolicHessian, SymbolicError> {
    let dim = variables.len();
    let grad = build_symbolic_gradient(expr, variables)?;
    let mut entries = vec![vec![num_expr(0.0); dim]; dim];
    for (i, partial_i) in grad.partials.iter().enumerate() {
        for (j, var_j) in variables.iter().enumerate().skip(i) {
            let hij = differentiate_expr(partial_i, var_j)?;
            entries[i][j] = hij.clone();
            if i != j {
                entries[j][i] = hij;
            }
        }
    }
    Ok(SymbolicHessian {
        dim,
        variables: variables.to_vec(),
        entries,
    })
}

/// Constructs the univariate Taylor polynomial of `expr` around `wrt_cell = center` up to `degree`.
pub fn taylor_expand_1d(
    expr: &Expr,
    wrt_cell: &CellRefKey,
    center: f64,
    degree: usize,
) -> Result<Expr, SymbolicError> {
    if !center.is_finite() {
        return Err(SymbolicError::Calc(CalcError::Num));
    }
    let mut pt = BTreeMap::new();
    pt.insert(wrt_cell.clone(), center);
    let dx = simplify_expr(&bin(BinOp::Sub, wrt_cell.to_expr(), num_expr(center)));

    let mut curr_deriv = simplify_expr(expr);
    let mut poly = num_expr(0.0);
    let mut fact = 1.0f64;

    for k in 0..=degree {
        if k > 0 {
            fact *= k as f64;
            curr_deriv = differentiate_expr(&curr_deriv, wrt_cell)?;
        }
        let coeff_val = eval_numeric_expr(&curr_deriv, &pt).map_err(SymbolicError::Calc)?;
        let c = coeff_val / fact;
        if c.abs() > ZERO_TOL {
            let term = match k {
                0 => num_expr(c),
                1 => bin(BinOp::Mul, num_expr(c), dx.clone()),
                _ => bin(
                    BinOp::Mul,
                    num_expr(c),
                    bin(BinOp::Pow, dx.clone(), num_expr(k as f64)),
                ),
            };
            poly = bin(BinOp::Add, poly, term);
        }
    }
    Ok(simplify_expr(&poly))
}

/// Result of solving a nonlinear system `F(x) = 0` via damped symbolic Newton-Raphson.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverSolution {
    pub values: BTreeMap<CellRefKey, f64>,
    pub residuals: Vec<f64>,
    pub max_residual: f64,
    pub iterations: usize,
    pub converged: bool,
}

/// Solves a square nonlinear spreadsheet system `exprs[i](vars) = 0` using exact symbolic
/// Jacobian evaluation, pivoted LU step solve, and Armijo backtracking line search.
pub fn newton_raphson_solve_system(
    exprs: &[Expr],
    variables: &[CellRefKey],
    initial: &[f64],
    fixed_params: &BTreeMap<CellRefKey, f64>,
    max_iters: usize,
    tol: f64,
) -> Result<SolverSolution, SymbolicError> {
    let n = variables.len();
    if n == 0 || exprs.len() != n || initial.len() != n || !tol.is_finite() || tol <= 0.0 {
        return Err(SymbolicError::Calc(CalcError::Value));
    }
    let jacobian = build_symbolic_jacobian(exprs, variables)?;

    let mut x = initial.to_vec();
    let mut env = fixed_params.clone();
    for (var, &val) in variables.iter().zip(x.iter()) {
        env.insert(var.clone(), val);
    }

    let eval_f = |vals: &[f64], base: &BTreeMap<CellRefKey, f64>| -> Result<Vec<f64>, CalcError> {
        let mut map = base.clone();
        for (var, &v) in variables.iter().zip(vals.iter()) {
            map.insert(var.clone(), v);
        }
        let mut r = Vec::with_capacity(n);
        for e in exprs {
            r.push(eval_numeric_expr(e, &map)?);
        }
        Ok(r)
    };

    let mut f_vec = eval_f(&x, fixed_params).map_err(SymbolicError::Calc)?;
    let mut norm2: f64 = f_vec.iter().map(|&v| v * v).sum();
    let mut max_res = f_vec.iter().map(|&v| v.abs()).fold(0.0f64, f64::max);

    for iter in 0..max_iters.max(1) {
        if max_res <= tol {
            let mut sol_map = BTreeMap::new();
            for (var, &v) in variables.iter().zip(x.iter()) {
                sol_map.insert(var.clone(), v);
            }
            return Ok(SolverSolution {
                values: sol_map,
                residuals: f_vec,
                max_residual: max_res,
                iterations: iter,
                converged: true,
            });
        }

        for (var, &v) in variables.iter().zip(x.iter()) {
            env.insert(var.clone(), v);
        }
        let j_mat = jacobian.evaluate(&env).map_err(SymbolicError::Calc)?;
        let neg_f: Vec<f64> = f_vec.iter().map(|&v| -v).collect();
        let step = j_mat
            .solve_vec(&neg_f)
            .map_err(|_| SymbolicError::SingularJacobian)?;

        // Backtracking line search to guarantee monotone residual norm decrease
        let mut alpha = 1.0;
        let mut accepted = false;
        for _ in 0..16 {
            let cand: Vec<f64> = x
                .iter()
                .zip(step.iter())
                .map(|(&xi, &si)| xi + alpha * si)
                .collect();
            if let Ok(f_cand) = eval_f(&cand, fixed_params) {
                let cand_norm2: f64 = f_cand.iter().map(|&v| v * v).sum();
                if cand_norm2.is_finite() && (cand_norm2 < norm2 || alpha <= 1e-4) {
                    x = cand;
                    f_vec = f_cand;
                    norm2 = cand_norm2;
                    max_res = f_vec.iter().map(|&v| v.abs()).fold(0.0f64, f64::max);
                    accepted = true;
                    break;
                }
            }
            alpha *= 0.5;
        }
        if !accepted {
            break;
        }
    }

    let mut sol_map = BTreeMap::new();
    for (var, &v) in variables.iter().zip(x.iter()) {
        sol_map.insert(var.clone(), v);
    }
    Ok(SolverSolution {
        values: sol_map,
        residuals: f_vec,
        max_residual: max_res,
        iterations: max_iters,
        converged: max_res <= tol,
    })
}

// ============================================================================
// 5. Outward-Rounded Interval Arithmetic & Static Formula Domain Analyzer
// ============================================================================

/// Returns the smallest `f64` strictly greater than `x` (IEEE-754 bit-exact, safe Rust).
#[inline]
pub fn next_up_f64(x: f64) -> f64 {
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::from_bits(1);
    }
    let bits = x.to_bits();
    let next = if x > 0.0 { bits + 1 } else { bits - 1 };
    f64::from_bits(next)
}

/// Returns the largest `f64` strictly less than `x` (IEEE-754 bit-exact, safe Rust).
#[inline]
pub fn next_down_f64(x: f64) -> f64 {
    if x.is_nan() || x == f64::NEG_INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::from_bits((1u64 << 63) | 1);
    }
    let bits = x.to_bits();
    let next = if x > 0.0 { bits - 1 } else { bits + 1 };
    f64::from_bits(next)
}

#[inline]
fn widen_down_2ulp(x: f64) -> f64 {
    next_down_f64(next_down_f64(x))
}

#[inline]
fn widen_up_2ulp(x: f64) -> f64 {
    next_up_f64(next_up_f64(x))
}

/// Closed real interval `[lo, hi]` with conservative outward-rounded IEEE-754 arithmetic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntervalF64 {
    pub lo: f64,
    pub hi: f64,
}

/// Outcome of dividing two intervals, explicitly distinguishing safe division from
/// boundary/interior zero denominators.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntervalDivOutcome {
    pub bounds: IntervalF64,
    pub definite_div_zero: bool,
    pub possible_div_zero: bool,
}

/// Outcome of a domain-restricted elementary function (`ln`, `sqrt`, `asin`, `acos`, `tan`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntervalDomainOutcome {
    pub bounds: IntervalF64,
    pub definite_violation: bool,
    pub possible_violation: bool,
}

impl IntervalF64 {
    /// Exact degenerate point interval `[x, x]`.
    pub fn point(x: f64) -> Result<Self, CalcError> {
        if x.is_nan() {
            return Err(CalcError::Num);
        }
        let v = if x == 0.0 { 0.0 } else { x };
        Ok(Self { lo: v, hi: v })
    }

    /// Creates a closed interval `[lo, hi]`, enforcing `lo <= hi` and rejecting `NaN`.
    pub fn new(lo: f64, hi: f64) -> Result<Self, CalcError> {
        if lo.is_nan() || hi.is_nan() || lo > hi {
            return Err(CalcError::Num);
        }
        Ok(Self {
            lo: if lo == 0.0 { 0.0 } else { lo },
            hi: if hi == 0.0 { 0.0 } else { hi },
        })
    }

    /// Unbounded interval `[-inf, +inf]`.
    pub const fn entire() -> Self {
        Self {
            lo: f64::NEG_INFINITY,
            hi: f64::INFINITY,
        }
    }

    /// Non-negative ray `[0, +inf]`.
    pub const fn non_negative() -> Self {
        Self {
            lo: 0.0,
            hi: f64::INFINITY,
        }
    }

    #[inline]
    pub fn width(self) -> f64 {
        self.hi - self.lo
    }

    #[inline]
    pub fn midpoint(self) -> f64 {
        if self.lo.is_infinite() || self.hi.is_infinite() {
            0.0
        } else {
            self.lo + 0.5 * (self.hi - self.lo)
        }
    }

    #[inline]
    pub fn contains(self, x: f64) -> bool {
        x >= self.lo && x <= self.hi
    }

    #[inline]
    pub fn contains_zero(self) -> bool {
        self.lo <= 0.0 && self.hi >= 0.0
    }

    #[inline]
    pub fn is_zero_point(self) -> bool {
        self.lo == 0.0 && self.hi == 0.0
    }

    #[inline]
    pub fn strictly_positive(self) -> bool {
        self.lo > 0.0
    }

    #[inline]
    pub fn strictly_negative(self) -> bool {
        self.hi < 0.0
    }

    #[inline]
    pub fn is_bounded(self) -> bool {
        self.lo.is_finite() && self.hi.is_finite()
    }

    /// Convex interval hull containing both `self` and `other`.
    #[inline]
    pub fn hull(self, other: Self) -> Self {
        Self {
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }

    /// Intersection of two intervals, or `None` if disjoint.
    #[inline]
    pub fn intersect(self, other: Self) -> Option<Self> {
        let lo = self.lo.max(other.lo);
        let hi = self.hi.min(other.hi);
        if lo <= hi {
            Some(Self { lo, hi })
        } else {
            None
        }
    }

    /// Outward-rounded negation `-[a, b] = [-b, -a]`.
    #[inline]
    #[allow(clippy::should_implement_trait)]
    pub fn neg(self) -> Self {
        Self {
            lo: -self.hi,
            hi: -self.lo,
        }
    }

    /// Outward-rounded addition `[a, b] + [c, d]`.
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, rhs: Self) -> Self {
        let lo = if self.lo == f64::NEG_INFINITY || rhs.lo == f64::NEG_INFINITY {
            f64::NEG_INFINITY
        } else {
            next_down_f64(self.lo + rhs.lo)
        };
        let hi = if self.hi == f64::INFINITY || rhs.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            next_up_f64(self.hi + rhs.hi)
        };
        Self { lo, hi }
    }

    /// Outward-rounded subtraction `[a, b] - [c, d]`.
    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, rhs: Self) -> Self {
        self.add(rhs.neg())
    }

    /// Outward-rounded multiplication over all four endpoint products.
    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, rhs: Self) -> Self {
        if self.is_zero_point() || rhs.is_zero_point() {
            return Self { lo: 0.0, hi: 0.0 };
        }
        let mul_safe = |x: f64, y: f64| -> f64 {
            if x == 0.0 || y == 0.0 {
                0.0
            } else {
                x * y
            }
        };
        let p1 = mul_safe(self.lo, rhs.lo);
        let p2 = mul_safe(self.lo, rhs.hi);
        let p3 = mul_safe(self.hi, rhs.lo);
        let p4 = mul_safe(self.hi, rhs.hi);
        let raw_lo = p1.min(p2).min(p3).min(p4);
        let raw_hi = p1.max(p2).max(p3).max(p4);
        Self {
            lo: if raw_lo.is_finite() {
                next_down_f64(raw_lo)
            } else {
                raw_lo
            },
            hi: if raw_hi.is_finite() {
                next_up_f64(raw_hi)
            } else {
                raw_hi
            },
        }
    }

    /// Outward-rounded division reporting definite or possible division-by-zero.
    #[allow(clippy::should_implement_trait)]
    pub fn div(self, rhs: Self) -> IntervalDivOutcome {
        if rhs.is_zero_point() {
            return IntervalDivOutcome {
                bounds: Self::entire(),
                definite_div_zero: true,
                possible_div_zero: true,
            };
        }
        if rhs.strictly_positive() || rhs.strictly_negative() {
            // Safe denominator: 1 / [c, d] = [1/d, 1/c] with outward rounding
            let inv_lo = if rhs.hi.is_infinite() {
                0.0
            } else {
                next_down_f64(1.0 / rhs.hi)
            };
            let inv_hi = if rhs.lo.is_infinite() {
                0.0
            } else {
                next_up_f64(1.0 / rhs.lo)
            };
            let recip = Self {
                lo: inv_lo.min(inv_hi),
                hi: inv_lo.max(inv_hi),
            };
            return IntervalDivOutcome {
                bounds: self.mul(recip),
                definite_div_zero: false,
                possible_div_zero: false,
            };
        }
        // Denominator contains 0 (either boundary or interior)
        if rhs.lo == 0.0 {
            // rhs = [0, hi] with hi > 0 -> 1/rhs = [1/hi, +inf]
            let recip = Self {
                lo: next_down_f64(1.0 / rhs.hi),
                hi: f64::INFINITY,
            };
            return IntervalDivOutcome {
                bounds: self.mul(recip),
                definite_div_zero: false,
                possible_div_zero: true,
            };
        }
        if rhs.hi == 0.0 {
            // rhs = [lo, 0] with lo < 0 -> 1/rhs = [-inf, 1/lo]
            let recip = Self {
                lo: f64::NEG_INFINITY,
                hi: next_up_f64(1.0 / rhs.lo),
            };
            return IntervalDivOutcome {
                bounds: self.mul(recip),
                definite_div_zero: false,
                possible_div_zero: true,
            };
        }
        // Zero strictly in interior of denominator
        IntervalDivOutcome {
            bounds: Self::entire(),
            definite_div_zero: false,
            possible_div_zero: true,
        }
    }

    /// Outward-rounded absolute value `|[a, b]|`.
    pub fn abs(self) -> Self {
        if self.lo >= 0.0 {
            self
        } else if self.hi <= 0.0 {
            self.neg()
        } else {
            Self {
                lo: 0.0,
                hi: (-self.lo).max(self.hi),
            }
        }
    }

    /// Outward-rounded integer power `self ^ n` handling even/odd parity tightly.
    pub fn pow_int(self, n: i32) -> IntervalDivOutcome {
        if n == 0 {
            return IntervalDivOutcome {
                bounds: Self { lo: 1.0, hi: 1.0 },
                definite_div_zero: self.is_zero_point(),
                possible_div_zero: self.contains_zero(),
            };
        }
        if n < 0 {
            let pos = self.pow_int(n.saturating_neg());
            let one = Self { lo: 1.0, hi: 1.0 };
            return one.div(pos.bounds);
        }
        let k = n as u32;
        if k % 2 == 1 {
            // Odd power is strictly monotone increasing
            let lo = widen_down_2ulp(self.lo.powi(n));
            let hi = widen_up_2ulp(self.hi.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        } else if self.lo >= 0.0 {
            let lo = widen_down_2ulp(self.lo.powi(n)).max(0.0);
            let hi = widen_up_2ulp(self.hi.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        } else if self.hi <= 0.0 {
            let lo = widen_down_2ulp(self.hi.powi(n)).max(0.0);
            let hi = widen_up_2ulp(self.lo.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        } else {
            let max_abs = (-self.lo).max(self.hi);
            let hi = widen_up_2ulp(max_abs.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo: 0.0, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        }
    }

    /// Outward-rounded exponential `exp([a, b])`.
    pub fn exp(self) -> Self {
        let lo = if self.lo == f64::NEG_INFINITY {
            0.0
        } else {
            widen_down_2ulp(self.lo.exp()).max(0.0)
        };
        let hi = if self.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            widen_up_2ulp(self.hi.exp())
        };
        Self { lo, hi }
    }

    /// Outward-rounded natural logarithm `ln([a, b])` with strict positivity domain check.
    pub fn ln(self) -> IntervalDomainOutcome {
        if self.hi <= 0.0 {
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo <= 0.0;
        let lo = if self.lo <= 0.0 {
            f64::NEG_INFINITY
        } else {
            widen_down_2ulp(self.lo.ln())
        };
        let hi = if self.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            widen_up_2ulp(self.hi.ln())
        };
        IntervalDomainOutcome {
            bounds: Self { lo, hi },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded base-10 logarithm `log10([a, b])`.
    pub fn log10(self) -> IntervalDomainOutcome {
        let ln_out = self.ln();
        if ln_out.definite_violation {
            return ln_out;
        }
        let inv_ln10 = Self {
            lo: next_down_f64(1.0 / LN_10),
            hi: next_up_f64(1.0 / LN_10),
        };
        IntervalDomainOutcome {
            bounds: ln_out.bounds.mul(inv_ln10),
            definite_violation: false,
            possible_violation: ln_out.possible_violation,
        }
    }

    /// Outward-rounded square root `sqrt([a, b])` with non-negativity domain check.
    pub fn sqrt(self) -> IntervalDomainOutcome {
        if self.hi < 0.0 {
            return IntervalDomainOutcome {
                bounds: Self::non_negative(),
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo < 0.0;
        let lo = if self.lo <= 0.0 {
            0.0
        } else {
            widen_down_2ulp(self.lo.sqrt()).max(0.0)
        };
        let hi = if self.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            widen_up_2ulp(self.hi.sqrt())
        };
        IntervalDomainOutcome {
            bounds: Self { lo, hi },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded `sin([a, b])` accounting for exact interior periodic extrema
    /// at `pi/2 + 2*k*pi` (max `+1`) and `-pi/2 + 2*k*pi` (min `-1`).
    pub fn sin(self) -> Self {
        let two_pi = 2.0 * PI;
        if !self.is_bounded() || self.width() >= two_pi {
            return Self { lo: -1.0, hi: 1.0 };
        }
        let s_lo = self.lo.sin();
        let s_hi = self.hi.sin();
        let mut lo = widen_down_2ulp(s_lo.min(s_hi)).max(-1.0);
        let mut hi = widen_up_2ulp(s_lo.max(s_hi)).min(1.0);

        let k_max = ((self.lo - 0.5 * PI) / two_pi).ceil();
        if 0.5 * PI + k_max * two_pi <= self.hi + 1e-13 {
            hi = 1.0;
        }
        let k_min = ((self.lo + 0.5 * PI) / two_pi).ceil();
        if -0.5 * PI + k_min * two_pi <= self.hi + 1e-13 {
            lo = -1.0;
        }
        Self { lo, hi }
    }

    /// Outward-rounded `cos([a, b])` accounting for exact interior periodic extrema
    /// at `2*k*pi` (max `+1`) and `pi + 2*k*pi` (min `-1`).
    pub fn cos(self) -> Self {
        let two_pi = 2.0 * PI;
        if !self.is_bounded() || self.width() >= two_pi {
            return Self { lo: -1.0, hi: 1.0 };
        }
        let c_lo = self.lo.cos();
        let c_hi = self.hi.cos();
        let mut lo = widen_down_2ulp(c_lo.min(c_hi)).max(-1.0);
        let mut hi = widen_up_2ulp(c_lo.max(c_hi)).min(1.0);

        let k_max = (self.lo / two_pi).ceil();
        if k_max * two_pi <= self.hi + 1e-13 {
            hi = 1.0;
        }
        let k_min = ((self.lo - PI) / two_pi).ceil();
        if PI + k_min * two_pi <= self.hi + 1e-13 {
            lo = -1.0;
        }
        Self { lo, hi }
    }

    /// Outward-rounded `tan([a, b])` checking for odd-multiple `pi/2` poles.
    pub fn tan(self) -> IntervalDomainOutcome {
        if !self.is_bounded() || self.width() >= PI {
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: false,
                possible_violation: true,
            };
        }
        // Check whether any pole (k + 0.5) * PI lies in [lo, hi]
        let k_pole = ((self.lo / PI) - 0.5).ceil();
        let pole = (k_pole + 0.5) * PI;
        if pole <= self.hi + 1e-13 {
            let definite = (self.hi - self.lo).abs() <= ZERO_TOL && (self.lo - pole).abs() <= 1e-13;
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: definite,
                possible_violation: true,
            };
        }
        // Strictly increasing on any pole-free interval
        let lo = widen_down_2ulp(self.lo.tan());
        let hi = widen_up_2ulp(self.hi.tan());
        IntervalDomainOutcome {
            bounds: Self { lo, hi },
            definite_violation: false,
            possible_violation: false,
        }
    }

    /// Outward-rounded `asin([a, b])` enforcing `[-1, 1]` domain.
    pub fn asin(self) -> IntervalDomainOutcome {
        if self.hi < -1.0 || self.lo > 1.0 {
            return IntervalDomainOutcome {
                bounds: Self {
                    lo: -0.5 * PI,
                    hi: 0.5 * PI,
                },
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo < -1.0 || self.hi > 1.0;
        let clo = self.lo.clamp(-1.0, 1.0);
        let chi = self.hi.clamp(-1.0, 1.0);
        IntervalDomainOutcome {
            bounds: Self {
                lo: widen_down_2ulp(clo.asin()).max(-0.5 * PI),
                hi: widen_up_2ulp(chi.asin()).min(0.5 * PI),
            },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded `acos([a, b])` enforcing `[-1, 1]` domain (monotone decreasing).
    pub fn acos(self) -> IntervalDomainOutcome {
        if self.hi < -1.0 || self.lo > 1.0 {
            return IntervalDomainOutcome {
                bounds: Self { lo: 0.0, hi: PI },
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo < -1.0 || self.hi > 1.0;
        let clo = self.lo.clamp(-1.0, 1.0);
        let chi = self.hi.clamp(-1.0, 1.0);
        IntervalDomainOutcome {
            bounds: Self {
                lo: widen_down_2ulp(chi.acos()).max(0.0),
                hi: widen_up_2ulp(clo.acos()).min(PI),
            },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded `atan([a, b])` (strictly increasing on `R`).
    pub fn atan(self) -> Self {
        Self {
            lo: widen_down_2ulp(self.lo.atan()).max(-0.5 * PI),
            hi: widen_up_2ulp(self.hi.atan()).min(0.5 * PI),
        }
    }

    /// Outward-rounded `sinh([a, b])` (strictly increasing).
    pub fn sinh(self) -> Self {
        Self {
            lo: widen_down_2ulp(self.lo.sinh()),
            hi: widen_up_2ulp(self.hi.sinh()),
        }
    }

    /// Outward-rounded `cosh([a, b])` (minimum `1.0` at `0`).
    pub fn cosh(self) -> Self {
        if self.lo >= 0.0 {
            Self {
                lo: widen_down_2ulp(self.lo.cosh()).max(1.0),
                hi: widen_up_2ulp(self.hi.cosh()),
            }
        } else if self.hi <= 0.0 {
            Self {
                lo: widen_down_2ulp(self.hi.cosh()).max(1.0),
                hi: widen_up_2ulp(self.lo.cosh()),
            }
        } else {
            let max_abs = (-self.lo).max(self.hi);
            Self {
                lo: 1.0,
                hi: widen_up_2ulp(max_abs.cosh()),
            }
        }
    }

    /// Outward-rounded `tanh([a, b])` (strictly increasing in `[-1, 1]`).
    pub fn tanh(self) -> Self {
        Self {
            lo: widen_down_2ulp(self.lo.tanh()).max(-1.0),
            hi: widen_up_2ulp(self.hi.tanh()).min(1.0),
        }
    }

    /// General outward-rounded interval exponentiation `self ^ exp`.
    pub fn pow_interval(self, exp: Self) -> IntervalDomainOutcome {
        // Exact point integer exponent fast path
        if (exp.hi - exp.lo).abs() <= ZERO_TOL && is_int_f64(exp.lo) {
            let n = exp.lo.round() as i32;
            let out = self.pow_int(n);
            return IntervalDomainOutcome {
                bounds: out.bounds,
                definite_violation: out.definite_div_zero,
                possible_violation: out.possible_div_zero,
            };
        }
        // General real power: x^y = exp(y * ln(x)) requires x > 0 (or x >= 0 if y > 0)
        if self.hi < 0.0 {
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: true,
                possible_violation: true,
            };
        }
        if self.is_zero_point() {
            if exp.strictly_positive() {
                return IntervalDomainOutcome {
                    bounds: Self { lo: 0.0, hi: 0.0 },
                    definite_violation: false,
                    possible_violation: false,
                };
            }
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: exp.hi <= 0.0,
                possible_violation: true,
            };
        }
        let possible_neg = self.lo < 0.0 || (self.lo == 0.0 && exp.lo <= 0.0);
        let ln_x = self.ln();
        let prod = exp.mul(ln_x.bounds);
        let mut bounds = prod.exp();
        if self.lo == 0.0 && exp.strictly_positive() {
            bounds.lo = 0.0;
        }
        IntervalDomainOutcome {
            bounds,
            definite_violation: false,
            possible_violation: possible_neg,
        }
    }
}

/// Static domain/safety issue categories detected by interval evaluation over an `Expr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainIssueKind {
    DefiniteDivByZero,
    PossibleDivByZero,
    DefiniteNegativeSqrt,
    PossibleNegativeSqrt,
    DefiniteNonPositiveLog,
    PossibleNonPositiveLog,
    DefiniteInverseTrigOutOfRange,
    PossibleInverseTrigOutOfRange,
    DefinitePowerDomainError,
    PossiblePowerDomainError,
    PossibleTanPole,
    UnboundedOverflow,
    MissingCellBound,
    UnsupportedConstruct,
}

/// A single domain/range warning emitted during static interval analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct DomainWarning {
    pub kind: DomainIssueKind,
    pub context: String,
    pub offending_interval: IntervalF64,
}

/// Complete report from static interval evaluation of a formula expression.
#[derive(Debug, Clone, PartialEq)]
pub struct IntervalEvalReport {
    pub bounds: IntervalF64,
    pub warnings: Vec<DomainWarning>,
    pub definite_error: Option<CalcError>,
    pub visited_cells: BTreeSet<CellRefKey>,
}

impl IntervalEvalReport {
    /// Returns `true` if no division-by-zero, domain violation, or overflow was flagged.
    pub fn is_guaranteed_safe(&self) -> bool {
        self.definite_error.is_none() && self.warnings.is_empty() && self.bounds.is_bounded()
    }

    /// Returns `true` if any definite or possible division-by-zero was detected.
    pub fn has_div_by_zero_risk(&self) -> bool {
        self.warnings.iter().any(|w| {
            matches!(
                w.kind,
                DomainIssueKind::DefiniteDivByZero | DomainIssueKind::PossibleDivByZero
            )
        })
    }
}

/// Statically analyzes the output range, domain validity, and division-by-zero safety of
/// `expr` given conservative interval bounds for referenced cells.
pub fn evaluate_expr_interval(
    expr: &Expr,
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
) -> IntervalEvalReport {
    let mut warnings = Vec::new();
    let mut definite_error = None;
    let mut visited = BTreeSet::new();
    let bounds = eval_interval_rec(
        expr,
        cell_bounds,
        &mut warnings,
        &mut definite_error,
        &mut visited,
        0,
    );
    if !bounds.is_bounded() && definite_error.is_none() {
        warnings.push(DomainWarning {
            kind: DomainIssueKind::UnboundedOverflow,
            context: "expression output interval is unbounded".to_owned(),
            offending_interval: bounds,
        });
    }
    IntervalEvalReport {
        bounds,
        warnings,
        definite_error,
        visited_cells: visited,
    }
}

fn eval_interval_rec(
    expr: &Expr,
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
    visited: &mut BTreeSet<CellRefKey>,
    depth: usize,
) -> IntervalF64 {
    if depth > MAX_SYMBOLIC_DEPTH {
        warnings.push(DomainWarning {
            kind: DomainIssueKind::UnsupportedConstruct,
            context: "AST depth limit exceeded".to_owned(),
            offending_interval: IntervalF64::entire(),
        });
        return IntervalF64::entire();
    }
    match expr {
        Expr::Number(n) => IntervalF64::point(*n).unwrap_or_else(|_| IntervalF64::entire()),
        Expr::Bool(b) => IntervalF64 {
            lo: if *b { 1.0 } else { 0.0 },
            hi: if *b { 1.0 } else { 0.0 },
        },
        Expr::ErrorLit(e) => {
            if definite_error.is_none() {
                *definite_error = Some(*e);
            }
            IntervalF64::entire()
        }
        Expr::Cell(q, a) => {
            let key = CellRefKey {
                sheet: q.clone(),
                addr: a.addr,
            };
            visited.insert(key.clone());
            if let Some(&iv) = cell_bounds.get(&key) {
                iv
            } else {
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::MissingCellBound,
                    context: format!("no interval bound provided for {}", key.format_a1()),
                    offending_interval: IntervalF64::entire(),
                });
                IntervalF64::entire()
            }
        }
        Expr::Paren(e) | Expr::UnaryPlus(e) | Expr::ImplicitIntersect(e) => {
            eval_interval_rec(e, cell_bounds, warnings, definite_error, visited, depth + 1)
        }
        Expr::UnaryNeg(e) => {
            eval_interval_rec(e, cell_bounds, warnings, definite_error, visited, depth + 1).neg()
        }
        Expr::Percent(e) => {
            let iv =
                eval_interval_rec(e, cell_bounds, warnings, definite_error, visited, depth + 1);
            let scale = IntervalF64 {
                lo: next_down_f64(0.01),
                hi: next_up_f64(0.01),
            };
            iv.mul(scale)
        }
        Expr::Binary(op, l, r) => {
            let lv =
                eval_interval_rec(l, cell_bounds, warnings, definite_error, visited, depth + 1);
            let rv =
                eval_interval_rec(r, cell_bounds, warnings, definite_error, visited, depth + 1);
            match op {
                BinOp::Add => lv.add(rv),
                BinOp::Sub => lv.sub(rv),
                BinOp::Mul => lv.mul(rv),
                BinOp::Div => {
                    let out = lv.div(rv);
                    if out.definite_div_zero {
                        if definite_error.is_none() {
                            *definite_error = Some(CalcError::DivZero);
                        }
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::DefiniteDivByZero,
                            context: "denominator interval is identically zero".to_owned(),
                            offending_interval: rv,
                        });
                    } else if out.possible_div_zero {
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::PossibleDivByZero,
                            context: "denominator interval contains zero".to_owned(),
                            offending_interval: rv,
                        });
                    }
                    out.bounds
                }
                BinOp::Pow => {
                    let out = lv.pow_interval(rv);
                    if out.definite_violation {
                        if definite_error.is_none() {
                            *definite_error = Some(CalcError::Num);
                        }
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::DefinitePowerDomainError,
                            context: "invalid base/exponent domain in power".to_owned(),
                            offending_interval: lv,
                        });
                    } else if out.possible_violation {
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::PossiblePowerDomainError,
                            context: "power base/exponent interval may hit invalid domain"
                                .to_owned(),
                            offending_interval: lv,
                        });
                    }
                    out.bounds
                }
                BinOp::Lt => eval_cmp_interval(lv.hi < rv.lo, lv.lo >= rv.hi),
                BinOp::Le => eval_cmp_interval(lv.hi <= rv.lo, lv.lo > rv.hi),
                BinOp::Gt => eval_cmp_interval(lv.lo > rv.hi, lv.hi <= rv.lo),
                BinOp::Ge => eval_cmp_interval(lv.lo >= rv.hi, lv.hi < rv.lo),
                BinOp::Eq => eval_cmp_interval(
                    lv.lo == lv.hi && rv.lo == rv.hi && (lv.lo - rv.lo).abs() <= ZERO_TOL,
                    lv.intersect(rv).is_none(),
                ),
                BinOp::Ne => eval_cmp_interval(
                    lv.intersect(rv).is_none(),
                    lv.lo == lv.hi && rv.lo == rv.hi && (lv.lo - rv.lo).abs() <= ZERO_TOL,
                ),
                BinOp::Concat => IntervalF64::entire(),
            }
        }
        Expr::Call(name, args) => eval_interval_call(
            name,
            args,
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth + 1,
        ),
        _ => {
            warnings.push(DomainWarning {
                kind: DomainIssueKind::UnsupportedConstruct,
                context: "unsupported AST node in interval evaluator".to_owned(),
                offending_interval: IntervalF64::entire(),
            });
            IntervalF64::entire()
        }
    }
}

#[inline]
fn eval_cmp_interval(always_true: bool, always_false: bool) -> IntervalF64 {
    if always_true {
        IntervalF64 { lo: 1.0, hi: 1.0 }
    } else if always_false {
        IntervalF64 { lo: 0.0, hi: 0.0 }
    } else {
        IntervalF64 { lo: 0.0, hi: 1.0 }
    }
}

fn collect_interval_args(
    args: &[Expr],
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
    visited: &mut BTreeSet<CellRefKey>,
    depth: usize,
) -> Vec<IntervalF64> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(q, a1, a2) => {
                if let Ok(keys) = expand_range_keys(q, a1, a2) {
                    for k in keys {
                        visited.insert(k.clone());
                        if let Some(&iv) = cell_bounds.get(&k) {
                            out.push(iv);
                        } else {
                            warnings.push(DomainWarning {
                                kind: DomainIssueKind::MissingCellBound,
                                context: format!(
                                    "no interval bound provided for {}",
                                    k.format_a1()
                                ),
                                offending_interval: IntervalF64::entire(),
                            });
                            out.push(IntervalF64::entire());
                        }
                    }
                }
            }
            Expr::Omitted => {}
            other => out.push(eval_interval_rec(
                other,
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth + 1,
            )),
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn eval_interval_call(
    name: &str,
    args: &[Expr],
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
    visited: &mut BTreeSet<CellRefKey>,
    depth: usize,
) -> IntervalF64 {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "PI" => IntervalF64 {
            lo: next_down_f64(PI),
            hi: next_up_f64(PI),
        },
        "EXP" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .exp(),
        "LN" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.ln();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LN argument must be strictly positive",
                warnings,
                definite_error,
            )
        }
        "LOG10" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.log10();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG10 argument must be strictly positive",
                warnings,
                definite_error,
            )
        }
        "LOG" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.log10();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG argument must be strictly positive",
                warnings,
                definite_error,
            )
        }
        "LOG" if args.len() == 2 => {
            let x = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let b = eval_interval_rec(
                &args[1],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let lx = record_domain_outcome(
                x.ln(),
                x,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG argument must be strictly positive",
                warnings,
                definite_error,
            );
            let lb = record_domain_outcome(
                b.ln(),
                b,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG base must be strictly positive",
                warnings,
                definite_error,
            );
            let div = lx.div(lb);
            if div.definite_div_zero {
                if definite_error.is_none() {
                    *definite_error = Some(CalcError::DivZero);
                }
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::DefiniteDivByZero,
                    context: "LOG base is 1 (ln(base) == 0)".to_owned(),
                    offending_interval: b,
                });
            } else if div.possible_div_zero {
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::PossibleDivByZero,
                    context: "LOG base interval contains 1".to_owned(),
                    offending_interval: b,
                });
            }
            div.bounds
        }
        "SQRT" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.sqrt();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNegativeSqrt,
                DomainIssueKind::PossibleNegativeSqrt,
                "SQRT argument must be non-negative",
                warnings,
                definite_error,
            )
        }
        "ABS" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .abs(),
        "SIN" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .sin(),
        "COS" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .cos(),
        "TAN" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.tan();
            if out.possible_violation {
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::PossibleTanPole,
                    context: "TAN argument interval spans odd multiple of pi/2".to_owned(),
                    offending_interval: v,
                });
            }
            out.bounds
        }
        "ASIN" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.asin();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteInverseTrigOutOfRange,
                DomainIssueKind::PossibleInverseTrigOutOfRange,
                "ASIN argument must lie in [-1, 1]",
                warnings,
                definite_error,
            )
        }
        "ACOS" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.acos();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteInverseTrigOutOfRange,
                DomainIssueKind::PossibleInverseTrigOutOfRange,
                "ACOS argument must lie in [-1, 1]",
                warnings,
                definite_error,
            )
        }
        "ATAN" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .atan(),
        "SINH" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .sinh(),
        "COSH" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .cosh(),
        "TANH" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .tanh(),
        "POWER" if args.len() == 2 => {
            let b = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let e = eval_interval_rec(
                &args[1],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = b.pow_interval(e);
            record_domain_outcome(
                out,
                b,
                DomainIssueKind::DefinitePowerDomainError,
                DomainIssueKind::PossiblePowerDomainError,
                "POWER base/exponent domain violation",
                warnings,
                definite_error,
            )
        }
        "SUM" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            let mut acc = IntervalF64 { lo: 0.0, hi: 0.0 };
            for iv in items {
                acc = acc.add(iv);
            }
            acc
        }
        "AVERAGE" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            if items.is_empty() {
                if definite_error.is_none() {
                    *definite_error = Some(CalcError::DivZero);
                }
                return IntervalF64::entire();
            }
            let n = items.len() as f64;
            let mut acc = IntervalF64 { lo: 0.0, hi: 0.0 };
            for iv in items {
                acc = acc.add(iv);
            }
            acc.div(IntervalF64 { lo: n, hi: n }).bounds
        }
        "PRODUCT" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            if items.is_empty() {
                return IntervalF64 { lo: 0.0, hi: 0.0 };
            }
            let mut acc = IntervalF64 { lo: 1.0, hi: 1.0 };
            for iv in items {
                acc = acc.mul(iv);
            }
            acc
        }
        "MIN" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            let mut iter = items.into_iter();
            let Some(first) = iter.next() else {
                return IntervalF64 { lo: 0.0, hi: 0.0 };
            };
            let mut lo = first.lo;
            let mut hi = first.hi;
            for iv in iter {
                lo = lo.min(iv.lo);
                hi = hi.min(iv.hi);
            }
            IntervalF64 { lo, hi }
        }
        "MAX" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            let mut iter = items.into_iter();
            let Some(first) = iter.next() else {
                return IntervalF64 { lo: 0.0, hi: 0.0 };
            };
            let mut lo = first.lo;
            let mut hi = first.hi;
            for iv in iter {
                lo = lo.max(iv.lo);
                hi = hi.max(iv.hi);
            }
            IntervalF64 { lo, hi }
        }
        "IF" if args.len() == 2 || args.len() == 3 => {
            let cond = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let definitely_true = cond.strictly_positive() || cond.strictly_negative();
            let definitely_false = cond.is_zero_point();
            if definitely_true {
                eval_interval_rec(
                    &args[1],
                    cell_bounds,
                    warnings,
                    definite_error,
                    visited,
                    depth,
                )
            } else if definitely_false {
                if args.len() == 3 {
                    eval_interval_rec(
                        &args[2],
                        cell_bounds,
                        warnings,
                        definite_error,
                        visited,
                        depth,
                    )
                } else {
                    IntervalF64 { lo: 0.0, hi: 0.0 }
                }
            } else {
                let t_iv = eval_interval_rec(
                    &args[1],
                    cell_bounds,
                    warnings,
                    definite_error,
                    visited,
                    depth,
                );
                let f_iv = if args.len() == 3 {
                    eval_interval_rec(
                        &args[2],
                        cell_bounds,
                        warnings,
                        definite_error,
                        visited,
                        depth,
                    )
                } else {
                    IntervalF64 { lo: 0.0, hi: 0.0 }
                };
                t_iv.hull(f_iv)
            }
        }
        _ => {
            warnings.push(DomainWarning {
                kind: DomainIssueKind::UnsupportedConstruct,
                context: format!("unsupported function {} in interval analyzer", up),
                offending_interval: IntervalF64::entire(),
            });
            IntervalF64::entire()
        }
    }
}

fn record_domain_outcome(
    out: IntervalDomainOutcome,
    offending: IntervalF64,
    definite_kind: DomainIssueKind,
    possible_kind: DomainIssueKind,
    msg: &str,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
) -> IntervalF64 {
    if out.definite_violation {
        if definite_error.is_none() {
            *definite_error = Some(CalcError::Num);
        }
        warnings.push(DomainWarning {
            kind: definite_kind,
            context: msg.to_owned(),
            offending_interval: offending,
        });
    } else if out.possible_violation {
        warnings.push(DomainWarning {
            kind: possible_kind,
            context: msg.to_owned(),
            offending_interval: offending,
        });
    }
    out.bounds
}

/// Tightens interval bounds on expressions with repeated variables (mitigating the interval
/// dependency problem, e.g. `A1 * (1 - A1)`) by subdividing bounded variable intervals into
/// sub-boxes and taking the hull of sub-box evaluations (capped at 512 sub-boxes).
pub fn refine_interval_subdivision(
    expr: &Expr,
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    subdivisions_per_var: usize,
) -> IntervalEvalReport {
    let base_report = evaluate_expr_interval(expr, cell_bounds);
    let k = subdivisions_per_var.max(1);
    if k == 1 || base_report.visited_cells.is_empty() {
        return base_report;
    }

    let splittable: Vec<(CellRefKey, IntervalF64)> = base_report
        .visited_cells
        .iter()
        .filter_map(|key| {
            let iv = *cell_bounds.get(key)?;
            if iv.is_bounded() && iv.width() > 0.0 {
                Some((key.clone(), iv))
            } else {
                None
            }
        })
        .collect();

    if splittable.is_empty() {
        return base_report;
    }

    // Cap total sub-box count at 512 to guarantee bounded execution time
    let mut counts = vec![1usize; splittable.len()];
    let mut total_boxes = 1usize;
    for slot in &mut counts {
        let mut c = k;
        while c > 1 && total_boxes.saturating_mul(c) > 512 {
            c -= 1;
        }
        *slot = c;
        total_boxes = total_boxes.saturating_mul(c);
    }
    if total_boxes <= 1 {
        return base_report;
    }

    let mut hull: Option<IntervalF64> = None;
    let mut all_warnings: Vec<DomainWarning> = Vec::new();
    let mut any_definite_err: Option<CalcError> = None;
    let mut sub_map = cell_bounds.clone();

    for box_idx in 0..total_boxes {
        let mut rem = box_idx;
        for (dim, (key, iv)) in splittable.iter().enumerate() {
            let c = counts[dim];
            let slice_i = rem % c;
            rem /= c;
            let step = iv.width() / (c as f64);
            let sub_lo = if slice_i == 0 {
                iv.lo
            } else {
                next_down_f64(iv.lo + (slice_i as f64) * step).max(iv.lo)
            };
            let sub_hi = if slice_i + 1 == c {
                iv.hi
            } else {
                next_up_f64(iv.lo + ((slice_i + 1) as f64) * step).min(iv.hi)
            };
            sub_map.insert(
                key.clone(),
                IntervalF64 {
                    lo: sub_lo,
                    hi: sub_hi.max(sub_lo),
                },
            );
        }
        let rep = evaluate_expr_interval(expr, &sub_map);
        hull = Some(match hull {
            None => rep.bounds,
            Some(prev) => prev.hull(rep.bounds),
        });
        if any_definite_err.is_none() {
            any_definite_err = rep.definite_error;
        }
        for w in rep.warnings {
            if !all_warnings
                .iter()
                .any(|e| e.kind == w.kind && e.context == w.context)
            {
                all_warnings.push(w);
            }
        }
    }

    IntervalEvalReport {
        bounds: hull.unwrap_or(base_report.bounds),
        warnings: all_warnings,
        definite_error: any_definite_err,
        visited_cells: base_report.visited_cells,
    }
}

// ============================================================================
// 6. SI Dimensional / Unit Consistency Checker for Engineering Formulas
// ============================================================================

/// 7-component SI base unit dimension vector `[m, kg, s, A, K, mol, cd]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct UnitDim {
    /// Length (meter, `m`)
    pub m: i16,
    /// Mass (kilogram, `kg`)
    pub kg: i16,
    /// Time (second, `s`)
    pub s: i16,
    /// Electric current (ampere, `A`)
    pub a: i16,
    /// Thermodynamic temperature (kelvin, `K`)
    pub k: i16,
    /// Amount of substance (mole, `mol`)
    pub mol: i16,
    /// Luminous intensity (candela, `cd`)
    pub cd: i16,
}

impl UnitDim {
    pub const DIMENSIONLESS: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const METER: Self = Self {
        m: 1,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const KILOGRAM: Self = Self {
        m: 0,
        kg: 1,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const SECOND: Self = Self {
        m: 0,
        kg: 0,
        s: 1,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const AMPERE: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const KELVIN: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 1,
        mol: 0,
        cd: 0,
    };
    pub const MOLE: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 1,
        cd: 0,
    };
    pub const CANDELA: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 1,
    };

    // Common SI derived engineering dimensions
    pub const AREA: Self = Self {
        m: 2,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const VOLUME: Self = Self {
        m: 3,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const VELOCITY: Self = Self {
        m: 1,
        kg: 0,
        s: -1,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const ACCELERATION: Self = Self {
        m: 1,
        kg: 0,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const DENSITY: Self = Self {
        m: -3,
        kg: 1,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const HERTZ: Self = Self {
        m: 0,
        kg: 0,
        s: -1,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const NEWTON: Self = Self {
        m: 1,
        kg: 1,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const PASCAL: Self = Self {
        m: -1,
        kg: 1,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const JOULE: Self = Self {
        m: 2,
        kg: 1,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const WATT: Self = Self {
        m: 2,
        kg: 1,
        s: -3,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const COULOMB: Self = Self {
        m: 0,
        kg: 0,
        s: 1,
        a: 1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const VOLT: Self = Self {
        m: 2,
        kg: 1,
        s: -3,
        a: -1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const FARAD: Self = Self {
        m: -2,
        kg: -1,
        s: 4,
        a: 2,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const OHM: Self = Self {
        m: 2,
        kg: 1,
        s: -3,
        a: -2,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const SIEMENS: Self = Self {
        m: -2,
        kg: -1,
        s: 3,
        a: 2,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const WEBER: Self = Self {
        m: 2,
        kg: 1,
        s: -2,
        a: -1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const TESLA: Self = Self {
        m: 0,
        kg: 1,
        s: -2,
        a: -1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const HENRY: Self = Self {
        m: 2,
        kg: 1,
        s: -2,
        a: -2,
        k: 0,
        mol: 0,
        cd: 0,
    };

    #[inline]
    pub const fn is_dimensionless(self) -> bool {
        self.m == 0
            && self.kg == 0
            && self.s == 0
            && self.a == 0
            && self.k == 0
            && self.mol == 0
            && self.cd == 0
    }

    #[inline]
    pub const fn mul(self, rhs: Self) -> Self {
        Self {
            m: self.m + rhs.m,
            kg: self.kg + rhs.kg,
            s: self.s + rhs.s,
            a: self.a + rhs.a,
            k: self.k + rhs.k,
            mol: self.mol + rhs.mol,
            cd: self.cd + rhs.cd,
        }
    }

    #[inline]
    pub const fn div(self, rhs: Self) -> Self {
        Self {
            m: self.m - rhs.m,
            kg: self.kg - rhs.kg,
            s: self.s - rhs.s,
            a: self.a - rhs.a,
            k: self.k - rhs.k,
            mol: self.mol - rhs.mol,
            cd: self.cd - rhs.cd,
        }
    }

    #[inline]
    pub const fn pow_i16(self, exp: i16) -> Self {
        Self {
            m: self.m.saturating_mul(exp),
            kg: self.kg.saturating_mul(exp),
            s: self.s.saturating_mul(exp),
            a: self.a.saturating_mul(exp),
            k: self.k.saturating_mul(exp),
            mol: self.mol.saturating_mul(exp),
            cd: self.cd.saturating_mul(exp),
        }
    }

    /// Takes an exact integer `root`-th root (`root > 0`), returning `None` if any exponent
    /// is not evenly divisible by `root`.
    pub const fn root_i16(self, root: i16) -> Option<Self> {
        if root <= 0 {
            return None;
        }
        if self.m % root != 0
            || self.kg % root != 0
            || self.s % root != 0
            || self.a % root != 0
            || self.k % root != 0
            || self.mol % root != 0
            || self.cd % root != 0
        {
            return None;
        }
        Some(Self {
            m: self.m / root,
            kg: self.kg / root,
            s: self.s / root,
            a: self.a / root,
            k: self.k / root,
            mol: self.mol / root,
            cd: self.cd / root,
        })
    }

    /// Parses a compound unit string like `"m/s^2"`, `"kg*m^2/s^2"`, `"kW"`, `"MPa"`, `"N*m"`
    /// and returns its SI dimension (discarding the numeric scale factor).
    pub fn from_symbol(spec: &str) -> Result<Self, CalcError> {
        parse_unit_with_scale(spec).map(|(dim, _)| dim)
    }

    /// Formats the dimension in canonical SI base-unit notation (recognizing common named units).
    pub fn format_si(self) -> String {
        if self.is_dimensionless() {
            return "1".to_owned();
        }
        let named = match self {
            Self::NEWTON => Some("N"),
            Self::PASCAL => Some("Pa"),
            Self::JOULE => Some("J"),
            Self::WATT => Some("W"),
            Self::HERTZ => Some("Hz"),
            Self::VOLT => Some("V"),
            Self::OHM => Some("Ohm"),
            Self::COULOMB => Some("C"),
            Self::FARAD => Some("F"),
            Self::TESLA => Some("T"),
            Self::WEBER => Some("Wb"),
            Self::HENRY => Some("H"),
            _ => None,
        };
        if let Some(sym) = named {
            return sym.to_owned();
        }
        let parts = [
            ("kg", self.kg),
            ("m", self.m),
            ("s", self.s),
            ("A", self.a),
            ("K", self.k),
            ("mol", self.mol),
            ("cd", self.cd),
        ];
        let mut num = Vec::new();
        let mut den = Vec::new();
        for (sym, exp) in parts {
            if exp == 1 {
                num.push(sym.to_owned());
            } else if exp > 1 {
                num.push(format!("{}^{}", sym, exp));
            } else if exp == -1 {
                den.push(sym.to_owned());
            } else if exp < -1 {
                den.push(format!("{}^{}", sym, -exp));
            }
        }
        let num_str = if num.is_empty() {
            "1".to_owned()
        } else {
            num.join("*")
        };
        if den.is_empty() {
            num_str
        } else {
            format!("{}/{}", num_str, den.join("*"))
        }
    }
}

/// Looks up a single atomic unit token (e.g. `"m"`, `"km"`, `"MPa"`, `"kWh"`, `"ft"`, `"psi"`)
/// returning `(si_dimension, factor_to_si_base)`.
fn lookup_atomic_unit(token: &str) -> Option<(UnitDim, f64)> {
    match token {
        "1" | "" | "rad" | "sr" => Some((UnitDim::DIMENSIONLESS, 1.0)),
        "deg" => Some((UnitDim::DIMENSIONLESS, PI / 180.0)),
        "%" => Some((UnitDim::DIMENSIONLESS, 0.01)),
        // Length
        "nm" => Some((UnitDim::METER, 1e-9)),
        "um" => Some((UnitDim::METER, 1e-6)),
        "mm" => Some((UnitDim::METER, 1e-3)),
        "cm" => Some((UnitDim::METER, 1e-2)),
        "m" => Some((UnitDim::METER, 1.0)),
        "km" => Some((UnitDim::METER, 1e3)),
        "in" => Some((UnitDim::METER, 0.0254)),
        "ft" => Some((UnitDim::METER, 0.3048)),
        "yd" => Some((UnitDim::METER, 0.9144)),
        "mi" => Some((UnitDim::METER, 1609.344)),
        // Mass
        "mg" => Some((UnitDim::KILOGRAM, 1e-6)),
        "g" => Some((UnitDim::KILOGRAM, 1e-3)),
        "kg" => Some((UnitDim::KILOGRAM, 1.0)),
        "t" | "tonne" => Some((UnitDim::KILOGRAM, 1e3)),
        "lb" | "lbm" => Some((UnitDim::KILOGRAM, 0.453_592_37)),
        // Time
        "ns" => Some((UnitDim::SECOND, 1e-9)),
        "us" => Some((UnitDim::SECOND, 1e-6)),
        "ms" => Some((UnitDim::SECOND, 1e-3)),
        "s" | "sec" => Some((UnitDim::SECOND, 1.0)),
        "min" => Some((UnitDim::SECOND, 60.0)),
        "h" | "hr" => Some((UnitDim::SECOND, 3600.0)),
        "day" => Some((UnitDim::SECOND, 86400.0)),
        // Electrical & thermal
        "mA" => Some((UnitDim::AMPERE, 1e-3)),
        "A" => Some((UnitDim::AMPERE, 1.0)),
        "K" => Some((UnitDim::KELVIN, 1.0)),
        "mol" => Some((UnitDim::MOLE, 1.0)),
        "cd" => Some((UnitDim::CANDELA, 1.0)),
        // Frequency
        "Hz" => Some((UnitDim::HERTZ, 1.0)),
        "kHz" => Some((UnitDim::HERTZ, 1e3)),
        "MHz" => Some((UnitDim::HERTZ, 1e6)),
        "GHz" => Some((UnitDim::HERTZ, 1e9)),
        // Force
        "N" => Some((UnitDim::NEWTON, 1.0)),
        "kN" => Some((UnitDim::NEWTON, 1e3)),
        "MN" => Some((UnitDim::NEWTON, 1e6)),
        "lbf" => Some((UnitDim::NEWTON, 4.448_221_615_260_5)),
        // Pressure
        "Pa" => Some((UnitDim::PASCAL, 1.0)),
        "kPa" => Some((UnitDim::PASCAL, 1e3)),
        "MPa" => Some((UnitDim::PASCAL, 1e6)),
        "GPa" => Some((UnitDim::PASCAL, 1e9)),
        "bar" => Some((UnitDim::PASCAL, 1e5)),
        "atm" => Some((UnitDim::PASCAL, 101_325.0)),
        "psi" => Some((UnitDim::PASCAL, 6_894.757_293_168)),
        // Energy
        "J" => Some((UnitDim::JOULE, 1.0)),
        "kJ" => Some((UnitDim::JOULE, 1e3)),
        "MJ" => Some((UnitDim::JOULE, 1e6)),
        "Wh" => Some((UnitDim::JOULE, 3_600.0)),
        "kWh" => Some((UnitDim::JOULE, 3_600_000.0)),
        "cal" => Some((UnitDim::JOULE, 4.184)),
        "kcal" => Some((UnitDim::JOULE, 4_184.0)),
        // Power
        "mW" => Some((UnitDim::WATT, 1e-3)),
        "W" => Some((UnitDim::WATT, 1.0)),
        "kW" => Some((UnitDim::WATT, 1e3)),
        "MW" => Some((UnitDim::WATT, 1e6)),
        "hp" => Some((UnitDim::WATT, 745.699_871_582_270_2)),
        // Electromagnetism
        "C" => Some((UnitDim::COULOMB, 1.0)),
        "mV" => Some((UnitDim::VOLT, 1e-3)),
        "V" => Some((UnitDim::VOLT, 1.0)),
        "kV" => Some((UnitDim::VOLT, 1e3)),
        "uF" => Some((UnitDim::FARAD, 1e-6)),
        "F" => Some((UnitDim::FARAD, 1.0)),
        "Ohm" => Some((UnitDim::OHM, 1.0)),
        "kOhm" => Some((UnitDim::OHM, 1e3)),
        "MOhm" => Some((UnitDim::OHM, 1e6)),
        "S" => Some((UnitDim::SIEMENS, 1.0)),
        "Wb" => Some((UnitDim::WEBER, 1.0)),
        "T" => Some((UnitDim::TESLA, 1.0)),
        "H" => Some((UnitDim::HENRY, 1.0)),
        // Volume
        "L" => Some((UnitDim::VOLUME, 1e-3)),
        "mL" => Some((UnitDim::VOLUME, 1e-6)),
        _ => None,
    }
}

/// Parses a compound engineering unit expression such as `"kg*m^2/s^2"`, `"km/h"`, `"N*m"`,
/// or `"W/m^2"` into `(UnitDim, scale_factor_to_si_base)`.
pub fn parse_unit_with_scale(spec: &str) -> Result<(UnitDim, f64), CalcError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Ok((UnitDim::DIMENSIONLESS, 1.0));
    }
    let mut dim = UnitDim::DIMENSIONLESS;
    let mut scale = 1.0f64;
    let mut in_denom = false;

    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'*' {
            i += 1;
            continue;
        }
        if bytes[i] == b'/' {
            in_denom = true;
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'*'
            && bytes[i] != b'/'
            && bytes[i] != b'^'
        {
            i += 1;
        }
        let token = &trimmed[start..i];
        let (atom_dim, atom_scale) = lookup_atomic_unit(token).ok_or(CalcError::Value)?;

        let mut exp: i16 = 1;
        if i < bytes.len() && bytes[i] == b'^' {
            i += 1;
            let exp_start = i;
            if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            exp = trimmed[exp_start..i]
                .parse::<i16>()
                .map_err(|_| CalcError::Value)?;
        }
        let signed_exp = if in_denom { -exp } else { exp };
        dim = dim.mul(atom_dim.pow_i16(signed_exp));
        scale *= atom_scale.powi(signed_exp as i32);
    }

    Ok((dim, scale))
}

/// Converts a scalar quantity `value` from `from_unit` to `to_unit`, failing with
/// `CalcError::Value` if the two units are dimensionally incompatible.
pub fn convert_value_between_units(
    value: f64,
    from_unit: &str,
    to_unit: &str,
) -> Result<f64, CalcError> {
    if !value.is_finite() {
        return Err(CalcError::Num);
    }
    let (d_from, s_from) = parse_unit_with_scale(from_unit)?;
    let (d_to, s_to) = parse_unit_with_scale(to_unit)?;
    if d_from != d_to {
        return Err(CalcError::Value);
    }
    Ok(value * (s_from / s_to))
}

/// Categories of dimensional/unit inconsistencies detected in an engineering formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitConflictKind {
    AdditionMismatch,
    ComparisonMismatch,
    NonDimensionlessTranscendentalArg,
    NonDimensionlessExponent,
    NonConstantExponentWithUnits,
    FractionalUnitRoot,
    BranchUnitMismatch,
    RangeUnitMismatch,
    UnknownCellUnit,
    IncompatibleFunctionArgs,
}

/// Diagnostic item emitted by the dimensional consistency checker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitDiagnostic {
    pub kind: UnitConflictKind,
    pub message: String,
    pub expected: Option<UnitDim>,
    pub actual: Option<UnitDim>,
}

/// Result of dimensional inference over a formula `Expr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitInferenceReport {
    pub inferred: Option<UnitDim>,
    pub diagnostics: Vec<UnitDiagnostic>,
    pub is_consistent: bool,
}

/// Infers the SI dimension of `expr` given known cell dimensions in `cell_units`,
/// reporting all dimensional homogeneity violations (e.g., adding meters to seconds,
/// passing dimensioned values to `SIN`/`EXP`/`LN`, or taking `SQRT` of odd-exponent units).
pub fn infer_expr_unit(
    expr: &Expr,
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
) -> UnitInferenceReport {
    let mut diagnostics = Vec::new();
    let inferred = infer_unit_rec(expr, cell_units, &mut diagnostics, 0);
    let is_consistent = diagnostics.is_empty() && inferred.is_some();
    UnitInferenceReport {
        inferred,
        diagnostics,
        is_consistent,
    }
}

fn infer_unit_rec(
    expr: &Expr,
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
    diags: &mut Vec<UnitDiagnostic>,
    depth: usize,
) -> Option<UnitDim> {
    if depth > MAX_SYMBOLIC_DEPTH {
        return None;
    }
    match expr {
        Expr::Number(_) | Expr::Bool(_) => Some(UnitDim::DIMENSIONLESS),
        Expr::Cell(q, a) => {
            let key = CellRefKey {
                sheet: q.clone(),
                addr: a.addr,
            };
            if let Some(&dim) = cell_units.get(&key) {
                Some(dim)
            } else {
                diags.push(UnitDiagnostic {
                    kind: UnitConflictKind::UnknownCellUnit,
                    message: format!("cell {} has no assigned SI unit", key.format_a1()),
                    expected: None,
                    actual: None,
                });
                None
            }
        }
        Expr::Paren(e)
        | Expr::UnaryPlus(e)
        | Expr::UnaryNeg(e)
        | Expr::Percent(e)
        | Expr::ImplicitIntersect(e) => infer_unit_rec(e, cell_units, diags, depth + 1),
        Expr::Binary(op, l, r) => {
            let dl = infer_unit_rec(l, cell_units, diags, depth + 1);
            let dr = infer_unit_rec(r, cell_units, diags, depth + 1);
            match op {
                BinOp::Add | BinOp::Sub => match (dl, dr) {
                    (Some(a), Some(b)) => {
                        if a == b {
                            Some(a)
                        } else {
                            diags.push(UnitDiagnostic {
                                kind: UnitConflictKind::AdditionMismatch,
                                message: format!(
                                    "cannot add/subtract incompatible units '{}' and '{}'",
                                    a.format_si(),
                                    b.format_si()
                                ),
                                expected: Some(a),
                                actual: Some(b),
                            });
                            None
                        }
                    }
                    _ => None,
                },
                BinOp::Mul => match (dl, dr) {
                    (Some(a), Some(b)) => Some(a.mul(b)),
                    _ => None,
                },
                BinOp::Div => match (dl, dr) {
                    (Some(a), Some(b)) => Some(a.div(b)),
                    _ => None,
                },
                BinOp::Pow => infer_power_unit(dl, dr, r, diags),
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if let (Some(a), Some(b)) = (dl, dr) {
                        if a != b {
                            diags.push(UnitDiagnostic {
                                kind: UnitConflictKind::ComparisonMismatch,
                                message: format!(
                                    "cannot compare incompatible units '{}' and '{}'",
                                    a.format_si(),
                                    b.format_si()
                                ),
                                expected: Some(a),
                                actual: Some(b),
                            });
                        }
                    }
                    Some(UnitDim::DIMENSIONLESS)
                }
                BinOp::Concat => Some(UnitDim::DIMENSIONLESS),
            }
        }
        Expr::Call(name, args) => infer_call_unit(name, args, cell_units, diags, depth + 1),
        _ => None,
    }
}

/// Evaluates a constant rational/float exponent expression (no cell refs) for `base ^ exp`.
fn eval_const_exponent(exp_expr: &Expr) -> Option<f64> {
    let empty = BTreeMap::new();
    if !collect_referenced_cells(exp_expr).is_empty() {
        return None;
    }
    eval_numeric_expr(exp_expr, &empty).ok()
}

fn infer_power_unit(
    base_dim: Option<UnitDim>,
    exp_dim: Option<UnitDim>,
    exp_expr: &Expr,
    diags: &mut Vec<UnitDiagnostic>,
) -> Option<UnitDim> {
    if let Some(ed) = exp_dim {
        if !ed.is_dimensionless() {
            diags.push(UnitDiagnostic {
                kind: UnitConflictKind::NonDimensionlessExponent,
                message: format!("exponent must be dimensionless, got '{}'", ed.format_si()),
                expected: Some(UnitDim::DIMENSIONLESS),
                actual: Some(ed),
            });
            return None;
        }
    }
    let bd = base_dim?;
    if bd.is_dimensionless() {
        return Some(UnitDim::DIMENSIONLESS);
    }
    let Some(exp_val) = eval_const_exponent(exp_expr) else {
        diags.push(UnitDiagnostic {
            kind: UnitConflictKind::NonConstantExponentWithUnits,
            message: format!(
                "dimensioned base '{}' raised to non-constant exponent",
                bd.format_si()
            ),
            expected: None,
            actual: Some(bd),
        });
        return None;
    };
    if is_int_f64(exp_val) && exp_val.abs() <= 100.0 {
        return Some(bd.pow_i16(exp_val.round() as i16));
    }
    // Check small rational exponents p/q with q in 2..=6 (e.g., 0.5 = 1/2, 1.5 = 3/2, 1/3)
    for q in 2..=6i16 {
        let p_f = exp_val * (q as f64);
        if is_int_f64(p_f) && p_f.abs() <= 100.0 {
            let p = p_f.round() as i16;
            let raised = bd.pow_i16(p);
            if let Some(rooted) = raised.root_i16(q) {
                return Some(rooted);
            }
        }
    }
    diags.push(UnitDiagnostic {
        kind: UnitConflictKind::FractionalUnitRoot,
        message: format!(
            "cannot raise unit '{}' to fractional power {}",
            bd.format_si(),
            exp_val
        ),
        expected: None,
        actual: Some(bd),
    });
    None
}

fn collect_arg_units(
    args: &[Expr],
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
    diags: &mut Vec<UnitDiagnostic>,
    depth: usize,
) -> Vec<Option<UnitDim>> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(q, a1, a2) => {
                if let Ok(keys) = expand_range_keys(q, a1, a2) {
                    for k in keys {
                        if let Some(&dim) = cell_units.get(&k) {
                            out.push(Some(dim));
                        } else {
                            diags.push(UnitDiagnostic {
                                kind: UnitConflictKind::UnknownCellUnit,
                                message: format!(
                                    "cell {} in range has no assigned SI unit",
                                    k.format_a1()
                                ),
                                expected: None,
                                actual: None,
                            });
                            out.push(None);
                        }
                    }
                }
            }
            Expr::Omitted => {}
            other => out.push(infer_unit_rec(other, cell_units, diags, depth + 1)),
        }
    }
    out
}

fn infer_call_unit(
    name: &str,
    args: &[Expr],
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
    diags: &mut Vec<UnitDiagnostic>,
    depth: usize,
) -> Option<UnitDim> {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "PI" => Some(UnitDim::DIMENSIONLESS),
        "ABS" if args.len() == 1 => infer_unit_rec(&args[0], cell_units, diags, depth),
        "SIGN" if args.len() == 1 => {
            let _ = infer_unit_rec(&args[0], cell_units, diags, depth);
            Some(UnitDim::DIMENSIONLESS)
        }
        "SQRT" if args.len() == 1 => {
            let d = infer_unit_rec(&args[0], cell_units, diags, depth)?;
            match d.root_i16(2) {
                Some(rooted) => Some(rooted),
                None => {
                    diags.push(UnitDiagnostic {
                        kind: UnitConflictKind::FractionalUnitRoot,
                        message: format!(
                            "SQRT requires even SI exponents, got '{}'",
                            d.format_si()
                        ),
                        expected: None,
                        actual: Some(d),
                    });
                    None
                }
            }
        }
        "POWER" if args.len() == 2 => {
            let bd = infer_unit_rec(&args[0], cell_units, diags, depth);
            let ed = infer_unit_rec(&args[1], cell_units, diags, depth);
            infer_power_unit(bd, ed, &args[1], diags)
        }
        "EXP" | "LN" | "LOG" | "LOG10" | "SIN" | "COS" | "TAN" | "ASIN" | "ACOS" | "ATAN"
        | "SINH" | "COSH" | "TANH" => {
            for arg in args {
                if let Some(d) = infer_unit_rec(arg, cell_units, diags, depth) {
                    if !d.is_dimensionless() {
                        diags.push(UnitDiagnostic {
                            kind: UnitConflictKind::NonDimensionlessTranscendentalArg,
                            message: format!(
                                "{} requires dimensionless argument, got '{}'",
                                up,
                                d.format_si()
                            ),
                            expected: Some(UnitDim::DIMENSIONLESS),
                            actual: Some(d),
                        });
                    }
                }
            }
            Some(UnitDim::DIMENSIONLESS)
        }
        "ATAN2" if args.len() == 2 => {
            let dx = infer_unit_rec(&args[0], cell_units, diags, depth);
            let dy = infer_unit_rec(&args[1], cell_units, diags, depth);
            if let (Some(a), Some(b)) = (dx, dy) {
                if a != b {
                    diags.push(UnitDiagnostic {
                        kind: UnitConflictKind::IncompatibleFunctionArgs,
                        message: format!(
                            "ATAN2 operands must share the same unit, got '{}' and '{}'",
                            a.format_si(),
                            b.format_si()
                        ),
                        expected: Some(a),
                        actual: Some(b),
                    });
                }
            }
            Some(UnitDim::DIMENSIONLESS)
        }
        "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" => {
            let dims = collect_arg_units(args, cell_units, diags, depth);
            let mut expected: Option<UnitDim> = None;
            let mut mismatch = false;
            for d_opt in dims {
                let Some(d) = d_opt else {
                    mismatch = true;
                    continue;
                };
                match expected {
                    None => expected = Some(d),
                    Some(exp) if exp != d => {
                        diags.push(UnitDiagnostic {
                            kind: UnitConflictKind::RangeUnitMismatch,
                            message: format!(
                                "{} received mixed units '{}' and '{}'",
                                up,
                                exp.format_si(),
                                d.format_si()
                            ),
                            expected: Some(exp),
                            actual: Some(d),
                        });
                        mismatch = true;
                    }
                    _ => {}
                }
            }
            if mismatch {
                None
            } else {
                expected
            }
        }
        "PRODUCT" => {
            let dims = collect_arg_units(args, cell_units, diags, depth);
            let mut acc = UnitDim::DIMENSIONLESS;
            for d_opt in dims {
                acc = acc.mul(d_opt?);
            }
            Some(acc)
        }
        "IF" if args.len() == 2 || args.len() == 3 => {
            let _ = infer_unit_rec(&args[0], cell_units, diags, depth);
            let dt = infer_unit_rec(&args[1], cell_units, diags, depth);
            let df = if args.len() == 3 {
                infer_unit_rec(&args[2], cell_units, diags, depth)
            } else {
                Some(UnitDim::DIMENSIONLESS)
            };
            match (dt, df) {
                (Some(a), Some(b)) => {
                    if a == b {
                        Some(a)
                    } else {
                        diags.push(UnitDiagnostic {
                            kind: UnitConflictKind::BranchUnitMismatch,
                            message: format!(
                                "IF branches return incompatible units '{}' and '{}'",
                                a.format_si(),
                                b.format_si()
                            ),
                            expected: Some(a),
                            actual: Some(b),
                        });
                        None
                    }
                }
                _ => None,
            }
        }
        _ => {
            diags.push(UnitDiagnostic {
                kind: UnitConflictKind::IncompatibleFunctionArgs,
                message: format!("unknown unit rule for function {}", up),
                expected: None,
                actual: None,
            });
            None
        }
    }
}

// ============================================================================
// 7. Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse_formula;

    fn cell(a1: &str) -> CellRefKey {
        CellRefKey::from_a1(a1).unwrap()
    }

    fn central_fd(expr: &Expr, var: &CellRefKey, pt: &BTreeMap<CellRefKey, f64>, h: f64) -> f64 {
        let mut p_hi = pt.clone();
        let mut p_lo = pt.clone();
        let x0 = pt[var];
        p_hi.insert(var.clone(), x0 + h);
        p_lo.insert(var.clone(), x0 - h);
        let f_hi = eval_numeric_expr(expr, &p_hi).unwrap();
        let f_lo = eval_numeric_expr(expr, &p_lo).unwrap();
        (f_hi - f_lo) / (2.0 * h)
    }

    #[test]
    fn symbolic_differentiation_matches_finite_differences_across_all_supported_functions() {
        let x = cell("A1");
        let y = cell("B1");
        let mut pt = BTreeMap::new();
        pt.insert(x.clone(), 0.45);
        pt.insert(y.clone(), 1.35);

        let formulas = [
            "=A1^3 - 4*A1^2 + 7*A1 - 9",
            "=(A1 * B1 + 2) / (A1^2 + B1)",
            "=EXP(A1 * B1) + LN(A1 + 2)",
            "=LOG(A1 + 2, 3) + LOG10(A1 + 5)",
            "=LOG(A1 + 2, B1 + 1)",
            "=SQRT(A1^2 + B1^2)",
            "=SIN(A1) * COS(B1) + TAN(A1)",
            "=ASIN(A1) + ACOS(A1) + ATAN(A1 * B1)",
            "=ATAN2(A1 + 1, B1)",
            "=SINH(A1) + COSH(A1) + TANH(A1 * B1)",
            "=ABS(A1 - 1) + POWER(A1 + 1, B1)",
            "=A1 ^ (B1 + 1) + 2 ^ A1",
            "=SUM(A1:B1, A1^2)",
            "=AVERAGE(A1:B1, 3*A1)",
            "=PRODUCT(A1, B1, A1 + 1)",
        ];

        for raw in formulas {
            let expr = parse_formula(raw).unwrap();
            let d_dx = differentiate_expr(&expr, &x).unwrap();
            let sym_val = eval_numeric_expr(&d_dx, &pt).unwrap();
            let num_val = central_fd(&expr, &x, &pt, 1e-6);
            assert!(
                (sym_val - num_val).abs() < 1e-5,
                "mismatch for {}: sym={} vs fd={}",
                raw,
                sym_val,
                num_val
            );
        }
    }

    #[test]
    fn simplifier_canonicalizes_identities_zero_absorption_powers_and_like_terms() {
        let e1 = parse_formula("=2*A1 + 3*A1 - A1 + 0 + (B1 - B1)").unwrap();
        let s1 = simplify_expr(&e1);
        let mut pt = BTreeMap::new();
        pt.insert(cell("A1"), 7.0);
        pt.insert(cell("B1"), 99.0);
        assert!((eval_numeric_expr(&s1, &pt).unwrap() - 28.0).abs() < 1e-12);
        assert!(!expr_depends_on_cell(&s1, &cell("B1")));

        // Zero absorption and power folding
        let e2 = parse_formula("=(A1^2)^3 * A1^4 / A1^8 + 0 * SIN(B1)").unwrap();
        let s2 = simplify_expr(&e2);
        // Should collapse to A1^2
        assert!((eval_numeric_expr(&s2, &pt).unwrap() - 49.0).abs() < 1e-12);
        assert!(ast_expr_size(&s2) <= 4);

        // Commutative equivalence: (B1 + A1) * 1 == A1 + B1
        let a = simplify_expr(&parse_formula("=(B1 + A1) * 1 + 0").unwrap());
        let b = simplify_expr(&parse_formula("=A1 + B1").unwrap());
        assert!(expr_structurally_equal(&a, &b));

        // Transcendental reductions: LN(EXP(A1)) + EXP(LN(B1)) -> A1 + B1
        let t = simplify_expr(&parse_formula("=LN(EXP(A1)) + EXP(LN(B1))").unwrap());
        assert!(expr_structurally_equal(&t, &b));

        // Polynomial expansion
        let exp_p = expand_expr(&parse_formula("=(A1 + 2)^2 - (A1^2 + 4*A1)").unwrap());
        assert!(expr_structurally_equal(&exp_p, &Expr::Number(4.0)));
    }

    #[test]
    fn symbolic_jacobian_hessian_taylor_and_newton_raphson_solver_converge() {
        let x = cell("A1");
        let y = cell("B1");
        // Nonlinear system: x^2 + y^2 - 25 = 0, x - y - 1 = 0 -> positive root (4, 3)
        let f1 = parse_formula("=A1^2 + B1^2 - 25").unwrap();
        let f2 = parse_formula("=A1 - B1 - 1").unwrap();

        let jac =
            build_symbolic_jacobian(&[f1.clone(), f2.clone()], &[x.clone(), y.clone()]).unwrap();
        let mut pt = BTreeMap::new();
        pt.insert(x.clone(), 4.0);
        pt.insert(y.clone(), 3.0);
        let j_val = jac.evaluate(&pt).unwrap();
        assert!((j_val.get(0, 0) - 8.0).abs() < 1e-12);
        assert!((j_val.get(0, 1) - 6.0).abs() < 1e-12);
        assert!((j_val.get(1, 0) - 1.0).abs() < 1e-12);
        assert!((j_val.get(1, 1) + 1.0).abs() < 1e-12);

        let sol = newton_raphson_solve_system(
            &[f1, f2],
            &[x.clone(), y.clone()],
            &[2.0, 1.0],
            &BTreeMap::new(),
            30,
            1e-12,
        )
        .unwrap();
        assert!(sol.converged);
        assert!((sol.values[&x] - 4.0).abs() < 1e-10);
        assert!((sol.values[&y] - 3.0).abs() < 1e-10);

        // Hessian of x^3 + 2*x*y + y^2 at (2, 3): [[12, 2], [2, 2]]
        let obj = parse_formula("=A1^3 + 2*A1*B1 + B1^2").unwrap();
        let hess = build_symbolic_hessian(&obj, &[x.clone(), y.clone()]).unwrap();
        let mut pt2 = BTreeMap::new();
        pt2.insert(x.clone(), 2.0);
        pt2.insert(y.clone(), 3.0);
        let h_val = hess.evaluate(&pt2).unwrap();
        assert!((h_val.get(0, 0) - 12.0).abs() < 1e-10);
        assert!((h_val.get(0, 1) - 2.0).abs() < 1e-10);
        assert!((h_val.get(1, 0) - 2.0).abs() < 1e-10);
        assert!((h_val.get(1, 1) - 2.0).abs() < 1e-10);

        // Taylor expansion of EXP(A1) around 0 to degree 4 evaluated at 0.2
        let exp_e = parse_formula("=EXP(A1)").unwrap();
        let tay = taylor_expand_1d(&exp_e, &x, 0.0, 4).unwrap();
        let mut pt3 = BTreeMap::new();
        pt3.insert(x, 0.2);
        let approx = eval_numeric_expr(&tay, &pt3).unwrap();
        assert!((approx - 0.2f64.exp()).abs() < 1e-5);
    }

    #[test]
    fn interval_arithmetic_encloses_true_values_and_catches_domain_and_div_zero_risks() {
        // Soundness check for sin/cos extrema and arithmetic
        let iv_angle = IntervalF64::new(0.0, 2.0).unwrap();
        let s = iv_angle.sin();
        assert!(s.lo <= 0.0 && s.hi >= 1.0); // Contains pi/2 -> max is 1.0
        let c = iv_angle.cos();
        assert!(c.lo <= 2.0f64.cos() && c.hi >= 1.0); // Contains 0 -> max is 1.0

        // Static analyzer catches possible division by zero
        let mut bounds = BTreeMap::new();
        bounds.insert(cell("A1"), IntervalF64::new(1.0, 5.0).unwrap());
        bounds.insert(cell("B1"), IntervalF64::new(-1.0, 2.0).unwrap());

        let div_expr = parse_formula("=A1 / B1").unwrap();
        let rep_div = evaluate_expr_interval(&div_expr, &bounds);
        assert!(rep_div.has_div_by_zero_risk());

        // Static analyzer catches definite negative SQRT and possible non-positive LN
        let bad_sqrt = parse_formula("=SQRT(-2 - A1)").unwrap();
        let rep_sqrt = evaluate_expr_interval(&bad_sqrt, &bounds);
        assert_eq!(rep_sqrt.definite_error, Some(CalcError::Num));
        assert!(rep_sqrt
            .warnings
            .iter()
            .any(|w| w.kind == DomainIssueKind::DefiniteNegativeSqrt));

        let risk_ln = parse_formula("=LN(B1)").unwrap();
        let rep_ln = evaluate_expr_interval(&risk_ln, &bounds);
        assert!(rep_ln
            .warnings
            .iter()
            .any(|w| w.kind == DomainIssueKind::PossibleNonPositiveLog));

        // Subdivision refinement tightens dependency-problem formula A1 * (1 - A1) on [0, 1]
        // Exact range is [0, 0.25]; naive interval eval yields [0, 1]
        let dep_expr = parse_formula("=A1 * (1 - A1)").unwrap();
        let mut unit_bounds = BTreeMap::new();
        unit_bounds.insert(cell("A1"), IntervalF64::new(0.0, 1.0).unwrap());
        let naive = evaluate_expr_interval(&dep_expr, &unit_bounds);
        let refined = refine_interval_subdivision(&dep_expr, &unit_bounds, 32);
        assert!(refined.is_guaranteed_safe());
        assert!(refined.bounds.width() < naive.bounds.width() * 0.4);
        // Verify sound enclosure for sample points in [0, 1]
        for k in 0..=20 {
            let v = (k as f64) / 20.0;
            let exact = v * (1.0 - v);
            assert!(refined.bounds.contains(exact));
        }
    }

    #[test]
    fn dimensional_unit_checker_validates_physics_formulas_and_detects_mismatches() {
        let mut units = BTreeMap::new();
        units.insert(cell("A1"), UnitDim::KILOGRAM); // mass
        units.insert(cell("B1"), UnitDim::VELOCITY); // velocity m/s
        units.insert(cell("C1"), UnitDim::METER); // length m
        units.insert(cell("D1"), UnitDim::SECOND); // time s
        units.insert(cell("E1"), UnitDim::AREA); // area m^2

        // Kinetic energy: 0.5 * m * v^2 -> Joules
        let ke = parse_formula("=0.5 * A1 * B1^2").unwrap();
        let rep_ke = infer_expr_unit(&ke, &units);
        assert!(rep_ke.is_consistent);
        assert_eq!(rep_ke.inferred, Some(UnitDim::JOULE));

        // SQRT(Area) -> Length (meter)
        let side = parse_formula("=SQRT(E1)").unwrap();
        let rep_side = infer_expr_unit(&side, &units);
        assert!(rep_side.is_consistent);
        assert_eq!(rep_side.inferred, Some(UnitDim::METER));

        // Invalid: adding length + time -> AdditionMismatch
        let bad_add = parse_formula("=C1 + D1").unwrap();
        let rep_add = infer_expr_unit(&bad_add, &units);
        assert!(!rep_add.is_consistent);
        assert!(rep_add
            .diagnostics
            .iter()
            .any(|d| d.kind == UnitConflictKind::AdditionMismatch));

        // Invalid: SIN(length) -> NonDimensionlessTranscendentalArg
        let bad_sin = parse_formula("=SIN(C1)").unwrap();
        let rep_sin = infer_expr_unit(&bad_sin, &units);
        assert!(!rep_sin.is_consistent);
        assert!(rep_sin
            .diagnostics
            .iter()
            .any(|d| d.kind == UnitConflictKind::NonDimensionlessTranscendentalArg));

        // Invalid: SQRT(meter) -> FractionalUnitRoot
        let bad_root = parse_formula("=SQRT(C1)").unwrap();
        let rep_root = infer_expr_unit(&bad_root, &units);
        assert!(!rep_root.is_consistent);
        assert!(rep_root
            .diagnostics
            .iter()
            .any(|d| d.kind == UnitConflictKind::FractionalUnitRoot));

        // Compound unit parser & conversion: 36 km/h == 10 m/s
        let mps = convert_value_between_units(36.0, "km/h", "m/s").unwrap();
        assert!((mps - 10.0).abs() < 1e-12);
        assert_eq!(UnitDim::from_symbol("kg*m^2/s^2").unwrap(), UnitDim::JOULE);
        // Incompatible conversion rejected
        assert!(convert_value_between_units(10.0, "m/s", "kg").is_err());
    }
}
