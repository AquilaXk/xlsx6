use super::*;

pub fn fn_norm_dist(x: f64, mean: f64, sd: f64, cum: bool) -> Result<f64, CalcError> {
    if sd <= 0.0 {
        return Err(CalcError::Num);
    }
    let z = (x - mean) / sd;
    if cum {
        Ok(norm_s_cdf(z))
    } else {
        Ok(norm_s_pdf(z) / sd)
    }
}

pub fn fn_norm_inv(p: f64, mean: f64, sd: f64) -> Result<f64, CalcError> {
    if sd <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(mean + sd * norm_s_inv(p)?)
}

pub fn fn_lognorm_dist(x: f64, mean: f64, sd: f64, cum: bool) -> Result<f64, CalcError> {
    if x <= 0.0 || sd <= 0.0 {
        return Err(CalcError::Num);
    }
    let z = (x.ln() - mean) / sd;
    if cum {
        Ok(norm_s_cdf(z))
    } else {
        Ok(norm_s_pdf(z) / (x * sd))
    }
}

pub fn fn_lognorm_inv(p: f64, mean: f64, sd: f64) -> Result<f64, CalcError> {
    if sd <= 0.0 {
        return Err(CalcError::Num);
    }
    let val = (mean + sd * norm_s_inv(p)?).exp();
    if !val.is_finite() {
        Err(CalcError::Num)
    } else {
        Ok(val)
    }
}

pub fn fn_beta_dist(
    x: f64,
    alpha: f64,
    beta: f64,
    cum: bool,
    a: f64,
    b: f64,
) -> Result<f64, CalcError> {
    if alpha <= 0.0 || beta <= 0.0 || a >= b || x < a || x > b {
        return Err(CalcError::Num);
    }
    let span = b - a;
    let u = (x - a) / span;
    if cum {
        betainc(u, alpha, beta)
    } else {
        if u == 0.0 {
            return if alpha < 1.0 {
                Err(CalcError::Num)
            } else if alpha == 1.0 {
                Ok(beta / span)
            } else {
                Ok(0.0)
            };
        }
        if u == 1.0 {
            return if beta < 1.0 {
                Err(CalcError::Num)
            } else if beta == 1.0 {
                Ok(alpha / span)
            } else {
                Ok(0.0)
            };
        }
        let lbeta = gammaln_raw(alpha) + gammaln_raw(beta) - gammaln_raw(alpha + beta);
        let log_pdf = (alpha - 1.0) * u.ln() + (beta - 1.0) * (-u).ln_1p() - lbeta - span.ln();
        Ok(if log_pdf < -745.0 { 0.0 } else { log_pdf.exp() })
    }
}

pub fn fn_beta_inv(p: f64, alpha: f64, beta: f64, a: f64, b: f64) -> Result<f64, CalcError> {
    if alpha <= 0.0 || beta <= 0.0 || a >= b || p <= 0.0 || p >= 1.0 {
        return Err(CalcError::Num);
    }
    let u = if (beta - 1.0).abs() <= 1e-15 {
        p.powf(1.0 / alpha)
    } else if (alpha - 1.0).abs() <= 1e-15 {
        1.0 - (1.0 - p).powf(1.0 / beta)
    } else {
        betainc_inv(p, alpha, beta)?
    };
    Ok(a + u * (b - a))
}

pub fn fn_gamma_dist(x: f64, alpha: f64, beta: f64, cum: bool) -> Result<f64, CalcError> {
    if x < 0.0 || alpha <= 0.0 || beta <= 0.0 {
        return Err(CalcError::Num);
    }
    if cum {
        gammainc_p(alpha, x / beta)
    } else {
        if x == 0.0 {
            return if alpha <= 1.0 {
                Err(CalcError::Num)
            } else {
                Ok(0.0)
            };
        }
        let log_pdf = (alpha - 1.0) * x.ln() - (x / beta) - alpha * beta.ln() - gammaln_raw(alpha);
        Ok(if log_pdf < -745.0 { 0.0 } else { log_pdf.exp() })
    }
}

pub fn fn_gamma_inv(p: f64, alpha: f64, beta: f64) -> Result<f64, CalcError> {
    if !(0.0..1.0).contains(&p) || alpha <= 0.0 || beta <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(beta * gammainc_p_inv(p, alpha)?)
}

pub fn fn_t_dist(x: f64, df_raw: f64, cum: bool) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if !x.is_finite() || df > 1e10 {
        return Err(CalcError::Num);
    }
    if df < 1.0 {
        return Err(if cum {
            CalcError::Num
        } else {
            CalcError::DivZero
        });
    }
    if cum {
        if x == 0.0 {
            return Ok(0.5);
        }
        let u = df / (df + x * x);
        let half_ib = 0.5 * betainc(u, 0.5 * df, 0.5)?;
        Ok(if x > 0.0 { 1.0 - half_ib } else { half_ib })
    } else {
        let log_c = gammaln_raw(0.5 * (df + 1.0)) - gammaln_raw(0.5 * df) - 0.5 * (df * PI).ln();
        let log_p = log_c - 0.5 * (df + 1.0) * (x * x / df).ln_1p();
        Ok(if log_p < -745.0 { 0.0 } else { log_p.exp() })
    }
}

pub fn fn_t_dist_rt(x: f64, df_raw: f64) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if !(1.0..=1e10).contains(&df) || !x.is_finite() {
        return Err(CalcError::Num);
    }
    if x == 0.0 {
        return Ok(0.5);
    }
    let u = df / (df + x * x);
    let half_ib = 0.5 * betainc(u, 0.5 * df, 0.5)?;
    Ok(if x > 0.0 { half_ib } else { 1.0 - half_ib })
}

pub fn fn_t_dist_2t(x: f64, df_raw: f64) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if x < 0.0 || !(1.0..=1e10).contains(&df) || !x.is_finite() {
        return Err(CalcError::Num);
    }
    if x == 0.0 {
        return Ok(1.0);
    }
    let u = df / (df + x * x);
    betainc(u, 0.5 * df, 0.5)
}

pub fn fn_t_inv(p: f64, df_raw: f64) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if !(1.0..=1e10).contains(&df) || !p.is_finite() {
        return Err(CalcError::Num);
    }
    // spreadsheet vendor quirk: T.INV(0, 1) returns #DIV/0!, whereas T.INV(0, df >= 2) returns #NUM!.
    if p == 0.0 && (df as i64) == 1 {
        return Err(CalcError::DivZero);
    }
    if p <= 0.0 || p >= 1.0 {
        return Err(CalcError::Num);
    }
    if p == 0.5 {
        return Ok(0.0);
    }
    if df == 1.0 {
        if p < 1e-12 {
            return Ok(-1.0 / (PI * p));
        }
        if p > 1.0 - 1e-12 {
            return Ok(1.0 / (PI * (1.0 - p)));
        }
        return Ok(((p - 0.5) * PI).tan());
    }
    let tail = 2.0 * p.min(1.0 - p);
    let u = betainc_inv(tail, 0.5 * df, 0.5)?;
    let mag = (df * (1.0 - u) / u).max(0.0).sqrt();
    Ok(if p < 0.5 { -mag } else { mag })
}

pub fn fn_t_inv_2t(p: f64, df_raw: f64) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if df == 1.0 && p == 0.0 {
        return Err(CalcError::DivZero);
    }
    if !(1.0..=1e10).contains(&df) || !p.is_finite() || p <= 0.0 || p >= 2.0 {
        return Err(CalcError::Num);
    }
    if p == 1.0 {
        return Ok(0.0);
    }
    fn_t_inv(1.0 - 0.5 * p, df)
}

pub fn fn_chisq_dist(x: f64, df_raw: f64, cum: bool) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if x < 0.0 || !(1.0..=1e10).contains(&df) {
        return Err(CalcError::Num);
    }
    if !cum && x == 0.0 {
        return if df < 2.0 {
            Err(CalcError::Num)
        } else if df == 2.0 {
            Ok(0.5)
        } else {
            Ok(0.0)
        };
    }
    fn_gamma_dist(x, 0.5 * df, 2.0, cum)
}

pub fn fn_chisq_dist_rt(x: f64, df_raw: f64) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if x < 0.0 || !(1.0..=1e10).contains(&df) {
        return Err(CalcError::Num);
    }
    gammainc_q(0.5 * df, 0.5 * x)
}

pub fn fn_chisq_inv(p: f64, df_raw: f64) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if !(0.0..1.0).contains(&p) || !(1.0..=1e10).contains(&df) {
        return Err(CalcError::Num);
    }
    Ok(2.0 * gammainc_p_inv(p, 0.5 * df)?)
}

pub fn fn_chisq_inv_rt(p: f64, df_raw: f64) -> Result<f64, CalcError> {
    let df = df_raw.trunc();
    if p <= 0.0 || p > 1.0 || !(1.0..=1e10).contains(&df) {
        return Err(CalcError::Num);
    }
    if p == 1.0 {
        return Ok(0.0);
    }
    Ok(2.0 * gammainc_p_inv(1.0 - p, 0.5 * df)?)
}

pub fn fn_chisq_test(actual: &ArrayGrid, expected: &ArrayGrid) -> Result<f64, CalcError> {
    let total_a = (actual.rows as usize) * (actual.cols as usize);
    let total_e = (expected.rows as usize) * (expected.cols as usize);
    let both_1d =
        (actual.rows == 1 || actual.cols == 1) && (expected.rows == 1 || expected.cols == 1);
    if total_a <= 1
        || total_a != total_e
        || (!both_1d && (actual.rows != expected.rows || actual.cols != expected.cols))
    {
        return Err(CalcError::NotAvailable);
    }
    let mut chi2 = 0.0f64;
    let mut num_a = 0usize;
    let mut num_e = 0usize;
    for idx in 0..total_a {
        match (&actual.data[idx], &expected.data[idx]) {
            (CellValue::Error(e), _) | (_, CellValue::Error(e)) => return Err(*e),
            (va, ve) => {
                if matches!(va, CellValue::Number(_)) {
                    num_a += 1;
                }
                if matches!(ve, CellValue::Number(_)) {
                    num_e += 1;
                }
                if let (CellValue::Number(a), CellValue::Number(e)) = (va, ve) {
                    if *e == 0.0 {
                        return Err(CalcError::DivZero);
                    }
                    let d = a - e;
                    chi2 += (d * d) / e;
                }
            }
        }
    }
    if num_a == 0 || num_e == 0 {
        return Err(CalcError::DivZero);
    }
    if chi2 < 0.0 {
        return Err(CalcError::Num);
    }
    let df = if !both_1d && actual.rows > 1 && actual.cols > 1 {
        ((actual.rows - 1) * (actual.cols as u32 - 1)) as f64
    } else {
        (total_a - 1) as f64
    };
    gammainc_q(0.5 * df, 0.5 * chi2)
}

pub fn fn_f_dist(x: f64, df1_raw: f64, df2_raw: f64, cum: bool) -> Result<f64, CalcError> {
    let df1 = df1_raw.trunc();
    let df2 = df2_raw.trunc();
    if x < 0.0 || !(1.0..=1e10).contains(&df1) || !(1.0..=1e10).contains(&df2) {
        return Err(CalcError::Num);
    }
    if cum {
        if x == 0.0 {
            return Ok(0.0);
        }
        let u = (df1 * x) / (df1 * x + df2);
        betainc(u, 0.5 * df1, 0.5 * df2)
    } else {
        if x == 0.0 {
            return if df1 < 2.0 {
                Err(CalcError::Num)
            } else if df1 == 2.0 {
                Ok(1.0)
            } else {
                Ok(0.0)
            };
        }
        let a = 0.5 * df1;
        let b = 0.5 * df2;
        let lbeta = gammaln_raw(a) + gammaln_raw(b) - gammaln_raw(a + b);
        let log_pdf = a * df1.ln() + b * df2.ln() + (a - 1.0) * x.ln()
            - (a + b) * (df1 * x + df2).ln()
            - lbeta;
        Ok(if log_pdf < -745.0 { 0.0 } else { log_pdf.exp() })
    }
}

pub fn fn_f_dist_rt(x: f64, df1_raw: f64, df2_raw: f64) -> Result<f64, CalcError> {
    let df1 = df1_raw.trunc();
    let df2 = df2_raw.trunc();
    if x < 0.0 || !(1.0..=1e10).contains(&df1) || !(1.0..=1e10).contains(&df2) {
        return Err(CalcError::Num);
    }
    if x == 0.0 {
        return Ok(1.0);
    }
    let u = df2 / (df1 * x + df2);
    betainc(u, 0.5 * df2, 0.5 * df1)
}

pub fn fn_f_inv(p: f64, df1_raw: f64, df2_raw: f64) -> Result<f64, CalcError> {
    let df1 = df1_raw.trunc();
    let df2 = df2_raw.trunc();
    if !(0.0..1.0).contains(&p) || !(1.0..=1e10).contains(&df1) || !(1.0..=1e10).contains(&df2) {
        return Err(CalcError::Num);
    }
    if p == 0.0 {
        return Ok(0.0);
    }
    let u = betainc_inv(p, 0.5 * df1, 0.5 * df2)?;
    Ok((df2 * u) / (df1 * (1.0 - u)))
}

pub fn fn_f_inv_rt(p: f64, df1_raw: f64, df2_raw: f64) -> Result<f64, CalcError> {
    let df1 = df1_raw.trunc();
    let df2 = df2_raw.trunc();
    if p <= 0.0 || p > 1.0 || !(1.0..=1e10).contains(&df1) || !(1.0..=1e10).contains(&df2) {
        return Err(CalcError::Num);
    }
    if p == 1.0 {
        return Ok(0.0);
    }
    let u = betainc_inv(p, 0.5 * df2, 0.5 * df1)?;
    Ok((df2 * (1.0 - u)) / (df1 * u))
}

pub fn fn_confidence_norm(alpha: f64, sd: f64, size_raw: f64) -> Result<f64, CalcError> {
    let size = size_raw.trunc();
    if alpha <= 0.0 || alpha >= 1.0 || sd <= 0.0 || size < 1.0 {
        return Err(CalcError::Num);
    }
    Ok(norm_s_inv(1.0 - 0.5 * alpha)? * sd / size.sqrt())
}

pub fn fn_confidence_t(alpha: f64, sd: f64, size_raw: f64) -> Result<f64, CalcError> {
    let size = size_raw.trunc();
    if alpha <= 0.0 || alpha >= 1.0 || sd <= 0.0 || size < 1.0 {
        return Err(CalcError::Num);
    }
    if (size as i64) == 1 {
        return Err(CalcError::DivZero);
    }
    Ok(fn_t_inv_2t(alpha, size - 1.0)? * sd / size.sqrt())
}

pub fn fn_fisher(x: f64) -> Result<f64, CalcError> {
    if !x.is_finite() || x <= -1.0 || x >= 1.0 {
        return Err(CalcError::Num);
    }
    Ok(0.5 * ((1.0 + x) / (1.0 - x)).ln())
}

pub fn fn_fisherinv(y: f64) -> Result<f64, CalcError> {
    if !y.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(y.tanh())
}

pub(super) fn binom_pmf(k: i64, n: i64, p: f64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    if p == 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    if p == 1.0 {
        return if k == n { 1.0 } else { 0.0 };
    }
    let kf = k as f64;
    let nf = n as f64;
    let log_c = gammaln_raw(nf + 1.0) - gammaln_raw(kf + 1.0) - gammaln_raw(nf - kf + 1.0);
    let lp = log_c + kf * p.ln() + (nf - kf) * (-p).ln_1p();
    if lp < -745.0 {
        0.0
    } else {
        lp.exp()
    }
}

pub fn fn_binom_dist(s_raw: f64, n_raw: f64, p: f64, cum: bool) -> Result<f64, CalcError> {
    if s_raw < 0.0
        || !(0.0..2_147_483_647.0).contains(&n_raw)
        || s_raw.trunc() > n_raw.trunc()
        || !(0.0..=1.0).contains(&p)
    {
        return Err(CalcError::Num);
    }
    let s = s_raw.trunc() as i64;
    let n = n_raw.trunc() as i64;
    if !cum {
        return Ok(binom_pmf(s, n, p));
    }
    if p == 0.0 {
        return Ok(1.0);
    }
    if p == 1.0 {
        return Ok(if s == n { 1.0 } else { 0.0 });
    }
    if s == n {
        return Ok(1.0);
    }
    betainc(1.0 - p, (n - s) as f64, (s + 1) as f64)
}

pub fn fn_binom_dist_range(
    n_raw: f64,
    p: f64,
    s1_raw: f64,
    s2_opt: Option<f64>,
) -> Result<f64, CalcError> {
    let s2_raw = s2_opt.unwrap_or(s1_raw);
    if !(0.0..2_147_483_647.0).contains(&n_raw)
        || s1_raw < 0.0
        || s2_raw < 0.0
        || !(0.0..=1.0).contains(&p)
    {
        return Err(CalcError::Num);
    }
    let n = n_raw.trunc() as i64;
    let s1 = s1_raw.trunc() as i64;
    let s2 = s2_raw.trunc() as i64;
    if s1 > n || s2 < s1 || s2 > n {
        return Err(CalcError::Num);
    }
    if s1 == s2 {
        return Ok(binom_pmf(s1, n, p));
    }
    if s2 - s1 <= 128 {
        let mut sum = 0.0;
        for k in s1..=s2 {
            sum += binom_pmf(k, n, p);
        }
        return Ok(sum.min(1.0));
    }
    let hi = fn_binom_dist(s2 as f64, n as f64, p, true)?;
    let lo = if s1 == 0 {
        0.0
    } else {
        fn_binom_dist((s1 - 1) as f64, n as f64, p, true)?
    };
    Ok((hi - lo).clamp(0.0, 1.0))
}

pub fn fn_binom_inv(n_raw: f64, p: f64, alpha: f64) -> Result<f64, CalcError> {
    if !(0.0..2_147_483_647.0).contains(&n_raw) {
        return Err(CalcError::Num);
    }
    let n = n_raw.trunc() as i64;
    if n < 0 || p <= 0.0 || p >= 1.0 || alpha <= 0.0 || alpha >= 1.0 {
        return Err(CalcError::Num);
    }
    if n == 0 {
        return Ok(0.0);
    }
    if n <= 2048 {
        let mut cdf = 0.0;
        for k in 0..=n {
            cdf += binom_pmf(k, n, p);
            if cdf >= alpha - 1e-15 {
                return Ok(k as f64);
            }
        }
        return Ok(n as f64);
    }
    let mut lo = 0i64;
    let mut hi = n;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let cdf = fn_binom_dist(mid as f64, n as f64, p, true)?;
        if cdf >= alpha - 1e-15 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    Ok(lo as f64)
}

pub fn fn_negbinom_dist(nf_raw: f64, ns_raw: f64, p: f64, cum: bool) -> Result<f64, CalcError> {
    if nf_raw < 0.0 || ns_raw < 1.0 {
        return Err(CalcError::Num);
    }
    let nf = nf_raw.trunc() as i64;
    let ns = ns_raw.trunc() as i64;
    if nf < 0 || ns < 1 || p <= 0.0 || p >= 1.0 {
        return Err(CalcError::Num);
    }
    if cum {
        betainc(p, ns as f64, (nf + 1) as f64)
    } else {
        let nff = nf as f64;
        let nsf = ns as f64;
        let log_c = gammaln_raw(nff + nsf) - gammaln_raw(nff + 1.0) - gammaln_raw(nsf);
        let lp = log_c + nsf * p.ln() + nff * (-p).ln_1p();
        Ok(if lp < -745.0 { 0.0 } else { lp.exp() })
    }
}

pub fn fn_hypgeom_dist(
    s_raw: f64,
    n_samp_raw: f64,
    pop_s_raw: f64,
    n_pop_raw: f64,
    cum: bool,
) -> Result<f64, CalcError> {
    let s = s_raw.trunc() as i64;
    let n_samp = n_samp_raw.trunc() as i64;
    let pop_s = pop_s_raw.trunc() as i64;
    let n_pop = n_pop_raw.trunc() as i64;
    if s < 0 || n_samp < 0 || pop_s < 0 || n_pop <= 0 || n_samp > n_pop || pop_s > n_pop {
        return Err(CalcError::Num);
    }
    let min_k = (n_samp - (n_pop - pop_s)).max(0);
    let max_k = n_samp.min(pop_s);
    let pmf = |k: i64| -> f64 {
        if k < min_k || k > max_k {
            return 0.0;
        }
        let log_choose = |n: i64, r: i64| -> f64 {
            gammaln_raw((n + 1) as f64)
                - gammaln_raw((r + 1) as f64)
                - gammaln_raw((n - r + 1) as f64)
        };
        let lp = log_choose(pop_s, k) + log_choose(n_pop - pop_s, n_samp - k)
            - log_choose(n_pop, n_samp);
        if lp < -745.0 {
            0.0
        } else {
            lp.exp()
        }
    };
    if !cum {
        if s < min_k || s > max_k {
            return Err(CalcError::Num);
        }
        Ok(pmf(s))
    } else {
        if s > n_samp.min(pop_s) && (s > n_samp || s > pop_s) {
            return Err(CalcError::Num);
        }
        let mut acc = 0.0;
        for k in min_k..=s.min(max_k) {
            acc += pmf(k);
        }
        Ok(acc.min(1.0))
    }
}

pub fn fn_poisson_dist(x_raw: f64, mean: f64, cum: bool) -> Result<f64, CalcError> {
    if x_raw < 0.0 || mean < 0.0 {
        return Err(CalcError::Num);
    }
    let k = x_raw.trunc() as i64;
    if mean == 0.0 {
        return Ok(if cum || k == 0 { 1.0 } else { 0.0 });
    }
    if cum {
        gammainc_q((k + 1) as f64, mean)
    } else {
        let kf = k as f64;
        let lp = kf * mean.ln() - mean - gammaln_raw(kf + 1.0);
        Ok(if lp < -745.0 { 0.0 } else { lp.exp() })
    }
}

pub fn fn_expon_dist(x: f64, lambda: f64, cum: bool) -> Result<f64, CalcError> {
    if x < 0.0 || lambda <= 0.0 {
        return Err(CalcError::Num);
    }
    let u = lambda * x;
    if cum {
        Ok(-(-u).exp_m1())
    } else {
        Ok(lambda * (-u).exp())
    }
}

pub fn fn_weibull_dist(x: f64, alpha: f64, beta: f64, cum: bool) -> Result<f64, CalcError> {
    if x < 0.0 || alpha <= 0.0 || beta <= 0.0 {
        return Err(CalcError::Num);
    }
    let xb = x / beta;
    if cum {
        if x == 0.0 {
            return Ok(0.0);
        }
        Ok(-(-xb.powf(alpha)).exp_m1())
    } else {
        if x == 0.0 {
            return if alpha < 1.0 {
                Err(CalcError::Num)
            } else if alpha == 1.0 {
                Ok(1.0 / beta)
            } else {
                Ok(0.0)
            };
        }
        Ok((alpha / beta) * xb.powf(alpha - 1.0) * (-xb.powf(alpha)).exp())
    }
}

pub fn fn_permut(n_raw: f64, k_raw: f64) -> Result<f64, CalcError> {
    let n = n_raw.trunc() as i64;
    let k = k_raw.trunc() as i64;
    if n < 0 || k < 0 || n < k {
        return Err(CalcError::Num);
    }
    if k == 0 {
        return Ok(1.0);
    }
    let mut p = 1.0f64;
    for i in 0..k {
        p *= (n - i) as f64;
        if !p.is_finite() {
            return Err(CalcError::Num);
        }
    }
    Ok(p)
}

pub fn fn_permutationa(n_raw: f64, k_raw: f64) -> Result<f64, CalcError> {
    let n = n_raw.trunc() as i64;
    let k = k_raw.trunc() as i64;
    if n < 0 || k < 0 {
        return Err(CalcError::Num);
    }
    if k == 0 {
        return Ok(1.0);
    }
    if n == 0 {
        return Ok(0.0);
    }
    let p = (n as f64).powi(k as i32);
    if !p.is_finite() {
        Err(CalcError::Num)
    } else {
        Ok(p)
    }
}

pub fn fn_prob(
    x_grid: &ArrayGrid,
    p_grid: &ArrayGrid,
    lo: f64,
    hi_opt: Option<f64>,
) -> Result<f64, CalcError> {
    let n = (x_grid.rows as usize) * (x_grid.cols as usize);
    let m = (p_grid.rows as usize) * (p_grid.cols as usize);
    if n != m || n == 0 {
        return Err(CalcError::NotAvailable);
    }
    let hi = hi_opt.unwrap_or(lo);
    let mut sum_p = 0.0f64;
    let mut acc = 0.0f64;
    let mut numeric_pairs = 0usize;
    for i in 0..n {
        match (&x_grid.data[i], &p_grid.data[i]) {
            (CellValue::Error(e), _) | (_, CellValue::Error(e)) => return Err(*e),
            (CellValue::Number(xv), CellValue::Number(pv)) => {
                if *pv < 0.0 || *pv > 1.0 {
                    return Err(CalcError::Num);
                }
                numeric_pairs += 1;
                sum_p += *pv;
                if *xv >= lo - 1e-12 && *xv <= hi + 1e-12 {
                    acc += *pv;
                }
            }
            _ => {}
        }
    }
    if numeric_pairs == 0 {
        return Err(CalcError::DivZero);
    }
    if (sum_p - 1.0).abs() > 1e-6 {
        return Err(CalcError::Num);
    }
    if lo > hi {
        return Ok(0.0);
    }
    Ok(acc)
}

pub fn fn_trimmean(nums: &[f64], percent: f64) -> Result<f64, CalcError> {
    if !(0.0..1.0).contains(&percent) || nums.is_empty() {
        return Err(CalcError::Num);
    }
    let mut sorted = nums.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    let half_drop = (((n as f64) * percent).floor() as usize) / 2;
    if half_drop * 2 >= n {
        return Err(CalcError::Num);
    }
    let kept = &sorted[half_drop..n - half_drop];
    let sum: f64 = kept.iter().sum();
    Ok(sum / (kept.len() as f64))
}

pub fn fn_percentrank(
    nums: &[f64],
    x: f64,
    sig_opt: Option<f64>,
    exclusive: bool,
) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::Num);
    }
    let sig = sig_opt.unwrap_or(3.0).trunc() as i32;
    if sig < 1 {
        return Err(CalcError::Num);
    }
    let mut sorted = nums.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    if x < sorted[0] || x > sorted[n - 1] {
        return Err(CalcError::NotAvailable);
    }
    if n == 1 {
        return if exclusive {
            Err(CalcError::Num)
        } else {
            Ok(1.0)
        };
    }
    let raw = if let Some(pos) = sorted.iter().position(|&v| (v - x).abs() <= 1e-12) {
        if exclusive {
            (pos + 1) as f64 / (n + 1) as f64
        } else {
            pos as f64 / (n - 1) as f64
        }
    } else {
        let mut idx = 0usize;
        while idx + 1 < n && sorted[idx + 1] < x {
            idx += 1;
        }
        let x0 = sorted[idx];
        let x1 = sorted[idx + 1];
        let frac = if (x1 - x0).abs() <= 1e-15 {
            0.0
        } else {
            (x - x0) / (x1 - x0)
        };
        if exclusive {
            ((idx + 1) as f64 + frac) / (n + 1) as f64
        } else {
            (idx as f64 + frac) / (n - 1) as f64
        }
    };
    let scale = 10.0f64.powi(sig);
    Ok(((raw * scale + 1e-12).trunc()) / scale)
}

pub fn fn_rank(x: f64, nums: &[f64], ascending: bool, avg_ties: bool) -> Result<f64, CalcError> {
    let mut strictly_ahead = 0usize;
    let mut equal_cnt = 0usize;
    for &v in nums {
        if (v - x).abs() <= 1e-12 {
            equal_cnt += 1;
        } else if (ascending && v < x) || (!ascending && v > x) {
            strictly_ahead += 1;
        }
    }
    if equal_cnt == 0 {
        return Err(CalcError::NotAvailable);
    }
    let base = (strictly_ahead + 1) as f64;
    if avg_ties && equal_cnt > 1 {
        Ok(base + (equal_cnt - 1) as f64 * 0.5)
    } else {
        Ok(base)
    }
}
