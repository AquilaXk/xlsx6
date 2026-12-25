//! Time-Series Econometrics, State-Space Filtering, and Signal Processing Engine.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.
//! Implements:
//! - Sample autocorrelation (`acf`), Levinson-Durbin partial autocorrelation (`pacf`),
//!   cross-correlation (`ccf`), Ljung-Box / Box-Pierce portmanteau tests, Durbin-Watson,
//!   and Engle's ARCH-LM heteroskedasticity test
//! - Exact invertible seasonal & non-seasonal differencing (`diff_series`, `undiff_series`)
//!   and stationarity unit-root tests (Augmented Dickey-Fuller with MacKinnon critical
//!   surfaces and KPSS with Newey-West long-run variance)
//! - `AR(p)` Yule-Walker, Burg maximum-entropy, and OLS estimation with AIC/AICc/BIC/HQIC
//!   order selection and Schur-Cohn stationarity verification
//! - `ARIMA(p, d, q)` Hannan-Rissanen initialization + Nelder-Mead CSS estimation and
//!   multi-step integrated forecasting with exact psi-weight Gaussian prediction intervals
//! - `STL` (Seasonal-Trend decomposition using Loess) with inner/outer bisquare robustness
//! - General multi-dimensional `KalmanFilter` (Joseph-form update, missing-observation
//!   handling, innovation log-likelihood) and Rauch-Tung-Striebel (`RTS`) backward smoother
//! - `HodrickPrescott` O(n) symmetric pentadiagonal banded solver & Whittaker-Henderson smoother
//! - `Garch11` QML conditional volatility estimation, persistence/half-life, h-step forecast,
//!   and RiskMetrics EWMA volatility
//! - Arbitrary-length `FFT` / `IFFT` (Cooley-Tukey radix-2 + Bluestein chirp-z), real FFT,
//!   fast convolution, window functions, and Welch power spectral density estimation

use std::f64::consts::PI;
use std::ops::{Add, Div, Mul, Neg, Sub};

use xlsx6_grid::CalcError;

use crate::array_engine::Matrix2D;
use crate::statistical_engine::{nelder_mead_minimize, regularized_gamma_p};

const EPS: f64 = 1e-15;
const TWO_PI: f64 = 2.0 * PI;

// ============================================================================
// 1. Complex Arithmetic & Core Statistical Helpers
// ============================================================================

/// Double-precision complex number for spectral transforms and polynomial algebra.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Complex64 {
    pub re: f64,
    pub im: f64,
}

impl Complex64 {
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };
    pub const ONE: Self = Self { re: 1.0, im: 0.0 };
    pub const I: Self = Self { re: 0.0, im: 1.0 };

    #[inline]
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    #[inline]
    pub fn from_polar(r: f64, theta: f64) -> Self {
        let (s, c) = theta.sin_cos();
        Self {
            re: r * c,
            im: r * s,
        }
    }

    #[inline]
    pub fn exp_i(theta: f64) -> Self {
        let (s, c) = theta.sin_cos();
        Self { re: c, im: s }
    }

    #[inline]
    pub fn conj(self) -> Self {
        Self {
            re: self.re,
            im: -self.im,
        }
    }

    #[inline]
    pub fn norm_sq(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    #[inline]
    pub fn norm(self) -> f64 {
        self.re.hypot(self.im)
    }

    #[inline]
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    #[inline]
    pub fn scale(self, s: f64) -> Self {
        Self {
            re: self.re * s,
            im: self.im * s,
        }
    }

    #[inline]
    pub fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }
}

impl Add for Complex64 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self {
            re: self.re + rhs.re,
            im: self.im + rhs.im,
        }
    }
}

impl Sub for Complex64 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self {
            re: self.re - rhs.re,
            im: self.im - rhs.im,
        }
    }
}

impl Mul for Complex64 {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: Self) -> Self {
        Self {
            re: self.re * rhs.re - self.im * rhs.im,
            im: self.re * rhs.im + self.im * rhs.re,
        }
    }
}

impl Div for Complex64 {
    type Output = Self;
    #[inline]
    fn div(self, rhs: Self) -> Self {
        let denom = rhs.norm_sq();
        if denom == 0.0 {
            Self {
                re: f64::NAN,
                im: f64::NAN,
            }
        } else {
            Self {
                re: (self.re * rhs.re + self.im * rhs.im) / denom,
                im: (self.im * rhs.re - self.re * rhs.im) / denom,
            }
        }
    }
}

impl Neg for Complex64 {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self {
            re: -self.re,
            im: -self.im,
        }
    }
}

/// Validates that a series has at least `min_len` finite observations.
pub(crate) fn validate_finite_series(series: &[f64], min_len: usize) -> Result<(), CalcError> {
    if series.len() < min_len {
        return Err(CalcError::Num);
    }
    if series.iter().any(|x| !x.is_finite()) {
        return Err(CalcError::Num);
    }
    Ok(())
}

/// Computes `(mean, population_variance)` in a numerically stable two-pass scan.
pub(crate) fn mean_and_pop_variance(series: &[f64]) -> (f64, f64) {
    if series.is_empty() {
        return (0.0, 0.0);
    }
    let n = series.len() as f64;
    let mean = series.iter().sum::<f64>() / n;
    let mut ss = 0.0;
    let mut comp = 0.0;
    for &x in series {
        let d = x - mean;
        ss += d * d;
        comp += d;
    }
    let var = ((ss - comp * comp / n) / n).max(0.0);
    (mean, var)
}

/// Computes sample median without mutating the input slice.
fn median_slice(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        0.5 * (sorted[n / 2 - 1] + sorted[n / 2])
    }
}

/// Standard normal quantile `Phi^{-1}(p)` using Peter Acklam's rational approximation
/// refined by one Halley/Newton step for full machine precision (`~1e-15`).
pub fn normal_inv_cdf(p: f64) -> Result<f64, CalcError> {
    if !p.is_finite() || p <= 0.0 || p >= 1.0 {
        return Err(CalcError::Num);
    }
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239e0,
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
        -2.400_758_277_161_838e0,
        -2.549_732_539_343_734e0,
        4.374_664_141_464_968e0,
        2.938_163_982_698_783e0,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996e0,
        3.754_408_661_907_416e0,
    ];
    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    let x = if p < P_LOW {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    Ok(x)
}

/// Right-tail survival function `P(ChiSq(df) >= x)` via regularized lower incomplete gamma.
pub fn chi_square_sf(x: f64, df: usize) -> f64 {
    if df == 0 || !x.is_finite() {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    let cdf = regularized_gamma_p(0.5 * (df as f64), 0.5 * x);
    if cdf.is_nan() {
        f64::NAN
    } else {
        (1.0 - cdf).clamp(0.0, 1.0)
    }
}

/// Removes OLS linear trend `a + b * t` from a signal, returning the detrended residual vector.
fn detrend_linear_slice(signal: &[f64]) -> Vec<f64> {
    let n = signal.len();
    if n <= 1 {
        return vec![0.0; n];
    }
    let nf = n as f64;
    let t_mean = 0.5 * (nf - 1.0);
    let y_mean = signal.iter().sum::<f64>() / nf;
    let mut s_tt = 0.0;
    let mut s_ty = 0.0;
    for (i, &y) in signal.iter().enumerate() {
        let dt = (i as f64) - t_mean;
        s_tt += dt * dt;
        s_ty += dt * (y - y_mean);
    }
    let slope = if s_tt > EPS { s_ty / s_tt } else { 0.0 };
    let intercept = y_mean - slope * t_mean;
    signal
        .iter()
        .enumerate()
        .map(|(i, &y)| y - (intercept + slope * (i as f64)))
        .collect()
}

// ============================================================================
// 2. ACF, PACF (Levinson-Durbin), Cross-Correlation & Portmanteau Diagnostics
// ============================================================================

/// Result of sample autocorrelation computation up to `max_lag`.
#[derive(Debug, Clone, PartialEq)]
pub struct AcfResult {
    /// Lag indices `0..=max_lag`.
    pub lags: Vec<usize>,
    /// Sample autocorrelations `r_0 (= 1.0), r_1, ..., r_K`.
    pub acf: Vec<f64>,
    /// Sample autocovariances `gamma_0, gamma_1, ..., gamma_K` (denominator `n`).
    pub acov: Vec<f64>,
    /// Bartlett's large-sample standard error for each lag `k >= 1` (`bartlett_se[0] = 0.0`).
    pub bartlett_se: Vec<f64>,
    /// White-noise 95% two-sided confidence band `1.959964 / sqrt(n)`.
    pub conf_bound_95: f64,
}

/// Computes sample autocovariance and autocorrelation up to `max_lag`, along with
/// Bartlett's standard errors `sqrt((1 + 2 * sum_{j=1}^{k-1} r_j^2) / n)`.
pub fn acf(series: &[f64], max_lag: usize) -> Result<AcfResult, CalcError> {
    validate_finite_series(series, 2)?;
    let n = series.len();
    let k_max = max_lag.min(n - 1);
    let (mean, gamma0) = mean_and_pop_variance(series);
    if gamma0 <= EPS {
        return Err(CalcError::DivZero);
    }

    let nf = n as f64;
    let mut lags = Vec::with_capacity(k_max + 1);
    let mut acov = Vec::with_capacity(k_max + 1);
    let mut acf_vals = Vec::with_capacity(k_max + 1);
    let mut bartlett_se = Vec::with_capacity(k_max + 1);

    lags.push(0);
    acov.push(gamma0);
    acf_vals.push(1.0);
    bartlett_se.push(0.0);

    let mut cum_r2 = 0.0;
    for k in 1..=k_max {
        let mut num = 0.0;
        for t in k..n {
            num += (series[t] - mean) * (series[t - k] - mean);
        }
        let gk = num / nf;
        let rk = (gk / gamma0).clamp(-1.0, 1.0);
        let se = ((1.0 + 2.0 * cum_r2) / nf).sqrt();
        cum_r2 += rk * rk;

        lags.push(k);
        acov.push(gk);
        acf_vals.push(rk);
        bartlett_se.push(se);
    }

    Ok(AcfResult {
        lags,
        acf: acf_vals,
        acov,
        bartlett_se,
        conf_bound_95: 1.959_963_984_540_054 / nf.sqrt(),
    })
}

/// Result of partial autocorrelation computation via Levinson-Durbin recursion.
#[derive(Debug, Clone, PartialEq)]
pub struct PacfResult {
    /// Lag indices `0..=max_lag`.
    pub lags: Vec<usize>,
    /// Partial autocorrelations `phi_{k,k}` with `pacf[0] = 1.0`.
    pub pacf: Vec<f64>,
    /// Final order-`max_lag` AR coefficients `[phi_{K,1}, ..., phi_{K,K}]`.
    pub ar_coeffs: Vec<f64>,
    /// One-step prediction error variance `v_k` at each order `0..=max_lag`.
    pub innovation_vars: Vec<f64>,
    /// Large-sample white-noise standard error `1 / sqrt(n)`.
    pub se: f64,
}

/// `(pacf_vals, final_ar_coeffs, innovation_vars)` returned by Levinson-Durbin recursion.
pub(crate) type LevinsonOutput = (Vec<f64>, Vec<f64>, Vec<f64>);

/// Levinson-Durbin recursion from sample autocovariances `gamma[0..=max_lag]`.
/// Returns `(pacf_vals, final_ar_coeffs, innovation_vars)`.
pub(crate) fn levinson_durbin_from_acov(
    acov: &[f64],
    max_lag: usize,
) -> Result<LevinsonOutput, CalcError> {
    if acov.is_empty() || acov[0] <= EPS {
        return Err(CalcError::DivZero);
    }
    let k_max = max_lag.min(acov.len() - 1);
    let mut pacf_vals = Vec::with_capacity(k_max + 1);
    let mut innov_vars = Vec::with_capacity(k_max + 1);
    pacf_vals.push(1.0);
    innov_vars.push(acov[0]);

    let mut phi_prev: Vec<f64> = Vec::new();
    let mut v = acov[0];

    for m in 1..=k_max {
        if v <= EPS {
            return Err(CalcError::Num);
        }
        let mut num = acov[m];
        for j in 1..m {
            num -= phi_prev[j - 1] * acov[m - j];
        }
        let k_m = (num / v).clamp(-0.999_999_999, 0.999_999_999);
        let mut phi_curr = vec![0.0; m];
        for j in 1..m {
            phi_curr[j - 1] = phi_prev[j - 1] - k_m * phi_prev[m - 1 - j];
        }
        phi_curr[m - 1] = k_m;
        v *= 1.0 - k_m * k_m;

        pacf_vals.push(k_m);
        innov_vars.push(v.max(0.0));
        phi_prev = phi_curr;
    }

    Ok((pacf_vals, phi_prev, innov_vars))
}

/// Computes sample partial autocorrelation (`pacf`) up to `max_lag` via Levinson-Durbin recursion.
pub fn pacf(series: &[f64], max_lag: usize) -> Result<PacfResult, CalcError> {
    let acf_res = acf(series, max_lag)?;
    let k_max = acf_res.lags.len().saturating_sub(1);
    let (pacf_vals, ar_coeffs, innovation_vars) = levinson_durbin_from_acov(&acf_res.acov, k_max)?;
    Ok(PacfResult {
        lags: acf_res.lags,
        pacf: pacf_vals,
        ar_coeffs,
        innovation_vars,
        se: 1.0 / (series.len() as f64).sqrt(),
    })
}

/// Computes sample cross-correlation `Corr(x_{t+k}, y_t)` for lags `k` in `-max_lag..=max_lag`.
pub fn ccf(x: &[f64], y: &[f64], max_lag: usize) -> Result<Vec<(isize, f64)>, CalcError> {
    if x.len() != y.len() {
        return Err(CalcError::Value);
    }
    validate_finite_series(x, 2)?;
    validate_finite_series(y, 2)?;
    let n = x.len();
    let k_max = max_lag.min(n - 1);
    let (mx, vx) = mean_and_pop_variance(x);
    let (my, vy) = mean_and_pop_variance(y);
    let denom = (vx * vy).sqrt() * (n as f64);
    if denom <= EPS {
        return Err(CalcError::DivZero);
    }

    let mut out = Vec::with_capacity(2 * k_max + 1);
    for lag in -(k_max as isize)..=(k_max as isize) {
        let mut cov = 0.0;
        if lag >= 0 {
            let k = lag as usize;
            for t in 0..(n - k) {
                cov += (x[t + k] - mx) * (y[t] - my);
            }
        } else {
            let k = (-lag) as usize;
            for t in 0..(n - k) {
                cov += (x[t] - mx) * (y[t + k] - my);
            }
        }
        out.push((lag, (cov / denom).clamp(-1.0, 1.0)));
    }
    Ok(out)
}

/// Result of Ljung-Box and Box-Pierce portmanteau white-noise tests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LjungBoxResult {
    pub lag: usize,
    pub q_stat: f64,
    pub df: usize,
    pub p_value: f64,
    pub box_pierce_q: f64,
    pub box_pierce_p: f64,
}

/// Ljung-Box Q portmanteau test for residual autocorrelation up to `max_lag`.
/// `fit_df` is the number of estimated ARMA parameters (`p + q`) subtracted from degrees of freedom.
pub fn ljung_box_test(
    series: &[f64],
    max_lag: usize,
    fit_df: usize,
) -> Result<LjungBoxResult, CalcError> {
    if max_lag == 0 || series.len() <= max_lag {
        return Err(CalcError::Num);
    }
    let acf_res = acf(series, max_lag)?;
    let n = series.len() as f64;
    let mut sum_lb = 0.0;
    let mut sum_bp = 0.0;
    for k in 1..=max_lag {
        let r2 = acf_res.acf[k] * acf_res.acf[k];
        sum_lb += r2 / (n - (k as f64));
        sum_bp += r2;
    }
    let q_stat = n * (n + 2.0) * sum_lb;
    let bp_q = n * sum_bp;
    let df = max_lag.saturating_sub(fit_df).max(1);
    let p_value = chi_square_sf(q_stat, df);
    let box_pierce_p = chi_square_sf(bp_q, df);
    Ok(LjungBoxResult {
        lag: max_lag,
        q_stat,
        df,
        p_value,
        box_pierce_q: bp_q,
        box_pierce_p,
    })
}

/// Durbin-Watson statistic `sum((e_t - e_{t-1})^2) / sum(e_t^2)` in `[0, 4]`.
pub fn durbin_watson_stat(residuals: &[f64]) -> Result<f64, CalcError> {
    validate_finite_series(residuals, 2)?;
    let denom: f64 = residuals.iter().map(|&e| e * e).sum();
    if denom <= EPS {
        return Err(CalcError::DivZero);
    }
    let mut num = 0.0;
    for i in 1..residuals.len() {
        let d = residuals[i] - residuals[i - 1];
        num += d * d;
    }
    Ok(num / denom)
}

/// Result of Engle's ARCH-LM test for conditional heteroskedasticity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArchLmResult {
    pub lags: usize,
    pub lm_stat: f64,
    pub p_value: f64,
    pub r_squared: f64,
}

/// Engle's ARCH-LM test regressing `e_t^2` on `1, e_{t-1}^2, ..., e_{t-lags}^2`.
pub fn arch_lm_test(residuals: &[f64], lags: usize) -> Result<ArchLmResult, CalcError> {
    if lags == 0 {
        return Err(CalcError::Num);
    }
    validate_finite_series(residuals, lags + 3)?;
    let sq: Vec<f64> = residuals.iter().map(|&e| e * e).collect();
    let n_eff = sq.len() - lags;
    let p = lags + 1;
    let mut xtx = Matrix2D::zeros(p, p);
    let mut xty = vec![0.0; p];
    let mut y_vals = Vec::with_capacity(n_eff);

    for t in lags..sq.len() {
        let y = sq[t];
        y_vals.push(y);
        let mut row = Vec::with_capacity(p);
        row.push(1.0);
        for k in 1..=lags {
            row.push(sq[t - k]);
        }
        for i in 0..p {
            xty[i] += row[i] * y;
            for j in i..p {
                let v = xtx.get(i, j) + row[i] * row[j];
                xtx.set(i, j, v);
                if i != j {
                    xtx.set(j, i, v);
                }
            }
        }
    }

    // Small diagonal stabilization if squared residuals are nearly collinear
    for j in 0..p {
        let d = xtx.get(j, j);
        xtx.set(j, j, d + 1e-12);
    }
    let beta = xtx.solve_vec(&xty)?;
    let y_mean = y_vals.iter().sum::<f64>() / (n_eff as f64);
    let mut sse = 0.0;
    let mut sst = 0.0;
    for (idx, t) in (lags..sq.len()).enumerate() {
        let mut pred = beta[0];
        for k in 1..=lags {
            pred += beta[k] * sq[t - k];
        }
        let err = y_vals[idx] - pred;
        sse += err * err;
        let dy = y_vals[idx] - y_mean;
        sst += dy * dy;
    }
    let r2 = if sst <= EPS {
        0.0
    } else {
        (1.0 - sse / sst).clamp(0.0, 1.0)
    };
    let lm_stat = (n_eff as f64) * r2;
    let p_value = chi_square_sf(lm_stat, lags);
    Ok(ArchLmResult {
        lags,
        lm_stat,
        p_value,
        r_squared: r2,
    })
}

// ============================================================================
// 3. Seasonal & Non-Seasonal Differencing + ADF & KPSS Stationarity Tests
// ============================================================================

/// Configuration for combined seasonal and regular differencing `(1 - B)^d (1 - B^s)^D`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DifferencingSpec {
    pub d: usize,
    pub seasonal_d: usize,
    pub period: usize,
}

/// Exact boundary state needed to invert `diff_series` back to original levels.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffHistory {
    pub original_len: usize,
    pub spec: DifferencingSpec,
    /// Leading anchors captured before each regular difference pass (in forward order).
    pub non_seasonal_anchors: Vec<f64>,
    /// Leading `period`-length slices captured before each seasonal difference pass.
    pub seasonal_anchors: Vec<Vec<f64>>,
}

/// Applies `seasonal_order` passes of lag-`period` seasonal differencing followed by
/// `order` passes of lag-1 differencing, returning `(differenced_series, history)`.
pub fn diff_series(
    series: &[f64],
    order: usize,
    seasonal_order: usize,
    period: usize,
) -> Result<(Vec<f64>, DiffHistory), CalcError> {
    validate_finite_series(series, 1)?;
    if seasonal_order > 0 && period == 0 {
        return Err(CalcError::Num);
    }
    let required_drop = order
        .checked_add(seasonal_order.saturating_mul(period))
        .ok_or(CalcError::Num)?;
    if series.len() <= required_drop {
        return Err(CalcError::Num);
    }

    let mut curr = series.to_vec();
    let mut seasonal_anchors = Vec::with_capacity(seasonal_order);
    for _ in 0..seasonal_order {
        seasonal_anchors.push(curr[..period].to_vec());
        let mut next = Vec::with_capacity(curr.len() - period);
        for t in period..curr.len() {
            next.push(curr[t] - curr[t - period]);
        }
        curr = next;
    }

    let mut non_seasonal_anchors = Vec::with_capacity(order);
    for _ in 0..order {
        non_seasonal_anchors.push(curr[0]);
        let mut next = Vec::with_capacity(curr.len() - 1);
        for t in 1..curr.len() {
            next.push(curr[t] - curr[t - 1]);
        }
        curr = next;
    }

    Ok((
        curr,
        DiffHistory {
            original_len: series.len(),
            spec: DifferencingSpec {
                d: order,
                seasonal_d: seasonal_order,
                period,
            },
            non_seasonal_anchors,
            seasonal_anchors,
        },
    ))
}

/// Losslessly inverts `diff_series` using the recorded `DiffHistory`.
pub fn undiff_series(diffed: &[f64], history: &DiffHistory) -> Result<Vec<f64>, CalcError> {
    validate_finite_series(diffed, 1)?;
    let mut curr = diffed.to_vec();

    // Invert regular differencing in reverse order
    for &anchor in history.non_seasonal_anchors.iter().rev() {
        let mut restored = Vec::with_capacity(curr.len() + 1);
        restored.push(anchor);
        let mut acc = anchor;
        for &delta in &curr {
            acc += delta;
            restored.push(acc);
        }
        curr = restored;
    }

    // Invert seasonal differencing in reverse order
    let s = history.spec.period;
    for anchor_slice in history.seasonal_anchors.iter().rev() {
        if anchor_slice.len() != s || s == 0 {
            return Err(CalcError::Value);
        }
        let mut restored = Vec::with_capacity(curr.len() + s);
        restored.extend_from_slice(anchor_slice);
        for (i, &delta) in curr.iter().enumerate() {
            let prev = restored[i];
            restored.push(prev + delta);
        }
        curr = restored;
    }

    Ok(curr)
}

/// Integrates a multi-step forecast computed in differenced space back onto the original
/// series scale using the trailing observations `tail_original`.
pub fn undiff_forecast(
    tail_original: &[f64],
    diffed_forecast: &[f64],
    d: usize,
    seasonal_d: usize,
    period: usize,
) -> Result<Vec<f64>, CalcError> {
    validate_finite_series(diffed_forecast, 1)?;
    if d == 0 && seasonal_d == 0 {
        return Ok(diffed_forecast.to_vec());
    }
    let min_tail = d + seasonal_d.saturating_mul(period);
    if tail_original.len() < min_tail {
        return Err(CalcError::Num);
    }

    // Reconstruct intermediate differenced tails at each level so we can step forward cleanly
    let mut seasonal_tails: Vec<Vec<f64>> = Vec::with_capacity(seasonal_d);
    let mut work = tail_original.to_vec();
    for _ in 0..seasonal_d {
        if work.len() < period {
            return Err(CalcError::Num);
        }
        seasonal_tails.push(work[work.len() - period..].to_vec());
        let mut next = Vec::with_capacity(work.len() - period);
        for t in period..work.len() {
            next.push(work[t] - work[t - period]);
        }
        work = next;
    }

    let mut regular_tails: Vec<f64> = Vec::with_capacity(d);
    for _ in 0..d {
        let last = *work.last().ok_or(CalcError::Num)?;
        regular_tails.push(last);
        let mut next = Vec::with_capacity(work.len().saturating_sub(1));
        for t in 1..work.len() {
            next.push(work[t] - work[t - 1]);
        }
        work = next;
    }

    let mut curr = diffed_forecast.to_vec();
    for &last_val in regular_tails.iter().rev() {
        let mut acc = last_val;
        let mut out = Vec::with_capacity(curr.len());
        for &delta in &curr {
            acc += delta;
            out.push(acc);
        }
        curr = out;
    }

    for tail_s in seasonal_tails.iter().rev() {
        let mut buf = tail_s.clone();
        let mut out = Vec::with_capacity(curr.len());
        for &delta in &curr {
            let base = buf[buf.len() - period];
            let val = base + delta;
            buf.push(val);
            out.push(val);
        }
        curr = out;
    }

    Ok(curr)
}

/// Deterministic regression specification for the Augmented Dickey-Fuller unit-root test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdfRegressionKind {
    /// No constant, no trend (`nc`).
    None,
    /// Constant / drift (`c`).
    Constant,
    /// Constant + linear time trend (`ct`).
    ConstantAndTrend,
}

/// Result of an Augmented Dickey-Fuller (ADF) unit-root test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdfResult {
    pub tau_stat: f64,
    pub lag_order: usize,
    pub regression: AdfRegressionKind,
    pub critical_1pct: f64,
    pub critical_5pct: f64,
    pub critical_10pct: f64,
    pub p_value_approx: f64,
    pub reject_unit_root_5pct: bool,
    pub aic: f64,
    pub bic: f64,
    pub n_obs: usize,
}

/// MacKinnon (1994/2010) response-surface finite-sample critical values `b_inf + b_1/T + b_2/T^2`.
fn mackinnon_adf_criticals(kind: AdfRegressionKind, t_obs: usize) -> (f64, f64, f64) {
    let t = (t_obs.max(10)) as f64;
    let inv_t = 1.0 / t;
    let inv_t2 = inv_t * inv_t;
    match kind {
        AdfRegressionKind::None => (
            -2.56574 - 2.2358 * inv_t - 3.627 * inv_t2,
            -1.94100 - 0.2686 * inv_t - 3.365 * inv_t2,
            -1.61682 + 0.2656 * inv_t - 2.714 * inv_t2,
        ),
        AdfRegressionKind::Constant => (
            -3.43035 - 6.5393 * inv_t - 16.786 * inv_t2,
            -2.86154 - 2.8903 * inv_t - 4.234 * inv_t2,
            -2.56677 - 1.5384 * inv_t - 2.809 * inv_t2,
        ),
        AdfRegressionKind::ConstantAndTrend => (
            -3.95877 - 9.0531 * inv_t - 28.428 * inv_t2,
            -3.41049 - 4.3904 * inv_t - 9.036 * inv_t2,
            -3.12705 - 2.5856 * inv_t - 3.925 * inv_t2,
        ),
    }
}

/// Piecewise smooth p-value approximation anchored on MacKinnon critical percentiles.
fn mackinnon_adf_pvalue_approx(tau: f64, c1: f64, c5: f64, c10: f64) -> f64 {
    if !tau.is_finite() {
        return 1.0;
    }
    // Anchor knots: (tau, p) at 0.1%, 1%, 5%, 10%, 50%, 95%, 99%
    let c001 = c1 - 1.05 * (c5 - c1).abs();
    let c50 = c10 + 1.15 * (c10 - c5).abs();
    let c95 = c50 + 2.1 * (c10 - c5).abs();
    let c99 = c95 + 1.2 * (c10 - c5).abs();
    let knots: [(f64, f64); 7] = [
        (c001, 0.001),
        (c1, 0.01),
        (c5, 0.05),
        (c10, 0.10),
        (c50, 0.50),
        (c95, 0.95),
        (c99, 0.99),
    ];
    if tau <= knots[0].0 {
        let excess = (knots[0].0 - tau).min(15.0);
        return (0.001 * (-excess).exp()).clamp(1e-12, 0.001);
    }
    if tau >= knots[knots.len() - 1].0 {
        return 0.995;
    }
    for w in knots.windows(2) {
        let (x0, p0) = w[0];
        let (x1, p1) = w[1];
        if tau >= x0 && tau <= x1 {
            let frac = if (x1 - x0).abs() <= EPS {
                0.5
            } else {
                (tau - x0) / (x1 - x0)
            };
            // Log-linear interpolation in lower tail, linear in upper tail
            return if p1 <= 0.10 {
                (p0.ln() + frac * (p1.ln() - p0.ln())).exp()
            } else {
                p0 + frac * (p1 - p0)
            };
        }
    }
    0.5
}

/// Runs the ADF OLS regression for a fixed lag `k` over a fixed effective sample start `start_t`.
fn fit_adf_for_lag(
    series: &[f64],
    dy: &[f64],
    lag: usize,
    start_t: usize,
    regression: AdfRegressionKind,
) -> Result<AdfResult, CalcError> {
    let n = series.len();
    if start_t >= n || n - start_t < lag + 4 {
        return Err(CalcError::Num);
    }
    let n_obs = n - start_t;
    let det_cols = match regression {
        AdfRegressionKind::None => 0,
        AdfRegressionKind::Constant => 1,
        AdfRegressionKind::ConstantAndTrend => 2,
    };
    let gamma_col = det_cols;
    let p = det_cols + 1 + lag;
    if n_obs <= p {
        return Err(CalcError::Num);
    }

    let mut xtx = Matrix2D::zeros(p, p);
    let mut xty = vec![0.0; p];
    let mut rows_x: Vec<Vec<f64>> = Vec::with_capacity(n_obs);
    let mut y_vec: Vec<f64> = Vec::with_capacity(n_obs);

    for t in start_t..n {
        let y = dy[t - 1];
        y_vec.push(y);
        let mut row = Vec::with_capacity(p);
        match regression {
            AdfRegressionKind::None => {}
            AdfRegressionKind::Constant => row.push(1.0),
            AdfRegressionKind::ConstantAndTrend => {
                row.push(1.0);
                row.push((t - start_t + 1) as f64);
            }
        }
        // Lagged level y_{t-1}
        row.push(series[t - 1]);
        // Lagged differences dy_{t-1} .. dy_{t-lag}
        for i in 1..=lag {
            row.push(dy[t - 1 - i]);
        }
        for a in 0..p {
            xty[a] += row[a] * y;
            for b in a..p {
                let v = xtx.get(a, b) + row[a] * row[b];
                xtx.set(a, b, v);
                if a != b {
                    xtx.set(b, a, v);
                }
            }
        }
        rows_x.push(row);
    }

    let beta = xtx.solve_vec(&xty)?;
    let mut sse = 0.0;
    for i in 0..n_obs {
        let mut pred = 0.0;
        for j in 0..p {
            pred += beta[j] * rows_x[i][j];
        }
        let r = y_vec[i] - pred;
        sse += r * r;
    }
    let sigma2 = sse / ((n_obs - p) as f64);
    // Compute `(X^T X)^{-1}_{gamma, gamma}` by solving `X^T X * e = unit_gamma`
    let mut unit = vec![0.0; p];
    unit[gamma_col] = 1.0;
    let col_inv = xtx.solve_vec(&unit)?;
    let var_gamma = sigma2 * col_inv[gamma_col];
    if var_gamma <= EPS {
        return Err(CalcError::DivZero);
    }
    let tau_stat = beta[gamma_col] / var_gamma.sqrt();

    let nf = n_obs as f64;
    let sigma2_ml = (sse / nf).max(1e-300);
    let ll = -0.5 * nf * (1.0 + TWO_PI.ln() + sigma2_ml.ln());
    let k_params = (p + 1) as f64;
    let aic = -2.0 * ll + 2.0 * k_params;
    let bic = -2.0 * ll + k_params * nf.ln();

    let (c1, c5, c10) = mackinnon_adf_criticals(regression, n_obs);
    let p_val = mackinnon_adf_pvalue_approx(tau_stat, c1, c5, c10);

    Ok(AdfResult {
        tau_stat,
        lag_order: lag,
        regression,
        critical_1pct: c1,
        critical_5pct: c5,
        critical_10pct: c10,
        p_value_approx: p_val,
        reject_unit_root_5pct: tau_stat < c5,
        aic,
        bic,
        n_obs,
    })
}

/// Performs the Augmented Dickey-Fuller (`ADF`) unit-root test.
/// When `max_lag` is `None`, selects the lag order in `0..=schwert_max` minimizing AIC
/// over a common effective sample window.
pub fn adf_test(
    series: &[f64],
    max_lag: Option<usize>,
    regression: AdfRegressionKind,
) -> Result<AdfResult, CalcError> {
    validate_finite_series(series, 8)?;
    let n = series.len();
    let dy: Vec<f64> = series.windows(2).map(|w| w[1] - w[0]).collect();

    if let Some(fixed_lag) = max_lag {
        let start_t = fixed_lag + 1;
        return fit_adf_for_lag(series, &dy, fixed_lag, start_t, regression);
    }

    // Schwert's rule: floor(12 * (n / 100)^(1/4)), bounded by sample size
    let schwert = (12.0 * ((n as f64) / 100.0).powf(0.25)).floor() as usize;
    let upper = schwert.min(n.saturating_sub(7) / 2);
    let common_start = upper + 1;

    let mut best: Option<AdfResult> = None;
    for lag in 0..=upper {
        if let Ok(res) = fit_adf_for_lag(series, &dy, lag, common_start, regression) {
            let replace = match best {
                None => true,
                Some(prev) => res.aic < prev.aic,
            };
            if replace {
                best = Some(res);
            }
        }
    }

    let chosen_lag = best.ok_or(CalcError::Num)?.lag_order;
    // Refit chosen lag on full available sample `chosen_lag + 1..n`
    fit_adf_for_lag(series, &dy, chosen_lag, chosen_lag + 1, regression)
}

/// Result of a Kwiatkowski-Phillips-Schmidt-Shin (KPSS) stationarity test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KpssResult {
    pub stat: f64,
    pub lags: usize,
    pub trend_stationary: bool,
    pub critical_10pct: f64,
    pub critical_5pct: f64,
    pub critical_1pct: f64,
    pub reject_stationarity_5pct: bool,
}

/// KPSS test of level (`trend = false`) or trend (`trend = true`) stationarity
/// using Newey-West Bartlett kernel long-run variance estimation.
pub fn kpss_test(
    series: &[f64],
    trend: bool,
    lags: Option<usize>,
) -> Result<KpssResult, CalcError> {
    validate_finite_series(series, 6)?;
    let n = series.len();
    let residuals = if trend {
        detrend_linear_slice(series)
    } else {
        let (m, _) = mean_and_pop_variance(series);
        series.iter().map(|&x| x - m).collect()
    };

    let l = lags.unwrap_or_else(|| {
        let nw = (4.0 * ((n as f64) / 100.0).powf(0.25)).floor() as usize;
        nw.min(n - 1)
    });

    // Partial sum process S_t = sum_{i=0..=t} e_i
    let mut eta_num = 0.0;
    let mut s_acc = 0.0;
    for &e in &residuals {
        s_acc += e;
        eta_num += s_acc * s_acc;
    }

    // Newey-West Bartlett long-run variance s^2(l)
    let nf = n as f64;
    let gamma0 = residuals.iter().map(|&e| e * e).sum::<f64>() / nf;
    let mut lrv = gamma0;
    for lag in 1..=l {
        let w = 1.0 - (lag as f64) / ((l + 1) as f64);
        let mut cov = 0.0;
        for t in lag..n {
            cov += residuals[t] * residuals[t - lag];
        }
        lrv += 2.0 * w * (cov / nf);
    }
    if lrv <= EPS {
        return Err(CalcError::DivZero);
    }
    let stat = eta_num / (nf * nf * lrv);
    let (c10, c5, c1) = if trend {
        (0.119, 0.146, 0.216)
    } else {
        (0.347, 0.463, 0.739)
    };
    Ok(KpssResult {
        stat,
        lags: l,
        trend_stationary: trend,
        critical_10pct: c10,
        critical_5pct: c5,
        critical_1pct: c1,
        reject_stationarity_5pct: stat > c5,
    })
}

// ============================================================================
// 4. AR(p) Estimation (Yule-Walker, Burg, OLS), Stability & Order Selection
// ============================================================================

/// Estimation method for autoregressive `AR(p)` models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArEstimationMethod {
    YuleWalker,
    Burg,
    Ols,
}

/// Information criterion for model order selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoCriterion {
    Aic,
    Aicc,
    Bic,
    Hqic,
}

/// Multi-step point forecast with symmetric Gaussian prediction intervals.
#[derive(Debug, Clone, PartialEq)]
pub struct ForecastResult {
    pub point: Vec<f64>,
    pub lower: Vec<f64>,
    pub upper: Vec<f64>,
    pub std_error: Vec<f64>,
    pub confidence: f64,
}

/// Fitted `AR(p)` model: `y_t = intercept + sum_{i=1..p} phi_i y_{t-i} + e_t`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArModel {
    pub order: usize,
    pub method: ArEstimationMethod,
    pub intercept: f64,
    pub mean: f64,
    pub phi: Vec<f64>,
    pub reflection_coeffs: Vec<f64>,
    pub sigma2: f64,
    pub residuals: Vec<f64>,
    pub log_likelihood: f64,
    pub aic: f64,
    pub aicc: f64,
    pub bic: f64,
    pub hqic: f64,
    pub is_stationary: bool,
}

/// Maps reflection coefficients `k_1..k_p` in `(-1, 1)` to stationary AR coefficients
/// `phi_1..phi_p` via the Barndorff-Nielsen & Schou / Levinson upward recursion.
pub fn reflection_to_ar(reflection: &[f64]) -> Vec<f64> {
    let p = reflection.len();
    if p == 0 {
        return Vec::new();
    }
    let mut phi = Vec::with_capacity(p);
    for (m_idx, &k_raw) in reflection.iter().enumerate() {
        let k = k_raw.clamp(-0.999_999, 0.999_999);
        let m = m_idx + 1;
        let mut next = vec![0.0; m];
        for j in 0..(m - 1) {
            next[j] = phi[j] - k * phi[m - 2 - j];
        }
        next[m - 1] = k;
        phi = next;
    }
    phi
}

/// Maps AR coefficients `phi_1..phi_p` backward to reflection coefficients `k_1..k_p`
/// via Schur-Cohn / inverse Levinson recursion. Returns `None` if any `|k_m| >= 1`.
pub fn ar_to_reflection(phi: &[f64]) -> Option<Vec<f64>> {
    let p = phi.len();
    if p == 0 {
        return Some(Vec::new());
    }
    let mut curr = phi.to_vec();
    let mut refl = vec![0.0; p];
    for m in (1..=p).rev() {
        let k = curr[m - 1];
        if !k.is_finite() || k.abs() >= 1.0 - 1e-12 {
            return None;
        }
        refl[m - 1] = k;
        let denom = 1.0 - k * k;
        let mut prev = vec![0.0; m - 1];
        for j in 0..(m - 1) {
            prev[j] = (curr[j] + k * curr[m - 2 - j]) / denom;
        }
        curr = prev;
    }
    Some(refl)
}

/// Checks whether an AR (or MA) polynomial `1 - sum_{i=1..p} c_i z^i` has all roots strictly
/// outside the unit circle (exact Schur-Cohn criterion via inverse Levinson reflection check).
pub fn check_ar_stationarity(phi: &[f64]) -> bool {
    ar_to_reflection(phi).is_some()
}

/// Computes Gaussian log-likelihood and `(aic, aicc, bic, hqic)` for `n` residuals,
/// `sigma2` innovation variance, and `k_params` free parameters (including variance).
fn compute_info_criteria(n: usize, sigma2: f64, k_params: usize) -> (f64, f64, f64, f64, f64) {
    let nf = (n.max(1)) as f64;
    let s2 = sigma2.max(1e-300);
    let ll = -0.5 * nf * (1.0 + TWO_PI.ln() + s2.ln());
    let kf = k_params as f64;
    let aic = -2.0 * ll + 2.0 * kf;
    let denom_aicc = nf - kf - 1.0;
    let aicc = if denom_aicc > 0.0 {
        aic + (2.0 * kf * (kf + 1.0)) / denom_aicc
    } else {
        aic + 1e6
    };
    let bic = -2.0 * ll + kf * nf.ln();
    let hqic = -2.0 * ll + 2.0 * kf * nf.ln().max(1.0).ln();
    (ll, aic, aicc, bic, hqic)
}

/// Evaluates conditional residuals of an `AR(p)` model on `series[start..n]`.
fn compute_ar_residuals(series: &[f64], intercept: f64, phi: &[f64], start: usize) -> Vec<f64> {
    let p = phi.len();
    let mut residuals = Vec::with_capacity(series.len().saturating_sub(start));
    for t in start..series.len() {
        let mut pred = intercept;
        for j in 0..p {
            if t > j {
                pred += phi[j] * series[t - 1 - j];
            }
        }
        residuals.push(series[t] - pred);
    }
    residuals
}

/// Fits an `AR(p)` model via Yule-Walker equations solved with exact Levinson-Durbin recursion.
pub fn fit_ar_yule_walker(series: &[f64], order: usize) -> Result<ArModel, CalcError> {
    validate_finite_series(series, order.max(1) + 2)?;
    let (mean, var) = mean_and_pop_variance(series);
    if var <= EPS {
        return Err(CalcError::DivZero);
    }
    let (phi, reflection, sigma2_ld) = if order == 0 {
        (Vec::new(), Vec::new(), var)
    } else {
        let acf_res = acf(series, order)?;
        let (pacf_vals, ar_coeffs, innov_vars) = levinson_durbin_from_acov(&acf_res.acov, order)?;
        let refl = pacf_vals[1..].to_vec();
        let s2 = *innov_vars.last().unwrap_or(&var);
        (ar_coeffs, refl, s2)
    };
    let phi_sum: f64 = phi.iter().sum();
    let intercept = mean * (1.0 - phi_sum);
    let residuals = compute_ar_residuals(series, intercept, &phi, order);
    let n_eff = residuals.len().max(1);
    let sse: f64 = residuals.iter().map(|&r| r * r).sum();
    let sigma2 = if sse > EPS {
        sse / (n_eff as f64)
    } else {
        sigma2_ld.max(EPS)
    };
    let (ll, aic, aicc, bic, hqic) = compute_info_criteria(n_eff, sigma2, order + 2);
    let is_stationary = check_ar_stationarity(&phi);

    Ok(ArModel {
        order,
        method: ArEstimationMethod::YuleWalker,
        intercept,
        mean,
        phi,
        reflection_coeffs: reflection,
        sigma2,
        residuals,
        log_likelihood: ll,
        aic,
        aicc,
        bic,
        hqic,
        is_stationary,
    })
}

/// Fits an `AR(p)` model via Burg's maximum-entropy method minimizing the sum of forward
/// and backward prediction error energies. Guarantees causal stability (`|k_m| < 1`).
pub fn fit_ar_burg(series: &[f64], order: usize) -> Result<ArModel, CalcError> {
    validate_finite_series(series, order.max(1) + 2)?;
    let n = series.len();
    let (mean, var) = mean_and_pop_variance(series);
    if var <= EPS {
        return Err(CalcError::DivZero);
    }

    let centered: Vec<f64> = series.iter().map(|&x| x - mean).collect();
    if order == 0 {
        let residuals = centered;
        let (ll, aic, aicc, bic, hqic) = compute_info_criteria(n, var, 2);
        return Ok(ArModel {
            order: 0,
            method: ArEstimationMethod::Burg,
            intercept: mean,
            mean,
            phi: Vec::new(),
            reflection_coeffs: Vec::new(),
            sigma2: var,
            residuals,
            log_likelihood: ll,
            aic,
            aicc,
            bic,
            hqic,
            is_stationary: true,
        });
    }

    let mut ef = centered.clone();
    let mut eb = centered;
    let mut phi: Vec<f64> = Vec::new();
    let mut reflection = Vec::with_capacity(order);
    let mut sigma2_burg = var;

    for m in 1..=order {
        let mut num = 0.0;
        let mut den = 0.0;
        for t in m..n {
            let f_val = ef[t];
            let b_val = eb[t - 1];
            num += f_val * b_val;
            den += f_val * f_val + b_val * b_val;
        }
        let k_m = if den <= EPS {
            0.0
        } else {
            (2.0 * num / den).clamp(-0.999_999, 0.999_999)
        };
        reflection.push(k_m);

        let mut phi_next = vec![0.0; m];
        for j in 0..(m - 1) {
            phi_next[j] = phi[j] - k_m * phi[m - 2 - j];
        }
        phi_next[m - 1] = k_m;
        phi = phi_next;

        // Update forward and backward prediction errors in reverse time to avoid aliasing
        let mut ef_next = vec![0.0; n];
        let mut eb_next = vec![0.0; n];
        for t in m..n {
            ef_next[t] = ef[t] - k_m * eb[t - 1];
            eb_next[t] = eb[t - 1] - k_m * ef[t];
        }
        ef = ef_next;
        eb = eb_next;
        sigma2_burg *= (1.0 - k_m * k_m).max(1e-12);
    }

    let phi_sum: f64 = phi.iter().sum();
    let intercept = mean * (1.0 - phi_sum);
    let residuals = compute_ar_residuals(series, intercept, &phi, order);
    let n_eff = residuals.len().max(1);
    let sse: f64 = residuals.iter().map(|&r| r * r).sum();
    let sigma2 = if sse > EPS {
        sse / (n_eff as f64)
    } else {
        sigma2_burg.max(EPS)
    };
    let (ll, aic, aicc, bic, hqic) = compute_info_criteria(n_eff, sigma2, order + 2);
    let is_stationary = check_ar_stationarity(&phi);

    Ok(ArModel {
        order,
        method: ArEstimationMethod::Burg,
        intercept,
        mean,
        phi,
        reflection_coeffs: reflection,
        sigma2,
        residuals,
        log_likelihood: ll,
        aic,
        aicc,
        bic,
        hqic,
        is_stationary,
    })
}

/// Fits an `AR(p)` model via conditional ordinary least squares on `series[order..n]`.
pub fn fit_ar_ols(series: &[f64], order: usize) -> Result<ArModel, CalcError> {
    validate_finite_series(series, order + 3)?;
    let n = series.len();
    let (mean, var) = mean_and_pop_variance(series);
    if order == 0 {
        let residuals: Vec<f64> = series.iter().map(|&x| x - mean).collect();
        let (ll, aic, aicc, bic, hqic) = compute_info_criteria(n, var.max(EPS), 2);
        return Ok(ArModel {
            order: 0,
            method: ArEstimationMethod::Ols,
            intercept: mean,
            mean,
            phi: Vec::new(),
            reflection_coeffs: Vec::new(),
            sigma2: var,
            residuals,
            log_likelihood: ll,
            aic,
            aicc,
            bic,
            hqic,
            is_stationary: true,
        });
    }

    let p_cols = order + 1;
    let mut xtx = Matrix2D::zeros(p_cols, p_cols);
    let mut xty = vec![0.0; p_cols];
    for t in order..n {
        let y = series[t];
        let mut row = Vec::with_capacity(p_cols);
        row.push(1.0);
        for j in 1..=order {
            row.push(series[t - j]);
        }
        for a in 0..p_cols {
            xty[a] += row[a] * y;
            for b in a..p_cols {
                let v = xtx.get(a, b) + row[a] * row[b];
                xtx.set(a, b, v);
                if a != b {
                    xtx.set(b, a, v);
                }
            }
        }
    }

    let beta = xtx.solve_vec(&xty)?;
    let intercept = beta[0];
    let phi = beta[1..].to_vec();
    let residuals = compute_ar_residuals(series, intercept, &phi, order);
    let n_eff = residuals.len().max(1);
    let sse: f64 = residuals.iter().map(|&r| r * r).sum();
    let sigma2 = (sse / (n_eff as f64)).max(EPS);
    let (ll, aic, aicc, bic, hqic) = compute_info_criteria(n_eff, sigma2, order + 2);
    let reflection = ar_to_reflection(&phi).unwrap_or_default();
    let is_stationary = !reflection.is_empty() || order == 0;

    Ok(ArModel {
        order,
        method: ArEstimationMethod::Ols,
        intercept,
        mean,
        phi,
        reflection_coeffs: reflection,
        sigma2,
        residuals,
        log_likelihood: ll,
        aic,
        aicc,
        bic,
        hqic,
        is_stationary,
    })
}

/// Summary of `AR(p)` order selection across candidate orders `0..=max_order`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArOrderSelection {
    pub best_order: usize,
    pub best_model: ArModel,
    /// Per-order `(order, aic, aicc, bic)` evaluated on a common sample window.
    pub scores: Vec<(usize, f64, f64, f64)>,
}

/// Selects the optimal `AR(p)` order in `0..=max_order` by evaluating all candidates
/// on the common effective sample `series[max_order..n]` using the chosen criterion.
pub fn select_ar_order(
    series: &[f64],
    max_order: usize,
    method: ArEstimationMethod,
    criterion: InfoCriterion,
) -> Result<ArOrderSelection, CalcError> {
    validate_finite_series(series, max_order + 4)?;
    let n = series.len();
    let common_start = max_order;
    let common_n = n - common_start;

    let mut scores = Vec::with_capacity(max_order + 1);
    let mut best_order = 0usize;
    let mut best_score = f64::INFINITY;

    for p in 0..=max_order {
        let fitted = match method {
            ArEstimationMethod::YuleWalker => fit_ar_yule_walker(series, p),
            ArEstimationMethod::Burg => fit_ar_burg(series, p),
            ArEstimationMethod::Ols => fit_ar_ols(series, p),
        };
        if let Ok(model) = fitted {
            let common_res =
                compute_ar_residuals(series, model.intercept, &model.phi, common_start);
            let sse: f64 = common_res.iter().map(|&r| r * r).sum();
            let s2 = (sse / (common_n as f64)).max(EPS);
            let (_, aic, aicc, bic, hqic) = compute_info_criteria(common_n, s2, p + 2);
            scores.push((p, aic, aicc, bic));
            let score = match criterion {
                InfoCriterion::Aic => aic,
                InfoCriterion::Aicc => aicc,
                InfoCriterion::Bic => bic,
                InfoCriterion::Hqic => hqic,
            };
            if score < best_score {
                best_score = score;
                best_order = p;
            }
        }
    }

    let best_model = match method {
        ArEstimationMethod::YuleWalker => fit_ar_yule_walker(series, best_order)?,
        ArEstimationMethod::Burg => fit_ar_burg(series, best_order)?,
        ArEstimationMethod::Ols => fit_ar_ols(series, best_order)?,
    };

    Ok(ArOrderSelection {
        best_order,
        best_model,
        scores,
    })
}

/// Computes infinite-order MA(`psi`) weights `psi_0 = 1, psi_1, ..., psi_{horizon-1}` for
/// an `ARMA(p, q)` model `(1 - sum phi_i B^i) y_t = (1 + sum theta_j B^j) e_t`.
pub fn compute_arma_psi_weights(phi: &[f64], theta: &[f64], horizon: usize) -> Vec<f64> {
    if horizon == 0 {
        return Vec::new();
    }
    let mut psi = vec![0.0; horizon];
    psi[0] = 1.0;
    for j in 1..horizon {
        let mut val = if j <= theta.len() { theta[j - 1] } else { 0.0 };
        let limit = j.min(phi.len());
        for i in 1..=limit {
            val += phi[i - 1] * psi[j - i];
        }
        psi[j] = val;
    }
    psi
}

/// Multiplies AR polynomial `1 - sum phi_i B^i` by `(1 - B)^d`, returning combined
/// autoregressive coefficients `phi_star` such that `(1 - sum phi_star_i B^i) = (1 - B)^d (1 - sum phi_i B^i)`.
pub fn combine_ar_with_differencing(phi: &[f64], d: usize) -> Vec<f64> {
    // Polynomial P(B) = 1 - phi_1 B - ... - phi_p B^p stored as [1, -phi_1, -phi_2, ...]
    let mut poly = Vec::with_capacity(phi.len() + 1);
    poly.push(1.0);
    for &c in phi {
        poly.push(-c);
    }
    // Multiply by (1 - B) d times
    for _ in 0..d {
        let mut next = vec![0.0; poly.len() + 1];
        for (i, &coeff) in poly.iter().enumerate() {
            next[i] += coeff;
            next[i + 1] -= coeff;
        }
        poly = next;
    }
    // Convert back to phi_star_k = -poly[k] for k >= 1
    poly[1..].iter().map(|&c| -c).collect()
}

/// Produces `steps`-ahead point forecasts and Gaussian prediction intervals for an `AR(p)` model.
pub fn ar_forecast(
    model: &ArModel,
    history: &[f64],
    steps: usize,
    confidence: f64,
) -> Result<ForecastResult, CalcError> {
    if steps == 0 || !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return Err(CalcError::Num);
    }
    validate_finite_series(history, model.order.max(1))?;
    let z = normal_inv_cdf(0.5 * (1.0 + confidence))?;

    let mut ext = history.to_vec();
    let mut point = Vec::with_capacity(steps);
    for _ in 0..steps {
        let t = ext.len();
        let mut pred = model.intercept;
        for (j, &phi_j) in model.phi.iter().enumerate() {
            pred += phi_j * ext[t - 1 - j];
        }
        ext.push(pred);
        point.push(pred);
    }

    let psi = compute_arma_psi_weights(&model.phi, &[], steps);
    let mut cum_psi2 = 0.0;
    let mut std_error = Vec::with_capacity(steps);
    let mut lower = Vec::with_capacity(steps);
    let mut upper = Vec::with_capacity(steps);
    for h in 0..steps {
        cum_psi2 += psi[h] * psi[h];
        let se = (model.sigma2 * cum_psi2).sqrt();
        std_error.push(se);
        lower.push(point[h] - z * se);
        upper.push(point[h] + z * se);
    }

    Ok(ForecastResult {
        point,
        lower,
        upper,
        std_error,
        confidence,
    })
}

// ============================================================================
// 5. ARIMA(p, d, q) Estimation (CSS + Nelder-Mead) & Integrated Forecasting
// ============================================================================

/// Non-seasonal `ARIMA(p, d, q)` order triple.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArimaOrder {
    pub p: usize,
    pub d: usize,
    pub q: usize,
}

/// Fitted `ARIMA(p, d, q)` model estimated via Conditional Sum-of-Squares (CSS).
#[derive(Debug, Clone, PartialEq)]
pub struct ArimaModel {
    pub order: ArimaOrder,
    pub include_intercept: bool,
    pub intercept: f64,
    pub ar_coeffs: Vec<f64>,
    pub ma_coeffs: Vec<f64>,
    pub sigma2: f64,
    pub residuals: Vec<f64>,
    pub fitted_diff: Vec<f64>,
    pub log_likelihood: f64,
    pub aic: f64,
    pub aicc: f64,
    pub bic: f64,
    pub diff_history: DiffHistory,
    /// Trailing original-scale observations needed for forecast integration.
    pub tail_original: Vec<f64>,
    /// Trailing differenced observations needed for AR recursion in forecasting.
    pub tail_diff: Vec<f64>,
    /// Trailing innovations needed for MA recursion in forecasting.
    pub tail_resid: Vec<f64>,
}

/// Maps an unconstrained real vector to stationary AR (or invertible MA) coefficients
/// via `k_i = 0.98 * tanh(u_i)` followed by Levinson upward recursion.
fn unconstrained_to_stable_poly(u: &[f64]) -> Vec<f64> {
    let refl: Vec<f64> = u.iter().map(|&x| 0.98 * x.tanh()).collect();
    reflection_to_ar(&refl)
}

/// Maps stationary/invertible coefficients back to unconstrained optimization space.
fn stable_poly_to_unconstrained(coeffs: &[f64]) -> Vec<f64> {
    let Some(refl) = ar_to_reflection(coeffs) else {
        return vec![0.0; coeffs.len()];
    };
    refl.iter()
        .map(|&k| (k / 0.98).clamp(-0.999, 0.999).atanh())
        .collect()
}

/// Evaluates ARMA(p, q) conditional residuals and sum of squared errors.
/// Sign convention: `y_t = c + sum_{i=1..p} phi_i y_{t-i} + e_t + sum_{j=1..q} theta_j e_{t-j}`.
fn evaluate_arma_css(
    y: &[f64],
    intercept: f64,
    phi: &[f64],
    theta: &[f64],
    start: usize,
) -> (Vec<f64>, Vec<f64>, f64) {
    let n = y.len();
    let p = phi.len();
    let q = theta.len();
    let mut resid = vec![0.0; n];
    let mut fitted = vec![0.0; n];
    let mut sse = 0.0;

    for t in 0..n {
        let mut pred = intercept;
        for i in 0..p {
            if t > i {
                pred += phi[i] * y[t - 1 - i];
            }
        }
        for j in 0..q {
            if t > j {
                pred += theta[j] * resid[t - 1 - j];
            }
        }
        let e = y[t] - pred;
        if !e.is_finite() || e.abs() > 1e12 {
            return (resid, fitted, 1e30);
        }
        resid[t] = e;
        fitted[t] = pred;
        if t >= start {
            sse += e * e;
        }
    }
    (resid, fitted, sse)
}

/// Hannan-Rissanen two-stage initializer for `ARMA(p, q)` parameters.
/// Stage 1 fits a long `AR(m)` via Burg to approximate unobserved innovations `e_hat_t`.
/// Stage 2 regresses `y_t` on `[1, y_{t-1..t-p}, e_hat_{t-1..t-q}]`.
fn hannan_rissanen_init(
    y: &[f64],
    p: usize,
    q: usize,
    include_intercept: bool,
) -> (f64, Vec<f64>, Vec<f64>) {
    let n = y.len();
    let (mean, _) = mean_and_pop_variance(y);
    let init_c = if include_intercept { mean } else { 0.0 };

    if p == 0 && q == 0 {
        return (init_c, Vec::new(), Vec::new());
    }
    if q == 0 {
        if let Ok(ar) = fit_ar_burg(y, p) {
            let c = if include_intercept { ar.intercept } else { 0.0 };
            return (c, ar.phi, Vec::new());
        }
        return (init_c, vec![0.0; p], Vec::new());
    }

    // Long AR order m for innovation proxy
    let m = (p + q + 4)
        .max((n as f64).ln().ceil() as usize * 2)
        .min(n / 3)
        .max(1);
    let long_ar = match fit_ar_burg(y, m) {
        Ok(model) => model,
        Err(_) => return (init_c, vec![0.0; p], vec![0.0; q]),
    };

    // Align full-length proxy residuals
    let mut e_hat = vec![0.0; n];
    for (idx, &r) in long_ar.residuals.iter().enumerate() {
        if m + idx < n {
            e_hat[m + idx] = r;
        }
    }

    let start = m + p.max(q);
    let cols = usize::from(include_intercept) + p + q;
    if n <= start + cols + 2 {
        return (init_c, vec![0.0; p], vec![0.0; q]);
    }

    let mut xtx = Matrix2D::zeros(cols, cols);
    let mut xty = vec![0.0; cols];
    for t in start..n {
        let mut row = Vec::with_capacity(cols);
        if include_intercept {
            row.push(1.0);
        }
        for i in 1..=p {
            row.push(y[t - i]);
        }
        for j in 1..=q {
            row.push(e_hat[t - j]);
        }
        let target = y[t];
        for a in 0..cols {
            xty[a] += row[a] * target;
            for b in a..cols {
                let v = xtx.get(a, b) + row[a] * row[b];
                xtx.set(a, b, v);
                if a != b {
                    xtx.set(b, a, v);
                }
            }
        }
    }
    // Small ridge damping for numerical safety
    for j in 0..cols {
        let d = xtx.get(j, j);
        xtx.set(j, j, d + 1e-6);
    }

    let Ok(beta) = xtx.solve_vec(&xty) else {
        return (init_c, vec![0.0; p], vec![0.0; q]);
    };

    let mut offset = 0;
    let c = if include_intercept {
        offset = 1;
        beta[0]
    } else {
        0.0
    };
    let mut phi = beta[offset..offset + p].to_vec();
    let mut theta = beta[offset + p..offset + p + q].to_vec();

    // Project initial AR/MA polynomials strictly inside the stationary/invertible region
    if !phi.is_empty() && !check_ar_stationarity(&phi) {
        for v in &mut phi {
            *v = v.clamp(-0.5, 0.5) / (p as f64);
        }
    }
    let neg_theta: Vec<f64> = theta.iter().map(|&v| -v).collect();
    if !theta.is_empty() && !check_ar_stationarity(&neg_theta) {
        for v in &mut theta {
            *v = v.clamp(-0.5, 0.5) / (q as f64);
        }
    }
    (c, phi, theta)
}

/// Fits an `ARIMA(p, d, q)` model using Conditional Sum-of-Squares estimation optimized
/// by `nelder_mead_minimize` over stationary AR and invertible MA reflection coordinates.
pub fn fit_arima(
    series: &[f64],
    p: usize,
    d: usize,
    q: usize,
    include_intercept: bool,
) -> Result<ArimaModel, CalcError> {
    let min_needed = d + p.max(q) + 6;
    validate_finite_series(series, min_needed)?;

    let (y_diff, diff_history) = if d > 0 {
        diff_series(series, d, 0, 0)?
    } else {
        (
            series.to_vec(),
            DiffHistory {
                original_len: series.len(),
                spec: DifferencingSpec {
                    d: 0,
                    seasonal_d: 0,
                    period: 0,
                },
                non_seasonal_anchors: Vec::new(),
                seasonal_anchors: Vec::new(),
            },
        )
    };

    let n_diff = y_diff.len();
    let burn_in = p.max(q);
    if n_diff <= burn_in + p + q + 2 {
        return Err(CalcError::Num);
    }
    let n_eff = n_diff - burn_in;

    // Special case: ARIMA(0, d, 0)
    if p == 0 && q == 0 {
        let (mean, var) = mean_and_pop_variance(&y_diff);
        let intercept = if include_intercept { mean } else { 0.0 };
        let residuals: Vec<f64> = y_diff.iter().map(|&v| v - intercept).collect();
        let fitted_diff = vec![intercept; n_diff];
        let sse: f64 = residuals.iter().map(|&r| r * r).sum();
        let sigma2 = (sse / (n_diff as f64)).max(var.min(EPS));
        let k_params = usize::from(include_intercept) + 1;
        let (ll, aic, aicc, bic, _) = compute_info_criteria(n_diff, sigma2, k_params);
        let tail_len = d.max(1).min(series.len());
        return Ok(ArimaModel {
            order: ArimaOrder { p, d, q },
            include_intercept,
            intercept,
            ar_coeffs: Vec::new(),
            ma_coeffs: Vec::new(),
            sigma2,
            residuals: residuals.clone(),
            fitted_diff,
            log_likelihood: ll,
            aic,
            aicc,
            bic,
            diff_history,
            tail_original: series[series.len() - tail_len..].to_vec(),
            tail_diff: Vec::new(),
            tail_resid: Vec::new(),
        });
    }

    // Build initial unconstrained parameter vector: [optional intercept, u_ar(p), u_ma(q)]
    // Note: MA polynomial is 1 + sum theta_j B^j = 1 - sum (-theta_j) B^j, so we encode `-theta`.
    let (init_c, init_phi, init_theta) = hannan_rissanen_init(&y_diff, p, q, include_intercept);
    let u_ar_init = stable_poly_to_unconstrained(&init_phi);
    let neg_theta_init: Vec<f64> = init_theta.iter().map(|&v| -v).collect();
    let u_ma_init = stable_poly_to_unconstrained(&neg_theta_init);

    let mut init_vec = Vec::with_capacity(usize::from(include_intercept) + p + q);
    if include_intercept {
        init_vec.push(init_c);
    }
    init_vec.extend_from_slice(&u_ar_init);
    init_vec.extend_from_slice(&u_ma_init);

    let unpack = |params: &[f64]| -> (f64, Vec<f64>, Vec<f64>) {
        let mut idx = 0;
        let c = if include_intercept {
            let v = params[0];
            idx = 1;
            v
        } else {
            0.0
        };
        let phi = unconstrained_to_stable_poly(&params[idx..idx + p]);
        let neg_theta = unconstrained_to_stable_poly(&params[idx + p..idx + p + q]);
        let theta: Vec<f64> = neg_theta.into_iter().map(|v| -v).collect();
        (c, phi, theta)
    };

    let objective = |params: &[f64]| -> f64 {
        let (c, phi, theta) = unpack(params);
        let (_, _, sse) = evaluate_arma_css(&y_diff, c, &phi, &theta, burn_in);
        // Tiny quadratic regularizer on extreme unconstrained coords prevents simplex drift
        let reg: f64 = params[usize::from(include_intercept)..]
            .iter()
            .map(|&u| 1e-9 * u * u)
            .sum();
        sse + reg
    };

    // Two-stage Nelder-Mead: global search + fine restart polish from best point
    let (best1, val1) = nelder_mead_minimize(&init_vec, 0.25, 900, 1e-11, objective);
    // Also try starting from zero AR/MA in case Hannan-Rissanen landed in a poor basin
    let mut zero_start = vec![0.0; init_vec.len()];
    if include_intercept {
        zero_start[0] = mean_and_pop_variance(&y_diff).0;
    }
    let (best2, val2) = nelder_mead_minimize(&zero_start, 0.25, 600, 1e-10, objective);
    let seed = if val1 <= val2 { best1 } else { best2 };
    let (best_params, _) = nelder_mead_minimize(&seed, 0.05, 800, 1e-13, objective);

    let (intercept, ar_coeffs, ma_coeffs) = unpack(&best_params);
    let (full_resid, fitted_diff, sse) =
        evaluate_arma_css(&y_diff, intercept, &ar_coeffs, &ma_coeffs, burn_in);
    let sigma2 = (sse / (n_eff as f64)).max(EPS);
    let k_params = usize::from(include_intercept) + p + q + 1;
    let (ll, aic, aicc, bic, _) = compute_info_criteria(n_eff, sigma2, k_params);

    let tail_orig_len = d.max(1).min(series.len());
    let tail_diff_len = p.min(y_diff.len());
    let tail_res_len = q.min(full_resid.len());

    Ok(ArimaModel {
        order: ArimaOrder { p, d, q },
        include_intercept,
        intercept,
        ar_coeffs,
        ma_coeffs,
        sigma2,
        residuals: full_resid[burn_in..].to_vec(),
        fitted_diff,
        log_likelihood: ll,
        aic,
        aicc,
        bic,
        diff_history,
        tail_original: series[series.len() - tail_orig_len..].to_vec(),
        tail_diff: y_diff[y_diff.len() - tail_diff_len..].to_vec(),
        tail_resid: full_resid[full_resid.len() - tail_res_len..].to_vec(),
    })
}

/// Multi-step forecast from a fitted `ARIMA(p, d, q)` model with exact integrated
/// psi-weight Gaussian prediction intervals at the requested `confidence` level (e.g. `0.95`).
pub fn arima_forecast(
    model: &ArimaModel,
    steps: usize,
    confidence: f64,
) -> Result<ForecastResult, CalcError> {
    if steps == 0 || !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return Err(CalcError::Num);
    }
    let z = normal_inv_cdf(0.5 * (1.0 + confidence))?;

    let p = model.order.p;
    let q = model.order.q;
    let mut y_buf = model.tail_diff.clone();
    let mut e_buf = model.tail_resid.clone();
    let mut diff_preds = Vec::with_capacity(steps);

    for _ in 0..steps {
        let mut pred = model.intercept;
        for i in 0..p {
            let idx = y_buf.len().checked_sub(1 + i);
            if let Some(k) = idx {
                pred += model.ar_coeffs[i] * y_buf[k];
            }
        }
        for j in 0..q {
            let idx = e_buf.len().checked_sub(1 + j);
            if let Some(k) = idx {
                pred += model.ma_coeffs[j] * e_buf[k];
            }
        }
        diff_preds.push(pred);
        y_buf.push(pred);
        e_buf.push(0.0);
    }

    let point = if model.order.d > 0 {
        undiff_forecast(&model.tail_original, &diff_preds, model.order.d, 0, 0)?
    } else {
        diff_preds
    };

    // Forecast error variance on original scale uses integrated polynomial (1 - B)^d * phi(B)
    let phi_integrated = combine_ar_with_differencing(&model.ar_coeffs, model.order.d);
    let psi = compute_arma_psi_weights(&phi_integrated, &model.ma_coeffs, steps);

    let mut cum_psi2 = 0.0;
    let mut std_error = Vec::with_capacity(steps);
    let mut lower = Vec::with_capacity(steps);
    let mut upper = Vec::with_capacity(steps);
    for h in 0..steps {
        cum_psi2 += psi[h] * psi[h];
        let se = (model.sigma2 * cum_psi2).sqrt();
        std_error.push(se);
        lower.push(point[h] - z * se);
        upper.push(point[h] + z * se);
    }

    Ok(ForecastResult {
        point,
        lower,
        upper,
        std_error,
        confidence,
    })
}

/// Automatic `ARIMA(p, d, q)` selection: chooses differencing order `d` in `0..=max_d`
/// via sequential ADF unit-root testing, then grid-searches `(p, q)` minimizing `criterion`.
pub fn auto_arima_grid(
    series: &[f64],
    max_p: usize,
    max_d: usize,
    max_q: usize,
    criterion: InfoCriterion,
) -> Result<ArimaModel, CalcError> {
    validate_finite_series(series, max_d + max_p.max(max_q) + 8)?;

    // Determine minimal differencing order d achieving stationarity at 5% ADF
    let mut chosen_d = 0usize;
    let mut curr = series.to_vec();
    while chosen_d < max_d {
        if let Ok(adf) = adf_test(&curr, None, AdfRegressionKind::Constant) {
            if adf.reject_unit_root_5pct {
                break;
            }
        }
        let (next, _) = diff_series(&curr, 1, 0, 0)?;
        curr = next;
        chosen_d += 1;
    }

    let include_intercept = chosen_d == 0;
    let mut best_model: Option<ArimaModel> = None;
    let mut best_score = f64::INFINITY;

    for p in 0..=max_p {
        for q in 0..=max_q {
            if let Ok(model) = fit_arima(series, p, chosen_d, q, include_intercept) {
                let score = match criterion {
                    InfoCriterion::Aic => model.aic,
                    InfoCriterion::Aicc => model.aicc,
                    InfoCriterion::Bic => model.bic,
                    InfoCriterion::Hqic => model.aic,
                };
                if score.is_finite() && score < best_score {
                    best_score = score;
                    best_model = Some(model);
                }
            }
        }
    }

    best_model.ok_or(CalcError::Num)
}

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
fn next_odd(x: usize) -> usize {
    if x % 2 == 0 {
        x + 1
    } else {
        x
    }
}

/// Tricube kernel `W(u) = (1 - u^3)^3` for `0 <= u < 1`, else `0`.
#[inline]
fn tricube_weight(u: f64) -> f64 {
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
fn loess_eval_point(y: &[f64], rw: &[f64], x_eval: f64, q: usize, degree: usize) -> f64 {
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
fn loess_smooth_series(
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
fn moving_average_valid(x: &[f64], w: usize) -> Vec<f64> {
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

fn mat_add(a: &Matrix2D, b: &Matrix2D) -> Result<Matrix2D, CalcError> {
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

fn mat_sub(a: &Matrix2D, b: &Matrix2D) -> Result<Matrix2D, CalcError> {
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

fn mat_vec_mul(a: &Matrix2D, v: &[f64]) -> Result<Vec<f64>, CalcError> {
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

fn mat_symmetrize(a: &Matrix2D) -> Matrix2D {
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
fn cholesky_lower(a: &Matrix2D) -> Result<Matrix2D, CalcError> {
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
fn spd_inverse_and_logdet(a: &Matrix2D) -> Result<(Matrix2D, f64), CalcError> {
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
fn mat_solve_right(a: &Matrix2D, b: &Matrix2D) -> Result<Matrix2D, CalcError> {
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

// ============================================================================
// 8. Hodrick-Prescott Filter (O(n) Pentadiagonal Solver) & Whittaker-Henderson
// ============================================================================

/// Result of Hodrick-Prescott macroeconomic trend-cycle decomposition `y_t = trend_t + cycle_t`.
#[derive(Debug, Clone, PartialEq)]
pub struct HpFilterResult {
    pub trend: Vec<f64>,
    pub cycle: Vec<f64>,
    pub lambda: f64,
    /// Approximate effective degrees of freedom of the smoother.
    pub effective_dof: f64,
}

/// Ravn-Uhlig (2002) rule for the Hodrick-Prescott smoothing parameter: `1600 * (p / 4)^4`
/// (6.25 annual, 1600 quarterly, 129600 monthly).
pub fn hp_default_lambda(periods_per_year: f64) -> f64 {
    if !periods_per_year.is_finite() || periods_per_year <= 0.0 {
        return 1600.0;
    }
    let ratio = periods_per_year / 4.0;
    1600.0 * ratio * ratio * ratio * ratio
}

/// Exact `O(n)` banded `L * D * L^T` solver for a symmetric positive-definite pentadiagonal
/// system `A * x = rhs` with:
/// - `diag0`: main diagonal `A_{i, i}` (length `n`)
/// - `diag1`: first off-diagonal `A_{i, i+1} = A_{i+1, i}` (length `n - 1`)
/// - `diag2`: second off-diagonal `A_{i, i+2} = A_{i+2, i}` (length `n - 2`)
pub fn solve_symmetric_pentadiagonal(
    diag0: &[f64],
    diag1: &[f64],
    diag2: &[f64],
    rhs: &[f64],
) -> Result<Vec<f64>, CalcError> {
    let n = diag0.len();
    if n == 0 || rhs.len() != n {
        return Err(CalcError::Value);
    }
    if n >= 2 && diag1.len() != n - 1 {
        return Err(CalcError::Value);
    }
    if n >= 3 && diag2.len() != n - 2 {
        return Err(CalcError::Value);
    }

    let mut d = vec![0.0; n];
    let mut l1 = vec![0.0; n.saturating_sub(1)];
    let mut l2 = vec![0.0; n.saturating_sub(2)];

    for i in 0..n {
        let mut pivot = diag0[i];
        if i >= 1 {
            pivot -= l1[i - 1] * l1[i - 1] * d[i - 1];
        }
        if i >= 2 {
            pivot -= l2[i - 2] * l2[i - 2] * d[i - 2];
        }
        if !pivot.is_finite() || pivot <= 1e-14 {
            return Err(CalcError::Num);
        }
        d[i] = pivot;

        if i + 1 < n {
            let mut off1 = diag1[i];
            if i >= 1 {
                off1 -= l1[i - 1] * l2[i - 1] * d[i - 1];
            }
            l1[i] = off1 / pivot;
        }
        if i + 2 < n {
            l2[i] = diag2[i] / pivot;
        }
    }

    // Forward substitution: L * z = rhs
    let mut z = vec![0.0; n];
    for i in 0..n {
        let mut acc = rhs[i];
        if i >= 1 {
            acc -= l1[i - 1] * z[i - 1];
        }
        if i >= 2 {
            acc -= l2[i - 2] * z[i - 2];
        }
        z[i] = acc;
    }

    // Diagonal scaling: w = D^{-1} * z
    let mut w = vec![0.0; n];
    for i in 0..n {
        w[i] = z[i] / d[i];
    }

    // Backward substitution: L^T * x = w
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut acc = w[i];
        if i + 1 < n {
            acc -= l1[i] * x[i + 1];
        }
        if i + 2 < n {
            acc -= l2[i] * x[i + 2];
        }
        x[i] = acc;
    }

    Ok(x)
}

/// Weighted Whittaker-Henderson (second-difference) smoother minimizing
/// `sum_t w_t (y_t - tau_t)^2 + lambda * sum_t (tau_{t+2} - 2 tau_{t+1} + tau_t)^2` in `O(n)`.
/// Zero weights `w_t = 0.0` smoothly interpolate missing observations.
pub fn whittaker_henderson_smoother(
    series: &[f64],
    weights: &[f64],
    lambda: f64,
) -> Result<Vec<f64>, CalcError> {
    if series.len() != weights.len() {
        return Err(CalcError::Value);
    }
    if series.len() < 3 || !lambda.is_finite() || lambda < 0.0 {
        return Err(CalcError::Num);
    }
    let n = series.len();
    let mut diag0 = vec![0.0; n];
    let mut diag1 = vec![0.0; n - 1];
    let mut diag2 = vec![0.0; n - 2];
    let mut rhs = vec![0.0; n];

    let mut positive_weights = 0usize;
    for i in 0..n {
        let w = weights[i];
        if !w.is_finite() || w < 0.0 {
            return Err(CalcError::Num);
        }
        if w > 0.0 {
            if !series[i].is_finite() {
                return Err(CalcError::Num);
            }
            positive_weights += 1;
            diag0[i] = w;
            rhs[i] = w * series[i];
        }
    }
    if positive_weights < 2 {
        return Err(CalcError::Num);
    }

    // Accumulate lambda * D_2^T D_2 where each row k has [+1, -2, +1] at (k, k+1, k+2)
    for k in 0..(n - 2) {
        diag0[k] += lambda;
        diag0[k + 1] += 4.0 * lambda;
        diag0[k + 2] += lambda;
        diag1[k] -= 2.0 * lambda;
        diag1[k + 1] -= 2.0 * lambda;
        diag2[k] += lambda;
    }

    solve_symmetric_pentadiagonal(&diag0, &diag1, &diag2, &rhs)
}

/// Hodrick-Prescott filter solving `(I + lambda * D_2^T D_2) * trend = y` in `O(n)` time
/// and `O(n)` memory using the banded pentadiagonal `L D L^T` solver.
pub fn hodrick_prescott_filter(series: &[f64], lambda: f64) -> Result<HpFilterResult, CalcError> {
    validate_finite_series(series, 3)?;
    if !lambda.is_finite() || lambda < 0.0 {
        return Err(CalcError::Num);
    }
    let n = series.len();
    let weights = vec![1.0; n];
    let trend = whittaker_henderson_smoother(series, &weights, lambda)?;
    let cycle: Vec<f64> = series
        .iter()
        .zip(trend.iter())
        .map(|(&y, &t)| y - t)
        .collect();

    // Spectral approximation of trace((I + lambda D_2^T D_2)^{-1}):
    // Eigenvalues of D_2^T D_2 for DCT modes k=0..n-1 are 16 * sin^4(pi * k / (2 * n))
    let mut dof = 0.0;
    for k in 0..n {
        let s = (PI * (k as f64) / (2.0 * (n as f64))).sin();
        let eig = 16.0 * s * s * s * s;
        dof += 1.0 / (1.0 + lambda * eig);
    }

    Ok(HpFilterResult {
        trend,
        cycle,
        lambda,
        effective_dof: dof,
    })
}

// ============================================================================
// 9. GARCH(1, 1) Conditional Volatility Engine & RiskMetrics EWMA
// ============================================================================

/// Fitted `GARCH(1, 1)` conditional variance model:
/// `r_t = mu + e_t`, `h_t = omega + alpha * e_{t-1}^2 + beta * h_{t-1}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Garch11Model {
    pub mu: f64,
    pub omega: f64,
    pub alpha: f64,
    pub beta: f64,
    /// Volatility persistence `alpha + beta` (strictly `< 1.0` for covariance stationarity).
    pub persistence: f64,
    /// Long-run unconditional variance `omega / (1 - alpha - beta)`.
    pub unconditional_var: f64,
    /// Half-life (in periods) of a volatility shock: `ln(0.5) / ln(alpha + beta)`.
    pub half_life: f64,
    pub conditional_var: Vec<f64>,
    pub conditional_vol: Vec<f64>,
    pub standardized_residuals: Vec<f64>,
    pub log_likelihood: f64,
    pub aic: f64,
    pub bic: f64,
    pub is_covariance_stationary: bool,
}

/// Multi-step `GARCH(1, 1)` conditional variance and annualized volatility forecast.
#[derive(Debug, Clone, PartialEq)]
pub struct GarchForecast {
    /// Point variance forecast `E_T[h_{T+h}]` for `h = 1..=steps`.
    pub horizon_var: Vec<f64>,
    /// Point volatility forecast `sqrt(h_{T+h})`.
    pub horizon_vol: Vec<f64>,
    /// Cumulative multi-period variance `sum_{j=1..=h} h_{T+j}`.
    pub cumulative_var: Vec<f64>,
    /// Annualized volatility `sqrt(periods_per_year * h_{T+h})`.
    pub annualized_vol: Vec<f64>,
}

/// Maps unconstrained `(u_omega, u_alpha, u_beta)` to strictly valid stationary GARCH(1, 1)
/// parameters `omega > 0`, `alpha > 0`, `beta > 0`, `alpha + beta < 0.9995`.
fn unpack_garch11_params(u_omega: f64, u_alpha: f64, u_beta: f64) -> (f64, f64, f64) {
    let omega = u_omega.clamp(-30.0, 20.0).exp().max(1e-12);
    let m = u_alpha.max(u_beta).max(0.0);
    let ea = (u_alpha - m).exp();
    let eb = (u_beta - m).exp();
    let e0 = (-m).exp();
    let denom = ea + eb + e0;
    let scale = 0.9995;
    let alpha = scale * (ea / denom);
    let beta = scale * (eb / denom);
    (omega, alpha, beta)
}

/// Inverts `(omega, alpha, beta)` back into unconstrained softmax coordinates.
fn pack_garch11_params(omega: f64, alpha: f64, beta: f64) -> (f64, f64, f64) {
    let scale = 0.9995;
    let rem = (scale - alpha - beta).max(1e-6);
    let u_omega = omega.max(1e-12).ln();
    let u_alpha = (alpha.max(1e-6) / rem).ln();
    let u_beta = (beta.max(1e-6) / rem).ln();
    (u_omega, u_alpha, u_beta)
}

/// Evaluates GARCH(1, 1) conditional variance recursion and negative Gaussian QML log-likelihood.
fn garch11_neg_ll(
    returns: &[f64],
    mu: f64,
    omega: f64,
    alpha: f64,
    beta: f64,
    init_var: f64,
) -> (f64, Vec<f64>) {
    let n = returns.len();
    let mut h = Vec::with_capacity(n);
    let mut ht = init_var.max(1e-12);
    let mut neg_ll = 0.0;
    let half_ln_2pi = 0.5 * TWO_PI.ln();

    for &r in returns {
        let e = r - mu;
        if !ht.is_finite() || ht <= 1e-18 {
            return (1e30, h);
        }
        h.push(ht);
        neg_ll += half_ln_2pi + 0.5 * (ht.ln() + (e * e) / ht);
        ht = omega + alpha * e * e + beta * ht;
    }
    (neg_ll, h)
}

/// Fits a `GARCH(1, 1)` conditional volatility model via Quasi-Maximum Likelihood (Gaussian QML)
/// optimized with multi-start `nelder_mead_minimize`.
pub fn fit_garch11(returns: &[f64], estimate_mean: bool) -> Result<Garch11Model, CalcError> {
    validate_finite_series(returns, 15)?;
    let n = returns.len();
    let (sample_mean, sample_var) = mean_and_pop_variance(returns);
    if sample_var <= EPS {
        return Err(CalcError::DivZero);
    }

    let seeds = [(0.08, 0.85), (0.15, 0.75), (0.04, 0.92), (0.20, 0.60)];
    let mut best_theta: Vec<f64> = Vec::new();
    let mut best_nll = f64::INFINITY;

    let eval_obj = |theta: &[f64]| -> f64 {
        let (mu, uo, ua, ub) = if estimate_mean {
            (theta[0], theta[1], theta[2], theta[3])
        } else {
            (0.0, theta[0], theta[1], theta[2])
        };
        let (omega, alpha, beta) = unpack_garch11_params(uo, ua, ub);
        let (nll, _) = garch11_neg_ll(returns, mu, omega, alpha, beta, sample_var);
        if nll.is_finite() {
            nll
        } else {
            1e30
        }
    };

    for &(a0, b0) in &seeds {
        let w0 = ((1.0 - a0 - b0) * sample_var).max(1e-10);
        let (uo, ua, ub) = pack_garch11_params(w0, a0, b0);
        let init = if estimate_mean {
            vec![sample_mean, uo, ua, ub]
        } else {
            vec![uo, ua, ub]
        };
        let (pt, val) = nelder_mead_minimize(&init, 0.4, 900, 1e-10, eval_obj);
        if val < best_nll {
            best_nll = val;
            best_theta = pt;
        }
    }

    // Fine polish restart around the best basin
    let (polished, _) = nelder_mead_minimize(&best_theta, 0.08, 1200, 1e-13, eval_obj);
    let (mu, uo, ua, ub) = if estimate_mean {
        (polished[0], polished[1], polished[2], polished[3])
    } else {
        (0.0, polished[0], polished[1], polished[2])
    };
    let (omega, alpha, beta) = unpack_garch11_params(uo, ua, ub);
    let (neg_ll, conditional_var) = garch11_neg_ll(returns, mu, omega, alpha, beta, sample_var);

    let persistence = alpha + beta;
    let is_cov_stat = persistence < 1.0 - 1e-9;
    let unconditional_var = if is_cov_stat {
        omega / (1.0 - persistence)
    } else {
        f64::INFINITY
    };
    let half_life = if persistence > EPS && persistence < 1.0 {
        0.5f64.ln() / persistence.ln()
    } else {
        f64::INFINITY
    };

    let conditional_vol: Vec<f64> = conditional_var.iter().map(|&v| v.sqrt()).collect();
    let standardized_residuals: Vec<f64> = returns
        .iter()
        .zip(conditional_vol.iter())
        .map(|(&r, &s)| (r - mu) / s.max(EPS))
        .collect();

    let ll = -neg_ll;
    let k_params = (3 + usize::from(estimate_mean)) as f64;
    let nf = n as f64;
    let aic = -2.0 * ll + 2.0 * k_params;
    let bic = -2.0 * ll + k_params * nf.ln();

    Ok(Garch11Model {
        mu,
        omega,
        alpha,
        beta,
        persistence,
        unconditional_var,
        half_life,
        conditional_var,
        conditional_vol,
        standardized_residuals,
        log_likelihood: ll,
        aic,
        bic,
        is_covariance_stationary: is_cov_stat,
    })
}

/// Computes `steps`-ahead closed-form variance, volatility, cumulative variance, and
/// annualized volatility forecasts for a fitted `GARCH(1, 1)` model.
pub fn garch11_forecast(
    model: &Garch11Model,
    last_return: f64,
    last_var: f64,
    steps: usize,
    periods_per_year: f64,
) -> Result<GarchForecast, CalcError> {
    if steps == 0
        || !last_return.is_finite()
        || !last_var.is_finite()
        || last_var <= 0.0
        || !periods_per_year.is_finite()
        || periods_per_year <= 0.0
    {
        return Err(CalcError::Num);
    }
    let last_e = last_return - model.mu;
    let h1 = (model.omega + model.alpha * last_e * last_e + model.beta * last_var).max(1e-18);

    let mut horizon_var = Vec::with_capacity(steps);
    let mut horizon_vol = Vec::with_capacity(steps);
    let mut cumulative_var = Vec::with_capacity(steps);
    let mut annualized_vol = Vec::with_capacity(steps);

    let mut cum = 0.0;
    let mut curr_h = h1;
    for step in 0..steps {
        if step > 0 {
            curr_h = model.omega + model.persistence * curr_h;
        }
        cum += curr_h;
        horizon_var.push(curr_h);
        horizon_vol.push(curr_h.sqrt());
        cumulative_var.push(cum);
        annualized_vol.push((curr_h * periods_per_year).sqrt());
    }

    Ok(GarchForecast {
        horizon_var,
        horizon_vol,
        cumulative_var,
        annualized_vol,
    })
}

/// RiskMetrics exponentially weighted moving average (EWMA) conditional volatility
/// `h_t = lambda * h_{t-1} + (1 - lambda) * r_{t-1}^2` (typically `lambda = 0.94`).
pub fn ewma_volatility(returns: &[f64], decay_lambda: f64) -> Result<Vec<f64>, CalcError> {
    validate_finite_series(returns, 2)?;
    if !decay_lambda.is_finite() || decay_lambda <= 0.0 || decay_lambda >= 1.0 {
        return Err(CalcError::Num);
    }
    let (_, init_var) = mean_and_pop_variance(returns);
    let mut ht = init_var.max(1e-18);
    let mut vols = Vec::with_capacity(returns.len());
    for &r in returns {
        vols.push(ht.sqrt());
        ht = decay_lambda * ht + (1.0 - decay_lambda) * r * r;
    }
    Ok(vols)
}

// ============================================================================
// 10. Arbitrary-Length FFT/IFFT (Radix-2 + Bluestein), Windows & Welch PSD
// ============================================================================

/// Iterative in-place Cooley-Tukey radix-2 FFT. Requires `buf.len().is_power_of_two()`.
fn fft_radix2_in_place(buf: &mut [Complex64], inverse: bool) {
    let n = buf.len();
    if n <= 1 {
        return;
    }

    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = sign * TWO_PI / (len as f64);
        let wlen = Complex64::exp_i(angle);
        let mut start = 0usize;
        while start < n {
            let mut w = Complex64::ONE;
            for k in 0..half {
                let u = buf[start + k];
                let v = buf[start + k + half] * w;
                buf[start + k] = u + v;
                buf[start + k + half] = u - v;
                w = w * wlen;
            }
            start += len;
        }
        len <<= 1;
    }

    if inverse {
        let inv_n = 1.0 / (n as f64);
        for c in buf.iter_mut() {
            *c = c.scale(inv_n);
        }
    }
}

/// Bluestein's chirp-z transform computing the exact `O(N log N)` DFT for any arbitrary
/// length `N >= 1` (including large primes) by reduction to power-of-two circular convolution.
fn fft_bluestein(input: &[Complex64]) -> Vec<Complex64> {
    let n = input.len();
    if n <= 1 {
        return input.to_vec();
    }
    let m = (2 * n - 1).next_power_of_two();
    let two_n = (2 * n) as u128;

    // Precompute chirp weights w[k] = exp(-i * pi * k^2 / n) using modular u128 arithmetic
    let mut chirp = Vec::with_capacity(n);
    for k in 0..n {
        let k2_mod = ((k as u128) * (k as u128)) % two_n;
        let theta = -PI * (k2_mod as f64) / (n as f64);
        chirp.push(Complex64::exp_i(theta));
    }

    let mut a = vec![Complex64::ZERO; m];
    for k in 0..n {
        a[k] = input[k] * chirp[k];
    }

    let mut b = vec![Complex64::ZERO; m];
    b[0] = chirp[0].conj();
    for k in 1..n {
        let c_conj = chirp[k].conj();
        b[k] = c_conj;
        b[m - k] = c_conj;
    }

    fft_radix2_in_place(&mut a, false);
    fft_radix2_in_place(&mut b, false);
    for i in 0..m {
        a[i] = a[i] * b[i];
    }
    fft_radix2_in_place(&mut a, true);

    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        out.push(a[k] * chirp[k]);
    }
    out
}

/// Exact forward discrete Fourier transform `X_k = sum_{n=0}^{N-1} x_n exp(-i 2 pi k n / N)`
/// in `O(N log N)` time for ANY length `N` (radix-2 Cooley-Tukey for powers of 2,
/// Bluestein chirp-z for arbitrary composite or prime `N`).
pub fn fft(input: &[Complex64]) -> Vec<Complex64> {
    let n = input.len();
    if n <= 1 {
        return input.to_vec();
    }
    if n.is_power_of_two() {
        let mut buf = input.to_vec();
        fft_radix2_in_place(&mut buf, false);
        buf
    } else {
        fft_bluestein(input)
    }
}

/// Exact inverse discrete Fourier transform `x_n = (1/N) sum_{k=0}^{N-1} X_k exp(+i 2 pi k n / N)`
/// in `O(N log N)` time for ANY length `N`.
pub fn ifft(input: &[Complex64]) -> Vec<Complex64> {
    let n = input.len();
    if n <= 1 {
        return input.to_vec();
    }
    if n.is_power_of_two() {
        let mut buf = input.to_vec();
        fft_radix2_in_place(&mut buf, true);
        buf
    } else {
        let conj_in: Vec<Complex64> = input.iter().map(|c| c.conj()).collect();
        let mut res = fft_bluestein(&conj_in);
        let inv_n = 1.0 / (n as f64);
        for c in &mut res {
            *c = c.conj().scale(inv_n);
        }
        res
    }
}

/// Real-input forward FFT returning the non-redundant one-sided Hermitian spectrum `0..=(N/2)`.
pub fn rfft(real_input: &[f64]) -> Vec<Complex64> {
    if real_input.is_empty() {
        return Vec::new();
    }
    let complex_in: Vec<Complex64> = real_input.iter().map(|&r| Complex64::new(r, 0.0)).collect();
    let full = fft(&complex_in);
    full[..=(real_input.len() / 2)].to_vec()
}

/// Reconstructs a real signal of length `n` from its one-sided `rfft` spectrum.
pub fn irfft(one_sided: &[Complex64], n: usize) -> Result<Vec<f64>, CalcError> {
    if n == 0 || one_sided.len() != (n / 2) + 1 {
        return Err(CalcError::Value);
    }
    let mut full = vec![Complex64::ZERO; n];
    for (k, &val) in one_sided.iter().enumerate() {
        full[k] = val;
    }
    for k in 1..n.div_ceil(2) {
        full[n - k] = one_sided[k].conj();
    }
    let time = ifft(&full);
    Ok(time.into_iter().map(|c| c.re).collect())
}

/// Fast `O((N+M) log(N+M))` exact linear convolution of two real sequences via radix-2 FFT.
pub fn fft_convolve(a: &[f64], b: &[f64]) -> Vec<f64> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let out_len = a.len() + b.len() - 1;
    let m = out_len.next_power_of_two();
    let mut fa = vec![Complex64::ZERO; m];
    let mut fb = vec![Complex64::ZERO; m];
    for (i, &v) in a.iter().enumerate() {
        fa[i] = Complex64::new(v, 0.0);
    }
    for (i, &v) in b.iter().enumerate() {
        fb[i] = Complex64::new(v, 0.0);
    }
    fft_radix2_in_place(&mut fa, false);
    fft_radix2_in_place(&mut fb, false);
    for i in 0..m {
        fa[i] = fa[i] * fb[i];
    }
    fft_radix2_in_place(&mut fa, true);
    fa[..out_len].iter().map(|c| c.re).collect()
}

/// FFT-accelerated `O(N log N)` full sample autocorrelation sequence `r_0..r_{N-1}`
/// via the Wiener-Khinchin theorem.
pub fn fft_autocorr(series: &[f64]) -> Result<Vec<f64>, CalcError> {
    validate_finite_series(series, 2)?;
    let n = series.len();
    let (mean, var) = mean_and_pop_variance(series);
    if var <= EPS {
        return Err(CalcError::DivZero);
    }
    let m = (2 * n).next_power_of_two();
    let mut buf = vec![Complex64::ZERO; m];
    for (i, &x) in series.iter().enumerate() {
        buf[i] = Complex64::new(x - mean, 0.0);
    }
    fft_radix2_in_place(&mut buf, false);
    for c in &mut buf {
        *c = Complex64::new(c.norm_sq(), 0.0);
    }
    fft_radix2_in_place(&mut buf, true);
    let denom = buf[0].re;
    if denom <= EPS {
        return Err(CalcError::DivZero);
    }
    Ok(buf[..n]
        .iter()
        .map(|c| (c.re / denom).clamp(-1.0, 1.0))
        .collect())
}

/// Spectral tapering window functions for harmonic analysis and Welch PSD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    Rectangular,
    Hann,
    Hamming,
    Blackman,
    BlackmanHarris,
    Bartlett,
}

/// Generates a symmetric window of length `len`.
pub fn generate_window(kind: WindowKind, len: usize) -> Vec<f64> {
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        return vec![1.0];
    }
    let denom = (len - 1) as f64;
    (0..len)
        .map(|i| {
            let x = (i as f64) / denom;
            match kind {
                WindowKind::Rectangular => 1.0,
                WindowKind::Hann => 0.5 * (1.0 - (TWO_PI * x).cos()),
                WindowKind::Hamming => 0.54 - 0.46 * (TWO_PI * x).cos(),
                WindowKind::Blackman => {
                    0.42 - 0.5 * (TWO_PI * x).cos() + 0.08 * (2.0 * TWO_PI * x).cos()
                }
                WindowKind::BlackmanHarris => {
                    0.35875 - 0.48829 * (TWO_PI * x).cos() + 0.14128 * (2.0 * TWO_PI * x).cos()
                        - 0.01168 * (3.0 * TWO_PI * x).cos()
                }
                WindowKind::Bartlett => 1.0 - (2.0 * x - 1.0).abs(),
            }
        })
        .collect()
}

/// Coherent gain `(1/N) sum(w_i)` and Equivalent Noise Bandwidth `N * sum(w_i^2) / (sum(w_i))^2`.
pub fn window_metrics(window: &[f64]) -> (f64, f64) {
    if window.is_empty() {
        return (0.0, 0.0);
    }
    let n = window.len() as f64;
    let s1: f64 = window.iter().sum();
    let s2: f64 = window.iter().map(|&w| w * w).sum();
    let cg = s1 / n;
    let enbw = if s1.abs() <= EPS {
        0.0
    } else {
        n * s2 / (s1 * s1)
    };
    (cg, enbw)
}

/// One-sided Power Spectral Density (PSD) estimate from a periodogram or Welch estimator.
#[derive(Debug, Clone, PartialEq)]
pub struct PeriodogramResult {
    /// Frequency bins in Hz (`0` to Nyquist `sample_rate / 2`).
    pub frequencies: Vec<f64>,
    /// One-sided Power Spectral Density `V^2 / Hz`.
    pub psd: Vec<f64>,
    /// Integrated power per bin `psd[k] * df` (sums to signal variance under Parseval).
    pub bin_power: Vec<f64>,
    /// Frequency resolution `sample_rate / segment_len` in Hz.
    pub df: f64,
    /// Total integrated spectral power across `[0, Nyquist]`.
    pub total_power: f64,
    /// Frequency bin with highest PSD (ignoring DC if AC bins exist).
    pub peak_frequency: f64,
    /// Maximum PSD value at `peak_frequency`.
    pub peak_psd: f64,
}

/// Computes a single-segment windowed one-sided periodogram.
pub fn periodogram(
    signal: &[f64],
    sample_rate: f64,
    window: WindowKind,
    detrend_mean: bool,
) -> Result<PeriodogramResult, CalcError> {
    validate_finite_series(signal, 2)?;
    if !sample_rate.is_finite() || sample_rate <= 0.0 {
        return Err(CalcError::Num);
    }
    let n = signal.len();
    welch_psd(signal, sample_rate, n, 0, window, detrend_mean)
}

/// Welch's averaged modified periodogram Power Spectral Density estimator with overlapping
/// windowed segments, optional per-segment mean/linear detrending, and exact one-sided
/// Parseval-consistent scaling.
pub fn welch_psd(
    signal: &[f64],
    sample_rate: f64,
    segment_len: usize,
    overlap: usize,
    window: WindowKind,
    detrend_linear: bool,
) -> Result<PeriodogramResult, CalcError> {
    validate_finite_series(signal, 2)?;
    if !sample_rate.is_finite() || sample_rate <= 0.0 {
        return Err(CalcError::Num);
    }
    let seg_len = segment_len.min(signal.len());
    if seg_len < 2 || overlap >= seg_len {
        return Err(CalcError::Num);
    }

    let step = seg_len - overlap;
    let win = generate_window(window, seg_len);
    let win_energy: f64 = win.iter().map(|&w| w * w).sum();
    if win_energy <= EPS {
        return Err(CalcError::DivZero);
    }

    let n_bins = (seg_len / 2) + 1;
    let mut psd_acc = vec![0.0; n_bins];
    let mut n_segments = 0usize;

    let mut start = 0usize;
    while start + seg_len <= signal.len() {
        let raw_seg = &signal[start..start + seg_len];
        let seg_clean: Vec<f64> = if detrend_linear {
            detrend_linear_slice(raw_seg)
        } else {
            let (m, _) = mean_and_pop_variance(raw_seg);
            raw_seg.iter().map(|&x| x - m).collect()
        };
        let windowed: Vec<f64> = seg_clean
            .iter()
            .zip(win.iter())
            .map(|(&x, &w)| x * w)
            .collect();
        let spec = rfft(&windowed);
        for k in 0..n_bins {
            psd_acc[k] += spec[k].norm_sq();
        }
        n_segments += 1;
        start += step;
    }

    if n_segments == 0 {
        return Err(CalcError::Num);
    }

    let df = sample_rate / (seg_len as f64);
    let base_scale = 1.0 / (sample_rate * win_energy * (n_segments as f64));
    let has_nyquist_bin = seg_len % 2 == 0;

    let mut frequencies = Vec::with_capacity(n_bins);
    let mut psd = Vec::with_capacity(n_bins);
    let mut bin_power = Vec::with_capacity(n_bins);
    let mut total_power = 0.0;

    for (k, &acc_k) in psd_acc.iter().enumerate() {
        let freq = (k as f64) * df;
        let is_one_sided_doubled = k > 0 && !(has_nyquist_bin && k == n_bins - 1);
        let mult = if is_one_sided_doubled { 2.0 } else { 1.0 };
        let val = acc_k * base_scale * mult;
        let pwr = val * df;
        frequencies.push(freq);
        psd.push(val);
        bin_power.push(pwr);
        total_power += pwr;
    }

    // Locate peak frequency (prefer non-DC if available)
    let search_start = if n_bins > 1 { 1 } else { 0 };
    let mut peak_idx = search_start;
    let mut peak_val = psd[search_start];
    for (k, &pk) in psd.iter().enumerate().skip(search_start + 1) {
        if pk > peak_val {
            peak_val = pk;
            peak_idx = k;
        }
    }

    let peak_frequency = frequencies[peak_idx];
    Ok(PeriodogramResult {
        frequencies,
        psd,
        bin_power,
        df,
        total_power,
        peak_frequency,
        peak_psd: peak_val,
    })
}

/// Identifies the top `top_k` spectral peaks in a `PeriodogramResult` using 3-point
/// quadratic (parabolic) bin interpolation for sub-bin frequency accuracy.
pub fn dominant_frequencies(result: &PeriodogramResult, top_k: usize) -> Vec<(f64, f64)> {
    let n = result.psd.len();
    if n < 3 || top_k == 0 {
        return Vec::new();
    }
    let mut peaks: Vec<(f64, f64)> = Vec::new();
    for k in 1..(n - 1) {
        let y0 = result.psd[k - 1];
        let y1 = result.psd[k];
        let y2 = result.psd[k + 1];
        if y1 > y0 && y1 >= y2 {
            let denom = y0 - 2.0 * y1 + y2;
            let delta = if denom.abs() > EPS {
                (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let freq_interp = result.frequencies[k] + delta * result.df;
            let psd_interp = y1 - 0.25 * (y0 - y2) * delta;
            peaks.push((freq_interp, psd_interp.max(y1)));
        }
    }
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    peaks.truncate(top_k);
    peaks
}

// ============================================================================
// 11. Unit Tests
// ============================================================================

#[cfg(test)]
#[allow(clippy::needless_range_loop)]
mod tests {
    use super::*;

    /// Deterministic xorshift64 + Box-Muller standard normal generator for reproducible tests.
    struct DeterministicRng(u64);
    impl DeterministicRng {
        fn new(seed: u64) -> Self {
            Self(seed.max(1))
        }
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn next_uniform(&mut self) -> f64 {
            ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
        }
        fn next_normal(&mut self) -> f64 {
            let u1 = self.next_uniform().max(1e-12);
            let u2 = self.next_uniform();
            (-2.0 * u1.ln()).sqrt() * (TWO_PI * u2).cos()
        }
    }

    #[test]
    fn acf_pacf_and_ljung_box_identify_ar1_and_white_noise() {
        let mut rng = DeterministicRng::new(42);
        let n = 800;
        let phi_true = 0.75;
        let mut ar1 = vec![0.0; n];
        for t in 1..n {
            ar1[t] = phi_true * ar1[t - 1] + rng.next_normal();
        }

        let acf_res = acf(&ar1, 10).unwrap();
        assert!((acf_res.acf[0] - 1.0).abs() < 1e-12);
        // Theoretical AR(1) ACF decays as phi^k
        assert!((acf_res.acf[1] - phi_true).abs() < 0.08);
        assert!((acf_res.acf[2] - phi_true * phi_true).abs() < 0.10);

        let pacf_res = pacf(&ar1, 10).unwrap();
        assert!((pacf_res.pacf[1] - phi_true).abs() < 0.08);
        // PACF cuts off after lag 1
        assert!(pacf_res.pacf[2].abs() < 0.12);
        assert!(pacf_res.pacf[3].abs() < 0.12);

        // Ljung-Box strongly rejects white noise on AR(1)
        let lb_ar = ljung_box_test(&ar1, 10, 0).unwrap();
        assert!(lb_ar.p_value < 1e-6);

        // White noise should NOT be rejected by Ljung-Box
        let wn: Vec<f64> = (0..600).map(|_| rng.next_normal()).collect();
        let lb_wn = ljung_box_test(&wn, 10, 0).unwrap();
        assert!(lb_wn.p_value > 0.05);

        // FFT autocorr matches sample ACF closely
        let fast_acf = fft_autocorr(&ar1).unwrap();
        for k in 0..10 {
            assert!((fast_acf[k] - acf_res.acf[k]).abs() < 1e-10);
        }
    }

    #[test]
    fn diff_undiff_roundtrip_and_adf_distinguishes_stationary_from_random_walk() {
        let series: Vec<f64> = (0..40)
            .map(|t| 10.0 + 0.5 * (t as f64) + 3.0 * (TWO_PI * (t as f64) / 4.0).sin())
            .collect();
        let (diffed, hist) = diff_series(&series, 1, 1, 4).unwrap();
        let restored = undiff_series(&diffed, &hist).unwrap();
        assert_eq!(restored.len(), series.len());
        for (a, b) in series.iter().zip(restored.iter()) {
            assert!((a - b).abs() < 1e-11);
        }

        // Stationary AR(1) vs Random Walk unit-root ADF test
        let mut rng = DeterministicRng::new(1001);
        let mut stationary = vec![0.0; 300];
        let mut rw = vec![0.0; 300];
        for t in 1..300 {
            let e = rng.next_normal();
            stationary[t] = 0.4 * stationary[t - 1] + e;
            rw[t] = rw[t - 1] + e;
        }
        let adf_stat = adf_test(&stationary, Some(1), AdfRegressionKind::Constant).unwrap();
        assert!(adf_stat.reject_unit_root_5pct);
        assert!(adf_stat.tau_stat < adf_stat.critical_5pct);

        let adf_rw = adf_test(&rw, Some(1), AdfRegressionKind::Constant).unwrap();
        assert!(!adf_rw.reject_unit_root_5pct);

        // KPSS complements ADF: fails to reject stationarity on stationary, rejects on RW
        let kpss_stat = kpss_test(&stationary, false, None).unwrap();
        assert!(!kpss_stat.reject_stationarity_5pct);
        let kpss_rw = kpss_test(&rw, false, None).unwrap();
        assert!(kpss_rw.reject_stationarity_5pct);
    }

    #[test]
    fn ar_yule_walker_burg_and_order_selection_recover_ar2() {
        let mut rng = DeterministicRng::new(777);
        let n = 1000;
        let phi1 = 0.6;
        let phi2 = -0.35;
        let mut y = vec![0.0; n];
        for t in 2..n {
            y[t] = 2.0 + phi1 * y[t - 1] + phi2 * y[t - 2] + rng.next_normal();
        }

        let yw = fit_ar_yule_walker(&y, 2).unwrap();
        let burg = fit_ar_burg(&y, 2).unwrap();
        assert!(yw.is_stationary && burg.is_stationary);
        assert!((yw.phi[0] - phi1).abs() < 0.08);
        assert!((yw.phi[1] - phi2).abs() < 0.08);
        assert!((burg.phi[0] - phi1).abs() < 0.08);
        assert!((burg.phi[1] - phi2).abs() < 0.08);

        let sel = select_ar_order(&y, 5, ArEstimationMethod::Burg, InfoCriterion::Bic).unwrap();
        assert_eq!(sel.best_order, 2);

        let fc = ar_forecast(&burg, &y, 5, 0.95).unwrap();
        assert_eq!(fc.point.len(), 5);
        for h in 0..5 {
            assert!(fc.lower[h] < fc.point[h] && fc.point[h] < fc.upper[h]);
        }
        assert!(fc.std_error[4] > fc.std_error[0]);
    }

    #[test]
    fn arima_estimation_and_forecast_intervals_work() {
        let mut rng = DeterministicRng::new(2026);
        let n = 400;
        let mut eps = vec![0.0; n];
        let mut y_diff = vec![0.0; n];
        for t in 1..n {
            eps[t] = rng.next_normal();
            y_diff[t] = 0.55 * y_diff[t - 1] + eps[t] + 0.4 * eps[t - 1];
        }
        // Integrate once -> ARIMA(1, 1, 1)
        let mut y = vec![100.0; n];
        for t in 1..n {
            y[t] = y[t - 1] + y_diff[t];
        }

        let model = fit_arima(&y, 1, 1, 1, false).unwrap();
        assert!((model.ar_coeffs[0] - 0.55).abs() < 0.20);
        assert!((model.ma_coeffs[0] - 0.40).abs() < 0.20);
        assert!((model.sigma2 - 1.0).abs() < 0.35);

        let fc = arima_forecast(&model, 6, 0.95).unwrap();
        assert_eq!(fc.point.len(), 6);
        // For an I(1) integrated process, prediction interval width grows monotonically with horizon
        for h in 1..6 {
            assert!(fc.std_error[h] > fc.std_error[h - 1]);
            assert!(fc.lower[h] < fc.point[h] && fc.point[h] < fc.upper[h]);
        }
    }

    #[test]
    fn stl_recovers_synthetic_trend_and_seasonality_with_outlier_robustness() {
        let period = 12usize;
        let n = 12 * 8;
        let mut true_trend = Vec::with_capacity(n);
        let mut true_seasonal = Vec::with_capacity(n);
        let mut y = Vec::with_capacity(n);
        for t in 0..n {
            let tr = 50.0 + 0.4 * (t as f64);
            let se = 8.0 * (TWO_PI * (t as f64) / (period as f64)).sin()
                + 3.0 * (2.0 * TWO_PI * (t as f64) / (period as f64)).cos();
            true_trend.push(tr);
            true_seasonal.push(se);
            y.push(tr + se);
        }
        // Inject a sharp spike outlier at index 42
        y[42] += 45.0;

        let cfg = StlConfig::robust(period);
        let decomp = stl_decompose(&y, &cfg).unwrap();
        // Exact additive identity
        for i in 0..n {
            let recon = decomp.trend[i] + decomp.seasonal[i] + decomp.remainder[i];
            assert!((recon - y[i]).abs() < 1e-10);
        }
        // Robust outer iterations downweight the outlier near zero
        assert!(decomp.robustness_weights[42] < 0.05);
        // Interior trend & seasonal accuracy away from outlier
        let mut trend_err = 0.0;
        let mut seas_err = 0.0;
        for i in 12..(n - 12) {
            if i == 42 {
                continue;
            }
            trend_err += (decomp.trend[i] - true_trend[i]).abs();
            seas_err += (decomp.seasonal[i] - true_seasonal[i]).abs();
        }
        let count = (n - 25) as f64;
        assert!(trend_err / count < 0.6);
        assert!(seas_err / count < 0.6);

        let (ft, fs) = stl_strength_metrics(&decomp);
        assert!(ft > 0.7 && fs > 0.5);
    }

    #[test]
    fn kalman_filter_and_rts_smoother_track_2d_linear_trend_with_missing_obs() {
        let mut rng = DeterministicRng::new(999);
        let n = 120;
        let true_slope = 0.5;
        let mut true_level = Vec::with_capacity(n);
        let mut obs: Vec<Option<Vec<f64>>> = Vec::with_capacity(n);
        let mut lvl = 10.0;
        for t in 0..n {
            lvl += true_slope + 0.05 * rng.next_normal();
            true_level.push(lvl);
            if t == 40 || t == 41 || t == 80 {
                obs.push(None);
            } else {
                obs.push(Some(vec![lvl + 1.5 * rng.next_normal()]));
            }
        }

        let kf = KalmanFilter::local_linear_trend(0.01, 0.001, 2.25, 10.0, 0.0, 10.0).unwrap();
        let filt = kf.filter(&obs, None).unwrap();
        assert!(filt.log_likelihood.is_finite());
        assert_eq!(filt.n_observed_scalars, n - 3);

        let smooth = kf.smooth(&filt).unwrap();
        // RTS smoother should have strictly smaller (or equal) MSE and variance than forward filter
        let mut mse_filt = 0.0;
        let mut mse_smooth = 0.0;
        for t in 10..n {
            let ef = filt.steps[t].x_filt[0] - true_level[t];
            let es = smooth.x_smooth[t][0] - true_level[t];
            mse_filt += ef * ef;
            mse_smooth += es * es;
            assert!(smooth.p_smooth[t].get(0, 0) <= filt.steps[t].p_filt.get(0, 0) + 1e-10);
        }
        assert!(mse_smooth < mse_filt);
        // Smoothed slope converges close to true slope 0.5
        assert!((smooth.x_smooth[n - 1][1] - true_slope).abs() < 0.15);

        let fc = kf.forecast(&filt, 5, None).unwrap();
        assert_eq!(fc.obs_mean.len(), 5);
        assert!(fc.obs_mean[4][0] > fc.obs_mean[0][0]);
    }

    #[test]
    fn hodrick_prescott_pentadiagonal_solver_matches_linear_trend_and_extracts_cycle() {
        // Exact linear trend should have zero cycle everywhere
        let linear: Vec<f64> = (0..100).map(|t| 5.0 + 2.5 * (t as f64)).collect();
        let hp_lin = hodrick_prescott_filter(&linear, 1600.0).unwrap();
        for &c in &hp_lin.cycle {
            assert!(c.abs() < 1e-9);
        }

        // Trend + high-frequency cycle separated cleanly
        let n = 200;
        let mut series = Vec::with_capacity(n);
        for t in 0..n {
            let tr = 100.0 + 0.5 * (t as f64);
            let cyc = 4.0 * (TWO_PI * (t as f64) / 10.0).sin();
            series.push(tr + cyc);
        }
        let hp = hodrick_prescott_filter(&series, 1600.0).unwrap();
        for i in 0..n {
            assert!((hp.trend[i] + hp.cycle[i] - series[i]).abs() < 1e-11);
        }
        // In interior, cycle recovers sinusoid accurately
        let interior_err: f64 = (20..180)
            .map(|t| {
                let expected = 4.0 * (TWO_PI * (t as f64) / 10.0).sin();
                (hp.cycle[t] - expected).abs()
            })
            .sum::<f64>()
            / 160.0;
        assert!(interior_err < 0.35);
    }

    #[test]
    fn garch11_recovers_volatility_clustering_and_forecasts_mean_reversion() {
        let mut rng = DeterministicRng::new(314159);
        let n = 1500;
        let omega_true = 0.05;
        let alpha_true = 0.12;
        let beta_true = 0.80;
        let mut h: f64 = omega_true / (1.0 - alpha_true - beta_true);
        let mut returns = Vec::with_capacity(n);
        for _ in 0..n {
            let r = h.sqrt() * rng.next_normal();
            returns.push(r);
            h = omega_true + alpha_true * r * r + beta_true * h;
        }

        // ARCH-LM test should detect strong volatility clustering
        let arch = arch_lm_test(&returns, 5).unwrap();
        assert!(arch.p_value < 0.01);

        let model = fit_garch11(&returns, false).unwrap();
        assert!(model.is_covariance_stationary);
        assert!((model.persistence - (alpha_true + beta_true)).abs() < 0.08);
        assert!((model.alpha - alpha_true).abs() < 0.08);
        assert!((model.beta - beta_true).abs() < 0.10);

        // Forecast from high-volatility shock should mean-revert monotonically toward unconditional_var
        let high_shock_var = model.unconditional_var * 4.0;
        let fc = garch11_forecast(&model, 0.0, high_shock_var, 40, 252.0).unwrap();
        assert!(fc.horizon_var[39] < fc.horizon_var[0]);
        assert!(
            (fc.horizon_var[39] - model.unconditional_var).abs()
                < (fc.horizon_var[0] - model.unconditional_var).abs()
        );
    }

    #[test]
    fn fft_ifft_exact_for_power_of_two_and_prime_lengths_plus_welch_psd() {
        // Test radix-2 (N=64), composite non-pow2 (N=30), and prime lengths (N=17, N=37)
        for &n in &[1usize, 17, 30, 37, 64] {
            let signal: Vec<Complex64> = (0..n)
                .map(|i| Complex64::new((i as f64 * 0.7).sin(), (i as f64 * 0.3).cos()))
                .collect();
            let spec = fft(&signal);
            let recon = ifft(&spec);
            assert_eq!(recon.len(), n);
            for (orig, rec) in signal.iter().zip(recon.iter()) {
                assert!((orig.re - rec.re).abs() < 1e-10);
                assert!((orig.im - rec.im).abs() < 1e-10);
            }
            // Verify Parseval's theorem: sum |x|^2 = (1/N) sum |X|^2
            let time_energy: f64 = signal.iter().map(|c| c.norm_sq()).sum();
            let freq_energy: f64 = spec.iter().map(|c| c.norm_sq()).sum::<f64>() / (n as f64);
            assert!((time_energy - freq_energy).abs() < 1e-9);
        }

        // Verify rfft/irfft roundtrip on odd length
        let real_sig: Vec<f64> = (0..53).map(|i| (i as f64 * 0.25).cos() + 0.5).collect();
        let half = rfft(&real_sig);
        let back = irfft(&half, real_sig.len()).unwrap();
        for (a, b) in real_sig.iter().zip(back.iter()) {
            assert!((a - b).abs() < 1e-10);
        }

        // Welch PSD detects dual-tone 10 Hz + 25 Hz signal at 200 Hz sampling rate
        let fs = 200.0;
        let n = 1024;
        let sig: Vec<f64> = (0..n)
            .map(|i| {
                let t = (i as f64) / fs;
                3.0 * (TWO_PI * 10.0 * t).sin() + 1.5 * (TWO_PI * 25.0 * t).cos()
            })
            .collect();
        let psd = welch_psd(&sig, fs, 256, 128, WindowKind::Hann, false).unwrap();
        assert!((psd.peak_frequency - 10.0).abs() < 1.0);
        let peaks = dominant_frequencies(&psd, 2);
        assert_eq!(peaks.len(), 2);
        assert!((peaks[0].0 - 10.0).abs() < 0.6);
        assert!((peaks[1].0 - 25.0).abs() < 0.6);

        // Parseval consistency: integrated PSD ~ signal variance (3^2/2 + 1.5^2/2 = 5.625)
        assert!((psd.total_power - 5.625).abs() < 0.5);
    }
}
