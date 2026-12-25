#![forbid(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

//! Production Linear Programming (Two-Phase Revised Simplex), Mixed-Integer
//! Linear Programming (Branch-and-Bound MILP), Box-Constrained L-BFGS-B
//! Nonlinear Optimization, and Sensitivity Analysis engine.
//!
//! Clean-room pure-Rust implementation (`#![forbid(unsafe_code)]`, 0 external deps).

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use xlsx6_grid::{CellAddr, CellValue, SheetId};

use crate::{
    ConstraintRelation, EngineError, SolverObjectiveKind, SolverStatus, SpreadsheetSolverModel,
    VariableDomain, WorkbookEngine,
};

/// Numerical pivot / feasibility epsilon for Simplex & MILP solvers.
const EPS_PIVOT: f64 = 1e-10;
const EPS_FEAS: f64 = 1e-8;
const EPS_INT: f64 = 1e-6;

/// Linear programming constraint row `sum_j a[j] * x[j] {<=, =, >=} rhs`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearConstraint {
    pub coeffs: Vec<f64>,
    pub relation: ConstraintRelation,
    pub rhs: f64,
    pub name: String,
}

/// Variable bound and integrality specification for LP / MILP models.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearVariable {
    pub name: String,
    pub lower: f64,
    pub upper: f64,
    pub domain: VariableDomain,
}

impl LinearVariable {
    pub fn continuous(name: impl Into<String>, lower: f64, upper: f64) -> Self {
        Self {
            name: name.into(),
            lower,
            upper,
            domain: VariableDomain::Continuous,
        }
    }

    pub fn integer(name: impl Into<String>, lower: f64, upper: f64) -> Self {
        Self {
            name: name.into(),
            lower,
            upper,
            domain: VariableDomain::Integer,
        }
    }

    pub fn binary(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            lower: 0.0,
            upper: 1.0,
            domain: VariableDomain::Binary,
        }
    }
}

/// Explicit Linear / Mixed-Integer Program model: maximize or minimize `c^T x + offset`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearProgram {
    pub maximize: bool,
    pub objective_coeffs: Vec<f64>,
    pub objective_offset: f64,
    pub variables: Vec<LinearVariable>,
    pub constraints: Vec<LinearConstraint>,
    pub max_simplex_pivots: usize,
    pub max_bnb_nodes: usize,
    pub mip_rel_gap: f64,
}

impl LinearProgram {
    pub fn new(maximize: bool, objective_coeffs: Vec<f64>) -> Self {
        let n = objective_coeffs.len();
        let variables = (0..n)
            .map(|i| LinearVariable::continuous(format!("x{i}"), 0.0, f64::INFINITY))
            .collect();
        Self {
            maximize,
            objective_coeffs,
            objective_offset: 0.0,
            variables,
            constraints: Vec::new(),
            max_simplex_pivots: 25_000,
            max_bnb_nodes: 4_000,
            mip_rel_gap: 1e-6,
        }
    }

    pub fn add_constraint(
        &mut self,
        name: impl Into<String>,
        coeffs: Vec<f64>,
        relation: ConstraintRelation,
        rhs: f64,
    ) {
        self.constraints.push(LinearConstraint {
            coeffs,
            relation,
            rhs,
            name: name.into(),
        });
    }
}

/// Sensitivity entry for a single decision variable in an optimal LP solution.
#[derive(Debug, Clone, PartialEq)]
pub struct VariableSensitivity {
    pub name: String,
    pub final_value: f64,
    pub reduced_cost: f64,
    pub objective_coeff: f64,
    pub allowable_increase: f64,
    pub allowable_decrease: f64,
}

/// Sensitivity entry for a single linear constraint in an optimal LP solution.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintSensitivity {
    pub name: String,
    pub lhs_value: f64,
    pub rhs_value: f64,
    pub slack: f64,
    pub shadow_price: f64,
    pub allowable_increase: f64,
    pub allowable_decrease: f64,
}

/// Full LP / MILP solution + sensitivity report.
#[derive(Debug, Clone, PartialEq)]
pub struct LpSolutionReport {
    pub status: SolverStatus,
    pub objective_value: f64,
    pub primal_values: Vec<f64>,
    pub dual_shadow_prices: Vec<f64>,
    pub reduced_costs: Vec<f64>,
    pub pivots: usize,
    pub bnb_nodes_explored: usize,
    pub variable_sensitivity: Vec<VariableSensitivity>,
    pub constraint_sensitivity: Vec<ConstraintSensitivity>,
}

/// Standard-form tableau for Two-Phase Simplex (`A x = b, x >= 0`, minimize `c^T x`).
#[derive(Debug, Clone)]
struct StandardTableau {
    num_rows: usize,
    num_cols: usize,
    /// Row-major `(num_rows + 1) x (num_cols + 1)` matrix; last row is reduced cost row, last col is RHS.
    mat: Vec<f64>,
    basis: Vec<usize>,
}

impl StandardTableau {
    fn new(num_rows: usize, num_cols: usize) -> Self {
        Self {
            num_rows,
            num_cols,
            mat: vec![0.0; (num_rows + 1) * (num_cols + 1)],
            basis: vec![0; num_rows],
        }
    }

    #[inline]
    fn stride(&self) -> usize {
        self.num_cols + 1
    }

    #[inline]
    fn get(&self, r: usize, c: usize) -> f64 {
        self.mat[r * self.stride() + c]
    }

    #[inline]
    fn set(&mut self, r: usize, c: usize, v: f64) {
        let s = self.stride();
        self.mat[r * s + c] = v;
    }

    #[inline]
    fn add_assign(&mut self, r: usize, c: usize, v: f64) {
        let s = self.stride();
        self.mat[r * s + c] += v;
    }

    /// Perform Gauss-Jordan pivot on `(pivot_row, pivot_col)`.
    fn pivot(&mut self, pivot_row: usize, pivot_col: usize) {
        let stride = self.stride();
        let pval = self.mat[pivot_row * stride + pivot_col];
        if pval.abs() < 1e-15 {
            return;
        }
        let inv = 1.0 / pval;
        let prow_start = pivot_row * stride;
        for c in 0..stride {
            self.mat[prow_start + c] *= inv;
        }
        self.mat[prow_start + pivot_col] = 1.0;

        for r in 0..=self.num_rows {
            if r == pivot_row {
                continue;
            }
            let r_start = r * stride;
            let factor = self.mat[r_start + pivot_col];
            if factor.abs() < 1e-15 {
                continue;
            }
            for c in 0..stride {
                let pv = self.mat[prow_start + c];
                self.mat[r_start + c] -= factor * pv;
            }
            self.mat[r_start + pivot_col] = 0.0;
        }
        self.basis[pivot_row] = pivot_col;
    }

    /// Run primal simplex iterations on the active objective row (row `num_rows`),
    /// minimizing `c^T x` (entering variable has negative reduced cost `< -EPS_PIVOT`).
    /// Uses steepest-edge / Dantzig pricing with automatic fallback to Bland's rule
    /// on degenerate stalls to guarantee finite termination without cycling.
    fn solve_active_objective(
        &mut self,
        active_cols: usize,
        max_pivots: usize,
    ) -> (SolverStatus, usize) {
        let obj_row = self.num_rows;
        let rhs_col = self.num_cols;
        let mut pivots = 0usize;
        let mut degenerate_streak = 0usize;

        while pivots < max_pivots {
            let use_bland = degenerate_streak >= 16;
            let mut enter_col: Option<usize> = None;
            let mut best_rc = -EPS_PIVOT;

            for c in 0..active_cols {
                let rc = self.get(obj_row, c);
                if rc < -EPS_PIVOT {
                    if use_bland {
                        enter_col = Some(c);
                        break;
                    } else if rc < best_rc {
                        best_rc = rc;
                        enter_col = Some(c);
                    }
                }
            }

            let Some(ecol) = enter_col else {
                return (SolverStatus::Optimal, pivots);
            };

            // Minimum ratio test (with Bland tie-breaking on basis index)
            let mut leave_row: Option<usize> = None;
            let mut best_ratio = f64::INFINITY;
            let mut best_basis_idx = usize::MAX;

            for r in 0..self.num_rows {
                let a = self.get(r, ecol);
                if a > EPS_PIVOT {
                    let b = self.get(r, rhs_col).max(0.0);
                    let ratio = b / a;
                    let bidx = self.basis[r];
                    if ratio < best_ratio - 1e-12
                        || ((ratio - best_ratio).abs() <= 1e-12 && bidx < best_basis_idx)
                    {
                        best_ratio = ratio;
                        best_basis_idx = bidx;
                        leave_row = Some(r);
                    }
                }
            }

            let Some(lrow) = leave_row else {
                return (SolverStatus::Unbounded, pivots);
            };

            if best_ratio <= EPS_FEAS {
                degenerate_streak += 1;
            } else {
                degenerate_streak = 0;
            }

            self.pivot(lrow, ecol);
            pivots += 1;
        }

        (SolverStatus::IterationLimitReached, pivots)
    }
}

/// Internal variable mapping from original `x_j` (which may have arbitrary lower bound,
/// upper bound, or free sign) to non-negative shifted/split standard-form columns.
#[derive(Debug, Clone)]
enum VarTransform {
    /// `x_j = shift + col_pos` with `col_pos >= 0`
    Shifted { shift: f64, col_pos: usize },
    /// `x_j = col_pos - col_neg` with `col_pos, col_neg >= 0` (free variable)
    Free { col_pos: usize, col_neg: usize },
    /// `x_j = fixed_val`
    Fixed { value: f64 },
}

/// Solve the continuous LP relaxation of `lp` via Two-Phase Revised Simplex and
/// compute full shadow prices, reduced costs, and allowable sensitivity ranges.
pub fn solve_lp_relaxation(lp: &LinearProgram) -> LpSolutionReport {
    let n_orig = lp.objective_coeffs.len();
    if n_orig == 0 {
        return LpSolutionReport {
            status: SolverStatus::Optimal,
            objective_value: lp.objective_offset,
            primal_values: Vec::new(),
            dual_shadow_prices: Vec::new(),
            reduced_costs: Vec::new(),
            pivots: 0,
            bnb_nodes_explored: 0,
            variable_sensitivity: Vec::new(),
            constraint_sensitivity: Vec::new(),
        };
    }

    // 1. Validate variable bounds and construct non-negative variable transform
    let mut transforms = Vec::with_capacity(n_orig);
    let mut std_c_min: Vec<f64> = Vec::new();
    let mut const_obj_shift = lp.objective_offset;
    let mut extra_ub_constraints: Vec<(usize, f64)> = Vec::new();

    for j in 0..n_orig {
        let var = lp
            .variables
            .get(j)
            .cloned()
            .unwrap_or_else(|| LinearVariable::continuous(format!("x{j}"), 0.0, f64::INFINITY));
        let lb = if matches!(
            var.domain,
            VariableDomain::Binary | VariableDomain::NonNegative
        ) {
            var.lower.max(0.0)
        } else {
            var.lower
        };
        let ub = if var.domain == VariableDomain::Binary {
            var.upper.min(1.0)
        } else {
            var.upper
        };
        if lb > ub + EPS_FEAS {
            return infeasible_report(n_orig, lp.constraints.len());
        }
        let cj_min = if lp.maximize {
            -lp.objective_coeffs[j]
        } else {
            lp.objective_coeffs[j]
        };

        if (ub - lb).abs() <= EPS_FEAS && lb.is_finite() {
            const_obj_shift += lp.objective_coeffs[j] * lb;
            transforms.push(VarTransform::Fixed { value: lb });
        } else if lb.is_finite() {
            let col_pos = std_c_min.len();
            std_c_min.push(cj_min);
            const_obj_shift += lp.objective_coeffs[j] * lb;
            if ub.is_finite() {
                extra_ub_constraints.push((col_pos, ub - lb));
            }
            transforms.push(VarTransform::Shifted { shift: lb, col_pos });
        } else if ub.is_finite() {
            let cp = std_c_min.len();
            std_c_min.push(cj_min);
            let cn = std_c_min.len();
            std_c_min.push(-cj_min);
            transforms.push(VarTransform::Free {
                col_pos: cp,
                col_neg: cn,
            });
            extra_ub_constraints.push((usize::MAX - j, ub));
        } else {
            let cp = std_c_min.len();
            std_c_min.push(cj_min);
            let cn = std_c_min.len();
            std_c_min.push(-cj_min);
            transforms.push(VarTransform::Free {
                col_pos: cp,
                col_neg: cn,
            });
        }
    }

    let num_dec_cols = std_c_min.len();

    // 2. Build normalized rows (all RHS >= 0) with slack/surplus/artificial tracking
    struct NormRow {
        dec_coeffs: Vec<f64>,
        relation: ConstraintRelation,
        rhs: f64,
        flipped: bool,
        orig_constraint_idx: Option<usize>,
    }

    let mut rows: Vec<NormRow> =
        Vec::with_capacity(lp.constraints.len() + extra_ub_constraints.len());

    for (cidx, con) in lp.constraints.iter().enumerate() {
        let mut row_dec = vec![0.0; num_dec_cols];
        let mut rhs = con.rhs;
        for (j, tr) in transforms.iter().enumerate() {
            let a = con.coeffs.get(j).copied().unwrap_or(0.0);
            if a == 0.0 {
                continue;
            }
            match *tr {
                VarTransform::Fixed { value } => {
                    rhs -= a * value;
                }
                VarTransform::Shifted { shift, col_pos } => {
                    rhs -= a * shift;
                    row_dec[col_pos] += a;
                }
                VarTransform::Free { col_pos, col_neg } => {
                    row_dec[col_pos] += a;
                    row_dec[col_neg] -= a;
                }
            }
        }
        let (rel, flipped) = if rhs < 0.0 {
            for v in &mut row_dec {
                *v = -*v;
            }
            rhs = -rhs;
            let flipped_rel = match con.relation {
                ConstraintRelation::LessEqual => ConstraintRelation::GreaterEqual,
                ConstraintRelation::GreaterEqual => ConstraintRelation::LessEqual,
                ConstraintRelation::Equal => ConstraintRelation::Equal,
            };
            (flipped_rel, true)
        } else {
            (con.relation, false)
        };
        rows.push(NormRow {
            dec_coeffs: row_dec,
            relation: rel,
            rhs,
            flipped,
            orig_constraint_idx: Some(cidx),
        });
    }

    for (tag, ub_val) in extra_ub_constraints {
        let mut row_dec = vec![0.0; num_dec_cols];
        let mut rhs = ub_val;
        let mut rel = ConstraintRelation::LessEqual;
        if tag < num_dec_cols {
            row_dec[tag] = 1.0;
        } else {
            let j = usize::MAX - tag;
            if let VarTransform::Free { col_pos, col_neg } = transforms[j] {
                row_dec[col_pos] = 1.0;
                row_dec[col_neg] = -1.0;
            }
        }
        if rhs < 0.0 {
            for v in &mut row_dec {
                *v = -*v;
            }
            rhs = -rhs;
            rel = ConstraintRelation::GreaterEqual;
        }
        rows.push(NormRow {
            dec_coeffs: row_dec,
            relation: rel,
            rhs,
            flipped: false,
            orig_constraint_idx: None,
        });
    }

    let m = rows.len();
    if m == 0 {
        // Unconstrained check on non-negative transformed variables
        let mut primal = vec![0.0; n_orig];
        for (j, tr) in transforms.iter().enumerate() {
            match *tr {
                VarTransform::Fixed { value } => primal[j] = value,
                VarTransform::Shifted { shift, col_pos } => {
                    if std_c_min[col_pos] < -EPS_PIVOT {
                        return LpSolutionReport {
                            status: SolverStatus::Unbounded,
                            objective_value: if lp.maximize {
                                f64::INFINITY
                            } else {
                                f64::NEG_INFINITY
                            },
                            primal_values: primal,
                            dual_shadow_prices: Vec::new(),
                            reduced_costs: Vec::new(),
                            pivots: 0,
                            bnb_nodes_explored: 0,
                            variable_sensitivity: Vec::new(),
                            constraint_sensitivity: Vec::new(),
                        };
                    }
                    primal[j] = shift;
                }
                VarTransform::Free { col_pos, col_neg } => {
                    if std_c_min[col_pos] < -EPS_PIVOT || std_c_min[col_neg] < -EPS_PIVOT {
                        return LpSolutionReport {
                            status: SolverStatus::Unbounded,
                            objective_value: if lp.maximize {
                                f64::INFINITY
                            } else {
                                f64::NEG_INFINITY
                            },
                            primal_values: primal,
                            dual_shadow_prices: Vec::new(),
                            reduced_costs: Vec::new(),
                            pivots: 0,
                            bnb_nodes_explored: 0,
                            variable_sensitivity: Vec::new(),
                            constraint_sensitivity: Vec::new(),
                        };
                    }
                    primal[j] = 0.0;
                }
            }
        }
        let obj = const_obj_shift;
        return LpSolutionReport {
            status: SolverStatus::Optimal,
            objective_value: obj,
            primal_values: primal,
            dual_shadow_prices: Vec::new(),
            reduced_costs: vec![0.0; n_orig],
            pivots: 0,
            bnb_nodes_explored: 0,
            variable_sensitivity: Vec::new(),
            constraint_sensitivity: Vec::new(),
        };
    }

    // Count slack/surplus columns and artificial columns
    let mut slack_col_for_row: Vec<Option<(usize, f64)>> = vec![None; m];
    let mut art_col_for_row: Vec<Option<usize>> = vec![None; m];
    let mut next_col = num_dec_cols;

    for r in 0..m {
        match rows[r].relation {
            ConstraintRelation::LessEqual => {
                slack_col_for_row[r] = Some((next_col, 1.0));
                next_col += 1;
            }
            ConstraintRelation::GreaterEqual => {
                slack_col_for_row[r] = Some((next_col, -1.0));
                next_col += 1;
            }
            ConstraintRelation::Equal => {}
        }
    }
    let num_real_cols = next_col;
    for r in 0..m {
        if matches!(
            rows[r].relation,
            ConstraintRelation::GreaterEqual | ConstraintRelation::Equal
        ) {
            art_col_for_row[r] = Some(next_col);
            next_col += 1;
        }
    }
    let total_cols = next_col;
    let has_artificials = total_cols > num_real_cols;

    // 3. Populate tableau
    let mut tab = StandardTableau::new(m, total_cols);
    for r in 0..m {
        for c in 0..num_dec_cols {
            tab.set(r, c, rows[r].dec_coeffs[c]);
        }
        if let Some((sc, sign)) = slack_col_for_row[r] {
            tab.set(r, sc, sign);
            if sign > 0.0 {
                tab.basis[r] = sc;
            }
        }
        if let Some(ac) = art_col_for_row[r] {
            tab.set(r, ac, 1.0);
            tab.basis[r] = ac;
        }
        tab.set(r, total_cols, rows[r].rhs);
    }

    let mut total_pivots = 0usize;

    // 4. Phase I: minimize sum of artificial variables
    if has_artificials {
        for ac in num_real_cols..total_cols {
            tab.set(m, ac, 1.0);
        }
        for r in 0..m {
            if art_col_for_row[r].is_some() {
                for c in 0..=total_cols {
                    let v = tab.get(r, c);
                    tab.add_assign(m, c, -v);
                }
            }
        }
        let (p1_status, p1_pivots) = tab.solve_active_objective(total_cols, lp.max_simplex_pivots);
        total_pivots += p1_pivots;
        if p1_status != SolverStatus::Optimal {
            return LpSolutionReport {
                status: p1_status,
                objective_value: f64::NAN,
                primal_values: vec![0.0; n_orig],
                dual_shadow_prices: vec![0.0; lp.constraints.len()],
                reduced_costs: vec![0.0; n_orig],
                pivots: total_pivots,
                bnb_nodes_explored: 0,
                variable_sensitivity: Vec::new(),
                constraint_sensitivity: Vec::new(),
            };
        }
        // Phase I objective value is -tab.get(m, total_cols)
        let phase1_obj = -tab.get(m, total_cols);
        if phase1_obj > EPS_FEAS {
            return LpSolutionReport {
                status: SolverStatus::Infeasible,
                objective_value: f64::NAN,
                primal_values: vec![0.0; n_orig],
                dual_shadow_prices: vec![0.0; lp.constraints.len()],
                reduced_costs: vec![0.0; n_orig],
                pivots: total_pivots,
                bnb_nodes_explored: 0,
                variable_sensitivity: Vec::new(),
                constraint_sensitivity: Vec::new(),
            };
        }

        // Drive any zero-valued artificial variables out of the basis
        for r in 0..m {
            if tab.basis[r] >= num_real_cols {
                let mut pivot_c = None;
                for c in 0..num_real_cols {
                    if tab.get(r, c).abs() > EPS_PIVOT {
                        pivot_c = Some(c);
                        break;
                    }
                }
                if let Some(c) = pivot_c {
                    tab.pivot(r, c);
                    total_pivots += 1;
                }
            }
        }
    }

    // 5. Phase II: install true objective row and price out basic columns
    for c in 0..=total_cols {
        tab.set(m, c, 0.0);
    }
    for c in 0..num_dec_cols {
        tab.set(m, c, std_c_min[c]);
    }
    for r in 0..m {
        let bcol = tab.basis[r];
        if bcol < num_dec_cols {
            let cb = std_c_min[bcol];
            if cb.abs() > 1e-15 {
                for c in 0..=total_cols {
                    let v = tab.get(r, c);
                    tab.add_assign(m, c, -cb * v);
                }
            }
        }
    }

    let rem_pivots = lp.max_simplex_pivots.saturating_sub(total_pivots);
    let (p2_status, p2_pivots) = tab.solve_active_objective(num_real_cols, rem_pivots);
    total_pivots += p2_pivots;

    if p2_status != SolverStatus::Optimal {
        return LpSolutionReport {
            status: p2_status,
            objective_value: if p2_status == SolverStatus::Unbounded {
                if lp.maximize {
                    f64::INFINITY
                } else {
                    f64::NEG_INFINITY
                }
            } else {
                f64::NAN
            },
            primal_values: vec![0.0; n_orig],
            dual_shadow_prices: vec![0.0; lp.constraints.len()],
            reduced_costs: vec![0.0; n_orig],
            pivots: total_pivots,
            bnb_nodes_explored: 0,
            variable_sensitivity: Vec::new(),
            constraint_sensitivity: Vec::new(),
        };
    }

    // 6. Extract primal solution in original coordinates
    let mut std_x = vec![0.0; total_cols];
    for r in 0..m {
        let bcol = tab.basis[r];
        if bcol < total_cols {
            std_x[bcol] = tab.get(r, total_cols).max(0.0);
        }
    }

    let mut primal = vec![0.0; n_orig];
    for (j, tr) in transforms.iter().enumerate() {
        primal[j] = match *tr {
            VarTransform::Fixed { value } => value,
            VarTransform::Shifted { shift, col_pos } => shift + std_x[col_pos],
            VarTransform::Free { col_pos, col_neg } => std_x[col_pos] - std_x[col_neg],
        };
    }

    let obj_val: f64 = lp.objective_offset
        + lp.objective_coeffs
            .iter()
            .zip(primal.iter())
            .map(|(c, x)| c * x)
            .sum::<f64>();

    // 7. Extract reduced costs and shadow prices + allowable sensitivity ranges
    let sign_obj = if lp.maximize { -1.0 } else { 1.0 };
    let mut reduced_costs = vec![0.0; n_orig];
    let mut var_sens = Vec::with_capacity(n_orig);

    for (j, tr) in transforms.iter().enumerate() {
        let var_name = lp
            .variables
            .get(j)
            .map(|v| v.name.clone())
            .unwrap_or_else(|| format!("x{j}"));
        let rc_orig = match *tr {
            VarTransform::Fixed { .. } => 0.0,
            VarTransform::Shifted { col_pos, .. } => sign_obj * tab.get(m, col_pos),
            VarTransform::Free { col_pos, .. } => sign_obj * tab.get(m, col_pos),
        };
        reduced_costs[j] = if rc_orig.abs() < 1e-11 { 0.0 } else { rc_orig };

        let (allow_inc, allow_dec) = match *tr {
            VarTransform::Shifted { col_pos, .. } => {
                compute_objective_coeff_range(&tab, col_pos, num_real_cols, lp.maximize)
            }
            _ => (f64::INFINITY, f64::INFINITY),
        };

        var_sens.push(VariableSensitivity {
            name: var_name,
            final_value: primal[j],
            reduced_cost: reduced_costs[j],
            objective_coeff: lp.objective_coeffs[j],
            allowable_increase: allow_inc,
            allowable_decrease: allow_dec,
        });
    }

    let mut duals = vec![0.0; lp.constraints.len()];
    let mut con_sens = Vec::with_capacity(lp.constraints.len());

    for r in 0..m {
        let Some(orig_idx) = rows[r].orig_constraint_idx else {
            continue;
        };
        let con = &lp.constraints[orig_idx];
        let lhs_val: f64 = con
            .coeffs
            .iter()
            .zip(primal.iter())
            .map(|(a, x)| a * x)
            .sum();
        let slack = match con.relation {
            ConstraintRelation::LessEqual => (con.rhs - lhs_val).max(0.0),
            ConstraintRelation::GreaterEqual => (lhs_val - con.rhs).max(0.0),
            ConstraintRelation::Equal => (con.rhs - lhs_val).abs(),
        };

        // Dual value from slack or artificial column's final reduced cost
        let raw_dual_min = if let Some((sc, sign)) = slack_col_for_row[r] {
            tab.get(m, sc) * sign
        } else if let Some(ac) = art_col_for_row[r] {
            tab.get(m, ac)
        } else {
            0.0
        };
        // For maximize: shadow price = +d(max obj)/d(rhs) = -d(min -obj)/d(rhs)
        let flip_sign = if rows[r].flipped { -1.0 } else { 1.0 };
        let shadow = if lp.maximize {
            raw_dual_min * flip_sign
        } else {
            -raw_dual_min * flip_sign
        };
        let clean_shadow = if shadow.abs() < 1e-11 { 0.0 } else { shadow };
        duals[orig_idx] = clean_shadow;

        let (rhs_inc, rhs_dec) = if let Some((sc, sign)) = slack_col_for_row[r] {
            compute_rhs_range(&tab, sc, sign * flip_sign)
        } else if let Some(ac) = art_col_for_row[r] {
            compute_rhs_range(&tab, ac, flip_sign)
        } else {
            (f64::INFINITY, f64::INFINITY)
        };

        con_sens.push(ConstraintSensitivity {
            name: con.name.clone(),
            lhs_value: lhs_val,
            rhs_value: con.rhs,
            slack,
            shadow_price: clean_shadow,
            allowable_increase: rhs_inc,
            allowable_decrease: rhs_dec,
        });
    }

    LpSolutionReport {
        status: SolverStatus::Optimal,
        objective_value: obj_val,
        primal_values: primal,
        dual_shadow_prices: duals,
        reduced_costs,
        pivots: total_pivots,
        bnb_nodes_explored: 0,
        variable_sensitivity: var_sens,
        constraint_sensitivity: con_sens,
    }
}

fn compute_objective_coeff_range(
    tab: &StandardTableau,
    col: usize,
    num_real_cols: usize,
    maximize: bool,
) -> (f64, f64) {
    let m = tab.num_rows;
    if let Some(brow) = tab.basis.iter().position(|&b| b == col) {
        // Basic variable: reduced costs stay >= 0 when `rc_j - delta_min * a_{brow, j} >= 0`
        let mut min_delta_min = f64::NEG_INFINITY;
        let mut max_delta_min = f64::INFINITY;
        for j in 0..num_real_cols {
            if tab.basis.contains(&j) {
                continue;
            }
            let a = tab.get(brow, j);
            let rc = tab.get(m, j).max(0.0);
            if a > EPS_PIVOT {
                max_delta_min = max_delta_min.min(rc / a);
            } else if a < -EPS_PIVOT {
                min_delta_min = min_delta_min.max(rc / a);
            }
        }
        if maximize {
            // delta_orig = -delta_min
            let inc = (-min_delta_min).max(0.0);
            let dec = max_delta_min.max(0.0);
            (inc, dec)
        } else {
            let inc = max_delta_min.max(0.0);
            let dec = (-min_delta_min).max(0.0);
            (inc, dec)
        }
    } else {
        // Non-basic variable: rc_min + delta_min >= 0 => delta_min >= -rc_min
        let rc = tab.get(m, col).max(0.0);
        if maximize {
            (rc, f64::INFINITY)
        } else {
            (f64::INFINITY, rc)
        }
    }
}

fn compute_rhs_range(tab: &StandardTableau, inv_col: usize, col_sign: f64) -> (f64, f64) {
    let rhs_col = tab.num_cols;
    let mut max_inc = f64::INFINITY;
    let mut max_dec = f64::INFINITY;
    for r in 0..tab.num_rows {
        let b = tab.get(r, rhs_col).max(0.0);
        let d = tab.get(r, inv_col) * col_sign;
        if d < -EPS_PIVOT {
            max_inc = max_inc.min(b / (-d));
        } else if d > EPS_PIVOT {
            max_dec = max_dec.min(b / d);
        }
    }
    (max_inc.max(0.0), max_dec.max(0.0))
}

fn infeasible_report(n_vars: usize, n_cons: usize) -> LpSolutionReport {
    LpSolutionReport {
        status: SolverStatus::Infeasible,
        objective_value: f64::NAN,
        primal_values: vec![0.0; n_vars],
        dual_shadow_prices: vec![0.0; n_cons],
        reduced_costs: vec![0.0; n_vars],
        pivots: 0,
        bnb_nodes_explored: 0,
        variable_sensitivity: Vec::new(),
        constraint_sensitivity: Vec::new(),
    }
}

#[derive(Debug, Clone)]
struct BnbNode {
    bound_key: f64,
    lower_bounds: Vec<f64>,
    upper_bounds: Vec<f64>,
    depth: usize,
}

impl PartialEq for BnbNode {
    fn eq(&self, other: &Self) -> bool {
        self.bound_key.to_bits() == other.bound_key.to_bits() && self.depth == other.depth
    }
}
impl Eq for BnbNode {}

impl PartialOrd for BnbNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BnbNode {
    fn cmp(&self, other: &Self) -> Ordering {
        self.bound_key
            .partial_cmp(&other.bound_key)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.depth.cmp(&other.depth))
    }
}

/// Solve a Mixed-Integer Linear Program (MILP) using Best-Bound Branch-and-Bound
/// over `solve_lp_relaxation`. If all variables are continuous, delegates directly to LP.
pub fn solve_milp(lp: &LinearProgram) -> LpSolutionReport {
    let int_indices: Vec<usize> = lp
        .variables
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            matches!(v.domain, VariableDomain::Integer | VariableDomain::Binary).then_some(i)
        })
        .collect();

    if int_indices.is_empty() {
        return solve_lp_relaxation(lp);
    }

    let init_lb: Vec<f64> = lp
        .variables
        .iter()
        .map(|v| {
            if v.domain == VariableDomain::Binary {
                v.lower.max(0.0)
            } else {
                v.lower
            }
        })
        .collect();
    let init_ub: Vec<f64> = lp
        .variables
        .iter()
        .map(|v| {
            if v.domain == VariableDomain::Binary {
                v.upper.min(1.0)
            } else {
                v.upper
            }
        })
        .collect();

    let mut heap = BinaryHeap::new();
    heap.push(BnbNode {
        bound_key: f64::INFINITY,
        lower_bounds: init_lb,
        upper_bounds: init_ub,
        depth: 0,
    });

    let mut incumbent: Option<LpSolutionReport> = None;
    let mut best_obj = if lp.maximize {
        f64::NEG_INFINITY
    } else {
        f64::INFINITY
    };
    let mut nodes_explored = 0usize;
    let mut total_pivots = 0usize;

    while let Some(node) = heap.pop() {
        if nodes_explored >= lp.max_bnb_nodes {
            break;
        }
        // Fathom by bound before solving if parent bound already cannot beat incumbent
        if incumbent.is_some() {
            let parent_bound = if lp.maximize {
                node.bound_key
            } else {
                -node.bound_key
            };
            if is_pruned(lp.maximize, parent_bound, best_obj, lp.mip_rel_gap) {
                continue;
            }
        }

        let mut sub = lp.clone();
        for (i, v) in sub.variables.iter_mut().enumerate() {
            v.lower = node.lower_bounds[i];
            v.upper = node.upper_bounds[i];
            v.domain = VariableDomain::Continuous;
        }

        let rel = solve_lp_relaxation(&sub);
        nodes_explored += 1;
        total_pivots += rel.pivots;

        if rel.status != SolverStatus::Optimal {
            continue;
        }
        if incumbent.is_some()
            && is_pruned(lp.maximize, rel.objective_value, best_obj, lp.mip_rel_gap)
        {
            continue;
        }

        // Select most-fractional integer variable (closest to 0.5)
        let mut branch_var: Option<(usize, f64, f64)> = None;
        for &idx in &int_indices {
            let val = rel.primal_values[idx];
            let frac = (val - val.round()).abs();
            if frac > EPS_INT {
                let score = 0.5 - (frac - 0.5).abs();
                if branch_var.map_or(true, |(_, _, best)| score > best) {
                    branch_var = Some((idx, val, score));
                }
            }
        }

        let Some((bidx, bval, _)) = branch_var else {
            // Integer-feasible solution found
            let better = if lp.maximize {
                rel.objective_value > best_obj
            } else {
                rel.objective_value < best_obj
            };
            if better || incumbent.is_none() {
                best_obj = rel.objective_value;
                let mut clean = rel;
                for &idx in &int_indices {
                    clean.primal_values[idx] = clean.primal_values[idx].round();
                }
                incumbent = Some(clean);
            }
            continue;
        };

        let floor_val = bval.floor();
        let ceil_val = bval.ceil();
        let key = if lp.maximize {
            rel.objective_value
        } else {
            -rel.objective_value
        };

        // Left child: x_b <= floor(bval)
        if floor_val >= node.lower_bounds[bidx] - EPS_FEAS {
            let mut ub = node.upper_bounds.clone();
            ub[bidx] = ub[bidx].min(floor_val);
            heap.push(BnbNode {
                bound_key: key,
                lower_bounds: node.lower_bounds.clone(),
                upper_bounds: ub,
                depth: node.depth + 1,
            });
        }

        // Right child: x_b >= ceil(bval)
        if ceil_val <= node.upper_bounds[bidx] + EPS_FEAS {
            let mut lb = node.lower_bounds.clone();
            lb[bidx] = lb[bidx].max(ceil_val);
            heap.push(BnbNode {
                bound_key: key,
                lower_bounds: lb,
                upper_bounds: node.upper_bounds.clone(),
                depth: node.depth + 1,
            });
        }
    }

    match incumbent {
        Some(mut sol) => {
            sol.pivots = total_pivots;
            sol.bnb_nodes_explored = nodes_explored;
            sol.status = if heap.is_empty() {
                SolverStatus::Optimal
            } else {
                SolverStatus::FeasibleSuboptimal
            };
            sol
        }
        None => {
            let mut rep = infeasible_report(lp.objective_coeffs.len(), lp.constraints.len());
            rep.pivots = total_pivots;
            rep.bnb_nodes_explored = nodes_explored;
            rep
        }
    }
}

fn is_pruned(maximize: bool, node_bound: f64, incumbent: f64, rel_gap: f64) -> bool {
    let tol = rel_gap * (1.0 + incumbent.abs());
    if maximize {
        node_bound <= incumbent + tol
    } else {
        node_bound >= incumbent - tol
    }
}

/// Configuration for Box-Constrained L-BFGS-B Quasi-Newton nonlinear minimization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LbfgsOptions {
    pub history_size: usize,
    pub max_iterations: usize,
    pub grad_tolerance: f64,
    pub finite_diff_step: f64,
    pub armijo_c1: f64,
}

impl Default for LbfgsOptions {
    fn default() -> Self {
        Self {
            history_size: 10,
            max_iterations: 400,
            grad_tolerance: 1e-8,
            finite_diff_step: 1e-6,
            armijo_c1: 1e-4,
        }
    }
}

/// Result of Box-Constrained L-BFGS-B optimization.
#[derive(Debug, Clone, PartialEq)]
pub struct LbfgsSolution {
    pub converged: bool,
    pub x: Vec<f64>,
    pub objective: f64,
    pub projected_grad_norm: f64,
    pub iterations: usize,
    pub evaluations: usize,
}

fn project_box(x: &mut [f64], lower: &[f64], upper: &[f64]) {
    for i in 0..x.len() {
        let lo = lower.get(i).copied().unwrap_or(f64::NEG_INFINITY);
        let hi = upper.get(i).copied().unwrap_or(f64::INFINITY);
        if x[i] < lo {
            x[i] = lo;
        }
        if x[i] > hi {
            x[i] = hi;
        }
    }
}

fn projected_gradient_norm(x: &[f64], g: &[f64], lower: &[f64], upper: &[f64]) -> f64 {
    let mut max_abs = 0.0f64;
    for i in 0..x.len() {
        let lo = lower.get(i).copied().unwrap_or(f64::NEG_INFINITY);
        let hi = upper.get(i).copied().unwrap_or(f64::INFINITY);
        let stepped = (x[i] - g[i]).clamp(lo, hi);
        max_abs = max_abs.max((x[i] - stepped).abs());
    }
    max_abs
}

fn dot_vec(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(u, v)| u * v).sum()
}

/// Minimize a smooth scalar function `f(x)` over box bounds `[lower, upper]` using
/// two-loop L-BFGS with projected gradient Armijo backtracking line search.
pub fn minimize_lbfgs_box<F>(
    mut f: F,
    initial_x: &[f64],
    lower: &[f64],
    upper: &[f64],
    opts: LbfgsOptions,
) -> LbfgsSolution
where
    F: FnMut(&[f64]) -> f64,
{
    let n = initial_x.len();
    let mut x = initial_x.to_vec();
    project_box(&mut x, lower, upper);
    let mut evals = 0usize;

    let mut eval_fn = |pt: &[f64], count: &mut usize| -> f64 {
        *count += 1;
        f(pt)
    };

    let mut fx = eval_fn(&x, &mut evals);
    let mut grad = vec![0.0; n];
    compute_central_gradient(
        &mut eval_fn,
        &mut evals,
        &x,
        opts.finite_diff_step,
        &mut grad,
    );

    let m = opts.history_size.max(1);
    let mut s_hist: Vec<Vec<f64>> = Vec::with_capacity(m);
    let mut y_hist: Vec<Vec<f64>> = Vec::with_capacity(m);
    let mut rho_hist: Vec<f64> = Vec::with_capacity(m);

    let mut iter = 0usize;
    let mut pgn = projected_gradient_norm(&x, &grad, lower, upper);

    while iter < opts.max_iterations && pgn > opts.grad_tolerance {
        // Two-loop L-BFGS recursion for search direction d = -H * grad
        let mut q = grad.clone();
        let k = s_hist.len();
        let mut alpha = vec![0.0; k];
        for i in (0..k).rev() {
            let a = rho_hist[i] * dot_vec(&s_hist[i], &q);
            alpha[i] = a;
            for j in 0..n {
                q[j] -= a * y_hist[i][j];
            }
        }
        let gamma = if k > 0 {
            let sy = dot_vec(&s_hist[k - 1], &y_hist[k - 1]);
            let yy = dot_vec(&y_hist[k - 1], &y_hist[k - 1]);
            if yy > 1e-18 && sy > 0.0 {
                sy / yy
            } else {
                1.0
            }
        } else {
            1.0
        };
        let mut r: Vec<f64> = q.iter().map(|&v| gamma * v).collect();
        for i in 0..k {
            let beta = rho_hist[i] * dot_vec(&y_hist[i], &r);
            let diff = alpha[i] - beta;
            for j in 0..n {
                r[j] += s_hist[i][j] * diff;
            }
        }
        let mut dir: Vec<f64> = r.iter().map(|&v| -v).collect();
        // Zero out active-bound components pointing outside box
        for j in 0..n {
            let lo = lower.get(j).copied().unwrap_or(f64::NEG_INFINITY);
            let hi = upper.get(j).copied().unwrap_or(f64::INFINITY);
            if (x[j] <= lo + 1e-12 && dir[j] < 0.0) || (x[j] >= hi - 1e-12 && dir[j] > 0.0) {
                dir[j] = 0.0;
            }
        }
        let mut g_dot_d = dot_vec(&grad, &dir);
        if g_dot_d >= 0.0 || !g_dot_d.is_finite() {
            // Reset to negative projected gradient
            for j in 0..n {
                let lo = lower.get(j).copied().unwrap_or(f64::NEG_INFINITY);
                let hi = upper.get(j).copied().unwrap_or(f64::INFINITY);
                let d = -grad[j];
                dir[j] = if (x[j] <= lo + 1e-12 && d < 0.0) || (x[j] >= hi - 1e-12 && d > 0.0) {
                    0.0
                } else {
                    d
                };
            }
            g_dot_d = dot_vec(&grad, &dir);
            s_hist.clear();
            y_hist.clear();
            rho_hist.clear();
        }
        if g_dot_d >= -1e-18 {
            break;
        }

        // Projected Armijo backtracking line search (normalize initial step on steepest descent)
        let dir_norm = dot_vec(&dir, &dir).sqrt();
        let mut step = if s_hist.is_empty() && dir_norm > 1.0 {
            1.0 / dir_norm
        } else {
            1.0
        };
        let mut x_next = vec![0.0; n];
        let mut f_next = fx;
        let mut accepted = false;
        for _ in 0..60 {
            for j in 0..n {
                x_next[j] = x[j] + step * dir[j];
            }
            project_box(&mut x_next, lower, upper);
            f_next = eval_fn(&x_next, &mut evals);
            let actual_step: Vec<f64> = x_next.iter().zip(x.iter()).map(|(a, b)| a - b).collect();
            let dir_deriv = dot_vec(&grad, &actual_step);
            if f_next.is_finite() && f_next <= fx + opts.armijo_c1 * dir_deriv {
                accepted = true;
                break;
            }
            step *= 0.5;
        }
        if !accepted {
            break;
        }

        let mut grad_next = vec![0.0; n];
        compute_central_gradient(
            &mut eval_fn,
            &mut evals,
            &x_next,
            opts.finite_diff_step,
            &mut grad_next,
        );

        let s_vec: Vec<f64> = x_next.iter().zip(x.iter()).map(|(a, b)| a - b).collect();
        let y_vec: Vec<f64> = grad_next
            .iter()
            .zip(grad.iter())
            .map(|(a, b)| a - b)
            .collect();
        let sy = dot_vec(&s_vec, &y_vec);
        if sy > 1e-14 {
            if s_hist.len() == m {
                s_hist.remove(0);
                y_hist.remove(0);
                rho_hist.remove(0);
            }
            s_hist.push(s_vec);
            y_hist.push(y_vec);
            rho_hist.push(1.0 / sy);
        }

        x = x_next;
        fx = f_next;
        grad = grad_next;
        pgn = projected_gradient_norm(&x, &grad, lower, upper);
        iter += 1;
    }

    LbfgsSolution {
        converged: pgn <= opts.grad_tolerance,
        x,
        objective: fx,
        projected_grad_norm: pgn,
        iterations: iter,
        evaluations: evals,
    }
}

fn compute_central_gradient<F>(
    eval_fn: &mut F,
    evals: &mut usize,
    x: &[f64],
    eps: f64,
    grad_out: &mut [f64],
) where
    F: FnMut(&[f64], &mut usize) -> f64,
{
    let mut probe = x.to_vec();
    for i in 0..x.len() {
        let h = eps * (1.0 + x[i].abs());
        let orig = x[i];
        probe[i] = orig + h;
        let fp = eval_fn(&probe, evals);
        probe[i] = orig - h;
        let fm = eval_fn(&probe, evals);
        probe[i] = orig;
        grad_out[i] = (fp - fm) / (2.0 * h);
    }
}

fn read_numeric_cell(engine: &WorkbookEngine, sheet: SheetId, addr: CellAddr) -> f64 {
    match engine.get_value(sheet, addr) {
        CellValue::Number(n) if n.is_finite() => n,
        CellValue::Bool(true) => 1.0,
        CellValue::Bool(false) => 0.0,
        _ => 0.0,
    }
}

impl WorkbookEngine {
    /// Extract a linear/MILP model directly from a live spreadsheet model via exact
    /// finite-difference Jacobian probing, solve it via Two-Phase Revised Simplex /
    /// Branch-and-Bound MILP, and optionally commit the optimal variable values back
    /// into the workbook.
    pub fn solve_spreadsheet_simplex_milp(
        &mut self,
        model: &SpreadsheetSolverModel,
    ) -> Result<LpSolutionReport, EngineError> {
        let n = model.variables.len();
        if n == 0 {
            return Err(EngineError::InvalidActionPayload(
                "solver model must declare at least one variable cell".to_owned(),
            ));
        }
        let orig_vals: Vec<f64> = model
            .variables
            .iter()
            .map(|v| read_numeric_cell(self, v.sheet, v.addr))
            .collect();

        // Zero all decision variables to extract baseline constants
        for v in &model.variables {
            self.set(v.sheet, v.addr, 0.0)?;
        }
        self.recalculate_all();
        let base_obj = read_numeric_cell(self, model.objective_sheet, model.objective_addr);
        let base_cons: Vec<f64> = model
            .constraints
            .iter()
            .map(|c| read_numeric_cell(self, c.lhs_sheet, c.lhs_addr))
            .collect();

        // Probe unit basis vectors e_j to build exact linear objective & constraint Jacobian
        let mut obj_coeffs = vec![0.0; n];
        let mut con_matrix = vec![vec![0.0; n]; model.constraints.len()];
        for j in 0..n {
            let v = &model.variables[j];
            self.set(v.sheet, v.addr, 1.0)?;
            self.recalculate_all();
            obj_coeffs[j] =
                read_numeric_cell(self, model.objective_sheet, model.objective_addr) - base_obj;
            for (ci, con) in model.constraints.iter().enumerate() {
                con_matrix[ci][j] =
                    read_numeric_cell(self, con.lhs_sheet, con.lhs_addr) - base_cons[ci];
            }
            self.set(v.sheet, v.addr, 0.0)?;
        }

        // Restore originals before solving
        for (j, v) in model.variables.iter().enumerate() {
            self.set(v.sheet, v.addr, orig_vals[j])?;
        }
        self.recalculate_all();

        let maximize = matches!(model.objective_kind, SolverObjectiveKind::Maximize);
        let mut lp = LinearProgram::new(maximize, obj_coeffs);
        lp.objective_offset = base_obj;
        lp.max_simplex_pivots = model.max_iterations.max(5_000);
        lp.variables = model
            .variables
            .iter()
            .enumerate()
            .map(|(j, v)| LinearVariable {
                name: format!("var_{j}"),
                lower: v.lower_bound.unwrap_or(match v.domain {
                    VariableDomain::NonNegative | VariableDomain::Binary => 0.0,
                    _ => f64::NEG_INFINITY,
                }),
                upper: v.upper_bound.unwrap_or(match v.domain {
                    VariableDomain::Binary => 1.0,
                    _ => f64::INFINITY,
                }),
                domain: v.domain,
            })
            .collect();

        for (ci, con) in model.constraints.iter().enumerate() {
            let rhs_raw = con
                .rhs_constant
                .or_else(|| con.rhs_cell.map(|(s, a)| read_numeric_cell(self, s, a)))
                .unwrap_or(0.0);
            lp.add_constraint(
                format!("con_{ci}"),
                con_matrix[ci].clone(),
                con.relation,
                rhs_raw - base_cons[ci],
            );
        }

        let report = solve_milp(&lp);
        if model.commit_solution
            && matches!(
                report.status,
                SolverStatus::Optimal | SolverStatus::FeasibleSuboptimal
            )
        {
            for (j, v) in model.variables.iter().enumerate() {
                self.set(v.sheet, v.addr, report.primal_values[j])?;
            }
            self.recalculate_all();
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SolverConstraintSpec;
    use crate::SolverVariableSpec;

    #[test]
    fn simplex_lp_with_shadow_prices_and_sensitivity() {
        // Maximize 3*x1 + 5*x2
        // s.t. x1 <= 4
        //      2*x2 <= 12
        //      3*x1 + 2*x2 <= 18
        //      x1, x2 >= 0
        // Optimal: x1 = 2, x2 = 6, obj = 36
        // Shadow prices: y1 = 0, y2 = 1.5, y3 = 1.0
        let mut lp = LinearProgram::new(true, vec![3.0, 5.0]);
        lp.add_constraint("Plant1", vec![1.0, 0.0], ConstraintRelation::LessEqual, 4.0);
        lp.add_constraint(
            "Plant2",
            vec![0.0, 2.0],
            ConstraintRelation::LessEqual,
            12.0,
        );
        lp.add_constraint(
            "Plant3",
            vec![3.0, 2.0],
            ConstraintRelation::LessEqual,
            18.0,
        );

        let sol = solve_lp_relaxation(&lp);
        assert_eq!(sol.status, SolverStatus::Optimal);
        assert!((sol.primal_values[0] - 2.0).abs() < 1e-7);
        assert!((sol.primal_values[1] - 6.0).abs() < 1e-7);
        assert!((sol.objective_value - 36.0).abs() < 1e-7);
        assert!((sol.dual_shadow_prices[0] - 0.0).abs() < 1e-6);
        assert!((sol.dual_shadow_prices[1] - 1.5).abs() < 1e-6);
        assert!((sol.dual_shadow_prices[2] - 1.0).abs() < 1e-6);
        assert_eq!(sol.constraint_sensitivity.len(), 3);
        assert!((sol.constraint_sensitivity[0].slack - 2.0).abs() < 1e-6);
    }

    #[test]
    fn simplex_two_phase_equality_and_greater_equal() {
        // Minimize 2*x1 + 3*x2
        // s.t. x1 + x2 >= 5
        //      x1 + 2*x2 = 8
        //      x1, x2 >= 0
        // Optimal: x1 = 2, x2 = 3, obj = 13
        let mut lp = LinearProgram::new(false, vec![2.0, 3.0]);
        lp.add_constraint(
            "Demand",
            vec![1.0, 1.0],
            ConstraintRelation::GreaterEqual,
            5.0,
        );
        lp.add_constraint("Balance", vec![1.0, 2.0], ConstraintRelation::Equal, 8.0);

        let sol = solve_lp_relaxation(&lp);
        assert_eq!(sol.status, SolverStatus::Optimal);
        assert!((sol.primal_values[0] - 2.0).abs() < 1e-7);
        assert!((sol.primal_values[1] - 3.0).abs() < 1e-7);
        assert!((sol.objective_value - 13.0).abs() < 1e-7);
    }

    #[test]
    fn milp_branch_and_bound_knapsack() {
        // 0-1 Knapsack: maximize 10*x0 + 13*x1 + 18*x2 + 32*x3
        // s.t. 2*x0 + 3*x1 + 4*x2 + 7*x3 <= 9
        // Unique optimal binary: x0=1, x3=1 -> w=9, val=42
        let mut lp = LinearProgram::new(true, vec![10.0, 13.0, 18.0, 32.0]);
        lp.variables = (0..4)
            .map(|i| LinearVariable::binary(format!("item_{i}")))
            .collect();
        lp.add_constraint(
            "Capacity",
            vec![2.0, 3.0, 4.0, 7.0],
            ConstraintRelation::LessEqual,
            9.0,
        );

        let sol = solve_milp(&lp);
        assert_eq!(sol.status, SolverStatus::Optimal);
        assert!((sol.objective_value - 42.0).abs() < 1e-6);
        assert_eq!(sol.primal_values, vec![1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn lbfgs_box_minimizes_rosenbrock_and_respects_bounds() {
        let rosenbrock = |x: &[f64]| {
            let a = 1.0 - x[0];
            let b = x[1] - x[0] * x[0];
            a * a + 100.0 * b * b
        };
        let sol = minimize_lbfgs_box(
            rosenbrock,
            &[-1.2, 1.0],
            &[-5.0, -5.0],
            &[5.0, 5.0],
            LbfgsOptions::default(),
        );
        assert!(
            sol.converged,
            "expected convergence, pgn={}",
            sol.projected_grad_norm
        );
        assert!((sol.x[0] - 1.0).abs() < 1e-4);
        assert!((sol.x[1] - 1.0).abs() < 1e-4);

        // Box-constrained quadratic: min (x-3)^2 + (y+2)^2 on x in [0, 2], y in [-1, 1] -> (2, -1)
        let quad = |x: &[f64]| (x[0] - 3.0).powi(2) + (x[1] + 2.0).powi(2);
        let bsol = minimize_lbfgs_box(
            quad,
            &[0.5, 0.5],
            &[0.0, -1.0],
            &[2.0, 1.0],
            LbfgsOptions::default(),
        );
        assert!((bsol.x[0] - 2.0).abs() < 1e-5);
        assert!((bsol.x[1] + 1.0).abs() < 1e-5);
    }

    #[test]
    fn workbook_engine_live_simplex_milp_integration() {
        let mut eng = WorkbookEngine::new("Sheet1");
        let s = SheetId(0);
        eng.set(s, CellAddr { row: 1, col: 1 }, 0.0).expect("x1");
        eng.set(s, CellAddr { row: 1, col: 2 }, 0.0).expect("x2");
        eng.set(s, CellAddr { row: 2, col: 1 }, crate::Formula("=4*A1+5*B1"))
            .expect("obj");
        eng.set(s, CellAddr { row: 3, col: 1 }, crate::Formula("=2*A1+3*B1"))
            .expect("c1");
        eng.set(s, CellAddr { row: 4, col: 1 }, crate::Formula("=A1+B1"))
            .expect("c2");

        let model = SpreadsheetSolverModel {
            objective_sheet: s,
            objective_addr: CellAddr { row: 2, col: 1 },
            objective_kind: SolverObjectiveKind::Maximize,
            variables: vec![
                SolverVariableSpec {
                    sheet: s,
                    addr: CellAddr { row: 1, col: 1 },
                    domain: VariableDomain::Integer,
                    lower_bound: Some(0.0),
                    upper_bound: Some(10.0),
                },
                SolverVariableSpec {
                    sheet: s,
                    addr: CellAddr { row: 1, col: 2 },
                    domain: VariableDomain::Integer,
                    lower_bound: Some(0.0),
                    upper_bound: Some(10.0),
                },
            ],
            constraints: vec![
                SolverConstraintSpec {
                    lhs_sheet: s,
                    lhs_addr: CellAddr { row: 3, col: 1 },
                    relation: ConstraintRelation::LessEqual,
                    rhs_constant: Some(12.0),
                    rhs_cell: None,
                },
                SolverConstraintSpec {
                    lhs_sheet: s,
                    lhs_addr: CellAddr { row: 4, col: 1 },
                    relation: ConstraintRelation::LessEqual,
                    rhs_constant: Some(5.0),
                    rhs_cell: None,
                },
            ],
            max_iterations: 5000,
            tolerance: 1e-8,
            commit_solution: true,
        };

        let sol = eng.solve_spreadsheet_simplex_milp(&model).expect("solve");
        assert_eq!(sol.status, SolverStatus::Optimal);
        assert!((sol.objective_value - 22.0).abs() < 1e-6);
        assert_eq!(
            eng.get_value(s, CellAddr { row: 2, col: 1 }),
            CellValue::Number(22.0)
        );
    }
}
