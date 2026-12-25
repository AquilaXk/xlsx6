use super::stationarity::*;
use super::*;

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
pub(super) fn compute_info_criteria(
    n: usize,
    sigma2: f64,
    k_params: usize,
) -> (f64, f64, f64, f64, f64) {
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
pub(super) fn compute_ar_residuals(
    series: &[f64],
    intercept: f64,
    phi: &[f64],
    start: usize,
) -> Vec<f64> {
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
pub(super) fn unconstrained_to_stable_poly(u: &[f64]) -> Vec<f64> {
    let refl: Vec<f64> = u.iter().map(|&x| 0.98 * x.tanh()).collect();
    reflection_to_ar(&refl)
}

/// Maps stationary/invertible coefficients back to unconstrained optimization space.
pub(super) fn stable_poly_to_unconstrained(coeffs: &[f64]) -> Vec<f64> {
    let Some(refl) = ar_to_reflection(coeffs) else {
        return vec![0.0; coeffs.len()];
    };
    refl.iter()
        .map(|&k| (k / 0.98).clamp(-0.999, 0.999).atanh())
        .collect()
}

/// Evaluates ARMA(p, q) conditional residuals and sum of squared errors.
/// Sign convention: `y_t = c + sum_{i=1..p} phi_i y_{t-i} + e_t + sum_{j=1..q} theta_j e_{t-j}`.
pub(super) fn evaluate_arma_css(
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
pub(super) fn hannan_rissanen_init(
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
        for (i, &ar) in model.ar_coeffs.iter().enumerate().take(p) {
            let idx = y_buf.len().checked_sub(1 + i);
            if let Some(k) = idx {
                pred += ar * y_buf[k];
            }
        }
        for (j, &ma) in model.ma_coeffs.iter().enumerate().take(q) {
            let idx = e_buf.len().checked_sub(1 + j);
            if let Some(k) = idx {
                pred += ma * e_buf[k];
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
