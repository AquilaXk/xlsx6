use super::*;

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
pub(super) fn unpack_garch11_params(u_omega: f64, u_alpha: f64, u_beta: f64) -> (f64, f64, f64) {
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
pub(super) fn pack_garch11_params(omega: f64, alpha: f64, beta: f64) -> (f64, f64, f64) {
    let scale = 0.9995;
    let rem = (scale - alpha - beta).max(1e-6);
    let u_omega = omega.max(1e-12).ln();
    let u_alpha = (alpha.max(1e-6) / rem).ln();
    let u_beta = (beta.max(1e-6) / rem).ln();
    (u_omega, u_alpha, u_beta)
}

/// Evaluates GARCH(1, 1) conditional variance recursion and negative Gaussian QML log-likelihood.
pub(super) fn garch11_neg_ll(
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
pub(super) fn fft_radix2_in_place(buf: &mut [Complex64], inverse: bool) {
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
pub(super) fn fft_bluestein(input: &[Complex64]) -> Vec<Complex64> {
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
