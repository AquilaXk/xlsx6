use std::f64::consts::PI;

use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId, Style};

use xlsx6_edit::{
    ChartAxisSpec, ChartKind, ChartSeriesSpec, ChartSpec, EngineError, IntoCellCoord,
    IntoSheetSelector, LegendPlacement, WorkbookEngine,
};

/// Seasonality formulation used by the Holt-Winters ETS forecaster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeasonalModelKind {
    None,
    Additive,
    Multiplicative,
}

/// Configuration parameters for exponential smoothing (`ETS`) forecasting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EtsForecastOptions {
    pub horizon_periods: usize,
    pub seasonal_length_override: Option<usize>,
    pub seasonal_model: SeasonalModelKind,
    pub confidence_level: f64,
    pub alpha_override: Option<f64>,
    pub beta_override: Option<f64>,
    pub gamma_override: Option<f64>,
}

impl Default for EtsForecastOptions {
    fn default() -> Self {
        Self {
            horizon_periods: 6,
            seasonal_length_override: None,
            seasonal_model: SeasonalModelKind::Additive,
            confidence_level: 0.95,
            alpha_override: None,
            beta_override: None,
            gamma_override: None,
        }
    }
}

/// Single forecasted time step with point estimate and confidence interval bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct ForecastPoint {
    pub step_index: usize,
    pub timeline_x: f64,
    pub point_forecast: f64,
    pub lower_bound: f64,
    pub upper_bound: f64,
}

/// Complete ETS forecast output including fitted parameters, error metrics, and future points.
#[derive(Debug, Clone, PartialEq)]
pub struct EtsForecastReport {
    pub detected_seasonality: usize,
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    pub rmse: f64,
    pub mae: f64,
    pub mape_pct: Option<f64>,
    pub smape_pct: Option<f64>,
    pub mase: Option<f64>,
    pub fitted_historical: Vec<f64>,
    pub forecasts: Vec<ForecastPoint>,
}

/// Deterministic PCG64 pseudorandom number generator for reproducible simulations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pcg64Rng {
    state: u128,
    inc: u128,
}

impl Pcg64Rng {
    /// Initializes a new PCG64 generator from a 64-bit seed.
    pub fn from_seed(seed: u64) -> Self {
        let mut rng = Self {
            state: 0,
            inc: ((seed as u128) << 1) | 1,
        };
        let _ = rng.next_u64();
        rng.state = rng
            .state
            .wrapping_add((seed as u128).wrapping_mul(0x9E3779B97F4A7C15));
        let _ = rng.next_u64();
        rng
    }

    /// Advances the generator state and returns the next pseudorandom `u64`.
    pub fn next_u64(&mut self) -> u64 {
        const MULT: u128 = 0x2360ED051FC65DA44385DF649FCCF645;
        self.state = self.state.wrapping_mul(MULT).wrapping_add(self.inc);
        let xorshifted = ((self.state >> 64) ^ self.state) as u64;
        let rot = (self.state >> 122) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Returns a uniform pseudorandom `f64` clamped to the open interval `(0, 1)`.
    pub fn next_f64_open01(&mut self) -> f64 {
        let u = (self.next_u64() >> 11) as f64 * (1.0 / ((1u64 << 53) as f64));
        u.clamp(1e-15, 1.0 - 1e-15)
    }

    /// Shuffles `slice` in place using the Fisher-Yates algorithm.
    pub fn shuffle_slice<T>(&mut self, slice: &mut [T]) {
        let len = slice.len();
        if len <= 1 {
            return;
        }
        for i in (1..len).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}

/// Probability distribution specification for a Monte Carlo input variable.
#[derive(Debug, Clone, PartialEq)]
pub enum RandomDistribution {
    Uniform {
        min: f64,
        max: f64,
    },
    Normal {
        mean: f64,
        std_dev: f64,
    },
    LogNormal {
        mu: f64,
        sigma: f64,
    },
    Triangular {
        min: f64,
        mode: f64,
        max: f64,
    },
    Exponential {
        rate: f64,
    },
    Pert {
        min: f64,
        most_likely: f64,
        max: f64,
    },
    DiscreteWeighted(Vec<(f64, f64)>),
}

/// Named worksheet input cell paired with its sampling distribution for Monte Carlo simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct MonteCarloInputVar {
    pub name: String,
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub distribution: RandomDistribution,
}

/// Sampling strategy used to draw Monte Carlo trial inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SamplingMethod {
    SimpleRandom,
    LatinHypercube,
}

/// Full configuration for running a workbook Monte Carlo simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct MonteCarloConfig {
    pub trials: usize,
    pub seed: u64,
    pub method: SamplingMethod,
    pub inputs: Vec<MonteCarloInputVar>,
    pub output_sheet: SheetId,
    pub output_addr: CellAddr,
    pub histogram_bins: usize,
}

/// Single bin in a Monte Carlo output distribution histogram.
#[derive(Debug, Clone, PartialEq)]
pub struct HistogramBucket {
    pub bin_low: f64,
    pub bin_high: f64,
    pub count: usize,
    pub frequency: f64,
}

/// Summary statistics, percentiles, rank correlations, and histogram from a Monte Carlo simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct MonteCarloOutputReport {
    pub valid_trials: usize,
    pub mean: f64,
    pub std_dev: f64,
    pub min: f64,
    pub max: f64,
    pub p05: f64,
    pub p10: f64,
    pub p25: f64,
    pub median_p50: f64,
    pub p75: f64,
    pub p90: f64,
    pub p95: f64,
    pub cvar_bottom_05: f64,
    pub prob_negative: f64,
    pub input_rank_correlations: Vec<(String, f64)>,
    pub histogram: Vec<HistogramBucket>,
}

/// Approximates the standard normal inverse CDF (quantile function) using Acklam's rational approximation.
pub fn acklam_normal_quantile(p: f64) -> f64 {
    let q = p.clamp(1e-15, 1.0 - 1e-15);
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];

    let p_low = 0.02425;
    let p_high = 1.0 - p_low;

    if q < p_low {
        let r = (-2.0 * q.ln()).sqrt();
        (((((C[0] * r + C[1]) * r + C[2]) * r + C[3]) * r + C[4]) * r + C[5])
            / ((((D[0] * r + D[1]) * r + D[2]) * r + D[3]) * r + 1.0)
    } else if q <= p_high {
        let u = q - 0.5;
        let r = u * u;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * u
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let r = (-2.0 * (1.0 - q).ln()).sqrt();
        -(((((C[0] * r + C[1]) * r + C[2]) * r + C[3]) * r + C[4]) * r + C[5])
            / ((((D[0] * r + D[1]) * r + D[2]) * r + D[3]) * r + 1.0)
    }
}

fn inverse_cdf_sample(dist: &RandomDistribution, u: f64) -> f64 {
    let p = u.clamp(1e-15, 1.0 - 1e-15);
    match dist {
        RandomDistribution::Uniform { min, max } => min + p * (max - min),
        RandomDistribution::Normal { mean, std_dev } => {
            mean + std_dev.abs() * acklam_normal_quantile(p)
        }
        RandomDistribution::LogNormal { mu, sigma } => {
            (mu + sigma.abs() * acklam_normal_quantile(p)).exp()
        }
        RandomDistribution::Triangular { min, mode, max } => {
            let span = (max - min).max(1e-12);
            let fc = ((mode - min) / span).clamp(0.0, 1.0);
            if p < fc {
                min + (p * span * (mode - min).max(0.0)).sqrt()
            } else {
                max - ((1.0 - p) * span * (max - mode).max(0.0)).sqrt()
            }
        }
        RandomDistribution::Exponential { rate } => {
            let lam = rate.abs().max(1e-12);
            -(1.0 - p).ln() / lam
        }
        RandomDistribution::Pert {
            min,
            most_likely,
            max,
        } => {
            let mean = (min + 4.0 * most_likely + max) / 6.0;
            let sd = ((max - min).abs() / 6.0).max(1e-12);
            let z = acklam_normal_quantile(p);
            (mean + sd * z).clamp(min.min(*max), min.max(*max))
        }
        RandomDistribution::DiscreteWeighted(items) => {
            if items.is_empty() {
                return 0.0;
            }
            let tot_w: f64 = items.iter().map(|&(_, w)| w.max(0.0)).sum();
            if tot_w <= 1e-15 {
                return items[0].0;
            }
            let target = p * tot_w;
            let mut acc = 0.0;
            for &(val, w) in items {
                acc += w.max(0.0);
                if target <= acc {
                    return val;
                }
            }
            items.last().map(|x| x.0).unwrap_or(0.0)
        }
    }
}

/// Detects the dominant seasonal period of a time series via differenced autocorrelation.
pub fn detect_acf_seasonality(series: &[f64], max_period: usize) -> usize {
    let n = series.len();
    if n < 8 {
        return 0;
    }
    let nf = n as f64;
    let mean = series.iter().sum::<f64>() / nf;
    let mut diffs = Vec::with_capacity(n - 1);
    for i in 1..n {
        diffs.push(series[i] - series[i - 1]);
    }
    let d_mean = diffs.iter().sum::<f64>() / (diffs.len() as f64);
    let denom: f64 = diffs.iter().map(|&d| (d - d_mean).powi(2)).sum();
    if denom < 1e-14 {
        let _ = mean;
        return 0;
    }

    let upper_lag = max_period.min(n / 2);
    if upper_lag < 2 {
        return 0;
    }

    let mut best_lag = 0usize;
    let mut best_acf = 0.0;
    let critical = 1.96 / (diffs.len() as f64).sqrt();

    for lag in 2..=upper_lag {
        let mut num = 0.0;
        for t in lag..diffs.len() {
            num += (diffs[t] - d_mean) * (diffs[t - lag] - d_mean);
        }
        let acf = num / denom;
        if acf > critical && acf > best_acf + 0.04 {
            best_acf = acf;
            best_lag = lag;
        }
    }
    best_lag
}

fn run_holt_winters_pass(
    y: &[f64],
    m: usize,
    model: SeasonalModelKind,
    alpha: f64,
    beta: f64,
    gamma: f64,
    horizon: usize,
) -> (Vec<f64>, Vec<f64>, f64) {
    let n = y.len();
    if n == 0 {
        return (Vec::new(), vec![0.0; horizon], 0.0);
    }
    if n == 1 {
        return (vec![y[0]], vec![y[0]; horizon], 0.0);
    }

    if m < 2 || model == SeasonalModelKind::None || n < 2 * m {
        let mut level = y[0];
        let mut trend = y[1] - y[0];
        let mut fitted = Vec::with_capacity(n);
        fitted.push(y[0]);
        let mut sse = 0.0;

        for &yt in &y[1..] {
            let yhat = level + trend;
            fitted.push(yhat);
            let err = yt - yhat;
            sse += err * err;

            let prev_level = level;
            level = alpha * yt + (1.0 - alpha) * (prev_level + trend);
            trend = beta * (level - prev_level) + (1.0 - beta) * trend;
        }

        let mut fc = Vec::with_capacity(horizon);
        for h in 1..=horizon {
            fc.push(level + (h as f64) * trend);
        }
        let rmse = (sse / ((n - 1).max(1) as f64)).sqrt();
        return (fitted, fc, rmse);
    }

    let first_cycle_mean = y[..m].iter().sum::<f64>() / (m as f64);
    let second_cycle_mean = y[m..2 * m].iter().sum::<f64>() / (m as f64);
    let mut level = first_cycle_mean;
    let mut trend = (second_cycle_mean - first_cycle_mean) / (m as f64);

    let mut seasonals = vec![0.0; m];
    for i in 0..m {
        if model == SeasonalModelKind::Multiplicative && first_cycle_mean.abs() > 1e-12 {
            seasonals[i] = (y[i] / first_cycle_mean).max(0.05);
        } else {
            seasonals[i] = y[i] - first_cycle_mean;
        }
    }

    let mut fitted = Vec::with_capacity(n);
    let mut sse = 0.0;

    for (t, &yt) in y.iter().enumerate() {
        let s_idx = t % m;
        let s_prev = seasonals[s_idx];
        let yhat = if model == SeasonalModelKind::Multiplicative {
            (level + trend) * s_prev
        } else {
            level + trend + s_prev
        };
        fitted.push(yhat);
        if t >= m {
            let err = yt - yhat;
            sse += err * err;
        }

        let prev_level = level;
        if model == SeasonalModelKind::Multiplicative {
            let safe_s = if s_prev.abs() > 1e-9 { s_prev } else { 1.0 };
            level = alpha * (y[t] / safe_s) + (1.0 - alpha) * (prev_level + trend);
            trend = beta * (level - prev_level) + (1.0 - beta) * trend;
            let safe_l = if level.abs() > 1e-9 { level } else { 1.0 };
            seasonals[s_idx] = gamma * (y[t] / safe_l) + (1.0 - gamma) * s_prev;
        } else {
            level = alpha * (y[t] - s_prev) + (1.0 - alpha) * (prev_level + trend);
            trend = beta * (level - prev_level) + (1.0 - beta) * trend;
            seasonals[s_idx] = gamma * (y[t] - level) + (1.0 - gamma) * s_prev;
        }
    }

    let mut fc = Vec::with_capacity(horizon);
    for h in 1..=horizon {
        let s_idx = (n + h - 1) % m;
        let pred = if model == SeasonalModelKind::Multiplicative {
            (level + (h as f64) * trend) * seasonals[s_idx]
        } else {
            level + (h as f64) * trend + seasonals[s_idx]
        };
        fc.push(pred);
    }

    let denom = (n.saturating_sub(m)).max(1) as f64;
    let rmse = (sse / denom).sqrt();
    (fitted, fc, rmse)
}

/// Fits a Holt-Winters ETS model to a timeline and value series and computes future forecasts with confidence bounds.
pub fn compute_ets_forecast(
    timeline: &[f64],
    values: &[f64],
    options: EtsForecastOptions,
) -> Result<EtsForecastReport, EngineError> {
    if values.len() < 3 || timeline.len() != values.len() {
        return Err(EngineError::InvalidActionPayload(
            "ETS forecast requires matching timeline and values series of length >= 3".to_owned(),
        ));
    }
    if values.iter().any(|v| !v.is_finite()) || timeline.iter().any(|t| !t.is_finite()) {
        return Err(EngineError::InvalidActionPayload(
            "ETS forecast input series contains non-finite numbers".to_owned(),
        ));
    }

    let n = values.len();
    let step_x = if n >= 2 {
        (timeline[n - 1] - timeline[0]) / ((n - 1) as f64)
    } else {
        1.0
    };

    let detected_m = match options.seasonal_length_override {
        Some(0) => 0,
        Some(m) => m,
        None => detect_acf_seasonality(values, 24),
    };
    let eff_model = if detected_m < 2 {
        SeasonalModelKind::None
    } else if options.seasonal_model == SeasonalModelKind::Multiplicative
        && values.iter().any(|&v| v <= 0.0)
    {
        SeasonalModelKind::Additive
    } else {
        options.seasonal_model
    };

    let (best_a, best_b, best_g) = match (
        options.alpha_override,
        options.beta_override,
        options.gamma_override,
    ) {
        (Some(a), Some(b), Some(g)) => {
            (a.clamp(0.01, 0.99), b.clamp(0.0, 0.99), g.clamp(0.0, 0.99))
        }
        _ => {
            let grid_a = [0.15, 0.35, 0.55, 0.80];
            let grid_b = [0.02, 0.12, 0.30];
            let grid_g = if eff_model == SeasonalModelKind::None {
                vec![0.0]
            } else {
                vec![0.10, 0.30, 0.55]
            };

            let mut best = (0.35, 0.12, 0.20);
            let mut best_rmse = f64::INFINITY;
            for &a in &grid_a {
                let ca = options.alpha_override.unwrap_or(a);
                for &b in &grid_b {
                    let cb = options.beta_override.unwrap_or(b);
                    for &g in &grid_g {
                        let cg = options.gamma_override.unwrap_or(g);
                        let (_, _, rmse) =
                            run_holt_winters_pass(values, detected_m, eff_model, ca, cb, cg, 1);
                        if rmse < best_rmse {
                            best_rmse = rmse;
                            best = (ca, cb, cg);
                        }
                    }
                }
            }
            best
        }
    };

    let (fitted, fc_vals, rmse) = run_holt_winters_pass(
        values,
        detected_m,
        eff_model,
        best_a,
        best_b,
        best_g,
        options.horizon_periods,
    );

    let mut abs_sum = 0.0;
    let mut ape_sum = 0.0;
    let mut ape_cnt = 0usize;
    let mut smape_sum = 0.0;
    let mut smape_cnt = 0usize;

    for t in 1..n {
        let err = (values[t] - fitted[t]).abs();
        abs_sum += err;
        if values[t].abs() > 1e-12 {
            ape_sum += err / values[t].abs();
            ape_cnt += 1;
        }
        let denom = values[t].abs() + fitted[t].abs();
        if denom > 1e-12 {
            smape_sum += (2.0 * err) / denom;
            smape_cnt += 1;
        }
    }
    let mae = abs_sum / ((n - 1) as f64);
    let mape_pct = if ape_cnt > 0 {
        Some(100.0 * ape_sum / (ape_cnt as f64))
    } else {
        None
    };
    let smape_pct = if smape_cnt > 0 {
        Some(100.0 * smape_sum / (smape_cnt as f64))
    } else {
        None
    };

    let naive_lag = if detected_m >= 2 && n > detected_m {
        detected_m
    } else {
        1
    };
    let naive_mae: f64 = (naive_lag..n)
        .map(|t| (values[t] - values[t - naive_lag]).abs())
        .sum::<f64>()
        / ((n - naive_lag).max(1) as f64);
    let mase = if naive_mae > 1e-12 {
        Some(mae / naive_mae)
    } else {
        None
    };

    let conf = options.confidence_level.clamp(0.50, 0.9999);
    let tail_p = 0.5 + 0.5 * conf;
    let z = acklam_normal_quantile(tail_p);

    let last_x = timeline[n - 1];
    let mut forecasts = Vec::with_capacity(options.horizon_periods);
    for (idx, &pred) in fc_vals.iter().enumerate() {
        let h = (idx + 1) as f64;
        let var_mult = 1.0 + (h - 1.0) * (best_a * best_a + 0.5 * best_a * best_b * h);
        let half_width = z * rmse * var_mult.max(1.0).sqrt();
        forecasts.push(ForecastPoint {
            step_index: idx + 1,
            timeline_x: last_x + h * step_x,
            point_forecast: pred,
            lower_bound: pred - half_width,
            upper_bound: pred + half_width,
        });
    }

    let _ = PI;
    Ok(EtsForecastReport {
        detected_seasonality: detected_m,
        alpha: best_a,
        beta: best_b,
        gamma: best_g,
        rmse,
        mae,
        mape_pct,
        smape_pct,
        mase,
        fitted_historical: fitted,
        forecasts,
    })
}

fn spearman_rank_correlation(xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len();
    if n < 2 || n != ys.len() {
        return 0.0;
    }
    let rank_vec = |v: &[f64]| -> Vec<f64> {
        let mut idx: Vec<usize> = (0..n).collect();
        idx.sort_by(|&a, &b| v[a].partial_cmp(&v[b]).unwrap_or(std::cmp::Ordering::Equal));
        let mut ranks = vec![0.0; n];
        let mut i = 0usize;
        while i < n {
            let mut j = i + 1;
            while j < n && (v[idx[j]] - v[idx[i]]).abs() <= 1e-12 {
                j += 1;
            }
            let avg_rank = 0.5 * ((i + j - 1) as f64) + 1.0;
            for k in i..j {
                ranks[idx[k]] = avg_rank;
            }
            i = j;
        }
        ranks
    };
    let rx = rank_vec(xs);
    let ry = rank_vec(ys);
    let nf = n as f64;
    let mx = rx.iter().sum::<f64>() / nf;
    let my = ry.iter().sum::<f64>() / nf;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for i in 0..n {
        let a = rx[i] - mx;
        let b = ry[i] - my;
        num += a * b;
        dx2 += a * a;
        dy2 += b * b;
    }
    let denom = (dx2 * dy2).sqrt();
    if denom > 1e-15 {
        (num / denom).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Generates a new forecast worksheet with historical data, ETS forecast bounds, and a line chart.
pub fn build_forecast_sheet(
    eng: &mut WorkbookEngine,
    source_sheet: impl IntoSheetSelector,
    timeline_rect: CellRect,
    values_rect: CellRect,
    forecast_sheet_name: &str,
    options: EtsForecastOptions,
) -> Result<(SheetId, EtsForecastReport), EngineError> {
    let src_sid = source_sheet.resolve_sheet(eng)?;
    let sh = &eng.sheets_slice()[src_sid.0 as usize];

    let mut timeline = Vec::new();
    for r in timeline_rect.min_row..=timeline_rect.max_row {
        for c in timeline_rect.min_col..=timeline_rect.max_col {
            if let CellValue::Number(v) = sh.get_value(CellAddr { row: r, col: c }) {
                timeline.push(v);
            }
        }
    }
    let mut values = Vec::new();
    for r in values_rect.min_row..=values_rect.max_row {
        for c in values_rect.min_col..=values_rect.max_col {
            if let CellValue::Number(v) = sh.get_value(CellAddr { row: r, col: c }) {
                values.push(v);
            }
        }
    }

    let report = compute_ets_forecast(&timeline, &values, options)?;
    let dst_sid = eng.insert_sheet_at(eng.sheet_count(), forecast_sheet_name)?;

    let hdr_st = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#FFFFFF")
        .fill("#2F5597")
        .align_center();
    let num_st = Style::new()
        .font("Liberation Sans", 11.0)
        .num_fmt("#,##0.00");

    {
        let mut dst = eng.sheet_mut(dst_sid)?;
        dst.col_widths(&[("A:E", 17.0)])?
            .put_styled("A1", "Timeline", &hdr_st)?
            .put_styled("B1", "Historical", &hdr_st)?
            .put_styled("C1", "Forecast", &hdr_st)?
            .put_styled("D1", "Lower Confidence Bound", &hdr_st)?
            .put_styled("E1", "Upper Confidence Bound", &hdr_st)?;

        let n_hist = values.len();
        for i in 0..n_hist {
            let r = 2 + (i as u32);
            dst.put((r, 1), timeline[i])?
                .put_styled((r, 2), values[i], &num_st)?;
            if i + 1 == n_hist {
                dst.put_styled((r, 3), values[i], &num_st)?
                    .put_styled((r, 4), values[i], &num_st)?
                    .put_styled((r, 5), values[i], &num_st)?;
            }
        }

        for (k, fp) in report.forecasts.iter().enumerate() {
            let r = 2 + (n_hist as u32) + (k as u32);
            dst.put((r, 1), fp.timeline_x)?
                .put_styled((r, 3), fp.point_forecast, &num_st)?
                .put_styled((r, 4), fp.lower_bound, &num_st)?
                .put_styled((r, 5), fp.upper_bound, &num_st)?;
        }
    }

    let total_r = 1 + (values.len() as u32) + (report.forecasts.len() as u32);
    let chart = ChartSpec {
        id: format!("forecast_chart_{}", dst_sid.0),
        title: Some(format!("{} Forecast", forecast_sheet_name)),
        kind: ChartKind::Line,
        anchor_sheet: dst_sid,
        anchor_rect: CellRect {
            min_row: 2,
            min_col: 7,
            max_row: 18,
            max_col: 14,
        },
        width_px: 560.0,
        height_px: 340.0,
        x_axis: ChartAxisSpec::default(),
        y_axis: ChartAxisSpec::default(),
        legend: LegendPlacement::Bottom,
        series: vec![
            ChartSeriesSpec {
                name: "Historical".to_owned(),
                categories_range: Some((
                    dst_sid,
                    CellRect {
                        min_row: 2,
                        min_col: 1,
                        max_row: total_r,
                        max_col: 1,
                    },
                )),
                values_range: (
                    dst_sid,
                    CellRect {
                        min_row: 2,
                        min_col: 2,
                        max_row: total_r,
                        max_col: 2,
                    },
                ),
                x_values_range: None,
                color: None,
                show_data_labels: false,
                trendline: None,
            },
            ChartSeriesSpec {
                name: "Forecast".to_owned(),
                categories_range: None,
                values_range: (
                    dst_sid,
                    CellRect {
                        min_row: 2,
                        min_col: 3,
                        max_row: total_r,
                        max_col: 3,
                    },
                ),
                x_values_range: None,
                color: None,
                show_data_labels: false,
                trendline: None,
            },
        ],
    };
    let _ = eng.upsert_chart(chart);

    Ok((dst_sid, report))
}

/// Runs a checkpointed Monte Carlo simulation across workbook inputs and restores the original workbook state afterward.
pub fn run_monte_carlo_simulation(
    eng: &mut WorkbookEngine,
    config: &MonteCarloConfig,
) -> Result<MonteCarloOutputReport, EngineError> {
    let trials = config.trials;
    if trials < 4 || config.inputs.is_empty() {
        return Err(EngineError::InvalidActionPayload(
            "Monte Carlo simulation requires >= 4 trials and >= 1 random input variable".to_owned(),
        ));
    }

    let k_vars = config.inputs.len();
    let mut rng = Pcg64Rng::from_seed(config.seed);

    let mut sample_matrix: Vec<Vec<f64>> = vec![vec![0.0; trials]; k_vars];
    match config.method {
        SamplingMethod::SimpleRandom => {
            for (row, input) in sample_matrix.iter_mut().zip(&config.inputs) {
                for slot in row.iter_mut() {
                    let u = rng.next_f64_open01();
                    *slot = inverse_cdf_sample(&input.distribution, u);
                }
            }
        }
        SamplingMethod::LatinHypercube => {
            let inv_n = 1.0 / (trials as f64);
            for (row, input) in sample_matrix.iter_mut().zip(&config.inputs) {
                let mut strata: Vec<f64> = (0..trials)
                    .map(|i| ((i as f64) + rng.next_f64_open01()) * inv_n)
                    .collect();
                rng.shuffle_slice(&mut strata);
                for (slot, u) in row.iter_mut().zip(strata) {
                    *slot = inverse_cdf_sample(&input.distribution, u);
                }
            }
        }
    }

    let cp = eng.capture_checkpoint();
    let mut outputs: Vec<f64> = Vec::with_capacity(trials);
    let mut valid_inputs: Vec<Vec<f64>> = vec![Vec::with_capacity(trials); k_vars];

    for t in 0..trials {
        let mut roots = Vec::with_capacity(k_vars);
        for (row, var) in sample_matrix.iter().zip(&config.inputs) {
            let val = row[t];
            eng.set_cell_value_raw(var.sheet, var.addr, CellValue::Number(val));
            roots.push(var.addr.pack(var.sheet));
        }
        eng.recalc_from(&roots);

        if let CellValue::Number(out_v) =
            eng.sheets_slice()[config.output_sheet.0 as usize].get_value(config.output_addr)
        {
            if out_v.is_finite() {
                outputs.push(out_v);
                for (vi, row) in valid_inputs.iter_mut().zip(&sample_matrix) {
                    vi.push(row[t]);
                }
            }
        }
    }

    eng.restore_checkpoint(cp);

    if outputs.is_empty() {
        return Err(EngineError::InvalidActionPayload(
            "Monte Carlo output cell produced zero finite numeric observations".to_owned(),
        ));
    }

    let mut correlations: Vec<(String, f64)> = config
        .inputs
        .iter()
        .enumerate()
        .map(|(j, var)| {
            let rho = spearman_rank_correlation(&valid_inputs[j], &outputs);
            (var.name.clone(), rho)
        })
        .collect();
    correlations.sort_by(|a, b| {
        b.1.abs()
            .partial_cmp(&a.1.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut sorted = outputs;
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let m = sorted.len();
    let mf = m as f64;
    let mean = sorted.iter().sum::<f64>() / mf;
    let var_s = if m > 1 {
        sorted.iter().map(|&x| (x - mean).powi(2)).sum::<f64>() / ((m - 1) as f64)
    } else {
        0.0
    };
    let std_dev = var_s.sqrt();
    let min_v = sorted[0];
    let max_v = sorted[m - 1];

    let pct = |q: f64| -> f64 {
        let pos = q.clamp(0.0, 1.0) * ((m - 1) as f64);
        let lo = pos.floor() as usize;
        let hi = pos.ceil() as usize;
        let f = pos - (lo as f64);
        sorted[lo] * (1.0 - f) + sorted[hi] * f
    };

    let tail_cnt = ((0.05 * mf).ceil() as usize).clamp(1, m);
    let cvar_05 = sorted[..tail_cnt].iter().sum::<f64>() / (tail_cnt as f64);
    let neg_cnt = sorted.iter().filter(|&&x| x < 0.0).count();
    let prob_negative = (neg_cnt as f64) / mf;

    let n_bins = config.histogram_bins.clamp(4, 64);
    let mut histogram = Vec::with_capacity(n_bins);
    let span = (max_v - min_v).max(1e-12);
    let bin_w = span / (n_bins as f64);
    let mut counts = vec![0usize; n_bins];
    for &v in &sorted {
        let idx = (((v - min_v) / bin_w).floor() as usize).min(n_bins - 1);
        counts[idx] += 1;
    }
    for (b, &cnt) in counts.iter().enumerate() {
        let lo = min_v + (b as f64) * bin_w;
        let hi = if b + 1 == n_bins { max_v } else { lo + bin_w };
        histogram.push(HistogramBucket {
            bin_low: lo,
            bin_high: hi,
            count: cnt,
            frequency: (cnt as f64) / mf,
        });
    }

    let _ = (0u32, 0u16).resolve_addr();
    Ok(MonteCarloOutputReport {
        valid_trials: m,
        mean,
        std_dev,
        min: min_v,
        max: max_v,
        p05: pct(0.05),
        p10: pct(0.10),
        p25: pct(0.25),
        median_p50: pct(0.50),
        p75: pct(0.75),
        p90: pct(0.90),
        p95: pct(0.95),
        cvar_bottom_05: cvar_05,
        prob_negative,
        input_rank_correlations: correlations,
        histogram,
    })
}
