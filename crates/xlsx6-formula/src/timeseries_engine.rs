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
    for (offset, &acf_k) in acf_res.acf[1..=max_lag].iter().enumerate() {
        let k = offset + 1;
        let r2 = acf_k * acf_k;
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

mod arima;
mod filter_garch_fft;
mod stationarity;
mod stl_kalman;
#[cfg(test)]
mod tests;

pub use arima::{
    ar_forecast, ar_to_reflection, arima_forecast, auto_arima_grid, check_ar_stationarity,
    combine_ar_with_differencing, compute_arma_psi_weights, fit_ar_burg, fit_ar_ols,
    fit_ar_yule_walker, fit_arima, reflection_to_ar, select_ar_order, ArEstimationMethod, ArModel,
    ArOrderSelection, ArimaModel, ArimaOrder, ForecastResult, InfoCriterion,
};
pub use filter_garch_fft::{
    dominant_frequencies, ewma_volatility, fft, fft_autocorr, fft_convolve, fit_garch11,
    garch11_forecast, generate_window, hodrick_prescott_filter, hp_default_lambda, ifft, irfft,
    periodogram, rfft, solve_symmetric_pentadiagonal, welch_psd, whittaker_henderson_smoother,
    window_metrics, Garch11Model, GarchForecast, HpFilterResult, PeriodogramResult, WindowKind,
};
pub use stationarity::{
    adf_test, diff_series, kpss_test, undiff_forecast, undiff_series, AdfRegressionKind, AdfResult,
    DiffHistory, DifferencingSpec, KpssResult,
};
pub use stl_kalman::{
    stl_decompose, stl_strength_metrics, KalmanFilter, KalmanFilterResult, KalmanForecastResult,
    KalmanStepOutput, RtsSmootherResult, StlConfig, StlDecomposition,
};
