#![forbid(unsafe_code)]

//! GRG Nonlinear Branch-and-Bound, Deterministic Evolutionary Differential-Evolution Solver,
//! and Answer / Sensitivity / Limits report builders for [`SpreadsheetSolverModel`].

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use xlsx6_edit::{
    CellInput, ConstraintRelation, EngineError, SolverObjectiveKind, SolverStatus,
    SpreadsheetSolverModel, VariableDomain, WorkbookEngine,
};
use xlsx6_formula::WorkbookView;
use xlsx6_grid::CellValue;

use crate::forecast_simulation::Pcg64Rng;
use crate::solver_lp_simplex::{minimize_lbfgs_box, LbfgsOptions};

/// Fail-Closed cap on Branch-and-Bound nodes explored by GRG Nonlinear B&B.
pub const MAX_GRG_BNB_NODES: usize = 256;
/// Fail-Closed cap on sensitivity rows computed by finite-difference perturbation.
pub const MAX_SENSITIVITY_ROWS: usize = 32;
/// Fail-Closed cap on variables analyzed for feasible limits.
pub const MAX_LIMIT_VARS: usize = 32;

const BIG_PENALTY: f64 = 1e30;
const EPS_INT: f64 = 1e-6;
const EPS_FEAS: f64 = 1e-6;

/// Options controlling [`solve_spreadsheet_grg_bnb`].
#[derive(Debug, Clone, PartialEq)]
pub struct GrgBnbOptions {
    pub max_bnb_nodes: usize,
    pub max_lbfgs_iters: usize,
    pub penalty_stages: usize,
    pub all_different_groups: Vec<Vec<usize>>,
}

impl Default for GrgBnbOptions {
    fn default() -> Self {
        Self {
            max_bnb_nodes: 128,
            max_lbfgs_iters: 120,
            penalty_stages: 4,
            all_different_groups: Vec::new(),
        }
    }
}

/// Options controlling [`solve_spreadsheet_evolutionary`].
#[derive(Debug, Clone, PartialEq)]
pub struct EvolutionarySolverOptions {
    pub population_size: usize,
    pub max_generations: usize,
    pub stall_generations: usize,
    pub seed: u64,
    pub mutation_factor: f64,
    pub crossover_rate: f64,
    pub default_half_span: f64,
    pub all_different_groups: Vec<Vec<usize>>,
}

impl Default for EvolutionarySolverOptions {
    fn default() -> Self {
        Self {
            population_size: 24,
            max_generations: 200,
            stall_generations: 25,
            seed: 0x9E37_79B9_7F4A_7C15,
            mutation_factor: 0.7,
            crossover_rate: 0.85,
            default_half_span: 128.0,
            all_different_groups: Vec::new(),
        }
    }
}

/// Solution summary returned by GRG Nonlinear B&B and Evolutionary solvers.
#[derive(Debug, Clone, PartialEq)]
pub struct NonlinearSolverResult {
    pub status: SolverStatus,
    pub initial_objective: f64,
    pub final_objective: f64,
    pub initial_variables: Vec<f64>,
    pub final_variables: Vec<f64>,
    pub max_constraint_violation: f64,
    pub evaluations: usize,
    pub iterations: usize,
}

/// Per-variable entry in Answer, Sensitivity, and Limits solver reports.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverVariableReport {
    pub cell_a1: String,
    pub domain: VariableDomain,
    pub initial_value: f64,
    pub final_value: f64,
    pub objective_gradient: Option<f64>,
    pub reduced_cost: Option<f64>,
    pub lower_limit: Option<f64>,
    pub lower_objective: Option<f64>,
    pub upper_limit: Option<f64>,
    pub upper_objective: Option<f64>,
}

/// Per-constraint entry in Answer and Sensitivity solver reports.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverConstraintReport {
    pub cell_a1: String,
    pub cell_value: f64,
    pub relation: ConstraintRelation,
    pub rhs_value: f64,
    pub binding: bool,
    pub slack: f64,
    pub shadow_price: Option<f64>,
}

/// Combined Answer, Sensitivity, and Limits report for a solved [`SpreadsheetSolverModel`].
#[derive(Debug, Clone, PartialEq)]
pub struct SolverFullReport {
    pub status: SolverStatus,
    pub objective_cell_a1: String,
    pub initial_objective: f64,
    pub final_objective: f64,
    pub variables: Vec<SolverVariableReport>,
    pub constraints: Vec<SolverConstraintReport>,
}

fn read_num(
    engine: &WorkbookEngine,
    sheet: xlsx6_grid::SheetId,
    addr: xlsx6_grid::CellAddr,
) -> f64 {
    match engine.sheet(sheet).map(|s| s.get_value(addr)) {
        Some(CellValue::Number(n)) if n.is_finite() => n,
        Some(CellValue::Bool(b)) => {
            if b {
                1.0
            } else {
                0.0
            }
        }
        Some(CellValue::Blank) => 0.0,
        _ => f64::NAN,
    }
}

fn apply_vars(engine: &mut WorkbookEngine, model: &SpreadsheetSolverModel, x: &[f64]) {
    for (v, &val) in model.variables.iter().zip(x.iter()) {
        engine.put_cell(
            v.sheet,
            v.addr,
            CellInput::Value(CellValue::Number(val)),
            None,
        );
    }
    engine.recalculate_all();
}

fn eval_model_state(
    engine: &mut WorkbookEngine,
    model: &SpreadsheetSolverModel,
    x: &[f64],
    all_diff: &[Vec<usize>],
) -> (f64, Vec<(f64, f64, f64)>, f64) {
    apply_vars(engine, model, x);
    let obj = read_num(engine, model.objective_sheet, model.objective_addr);
    let mut con_evals = Vec::with_capacity(model.constraints.len());
    let mut max_viol = 0.0f64;
    for c in &model.constraints {
        let lhs = read_num(engine, c.lhs_sheet, c.lhs_addr);
        let rhs = match (c.rhs_constant, c.rhs_cell) {
            (Some(k), _) => k,
            (None, Some((rs, ra))) => read_num(engine, rs, ra),
            (None, None) => 0.0,
        };
        let viol = if !lhs.is_finite() || !rhs.is_finite() {
            1e6
        } else {
            match c.relation {
                ConstraintRelation::LessEqual => (lhs - rhs).max(0.0),
                ConstraintRelation::GreaterEqual => (rhs - lhs).max(0.0),
                ConstraintRelation::Equal => (lhs - rhs).abs(),
            }
        };
        if viol > max_viol {
            max_viol = viol;
        }
        con_evals.push((lhs, rhs, viol));
    }
    for (v, &val) in model.variables.iter().zip(x.iter()) {
        if !val.is_finite() {
            max_viol = max_viol.max(1e6);
            continue;
        }
        match v.domain {
            VariableDomain::Binary => {
                let d = val.abs().min((val - 1.0).abs());
                if d > EPS_INT {
                    max_viol = max_viol.max(d);
                }
            }
            VariableDomain::Integer => {
                let d = (val - val.round()).abs();
                if d > EPS_INT {
                    max_viol = max_viol.max(d);
                }
            }
            VariableDomain::NonNegative => {
                if val < -EPS_FEAS {
                    max_viol = max_viol.max(-val);
                }
            }
            VariableDomain::Continuous => {}
        }
    }
    for group in all_diff {
        let mut seen = Vec::with_capacity(group.len());
        for &idx in group {
            if let Some(&v) = x.get(idx) {
                let iv = v.round() as i64;
                if seen.contains(&iv) {
                    max_viol = max_viol.max(1.0);
                } else {
                    seen.push(iv);
                }
            }
        }
    }
    (obj, con_evals, max_viol)
}

fn objective_score(kind: SolverObjectiveKind, obj: f64) -> f64 {
    if !obj.is_finite() {
        return BIG_PENALTY;
    }
    match kind {
        SolverObjectiveKind::Maximize => -obj,
        SolverObjectiveKind::Minimize => obj,
        SolverObjectiveKind::ValueOf(target) => (obj - target).powi(2),
    }
}

fn var_bounds(model: &SpreadsheetSolverModel, default_half_span: f64) -> (Vec<f64>, Vec<f64>) {
    let mut lb = Vec::with_capacity(model.variables.len());
    let mut ub = Vec::with_capacity(model.variables.len());
    for v in &model.variables {
        let lo = match v.domain {
            VariableDomain::Binary => v.lower_bound.unwrap_or(0.0).max(0.0),
            VariableDomain::NonNegative => v.lower_bound.unwrap_or(0.0).max(0.0),
            VariableDomain::Continuous | VariableDomain::Integer => {
                v.lower_bound.unwrap_or(-default_half_span)
            }
        };
        let hi = match v.domain {
            VariableDomain::Binary => v.upper_bound.unwrap_or(1.0).min(1.0),
            _ => v.upper_bound.unwrap_or(default_half_span),
        };
        lb.push(lo.min(hi));
        ub.push(hi.max(lo));
    }
    (lb, ub)
}

fn solve_continuous_grg_node(
    engine: &mut WorkbookEngine,
    model: &SpreadsheetSolverModel,
    start: &[f64],
    lb: &[f64],
    ub: &[f64],
    opts: &GrgBnbOptions,
    eval_counter: &mut usize,
) -> (Vec<f64>, f64, f64, usize) {
    let mut cur: Vec<f64> = start
        .iter()
        .enumerate()
        .map(|(i, &v)| v.clamp(lb[i], ub[i]))
        .collect();
    let mut total_iters = 0usize;
    let mut penalty = 10.0;

    for _stage in 0..opts.penalty_stages.max(1) {
        let lbfgs_opts = LbfgsOptions {
            history_size: 8,
            max_iterations: opts.max_lbfgs_iters.max(20),
            grad_tolerance: model.tolerance.max(1e-7),
            finite_diff_step: 1e-6,
            armijo_c1: 1e-4,
        };
        let sol = minimize_lbfgs_box(
            |x: &[f64]| -> f64 {
                *eval_counter += 1;
                let (obj, cons, _) = eval_model_state(engine, model, x, &[]);
                let mut cost = objective_score(model.objective_kind, obj);
                for &(_, _, viol) in &cons {
                    if viol > 0.0 {
                        cost += penalty * viol * viol + penalty * viol;
                    }
                }
                if cost.is_finite() {
                    cost
                } else {
                    BIG_PENALTY
                }
            },
            &cur,
            lb,
            ub,
            lbfgs_opts,
        );
        cur = sol.x;
        total_iters += sol.iterations;
        penalty *= 10.0;
    }
    *eval_counter += 1;
    let (obj, _, viol) = eval_model_state(engine, model, &cur, &[]);
    (cur, obj, viol, total_iters)
}

#[derive(Clone)]
struct GrgNode {
    score_key: f64,
    lb: Vec<f64>,
    ub: Vec<f64>,
    start: Vec<f64>,
    depth: usize,
}

impl PartialEq for GrgNode {
    fn eq(&self, other: &Self) -> bool {
        self.score_key.to_bits() == other.score_key.to_bits() && self.depth == other.depth
    }
}
impl Eq for GrgNode {}
impl PartialOrd for GrgNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for GrgNode {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap by score_key (lower score is better)
        other
            .score_key
            .partial_cmp(&self.score_key)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.depth.cmp(&self.depth))
    }
}

/// Solves a nonlinear spreadsheet model with continuous GRG (projected L-BFGS + augmented penalty)
/// wrapped in Best-Bound Branch-and-Bound for `Integer`/`Binary` variables.
pub fn solve_spreadsheet_grg_bnb(
    engine: &mut WorkbookEngine,
    model: &SpreadsheetSolverModel,
    opts: &GrgBnbOptions,
) -> Result<NonlinearSolverResult, EngineError> {
    if model.variables.is_empty() {
        return Err(EngineError::InvalidActionPayload(
            "solver model requires at least one decision variable".to_owned(),
        ));
    }
    let init_vars: Vec<f64> = model
        .variables
        .iter()
        .map(|v| {
            let x = read_num(engine, v.sheet, v.addr);
            if x.is_finite() {
                x
            } else {
                0.0
            }
        })
        .collect();
    let init_obj = read_num(engine, model.objective_sheet, model.objective_addr);
    let (base_lb, base_ub) = var_bounds(model, 1e6);

    let int_indices: Vec<usize> = model
        .variables
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            matches!(v.domain, VariableDomain::Integer | VariableDomain::Binary).then_some(i)
        })
        .collect();

    let max_nodes = opts.max_bnb_nodes.clamp(1, MAX_GRG_BNB_NODES);
    let mut heap = BinaryHeap::new();
    heap.push(GrgNode {
        score_key: f64::NEG_INFINITY,
        lb: base_lb,
        ub: base_ub,
        start: init_vars.clone(),
        depth: 0,
    });

    let mut evals = 0usize;
    let mut iters = 0usize;
    let mut best_feasible: Option<(Vec<f64>, f64, f64, f64)> = None;
    let mut best_any: Option<(Vec<f64>, f64, f64)> = None;
    let mut nodes = 0usize;

    while let Some(node) = heap.pop() {
        if nodes >= max_nodes {
            break;
        }
        if let Some((_, _, best_score, _)) = &best_feasible {
            if node.score_key > *best_score + 1e-6 {
                continue;
            }
        }
        nodes += 1;
        let (x, obj, viol, it) = solve_continuous_grg_node(
            engine,
            model,
            &node.start,
            &node.lb,
            &node.ub,
            opts,
            &mut evals,
        );
        iters += it;
        let sc = objective_score(model.objective_kind, obj);
        if best_any.as_ref().map_or(true, |(_, _, bv)| viol < *bv) {
            best_any = Some((x.clone(), obj, viol));
        }

        // Check integrality
        let branch_var = int_indices
            .iter()
            .copied()
            .filter_map(|i| {
                let frac = (x[i] - x[i].round()).abs();
                (frac > EPS_INT).then_some((i, x[i], 0.5 - (frac - 0.5).abs()))
            })
            .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(Ordering::Equal));

        if let Some((bi, bv, _)) = branch_var {
            let fl = bv.floor();
            let cl = bv.ceil();
            if fl >= node.lb[bi] {
                let mut ub_l = node.ub.clone();
                ub_l[bi] = fl;
                let mut st_l = x.clone();
                st_l[bi] = fl;
                heap.push(GrgNode {
                    score_key: sc,
                    lb: node.lb.clone(),
                    ub: ub_l,
                    start: st_l,
                    depth: node.depth + 1,
                });
            }
            if cl <= node.ub[bi] {
                let mut lb_r = node.lb.clone();
                lb_r[bi] = cl;
                let mut st_r = x.clone();
                st_r[bi] = cl;
                heap.push(GrgNode {
                    score_key: sc,
                    lb: lb_r,
                    ub: node.ub.clone(),
                    start: st_r,
                    depth: node.depth + 1,
                });
            }
        } else {
            let mut x_clean = x;
            for &idx in &int_indices {
                x_clean[idx] = x_clean[idx].round();
            }
            evals += 1;
            let (obj_c, _, viol_c) =
                eval_model_state(engine, model, &x_clean, &opts.all_different_groups);
            let sc_c = objective_score(model.objective_kind, obj_c);
            if viol_c <= model.tolerance.max(1e-4)
                && best_feasible
                    .as_ref()
                    .map_or(true, |(_, _, bsc, _)| sc_c < *bsc)
            {
                best_feasible = Some((x_clean, obj_c, sc_c, viol_c));
            }
        }
    }

    let (status, final_vars, final_obj, max_viol) = if let Some((xv, ov, _, vv)) = best_feasible {
        let st = if nodes < max_nodes {
            SolverStatus::Optimal
        } else {
            SolverStatus::FeasibleSuboptimal
        };
        (st, xv, ov, vv)
    } else if let Some((xv, ov, vv)) = best_any {
        (SolverStatus::Infeasible, xv, ov, vv)
    } else {
        (
            SolverStatus::Infeasible,
            init_vars.clone(),
            init_obj,
            f64::INFINITY,
        )
    };

    if model.commit_solution
        && matches!(
            status,
            SolverStatus::Optimal | SolverStatus::FeasibleSuboptimal
        )
    {
        apply_vars(engine, model, &final_vars);
    } else {
        apply_vars(engine, model, &init_vars);
    }

    Ok(NonlinearSolverResult {
        status,
        initial_objective: init_obj,
        final_objective: final_obj,
        initial_variables: init_vars,
        final_variables: final_vars,
        max_constraint_violation: max_viol,
        evaluations: evals,
        iterations: iters,
    })
}

fn repair_candidate(
    x: &mut [f64],
    model: &SpreadsheetSolverModel,
    lb: &[f64],
    ub: &[f64],
    all_diff: &[Vec<usize>],
) {
    for (i, v) in model.variables.iter().enumerate() {
        let mut val = x[i].clamp(lb[i], ub[i]);
        match v.domain {
            VariableDomain::Binary => val = if val >= 0.5 { 1.0 } else { 0.0 },
            VariableDomain::Integer => val = val.round().clamp(lb[i].ceil(), ub[i].floor()),
            VariableDomain::NonNegative => val = val.max(0.0),
            VariableDomain::Continuous => {}
        }
        x[i] = val;
    }
    for group in all_diff {
        let m = group.len();
        if m <= 1 {
            continue;
        }
        let mut order: Vec<(usize, f64)> = group
            .iter()
            .filter_map(|&idx| x.get(idx).map(|&v| (idx, v)))
            .collect();
        order.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal));
        for (rank, (idx, _)) in order.into_iter().enumerate() {
            x[idx] = (rank + 1) as f64;
        }
    }
}

#[derive(Clone)]
struct EvoCand {
    x: Vec<f64>,
    obj: f64,
    score: f64,
    viol: f64,
    feasible: bool,
}

impl EvoCand {
    fn beats(&self, other: &Self) -> bool {
        match (self.feasible, other.feasible) {
            (true, false) => true,
            (false, true) => false,
            (false, false) => {
                if (self.viol - other.viol).abs() > 1e-12 {
                    self.viol < other.viol
                } else {
                    self.score < other.score
                }
            }
            (true, true) => self.score < other.score,
        }
    }
}

/// Deterministic caller-seeded Evolutionary (Differential Evolution) solver supporting
/// continuous, integer, binary, and `all_different` variables with Deb feasibility rules.
pub fn solve_spreadsheet_evolutionary(
    engine: &mut WorkbookEngine,
    model: &SpreadsheetSolverModel,
    opts: &EvolutionarySolverOptions,
) -> Result<NonlinearSolverResult, EngineError> {
    if model.variables.is_empty() {
        return Err(EngineError::InvalidActionPayload(
            "solver model requires at least one decision variable".to_owned(),
        ));
    }
    let n = model.variables.len();
    let init_vars: Vec<f64> = model
        .variables
        .iter()
        .map(|v| {
            let x = read_num(engine, v.sheet, v.addr);
            if x.is_finite() {
                x
            } else {
                0.0
            }
        })
        .collect();
    let init_obj = read_num(engine, model.objective_sheet, model.objective_addr);
    let (mut lb, mut ub) = var_bounds(model, opts.default_half_span.max(1.0));
    for group in &opts.all_different_groups {
        let m = group.len() as f64;
        for &idx in group {
            if idx < n {
                lb[idx] = 1.0;
                ub[idx] = m.max(1.0);
            }
        }
    }

    let pop_size = opts.population_size.clamp(6, 64);
    let max_gens = opts.max_generations.clamp(1, 500);
    let stall_limit = opts.stall_generations.max(5);
    let feas_tol = model.tolerance.max(1e-5);
    let mut rng = Pcg64Rng::from_seed(opts.seed);
    let mut evals = 0usize;

    let mut make_cand = |engine: &mut WorkbookEngine, mut x: Vec<f64>| -> EvoCand {
        repair_candidate(&mut x, model, &lb, &ub, &opts.all_different_groups);
        evals += 1;
        let (obj, _, viol) = eval_model_state(engine, model, &x, &opts.all_different_groups);
        let score = objective_score(model.objective_kind, obj);
        EvoCand {
            x,
            obj,
            score,
            viol,
            feasible: viol <= feas_tol && obj.is_finite(),
        }
    };

    let mut pop = Vec::with_capacity(pop_size);
    pop.push(make_cand(engine, init_vars.clone()));
    for _ in 1..pop_size {
        let x: Vec<f64> = (0..n)
            .map(|i| lb[i] + (ub[i] - lb[i]) * rng.next_f64_open01())
            .collect();
        pop.push(make_cand(engine, x));
    }

    let mut best_idx = 0usize;
    for i in 1..pop.len() {
        if pop[i].beats(&pop[best_idx]) {
            best_idx = i;
        }
    }

    let mut gens_run = 0usize;
    let mut stall = 0usize;
    for _g in 0..max_gens {
        gens_run += 1;
        let mut improved = false;
        let best_x = pop[best_idx].x.clone();
        for i in 0..pop_size {
            let mut r1 = (rng.next_u64() as usize) % pop_size;
            while r1 == i {
                r1 = (rng.next_u64() as usize) % pop_size;
            }
            let mut r2 = (rng.next_u64() as usize) % pop_size;
            while r2 == i || r2 == r1 {
                r2 = (rng.next_u64() as usize) % pop_size;
            }
            let j_rand = (rng.next_u64() as usize) % n;
            let mut trial = pop[i].x.clone();
            for j in 0..n {
                if j == j_rand || rng.next_f64_open01() < opts.crossover_rate {
                    trial[j] = best_x[j] + opts.mutation_factor * (pop[r1].x[j] - pop[r2].x[j]);
                }
            }
            let cand = make_cand(engine, trial);
            if cand.beats(&pop[i]) {
                pop[i] = cand;
                if pop[i].beats(&pop[best_idx]) {
                    best_idx = i;
                    improved = true;
                }
            }
        }
        if improved {
            stall = 0;
        } else {
            stall += 1;
            if stall >= stall_limit {
                break;
            }
        }
    }

    let best = pop[best_idx].clone();
    let status = if best.feasible {
        SolverStatus::Optimal
    } else {
        SolverStatus::Infeasible
    };
    if model.commit_solution && best.feasible {
        apply_vars(engine, model, &best.x);
    } else {
        apply_vars(engine, model, &init_vars);
    }

    Ok(NonlinearSolverResult {
        status,
        initial_objective: init_obj,
        final_objective: best.obj,
        initial_variables: init_vars,
        final_variables: best.x,
        max_constraint_violation: best.viol,
        evaluations: evals,
        iterations: gens_run,
    })
}

/// Builds Answer, Sensitivity, and Limits reports around a solved [`NonlinearSolverResult`].
pub fn build_solver_reports(
    engine: &mut WorkbookEngine,
    model: &SpreadsheetSolverModel,
    solution: &NonlinearSolverResult,
) -> SolverFullReport {
    let saved_vars: Vec<f64> = model
        .variables
        .iter()
        .map(|v| read_num(engine, v.sheet, v.addr))
        .collect();
    let (lb, ub) = var_bounds(model, 1e6);

    let (base_obj, base_cons, _) = eval_model_state(engine, model, &solution.final_variables, &[]);
    let is_continuous = model.variables.iter().all(|v| {
        matches!(
            v.domain,
            VariableDomain::Continuous | VariableDomain::NonNegative
        )
    });

    let mut var_reports = Vec::with_capacity(model.variables.len());
    for (i, v) in model.variables.iter().enumerate() {
        let mut grad = None;
        let mut reduced_cost = None;
        if is_continuous && i < MAX_SENSITIVITY_ROWS {
            let h = (solution.final_variables[i].abs() * 1e-5).max(1e-5);
            let mut xp = solution.final_variables.clone();
            xp[i] = (xp[i] + h).min(ub[i]);
            let mut xm = solution.final_variables.clone();
            xm[i] = (xm[i] - h).max(lb[i]);
            let span = xp[i] - xm[i];
            if span > 1e-12 {
                let (op, _, _) = eval_model_state(engine, model, &xp, &[]);
                let (om, _, _) = eval_model_state(engine, model, &xm, &[]);
                if op.is_finite() && om.is_finite() {
                    let g = (op - om) / span;
                    grad = Some(g);
                    let at_bound = (solution.final_variables[i] - lb[i]).abs() <= 1e-5
                        || (ub[i] - solution.final_variables[i]).abs() <= 1e-5;
                    reduced_cost = Some(if at_bound { g } else { 0.0 });
                }
            }
        }

        // Feasible single-variable limits via bisection holding other variables fixed
        let (lower_limit, lower_objective, upper_limit, upper_objective) = if i < MAX_LIMIT_VARS
            && matches!(
                solution.status,
                SolverStatus::Optimal | SolverStatus::FeasibleSuboptimal
            ) {
            let x0 = solution.final_variables[i];
            let search_dir =
                |engine: &mut WorkbookEngine, target: f64| -> (Option<f64>, Option<f64>) {
                    if !target.is_finite() || (target - x0).abs() <= 1e-9 {
                        return (Some(x0), Some(base_obj));
                    }
                    let mut lo_t = 0.0;
                    let mut hi_t = 1.0;
                    let mut x_try = solution.final_variables.clone();
                    // Verify target itself
                    x_try[i] = target;
                    let (o_t, _, v_t) = eval_model_state(engine, model, &x_try, &[]);
                    if v_t <= EPS_FEAS {
                        return (Some(target), Some(o_t));
                    }
                    let mut best_val = x0;
                    let mut best_obj = base_obj;
                    for _ in 0..24 {
                        let mid = 0.5 * (lo_t + hi_t);
                        let cand = x0 + mid * (target - x0);
                        x_try[i] = cand;
                        let (om, _, vm) = eval_model_state(engine, model, &x_try, &[]);
                        if vm <= EPS_FEAS {
                            lo_t = mid;
                            best_val = cand;
                            best_obj = om;
                        } else {
                            hi_t = mid;
                        }
                    }
                    (Some(best_val), Some(best_obj))
                };
            let lo_bound = if lb[i].is_finite() {
                lb[i]
            } else {
                x0 - x0.abs().max(100.0)
            };
            let hi_bound = if ub[i].is_finite() {
                ub[i]
            } else {
                x0 + x0.abs().max(100.0)
            };
            let (ll, lo) = search_dir(engine, lo_bound);
            let (ul, uo) = search_dir(engine, hi_bound);
            (ll, lo, ul, uo)
        } else {
            (None, None, None, None)
        };

        var_reports.push(SolverVariableReport {
            cell_a1: v.addr.to_a1(),
            domain: v.domain,
            initial_value: solution.initial_variables.get(i).copied().unwrap_or(0.0),
            final_value: solution.final_variables.get(i).copied().unwrap_or(0.0),
            objective_gradient: grad,
            reduced_cost,
            lower_limit,
            lower_objective,
            upper_limit,
            upper_objective,
        });
    }

    let mut con_reports = Vec::with_capacity(model.constraints.len());
    for (idx, c) in model.constraints.iter().enumerate() {
        let (lhs, rhs, viol) = base_cons[idx];
        let slack = match c.relation {
            ConstraintRelation::LessEqual => (rhs - lhs).max(0.0),
            ConstraintRelation::GreaterEqual => (lhs - rhs).max(0.0),
            ConstraintRelation::Equal => 0.0,
        };
        let binding = viol <= 1e-4 && slack <= 1e-4;
        let shadow_price = if is_continuous && idx < MAX_SENSITIVITY_ROWS {
            if !binding {
                Some(0.0)
            } else if let Some(rhs_k) = c.rhs_constant {
                let eps = rhs_k.abs().max(1.0) * 1e-3;
                let mut pert_model = model.clone();
                pert_model.commit_solution = false;
                pert_model.constraints[idx].rhs_constant = Some(rhs_k + eps);
                let opts = GrgBnbOptions {
                    max_bnb_nodes: 1,
                    max_lbfgs_iters: 40,
                    penalty_stages: 3,
                    all_different_groups: Vec::new(),
                };
                apply_vars(engine, model, &solution.final_variables);
                solve_spreadsheet_grg_bnb(engine, &pert_model, &opts)
                    .ok()
                    .and_then(|r| {
                        r.final_objective
                            .is_finite()
                            .then_some((r.final_objective - base_obj) / eps)
                    })
            } else {
                None
            }
        } else {
            None
        };
        con_reports.push(SolverConstraintReport {
            cell_a1: c.lhs_addr.to_a1(),
            cell_value: lhs,
            relation: c.relation,
            rhs_value: rhs,
            binding,
            slack,
            shadow_price,
        });
    }

    // Restore caller's workbook state cleanly
    apply_vars(engine, model, &saved_vars);

    SolverFullReport {
        status: solution.status,
        objective_cell_a1: model.objective_addr.to_a1(),
        initial_objective: solution.initial_objective,
        final_objective: solution.final_objective,
        variables: var_reports,
        constraints: con_reports,
    }
}
