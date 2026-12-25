use xlsx6_grid::{CellAddr, CellValue, SheetId};

mod solver;
mod stats;
mod what_if;
pub use stats::{compute_exponential_smoothing, compute_moving_average};

/// Tuning parameters controlling the numeric root-finder used by Goal Seek.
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

/// Convergence status, solution value, and residual produced by Goal Seek.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GoalSeekReport {
    pub converged: bool,
    pub solution_input: f64,
    pub achieved_target: f64,
    pub residual: f64,
    pub iterations: u32,
}

/// Evaluated outputs of a one-variable What-If Data Table.
#[derive(Debug, Clone, PartialEq)]
pub struct DataTable1DResult {
    pub input_values: Vec<f64>,
    pub formula_outputs: Vec<Vec<CellValue>>,
}

/// Evaluated 2D grid of outputs for a two-variable What-If Data Table.
#[derive(Debug, Clone, PartialEq)]
pub struct DataTable2DResult {
    pub row_inputs: Vec<f64>,
    pub col_inputs: Vec<f64>,
    pub grid: Vec<Vec<CellValue>>,
}

/// Single input cell override stored inside a `ScenarioSpec`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioCellEntry {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub value: CellValue,
}

/// Named What-If scenario capturing a set of changing cell values and metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioSpec {
    pub name: String,
    pub author: String,
    pub comment: String,
    pub locked: bool,
    pub hidden: bool,
    pub changing_cells: Vec<ScenarioCellEntry>,
}

/// Optimization goal direction for a spreadsheet solver model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SolverObjectiveKind {
    Maximize,
    Minimize,
    ValueOf(f64),
}

/// Allowed numeric domain for a solver decision variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableDomain {
    Continuous,
    NonNegative,
    Integer,
    Binary,
}

/// Decision variable cell reference, domain, and optional bounds in a solver model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolverVariableSpec {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub domain: VariableDomain,
    pub lower_bound: Option<f64>,
    pub upper_bound: Option<f64>,
}

/// Relational operator (`<=`, `=`, `>=`) for a solver constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintRelation {
    LessEqual,
    Equal,
    GreaterEqual,
}

/// Single cell-based inequality or equality constraint in a `SpreadsheetSolverModel`.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverConstraintSpec {
    pub lhs_sheet: SheetId,
    pub lhs_addr: CellAddr,
    pub relation: ConstraintRelation,
    pub rhs_constant: Option<f64>,
    pub rhs_cell: Option<(SheetId, CellAddr)>,
}

/// Complete spreadsheet optimization problem targeting an objective cell, decision variables, and constraints.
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

/// Termination status returned by the spreadsheet solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverStatus {
    Optimal,
    FeasibleSuboptimal,
    Infeasible,
    Unbounded,
    IterationLimitReached,
}

/// Optimization result containing status, objective value, decision values, slacks, and shadow prices.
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

/// Status-bar summary statistics computed across a selected range of cells.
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

/// Analysis ToolPak descriptive statistics report for a numeric sample.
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

/// Ordinary Least Squares (OLS) linear regression statistics and coefficients.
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

/// Single-factor (one-way) ANOVA variance decomposition and F-test report.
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
        for (r, row) in aug.iter().enumerate().skip(col + 1) {
            let v = row[col].abs();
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
        for v in &mut aug[col] {
            *v /= piv;
        }
        let piv_row_vals = aug[col].clone();
        for (r, row) in aug.iter_mut().enumerate() {
            if r == col {
                continue;
            }
            let factor = row[col];
            if factor.abs() > 0.0 {
                for (dst, &pv) in row.iter_mut().zip(&piv_row_vals) {
                    *dst -= factor * pv;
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
