use super::*;

// ============================================================================
// 6. STL (Seasonal-Trend Decomposition using Loess, Cleveland et al. 1990)
// ============================================================================

/// Configuration for STL (Seasonal-Trend decomposition using Loess).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StlConfig {
    /// Seasonal cycle length `n_p >= 2` (e.g., 12 for monthly, 4 for quarterly, 7 for daily).
    pub period: usize,
    /// Odd smoothing window `n_s >= 7` for cycle-subseries Loess.
    pub seasonal_window: usize,
    /// Odd smoothing window `n_t` for trend Loess (`None` uses Cleveland's default formula).
    pub trend_window: Option<usize>,
    /// Odd smoothing window `n_l` for low-pass Loess (`None` uses `next_odd(period)`).
    pub low_pass_window: Option<usize>,
    /// Local polynomial degree for seasonal smoothing (`0`, `1`, or `2`).
    pub seasonal_degree: usize,
    /// Local polynomial degree for trend smoothing (`0`, `1`, or `2`).
    pub trend_degree: usize,
    /// Local polynomial degree for low-pass smoothing (`0`, `1`, or `2`).
    pub low_pass_degree: usize,
    /// Number of inner loop passes (typically `2` without robustness or `1` with robustness).
    pub inner_loops: usize,
    /// Number of outer robustness passes (`0` for non-robust, `1..=15` for bisquare robust).
    pub outer_loops: usize,
    /// Jump step for seasonal Loess interpolation (`>= 1`).
    pub seasonal_jump: usize,
    /// Jump step for trend Loess interpolation (`>= 1`).
    pub trend_jump: usize,
    /// Jump step for low-pass Loess interpolation (`>= 1`).
    pub low_pass_jump: usize,
}

impl StlConfig {
    /// Standard Cleveland et al. (1990) default configuration for a given seasonal `period`.
    pub fn new(period: usize) -> Self {
        Self {
            period,
            seasonal_window: 7,
            trend_window: None,
            low_pass_window: None,
            seasonal_degree: 1,
            trend_degree: 1,
            low_pass_degree: 1,
            inner_loops: 2,
            outer_loops: 1,
            seasonal_jump: 1,
            trend_jump: 1,
            low_pass_jump: 1,
        }
    }

    /// Enables strong bisquare robustness iterations suitable for series with outliers.
    pub fn robust(period: usize) -> Self {
        Self {
            inner_loops: 1,
            outer_loops: 10,
            ..Self::new(period)
        }
    }
}

/// Output of STL seasonal-trend decomposition `y_t = trend_t + seasonal_t + remainder_t`.
#[derive(Debug, Clone, PartialEq)]
pub struct StlDecomposition {
    pub period: usize,
    pub trend: Vec<f64>,
    pub seasonal: Vec<f64>,
    pub remainder: Vec<f64>,
    pub robustness_weights: Vec<f64>,
}

#[inline]
pub(super) fn next_odd(x: usize) -> usize {
    if x % 2 == 0 {
        x + 1
    } else {
        x
    }
}

/// Tricube kernel `W(u) = (1 - u^3)^3` for `0 <= u < 1`, else `0`.
#[inline]
pub(super) fn tricube_weight(u: f64) -> f64 {
    if u >= 1.0 {
        0.0
    } else if u <= 0.0 {
        1.0
    } else {
        let t = 1.0 - u * u * u;
        t * t * t
    }
}

/// Evaluates weighted local polynomial regression (degree 0, 1, or 2) at target coordinate `x_eval`
/// using the `q` nearest observations in `y` (indexed `0..n`) with robustness weights `rw`.
pub(super) fn loess_eval_point(y: &[f64], rw: &[f64], x_eval: f64, q: usize, degree: usize) -> f64 {
    let n = y.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return y[0];
    }

    // Determine contiguous index window [left..=right] of the min(q, n) nearest grid points
    let (left, right, max_dist) = if q >= n {
        let d_left = (x_eval - 0.0).abs();
        let d_right = (x_eval - ((n - 1) as f64)).abs();
        let mut h = d_left.max(d_right);
        if q > n {
            h += (q - n) as f64;
        }
        (0usize, n - 1, h.max(1e-9))
    } else {
        let center = x_eval.round().clamp(0.0, (n - 1) as f64) as usize;
        let half = q / 2;
        let mut l = center.saturating_sub(half);
        let mut r = l + q - 1;
        if r >= n {
            r = n - 1;
            l = r + 1 - q;
        }
        // Shift window to center as closely as possible around x_eval
        while l > 0 && (x_eval - ((l - 1) as f64)).abs() < (((r as f64) - x_eval).abs()) {
            l -= 1;
            r -= 1;
        }
        while r + 1 < n && (((r + 1) as f64) - x_eval).abs() < (x_eval - (l as f64)).abs() {
            l += 1;
            r += 1;
        }
        let d_max = (x_eval - (l as f64)).abs().max(((r as f64) - x_eval).abs());
        // Include tiny margin so boundary points have strictly positive weight when q == 1
        (l, r, (d_max * (1.0 + 1e-6)).max(1.0))
    };

    // Degree 0: weighted mean
    if degree == 0 {
        let mut w_sum = 0.0;
        let mut wy_sum = 0.0;
        for i in left..=right {
            let u = ((i as f64) - x_eval).abs() / max_dist;
            let w = tricube_weight(u) * rw[i];
            w_sum += w;
            wy_sum += w * y[i];
        }
        return if w_sum > EPS {
            wy_sum / w_sum
        } else {
            let idx = x_eval.round().clamp(0.0, (n - 1) as f64) as usize;
            y[idx]
        };
    }

    // Degree 1: local weighted linear regression centered at x_eval (so intercept = fitted value)
    if degree == 1 {
        let mut s0 = 0.0;
        let mut s1 = 0.0;
        let mut s2 = 0.0;
        let mut t0 = 0.0;
        let mut t1 = 0.0;
        for i in left..=right {
            let dx = (i as f64) - x_eval;
            let u = dx.abs() / max_dist;
            let w = tricube_weight(u) * rw[i];
            if w <= 0.0 {
                continue;
            }
            s0 += w;
            s1 += w * dx;
            s2 += w * dx * dx;
            t0 += w * y[i];
            t1 += w * dx * y[i];
        }
        if s0 <= EPS {
            let idx = x_eval.round().clamp(0.0, (n - 1) as f64) as usize;
            return y[idx];
        }
        let det = s0 * s2 - s1 * s1;
        if det.abs() <= 1e-12 * s0 * s2.max(1.0) {
            return t0 / s0;
        }
        return (s2 * t0 - s1 * t1) / det;
    }

    // Degree 2: local weighted quadratic regression centered at x_eval
    let mut s = [0.0; 5]; // sum w * dx^k for k=0..4
    let mut t = [0.0; 3]; // sum w * dx^k * y for k=0..2
    for i in left..=right {
        let dx = (i as f64) - x_eval;
        let u = dx.abs() / max_dist;
        let w = tricube_weight(u) * rw[i];
        if w <= 0.0 {
            continue;
        }
        let dx2 = dx * dx;
        s[0] += w;
        s[1] += w * dx;
        s[2] += w * dx2;
        s[3] += w * dx2 * dx;
        s[4] += w * dx2 * dx2;
        t[0] += w * y[i];
        t[1] += w * dx * y[i];
        t[2] += w * dx2 * y[i];
    }
    if s[0] <= EPS {
        let idx = x_eval.round().clamp(0.0, (n - 1) as f64) as usize;
        return y[idx];
    }
    let mut mat = Matrix2D::zeros(3, 3);
    for r in 0..3 {
        for c in 0..3 {
            mat.set(r, c, s[r + c]);
        }
    }
    if let Ok(beta) = mat.solve_vec(&t) {
        if beta[0].is_finite() {
            return beta[0];
        }
    }
    // Fallback to degree 1 if quadratic design is rank-deficient
    loess_eval_point(y, rw, x_eval, q, 1)
}

/// Smooths a 1D series via Loess with optional jump-step linear interpolation.
pub(super) fn loess_smooth_series(
    y: &[f64],
    rw: &[f64],
    window: usize,
    degree: usize,
    jump: usize,
) -> Vec<f64> {
    let n = y.len();
    if n == 0 {
        return Vec::new();
    }
    let step = jump.max(1).min(n);
    let mut out = vec![0.0; n];
    if step == 1 {
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = loess_eval_point(y, rw, i as f64, window, degree);
        }
        return out;
    }

    let mut anchors = Vec::new();
    let mut idx = 0;
    while idx < n {
        anchors.push(idx);
        idx += step;
    }
    if *anchors.last().unwrap_or(&0) != n - 1 {
        anchors.push(n - 1);
    }

    for &a in &anchors {
        out[a] = loess_eval_point(y, rw, a as f64, window, degree);
    }
    for pair in anchors.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if b > a + 1 {
            let span = (b - a) as f64;
            let va = out[a];
            let vb = out[b];
            for (offset, slot) in out[(a + 1)..b].iter_mut().enumerate() {
                let frac = ((offset + 1) as f64) / span;
                *slot = va + frac * (vb - va);
            }
        }
    }
    out
}

/// Simple causal moving average of width `w`, producing `len - w + 1` elements.
pub(super) fn moving_average_valid(x: &[f64], w: usize) -> Vec<f64> {
    let n = x.len();
    if w == 0 || n < w {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(n - w + 1);
    let mut acc: f64 = x[..w].iter().sum();
    let inv_w = 1.0 / (w as f64);
    out.push(acc * inv_w);
    for i in w..n {
        acc += x[i] - x[i - w];
        out.push(acc * inv_w);
    }
    out
}

/// Performs STL (Seasonal-Trend decomposition using Loess) per Cleveland et al. (1990).
pub fn stl_decompose(series: &[f64], config: &StlConfig) -> Result<StlDecomposition, CalcError> {
    let n_p = config.period;
    if n_p < 2 {
        return Err(CalcError::Num);
    }
    validate_finite_series(series, 2 * n_p)?;
    let n = series.len();

    let n_s = next_odd(config.seasonal_window.max(7));
    let n_l = next_odd(config.low_pass_window.unwrap_or(n_p).max(3));
    let n_t = next_odd(
        config
            .trend_window
            .unwrap_or_else(|| {
                let denom = (1.0 - 1.5 / (n_s as f64)).max(0.1);
                ((1.5 * (n_p as f64)) / denom).ceil() as usize
            })
            .max(3),
    );

    let s_deg = config.seasonal_degree.min(2);
    let t_deg = config.trend_degree.min(2);
    let l_deg = config.low_pass_degree.min(2);
    let inner_loops = config.inner_loops.max(1);
    let outer_loops = config.outer_loops;

    let mut trend = vec![0.0; n];
    let mut seasonal = vec![0.0; n];
    let mut rw = vec![1.0; n];
    let ones_lp = vec![1.0; n];

    // Pre-allocate extended cycle-subseries buffer (length n + 2 * n_p)
    let mut c_ext = vec![0.0; n + 2 * n_p];

    for outer in 0..=outer_loops {
        for _inner in 0..inner_loops {
            // Step 1: Detrending
            let detrended: Vec<f64> = series
                .iter()
                .zip(trend.iter())
                .map(|(&y, &t)| y - t)
                .collect();

            // Step 2: Cycle-subseries Loess smoothing with 1-cycle boundary extrapolation
            for phase in 0..n_p {
                let mut sub_y = Vec::new();
                let mut sub_rw = Vec::new();
                let mut t = phase;
                while t < n {
                    sub_y.push(detrended[t]);
                    sub_rw.push(rw[t]);
                    t += n_p;
                }
                let k = sub_y.len();
                // Extrapolated point at index -1 -> c_ext[phase]
                c_ext[phase] = loess_eval_point(&sub_y, &sub_rw, -1.0, n_s, s_deg);
                // Interior smoothed points -> c_ext[n_p + phase + j * n_p]
                let smoothed =
                    loess_smooth_series(&sub_y, &sub_rw, n_s, s_deg, config.seasonal_jump);
                for (j, &val) in smoothed.iter().enumerate() {
                    c_ext[n_p + phase + j * n_p] = val;
                }
                // Extrapolated point at index k -> c_ext[n_p + phase + k * n_p]
                let end_pos = n_p + phase + k * n_p;
                if end_pos < c_ext.len() {
                    c_ext[end_pos] = loess_eval_point(&sub_y, &sub_rw, k as f64, n_s, s_deg);
                }
            }

            // Step 3: Low-pass filter on C: MA(n_p) -> MA(n_p) -> MA(3) -> Loess(n_l)
            // Length transitions: (n + 2*n_p) -> (n + n_p + 1) -> (n + 2) -> n
            let ma1 = moving_average_valid(&c_ext, n_p);
            let ma2 = moving_average_valid(&ma1, n_p);
            let ma3 = moving_average_valid(&ma2, 3);
            let low_pass = loess_smooth_series(&ma3, &ones_lp, n_l, l_deg, config.low_pass_jump);

            // Step 4: Detrend smoothed cycle-subseries to obtain seasonal component
            for i in 0..n {
                seasonal[i] = c_ext[n_p + i] - low_pass[i];
            }

            // Step 5: Deseasonalizing
            let deseasonalized: Vec<f64> = series
                .iter()
                .zip(seasonal.iter())
                .map(|(&y, &s)| y - s)
                .collect();

            // Step 6: Trend smoothing via Loess with robustness weights
            trend = loess_smooth_series(&deseasonalized, &rw, n_t, t_deg, config.trend_jump);
        }

        // Outer robustness update (skipped after the final pass)
        if outer < outer_loops {
            let abs_rem: Vec<f64> = (0..n)
                .map(|i| (series[i] - trend[i] - seasonal[i]).abs())
                .collect();
            let h = 6.0 * median_slice(&abs_rem);
            if h <= EPS {
                rw.fill(1.0);
            } else {
                for i in 0..n {
                    let u = abs_rem[i] / h;
                    rw[i] = if u >= 1.0 {
                        0.0
                    } else {
                        let t = 1.0 - u * u;
                        t * t
                    };
                }
            }
        }
    }

    let remainder: Vec<f64> = (0..n).map(|i| series[i] - trend[i] - seasonal[i]).collect();

    Ok(StlDecomposition {
        period: n_p,
        trend,
        seasonal,
        remainder,
        robustness_weights: rw,
    })
}

/// Computes Wang-Smith-Hyndman `(trend_strength, seasonal_strength)` in `[0, 1]`
/// from an STL decomposition.
pub fn stl_strength_metrics(decomp: &StlDecomposition) -> (f64, f64) {
    let n = decomp.remainder.len();
    if n < 2 {
        return (0.0, 0.0);
    }
    let (_, var_r) = mean_and_pop_variance(&decomp.remainder);
    let tr: Vec<f64> = decomp
        .trend
        .iter()
        .zip(decomp.remainder.iter())
        .map(|(&t, &r)| t + r)
        .collect();
    let sr: Vec<f64> = decomp
        .seasonal
        .iter()
        .zip(decomp.remainder.iter())
        .map(|(&s, &r)| s + r)
        .collect();
    let (_, var_tr) = mean_and_pop_variance(&tr);
    let (_, var_sr) = mean_and_pop_variance(&sr);
    let f_t = if var_tr <= EPS {
        0.0
    } else {
        (1.0 - var_r / var_tr).clamp(0.0, 1.0)
    };
    let f_s = if var_sr <= EPS {
        0.0
    } else {
        (1.0 - var_r / var_sr).clamp(0.0, 1.0)
    };
    (f_t, f_s)
}

// ============================================================================
// 7. General Multi-Dimensional Kalman Filter & RTS Backward Smoother
// ============================================================================

pub(super) fn mat_add(a: &Matrix2D, b: &Matrix2D) -> Result<Matrix2D, CalcError> {
    if a.rows != b.rows || a.cols != b.cols {
        return Err(CalcError::Value);
    }
    let data: Vec<f64> = a
        .data
        .iter()
        .zip(b.data.iter())
        .map(|(&x, &y)| x + y)
        .collect();
    Ok(Matrix2D {
        rows: a.rows,
        cols: a.cols,
        data,
    })
}

pub(super) fn mat_sub(a: &Matrix2D, b: &Matrix2D) -> Result<Matrix2D, CalcError> {
    if a.rows != b.rows || a.cols != b.cols {
        return Err(CalcError::Value);
    }
    let data: Vec<f64> = a
        .data
        .iter()
        .zip(b.data.iter())
        .map(|(&x, &y)| x - y)
        .collect();
    Ok(Matrix2D {
        rows: a.rows,
        cols: a.cols,
        data,
    })
}

pub(super) fn mat_vec_mul(a: &Matrix2D, v: &[f64]) -> Result<Vec<f64>, CalcError> {
    if a.cols != v.len() {
        return Err(CalcError::Value);
    }
    let mut out = vec![0.0; a.rows];
    for (r, out_r) in out.iter_mut().enumerate() {
        let mut acc = 0.0;
        let row_off = r * a.cols;
        for (c, &vc) in v.iter().enumerate() {
            acc += a.data[row_off + c] * vc;
        }
        *out_r = acc;
    }
    Ok(out)
}

pub(super) fn mat_symmetrize(a: &Matrix2D) -> Matrix2D {
    let n = a.rows.min(a.cols);
    let mut out = a.clone();
    for i in 0..n {
        for j in (i + 1)..n {
            let avg = 0.5 * (a.get(i, j) + a.get(j, i));
            out.set(i, j, avg);
            out.set(j, i, avg);
        }
    }
    out
}

/// Cholesky lower-triangular factor `L` such that `A = L * L^T` for symmetric positive-definite `A`.
pub(super) fn cholesky_lower(a: &Matrix2D) -> Result<Matrix2D, CalcError> {
    if a.rows != a.cols || a.rows == 0 {
        return Err(CalcError::Value);
    }
    let n = a.rows;
    let mut l = Matrix2D::zeros(n, n);
    for i in 0..n {
        for j in 0..=i {
            let mut sum = a.get(i, j);
            for k in 0..j {
                sum -= l.get(i, k) * l.get(j, k);
            }
            if i == j {
                if sum <= EPS {
                    return Err(CalcError::Num);
                }
                l.set(i, j, sum.sqrt());
            } else {
                l.set(i, j, sum / l.get(j, j));
            }
        }
    }
    Ok(l)
}

/// Computes `(inverse(A), ln(det(A)))` for a symmetric positive-definite matrix `A`,
/// using Cholesky when well-conditioned and falling back to pivoted LU if near-singular.
pub(super) fn spd_inverse_and_logdet(a: &Matrix2D) -> Result<(Matrix2D, f64), CalcError> {
    let n = a.rows;
    if n == 0 || n != a.cols {
        return Err(CalcError::Value);
    }
    if let Ok(l) = cholesky_lower(a) {
        let mut log_det = 0.0;
        for i in 0..n {
            log_det += 2.0 * l.get(i, i).ln();
        }
        // Invert L * L^T column by column
        let mut inv = Matrix2D::zeros(n, n);
        for col in 0..n {
            // Forward solve L * y = e_col
            let mut y = vec![0.0; n];
            for i in col..n {
                let mut sum = if i == col { 1.0 } else { 0.0 };
                for (k, &yk) in y.iter().enumerate().take(i).skip(col) {
                    sum -= l.get(i, k) * yk;
                }
                y[i] = sum / l.get(i, i);
            }
            // Backward solve L^T * x = y
            let mut x = vec![0.0; n];
            for i in (0..n).rev() {
                let mut sum = y[i];
                for (k, &xk) in x.iter().enumerate().skip(i + 1) {
                    sum -= l.get(k, i) * xk;
                }
                x[i] = sum / l.get(i, i);
            }
            for (r, &xr) in x.iter().enumerate() {
                inv.set(r, col, xr);
            }
        }
        return Ok((mat_symmetrize(&inv), log_det));
    }

    // Fallback: pivoted LU with tiny jitter
    let mut reg = a.clone();
    for i in 0..n {
        let d = reg.get(i, i);
        reg.set(i, i, d + 1e-12);
    }
    let det = reg.determinant()?;
    if det.abs() <= 1e-300 {
        return Err(CalcError::Num);
    }
    let mut inv = Matrix2D::zeros(n, n);
    for col in 0..n {
        let mut e = vec![0.0; n];
        e[col] = 1.0;
        let x = reg.solve_vec(&e)?;
        for (r, &xr) in x.iter().enumerate() {
            inv.set(r, col, xr);
        }
    }
    Ok((inv, det.abs().ln()))
}

/// Solves `A * X = B` for matrix `X` using pivoted LU on each column of `B`.
pub(super) fn mat_solve_right(a: &Matrix2D, b: &Matrix2D) -> Result<Matrix2D, CalcError> {
    if a.rows != a.cols || a.rows != b.rows {
        return Err(CalcError::Value);
    }
    let n = a.rows;
    let m = b.cols;
    let mut out = Matrix2D::zeros(n, m);
    for col in 0..m {
        let mut rhs = vec![0.0; n];
        for (r, slot) in rhs.iter_mut().enumerate() {
            *slot = b.get(r, col);
        }
        let sol = a.solve_vec(&rhs)?;
        for (r, &sr) in sol.iter().enumerate() {
            out.set(r, col, sr);
        }
    }
    Ok(out)
}

/// General linear-Gaussian state-space model:
/// - State transition: `x_t = F * x_{t-1} + B * u_t + w_t`, `w_t ~ N(0, Q)`
/// - Observation: `y_t = H * x_t + D * u_t + v_t`, `v_t ~ N(0, R)`
#[derive(Debug, Clone, PartialEq)]
pub struct KalmanFilter {
    pub state_dim: usize,
    pub obs_dim: usize,
    pub f: Matrix2D,
    pub h: Matrix2D,
    pub q: Matrix2D,
    pub r: Matrix2D,
    pub b: Option<Matrix2D>,
    pub d: Option<Matrix2D>,
    pub x0: Vec<f64>,
    pub p0: Matrix2D,
}

/// Per-time-step diagnostics produced by the forward Kalman filter.
#[derive(Debug, Clone, PartialEq)]
pub struct KalmanStepOutput {
    pub x_pred: Vec<f64>,
    pub p_pred: Matrix2D,
    pub x_filt: Vec<f64>,
    pub p_filt: Matrix2D,
    pub innovation: Vec<f64>,
    pub innovation_cov: Matrix2D,
    pub kalman_gain: Matrix2D,
    pub step_log_likelihood: f64,
    pub observed_dims: usize,
}

/// Complete forward Kalman filter output across `T` time steps.
#[derive(Debug, Clone, PartialEq)]
pub struct KalmanFilterResult {
    pub steps: Vec<KalmanStepOutput>,
    pub log_likelihood: f64,
    pub n_observed_scalars: usize,
}

/// Backward Rauch-Tung-Striebel (RTS) smoother output across `T` time steps.
#[derive(Debug, Clone, PartialEq)]
pub struct RtsSmootherResult {
    pub x_smooth: Vec<Vec<f64>>,
    pub p_smooth: Vec<Matrix2D>,
    pub smoother_gains: Vec<Matrix2D>,
    /// Lag-one cross-covariance `Cov(x_t, x_{t-1} | y_{1:T})` for `t = 1..T` (length `T - 1`).
    pub lag_one_cov: Vec<Matrix2D>,
}

/// Multi-step state and observation forecast from a Kalman filter state.
#[derive(Debug, Clone, PartialEq)]
pub struct KalmanForecastResult {
    pub state_mean: Vec<Vec<f64>>,
    pub state_cov: Vec<Matrix2D>,
    pub obs_mean: Vec<Vec<f64>>,
    pub obs_cov: Vec<Matrix2D>,
}

impl KalmanFilter {
    /// Constructs and validates a general multi-dimensional state-space Kalman filter.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        f: Matrix2D,
        h: Matrix2D,
        q: Matrix2D,
        r: Matrix2D,
        x0: Vec<f64>,
        p0: Matrix2D,
    ) -> Result<Self, CalcError> {
        let n = f.rows;
        let m = h.rows;
        if n == 0
            || m == 0
            || f.cols != n
            || h.cols != n
            || q.rows != n
            || q.cols != n
            || r.rows != m
            || r.cols != m
            || x0.len() != n
            || p0.rows != n
            || p0.cols != n
        {
            return Err(CalcError::Value);
        }
        Ok(Self {
            state_dim: n,
            obs_dim: m,
            f,
            h,
            q,
            r,
            b: None,
            d: None,
            x0,
            p0,
        })
    }

    /// Attaches optional control matrices `B` (`n x k`) and `D` (`m x k`).
    pub fn with_controls(
        mut self,
        b: Option<Matrix2D>,
        d: Option<Matrix2D>,
    ) -> Result<Self, CalcError> {
        if let Some(ref bm) = b {
            if bm.rows != self.state_dim {
                return Err(CalcError::Value);
            }
        }
        if let Some(ref dm) = d {
            if dm.rows != self.obs_dim {
                return Err(CalcError::Value);
            }
        }
        if let (Some(ref bm), Some(ref dm)) = (&b, &d) {
            if bm.cols != dm.cols {
                return Err(CalcError::Value);
            }
        }
        self.b = b;
        self.d = d;
        Ok(self)
    }

    /// Canonical 1D local-level (random-walk-plus-noise) state-space model.
    pub fn local_level(
        process_var: f64,
        obs_var: f64,
        x0: f64,
        p0: f64,
    ) -> Result<Self, CalcError> {
        if process_var < 0.0 || obs_var <= 0.0 || p0 < 0.0 {
            return Err(CalcError::Num);
        }
        Self::new(
            Matrix2D {
                rows: 1,
                cols: 1,
                data: vec![1.0],
            },
            Matrix2D {
                rows: 1,
                cols: 1,
                data: vec![1.0],
            },
            Matrix2D {
                rows: 1,
                cols: 1,
                data: vec![process_var],
            },
            Matrix2D {
                rows: 1,
                cols: 1,
                data: vec![obs_var],
            },
            vec![x0],
            Matrix2D {
                rows: 1,
                cols: 1,
                data: vec![p0],
            },
        )
    }

    /// Canonical 2D local-linear-trend (level + slope) structural time-series model.
    pub fn local_linear_trend(
        level_var: f64,
        slope_var: f64,
        obs_var: f64,
        init_level: f64,
        init_slope: f64,
        init_var: f64,
    ) -> Result<Self, CalcError> {
        if level_var < 0.0 || slope_var < 0.0 || obs_var <= 0.0 || init_var < 0.0 {
            return Err(CalcError::Num);
        }
        Self::new(
            Matrix2D {
                rows: 2,
                cols: 2,
                data: vec![1.0, 1.0, 0.0, 1.0],
            },
            Matrix2D {
                rows: 1,
                cols: 2,
                data: vec![1.0, 0.0],
            },
            Matrix2D {
                rows: 2,
                cols: 2,
                data: vec![level_var, 0.0, 0.0, slope_var],
            },
            Matrix2D {
                rows: 1,
                cols: 1,
                data: vec![obs_var],
            },
            vec![init_level, init_slope],
            Matrix2D {
                rows: 2,
                cols: 2,
                data: vec![init_var, 0.0, 0.0, init_var],
            },
        )
    }

    /// Runs the forward Kalman filter over `observations` (where `None` or `NaN` entries denote
    /// missing observations) with optional control vectors `controls`.
    /// Uses the Joseph-form covariance update for numerical symmetry and positive-definiteness.
    pub fn filter(
        &self,
        observations: &[Option<Vec<f64>>],
        controls: Option<&[Vec<f64>]>,
    ) -> Result<KalmanFilterResult, CalcError> {
        if observations.is_empty() {
            return Err(CalcError::Num);
        }
        if let Some(ctrls) = controls {
            if ctrls.len() != observations.len() {
                return Err(CalcError::Value);
            }
        }

        let n = self.state_dim;
        let f_t = self.f.transpose();
        let eye_n = Matrix2D::identity(n);

        let mut x_prev = self.x0.clone();
        let mut p_prev = self.p0.clone();
        let mut steps = Vec::with_capacity(observations.len());
        let mut total_ll = 0.0;
        let mut total_obs_scalars = 0usize;

        for (t, obs_opt) in observations.iter().enumerate() {
            // Predict: x_{t|t-1} = F x_{t-1|t-1} + B u_t
            let mut x_pred = mat_vec_mul(&self.f, &x_prev)?;
            if let (Some(bm), Some(ctrls)) = (&self.b, controls) {
                let bu = mat_vec_mul(bm, &ctrls[t])?;
                for i in 0..n {
                    x_pred[i] += bu[i];
                }
            }
            // P_{t|t-1} = F P_{t-1|t-1} F^T + Q
            let fp = self.f.matmul(&p_prev)?;
            let p_pred = mat_symmetrize(&mat_add(&fp.matmul(&f_t)?, &self.q)?);

            // Identify non-missing finite observation channels at step t
            let valid_channels: Vec<(usize, f64)> = match obs_opt {
                None => Vec::new(),
                Some(y_vec) => {
                    if y_vec.len() != self.obs_dim {
                        return Err(CalcError::Value);
                    }
                    y_vec
                        .iter()
                        .copied()
                        .enumerate()
                        .filter(|(_, v)| v.is_finite())
                        .collect()
                }
            };

            if valid_channels.is_empty() {
                // Pure prediction step (missing observation)
                steps.push(KalmanStepOutput {
                    x_pred: x_pred.clone(),
                    p_pred: p_pred.clone(),
                    x_filt: x_pred.clone(),
                    p_filt: p_pred.clone(),
                    innovation: Vec::new(),
                    innovation_cov: Matrix2D::zeros(0, 0),
                    kalman_gain: Matrix2D::zeros(n, 0),
                    step_log_likelihood: 0.0,
                    observed_dims: 0,
                });
                x_prev = x_pred;
                p_prev = p_pred;
                continue;
            }

            let k_obs = valid_channels.len();
            // Slice H_sub (k_obs x n) and R_sub (k_obs x k_obs) for observed channels
            let mut h_sub = Matrix2D::zeros(k_obs, n);
            let mut r_sub = Matrix2D::zeros(k_obs, k_obs);
            let mut y_sub = Vec::with_capacity(k_obs);
            for (row_i, &(orig_r, y_val)) in valid_channels.iter().enumerate() {
                y_sub.push(y_val);
                for c in 0..n {
                    h_sub.set(row_i, c, self.h.get(orig_r, c));
                }
                for (col_j, &(orig_c, _)) in valid_channels.iter().enumerate() {
                    r_sub.set(row_i, col_j, self.r.get(orig_r, orig_c));
                }
            }

            // Innovation: v_t = y_sub - (H_sub x_pred + D_sub u_t)
            let mut y_hat = mat_vec_mul(&h_sub, &x_pred)?;
            if let (Some(dm), Some(ctrls)) = (&self.d, controls) {
                let du_full = mat_vec_mul(dm, &ctrls[t])?;
                for (row_i, &(orig_r, _)) in valid_channels.iter().enumerate() {
                    y_hat[row_i] += du_full[orig_r];
                }
            }
            let innov: Vec<f64> = y_sub
                .iter()
                .zip(y_hat.iter())
                .map(|(&yv, &yh)| yv - yh)
                .collect();

            // Innovation covariance: S_t = H_sub P_pred H_sub^T + R_sub
            let h_sub_t = h_sub.transpose();
            let hp = h_sub.matmul(&p_pred)?;
            let s_mat = mat_symmetrize(&mat_add(&hp.matmul(&h_sub_t)?, &r_sub)?);
            let (s_inv, log_det_s) = spd_inverse_and_logdet(&s_mat)?;

            // Kalman gain: K_t = P_pred H_sub^T S_t^{-1}
            let ph_t = p_pred.matmul(&h_sub_t)?;
            let gain = ph_t.matmul(&s_inv)?;

            // Filtered state: x_{t|t} = x_pred + K_t * innov
            let kv = mat_vec_mul(&gain, &innov)?;
            let mut x_filt = x_pred.clone();
            for i in 0..n {
                x_filt[i] += kv[i];
            }

            // Joseph-form stabilized covariance:
            // P_{t|t} = (I - K H) P_pred (I - K H)^T + K R K^T
            let kh = gain.matmul(&h_sub)?;
            let i_kh = mat_sub(&eye_n, &kh)?;
            let term1 = i_kh.matmul(&p_pred)?.matmul(&i_kh.transpose())?;
            let term2 = gain.matmul(&r_sub)?.matmul(&gain.transpose())?;
            let p_filt = mat_symmetrize(&mat_add(&term1, &term2)?);

            // Step Gaussian innovation log-likelihood: -0.5 * (k*ln(2pi) + ln|S| + v^T S^{-1} v)
            let s_inv_v = mat_vec_mul(&s_inv, &innov)?;
            let quad: f64 = innov.iter().zip(s_inv_v.iter()).map(|(&a, &b)| a * b).sum();
            let step_ll = -0.5 * ((k_obs as f64) * TWO_PI.ln() + log_det_s + quad);
            total_ll += step_ll;
            total_obs_scalars += k_obs;

            steps.push(KalmanStepOutput {
                x_pred,
                p_pred,
                x_filt: x_filt.clone(),
                p_filt: p_filt.clone(),
                innovation: innov,
                innovation_cov: s_mat,
                kalman_gain: gain,
                step_log_likelihood: step_ll,
                observed_dims: k_obs,
            });
            x_prev = x_filt;
            p_prev = p_filt;
        }

        Ok(KalmanFilterResult {
            steps,
            log_likelihood: total_ll,
            n_observed_scalars: total_obs_scalars,
        })
    }

    /// Runs the Rauch-Tung-Striebel (RTS) backward fixed-interval smoother on a forward
    /// `KalmanFilterResult`, returning smoothed states, covariances, gains, and lag-one
    /// cross-covariances `P_{t, t-1 | T}`.
    pub fn smooth(&self, filt: &KalmanFilterResult) -> Result<RtsSmootherResult, CalcError> {
        let t_len = filt.steps.len();
        if t_len == 0 {
            return Err(CalcError::Num);
        }
        let n = self.state_dim;
        let f_t = self.f.transpose();

        let mut x_smooth = vec![vec![0.0; n]; t_len];
        let mut p_smooth = vec![Matrix2D::zeros(n, n); t_len];
        let mut smoother_gains = vec![Matrix2D::zeros(n, n); t_len.saturating_sub(1)];

        x_smooth[t_len - 1] = filt.steps[t_len - 1].x_filt.clone();
        p_smooth[t_len - 1] = filt.steps[t_len - 1].p_filt.clone();

        for t in (0..t_len.saturating_sub(1)).rev() {
            // Smoother gain: J_t = P_{t|t} F^T P_{t+1|t}^{-1}
            // Solve P_{t+1|t} * J_t^T = (P_{t|t} F^T)^T = F P_{t|t}
            let rhs = self.f.matmul(&filt.steps[t].p_filt)?;
            let mut p_next = filt.steps[t + 1].p_pred.clone();
            for i in 0..n {
                let d = p_next.get(i, i);
                if d.abs() < 1e-12 {
                    p_next.set(i, i, d + 1e-12);
                }
            }
            let j_t_trans = mat_solve_right(&p_next, &rhs)?;
            let j_t = j_t_trans.transpose();

            // x_{t|T} = x_{t|t} + J_t (x_{t+1|T} - x_{t+1|t})
            let diff_x: Vec<f64> = x_smooth[t + 1]
                .iter()
                .zip(filt.steps[t + 1].x_pred.iter())
                .map(|(&xs, &xp)| xs - xp)
                .collect();
            let corr = mat_vec_mul(&j_t, &diff_x)?;
            let mut xs = filt.steps[t].x_filt.clone();
            for i in 0..n {
                xs[i] += corr[i];
            }

            // P_{t|T} = P_{t|t} + J_t (P_{t+1|T} - P_{t+1|t}) J_t^T
            let diff_p = mat_sub(&p_smooth[t + 1], &filt.steps[t + 1].p_pred)?;
            let p_upd = j_t.matmul(&diff_p)?.matmul(&j_t.transpose())?;
            let ps = mat_symmetrize(&mat_add(&filt.steps[t].p_filt, &p_upd)?);

            x_smooth[t] = xs;
            p_smooth[t] = ps;
            smoother_gains[t] = j_t;
        }

        // Lag-one cross-covariance P_{t, t-1 | T} = P_{t|T} * J_{t-1}^T
        // (derived from RTS recursion; exact under Gaussian linear dynamics)
        let mut lag_one_cov = Vec::with_capacity(t_len.saturating_sub(1));
        for t in 1..t_len {
            let cov = p_smooth[t].matmul(&smoother_gains[t - 1].transpose())?;
            lag_one_cov.push(cov);
        }
        let _ = f_t;

        Ok(RtsSmootherResult {
            x_smooth,
            p_smooth,
            smoother_gains,
            lag_one_cov,
        })
    }

    /// Multi-step open-loop forecast of state and observation distributions from the final
    /// filtered state of `filt`.
    pub fn forecast(
        &self,
        filt: &KalmanFilterResult,
        horizon: usize,
        controls: Option<&[Vec<f64>]>,
    ) -> Result<KalmanForecastResult, CalcError> {
        if horizon == 0 || filt.steps.is_empty() {
            return Err(CalcError::Num);
        }
        if let Some(ctrls) = controls {
            if ctrls.len() != horizon {
                return Err(CalcError::Value);
            }
        }
        let last = filt.steps.last().ok_or(CalcError::Num)?;
        let f_t = self.f.transpose();
        let h_t = self.h.transpose();

        let mut x_curr = last.x_filt.clone();
        let mut p_curr = last.p_filt.clone();
        let mut state_mean = Vec::with_capacity(horizon);
        let mut state_cov = Vec::with_capacity(horizon);
        let mut obs_mean = Vec::with_capacity(horizon);
        let mut obs_cov = Vec::with_capacity(horizon);

        for h in 0..horizon {
            let mut x_next = mat_vec_mul(&self.f, &x_curr)?;
            if let (Some(bm), Some(ctrls)) = (&self.b, controls) {
                let bu = mat_vec_mul(bm, &ctrls[h])?;
                for i in 0..self.state_dim {
                    x_next[i] += bu[i];
                }
            }
            let p_next = mat_symmetrize(&mat_add(&self.f.matmul(&p_curr)?.matmul(&f_t)?, &self.q)?);

            let mut y_next = mat_vec_mul(&self.h, &x_next)?;
            if let (Some(dm), Some(ctrls)) = (&self.d, controls) {
                let du = mat_vec_mul(dm, &ctrls[h])?;
                for i in 0..self.obs_dim {
                    y_next[i] += du[i];
                }
            }
            let s_next = mat_symmetrize(&mat_add(&self.h.matmul(&p_next)?.matmul(&h_t)?, &self.r)?);

            state_mean.push(x_next.clone());
            state_cov.push(p_next.clone());
            obs_mean.push(y_next);
            obs_cov.push(s_next);
            x_curr = x_next;
            p_curr = p_next;
        }

        Ok(KalmanForecastResult {
            state_mean,
            state_cov,
            obs_mean,
            obs_cov,
        })
    }
}
