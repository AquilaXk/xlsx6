use super::*;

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
pub(super) fn mackinnon_adf_criticals(kind: AdfRegressionKind, t_obs: usize) -> (f64, f64, f64) {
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
pub(super) fn mackinnon_adf_pvalue_approx(tau: f64, c1: f64, c5: f64, c10: f64) -> f64 {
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
pub(super) fn fit_adf_for_lag(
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
