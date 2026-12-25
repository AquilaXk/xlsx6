#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::manual_memcpy
)]
use std::collections::BTreeMap;

use xlsx6_grid::{col_to_letters, CellAddr, CellRect, CellValue, SheetId, StoredCell, Style};

use crate::{CellInput, EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GoalSeekOptions {
    pub max_iterations: u32,
    pub tolerance: f64,
    pub initial_step: f64,
    pub lower_bound: Option<f64>,
    pub upper_bound: Option<f64>,
    pub commit_solution: bool,
}

impl Default for GoalSeekOptions {
    fn default() -> Self {
        Self {
            max_iterations: 200,
            tolerance: 1e-9,
            initial_step: 1.0,
            lower_bound: None,
            upper_bound: None,
            commit_solution: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GoalSeekReport {
    pub converged: bool,
    pub solution_input: f64,
    pub achieved_target: f64,
    pub residual: f64,
    pub iterations: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataTable1DResult {
    pub input_values: Vec<f64>,
    pub formula_outputs: Vec<Vec<CellValue>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataTable2DResult {
    pub row_inputs: Vec<f64>,
    pub col_inputs: Vec<f64>,
    pub grid: Vec<Vec<CellValue>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioCellEntry {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub value: CellValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioSpec {
    pub name: String,
    pub author: String,
    pub comment: String,
    pub locked: bool,
    pub hidden: bool,
    pub changing_cells: Vec<ScenarioCellEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SolverObjectiveKind {
    Maximize,
    Minimize,
    ValueOf(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableDomain {
    Continuous,
    NonNegative,
    Integer,
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolverVariableSpec {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub domain: VariableDomain,
    pub lower_bound: Option<f64>,
    pub upper_bound: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintRelation {
    LessEqual,
    Equal,
    GreaterEqual,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SolverConstraintSpec {
    pub lhs_sheet: SheetId,
    pub lhs_addr: CellAddr,
    pub relation: ConstraintRelation,
    pub rhs_constant: Option<f64>,
    pub rhs_cell: Option<(SheetId, CellAddr)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpreadsheetSolverModel {
    pub objective_sheet: SheetId,
    pub objective_addr: CellAddr,
    pub objective_kind: SolverObjectiveKind,
    pub variables: Vec<SolverVariableSpec>,
    pub constraints: Vec<SolverConstraintSpec>,
    pub max_iterations: usize,
    pub tolerance: f64,
    pub commit_solution: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverStatus {
    Optimal,
    FeasibleSuboptimal,
    Infeasible,
    Unbounded,
    IterationLimitReached,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SolverSolutionReport {
    pub status: SolverStatus,
    pub objective_value: f64,
    pub variable_values: Vec<f64>,
    pub constraint_slacks: Vec<f64>,
    pub shadow_prices: Vec<f64>,
    pub reduced_costs: Vec<f64>,
    pub iterations: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelectionQuickStats {
    pub non_blank_count: usize,
    pub numeric_count: usize,
    pub text_count: usize,
    pub error_count: usize,
    pub sum: f64,
    pub average: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub median: Option<f64>,
    pub p25: Option<f64>,
    pub p75: Option<f64>,
    pub iqr: Option<f64>,
    pub variance_pop: Option<f64>,
    pub stddev_pop: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DescriptiveStatsReport {
    pub count: usize,
    pub mean: f64,
    pub standard_error: f64,
    pub median: f64,
    pub mode: Option<f64>,
    pub std_dev_sample: f64,
    pub variance_sample: f64,
    pub kurtosis: Option<f64>,
    pub skewness: Option<f64>,
    pub range: f64,
    pub minimum: f64,
    pub maximum: f64,
    pub sum: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OlsRegressionReport {
    pub observations: usize,
    pub predictors: usize,
    pub r_squared: f64,
    pub adjusted_r_squared: f64,
    pub standard_error: f64,
    pub f_statistic: f64,
    pub coefficients: Vec<f64>,
    pub std_errors: Vec<f64>,
    pub t_statistics: Vec<f64>,
    pub predicted_y: Vec<f64>,
    pub residuals: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnovaSingleFactorReport {
    pub groups_count: usize,
    pub total_observations: usize,
    pub group_means: Vec<f64>,
    pub group_variances: Vec<f64>,
    pub ss_between: f64,
    pub df_between: usize,
    pub ms_between: f64,
    pub ss_within: f64,
    pub df_within: usize,
    pub ms_within: f64,
    pub f_statistic: f64,
}

fn clamp_bounds(x: f64, lo: Option<f64>, hi: Option<f64>) -> f64 {
    let mut v = x;
    if let Some(l) = lo {
        if v < l {
            v = l;
        }
    }
    if let Some(h) = hi {
        if v > h {
            v = h;
        }
    }
    v
}

fn gauss_jordan_invert(matrix: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = matrix.len();
    if n == 0 || matrix.iter().any(|r| r.len() != n) {
        return None;
    }
    let mut aug = vec![vec![0.0; 2 * n]; n];
    for i in 0..n {
        for j in 0..n {
            aug[i][j] = matrix[i][j];
        }
        aug[i][n + i] = 1.0;
    }

    for col in 0..n {
        let mut pivot_row = col;
        let mut max_abs = aug[col][col].abs();
        for r in (col + 1)..n {
            let v = aug[r][col].abs();
            if v > max_abs {
                max_abs = v;
                pivot_row = r;
            }
        }
        if max_abs < 1e-13 {
            return None;
        }
        if pivot_row != col {
            aug.swap(col, pivot_row);
        }
        let piv = aug[col][col];
        for j in 0..(2 * n) {
            aug[col][j] /= piv;
        }
        for r in 0..n {
            if r == col {
                continue;
            }
            let factor = aug[r][col];
            if factor.abs() > 0.0 {
                for j in 0..(2 * n) {
                    aug[r][j] -= factor * aug[col][j];
                }
            }
        }
    }

    let mut inv = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            inv[i][j] = aug[i][n + j];
        }
    }
    Some(inv)
}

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
        for j in 0..n {
            tab[r_idx][j] = coeffs[j];
        }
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

    for a_col in art_start..total_vars {
        tab[m + 1][a_col] = 1.0;
    }
    for r_idx in 0..m {
        if basis[r_idx] >= art_start {
            for col in 0..=rhs_col {
                tab[m + 1][col] -= tab[r_idx][col];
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
            let mut enter_col = None;
            for col in 0..col_limit {
                if tab[obj_row][col] < -1e-9 {
                    enter_col = Some(col);
                    break;
                }
            }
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
            for col in 0..=rhs_col {
                tab[p_row][col] /= piv;
            }
            for r in 0..tab.len() {
                if r == p_row {
                    continue;
                }
                let factor = tab[r][p_col];
                if factor.abs() > 1e-14 {
                    for col in 0..=rhs_col {
                        tab[r][col] -= factor * tab[p_row][col];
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
                    for col in 0..=rhs_col {
                        tab[r][col] /= piv;
                    }
                    for rr in 0..=m {
                        if rr != r {
                            let f = tab[rr][rep_col];
                            for col in 0..=rhs_col {
                                tab[rr][col] -= f * tab[r][col];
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
        for j in 0..n {
            adj_b -= row[j] * lp.lb[j];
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
        for j in 0..n {
            adj_b -= row[j] * lp.lb[j];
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

fn quantile_sorted(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    if sorted.len() == 1 {
        return Some(sorted[0]);
    }
    let pos = q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - (lo as f64);
    Some(sorted[lo] * (1.0 - frac) + sorted[hi] * frac)
}

impl WorkbookEngine {
    fn read_numeric_cell(&self, sid: SheetId, addr: CellAddr) -> Option<f64> {
        match self.sheets.get(sid.0 as usize)?.get_value(addr) {
            CellValue::Number(n) if n.is_finite() => Some(n),
            CellValue::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
            CellValue::Blank => Some(0.0),
            _ => None,
        }
    }

    fn set_trial_number(&mut self, sid: SheetId, addr: CellAddr, val: f64) {
        let s_idx = sid.0 as usize;
        let existing_style = self.sheets[s_idx]
            .get(addr)
            .map(|sc| sc.style)
            .unwrap_or_default();
        self.sheets[s_idx].set_cell(
            addr,
            StoredCell {
                raw_formula: None,
                value: CellValue::Number(val),
                style: existing_style,
                is_spill_ghost: false,
            },
        );
        let pk = addr.pack(sid);
        self.dag.clear_target(pk);
        self.asts.remove(&pk);
        self.recalc_from(&[pk]);
    }

    pub fn goal_seek(
        &mut self,
        target_sheet: impl IntoSheetSelector,
        target_coord: impl IntoCellCoord,
        desired_value: f64,
        changing_sheet: impl IntoSheetSelector,
        changing_coord: impl IntoCellCoord,
        options: GoalSeekOptions,
    ) -> Result<GoalSeekReport, EngineError> {
        let t_sid = target_sheet.resolve_sheet(self)?;
        let t_addr = target_coord.resolve_addr()?;
        let c_sid = changing_sheet.resolve_sheet(self)?;
        let c_addr = changing_coord.resolve_addr()?;

        if options.commit_solution {
            self.verify_sheet_cell_write_allowed(c_sid, c_addr)?;
        }

        let before_cp = self.capture_checkpoint();
        let x0_raw = self.read_numeric_cell(c_sid, c_addr).unwrap_or(0.0);
        let mut x_prev = clamp_bounds(x0_raw, options.lower_bound, options.upper_bound);

        let eval_f = |eng: &mut Self, x: f64| -> Option<(f64, f64)> {
            eng.set_trial_number(c_sid, c_addr, x);
            let y = eng.read_numeric_cell(t_sid, t_addr)?;
            Some((y, y - desired_value))
        };

        let (mut best_y, mut f_prev) = match eval_f(self, x_prev) {
            Some(pair) => pair,
            None => {
                self.restore_checkpoint(before_cp);
                return Err(EngineError::GoalSeekDidNotConverge {
                    iterations: 0,
                    residual: f64::NAN,
                });
            }
        };
        let mut best_x = x_prev;
        let mut best_abs_err = f_prev.abs();

        if best_abs_err <= options.tolerance {
            self.restore_checkpoint(before_cp);
            if options.commit_solution {
                self.put_cell(
                    c_sid,
                    c_addr,
                    CellInput::Value(CellValue::Number(best_x)),
                    None,
                );
            }
            return Ok(GoalSeekReport {
                converged: true,
                solution_input: best_x,
                achieved_target: best_y,
                residual: f_prev,
                iterations: 0,
            });
        }

        let step = if options.initial_step.abs() > 1e-12 {
            options.initial_step
        } else {
            (x_prev.abs() * 0.1).max(1.0)
        };
        let mut x_curr = clamp_bounds(x_prev + step, options.lower_bound, options.upper_bound);
        if (x_curr - x_prev).abs() < 1e-14 {
            x_curr = clamp_bounds(x_prev - step, options.lower_bound, options.upper_bound);
        }

        let (mut y_curr, mut f_curr) = eval_f(self, x_curr).unwrap_or((best_y, f_prev));
        if f_curr.abs() < best_abs_err {
            best_abs_err = f_curr.abs();
            best_x = x_curr;
            best_y = y_curr;
        }

        let mut bracket: Option<(f64, f64, f64, f64)> =
            if (f_prev > 0.0 && f_curr < 0.0) || (f_prev < 0.0 && f_curr > 0.0) {
                Some((x_prev, f_prev, x_curr, f_curr))
            } else {
                None
            };

        let mut iter = 1u32;
        while iter < options.max_iterations && best_abs_err > options.tolerance {
            iter += 1;

            let next_x = if let Some((a, fa, b, fb)) = bracket {
                let sec = if (fb - fa).abs() > 1e-15 {
                    b - fb * (b - a) / (fb - fa)
                } else {
                    0.5 * (a + b)
                };
                let lo = a.min(b);
                let hi = a.max(b);
                let margin = 0.05 * (hi - lo);
                if sec > lo + margin && sec < hi - margin {
                    sec
                } else {
                    0.5 * (a + b)
                }
            } else {
                let df = f_curr - f_prev;
                if df.abs() > 1e-14 {
                    let raw_step = -f_curr * (x_curr - x_prev) / df;
                    let max_jump = ((x_curr - x_prev).abs() * 16.0).max(100.0);
                    x_curr + raw_step.clamp(-max_jump, max_jump)
                } else {
                    let probe = (iter as f64) * step * (if iter % 2 == 0 { 1.5 } else { -1.5 });
                    x_curr + probe
                }
            };

            let cand_x = clamp_bounds(next_x, options.lower_bound, options.upper_bound);
            if let Some((yc, fc)) = eval_f(self, cand_x) {
                if fc.abs() < best_abs_err {
                    best_abs_err = fc.abs();
                    best_x = cand_x;
                    best_y = yc;
                }

                if let Some((a, fa, b, fb)) = bracket {
                    if (fa > 0.0 && fc < 0.0) || (fa < 0.0 && fc > 0.0) {
                        bracket = Some((a, fa, cand_x, fc));
                    } else {
                        bracket = Some((cand_x, fc, b, fb));
                    }
                } else if (f_curr > 0.0 && fc < 0.0) || (f_curr < 0.0 && fc > 0.0) {
                    bracket = Some((x_curr, f_curr, cand_x, fc));
                }

                x_prev = x_curr;
                f_prev = f_curr;
                x_curr = cand_x;
                y_curr = yc;
                f_curr = fc;
                let _ = y_curr;
            } else {
                x_curr = 0.5 * (x_curr + best_x);
            }
        }

        let residual = best_y - desired_value;
        let converged = residual.abs() <= options.tolerance;
        self.restore_checkpoint(before_cp);

        if converged && options.commit_solution {
            self.put_cell(
                c_sid,
                c_addr,
                CellInput::Value(CellValue::Number(best_x)),
                None,
            );
        }

        if !converged {
            return Err(EngineError::GoalSeekDidNotConverge {
                iterations: iter,
                residual,
            });
        }

        Ok(GoalSeekReport {
            converged,
            solution_input: best_x,
            achieved_target: best_y,
            residual,
            iterations: iter,
        })
    }

    pub fn evaluate_data_table_1d(
        &mut self,
        input_sheet: impl IntoSheetSelector,
        input_coord: impl IntoCellCoord,
        input_values: &[f64],
        formula_coords: &[(SheetId, CellAddr)],
    ) -> Result<DataTable1DResult, EngineError> {
        let in_sid = input_sheet.resolve_sheet(self)?;
        let in_addr = input_coord.resolve_addr()?;
        let cp = self.capture_checkpoint();

        let mut rows = Vec::with_capacity(input_values.len());
        for &val in input_values {
            self.set_trial_number(in_sid, in_addr, val);
            let mut row_out = Vec::with_capacity(formula_coords.len());
            for &(fsid, faddr) in formula_coords {
                let v = self
                    .sheets
                    .get(fsid.0 as usize)
                    .map(|sh| sh.get_value(faddr))
                    .unwrap_or(CellValue::Blank);
                row_out.push(v);
            }
            rows.push(row_out);
        }

        self.restore_checkpoint(cp);
        Ok(DataTable1DResult {
            input_values: input_values.to_vec(),
            formula_outputs: rows,
        })
    }

    pub fn evaluate_data_table_2d(
        &mut self,
        row_input_sheet: impl IntoSheetSelector,
        row_input_coord: impl IntoCellCoord,
        row_values: &[f64],
        col_input_sheet: impl IntoSheetSelector,
        col_input_coord: impl IntoCellCoord,
        col_values: &[f64],
        formula_sheet: impl IntoSheetSelector,
        formula_coord: impl IntoCellCoord,
    ) -> Result<DataTable2DResult, EngineError> {
        let r_sid = row_input_sheet.resolve_sheet(self)?;
        let r_addr = row_input_coord.resolve_addr()?;
        let c_sid = col_input_sheet.resolve_sheet(self)?;
        let c_addr = col_input_coord.resolve_addr()?;
        let f_sid = formula_sheet.resolve_sheet(self)?;
        let f_addr = formula_coord.resolve_addr()?;

        let cp = self.capture_checkpoint();
        let mut grid = Vec::with_capacity(row_values.len());

        for &rv in row_values {
            self.set_trial_number(r_sid, r_addr, rv);
            let mut row_cells = Vec::with_capacity(col_values.len());
            for &cv in col_values {
                self.set_trial_number(c_sid, c_addr, cv);
                row_cells.push(self.sheets[f_sid.0 as usize].get_value(f_addr));
            }
            grid.push(row_cells);
        }

        self.restore_checkpoint(cp);
        Ok(DataTable2DResult {
            row_inputs: row_values.to_vec(),
            col_inputs: col_values.to_vec(),
            grid,
        })
    }

    pub fn materialize_data_table_2d(
        &mut self,
        table_sheet: impl IntoSheetSelector,
        table_rect: CellRect,
        row_header_input_coord: impl IntoCellCoord,
        col_side_input_coord: impl IntoCellCoord,
    ) -> Result<DataTable2DResult, EngineError> {
        let sid = table_sheet.resolve_sheet(self)?;
        let col_hdr_input = row_header_input_coord.resolve_addr()?;
        let row_side_input = col_side_input_coord.resolve_addr()?;
        if table_rect.max_row <= table_rect.min_row || table_rect.max_col <= table_rect.min_col {
            return Err(EngineError::InvalidActionPayload(
                "2D data table requires at least 2 rows and 2 columns".to_owned(),
            ));
        }

        for r in (table_rect.min_row + 1)..=table_rect.max_row {
            for c in (table_rect.min_col + 1)..=table_rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }

        let top_left_formula = CellAddr {
            row: table_rect.min_row,
            col: table_rect.min_col,
        };
        let mut side_vals = Vec::new();
        for r in (table_rect.min_row + 1)..=table_rect.max_row {
            let v = self
                .read_numeric_cell(
                    sid,
                    CellAddr {
                        row: r,
                        col: table_rect.min_col,
                    },
                )
                .unwrap_or(0.0);
            side_vals.push(v);
        }
        let mut hdr_vals = Vec::new();
        for c in (table_rect.min_col + 1)..=table_rect.max_col {
            let v = self
                .read_numeric_cell(
                    sid,
                    CellAddr {
                        row: table_rect.min_row,
                        col: c,
                    },
                )
                .unwrap_or(0.0);
            hdr_vals.push(v);
        }

        let computed = self.evaluate_data_table_2d(
            sid,
            row_side_input,
            &side_vals,
            sid,
            col_hdr_input,
            &hdr_vals,
            sid,
            top_left_formula,
        )?;

        let grid_clone = computed.grid.clone();
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for (ri, row_out) in grid_clone.into_iter().enumerate() {
                for (ci, val) in row_out.into_iter().enumerate() {
                    let addr = CellAddr {
                        row: table_rect.min_row + 1 + (ri as u32),
                        col: table_rect.min_col + 1 + (ci as u16),
                    };
                    let st = eng.sheets[s_idx]
                        .get(addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            raw_formula: None,
                            value: val,
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok(computed)
    }

    pub fn upsert_scenario(&mut self, spec: ScenarioSpec) -> Result<(), EngineError> {
        if spec.name.trim().is_empty() {
            return Err(EngineError::InvalidActionPayload(
                "scenario name cannot be empty".to_owned(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            let key = spec.name.to_uppercase();
            eng.editor_meta.scenarios.insert(key, spec);
            Ok(())
        })
    }

    pub fn delete_scenario(&mut self, name: &str) -> Result<bool, EngineError> {
        let key = name.trim().to_uppercase();
        self.run_checkpointed_edit(|eng| Ok(eng.editor_meta.scenarios.remove(&key).is_some()))
    }

    pub fn scenarios(&self) -> Vec<&ScenarioSpec> {
        self.editor_meta.scenarios.values().collect()
    }

    pub fn apply_scenario(&mut self, name: &str) -> Result<(), EngineError> {
        let key = name.trim().to_uppercase();
        let spec = self
            .editor_meta
            .scenarios
            .get(&key)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidActionPayload(format!("scenario '{}' not found", name))
            })?;

        for entry in &spec.changing_cells {
            self.verify_sheet_cell_write_allowed(entry.sheet, entry.addr)?;
        }

        self.run_checkpointed_edit(|eng| {
            for entry in spec.changing_cells {
                let s_idx = entry.sheet.0 as usize;
                if s_idx < eng.sheets.len() {
                    let st = eng.sheets[s_idx]
                        .get(entry.addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        entry.addr,
                        StoredCell {
                            raw_formula: None,
                            value: entry.value,
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    pub fn generate_scenario_summary_sheet(
        &mut self,
        summary_sheet_name: &str,
        result_cells: &[(SheetId, CellAddr)],
    ) -> Result<SheetId, EngineError> {
        let scenarios: Vec<ScenarioSpec> = self.editor_meta.scenarios.values().cloned().collect();
        if scenarios.is_empty() {
            return Err(EngineError::InvalidActionPayload(
                "no scenarios registered for scenario summary".to_owned(),
            ));
        }

        let mut all_changing: Vec<(SheetId, CellAddr)> = Vec::new();
        for sc in &scenarios {
            for entry in &sc.changing_cells {
                if !all_changing.contains(&(entry.sheet, entry.addr)) {
                    all_changing.push((entry.sheet, entry.addr));
                }
            }
        }

        let base_cp = self.capture_checkpoint();
        let current_changing: Vec<CellValue> = all_changing
            .iter()
            .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
            .collect();
        let current_results: Vec<CellValue> = result_cells
            .iter()
            .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
            .collect();

        let mut sc_changing_cols: Vec<Vec<CellValue>> = Vec::with_capacity(scenarios.len());
        let mut sc_result_cols: Vec<Vec<CellValue>> = Vec::with_capacity(scenarios.len());

        for sc in &scenarios {
            self.restore_checkpoint(base_cp.clone());
            for entry in &sc.changing_cells {
                let s_idx = entry.sheet.0 as usize;
                if s_idx < self.sheets.len() {
                    let st = self.sheets[s_idx]
                        .get(entry.addr)
                        .map(|c| c.style)
                        .unwrap_or_default();
                    self.sheets[s_idx].set_cell(
                        entry.addr,
                        StoredCell {
                            raw_formula: None,
                            value: entry.value.clone(),
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            self.rebuild_all_formula_bindings_and_recalc();
            sc_changing_cols.push(
                all_changing
                    .iter()
                    .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
                    .collect(),
            );
            sc_result_cols.push(
                result_cells
                    .iter()
                    .map(|&(s, a)| self.sheets[s.0 as usize].get_value(a))
                    .collect(),
            );
        }
        self.restore_checkpoint(base_cp);

        let sum_sid = self.insert_sheet_at(self.sheets.len(), summary_sheet_name)?;
        let hdr_style = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .color("#FFFFFF")
            .fill("#2F5597");
        let sub_style = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .fill("#D9E1F2");

        let hdr_sid = self.styles.intern_style(&hdr_style);
        let sub_sid = self.styles.intern_style(&sub_style);

        let s_idx = sum_sid.0 as usize;
        self.sheets[s_idx].set_cell(
            CellAddr { row: 1, col: 1 },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Scenario Summary".to_owned()),
                style: hdr_sid,
                is_spill_ghost: false,
            },
        );
        self.sheets[s_idx].set_cell(
            CellAddr { row: 2, col: 2 },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Current Values".to_owned()),
                style: hdr_sid,
                is_spill_ghost: false,
            },
        );
        for (idx, sc) in scenarios.iter().enumerate() {
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: 2,
                    col: 3 + (idx as u16),
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(sc.name.clone()),
                    style: hdr_sid,
                    is_spill_ghost: false,
                },
            );
        }

        let mut cur_row = 3u32;
        self.sheets[s_idx].set_cell(
            CellAddr {
                row: cur_row,
                col: 1,
            },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Changing Cells:".to_owned()),
                style: sub_sid,
                is_spill_ghost: false,
            },
        );
        cur_row += 1;

        for (c_idx, &(csid, caddr)) in all_changing.iter().enumerate() {
            let label = format!(
                "{}!${}${}",
                self.sheets[csid.0 as usize].name,
                col_to_letters(caddr.col),
                caddr.row
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 1,
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(label),
                    style: sub_sid,
                    is_spill_ghost: false,
                },
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 2,
                },
                StoredCell {
                    raw_formula: None,
                    value: current_changing[c_idx].clone(),
                    style: Default::default(),
                    is_spill_ghost: false,
                },
            );
            for (sc_idx, col_vals) in sc_changing_cols.iter().enumerate() {
                self.sheets[s_idx].set_cell(
                    CellAddr {
                        row: cur_row,
                        col: 3 + (sc_idx as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: col_vals[c_idx].clone(),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
            cur_row += 1;
        }

        self.sheets[s_idx].set_cell(
            CellAddr {
                row: cur_row,
                col: 1,
            },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("Result Cells:".to_owned()),
                style: sub_sid,
                is_spill_ghost: false,
            },
        );
        cur_row += 1;

        for (r_idx, &(rsid, raddr)) in result_cells.iter().enumerate() {
            let label = format!(
                "{}!${}${}",
                self.sheets[rsid.0 as usize].name,
                col_to_letters(raddr.col),
                raddr.row
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 1,
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(label),
                    style: sub_sid,
                    is_spill_ghost: false,
                },
            );
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: cur_row,
                    col: 2,
                },
                StoredCell {
                    raw_formula: None,
                    value: current_results[r_idx].clone(),
                    style: Default::default(),
                    is_spill_ghost: false,
                },
            );
            for (sc_idx, col_vals) in sc_result_cols.iter().enumerate() {
                self.sheets[s_idx].set_cell(
                    CellAddr {
                        row: cur_row,
                        col: 3 + (sc_idx as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: col_vals[r_idx].clone(),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
            cur_row += 1;
        }

        Ok(sum_sid)
    }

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
                for j in 0..n {
                    centroid[j] += s.0[j] / (n as f64);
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
                for i in 1..=n {
                    let shrunk: Vec<f64> = (0..n)
                        .map(|j| best_pt[j] + 0.5 * (simplex[i].0[j] - best_pt[j]))
                        .collect();
                    let (fs, objs, feass) = eval_merit(self, &shrunk);
                    simplex[i] = (shrunk, fs, objs, feass);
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

    pub fn compute_selection_quick_stats(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        visible_only: bool,
    ) -> Result<SelectionQuickStats, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];

        let mut stats = SelectionQuickStats::default();
        let mut nums: Vec<f64> = Vec::new();

        for r in rect.min_row..=rect.max_row {
            if visible_only && sh.is_row_hidden(r) {
                continue;
            }
            for c in rect.min_col..=rect.max_col {
                if visible_only
                    && sh.col_widths.iter().any(|cw| {
                        c >= cw.min_col && c <= cw.max_col && (cw.hidden || cw.width <= 0.0)
                    })
                {
                    continue;
                }
                match sh.get_value(CellAddr { row: r, col: c }) {
                    CellValue::Blank => {}
                    CellValue::Number(n) if n.is_finite() => {
                        stats.non_blank_count += 1;
                        stats.numeric_count += 1;
                        stats.sum += n;
                        nums.push(n);
                    }
                    CellValue::Number(_) => {
                        stats.non_blank_count += 1;
                        stats.error_count += 1;
                    }
                    CellValue::Text(_) => {
                        stats.non_blank_count += 1;
                        stats.text_count += 1;
                    }
                    CellValue::Bool(_) => {
                        stats.non_blank_count += 1;
                    }
                    CellValue::Error(_) => {
                        stats.non_blank_count += 1;
                        stats.error_count += 1;
                    }
                }
            }
        }

        if !nums.is_empty() {
            nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mean = stats.sum / (nums.len() as f64);
            let var_p: f64 =
                nums.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / (nums.len() as f64);
            let p25 = quantile_sorted(&nums, 0.25);
            let p75 = quantile_sorted(&nums, 0.75);

            stats.average = Some(mean);
            stats.min = nums.first().copied();
            stats.max = nums.last().copied();
            stats.median = quantile_sorted(&nums, 0.50);
            stats.p25 = p25;
            stats.p75 = p75;
            stats.iqr = match (p25, p75) {
                (Some(q1), Some(q3)) => Some(q3 - q1),
                _ => None,
            };
            stats.variance_pop = Some(var_p);
            stats.stddev_pop = Some(var_p.sqrt());
        }

        Ok(stats)
    }

    pub fn compute_descriptive_statistics(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<DescriptiveStatsReport, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let mut nums = Vec::new();
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                if let CellValue::Number(n) = sh.get_value(CellAddr { row: r, col: c }) {
                    if n.is_finite() {
                        nums.push(n);
                    }
                }
            }
        }
        let n = nums.len();
        if n < 2 {
            return Err(EngineError::InvalidActionPayload(
                "descriptive statistics requires at least 2 numeric values".to_owned(),
            ));
        }
        nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let sum: f64 = nums.iter().sum();
        let nf = n as f64;
        let mean = sum / nf;
        let m2: f64 = nums.iter().map(|&x| (x - mean).powi(2)).sum();
        let var_s = m2 / (nf - 1.0);
        let std_s = var_s.sqrt();
        let se = std_s / nf.sqrt();
        let median = quantile_sorted(&nums, 0.5).unwrap_or(mean);

        let mut freq: BTreeMap<u64, (usize, f64)> = BTreeMap::new();
        for &v in &nums {
            let entry = freq.entry((v + 0.0).to_bits()).or_insert((0, v));
            entry.0 += 1;
        }
        let mode = freq
            .values()
            .filter(|&&(cnt, _)| cnt >= 2)
            .max_by_key(|&&(cnt, _)| cnt)
            .map(|&(_, val)| val);

        let skewness = if n >= 3 && std_s > 1e-15 {
            let m3_norm: f64 = nums.iter().map(|&x| ((x - mean) / std_s).powi(3)).sum();
            Some((nf / ((nf - 1.0) * (nf - 2.0))) * m3_norm)
        } else {
            None
        };

        let kurtosis = if n >= 4 && std_s > 1e-15 {
            let m4_norm: f64 = nums.iter().map(|&x| ((x - mean) / std_s).powi(4)).sum();
            let term1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * m4_norm;
            let term2 = (3.0 * (nf - 1.0).powi(2)) / ((nf - 2.0) * (nf - 3.0));
            Some(term1 - term2)
        } else {
            None
        };

        let min_v = nums[0];
        let max_v = nums[n - 1];
        Ok(DescriptiveStatsReport {
            count: n,
            mean,
            standard_error: se,
            median,
            mode,
            std_dev_sample: std_s,
            variance_sample: var_s,
            kurtosis,
            skewness,
            range: max_v - min_v,
            minimum: min_v,
            maximum: max_v,
            sum,
        })
    }

    pub fn compute_correlation_matrix(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
    ) -> Result<(Vec<String>, Vec<Vec<f64>>), EngineError> {
        let (labels, cov, stds) =
            self.compute_cov_and_stds_internal(sheet, rect, has_headers, false)?;
        let k = labels.len();
        let mut corr = vec![vec![0.0; k]; k];
        for i in 0..k {
            corr[i][i] = 1.0;
            for j in (i + 1)..k {
                let denom = stds[i] * stds[j];
                let r = if denom > 1e-15 {
                    (cov[i][j] / denom).clamp(-1.0, 1.0)
                } else {
                    f64::NAN
                };
                corr[i][j] = r;
                corr[j][i] = r;
            }
        }
        Ok((labels, corr))
    }

    pub fn compute_covariance_matrix(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
        sample_covariance: bool,
    ) -> Result<(Vec<String>, Vec<Vec<f64>>), EngineError> {
        let (labels, cov, _) =
            self.compute_cov_and_stds_internal(sheet, rect, has_headers, sample_covariance)?;
        Ok((labels, cov))
    }

    fn compute_cov_and_stds_internal(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
        sample: bool,
    ) -> Result<(Vec<String>, Vec<Vec<f64>>, Vec<f64>), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let cols = (rect.max_col - rect.min_col + 1) as usize;
        let start_row = if has_headers {
            rect.min_row + 1
        } else {
            rect.min_row
        };
        if start_row > rect.max_row {
            return Err(EngineError::InvalidActionPayload(
                "matrix range contains no data rows".to_owned(),
            ));
        }

        let mut labels = Vec::with_capacity(cols);
        for off in 0..cols {
            let c = rect.min_col + (off as u16);
            if has_headers {
                if let CellValue::Text(s) = sh.get_value(CellAddr {
                    row: rect.min_row,
                    col: c,
                }) {
                    labels.push(s);
                    continue;
                }
            }
            labels.push(format!("Column {}", col_to_letters(c)));
        }

        let mut col_series: Vec<Vec<f64>> = vec![Vec::new(); cols];
        for r in start_row..=rect.max_row {
            let mut row_nums = Vec::with_capacity(cols);
            let mut all_valid = true;
            for off in 0..cols {
                match sh.get_value(CellAddr {
                    row: r,
                    col: rect.min_col + (off as u16),
                }) {
                    CellValue::Number(v) if v.is_finite() => row_nums.push(v),
                    _ => {
                        all_valid = false;
                        break;
                    }
                }
            }
            if all_valid {
                for (off, v) in row_nums.into_iter().enumerate() {
                    col_series[off].push(v);
                }
            }
        }

        let n = col_series.first().map(|s| s.len()).unwrap_or(0);
        if n < 2 {
            return Err(EngineError::InvalidActionPayload(
                "correlation/covariance requires at least 2 complete numeric rows".to_owned(),
            ));
        }
        let denom = if sample { (n - 1) as f64 } else { n as f64 };
        let means: Vec<f64> = col_series
            .iter()
            .map(|s| s.iter().sum::<f64>() / (n as f64))
            .collect();

        let mut cov = vec![vec![0.0; cols]; cols];
        let mut stds = vec![0.0; cols];
        for i in 0..cols {
            for j in i..cols {
                let c_ij: f64 = (0..n)
                    .map(|t| (col_series[i][t] - means[i]) * (col_series[j][t] - means[j]))
                    .sum::<f64>()
                    / denom;
                cov[i][j] = c_ij;
                cov[j][i] = c_ij;
            }
            stds[i] = cov[i][i].max(0.0).sqrt();
        }
        Ok((labels, cov, stds))
    }

    pub fn compute_ols_multiple_regression(
        &self,
        sheet: impl IntoSheetSelector,
        y_col_rect: CellRect,
        x_rect: CellRect,
        include_intercept: bool,
    ) -> Result<OlsRegressionReport, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let n_rows = (y_col_rect.max_row - y_col_rect.min_row + 1) as usize;
        let x_rows = (x_rect.max_row - x_rect.min_row + 1) as usize;
        if n_rows != x_rows || y_col_rect.min_col != y_col_rect.max_col {
            return Err(EngineError::InvalidActionPayload(
                "OLS regression requires a 1-column Y range with identical row count to X range"
                    .to_owned(),
            ));
        }

        let p_raw = (x_rect.max_col - x_rect.min_col + 1) as usize;
        let k = p_raw + usize::from(include_intercept);
        if n_rows <= k {
            return Err(EngineError::InvalidActionPayload(
                "OLS regression requires more observations than parameters".to_owned(),
            ));
        }

        let mut y_vec = Vec::with_capacity(n_rows);
        let mut x_mat = Vec::with_capacity(n_rows);

        for offset in 0..n_rows {
            let yv = match sh.get_value(CellAddr {
                row: y_col_rect.min_row + (offset as u32),
                col: y_col_rect.min_col,
            }) {
                CellValue::Number(n) if n.is_finite() => n,
                _ => {
                    return Err(EngineError::InvalidActionPayload(
                        "non-numeric observation in Y range".to_owned(),
                    ))
                }
            };
            let mut row_x = Vec::with_capacity(k);
            if include_intercept {
                row_x.push(1.0);
            }
            for c_off in 0..p_raw {
                let xv = match sh.get_value(CellAddr {
                    row: x_rect.min_row + (offset as u32),
                    col: x_rect.min_col + (c_off as u16),
                }) {
                    CellValue::Number(n) if n.is_finite() => n,
                    _ => {
                        return Err(EngineError::InvalidActionPayload(
                            "non-numeric observation in X range".to_owned(),
                        ))
                    }
                };
                row_x.push(xv);
            }
            y_vec.push(yv);
            x_mat.push(row_x);
        }

        let mut xtx = vec![vec![0.0; k]; k];
        let mut xty = vec![0.0; k];
        for t in 0..n_rows {
            for i in 0..k {
                xty[i] += x_mat[t][i] * y_vec[t];
                for j in 0..k {
                    xtx[i][j] += x_mat[t][i] * x_mat[t][j];
                }
            }
        }

        let xtx_inv = gauss_jordan_invert(&xtx).ok_or_else(|| {
            EngineError::InvalidActionPayload(
                "singular design matrix X'X in multiple linear regression".to_owned(),
            )
        })?;

        let mut beta = vec![0.0; k];
        for i in 0..k {
            beta[i] = (0..k).map(|j| xtx_inv[i][j] * xty[j]).sum();
        }

        let y_mean = y_vec.iter().sum::<f64>() / (n_rows as f64);
        let mut ss_res = 0.0;
        let mut ss_tot = 0.0;
        let mut predicted_y = Vec::with_capacity(n_rows);
        let mut residuals = Vec::with_capacity(n_rows);

        for t in 0..n_rows {
            let y_hat: f64 = (0..k).map(|j| x_mat[t][j] * beta[j]).sum();
            let err = y_vec[t] - y_hat;
            ss_res += err * err;
            if include_intercept {
                ss_tot += (y_vec[t] - y_mean).powi(2);
            } else {
                ss_tot += y_vec[t].powi(2);
            }
            predicted_y.push(y_hat);
            residuals.push(err);
        }

        let df_res = (n_rows - k) as f64;
        let df_tot = if include_intercept {
            (n_rows - 1) as f64
        } else {
            n_rows as f64
        };
        let mse = ss_res / df_res;
        let std_error = mse.sqrt();

        let r_sq = if ss_tot > 1e-15 {
            (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let adj_r_sq = 1.0 - (1.0 - r_sq) * (df_tot / df_res);
        let ss_reg = (ss_tot - ss_res).max(0.0);
        let df_reg = (p_raw.max(1)) as f64;
        let f_stat = if mse > 1e-15 {
            (ss_reg / df_reg) / mse
        } else {
            f64::INFINITY
        };

        let mut std_errors = vec![0.0; k];
        let mut t_stats = vec![0.0; k];
        for j in 0..k {
            let se_j = (mse * xtx_inv[j][j].max(0.0)).sqrt();
            std_errors[j] = se_j;
            t_stats[j] = if se_j > 1e-15 { beta[j] / se_j } else { 0.0 };
        }

        Ok(OlsRegressionReport {
            observations: n_rows,
            predictors: p_raw,
            r_squared: r_sq,
            adjusted_r_squared: adj_r_sq,
            standard_error: std_error,
            f_statistic: f_stat,
            coefficients: beta,
            std_errors,
            t_statistics: t_stats,
            predicted_y,
            residuals,
        })
    }

    pub fn compute_anova_single_factor(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        grouped_by_columns: bool,
        has_labels: bool,
    ) -> Result<AnovaSingleFactorReport, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];

        let mut groups: Vec<Vec<f64>> = Vec::new();
        if grouped_by_columns {
            let r0 = if has_labels {
                rect.min_row + 1
            } else {
                rect.min_row
            };
            for c in rect.min_col..=rect.max_col {
                let mut g = Vec::new();
                for r in r0..=rect.max_row {
                    if let CellValue::Number(v) = sh.get_value(CellAddr { row: r, col: c }) {
                        if v.is_finite() {
                            g.push(v);
                        }
                    }
                }
                if !g.is_empty() {
                    groups.push(g);
                }
            }
        } else {
            let c0 = if has_labels {
                rect.min_col + 1
            } else {
                rect.min_col
            };
            for r in rect.min_row..=rect.max_row {
                let mut g = Vec::new();
                for c in c0..=rect.max_col {
                    if let CellValue::Number(v) = sh.get_value(CellAddr { row: r, col: c }) {
                        if v.is_finite() {
                            g.push(v);
                        }
                    }
                }
                if !g.is_empty() {
                    groups.push(g);
                }
            }
        }

        let k = groups.len();
        let total_n: usize = groups.iter().map(|g| g.len()).sum();
        if k < 2 || total_n <= k {
            return Err(EngineError::InvalidActionPayload(
                "single-factor ANOVA requires >= 2 groups and N > k observations".to_owned(),
            ));
        }

        let grand_mean: f64 = groups.iter().flat_map(|g| g.iter()).sum::<f64>() / (total_n as f64);

        let mut group_means = Vec::with_capacity(k);
        let mut group_vars = Vec::with_capacity(k);
        let mut ss_between = 0.0;
        let mut ss_within = 0.0;

        for g in &groups {
            let ni = g.len() as f64;
            let mi = g.iter().sum::<f64>() / ni;
            let ssi: f64 = g.iter().map(|&x| (x - mi).powi(2)).sum();
            let vi = if g.len() > 1 { ssi / (ni - 1.0) } else { 0.0 };
            ss_between += ni * (mi - grand_mean).powi(2);
            ss_within += ssi;
            group_means.push(mi);
            group_vars.push(vi);
        }

        let df_between = k - 1;
        let df_within = total_n - k;
        let ms_between = ss_between / (df_between as f64);
        let ms_within = ss_within / (df_within as f64);
        let f_stat = if ms_within > 1e-15 {
            ms_between / ms_within
        } else {
            f64::INFINITY
        };

        Ok(AnovaSingleFactorReport {
            groups_count: k,
            total_observations: total_n,
            group_means,
            group_variances: group_vars,
            ss_between,
            df_between,
            ms_between,
            ss_within,
            df_within,
            ms_within,
            f_statistic: f_stat,
        })
    }
}

pub fn compute_moving_average(series: &[f64], window: usize) -> Vec<Option<f64>> {
    if window == 0 {
        return vec![None; series.len()];
    }
    let mut out = Vec::with_capacity(series.len());
    let mut running_sum = 0.0;
    for i in 0..series.len() {
        running_sum += series[i];
        if i >= window {
            running_sum -= series[i - window];
        }
        if i + 1 >= window {
            out.push(Some(running_sum / (window as f64)));
        } else {
            out.push(None);
        }
    }
    out
}

pub fn compute_exponential_smoothing(series: &[f64], damping_factor: f64) -> Vec<f64> {
    if series.is_empty() {
        return Vec::new();
    }
    let damp = damping_factor.clamp(0.0, 1.0);
    let alpha = 1.0 - damp;
    let mut out = Vec::with_capacity(series.len());
    out.push(series[0]);
    for i in 1..series.len() {
        let forecast = alpha * series[i - 1] + damp * out[i - 1];
        out.push(forecast);
    }
    out
}
