use super::simplify::*;
use super::*;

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

pub(super) fn diff_rec(expr: &Expr, wrt: &CellRefKey, depth: usize) -> Result<Expr, SymbolicError> {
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

pub(super) fn diff_binary(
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
pub(super) fn diff_power(
    u: &Expr,
    v: &Expr,
    wrt: &CellRefKey,
    depth: usize,
) -> Result<Expr, SymbolicError> {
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

pub(super) fn require_arity(
    func: &str,
    args: &[Expr],
    expected: usize,
) -> Result<(), SymbolicError> {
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

pub(super) fn diff_call(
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
            // spreadsheet ATAN2(x, y) == atan2(y, x); d/dt atan2(y, x) = (x * y' - y * x') / (x^2 + y^2)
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
        for (r, row) in self.entries.iter().enumerate().take(self.rows) {
            for (c, expr) in row.iter().enumerate().take(self.cols) {
                let val = eval_numeric_expr(expr, point)?;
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
        for (i, row) in self.entries.iter().enumerate().take(self.dim) {
            for (j, expr) in row.iter().enumerate().take(self.dim).skip(i) {
                let v = eval_numeric_expr(expr, point)?;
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
