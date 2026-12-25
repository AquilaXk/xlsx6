use super::*;

pub fn bessel_j(x: f64, order_raw: f64) -> Result<f64, CalcError> {
    if !x.is_finite() || !order_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let n_f = order_raw.trunc();
    if !(0.0..=1e7).contains(&n_f) {
        return Err(CalcError::Num);
    }
    let n = n_f as usize;
    if x == 0.0 {
        return Ok(if n == 0 { 1.0 } else { 0.0 });
    }
    let ax = x.abs();
    let val = if ax <= 16.0 || (n as f64) > ax * 0.75 {
        bessel_j_series(ax, n)
    } else {
        bessel_j_large(ax, n)
    };
    if !val.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(if x < 0.0 && (n & 1) == 1 { -val } else { val })
}

pub(super) fn bessel_j_series(x: f64, n: usize) -> f64 {
    let half_x = 0.5 * x;
    let log_pref = (n as f64) * half_x.ln() - gammaln_raw((n + 1) as f64);
    if log_pref < -745.0 {
        return 0.0;
    }
    let pref = log_pref.exp();
    let neg_q = -(half_x * half_x);
    let mut term = 1.0f64;
    let mut sum = 1.0f64;
    let mut c = 0.0f64;
    for k in 1..=250 {
        term *= neg_q / ((k as f64) * ((n + k) as f64));
        let y = term - c;
        let t = sum + y;
        c = (t - sum) - y;
        sum = t;
        if term.abs() <= 1e-16 * sum.abs().max(1e-30) && k > (x as usize) {
            break;
        }
    }
    pref * sum
}

pub(super) fn bessel_j_large(x: f64, n: usize) -> f64 {
    let j0 = bessel_jy_asymptotic(x, 0).0;
    if n == 0 {
        return j0;
    }
    let j1 = bessel_jy_asymptotic(x, 1).0;
    if n == 1 {
        return j1;
    }
    if (n as f64) < x {
        let mut jm1 = j0;
        let mut jm = j1;
        for m in 1..n {
            let jp1 = (2.0 * (m as f64) / x) * jm - jm1;
            jm1 = jm;
            jm = jp1;
        }
        jm
    } else {
        bessel_j_miller(x, n, j0)
    }
}

pub(super) fn bessel_j_miller(x: f64, n: usize, j0_ref: f64) -> f64 {
    let m_start = n + ((40.0 * (n.max(1) as f64)).sqrt() as usize) + 32;
    let mut jp1 = 0.0f64;
    let mut j_curr = 1.0f64;
    let mut ans = 0.0f64;
    for m in (1..=m_start).rev() {
        let jm1 = (2.0 * (m as f64) / x) * j_curr - jp1;
        jp1 = j_curr;
        j_curr = jm1;
        if j_curr.abs() > 1e100 {
            j_curr *= 1e-100;
            jp1 *= 1e-100;
            ans *= 1e-100;
        }
        if m == n {
            ans = jp1;
        }
    }
    if j_curr == 0.0 {
        0.0
    } else {
        ans * (j0_ref / j_curr)
    }
}

pub(super) fn bessel_jy_asymptotic(x: f64, n: usize) -> (f64, f64) {
    let mu = 4.0 * (n as f64) * (n as f64);
    let x8 = 8.0 * x;
    let mut p = 1.0f64;
    let mut q = 0.0f64;
    let mut term = 1.0f64;
    for k in 1..=22 {
        let two_k_m1 = (2 * k - 1) as f64;
        let next = term * (mu - two_k_m1 * two_k_m1) / ((k as f64) * x8);
        if next.abs() > term.abs() && k > 4 {
            break;
        }
        term = next;
        let sign = if ((k / 2) & 1) == 1 { -1.0 } else { 1.0 };
        if (k & 1) == 1 {
            q += sign * term;
        } else {
            p += sign * term;
        }
        if term.abs() < 1e-16 {
            break;
        }
    }
    let chi = x - (0.5 * (n as f64) + 0.25) * PI;
    let amp = (2.0 / (PI * x)).sqrt();
    let (sc, cc) = (chi.sin(), chi.cos());
    let j = amp * (p * cc - q * sc);
    let y = amp * (p * sc + q * cc);
    (j, y)
}

pub fn bessel_y(x: f64, order_raw: f64) -> Result<f64, CalcError> {
    if !x.is_finite() || !order_raw.is_finite() || x <= 0.0 {
        return Err(CalcError::Num);
    }
    let n_f = order_raw.trunc();
    if !(0.0..=1e7).contains(&n_f) {
        return Err(CalcError::Num);
    }
    let n = n_f as usize;
    let (y0, y1) = if x <= 14.0 {
        (bessel_y0_series(x), bessel_y1_wronskian(x))
    } else {
        (bessel_jy_asymptotic(x, 0).1, bessel_jy_asymptotic(x, 1).1)
    };
    let val = if n == 0 {
        y0
    } else if n == 1 {
        y1
    } else {
        let mut ym1 = y0;
        let mut ym = y1;
        for m in 1..n {
            let yp1 = (2.0 * (m as f64) / x) * ym - ym1;
            if !yp1.is_finite() {
                return Err(CalcError::Num);
            }
            ym1 = ym;
            ym = yp1;
        }
        ym
    };
    if !val.is_finite() {
        Err(CalcError::Num)
    } else {
        Ok(val)
    }
}

pub(super) fn bessel_y0_series(x: f64) -> f64 {
    let j0 = bessel_j_series(x, 0);
    let half_x = 0.5 * x;
    let neg_q = -(half_x * half_x);
    let mut term = 1.0f64;
    let mut h_k = 0.0f64;
    let mut sum = 0.0f64;
    for k in 1..=200 {
        let kf = k as f64;
        term *= neg_q / (kf * kf);
        h_k += 1.0 / kf;
        let add = -term * h_k;
        sum += add;
        if add.abs() <= 1e-16 * sum.abs().max(1e-30) && k > (x as usize) {
            break;
        }
    }
    (2.0 / PI) * ((half_x.ln() + EULER_GAMMA) * j0 + sum)
}

pub(super) fn bessel_y1_wronskian(x: f64) -> f64 {
    if x <= 3.0 {
        let j1 = bessel_j_series(x, 1);
        let half_x = 0.5 * x;
        let neg_q = -(half_x * half_x);
        let mut term = half_x;
        let mut h_k = 0.0f64;
        let mut h_kp1 = 1.0f64;
        let mut sum = term * (h_k + h_kp1);
        for k in 1..=160 {
            let kf = k as f64;
            term *= neg_q / (kf * (kf + 1.0));
            h_k += 1.0 / kf;
            h_kp1 += 1.0 / (kf + 1.0);
            let add = term * (h_k + h_kp1);
            sum += add;
            if add.abs() <= 1e-16 * sum.abs().max(1e-30) {
                break;
            }
        }
        -(2.0 / (PI * x)) + (2.0 / PI) * half_x.ln() * j1 + (2.0 / PI) * EULER_GAMMA * j1
            - (1.0 / PI) * sum
    } else {
        let j0 = bessel_j_series(x, 0);
        let j1 = bessel_j_series(x, 1);
        let y0 = bessel_y0_series(x);
        if j0.abs() > 0.1 {
            (j1 * y0 - 2.0 / (PI * x)) / j0
        } else {
            let j1_val = j1;
            let half_x = 0.5 * x;
            let neg_q = -(half_x * half_x);
            let mut term = half_x;
            let mut h_k = 0.0f64;
            let mut h_kp1 = 1.0f64;
            let mut sum = term * (h_k + h_kp1);
            for k in 1..=220 {
                let kf = k as f64;
                term *= neg_q / (kf * (kf + 1.0));
                h_k += 1.0 / kf;
                h_kp1 += 1.0 / (kf + 1.0);
                let add = term * (h_k + h_kp1);
                sum += add;
                if add.abs() <= 1e-16 * sum.abs().max(1e-30) && k > (x as usize) {
                    break;
                }
            }
            -(2.0 / (PI * x)) + (2.0 / PI) * (half_x.ln() + EULER_GAMMA) * j1_val - (1.0 / PI) * sum
        }
    }
}

pub fn bessel_i(x: f64, order_raw: f64) -> Result<f64, CalcError> {
    if !x.is_finite() || !order_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let n_f = order_raw.trunc();
    if !(0.0..=1e7).contains(&n_f) {
        return Err(CalcError::Num);
    }
    let n = n_f as usize;
    if x == 0.0 {
        return Ok(if n == 0 { 1.0 } else { 0.0 });
    }
    let ax = x.abs();
    let val = if ax <= 30.0 || (n as f64) > ax * 0.5 {
        bessel_i_series(ax, n)
    } else {
        bessel_i_asymptotic(ax, n)
    };
    if !val.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(if x < 0.0 && (n & 1) == 1 { -val } else { val })
}

pub(super) fn bessel_i_series(x: f64, n: usize) -> f64 {
    let half_x = 0.5 * x;
    let log_pref = (n as f64) * half_x.ln() - gammaln_raw((n + 1) as f64);
    if log_pref < -745.0 {
        return 0.0;
    }
    let q = half_x * half_x;
    let mut term = 1.0f64;
    let mut sum = 1.0f64;
    for k in 1..=300 {
        term *= q / ((k as f64) * ((n + k) as f64));
        sum += term;
        if term <= 1e-16 * sum {
            break;
        }
    }
    let log_res = log_pref + sum.ln();
    if log_res > 709.78 {
        f64::INFINITY
    } else {
        log_res.exp()
    }
}

pub(super) fn bessel_i_asymptotic(x: f64, n: usize) -> f64 {
    let mu = 4.0 * (n as f64) * (n as f64);
    let x8 = 8.0 * x;
    let mut sum = 1.0f64;
    let mut term = 1.0f64;
    for k in 1..=25 {
        let two_k_m1 = (2 * k - 1) as f64;
        let next = -term * (mu - two_k_m1 * two_k_m1) / ((k as f64) * x8);
        if next.abs() > term.abs() && k > 4 {
            break;
        }
        term = next;
        sum += term;
        if term.abs() < 1e-16 {
            break;
        }
    }
    if x > 709.0 {
        return f64::INFINITY;
    }
    (x.exp() / (2.0 * PI * x).sqrt()) * sum
}

pub fn bessel_k(x: f64, order_raw: f64) -> Result<f64, CalcError> {
    if !x.is_finite() || !order_raw.is_finite() || x <= 0.0 {
        return Err(CalcError::Num);
    }
    let n_f = order_raw.trunc();
    if !(0.0..=1e7).contains(&n_f) {
        return Err(CalcError::Num);
    }
    let n = n_f as usize;
    let (k0, k1) = if x <= 2.0 {
        bessel_k01_small(x)
    } else {
        bessel_k01_large(x)
    };
    let val = if n == 0 {
        k0
    } else if n == 1 {
        k1
    } else {
        let mut km1 = k0;
        let mut km = k1;
        for m in 1..n {
            let kp1 = km1 + (2.0 * (m as f64) / x) * km;
            if !kp1.is_finite() {
                return Err(CalcError::Num);
            }
            km1 = km;
            km = kp1;
        }
        km
    };
    if !val.is_finite() {
        Err(CalcError::Num)
    } else {
        Ok(val)
    }
}

pub(super) fn bessel_k01_small(x: f64) -> (f64, f64) {
    let i0 = bessel_i_series(x, 0);
    let half_x = 0.5 * x;
    let q = half_x * half_x;
    let mut term = 1.0f64;
    let mut h_k = 0.0f64;
    let mut sum = 0.0f64;
    for k in 1..=120 {
        let kf = k as f64;
        term *= q / (kf * kf);
        h_k += 1.0 / kf;
        let add = term * h_k;
        sum += add;
        if add <= 1e-16 * sum.max(1e-30) {
            break;
        }
    }
    let k0 = -(half_x.ln() + EULER_GAMMA) * i0 + sum;
    let i1 = bessel_i_series(x, 1);
    let k1 = (1.0 / x - i1 * k0) / i0;
    (k0, k1)
}

pub(super) fn bessel_k01_large(x: f64) -> (f64, f64) {
    if x > 745.0 {
        return (0.0, 0.0);
    }
    let h = 0.08f64;
    let mut s0 = 0.5f64;
    let mut s1 = 0.0f64;
    let inv_2x = 1.0 / (2.0 * x);
    for k in 1..=82 {
        let u = (k as f64) * h;
        let u2 = u * u;
        let w = (-u2).exp();
        let rad = (1.0 + u2 * inv_2x).sqrt();
        s0 += w / rad;
        s1 += 2.0 * u2 * w * rad;
    }
    let pref = (2.0 / x).sqrt() * (-x).exp() * h;
    (pref * s0, pref * s1)
}
