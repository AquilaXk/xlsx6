#![forbid(unsafe_code)]

//! Complete 19-tool Statistical Analysis ToolPak engine with Fail-Closed cell/dimension caps,
//! reusing `xlsx6-formula` special distributions, `radix2_cooley_tukey_fft`, `lu_solve_linear_system`,
//! and deterministic `Pcg64Rng`.

use std::collections::BTreeMap;

use xlsx6_edit::{CellInput, EngineError, WorkbookEngine};
use xlsx6_formula::fn_special_dist::{
    fn_f_dist_rt, fn_f_inv_rt, fn_t_dist_2t, fn_t_dist_rt, fn_t_inv, fn_t_inv_2t, norm_s_cdf,
    norm_s_inv,
};
use xlsx6_formula::WorkbookView;
use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId};

use crate::array_matrix_ops::{lu_solve_linear_system, radix2_cooley_tukey_fft, Complex64};
use crate::forecast_simulation::Pcg64Rng;

/// Fail-Closed cap on input range cells accepted by an Analysis ToolPak run.
pub const MAX_ANALYSIS_CELLS: usize = 50_000;
/// Fail-Closed cap on variables / factor levels in a single analysis run.
pub const MAX_ANALYSIS_VARS: usize = 64;
/// Fail-Closed cap on OLS regression predictor columns.
pub const MAX_REGRESSION_PREDICTORS: usize = 16;
/// Fail-Closed cap on histogram bins.
pub const MAX_ANALYSIS_BINS: usize = 1_024;
/// Fail-Closed cap on generated output rows.
pub const MAX_ANALYSIS_ROWS_OUT: usize = 10_000;
/// Fail-Closed cap on Fourier DFT/FFT input points (power of 2).
pub const MAX_FOURIER_POINTS: usize = 4_096;

/// All 19 standard Analysis ToolPak statistical and numerical tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AnalysisToolKind {
    Descriptive,
    AnovaSingle,
    AnovaTwoReplication,
    AnovaTwoWithoutReplication,
    Correlation,
    Covariance,
    Regression,
    Histogram,
    MovingAverage,
    ExponentialSmoothing,
    Fourier,
    RandomNumber,
    RankPercentile,
    Sampling,
    TTestEqual,
    TTestUnequal,
    TTestPaired,
    FTest,
    ZTest,
}

/// Seven random-number generator distributions supported by [`AnalysisToolKind::RandomNumber`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ToolPakRandomDist {
    Uniform {
        low: f64,
        high: f64,
    },
    Normal {
        mean: f64,
        std_dev: f64,
    },
    Bernoulli {
        p: f64,
    },
    Binomial {
        trials: u32,
        p: f64,
    },
    Poisson {
        lambda: f64,
    },
    Patterned {
        start: f64,
        end: f64,
        step: f64,
        repeat_num: usize,
        repeat_seq: usize,
    },
    Discrete {
        /// `(value, probability)` pairs whose probabilities must be non-negative and sum to 1.
        values_and_probs: Vec<(f64, f64)>,
    },
}

/// Sampling mode for [`AnalysisToolKind::Sampling`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SamplingMode {
    Periodic { period: usize },
    Random { count: usize },
}

/// Single output cell in a generated [`AnalysisToolTable`].
#[derive(Debug, Clone, PartialEq)]
pub enum AnalysisCellValue {
    Empty,
    Header(String),
    Text(String),
    Number(f64),
}

/// Tabular output produced by [`run_analysis_tool`].
#[derive(Debug, Clone, PartialEq)]
pub struct AnalysisToolTable {
    pub title: String,
    pub rows: Vec<Vec<AnalysisCellValue>>,
}

/// Request parameters for executing any of the 19 Analysis ToolPak procedures.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalysisToolRequest {
    pub tool: AnalysisToolKind,
    pub sheet: SheetId,
    pub input_range: CellRect,
    pub input_range_2: Option<(SheetId, CellRect)>,
    pub group_by_rows: bool,
    pub labels: bool,
    pub alpha: f64,
    pub confidence_level: f64,
    pub interval: usize,
    pub damping_factor: f64,
    pub hypothesized_mean_diff: f64,
    pub rows_per_sample: usize,
    pub inverse_fft: bool,
    pub variance1: f64,
    pub variance2: f64,
    pub sampling_mode: SamplingMode,
    pub rand_variables: usize,
    pub rand_points: usize,
    pub rand_dist: ToolPakRandomDist,
    pub seed: u64,
}

impl AnalysisToolRequest {
    /// Creates a request for `tool` targeting `(sheet, input_range)` with sensible defaults.
    pub fn new(tool: AnalysisToolKind, sheet: SheetId, input_range: CellRect) -> Self {
        Self {
            tool,
            sheet,
            input_range,
            input_range_2: None,
            group_by_rows: false,
            labels: false,
            alpha: 0.05,
            confidence_level: 0.95,
            interval: 3,
            damping_factor: 0.3,
            hypothesized_mean_diff: 0.0,
            rows_per_sample: 2,
            inverse_fft: false,
            variance1: 1.0,
            variance2: 1.0,
            sampling_mode: SamplingMode::Periodic { period: 2 },
            rand_variables: 1,
            rand_points: 10,
            rand_dist: ToolPakRandomDist::Uniform {
                low: 0.0,
                high: 1.0,
            },
            seed: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

fn err(msg: impl Into<String>) -> EngineError {
    EngineError::InvalidActionPayload(msg.into())
}

fn h(s: impl Into<String>) -> AnalysisCellValue {
    AnalysisCellValue::Header(s.into())
}

fn t(s: impl Into<String>) -> AnalysisCellValue {
    AnalysisCellValue::Text(s.into())
}

fn n(v: f64) -> AnalysisCellValue {
    if v.is_finite() {
        AnalysisCellValue::Number(v)
    } else {
        AnalysisCellValue::Text("#NUM!".to_owned())
    }
}

fn check_alpha(alpha: f64) -> Result<f64, EngineError> {
    if !alpha.is_finite() || alpha <= 0.0 || alpha >= 1.0 {
        return Err(err("alpha must lie strictly between 0 and 1"));
    }
    Ok(alpha)
}

fn check_rect_budget(rect: CellRect) -> Result<(usize, usize), EngineError> {
    let nr = (rect.max_row.saturating_sub(rect.min_row) as usize).saturating_add(1);
    let nc = (rect.max_col.saturating_sub(rect.min_col) as usize).saturating_add(1);
    if nr.saturating_mul(nc) > MAX_ANALYSIS_CELLS {
        return Err(err(format!(
            "analysis input exceeds Fail-Closed cell cap ({MAX_ANALYSIS_CELLS})"
        )));
    }
    Ok((nr, nc))
}

fn read_rect_values(
    engine: &WorkbookEngine,
    sid: SheetId,
    rect: CellRect,
) -> Result<Vec<Vec<CellValue>>, EngineError> {
    let (nr, nc) = check_rect_budget(rect)?;
    let Some(sh) = engine.sheet(sid) else {
        return Err(err("sheet does not exist"));
    };
    let mut grid = Vec::with_capacity(nr);
    for r in rect.min_row..=rect.max_row {
        let mut row = Vec::with_capacity(nc);
        for c in rect.min_col..=rect.max_col {
            row.push(sh.get_value(CellAddr { row: r, col: c }));
        }
        grid.push(row);
    }
    Ok(grid)
}

fn cell_as_f64(v: &CellValue) -> Result<Option<f64>, EngineError> {
    match v {
        CellValue::Number(x) if x.is_finite() => Ok(Some(*x)),
        CellValue::Number(_) => Err(err("non-finite numeric cell in analysis input")),
        CellValue::Error(e) => Err(err(format!("formula error {e:?} in analysis input"))),
        CellValue::Blank | CellValue::Text(_) | CellValue::Bool(_) => Ok(None),
    }
}

fn cell_label(v: &CellValue, fallback: String) -> String {
    match v {
        CellValue::Text(s) if !s.trim().is_empty() => s.trim().to_owned(),
        CellValue::Number(x) => format!("{x}"),
        _ => fallback,
    }
}

fn extract_series(
    engine: &WorkbookEngine,
    sid: SheetId,
    rect: CellRect,
    by_rows: bool,
    labels: bool,
) -> Result<Vec<(String, Vec<f64>)>, EngineError> {
    let grid = read_rect_values(engine, sid, rect)?;
    let nrows = grid.len();
    let ncols = grid.first().map_or(0, Vec::len);
    let n_groups = if by_rows { nrows } else { ncols };
    if n_groups == 0 || n_groups > MAX_ANALYSIS_VARS {
        return Err(err(format!(
            "variable count {n_groups} out of bounds (1..={MAX_ANALYSIS_VARS})"
        )));
    }
    let start = usize::from(labels);
    let mut out = Vec::with_capacity(n_groups);
    if by_rows {
        for (i, row) in grid.iter().enumerate() {
            let name = if labels {
                cell_label(&row[0], format!("Row {}", i + 1))
            } else {
                format!("Row {}", i + 1)
            };
            let mut vals = Vec::new();
            for c in row.iter().skip(start) {
                if let Some(x) = cell_as_f64(c)? {
                    vals.push(x);
                }
            }
            out.push((name, vals));
        }
    } else {
        for j in 0..ncols {
            let name = if labels {
                cell_label(&grid[0][j], format!("Column {}", j + 1))
            } else {
                format!("Column {}", j + 1)
            };
            let mut vals = Vec::new();
            for row in grid.iter().skip(start) {
                if let Some(x) = cell_as_f64(&row[j])? {
                    vals.push(x);
                }
            }
            out.push((name, vals));
        }
    }
    Ok(out)
}

fn extract_flat_numbers(
    engine: &WorkbookEngine,
    sid: SheetId,
    rect: CellRect,
    labels: bool,
) -> Result<(String, Vec<f64>), EngineError> {
    let grid = read_rect_values(engine, sid, rect)?;
    let mut label = "Variable".to_owned();
    let mut vals = Vec::new();
    let mut first = true;
    for row in &grid {
        for cell in row {
            if first && labels {
                label = cell_label(cell, label);
                first = false;
                continue;
            }
            first = false;
            if let Some(x) = cell_as_f64(cell)? {
                vals.push(x);
            }
        }
    }
    Ok((label, vals))
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        f64::NAN
    } else {
        xs.iter().sum::<f64>() / (xs.len() as f64)
    }
}

fn sample_var(xs: &[f64], mu: f64) -> f64 {
    if xs.len() < 2 {
        f64::NAN
    } else {
        xs.iter().map(|&x| (x - mu).powi(2)).sum::<f64>() / ((xs.len() - 1) as f64)
    }
}

fn pop_cov(xs: &[f64], ys: &[f64]) -> f64 {
    let len = xs.len().min(ys.len());
    if len == 0 {
        return f64::NAN;
    }
    let mx = mean(&xs[..len]);
    let my = mean(&ys[..len]);
    xs[..len]
        .iter()
        .zip(&ys[..len])
        .map(|(&x, &y)| (x - mx) * (y - my))
        .sum::<f64>()
        / (len as f64)
}

fn pearson_r(xs: &[f64], ys: &[f64]) -> f64 {
    let len = xs.len().min(ys.len());
    if len < 2 {
        return f64::NAN;
    }
    let mx = mean(&xs[..len]);
    let my = mean(&ys[..len]);
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    for (&x, &y) in xs[..len].iter().zip(&ys[..len]) {
        let dx = x - mx;
        let dy = y - my;
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    let den = (sxx * syy).sqrt();
    if den > 0.0 {
        sxy / den
    } else {
        f64::NAN
    }
}

fn run_descriptive(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let conf = req.confidence_level;
    if !conf.is_finite() || conf <= 0.0 || conf >= 1.0 {
        return Err(err("confidence_level must lie strictly between 0 and 1"));
    }
    let series = extract_series(
        engine,
        req.sheet,
        req.input_range,
        req.group_by_rows,
        req.labels,
    )?;
    let mut header = vec![h("Statistic")];
    for (name, _) in &series {
        header.push(h(name.clone()));
    }
    let labels_list = [
        "Mean",
        "Standard Error",
        "Median",
        "Mode",
        "Standard Deviation",
        "Sample Variance",
        "Kurtosis",
        "Skewness",
        "Range",
        "Minimum",
        "Maximum",
        "Sum",
        "Count",
        "Confidence Level",
    ];
    let mut stat_rows: Vec<Vec<AnalysisCellValue>> =
        labels_list.iter().map(|&l| vec![t(l)]).collect();

    for (_, vals) in &series {
        if vals.is_empty() {
            return Err(err("descriptive statistics input has no numeric cells"));
        }
        let mut sorted = vals.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let cnt = sorted.len();
        let nf = cnt as f64;
        let sum: f64 = sorted.iter().sum();
        let mu = sum / nf;
        let var_s = sample_var(&sorted, mu);
        let sd = var_s.sqrt();
        let se = sd / nf.sqrt();
        let median = if cnt % 2 == 1 {
            sorted[cnt / 2]
        } else {
            0.5 * (sorted[cnt / 2 - 1] + sorted[cnt / 2])
        };
        let mut freq: BTreeMap<u64, (usize, f64)> = BTreeMap::new();
        for &v in &sorted {
            let e = freq.entry((v + 0.0).to_bits()).or_insert((0, v));
            e.0 += 1;
        }
        let mode_cell = match freq
            .values()
            .filter(|&&(c, _)| c >= 2)
            .max_by_key(|&&(c, _)| c)
        {
            Some(&(_, v)) => n(v),
            None => t("#N/A"),
        };
        let skew = if cnt >= 3 && sd > 1e-15 {
            let m3: f64 = sorted.iter().map(|&x| ((x - mu) / sd).powi(3)).sum();
            (nf / ((nf - 1.0) * (nf - 2.0))) * m3
        } else {
            f64::NAN
        };
        let kurt = if cnt >= 4 && sd > 1e-15 {
            let m4: f64 = sorted.iter().map(|&x| ((x - mu) / sd).powi(4)).sum();
            let t1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * m4;
            let t2 = 3.0 * (nf - 1.0).powi(2) / ((nf - 2.0) * (nf - 3.0));
            t1 - t2
        } else {
            f64::NAN
        };
        let min_v = sorted[0];
        let max_v = sorted[cnt - 1];
        let ci = if cnt >= 2 && se.is_finite() {
            fn_t_inv_2t(1.0 - conf, nf - 1.0)
                .map(|t_crit| t_crit.abs() * se)
                .unwrap_or(f64::NAN)
        } else {
            f64::NAN
        };

        stat_rows[0].push(n(mu));
        stat_rows[1].push(n(se));
        stat_rows[2].push(n(median));
        stat_rows[3].push(mode_cell);
        stat_rows[4].push(n(sd));
        stat_rows[5].push(n(var_s));
        stat_rows[6].push(n(kurt));
        stat_rows[7].push(n(skew));
        stat_rows[8].push(n(max_v - min_v));
        stat_rows[9].push(n(min_v));
        stat_rows[10].push(n(max_v));
        stat_rows[11].push(n(sum));
        stat_rows[12].push(n(nf));
        stat_rows[13].push(n(ci));
    }

    let mut rows = Vec::with_capacity(stat_rows.len() + 1);
    rows.push(header);
    rows.extend(stat_rows);
    Ok(AnalysisToolTable {
        title: "Descriptive Statistics".to_owned(),
        rows,
    })
}

fn run_anova_single(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let alpha = check_alpha(req.alpha)?;
    let groups = extract_series(
        engine,
        req.sheet,
        req.input_range,
        req.group_by_rows,
        req.labels,
    )?;
    if groups.len() < 2 {
        return Err(err("single-factor ANOVA requires at least 2 groups"));
    }
    let mut rows = vec![vec![
        h("Groups"),
        h("Count"),
        h("Sum"),
        h("Average"),
        h("Variance"),
    ]];
    let mut total_n = 0usize;
    let mut grand_sum = 0.0;
    let mut stats = Vec::with_capacity(groups.len());
    for (name, vals) in &groups {
        if vals.is_empty() {
            return Err(err("ANOVA group contains no numeric values"));
        }
        let s: f64 = vals.iter().sum();
        let mu = s / (vals.len() as f64);
        let var = sample_var(vals, mu);
        total_n += vals.len();
        grand_sum += s;
        stats.push((vals.len(), mu, vals));
        rows.push(vec![
            t(name.clone()),
            n(vals.len() as f64),
            n(s),
            n(mu),
            n(var),
        ]);
    }
    if total_n <= groups.len() {
        return Err(err("insufficient observations for single-factor ANOVA"));
    }
    let grand_mean = grand_sum / (total_n as f64);
    let mut ss_between = 0.0;
    let mut ss_within = 0.0;
    for (k, mu, vals) in &stats {
        ss_between += (*k as f64) * (*mu - grand_mean).powi(2);
        for &x in *vals {
            ss_within += (x - *mu).powi(2);
        }
    }
    let df_b = (groups.len() - 1) as f64;
    let df_w = (total_n - groups.len()) as f64;
    let ms_b = ss_between / df_b;
    let ms_w = ss_within / df_w;
    let f_val = if ms_w > 0.0 { ms_b / ms_w } else { f64::NAN };
    let p_val = if f_val.is_finite() {
        fn_f_dist_rt(f_val, df_b, df_w).unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    let f_crit = fn_f_inv_rt(alpha, df_b, df_w).unwrap_or(f64::NAN);

    rows.push(vec![
        h("Source of Variation"),
        h("SS"),
        h("df"),
        h("MS"),
        h("F"),
        h("P-value"),
        h("F crit"),
    ]);
    rows.push(vec![
        t("Between Groups"),
        n(ss_between),
        n(df_b),
        n(ms_b),
        n(f_val),
        n(p_val),
        n(f_crit),
    ]);
    rows.push(vec![t("Within Groups"), n(ss_within), n(df_w), n(ms_w)]);
    rows.push(vec![t("Total"), n(ss_between + ss_within), n(df_b + df_w)]);
    Ok(AnalysisToolTable {
        title: "ANOVA: Single Factor".to_owned(),
        rows,
    })
}

fn run_anova_two_replication(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let alpha = check_alpha(req.alpha)?;
    let m = req.rows_per_sample;
    if m < 2 {
        return Err(err(
            "rows_per_sample must be >= 2 for ANOVA with replication",
        ));
    }
    let grid = read_rect_values(engine, req.sheet, req.input_range)?;
    let nrows = grid.len();
    let ncols = grid.first().map_or(0, Vec::len);
    if nrows < 1 + 2 * m || ncols < 3 {
        return Err(err(
            "two-factor ANOVA with replication requires header row/col and at least 2x2 groups",
        ));
    }
    let data_rows = nrows - 1;
    if data_rows % m != 0 {
        return Err(err("data row count must be divisible by rows_per_sample"));
    }
    let a = data_rows / m;
    let b = ncols - 1;
    if a > MAX_ANALYSIS_VARS || b > MAX_ANALYSIS_VARS {
        return Err(err("factor levels exceed MAX_ANALYSIS_VARS"));
    }
    let mut cells = vec![vec![Vec::with_capacity(m); b]; a];
    let mut grand_sum = 0.0;
    let total_n = a * b * m;
    for (i, group_row) in cells.iter_mut().enumerate() {
        let base_r = 1 + i * m;
        for k in 0..m {
            for (j, slot) in group_row.iter_mut().enumerate() {
                let Some(v) = cell_as_f64(&grid[base_r + k][j + 1])? else {
                    return Err(err("missing numeric value in two-factor ANOVA cell"));
                };
                slot.push(v);
                grand_sum += v;
            }
        }
    }
    let grand_mean = grand_sum / (total_n as f64);
    let mut row_means = vec![0.0; a];
    let mut col_means = vec![0.0; b];
    let mut cell_means = vec![vec![0.0; b]; a];
    for i in 0..a {
        let mut rs = 0.0;
        for j in 0..b {
            let s: f64 = cells[i][j].iter().sum();
            cell_means[i][j] = s / (m as f64);
            rs += s;
            col_means[j] += s;
        }
        row_means[i] = rs / ((b * m) as f64);
    }
    for cm in &mut col_means {
        *cm /= (a * m) as f64;
    }
    let ss_row: f64 = ((b * m) as f64)
        * row_means
            .iter()
            .map(|&rm| (rm - grand_mean).powi(2))
            .sum::<f64>();
    let ss_col: f64 = ((a * m) as f64)
        * col_means
            .iter()
            .map(|&cm| (cm - grand_mean).powi(2))
            .sum::<f64>();
    let mut ss_inter = 0.0;
    let mut ss_within = 0.0;
    for i in 0..a {
        for j in 0..b {
            let dev = cell_means[i][j] - row_means[i] - col_means[j] + grand_mean;
            ss_inter += (m as f64) * dev * dev;
            for &x in &cells[i][j] {
                ss_within += (x - cell_means[i][j]).powi(2);
            }
        }
    }
    let df_row = (a - 1) as f64;
    let df_col = (b - 1) as f64;
    let df_inter = ((a - 1) * (b - 1)) as f64;
    let df_within = (a * b * (m - 1)) as f64;
    let ms_row = ss_row / df_row;
    let ms_col = ss_col / df_col;
    let ms_inter = ss_inter / df_inter;
    let ms_within = ss_within / df_within;

    let make_row = |label: &str, ss: f64, df: f64, ms: f64| -> Vec<AnalysisCellValue> {
        let fv = if ms_within > 0.0 {
            ms / ms_within
        } else {
            f64::NAN
        };
        let pv = if fv.is_finite() {
            fn_f_dist_rt(fv, df, df_within).unwrap_or(f64::NAN)
        } else {
            f64::NAN
        };
        let fc = fn_f_inv_rt(alpha, df, df_within).unwrap_or(f64::NAN);
        vec![t(label), n(ss), n(df), n(ms), n(fv), n(pv), n(fc)]
    };

    let rows = vec![
        vec![
            h("Source of Variation"),
            h("SS"),
            h("df"),
            h("MS"),
            h("F"),
            h("P-value"),
            h("F crit"),
        ],
        make_row("Sample", ss_row, df_row, ms_row),
        make_row("Columns", ss_col, df_col, ms_col),
        make_row("Interaction", ss_inter, df_inter, ms_inter),
        vec![t("Within"), n(ss_within), n(df_within), n(ms_within)],
        vec![
            t("Total"),
            n(ss_row + ss_col + ss_inter + ss_within),
            n((total_n - 1) as f64),
        ],
    ];
    Ok(AnalysisToolTable {
        title: "ANOVA: Two-Factor With Replication".to_owned(),
        rows,
    })
}

fn run_anova_two_without_replication(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let alpha = check_alpha(req.alpha)?;
    let grid = read_rect_values(engine, req.sheet, req.input_range)?;
    let r_start = usize::from(req.labels);
    let c_start = usize::from(req.labels);
    if grid.len() < r_start + 2 || grid[0].len() < c_start + 2 {
        return Err(err(
            "two-factor ANOVA without replication requires at least a 2x2 numeric grid",
        ));
    }
    let a = grid.len() - r_start;
    let b = grid[0].len() - c_start;
    if a > MAX_ANALYSIS_VARS || b > MAX_ANALYSIS_VARS {
        return Err(err("factor levels exceed MAX_ANALYSIS_VARS"));
    }
    let mut vals = vec![vec![0.0; b]; a];
    let mut grand_sum = 0.0;
    for i in 0..a {
        for j in 0..b {
            let Some(v) = cell_as_f64(&grid[r_start + i][c_start + j])? else {
                return Err(err("missing numeric cell in two-factor ANOVA"));
            };
            vals[i][j] = v;
            grand_sum += v;
        }
    }
    let grand_mean = grand_sum / ((a * b) as f64);
    let row_means: Vec<f64> = (0..a).map(|i| mean(&vals[i])).collect();
    let col_means: Vec<f64> = (0..b)
        .map(|j| (0..a).map(|i| vals[i][j]).sum::<f64>() / (a as f64))
        .collect();
    let ss_row = (b as f64)
        * row_means
            .iter()
            .map(|&rm| (rm - grand_mean).powi(2))
            .sum::<f64>();
    let ss_col = (a as f64)
        * col_means
            .iter()
            .map(|&cm| (cm - grand_mean).powi(2))
            .sum::<f64>();
    let mut ss_err = 0.0;
    for i in 0..a {
        for j in 0..b {
            let dev = vals[i][j] - row_means[i] - col_means[j] + grand_mean;
            ss_err += dev * dev;
        }
    }
    let df_row = (a - 1) as f64;
    let df_col = (b - 1) as f64;
    let df_err = ((a - 1) * (b - 1)) as f64;
    let ms_row = ss_row / df_row;
    let ms_col = ss_col / df_col;
    let ms_err = ss_err / df_err;

    let make_row = |label: &str, ss: f64, df: f64, ms: f64| -> Vec<AnalysisCellValue> {
        let fv = if ms_err > 0.0 { ms / ms_err } else { f64::NAN };
        let pv = if fv.is_finite() {
            fn_f_dist_rt(fv, df, df_err).unwrap_or(f64::NAN)
        } else {
            f64::NAN
        };
        let fc = fn_f_inv_rt(alpha, df, df_err).unwrap_or(f64::NAN);
        vec![t(label), n(ss), n(df), n(ms), n(fv), n(pv), n(fc)]
    };

    let rows = vec![
        vec![
            h("Source of Variation"),
            h("SS"),
            h("df"),
            h("MS"),
            h("F"),
            h("P-value"),
            h("F crit"),
        ],
        make_row("Rows", ss_row, df_row, ms_row),
        make_row("Columns", ss_col, df_col, ms_col),
        vec![t("Error"), n(ss_err), n(df_err), n(ms_err)],
        vec![
            t("Total"),
            n(ss_row + ss_col + ss_err),
            n((a * b - 1) as f64),
        ],
    ];
    Ok(AnalysisToolTable {
        title: "ANOVA: Two-Factor Without Replication".to_owned(),
        rows,
    })
}

fn run_matrix_stat(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
    is_corr: bool,
) -> Result<AnalysisToolTable, EngineError> {
    let series = extract_series(
        engine,
        req.sheet,
        req.input_range,
        req.group_by_rows,
        req.labels,
    )?;
    let k = series.len();
    let mut rows = Vec::with_capacity(k + 1);
    let mut hdr = vec![AnalysisCellValue::Empty];
    for (name, _) in &series {
        hdr.push(h(name.clone()));
    }
    rows.push(hdr);
    for i in 0..k {
        let mut r = vec![h(series[i].0.clone())];
        for j in 0..k {
            if j > i {
                r.push(AnalysisCellValue::Empty);
            } else if is_corr {
                r.push(n(if i == j {
                    1.0
                } else {
                    pearson_r(&series[i].1, &series[j].1)
                }));
            } else {
                r.push(n(pop_cov(&series[i].1, &series[j].1)));
            }
        }
        rows.push(r);
    }
    Ok(AnalysisToolTable {
        title: if is_corr {
            "Correlation".to_owned()
        } else {
            "Covariance".to_owned()
        },
        rows,
    })
}

fn run_regression(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let alpha = check_alpha(req.alpha)?;
    let (y_label, y_vals) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    let Some((x_sid, x_rect)) = req.input_range_2 else {
        return Err(err("regression requires input_range_2 for X predictors"));
    };
    let x_cols = extract_series(engine, x_sid, x_rect, false, req.labels)?;
    let p = x_cols.len();
    if p == 0 || p > MAX_REGRESSION_PREDICTORS {
        return Err(err(format!(
            "predictor count {p} out of bounds (1..={MAX_REGRESSION_PREDICTORS})"
        )));
    }
    let obs = y_vals.len();
    if obs <= p + 1 || x_cols.iter().any(|(_, c)| c.len() != obs) {
        return Err(err(
            "regression Y and all X columns must have equal length > predictors + 1",
        ));
    }
    let k = p + 1; // intercept + p predictors
    let mut xtx = vec![vec![0.0; k]; k];
    let mut xty = vec![0.0; k];
    for i in 0..obs {
        let mut row_x = Vec::with_capacity(k);
        row_x.push(1.0);
        for (_, col) in &x_cols {
            row_x.push(col[i]);
        }
        for r in 0..k {
            xty[r] += row_x[r] * y_vals[i];
            for c in 0..k {
                xtx[r][c] += row_x[r] * row_x[c];
            }
        }
    }
    let mut rhs = vec![vec![0.0; k + 1]; k];
    for r in 0..k {
        rhs[r][0] = xty[r];
        rhs[r][r + 1] = 1.0;
    }
    let sol = lu_solve_linear_system(&xtx, &rhs)?;
    let beta: Vec<f64> = (0..k).map(|r| sol[r][0]).collect();
    let xtx_inv_diag: Vec<f64> = (0..k).map(|j| sol[j][j + 1]).collect();
    let y_mean = mean(&y_vals);
    let mut ss_tot = 0.0;
    let mut ss_res = 0.0;
    for (i, &yi) in y_vals.iter().enumerate().take(obs) {
        let mut y_hat = beta[0];
        for j in 0..p {
            y_hat += beta[j + 1] * x_cols[j].1[i];
        }
        ss_tot += (yi - y_mean).powi(2);
        ss_res += (yi - y_hat).powi(2);
    }
    let ss_reg = (ss_tot - ss_res).max(0.0);
    let df_reg = p as f64;
    let df_res = (obs - k) as f64;
    let ms_reg = ss_reg / df_reg;
    let ms_res = ss_res / df_res;
    let r2 = if ss_tot > 0.0 { ss_reg / ss_tot } else { 0.0 };
    let mult_r = r2.sqrt();
    let adj_r2 = 1.0 - (1.0 - r2) * ((obs - 1) as f64) / df_res;
    let se_reg = ms_res.sqrt();
    let f_stat = if ms_res > 0.0 {
        ms_reg / ms_res
    } else {
        f64::NAN
    };
    let sig_f = if f_stat.is_finite() {
        fn_f_dist_rt(f_stat, df_reg, df_res).unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    let t_crit = fn_t_inv_2t(alpha, df_res).unwrap_or(f64::NAN);

    let mut rows = vec![
        vec![h("Regression Statistics"), h(y_label)],
        vec![t("Multiple R"), n(mult_r)],
        vec![t("R Square"), n(r2)],
        vec![t("Adjusted R Square"), n(adj_r2)],
        vec![t("Standard Error"), n(se_reg)],
        vec![t("Observations"), n(obs as f64)],
        vec![
            h("ANOVA"),
            h("df"),
            h("SS"),
            h("MS"),
            h("F"),
            h("Significance F"),
        ],
        vec![
            t("Regression"),
            n(df_reg),
            n(ss_reg),
            n(ms_reg),
            n(f_stat),
            n(sig_f),
        ],
        vec![t("Residual"), n(df_res), n(ss_res), n(ms_res)],
        vec![t("Total"), n((obs - 1) as f64), n(ss_tot)],
        vec![
            h("Term"),
            h("Coefficients"),
            h("Standard Error"),
            h("t Stat"),
            h("P-value"),
            h("Lower CI"),
            h("Upper CI"),
        ],
    ];
    for j in 0..k {
        let name = if j == 0 {
            "Intercept".to_owned()
        } else {
            x_cols[j - 1].0.clone()
        };
        let se_j = if xtx_inv_diag[j] >= 0.0 {
            (ms_res * xtx_inv_diag[j]).sqrt()
        } else {
            f64::NAN
        };
        let t_j = if se_j > 0.0 { beta[j] / se_j } else { f64::NAN };
        let p_j = if t_j.is_finite() {
            fn_t_dist_2t(t_j.abs(), df_res).unwrap_or(f64::NAN)
        } else {
            f64::NAN
        };
        let lo = beta[j] - t_crit * se_j;
        let hi = beta[j] + t_crit * se_j;
        rows.push(vec![
            t(name),
            n(beta[j]),
            n(se_j),
            n(t_j),
            n(p_j),
            n(lo),
            n(hi),
        ]);
    }
    Ok(AnalysisToolTable {
        title: "Regression".to_owned(),
        rows,
    })
}

fn run_histogram(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let (_, data) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    if data.is_empty() {
        return Err(err("histogram input contains no numeric values"));
    }
    let mut bins = if let Some((bsid, brect)) = req.input_range_2 {
        let (_, b) = extract_flat_numbers(engine, bsid, brect, req.labels)?;
        if b.is_empty() || b.len() > MAX_ANALYSIS_BINS {
            return Err(err("histogram bin count out of bounds"));
        }
        let mut sorted = b;
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        sorted
    } else {
        let min_v = data.iter().copied().fold(f64::INFINITY, f64::min);
        let max_v = data.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let nb = ((data.len() as f64).sqrt().round() as usize).clamp(1, MAX_ANALYSIS_BINS);
        if (max_v - min_v).abs() < 1e-15 || nb == 1 {
            vec![max_v]
        } else {
            let step = (max_v - min_v) / (nb as f64);
            (1..=nb).map(|i| min_v + step * (i as f64)).collect()
        }
    };
    bins.dedup_by(|a, b| (*a - *b).abs() < 1e-15);
    let mut counts = vec![0usize; bins.len() + 1];
    for &x in &data {
        let idx = bins.partition_point(|&edge| edge < x);
        counts[idx] += 1;
    }
    let total = data.len() as f64;
    let mut cum = 0usize;
    let mut rows = vec![vec![h("Bin"), h("Frequency"), h("Cumulative %")]];
    for (i, &edge) in bins.iter().enumerate() {
        cum += counts[i];
        rows.push(vec![n(edge), n(counts[i] as f64), n((cum as f64) / total)]);
    }
    cum += counts[bins.len()];
    rows.push(vec![
        t("More"),
        n(counts[bins.len()] as f64),
        n((cum as f64) / total),
    ]);
    Ok(AnalysisToolTable {
        title: "Histogram".to_owned(),
        rows,
    })
}

fn run_moving_average(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let (_, data) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    let k = req.interval;
    if k == 0 || k > data.len() {
        return Err(err("moving average interval must be in 1..=len"));
    }
    let mut rows = vec![vec![h("Forecast"), h("Standard Error")]];
    let mut forecasts = vec![None; data.len()];
    for i in 0..data.len() {
        if i + 1 < k {
            rows.push(vec![t("#N/A"), t("#N/A")]);
        } else {
            let f = mean(&data[i + 1 - k..=i]);
            forecasts[i] = Some(f);
            let se_cell = if i >= k && forecasts[i - 1].is_some() && i + 1 >= 2 * k - 1 {
                let mut sq = 0.0;
                let mut cnt = 0usize;
                for j in (i + 1 - k)..=i {
                    if let Some(prev_f) = forecasts[j.saturating_sub(1)] {
                        if j > 0 {
                            sq += (data[j] - prev_f).powi(2);
                            cnt += 1;
                        }
                    }
                }
                if cnt > 0 {
                    n((sq / (cnt as f64)).sqrt())
                } else {
                    t("#N/A")
                }
            } else {
                t("#N/A")
            };
            rows.push(vec![n(f), se_cell]);
        }
    }
    Ok(AnalysisToolTable {
        title: "Moving Average".to_owned(),
        rows,
    })
}

fn run_exponential_smoothing(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let (_, data) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    if data.is_empty() {
        return Err(err("exponential smoothing requires at least 1 value"));
    }
    let damp = req.damping_factor;
    if !damp.is_finite() || !(0.0..=1.0).contains(&damp) {
        return Err(err("damping_factor must lie in [0, 1]"));
    }
    let alpha = 1.0 - damp;
    let mut rows = vec![vec![h("Forecast"), h("Standard Error")]];
    let mut f = data[0];
    let mut errs = Vec::with_capacity(data.len());
    rows.push(vec![t("#N/A"), t("#N/A")]);
    for i in 1..data.len() {
        if i > 1 {
            f = alpha * data[i - 1] + damp * f;
        }
        errs.push(data[i] - f);
        let se_cell = if errs.len() >= 3 {
            let last3 = &errs[errs.len() - 3..];
            let mse = last3.iter().map(|e| e * e).sum::<f64>() / 3.0;
            n(mse.sqrt())
        } else {
            t("#N/A")
        };
        rows.push(vec![n(f), se_cell]);
    }
    Ok(AnalysisToolTable {
        title: "Exponential Smoothing".to_owned(),
        rows,
    })
}

fn run_fourier(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let (_, data) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    let len = data.len();
    if len == 0 || len > MAX_FOURIER_POINTS || !len.is_power_of_two() {
        return Err(err(format!(
            "Fourier analysis requires a power-of-2 sample count in 1..={MAX_FOURIER_POINTS}"
        )));
    }
    let input: Vec<Complex64> = data.iter().map(|&re| Complex64 { re, im: 0.0 }).collect();
    let buf = radix2_cooley_tukey_fft(&input, req.inverse_fft)?;
    let mut rows = vec![vec![h("Real"), h("Imaginary"), h("Magnitude")]];
    for c in buf {
        rows.push(vec![n(c.re), n(c.im), n(c.re.hypot(c.im))]);
    }
    Ok(AnalysisToolTable {
        title: if req.inverse_fft {
            "Inverse Fourier Analysis".to_owned()
        } else {
            "Fourier Analysis".to_owned()
        },
        rows,
    })
}

fn sample_normal(rng: &mut Pcg64Rng, mean_v: f64, sd: f64) -> f64 {
    let u1 = rng.next_f64_open01().clamp(1e-12, 1.0 - 1e-12);
    let u2 = rng.next_f64_open01();
    let z = (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos();
    mean_v + sd * z
}

fn run_random_number(req: &AnalysisToolRequest) -> Result<AnalysisToolTable, EngineError> {
    let vars = req.rand_variables;
    let pts = req.rand_points;
    if vars == 0 || vars > MAX_ANALYSIS_VARS || pts == 0 || pts > MAX_ANALYSIS_ROWS_OUT {
        return Err(err("random number dimensions exceed Fail-Closed caps"));
    }
    if vars.saturating_mul(pts) > MAX_ANALYSIS_CELLS {
        return Err(err("random number output cells exceed MAX_ANALYSIS_CELLS"));
    }
    let mut rng = Pcg64Rng::from_seed(req.seed);
    let mut rows = Vec::with_capacity(pts);
    match &req.rand_dist {
        ToolPakRandomDist::Uniform { low, high } => {
            if !low.is_finite() || !high.is_finite() || high < low {
                return Err(err("uniform distribution requires low <= high"));
            }
            for _ in 0..pts {
                rows.push(
                    (0..vars)
                        .map(|_| n(low + (high - low) * rng.next_f64_open01()))
                        .collect(),
                );
            }
        }
        ToolPakRandomDist::Normal { mean: m, std_dev } => {
            if !m.is_finite() || !std_dev.is_finite() || *std_dev < 0.0 {
                return Err(err("normal distribution requires std_dev >= 0"));
            }
            for _ in 0..pts {
                rows.push(
                    (0..vars)
                        .map(|_| n(sample_normal(&mut rng, *m, *std_dev)))
                        .collect(),
                );
            }
        }
        ToolPakRandomDist::Bernoulli { p } => {
            if !p.is_finite() || !(0.0..=1.0).contains(p) {
                return Err(err("bernoulli p must lie in [0, 1]"));
            }
            for _ in 0..pts {
                rows.push(
                    (0..vars)
                        .map(|_| n(if rng.next_f64_open01() < *p { 1.0 } else { 0.0 }))
                        .collect(),
                );
            }
        }
        ToolPakRandomDist::Binomial { trials, p } => {
            if !p.is_finite() || !(0.0..=1.0).contains(p) || *trials > 10_000 {
                return Err(err("binomial parameters out of bounds"));
            }
            for _ in 0..pts {
                let mut r = Vec::with_capacity(vars);
                for _ in 0..vars {
                    let mut succ = 0u32;
                    for _ in 0..*trials {
                        if rng.next_f64_open01() < *p {
                            succ += 1;
                        }
                    }
                    r.push(n(succ as f64));
                }
                rows.push(r);
            }
        }
        ToolPakRandomDist::Poisson { lambda } => {
            if !lambda.is_finite() || *lambda <= 0.0 || *lambda > 1_000.0 {
                return Err(err("poisson lambda must be in (0, 1000]"));
            }
            let l = (-lambda).exp();
            for _ in 0..pts {
                let mut r = Vec::with_capacity(vars);
                for _ in 0..vars {
                    let mut k = 0u32;
                    let mut prod = 1.0;
                    loop {
                        k += 1;
                        prod *= rng.next_f64_open01().max(1e-15);
                        if prod <= l || k > 10_000 {
                            break;
                        }
                    }
                    r.push(n((k - 1) as f64));
                }
                rows.push(r);
            }
        }
        ToolPakRandomDist::Patterned {
            start,
            end,
            step,
            repeat_num,
            repeat_seq,
        } => {
            if !start.is_finite() || !end.is_finite() || !step.is_finite() || *step == 0.0 {
                return Err(err("invalid patterned distribution parameters"));
            }
            let rep_n = (*repeat_num).max(1);
            let rep_s = (*repeat_seq).max(1);
            let mut seq = Vec::new();
            for _ in 0..rep_s {
                let mut cur = *start;
                let mut guard = 0usize;
                while ((*step > 0.0 && cur <= *end + 1e-12) || (*step < 0.0 && cur >= *end - 1e-12))
                    && guard < MAX_ANALYSIS_ROWS_OUT
                {
                    for _ in 0..rep_n {
                        seq.push(cur);
                        if seq.len() >= MAX_ANALYSIS_ROWS_OUT {
                            break;
                        }
                    }
                    cur += *step;
                    guard += 1;
                    if seq.len() >= MAX_ANALYSIS_ROWS_OUT {
                        break;
                    }
                }
            }
            if seq.is_empty() {
                return Err(err("patterned sequence is empty"));
            }
            for &v in &seq {
                rows.push(vec![n(v); vars]);
            }
        }
        ToolPakRandomDist::Discrete { values_and_probs } => {
            if values_and_probs.is_empty() || values_and_probs.len() > MAX_ANALYSIS_BINS {
                return Err(err("discrete distribution table out of bounds"));
            }
            let mut cdf = Vec::with_capacity(values_and_probs.len());
            let mut acc = 0.0;
            for &(v, p) in values_and_probs {
                if !v.is_finite() || !p.is_finite() || p < 0.0 {
                    return Err(err("invalid discrete value/probability"));
                }
                acc += p;
                cdf.push((acc, v));
            }
            if (acc - 1.0).abs() > 1e-6 {
                return Err(err("discrete probabilities must sum to 1.0"));
            }
            for _ in 0..pts {
                let mut r = Vec::with_capacity(vars);
                for _ in 0..vars {
                    let u = rng.next_f64_open01();
                    let chosen = cdf
                        .iter()
                        .find(|&&(c, _)| u <= c)
                        .map(|&(_, v)| v)
                        .unwrap_or(cdf[cdf.len() - 1].1);
                    r.push(n(chosen));
                }
                rows.push(r);
            }
        }
    }
    Ok(AnalysisToolTable {
        title: "Random Number Generation".to_owned(),
        rows,
    })
}

fn run_rank_percentile(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let (label, data) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    if data.is_empty() {
        return Err(err("rank and percentile requires at least 1 numeric value"));
    }
    let mut indexed: Vec<(usize, f64)> =
        data.iter().enumerate().map(|(i, &v)| (i + 1, v)).collect();
    indexed.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let cnt = indexed.len();
    let mut rows = vec![vec![h("Point"), h(label), h("Rank"), h("Percent")]];
    let mut prev_rank = 1usize;
    for (pos, &(pt, val)) in indexed.iter().enumerate() {
        let rank = if pos > 0 && (val - indexed[pos - 1].1).abs() < 1e-15 {
            prev_rank
        } else {
            pos + 1
        };
        prev_rank = rank;
        let pct = if cnt == 1 {
            1.0
        } else {
            ((cnt - rank) as f64) / ((cnt - 1) as f64)
        };
        rows.push(vec![n(pt as f64), n(val), n(rank as f64), n(pct)]);
    }
    Ok(AnalysisToolTable {
        title: "Rank and Percentile".to_owned(),
        rows,
    })
}

fn run_sampling(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let (_, data) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    if data.is_empty() {
        return Err(err("sampling input contains no numeric values"));
    }
    let mut rows = vec![vec![h("Sample")]];
    match req.sampling_mode {
        SamplingMode::Periodic { period } => {
            if period == 0 {
                return Err(err("periodic sampling period must be >= 1"));
            }
            let mut idx = period - 1;
            while idx < data.len() && rows.len() <= MAX_ANALYSIS_ROWS_OUT {
                rows.push(vec![n(data[idx])]);
                idx += period;
            }
        }
        SamplingMode::Random { count } => {
            if count == 0 || count > MAX_ANALYSIS_ROWS_OUT {
                return Err(err("random sample count out of bounds"));
            }
            let mut rng = Pcg64Rng::from_seed(req.seed);
            for _ in 0..count {
                let idx = (rng.next_u64() as usize) % data.len();
                rows.push(vec![n(data[idx])]);
            }
        }
    }
    Ok(AnalysisToolTable {
        title: "Sampling".to_owned(),
        rows,
    })
}

fn run_two_sample_t(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
    kind: AnalysisToolKind,
) -> Result<AnalysisToolTable, EngineError> {
    let alpha = check_alpha(req.alpha)?;
    let (l1, a) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    let Some((s2, r2)) = req.input_range_2 else {
        return Err(err("t-test requires input_range_2"));
    };
    let (l2, b) = extract_flat_numbers(engine, s2, r2, req.labels)?;
    if a.len() < 2 || b.len() < 2 {
        return Err(err("t-test requires at least 2 observations per sample"));
    }
    let m1 = mean(&a);
    let m2 = mean(&b);
    let v1 = sample_var(&a, m1);
    let v2 = sample_var(&b, m2);
    let n1 = a.len() as f64;
    let n2 = b.len() as f64;
    let d0 = req.hypothesized_mean_diff;

    let (title, df, t_stat, extra_row) = match kind {
        AnalysisToolKind::TTestPaired => {
            if a.len() != b.len() {
                return Err(err("paired t-test requires equal sample sizes"));
            }
            let diffs: Vec<f64> = a.iter().zip(&b).map(|(&x, &y)| x - y).collect();
            let md = mean(&diffs);
            let vd = sample_var(&diffs, md);
            let se = (vd / n1).sqrt();
            let ts = if se > 0.0 { (md - d0) / se } else { f64::NAN };
            let corr = pearson_r(&a, &b);
            (
                "t-Test: Paired Two Sample for Means",
                n1 - 1.0,
                ts,
                Some(vec![t("Pearson Correlation"), n(corr)]),
            )
        }
        AnalysisToolKind::TTestEqual => {
            let df = n1 + n2 - 2.0;
            let pooled = ((n1 - 1.0) * v1 + (n2 - 1.0) * v2) / df;
            let se = (pooled * (1.0 / n1 + 1.0 / n2)).sqrt();
            let ts = if se > 0.0 {
                ((m1 - m2) - d0) / se
            } else {
                f64::NAN
            };
            (
                "t-Test: Two-Sample Assuming Equal Variances",
                df,
                ts,
                Some(vec![t("Pooled Variance"), n(pooled)]),
            )
        }
        _ => {
            let s1 = v1 / n1;
            let s2 = v2 / n2;
            let se = (s1 + s2).sqrt();
            let df = if s1 + s2 > 0.0 {
                (s1 + s2).powi(2) / (s1 * s1 / (n1 - 1.0) + s2 * s2 / (n2 - 1.0))
            } else {
                f64::NAN
            };
            let df_int = df.round().max(1.0);
            let ts = if se > 0.0 {
                ((m1 - m2) - d0) / se
            } else {
                f64::NAN
            };
            (
                "t-Test: Two-Sample Assuming Unequal Variances",
                df_int,
                ts,
                None,
            )
        }
    };
    let p_one = if t_stat.is_finite() {
        fn_t_dist_rt(t_stat.abs(), df).unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    let p_two = if t_stat.is_finite() {
        fn_t_dist_2t(t_stat.abs(), df).unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    let t_crit_one = fn_t_inv(1.0 - alpha, df).unwrap_or(f64::NAN);
    let t_crit_two = fn_t_inv_2t(alpha, df).unwrap_or(f64::NAN);

    let mut rows = vec![
        vec![h("Metric"), h(l1), h(l2)],
        vec![t("Mean"), n(m1), n(m2)],
        vec![t("Variance"), n(v1), n(v2)],
        vec![t("Observations"), n(n1), n(n2)],
    ];
    if let Some(extra) = extra_row {
        rows.push(extra);
    }
    rows.push(vec![t("Hypothesized Mean Difference"), n(d0)]);
    rows.push(vec![t("df"), n(df)]);
    rows.push(vec![t("t Stat"), n(t_stat)]);
    rows.push(vec![t("P(T<=t) one-tail"), n(p_one)]);
    rows.push(vec![t("t Critical one-tail"), n(t_crit_one)]);
    rows.push(vec![t("P(T<=t) two-tail"), n(p_two)]);
    rows.push(vec![t("t Critical two-tail"), n(t_crit_two)]);
    Ok(AnalysisToolTable {
        title: title.to_owned(),
        rows,
    })
}

fn run_f_test(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let alpha = check_alpha(req.alpha)?;
    let (l1, a) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    let Some((s2, r2)) = req.input_range_2 else {
        return Err(err("F-test requires input_range_2"));
    };
    let (l2, b) = extract_flat_numbers(engine, s2, r2, req.labels)?;
    if a.len() < 2 || b.len() < 2 {
        return Err(err("F-test requires at least 2 observations per sample"));
    }
    let m1 = mean(&a);
    let m2 = mean(&b);
    let v1 = sample_var(&a, m1);
    let v2 = sample_var(&b, m2);
    let df1 = (a.len() - 1) as f64;
    let df2 = (b.len() - 1) as f64;
    let f_val = if v2 > 0.0 { v1 / v2 } else { f64::NAN };
    let p_one = if f_val.is_finite() {
        if f_val >= 1.0 {
            fn_f_dist_rt(f_val, df1, df2).unwrap_or(f64::NAN)
        } else {
            1.0 - fn_f_dist_rt(f_val, df1, df2).unwrap_or(f64::NAN)
        }
    } else {
        f64::NAN
    };
    let f_crit = if v1 >= v2 {
        fn_f_inv_rt(alpha, df1, df2).unwrap_or(f64::NAN)
    } else {
        fn_f_inv_rt(1.0 - alpha, df1, df2).unwrap_or(f64::NAN)
    };
    let rows = vec![
        vec![h("Metric"), h(l1), h(l2)],
        vec![t("Mean"), n(m1), n(m2)],
        vec![t("Variance"), n(v1), n(v2)],
        vec![t("Observations"), n(a.len() as f64), n(b.len() as f64)],
        vec![t("df"), n(df1), n(df2)],
        vec![t("F"), n(f_val)],
        vec![t("P(F<=f) one-tail"), n(p_one)],
        vec![t("F Critical one-tail"), n(f_crit)],
    ];
    Ok(AnalysisToolTable {
        title: "F-Test Two-Sample for Variances".to_owned(),
        rows,
    })
}

fn run_z_test(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    let alpha = check_alpha(req.alpha)?;
    if !req.variance1.is_finite()
        || req.variance1 <= 0.0
        || !req.variance2.is_finite()
        || req.variance2 <= 0.0
    {
        return Err(err("z-test requires strictly positive known variances"));
    }
    let (l1, a) = extract_flat_numbers(engine, req.sheet, req.input_range, req.labels)?;
    let Some((s2, r2)) = req.input_range_2 else {
        return Err(err("z-test requires input_range_2"));
    };
    let (l2, b) = extract_flat_numbers(engine, s2, r2, req.labels)?;
    if a.is_empty() || b.is_empty() {
        return Err(err("z-test requires at least 1 observation per sample"));
    }
    let m1 = mean(&a);
    let m2 = mean(&b);
    let n1 = a.len() as f64;
    let n2 = b.len() as f64;
    let se = (req.variance1 / n1 + req.variance2 / n2).sqrt();
    let z = ((m1 - m2) - req.hypothesized_mean_diff) / se;
    let p_one = 1.0 - norm_s_cdf(z.abs());
    let p_two = (2.0 * p_one).min(1.0);
    let z_crit_one = norm_s_inv(1.0 - alpha).unwrap_or(f64::NAN);
    let z_crit_two = norm_s_inv(1.0 - alpha * 0.5).unwrap_or(f64::NAN);
    let rows = vec![
        vec![h("Metric"), h(l1), h(l2)],
        vec![t("Mean"), n(m1), n(m2)],
        vec![t("Known Variance"), n(req.variance1), n(req.variance2)],
        vec![t("Observations"), n(n1), n(n2)],
        vec![
            t("Hypothesized Mean Difference"),
            n(req.hypothesized_mean_diff),
        ],
        vec![t("z"), n(z)],
        vec![t("P(Z<=z) one-tail"), n(p_one)],
        vec![t("z Critical one-tail"), n(z_crit_one)],
        vec![t("P(Z<=z) two-tail"), n(p_two)],
        vec![t("z Critical two-tail"), n(z_crit_two)],
    ];
    Ok(AnalysisToolTable {
        title: "z-Test: Two Sample for Means".to_owned(),
        rows,
    })
}

/// Runs any of the 19 Analysis ToolPak procedures against `engine` with Fail-Closed caps.
pub fn run_analysis_tool(
    engine: &WorkbookEngine,
    req: &AnalysisToolRequest,
) -> Result<AnalysisToolTable, EngineError> {
    match req.tool {
        AnalysisToolKind::Descriptive => run_descriptive(engine, req),
        AnalysisToolKind::AnovaSingle => run_anova_single(engine, req),
        AnalysisToolKind::AnovaTwoReplication => run_anova_two_replication(engine, req),
        AnalysisToolKind::AnovaTwoWithoutReplication => {
            run_anova_two_without_replication(engine, req)
        }
        AnalysisToolKind::Correlation => run_matrix_stat(engine, req, true),
        AnalysisToolKind::Covariance => run_matrix_stat(engine, req, false),
        AnalysisToolKind::Regression => run_regression(engine, req),
        AnalysisToolKind::Histogram => run_histogram(engine, req),
        AnalysisToolKind::MovingAverage => run_moving_average(engine, req),
        AnalysisToolKind::ExponentialSmoothing => run_exponential_smoothing(engine, req),
        AnalysisToolKind::Fourier => run_fourier(engine, req),
        AnalysisToolKind::RandomNumber => run_random_number(req),
        AnalysisToolKind::RankPercentile => run_rank_percentile(engine, req),
        AnalysisToolKind::Sampling => run_sampling(engine, req),
        AnalysisToolKind::TTestEqual
        | AnalysisToolKind::TTestUnequal
        | AnalysisToolKind::TTestPaired => run_two_sample_t(engine, req, req.tool),
        AnalysisToolKind::FTest => run_f_test(engine, req),
        AnalysisToolKind::ZTest => run_z_test(engine, req),
    }
}

/// Materializes an [`AnalysisToolTable`] into `engine` starting at `(sheet, anchor)`.
pub fn materialize_analysis_table(
    engine: &mut WorkbookEngine,
    sheet: SheetId,
    anchor: CellAddr,
    table: &AnalysisToolTable,
) -> Result<(), EngineError> {
    if table.rows.len() > MAX_ANALYSIS_ROWS_OUT {
        return Err(err("analysis output rows exceed MAX_ANALYSIS_ROWS_OUT"));
    }
    engine.put_cell(
        sheet,
        anchor,
        CellInput::Value(CellValue::Text(table.title.clone())),
        None,
    );
    for (dr, row) in table.rows.iter().enumerate() {
        for (dc, cell) in row.iter().enumerate() {
            let r = anchor.row.saturating_add(1).saturating_add(dr as u32);
            let c = anchor.col.saturating_add(dc as u16);
            let val = match cell {
                AnalysisCellValue::Empty => continue,
                AnalysisCellValue::Header(s) | AnalysisCellValue::Text(s) => {
                    CellValue::Text(s.clone())
                }
                AnalysisCellValue::Number(x) => CellValue::Number(*x),
            };
            engine.put_cell(
                sheet,
                CellAddr { row: r, col: c },
                CellInput::Value(val),
                None,
            );
        }
    }
    Ok(())
}
