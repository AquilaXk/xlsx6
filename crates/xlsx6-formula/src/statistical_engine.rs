//! High-precision numerical special functions, non-parametric hypothesis tests,
//! Ridge/Polynomial weighted OLS regression, and Nelder-Mead simplex parameter optimization
//! for spreadsheet analytics and econometric formulas.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use std::f64::consts::PI;

use xlsx6_grid::CalcError;

use crate::array_engine::Matrix2D;

/// Lanczos approximation of `ln(Gamma(z))` accurate to ~15 decimal digits for `z > 0`.
pub fn ln_gamma(z: f64) -> f64 {
    if z <= 0.0 || !z.is_finite() {
        return f64::NAN;
    }
    const COEFFS: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    let z1 = z - 1.0;
    let mut x = COEFFS[0];
    for (i, &c) in COEFFS[1..].iter().enumerate() {
        x += c / (z1 + (i as f64) + 1.0);
    }
    let t = z1 + 7.5;
    0.5 * (2.0 * PI).ln() + (z1 + 0.5) * t.ln() - t + x.ln()
}

/// Regularized lower incomplete gamma `P(a, x)` via series expansion / Lentz continued fraction.
pub fn regularized_gamma_p(a: f64, x: f64) -> f64 {
    if a <= 0.0 || x < 0.0 || !a.is_finite() || !x.is_finite() {
        return f64::NAN;
    }
    if x == 0.0 {
        return 0.0;
    }
    if x < a + 1.0 {
        let mut ap = a;
        let mut sum = 1.0 / a;
        let mut del = sum;
        for _ in 0..300 {
            ap += 1.0;
            del *= x / ap;
            sum += del;
            if del.abs() < sum.abs() * 1e-15 {
                break;
            }
        }
        (sum * (-x + a * x.ln() - ln_gamma(a)).exp()).clamp(0.0, 1.0)
    } else {
        1.0 - regularized_gamma_q_cf(a, x)
    }
}

fn regularized_gamma_q_cf(a: f64, x: f64) -> f64 {
    let fpmin = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / fpmin;
    let mut d = 1.0 / b.max(fpmin);
    let mut h = d;
    for i in 1..=300 {
        let an = -(i as f64) * ((i as f64) - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < fpmin {
            d = fpmin;
        }
        c = b + an / c;
        if c.abs() < fpmin {
            c = fpmin;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    ((-x + a * x.ln() - ln_gamma(a)).exp() * h).clamp(0.0, 1.0)
}

/// Regularized incomplete beta `I_x(a, b)` via modified Lentz continued fraction.
pub fn regularized_beta_i(x: f64, a: f64, b: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 || !(0.0..=1.0).contains(&x) {
        return f64::NAN;
    }
    if x == 0.0 {
        return 0.0;
    }
    if x == 1.0 {
        return 1.0;
    }
    let bt = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        (bt * betacf(x, a, b) / a).clamp(0.0, 1.0)
    } else {
        (1.0 - bt * betacf(1.0 - x, b, a) / b).clamp(0.0, 1.0)
    }
}

fn betacf(x: f64, a: f64, b: f64) -> f64 {
    let fpmin = 1e-300;
    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < fpmin {
        d = fpmin;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=300 {
        let mf = m as f64;
        let m2 = 2.0 * mf;
        let aa = mf * (b - mf) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < fpmin {
            d = fpmin;
        }
        c = 1.0 + aa / c;
        if c.abs() < fpmin {
            c = fpmin;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa2 = -(a + mf) * (qab + mf) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa2 * d;
        if d.abs() < fpmin {
            d = fpmin;
        }
        c = 1.0 + aa2 / c;
        if c.abs() < fpmin {
            c = fpmin;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// Standard normal CDF `Phi(z)` using Abramowitz-Stegun / rational erf.
pub fn normal_cdf(z: f64) -> f64 {
    0.5 * (1.0 + erf_accurate(z / 2.0f64.sqrt()))
}

/// High-precision error function `erf(x)` accurate to `< 1.5e-7` (and refined via series for small `|x|`).
pub fn erf_accurate(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x.abs();
    if ax < 0.5 {
        let mut term = ax;
        let mut sum = term;
        for k in 1..30 {
            let kf = k as f64;
            term *= -ax * ax / kf;
            sum += term / (2.0 * kf + 1.0);
        }
        return (sign * (2.0 / PI.sqrt()) * sum).clamp(-1.0, 1.0);
    }
    // Use regularized gamma P(0.5, x^2) for full 15-digit precision
    sign * regularized_gamma_p(0.5, ax * ax)
}

/// Assigns average ranks (`1.0..=N`, handling ties) to a numeric slice.
pub fn average_ranks(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    let mut indexed: Vec<(usize, f64)> = values.iter().copied().enumerate().collect();
    indexed.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut ranks = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && (indexed[j].1 - indexed[i].1).abs() <= 1e-14 {
            j += 1;
        }
        let avg_rank = 0.5 * ((i + 1 + j) as f64);
        for k in i..j {
            ranks[indexed[k].0] = avg_rank;
        }
        i = j;
    }
    ranks
}

/// Pearson correlation coefficient between `x` and `y`.
pub fn pearson_r(x: &[f64], y: &[f64]) -> Result<f64, CalcError> {
    if x.len() != y.len() || x.len() < 2 {
        return Err(CalcError::DivZero);
    }
    let n = x.len() as f64;
    let mx = x.iter().sum::<f64>() / n;
    let my = y.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for (&xi, &yi) in x.iter().zip(y.iter()) {
        let a = xi - mx;
        let b = yi - my;
        num += a * b;
        dx2 += a * a;
        dy2 += b * b;
    }
    let denom = (dx2 * dy2).sqrt();
    if denom <= 1e-15 {
        return Err(CalcError::DivZero);
    }
    Ok((num / denom).clamp(-1.0, 1.0))
}

/// Spearman's rank correlation coefficient `rho`.
pub fn spearman_rho(x: &[f64], y: &[f64]) -> Result<f64, CalcError> {
    if x.len() != y.len() || x.len() < 2 {
        return Err(CalcError::DivZero);
    }
    let rx = average_ranks(x);
    let ry = average_ranks(y);
    pearson_r(&rx, &ry)
}

/// Kendall's tau-b rank correlation coefficient accounting for ties.
pub fn kendall_tau_b(x: &[f64], y: &[f64]) -> Result<f64, CalcError> {
    let n = x.len();
    if n != y.len() || n < 2 {
        return Err(CalcError::DivZero);
    }
    let mut concordant = 0i64;
    let mut discordant = 0i64;
    let mut ties_x = 0i64;
    let mut ties_y = 0i64;
    for i in 0..n {
        for j in (i + 1)..n {
            let dx = x[i] - x[j];
            let dy = y[i] - y[j];
            let tx = dx.abs() <= 1e-14;
            let ty = dy.abs() <= 1e-14;
            if tx && ty {
                continue;
            } else if tx {
                ties_x += 1;
            } else if ty {
                ties_y += 1;
            } else if dx * dy > 0.0 {
                concordant += 1;
            } else {
                discordant += 1;
            }
        }
    }
    let n0 = (n * (n - 1) / 2) as f64;
    let denom = ((n0 - ties_x as f64) * (n0 - ties_y as f64)).sqrt();
    if denom <= 1e-15 {
        return Err(CalcError::DivZero);
    }
    Ok(((concordant - discordant) as f64 / denom).clamp(-1.0, 1.0))
}

/// Result of a two-sample Mann-Whitney U non-parametric rank-sum test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MannWhitneyResult {
    pub u_stat: f64,
    pub z_score: f64,
    pub p_value_two_tailed: f64,
}

/// Two-sample Mann-Whitney U test with normal approximation and tie variance correction.
pub fn mann_whitney_u_test(a: &[f64], b: &[f64]) -> Result<MannWhitneyResult, CalcError> {
    if a.is_empty() || b.is_empty() {
        return Err(CalcError::Num);
    }
    let n1 = a.len() as f64;
    let n2 = b.len() as f64;
    let mut combined = Vec::with_capacity(a.len() + b.len());
    combined.extend_from_slice(a);
    combined.extend_from_slice(b);
    let ranks = average_ranks(&combined);
    let r1: f64 = ranks[..a.len()].iter().sum();
    let u1 = r1 - n1 * (n1 + 1.0) * 0.5;
    let u2 = n1 * n2 - u1;
    let u_stat = u1.min(u2);
    let mu = 0.5 * n1 * n2;
    let n_tot = n1 + n2;

    // Tie correction term `sum(t^3 - t)`
    let mut sorted = combined;
    sorted.sort_by(|x, y| x.total_cmp(y));
    let mut tie_sum = 0.0;
    let mut i = 0;
    while i < sorted.len() {
        let mut j = i + 1;
        while j < sorted.len() && (sorted[j] - sorted[i]).abs() <= 1e-14 {
            j += 1;
        }
        let t = (j - i) as f64;
        if t > 1.0 {
            tie_sum += t * t * t - t;
        }
        i = j;
    }
    let var = (n1 * n2 / 12.0) * ((n_tot + 1.0) - tie_sum / (n_tot * (n_tot - 1.0)).max(1.0));
    if var <= 1e-15 {
        return Ok(MannWhitneyResult {
            u_stat,
            z_score: 0.0,
            p_value_two_tailed: 1.0,
        });
    }
    let z = (u1 - mu) / var.sqrt();
    let p = (2.0 * (1.0 - normal_cdf(z.abs()))).clamp(0.0, 1.0);
    Ok(MannWhitneyResult {
        u_stat,
        z_score: z,
        p_value_two_tailed: p,
    })
}

/// Result of Ridge / Weighted Polynomial Regression.
#[derive(Debug, Clone, PartialEq)]
pub struct RegressionFit {
    /// Coefficients `[intercept, c1, c2, ...]` (or `[c0, c1, ...]` when `include_intercept = false`).
    pub coefficients: Vec<f64>,
    pub r_squared: f64,
    pub adj_r_squared: f64,
    pub rmse: f64,
    pub residuals: Vec<f64>,
}

/// Fits weighted Ridge linear regression `(X^T W X + lambda I) beta = X^T W y` via pivoted LU.
pub fn fit_weighted_ridge_regression(
    design_x: &Matrix2D,
    y: &[f64],
    weights: Option<&[f64]>,
    ridge_lambda: f64,
    include_intercept: bool,
) -> Result<RegressionFit, CalcError> {
    let n = design_x.rows;
    if n == 0 || y.len() != n {
        return Err(CalcError::Value);
    }
    let p_raw = design_x.cols;
    let p = p_raw + usize::from(include_intercept);
    if p == 0 {
        return Err(CalcError::Value);
    }

    let mut xtwx = Matrix2D::zeros(p, p);
    let mut xtwy = vec![0.0; p];

    for (i, &yi) in y.iter().enumerate() {
        let w = weights
            .and_then(|ws| ws.get(i).copied())
            .unwrap_or(1.0)
            .max(0.0);
        let mut row_v = Vec::with_capacity(p);
        if include_intercept {
            row_v.push(1.0);
        }
        for j in 0..p_raw {
            row_v.push(design_x.get(i, j));
        }
        for a in 0..p {
            xtwy[a] += w * row_v[a] * yi;
            for b in a..p {
                let v = xtwx.get(a, b) + w * row_v[a] * row_v[b];
                xtwx.set(a, b, v);
                if a != b {
                    xtwx.set(b, a, v);
                }
            }
        }
    }

    let start_pen = usize::from(include_intercept);
    for j in start_pen..p {
        let d = xtwx.get(j, j) + ridge_lambda.max(0.0);
        xtwx.set(j, j, d);
    }

    let coeffs = xtwx.solve_vec(&xtwy)?;
    let y_mean = y.iter().sum::<f64>() / (n as f64);
    let mut sse = 0.0;
    let mut sst = 0.0;
    let mut residuals = Vec::with_capacity(n);
    for (i, &yi) in y.iter().enumerate() {
        let mut pred = if include_intercept { coeffs[0] } else { 0.0 };
        for j in 0..p_raw {
            pred += coeffs[j + usize::from(include_intercept)] * design_x.get(i, j);
        }
        let res = yi - pred;
        residuals.push(res);
        sse += res * res;
        let dy = yi - y_mean;
        sst += dy * dy;
    }
    let r2 = if sst <= 1e-15 {
        1.0
    } else {
        (1.0 - sse / sst).clamp(0.0, 1.0)
    };
    let df_res = (n as isize - p as isize).max(1) as f64;
    let adj_r2 = 1.0 - (1.0 - r2) * ((n.saturating_sub(1)) as f64 / df_res);
    let rmse = (sse / (n as f64)).sqrt();

    Ok(RegressionFit {
        coefficients: coeffs,
        r_squared: r2,
        adj_r_squared: adj_r2,
        rmse,
        residuals,
    })
}

/// Derivative-free Nelder-Mead downhill simplex minimizer for nonlinear parameter fitting
/// (e.g., Holt-Winters `(alpha, beta, gamma)` smoothing optimization and Solver models).
pub fn nelder_mead_minimize<F>(
    initial: &[f64],
    step: f64,
    max_iters: usize,
    tol: f64,
    mut objective: F,
) -> (Vec<f64>, f64)
where
    F: FnMut(&[f64]) -> f64,
{
    let dim = initial.len();
    if dim == 0 {
        return (Vec::new(), 0.0);
    }
    let mut simplex: Vec<(Vec<f64>, f64)> = Vec::with_capacity(dim + 1);
    let f0 = objective(initial);
    simplex.push((initial.to_vec(), f0));
    for i in 0..dim {
        let mut pt = initial.to_vec();
        pt[i] += step;
        let fv = objective(&pt);
        simplex.push((pt, fv));
    }

    for _ in 0..max_iters.max(1) {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        if (simplex[dim].1 - simplex[0].1).abs() <= tol {
            break;
        }

        // Centroid of best `dim` vertices
        let mut centroid = vec![0.0; dim];
        for (pt, _) in &simplex[..dim] {
            for j in 0..dim {
                centroid[j] += pt[j];
            }
        }
        for c in &mut centroid {
            *c /= dim as f64;
        }

        // Reflection
        let mut xr = vec![0.0; dim];
        for j in 0..dim {
            xr[j] = centroid[j] + (centroid[j] - simplex[dim].0[j]);
        }
        let fr = objective(&xr);

        if fr < simplex[0].1 {
            // Expansion
            let mut xe = vec![0.0; dim];
            for j in 0..dim {
                xe[j] = centroid[j] + 2.0 * (xr[j] - centroid[j]);
            }
            let fe = objective(&xe);
            if fe < fr {
                simplex[dim] = (xe, fe);
            } else {
                simplex[dim] = (xr, fr);
            }
        } else if fr < simplex[dim - 1].1 {
            simplex[dim] = (xr, fr);
        } else {
            // Contraction
            let mut xc = vec![0.0; dim];
            for j in 0..dim {
                xc[j] = centroid[j] + 0.5 * (simplex[dim].0[j] - centroid[j]);
            }
            let fc = objective(&xc);
            if fc < simplex[dim].1 {
                simplex[dim] = (xc, fc);
            } else {
                // Shrink toward best vertex
                let best = simplex[0].0.clone();
                for vertex in &mut simplex[1..=dim] {
                    for (coord, &b) in vertex.0.iter_mut().zip(&best) {
                        *coord = b + 0.5 * (*coord - b);
                    }
                    vertex.1 = objective(&vertex.0);
                }
            }
        }
    }

    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    simplex
        .into_iter()
        .next()
        .unwrap_or_else(|| (initial.to_vec(), f0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_functions_rank_tests_ridge_and_nelder_mead_converge() {
        assert!((ln_gamma(5.0).exp() - 24.0).abs() < 1e-10);
        assert!((normal_cdf(0.0) - 0.5).abs() < 1e-12);
        assert!((normal_cdf(1.959_963_984_54) - 0.975).abs() < 1e-6);
        assert!((regularized_beta_i(0.5, 2.0, 2.0) - 0.5).abs() < 1e-12);

        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        let y = [2.0, 4.0, 6.0, 8.0, 10.0];
        assert!((spearman_rho(&x, &y).unwrap() - 1.0).abs() < 1e-12);
        assert!((kendall_tau_b(&x, &y).unwrap() - 1.0).abs() < 1e-12);

        let mw = mann_whitney_u_test(&[1.0, 2.0, 3.0, 4.0], &[10.0, 11.0, 12.0, 13.0]).unwrap();
        assert_eq!(mw.u_stat, 0.0);
        assert!(mw.p_value_two_tailed < 0.05);

        let dm = Matrix2D {
            rows: 5,
            cols: 1,
            data: x.to_vec(),
        };
        let fit = fit_weighted_ridge_regression(&dm, &[3.0, 5.0, 7.0, 9.0, 11.0], None, 0.0, true)
            .unwrap();
        assert!((fit.coefficients[0] - 1.0).abs() < 1e-9);
        assert!((fit.coefficients[1] - 2.0).abs() < 1e-9);
        assert!((fit.r_squared - 1.0).abs() < 1e-12);

        // Minimize Rosenbrock-like bowl `(x - 3)^2 + (y + 2)^2`
        let (pt, val) = nelder_mead_minimize(&[0.0, 0.0], 1.0, 300, 1e-12, |p| {
            let a = p[0] - 3.0;
            let b = p[1] + 2.0;
            a * a + b * b
        });
        assert!(val < 1e-8);
        assert!((pt[0] - 3.0).abs() < 1e-4 && (pt[1] + 2.0).abs() < 1e-4);
    }
}
