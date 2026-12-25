#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use xlsx6_grid::{CellAddr, CellValue, SheetId};

use crate::{
    EngineError, SolverObjectiveKind, SolverStatus, SpreadsheetSolverModel, VariableDomain,
    WorkbookEngine,
};

use super::{
    infeasible_report, solve_lp_relaxation, LinearProgram, LinearVariable, LpSolutionReport,
    EPS_FEAS, EPS_INT,
};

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
