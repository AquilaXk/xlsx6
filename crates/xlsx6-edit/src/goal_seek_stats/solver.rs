use xlsx6_grid::{CellValue, StoredCell};

use crate::{EngineError, WorkbookEngine};

use super::{
    clamp_bounds, ConstraintRelation, SolverConstraintSpec, SolverObjectiveKind,
    SolverSolutionReport, SolverStatus, SpreadsheetSolverModel, VariableDomain,
};

#[derive(Clone)]
struct DenseLp {
    c: Vec<f64>,
    a_ub: Vec<Vec<f64>>,
    b_ub: Vec<f64>,
    a_eq: Vec<Vec<f64>>,
    b_eq: Vec<f64>,
    lb: Vec<f64>,
    ub: Vec<Option<f64>>,
}

#[derive(Clone)]
struct LpResult {
    status: SolverStatus,
    x: Vec<f64>,
    obj_max: f64,
    dual_ub: Vec<f64>,
    reduced_costs: Vec<f64>,
    iterations: usize,
}

fn solve_standard_simplex_nonneg_max(
    c_orig: &[f64],
    rows_le: &[(Vec<f64>, f64)],
    rows_ge: &[(Vec<f64>, f64)],
    rows_eq: &[(Vec<f64>, f64)],
    max_iters: usize,
) -> (SolverStatus, Vec<f64>, f64, Vec<f64>, Vec<f64>, usize) {
    let n = c_orig.len();
    let m_le = rows_le.len();
    let m_ge = rows_ge.len();
    let m_eq = rows_eq.len();
    let m = m_le + m_ge + m_eq;
    if m == 0 {
        if c_orig.iter().any(|&ci| ci > 1e-11) {
            return (
                SolverStatus::Unbounded,
                vec![0.0; n],
                f64::INFINITY,
                Vec::new(),
                vec![0.0; n],
                0,
            );
        }
        return (
            SolverStatus::Optimal,
            vec![0.0; n],
            0.0,
            Vec::new(),
            c_orig.to_vec(),
            0,
        );
    }

    let mut norm_rows: Vec<(Vec<f64>, f64, i8)> = Vec::with_capacity(m);
    for (row, rhs) in rows_le {
        if *rhs >= 0.0 {
            norm_rows.push((row.clone(), *rhs, -1));
        } else {
            norm_rows.push((row.iter().map(|v| -v).collect(), -rhs, 1));
        }
    }
    for (row, rhs) in rows_ge {
        if *rhs >= 0.0 {
            norm_rows.push((row.clone(), *rhs, 1));
        } else {
            norm_rows.push((row.iter().map(|v| -v).collect(), -rhs, -1));
        }
    }
    for (row, rhs) in rows_eq {
        if *rhs >= 0.0 {
            norm_rows.push((row.clone(), *rhs, 0));
        } else {
            norm_rows.push((row.iter().map(|v| -v).collect(), -rhs, 0));
        }
    }

    let mut slack_cols = 0usize;
    let mut surplus_cols = 0usize;
    let mut art_cols = 0usize;
    for &(_, _, kind) in &norm_rows {
        match kind {
            -1 => slack_cols += 1,
            1 => {
                surplus_cols += 1;
                art_cols += 1;
            }
            _ => art_cols += 1,
        }
    }

    let total_vars = n + slack_cols + surplus_cols + art_cols;
    let rhs_col = total_vars;
    let mut tab = vec![vec![0.0; total_vars + 1]; m + 2];
    let mut basis = vec![0usize; m];

    let mut next_slack = n;
    let mut next_surplus = n + slack_cols;
    let mut next_art = n + slack_cols + surplus_cols;
    let art_start = next_art;

    for (r_idx, (coeffs, rhs, kind)) in norm_rows.iter().enumerate() {
        tab[r_idx][..n].copy_from_slice(&coeffs[..n]);
        tab[r_idx][rhs_col] = *rhs;
        match *kind {
            -1 => {
                tab[r_idx][next_slack] = 1.0;
                basis[r_idx] = next_slack;
                next_slack += 1;
            }
            1 => {
                tab[r_idx][next_surplus] = -1.0;
                next_surplus += 1;
                tab[r_idx][next_art] = 1.0;
                basis[r_idx] = next_art;
                next_art += 1;
            }
            _ => {
                tab[r_idx][next_art] = 1.0;
                basis[r_idx] = next_art;
                next_art += 1;
            }
        }
    }

    for j in 0..n {
        tab[m][j] = -c_orig[j];
    }

    for slot in &mut tab[m + 1][art_start..total_vars] {
        *slot = 1.0;
    }
    for r_idx in 0..m {
        if basis[r_idx] >= art_start {
            let (head, tail) = tab.split_at_mut(m + 1);
            for (dst, &src) in tail[0][..=rhs_col].iter_mut().zip(&head[r_idx][..=rhs_col]) {
                *dst -= src;
            }
        }
    }

    let mut iters = 0usize;
    let pivot_loop = |tab: &mut Vec<Vec<f64>>,
                      basis: &mut Vec<usize>,
                      obj_row: usize,
                      col_limit: usize,
                      iters: &mut usize|
     -> SolverStatus {
        while *iters < max_iters {
            let enter_col = tab[obj_row][..col_limit].iter().position(|&v| v < -1e-9);
            let p_col = match enter_col {
                Some(c) => c,
                None => return SolverStatus::Optimal,
            };

            let mut leave_row = None;
            let mut best_ratio = f64::INFINITY;
            for r in 0..m {
                let a_rc = tab[r][p_col];
                if a_rc > 1e-10 {
                    let ratio = tab[r][rhs_col] / a_rc;
                    if ratio < best_ratio - 1e-12
                        || ((ratio - best_ratio).abs() <= 1e-12
                            && leave_row.map_or(true, |lr| basis[r] < basis[lr]))
                    {
                        best_ratio = ratio;
                        leave_row = Some(r);
                    }
                }
            }
            let p_row = match leave_row {
                Some(r) => r,
                None => return SolverStatus::Unbounded,
            };

            let piv = tab[p_row][p_col];
            for v in &mut tab[p_row][..=rhs_col] {
                *v /= piv;
            }
            let piv_row_vals = tab[p_row][..=rhs_col].to_vec();
            for (r, row) in tab.iter_mut().enumerate() {
                if r == p_row {
                    continue;
                }
                let factor = row[p_col];
                if factor.abs() > 1e-14 {
                    for (dst, &pv) in row[..=rhs_col].iter_mut().zip(&piv_row_vals) {
                        *dst -= factor * pv;
                    }
                }
            }
            basis[p_row] = p_col;
            *iters += 1;
        }
        SolverStatus::IterationLimitReached
    };

    if art_cols > 0 {
        let p1_status = pivot_loop(&mut tab, &mut basis, m + 1, total_vars, &mut iters);
        if p1_status == SolverStatus::IterationLimitReached {
            return (
                SolverStatus::IterationLimitReached,
                vec![0.0; n],
                0.0,
                vec![0.0; m_le],
                vec![0.0; n],
                iters,
            );
        }
        if tab[m + 1][rhs_col].abs() > 1e-6 {
            return (
                SolverStatus::Infeasible,
                vec![0.0; n],
                f64::NAN,
                vec![0.0; m_le],
                vec![0.0; n],
                iters,
            );
        }
        for r in 0..m {
            if basis[r] >= art_start {
                if let Some(rep_col) = (0..art_start).find(|&c| tab[r][c].abs() > 1e-9) {
                    let piv = tab[r][rep_col];
                    for v in &mut tab[r][..=rhs_col] {
                        *v /= piv;
                    }
                    let piv_row_vals = tab[r][..=rhs_col].to_vec();
                    for (rr, row) in tab.iter_mut().enumerate().take(m + 1) {
                        if rr != r {
                            let f = row[rep_col];
                            for (dst, &pv) in row[..=rhs_col].iter_mut().zip(&piv_row_vals) {
                                *dst -= f * pv;
                            }
                        }
                    }
                    basis[r] = rep_col;
                }
            }
        }
    }

    let p2_status = pivot_loop(&mut tab, &mut basis, m, art_start, &mut iters);
    let mut x = vec![0.0; n];
    for r in 0..m {
        if basis[r] < n {
            x[basis[r]] = tab[r][rhs_col].max(0.0);
        }
    }
    let obj_val = tab[m][rhs_col];
    let mut duals = vec![0.0; m_le];
    for i in 0..m_le {
        if n + i < art_start {
            duals[i] = tab[m][n + i];
        }
    }
    let mut red = vec![0.0; n];
    for j in 0..n {
        red[j] = -tab[m][j];
    }
    (p2_status, x, obj_val, duals, red, iters)
}

fn solve_shifted_bounded_lp(lp: &DenseLp, max_iters: usize) -> LpResult {
    let n = lp.c.len();
    let mut c_shift_const = 0.0;
    for j in 0..n {
        c_shift_const += lp.c[j] * lp.lb[j];
    }

    let mut rows_le: Vec<(Vec<f64>, f64)> = Vec::new();
    let mut rows_eq: Vec<(Vec<f64>, f64)> = Vec::new();

    for (row, &b) in lp.a_ub.iter().zip(lp.b_ub.iter()) {
        let mut adj_b = b;
        for (&rv, &lb) in row.iter().zip(&lp.lb) {
            adj_b -= rv * lb;
        }
        rows_le.push((row.clone(), adj_b));
    }

    let orig_ub_cnt = rows_le.len();
    for j in 0..n {
        if let Some(ub) = lp.ub[j] {
            if ub < lp.lb[j] - 1e-9 {
                return LpResult {
                    status: SolverStatus::Infeasible,
                    x: lp.lb.clone(),
                    obj_max: f64::NAN,
                    dual_ub: vec![0.0; orig_ub_cnt],
                    reduced_costs: vec![0.0; n],
                    iterations: 0,
                };
            }
            let mut unit_r = vec![0.0; n];
            unit_r[j] = 1.0;
            rows_le.push((unit_r, (ub - lp.lb[j]).max(0.0)));
        }
    }

    for (row, &b) in lp.a_eq.iter().zip(lp.b_eq.iter()) {
        let mut adj_b = b;
        for (&rv, &lb) in row.iter().zip(&lp.lb) {
            adj_b -= rv * lb;
        }
        rows_eq.push((row.clone(), adj_b));
    }

    let (st, y, obj_y, mut duals, red, iters) =
        solve_standard_simplex_nonneg_max(&lp.c, &rows_le, &[], &rows_eq, max_iters);
    duals.truncate(orig_ub_cnt);
    let x: Vec<f64> = y
        .into_iter()
        .enumerate()
        .map(|(j, yj)| yj + lp.lb[j])
        .collect();
    LpResult {
        status: st,
        x,
        obj_max: obj_y + c_shift_const,
        dual_ub: duals,
        reduced_costs: red,
        iterations: iters,
    }
}

fn solve_mip_branch_and_bound(
    base_lp: &DenseLp,
    integer_mask: &[bool],
    max_iters: usize,
) -> LpResult {
    let root = solve_shifted_bounded_lp(base_lp, max_iters);
    if root.status != SolverStatus::Optimal || !integer_mask.iter().any(|&b| b) {
        return root;
    }

    let mut best_incumbent: Option<LpResult> = None;
    let mut stack: Vec<DenseLp> = vec![base_lp.clone()];
    let mut nodes_explored = 0usize;
    let mut total_iters = 0usize;

    while let Some(node_lp) = stack.pop() {
        if nodes_explored >= 256 {
            break;
        }
        nodes_explored += 1;
        let res = solve_shifted_bounded_lp(&node_lp, max_iters);
        total_iters += res.iterations;
        if res.status != SolverStatus::Optimal {
            continue;
        }
        if let Some(ref inc) = best_incumbent {
            if res.obj_max <= inc.obj_max + 1e-8 {
                continue;
            }
        }

        let mut frac_var = None;
        let mut best_frac_dist = 0.0;
        for (j, &is_int) in integer_mask.iter().enumerate() {
            if is_int {
                let v = res.x[j];
                let dist = (v - v.round()).abs();
                if dist > 1e-6 && dist > best_frac_dist {
                    best_frac_dist = dist;
                    frac_var = Some(j);
                }
            }
        }

        match frac_var {
            None => {
                let mut clean_res = res;
                for (j, &is_int) in integer_mask.iter().enumerate() {
                    if is_int {
                        clean_res.x[j] = clean_res.x[j].round();
                    }
                }
                clean_res.obj_max = clean_res
                    .x
                    .iter()
                    .zip(base_lp.c.iter())
                    .map(|(xi, ci)| xi * ci)
                    .sum();
                best_incumbent = Some(clean_res);
            }
            Some(j) => {
                let val = res.x[j];
                let floor_v = val.floor();
                let ceil_v = val.ceil();

                let cur_ub = node_lp.ub[j].unwrap_or(f64::INFINITY);
                if floor_v >= node_lp.lb[j] - 1e-9 {
                    let mut left = node_lp.clone();
                    left.ub[j] = Some(cur_ub.min(floor_v));
                    stack.push(left);
                }
                if ceil_v <= cur_ub + 1e-9 {
                    let mut right = node_lp;
                    right.lb[j] = right.lb[j].max(ceil_v);
                    stack.push(right);
                }
            }
        }
    }

    match best_incumbent {
        Some(mut inc) => {
            inc.iterations = total_iters;
            inc
        }
        None => LpResult {
            status: SolverStatus::Infeasible,
            x: vec![0.0; base_lp.c.len()],
            obj_max: f64::NAN,
            dual_ub: vec![0.0; base_lp.a_ub.len()],
            reduced_costs: vec![0.0; base_lp.c.len()],
            iterations: total_iters,
        },
    }
}

impl WorkbookEngine {
    /// Solves a linear spreadsheet optimization model via finite-difference Jacobian extraction and Simplex.
    pub fn solve_spreadsheet_linear_model(
        &mut self,
        model: &SpreadsheetSolverModel,
    ) -> Result<SolverSolutionReport, EngineError> {
        let n = model.variables.len();
        if n == 0 {
            return Err(EngineError::InvalidActionPayload(
                "solver model requires at least one decision variable".to_owned(),
            ));
        }
        if model.commit_solution {
            for v in &model.variables {
                self.verify_sheet_cell_write_allowed(v.sheet, v.addr)?;
            }
        }

        let cp = self.capture_checkpoint();

        for v in &model.variables {
            self.set_trial_number(v.sheet, v.addr, 0.0);
        }
        let obj_0 = self
            .read_numeric_cell(model.objective_sheet, model.objective_addr)
            .unwrap_or(0.0);

        let eval_con_lhs_minus_rhs = |eng: &Self, con: &SolverConstraintSpec| -> f64 {
            let lhs = eng
                .read_numeric_cell(con.lhs_sheet, con.lhs_addr)
                .unwrap_or(0.0);
            let rhs = if let Some((rs, ra)) = con.rhs_cell {
                eng.read_numeric_cell(rs, ra).unwrap_or(0.0)
            } else {
                con.rhs_constant.unwrap_or(0.0)
            };
            lhs - rhs
        };

        let con_0: Vec<f64> = model
            .constraints
            .iter()
            .map(|c| eval_con_lhs_minus_rhs(self, c))
            .collect();

        let mut obj_grad = vec![0.0; n];
        let mut con_jac = vec![vec![0.0; n]; model.constraints.len()];

        for (j, var) in model.variables.iter().enumerate() {
            self.set_trial_number(var.sheet, var.addr, 1.0);
            let obj_1 = self
                .read_numeric_cell(model.objective_sheet, model.objective_addr)
                .unwrap_or(obj_0);
            obj_grad[j] = obj_1 - obj_0;

            for (ci, con) in model.constraints.iter().enumerate() {
                let c_1 = eval_con_lhs_minus_rhs(self, con);
                con_jac[ci][j] = c_1 - con_0[ci];
            }
            self.set_trial_number(var.sheet, var.addr, 0.0);
        }

        self.restore_checkpoint(cp.clone());

        let mut lb = vec![0.0; n];
        let mut ub = vec![None; n];
        let mut int_mask = vec![false; n];

        for (j, var) in model.variables.iter().enumerate() {
            match var.domain {
                VariableDomain::Continuous => {
                    lb[j] = var.lower_bound.unwrap_or(-1.0e6);
                    ub[j] = var.upper_bound;
                }
                VariableDomain::NonNegative => {
                    lb[j] = var.lower_bound.unwrap_or(0.0).max(0.0);
                    ub[j] = var.upper_bound;
                }
                VariableDomain::Integer => {
                    lb[j] = var.lower_bound.unwrap_or(0.0).ceil();
                    ub[j] = var.upper_bound.map(|u| u.floor());
                    int_mask[j] = true;
                }
                VariableDomain::Binary => {
                    lb[j] = 0.0;
                    ub[j] = Some(1.0);
                    int_mask[j] = true;
                }
            }
        }

        let mut a_ub = Vec::new();
        let mut b_ub = Vec::new();
        let mut a_eq = Vec::new();
        let mut b_eq = Vec::new();

        for (ci, con) in model.constraints.iter().enumerate() {
            let row = con_jac[ci].clone();
            let rhs = -con_0[ci];
            match con.relation {
                ConstraintRelation::LessEqual => {
                    a_ub.push(row);
                    b_ub.push(rhs);
                }
                ConstraintRelation::GreaterEqual => {
                    a_ub.push(row.into_iter().map(|v| -v).collect());
                    b_ub.push(-rhs);
                }
                ConstraintRelation::Equal => {
                    a_eq.push(row);
                    b_eq.push(rhs);
                }
            }
        }

        let sign = match model.objective_kind {
            SolverObjectiveKind::Maximize => 1.0,
            SolverObjectiveKind::Minimize => -1.0,
            SolverObjectiveKind::ValueOf(target) => {
                a_eq.push(obj_grad.clone());
                b_eq.push(target - obj_0);
                0.0
            }
        };
        let c_lp: Vec<f64> = obj_grad.iter().map(|&g| g * sign).collect();

        let lp = DenseLp {
            c: c_lp,
            a_ub,
            b_ub,
            a_eq,
            b_eq,
            lb,
            ub,
        };

        let max_iters = model.max_iterations.max(100);
        let res = solve_mip_branch_and_bound(&lp, &int_mask, max_iters);

        let mut slacks = Vec::with_capacity(model.constraints.len());
        let mut actual_obj = obj_0;

        if res.status == SolverStatus::Optimal {
            for (j, var) in model.variables.iter().enumerate() {
                self.set_trial_number(var.sheet, var.addr, res.x[j]);
            }
            actual_obj = self
                .read_numeric_cell(model.objective_sheet, model.objective_addr)
                .unwrap_or(0.0);
            for con in &model.constraints {
                let diff = eval_con_lhs_minus_rhs(self, con);
                let sl = match con.relation {
                    ConstraintRelation::LessEqual => (-diff).max(0.0),
                    ConstraintRelation::GreaterEqual => diff.max(0.0),
                    ConstraintRelation::Equal => diff.abs(),
                };
                slacks.push(sl);
            }
        } else {
            slacks.resize(model.constraints.len(), f64::NAN);
        }

        self.restore_checkpoint(cp);

        if res.status == SolverStatus::Optimal && model.commit_solution {
            let xs = res.x.clone();
            let vars = model.variables.clone();
            self.run_checkpointed_edit(|eng| {
                for (var, val) in vars.into_iter().zip(xs) {
                    let s_idx = var.sheet.0 as usize;
                    let st = eng.sheets[s_idx]
                        .get(var.addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        var.addr,
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Number(val),
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
                eng.rebuild_all_formula_bindings_and_recalc();
                Ok(())
            })?;
        }

        Ok(SolverSolutionReport {
            status: res.status,
            objective_value: actual_obj,
            variable_values: res.x,
            constraint_slacks: slacks,
            shadow_prices: res.dual_ub,
            reduced_costs: res.reduced_costs,
            iterations: res.iterations,
        })
    }

    /// Solves a nonlinear spreadsheet optimization model using derivative-free Nelder-Mead simplex search.
    pub fn solve_spreadsheet_nelder_mead(
        &mut self,
        model: &SpreadsheetSolverModel,
    ) -> Result<SolverSolutionReport, EngineError> {
        let n = model.variables.len();
        if n == 0 {
            return Err(EngineError::InvalidActionPayload(
                "Nelder-Mead solver requires at least one variable".to_owned(),
            ));
        }
        if model.commit_solution {
            for v in &model.variables {
                self.verify_sheet_cell_write_allowed(v.sheet, v.addr)?;
            }
        }

        let cp = self.capture_checkpoint();
        let x_init: Vec<f64> = model
            .variables
            .iter()
            .map(|v| {
                let raw = self.read_numeric_cell(v.sheet, v.addr).unwrap_or(1.0);
                clamp_bounds(raw, v.lower_bound, v.upper_bound)
            })
            .collect();

        let eval_merit = |eng: &mut Self, x: &[f64]| -> (f64, f64, bool) {
            for (j, var) in model.variables.iter().enumerate() {
                let mut v = clamp_bounds(x[j], var.lower_bound, var.upper_bound);
                if var.domain == VariableDomain::NonNegative && v < 0.0 {
                    v = 0.0;
                }
                eng.set_trial_number(var.sheet, var.addr, v);
            }
            let obj = eng
                .read_numeric_cell(model.objective_sheet, model.objective_addr)
                .unwrap_or(f64::NAN);
            if !obj.is_finite() {
                return (1e30, f64::NAN, false);
            }

            let mut penalty = 0.0;
            let mut feasible = true;
            for (j, var) in model.variables.iter().enumerate() {
                if let Some(lo) = var.lower_bound {
                    if x[j] < lo {
                        penalty += 1e6 * (lo - x[j]).powi(2);
                        feasible = false;
                    }
                }
                if let Some(hi) = var.upper_bound {
                    if x[j] > hi {
                        penalty += 1e6 * (x[j] - hi).powi(2);
                        feasible = false;
                    }
                }
                if var.domain == VariableDomain::NonNegative && x[j] < 0.0 {
                    penalty += 1e6 * x[j].powi(2);
                    feasible = false;
                }
            }

            for con in &model.constraints {
                let lhs = eng
                    .read_numeric_cell(con.lhs_sheet, con.lhs_addr)
                    .unwrap_or(0.0);
                let rhs = if let Some((rs, ra)) = con.rhs_cell {
                    eng.read_numeric_cell(rs, ra).unwrap_or(0.0)
                } else {
                    con.rhs_constant.unwrap_or(0.0)
                };
                let viol = match con.relation {
                    ConstraintRelation::LessEqual => (lhs - rhs).max(0.0),
                    ConstraintRelation::GreaterEqual => (rhs - lhs).max(0.0),
                    ConstraintRelation::Equal => (lhs - rhs).abs(),
                };
                if viol > model.tolerance.max(1e-7) {
                    feasible = false;
                    penalty += 1e5 * viol * viol + 1e3 * viol;
                }
            }

            let base_loss = match model.objective_kind {
                SolverObjectiveKind::Minimize => obj,
                SolverObjectiveKind::Maximize => -obj,
                SolverObjectiveKind::ValueOf(tgt) => (obj - tgt).powi(2),
            };
            (base_loss + penalty, obj, feasible)
        };

        let mut simplex: Vec<(Vec<f64>, f64, f64, bool)> = Vec::with_capacity(n + 1);
        let (f0, obj0, feas0) = eval_merit(self, &x_init);
        simplex.push((x_init.clone(), f0, obj0, feas0));

        for j in 0..n {
            let mut xj = x_init.clone();
            let delta = if xj[j].abs() > 1e-4 {
                0.08 * xj[j].abs()
            } else {
                0.5
            };
            xj[j] = clamp_bounds(
                xj[j] + delta,
                model.variables[j].lower_bound,
                model.variables[j].upper_bound,
            );
            let (fj, objj, feasj) = eval_merit(self, &xj);
            simplex.push((xj, fj, objj, feasj));
        }

        let max_iters = model.max_iterations.max(250);
        let mut iter = 0usize;
        while iter < max_iters {
            simplex.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            let spread = (simplex[n].1 - simplex[0].1).abs();
            if spread <= model.tolerance.max(1e-10) {
                break;
            }
            iter += 1;

            let mut centroid = vec![0.0; n];
            for s in simplex.iter().take(n) {
                for (cj, &sj) in centroid.iter_mut().zip(&s.0) {
                    *cj += sj / (n as f64);
                }
            }

            let xr: Vec<f64> = (0..n)
                .map(|j| centroid[j] + 1.0 * (centroid[j] - simplex[n].0[j]))
                .collect();
            let (fr, objr, feasr) = eval_merit(self, &xr);

            if fr < simplex[0].1 {
                let xe: Vec<f64> = (0..n)
                    .map(|j| centroid[j] + 2.0 * (xr[j] - centroid[j]))
                    .collect();
                let (fe, obje, fease) = eval_merit(self, &xe);
                if fe < fr {
                    simplex[n] = (xe, fe, obje, fease);
                } else {
                    simplex[n] = (xr, fr, objr, feasr);
                }
                continue;
            }

            if fr < simplex[n - 1].1 {
                simplex[n] = (xr, fr, objr, feasr);
                continue;
            }

            let xc: Vec<f64> = if fr < simplex[n].1 {
                (0..n)
                    .map(|j| centroid[j] + 0.5 * (xr[j] - centroid[j]))
                    .collect()
            } else {
                (0..n)
                    .map(|j| centroid[j] + 0.5 * (simplex[n].0[j] - centroid[j]))
                    .collect()
            };
            let (fc, objc, feasc) = eval_merit(self, &xc);
            if fc < simplex[n].1.min(fr) {
                simplex[n] = (xc, fc, objc, feasc);
            } else {
                let best_pt = simplex[0].0.clone();
                for slot in &mut simplex[1..=n] {
                    let shrunk: Vec<f64> = best_pt
                        .iter()
                        .zip(&slot.0)
                        .map(|(&b, &v)| b + 0.5 * (v - b))
                        .collect();
                    let (fs, objs, feass) = eval_merit(self, &shrunk);
                    *slot = (shrunk, fs, objs, feass);
                }
            }
        }

        simplex.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let (best_raw_x, _, best_obj, best_feas) = match simplex.into_iter().next() {
            Some(item) => item,
            None => {
                self.restore_checkpoint(cp);
                return Err(EngineError::InvalidActionPayload(
                    "empty solver simplex".to_owned(),
                ));
            }
        };
        let best_x: Vec<f64> = best_raw_x
            .into_iter()
            .enumerate()
            .map(|(j, v)| {
                let mut cv = clamp_bounds(
                    v,
                    model.variables[j].lower_bound,
                    model.variables[j].upper_bound,
                );
                if model.variables[j].domain == VariableDomain::NonNegative && cv < 0.0 {
                    cv = 0.0;
                }
                cv
            })
            .collect();

        self.restore_checkpoint(cp);
        let status = if best_feas {
            SolverStatus::Optimal
        } else {
            SolverStatus::Infeasible
        };

        if status == SolverStatus::Optimal && model.commit_solution {
            let xs = best_x.clone();
            let vars = model.variables.clone();
            self.run_checkpointed_edit(|eng| {
                for (var, val) in vars.into_iter().zip(xs) {
                    let s_idx = var.sheet.0 as usize;
                    let st = eng.sheets[s_idx]
                        .get(var.addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        var.addr,
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Number(val),
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
                eng.rebuild_all_formula_bindings_and_recalc();
                Ok(())
            })?;
        }

        Ok(SolverSolutionReport {
            status,
            objective_value: best_obj,
            variable_values: best_x,
            constraint_slacks: Vec::new(),
            shadow_prices: Vec::new(),
            reduced_costs: Vec::new(),
            iterations: iter,
        })
    }
}
