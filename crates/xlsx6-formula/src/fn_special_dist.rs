#![allow(clippy::needless_range_loop, clippy::type_complexity)]
use crate::array_val::ArrayGrid;
use crate::normalize_excel_f64;
use std::f64::consts::{FRAC_1_SQRT_2, PI};
use xlsx6_grid::{CalcError, CellValue};

const SQRT_2PI: f64 = 2.5066282746310007;
const LN_SQRT_2PI: f64 = 0.9189385332046727;
#[allow(clippy::approx_constant)]
const EULER_GAMMA: f64 = 0.5772156649015329;

pub fn erf_exact(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        return 0.0;
    }
    let ax = x.abs();
    let res = if ax <= 0.46875 {
        let y = ax * ax;
        const P: [f64; 5] = [
            3.1611237438705656,
            113.86415415105016,
            377.485237685302,
            3209.3775891384695,
            0.18577770618460315,
        ];
        const Q: [f64; 4] = [
            23.60129095234412,
            244.02463793444417,
            1282.6165260773723,
            2_844.236_833_439_171,
        ];
        let num = (((P[4] * y + P[0]) * y + P[1]) * y + P[2]) * y + P[3];
        let den = (((y + Q[0]) * y + Q[1]) * y + Q[2]) * y + Q[3];
        ax * (num / den)
    } else {
        1.0 - erfc_positive(ax)
    };
    if x < 0.0 {
        -res
    } else {
        res
    }
}

pub fn erfc_exact(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x < 0.0 {
        let ax = -x;
        if ax <= 0.46875 {
            1.0 - erf_exact(x)
        } else {
            2.0 - erfc_positive(ax)
        }
    } else if x <= 0.46875 {
        1.0 - erf_exact(x)
    } else {
        erfc_positive(x)
    }
}

fn erfc_positive(x: f64) -> f64 {
    if x >= 27.0 {
        return 0.0;
    }
    if x <= 4.0 {
        const C: [f64; 9] = [
            0.5641884969886701,
            8.883149794388376,
            66.11919063714163,
            298.635_138_197_400_1,
            881.952_221_241_769,
            1712.0476126340706,
            2051.0783778260715,
            1230.3393547979972,
            2.1531153547440385e-8,
        ];
        const D: [f64; 8] = [
            15.744926110709835,
            117.6939508913125,
            537.1811018620099,
            1621.3895745666902,
            3290.79923573346,
            4362.619090143247,
            3439.3676741437216,
            1230.3393548037495,
        ];
        let mut num = C[8];
        for i in 0..8 {
            num = num * x + C[i];
        }
        let mut den = 1.0;
        for i in 0..8 {
            den = den * x + D[i];
        }
        let z = (x * 16.0).trunc() / 16.0;
        let del = (x - z) * (x + z);
        (-z * z).exp() * (-del).exp() * (num / den)
    } else {
        const P: [f64; 6] = [
            3.0532663496123234e-1,
            3.6034489994980444e-1,
            1.2578172611122925e-1,
            1.608_378_514_874_228e-2,
            6.587491615298378e-4,
            1.6315387137302098e-2,
        ];
        const Q: [f64; 5] = [
            2.568_520_192_289_822,
            1.8729528499234604,
            5.279051029514284e-1,
            6.051834131244132e-2,
            2.3352049762686918e-3,
        ];
        let y = 1.0 / (x * x);
        let num = y * (((((P[5] * y + P[4]) * y + P[3]) * y + P[2]) * y + P[1]) * y + P[0]);
        let den = ((((Q[4] * y + Q[3]) * y + Q[2]) * y + Q[1]) * y + Q[0]) * y + 1.0;
        let r = (0.5641895835477563 - num / den) / x;
        let z = (x * 16.0).trunc() / 16.0;
        let del = (x - z) * (x + z);
        (-z * z).exp() * (-del).exp() * r
    }
}

pub fn gammaln(x: f64) -> Result<f64, CalcError> {
    if !x.is_finite() || x <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(gammaln_raw(x))
}

fn gammaln_raw(x: f64) -> f64 {
    const COEFFS: [f64; 9] = [
        0.9999999999998099,
        676.5203681218851,
        -1259.1392167224028,
        771.3234287776531,
        -176.6150291621406,
        12.507343278686905,
        -0.13857109526572012,
        9.984369578019572e-6,
        1.5056327351493116e-7,
    ];
    if x < 0.5 {
        return PI.ln() - (PI * x).sin().abs().ln() - gammaln_raw(1.0 - x);
    }
    let z = x - 1.0;
    let mut acc = COEFFS[0];
    for (i, c) in COEFFS.iter().enumerate().skip(1) {
        acc += c / (z + i as f64);
    }
    let t = z + 7.5;
    LN_SQRT_2PI + (z + 0.5) * t.ln() - t + acc.ln()
}

pub fn gamma_fn(x: f64) -> Result<f64, CalcError> {
    if !x.is_finite() {
        return Err(CalcError::Num);
    }
    if x <= 0.0 {
        if x.fract() == 0.0 {
            return Err(CalcError::Num);
        }
        let s = (PI * x).sin();
        if s == 0.0 {
            return Err(CalcError::Num);
        }
        let lg = gammaln_raw(1.0 - x);
        let val = PI / (s * lg.exp());
        if !val.is_finite() {
            return Err(CalcError::Num);
        }
        return Ok(val);
    }
    if x.fract() == 0.0 && x <= 21.0 {
        let n = (x as u32) - 1;
        let mut f = 1.0f64;
        for k in 2..=n {
            f *= k as f64;
        }
        return Ok(f);
    }
    let val = gammaln_raw(x).exp();
    if !val.is_finite() {
        Err(CalcError::Num)
    } else {
        Ok(val)
    }
}

pub fn gammainc_p(a: f64, x: f64) -> Result<f64, CalcError> {
    if a <= 0.0 || x < 0.0 || !a.is_finite() || !x.is_finite() {
        return Err(CalcError::Num);
    }
    if x == 0.0 {
        return Ok(0.0);
    }
    if x < a + 1.0 {
        gammainc_series(a, x)
    } else {
        Ok((1.0 - gammainc_cf(a, x)?).max(0.0))
    }
}

pub fn gammainc_q(a: f64, x: f64) -> Result<f64, CalcError> {
    if a <= 0.0 || x < 0.0 || !a.is_finite() || !x.is_finite() {
        return Err(CalcError::Num);
    }
    if x == 0.0 {
        return Ok(1.0);
    }
    if x < a + 1.0 {
        Ok((1.0 - gammainc_series(a, x)?).max(0.0))
    } else {
        gammainc_cf(a, x)
    }
}

fn gammainc_series(a: f64, x: f64) -> Result<f64, CalcError> {
    let gln = gammaln_raw(a);
    let mut ap = a;
    let mut del = 1.0 / a;
    let mut sum = del;
    for _ in 0..15000 {
        ap += 1.0;
        del *= x / ap;
        sum += del;
        if del.abs() < sum.abs() * 1e-15 {
            let log_pref = -x + a * x.ln() - gln;
            if log_pref < -745.0 {
                return Ok(0.0);
            }
            return Ok((sum * log_pref.exp()).min(1.0));
        }
    }
    let log_pref = -x + a * x.ln() - gln;
    Ok((sum * log_pref.exp()).min(1.0))
}

fn gammainc_cf(a: f64, x: f64) -> Result<f64, CalcError> {
    let gln = gammaln_raw(a);
    let fpmin = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / fpmin;
    let mut d = if b.abs() < fpmin {
        1.0 / fpmin
    } else {
        1.0 / b
    };
    let mut h = d;
    for i in 1..=15000 {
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
    let log_pref = -x + a * x.ln() - gln;
    if log_pref < -745.0 {
        return Ok(0.0);
    }
    Ok((h * log_pref.exp()).clamp(0.0, 1.0))
}

pub fn gammainc_p_inv(p: f64, a: f64) -> Result<f64, CalcError> {
    if !(0.0..1.0).contains(&p) || a <= 0.0 {
        return Err(CalcError::Num);
    }
    if p == 0.0 {
        return Ok(0.0);
    }
    let gln = gammaln_raw(a);
    let mut x = if a > 1.0 {
        let z = norm_s_inv_raw(p);
        let t = 1.0 - 1.0 / (9.0 * a) + z / (3.0 * a.sqrt());
        if t > 0.05 {
            a * t * t * t
        } else {
            (p * a + gln).ln().exp().max(1e-12)
        }
    } else {
        let b = 1.0 - a * (0.253 + a * 0.12);
        if p < b {
            (p / b).powf(1.0 / a)
        } else {
            1.0 - ((1.0 - p) / (1.0 - b)).ln()
        }
    };
    if !x.is_finite() || x <= 0.0 {
        x = a.max(1e-6);
    }

    let mut lo = 0.0f64;
    let mut hi = f64::INFINITY;
    for _ in 0..80 {
        let err = if p <= 0.5 {
            gammainc_p(a, x)? - p
        } else {
            (1.0 - p) - gammainc_q(a, x)?
        };
        if err < 0.0 {
            lo = lo.max(x);
        } else {
            hi = hi.min(x);
        }
        if err.abs() <= 1e-15 * p.min(1.0 - p).max(1e-300) {
            break;
        }
        let log_pdf = (a - 1.0) * x.ln() - x - gln;
        let pdf = if log_pdf < -740.0 { 0.0 } else { log_pdf.exp() };
        let mut xn = if pdf > 0.0 {
            let t = err / pdf;
            let h_denom = 1.0 - 0.5 * t * ((a - 1.0) / x - 1.0);
            let step = if h_denom.abs() > 0.2 { t / h_denom } else { t };
            x - step
        } else {
            -1.0
        };
        if !(xn > lo && xn < hi) {
            xn = if hi.is_finite() {
                0.5 * (lo + hi)
            } else if lo > 0.0 {
                lo * 2.0
            } else {
                x * 0.5
            };
        }
        if (xn - x).abs() <= 1e-15 * x.max(1e-30) {
            x = xn;
            break;
        }
        x = xn;
    }
    Ok(x.max(0.0))
}

pub fn betainc(x: f64, a: f64, b: f64) -> Result<f64, CalcError> {
    if a <= 0.0 || b <= 0.0 || !(0.0..=1.0).contains(&x) {
        return Err(CalcError::Num);
    }
    if x == 0.0 {
        return Ok(0.0);
    }
    if x == 1.0 {
        return Ok(1.0);
    }
    let lbeta = gammaln_raw(a) + gammaln_raw(b) - gammaln_raw(a + b);
    let log_bt = a * x.ln() + b * (-x).ln_1p() - lbeta;
    let bt = if log_bt < -745.0 { 0.0 } else { log_bt.exp() };
    if x < (a + 1.0) / (a + b + 2.0) {
        Ok((bt * betacf(a, b, x) / a).clamp(0.0, 1.0))
    } else {
        Ok((1.0 - bt * betacf(b, a, 1.0 - x) / b).clamp(0.0, 1.0))
    }
}

fn betacf(a: f64, b: f64, x: f64) -> f64 {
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
    for m in 1..=60000 {
        let mf = m as f64;
        let m2 = 2.0 * mf;
        let aa1 = mf * (b - mf) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa1 * d;
        if d.abs() < fpmin {
            d = fpmin;
        }
        c = 1.0 + aa1 / c;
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

pub fn betainc_inv(p: f64, a: f64, b: f64) -> Result<f64, CalcError> {
    if a <= 0.0 || b <= 0.0 || p <= 0.0 || p >= 1.0 {
        return Err(CalcError::Num);
    }
    let lbeta = gammaln_raw(a) + gammaln_raw(b) - gammaln_raw(a + b);
    let mut x = if a >= 1.0 && b >= 1.0 {
        let pp = if p < 0.5 { p } else { 1.0 - p };
        let t = (-2.0 * pp.ln()).sqrt();
        let mut s = (2.30753 + t * 0.27061) / (1.0 + t * (0.99229 + t * 0.04481)) - t;
        if p < 0.5 {
            s = -s;
        }
        let al = (s * s - 3.0) / 6.0;
        let h = 2.0 / (1.0 / (2.0 * a - 1.0) + 1.0 / (2.0 * b - 1.0));
        let w = (s * (al + h).sqrt() / h)
            - (1.0 / (2.0 * b - 1.0) - 1.0 / (2.0 * a - 1.0)) * (al + 5.0 / 6.0 - 2.0 / (3.0 * h));
        a / (a + b * (2.0 * w).exp())
    } else {
        let lna = (a / (a + b)).ln();
        let lnb = (b / (a + b)).ln();
        let t = (a * lna).exp() / a;
        let u = (b * lnb).exp() / b;
        let w = t + u;
        if p < t / w {
            (a * w * p).powf(1.0 / a)
        } else {
            1.0 - (b * w * (1.0 - p)).powf(1.0 / b)
        }
    };
    x = x.clamp(1e-300, 1.0 - 1e-16);

    let mut lo = 0.0f64;
    let mut hi = 1.0f64;
    for _ in 0..80 {
        let fx = betainc(x, a, b)?;
        let err = fx - p;
        if err < 0.0 {
            lo = lo.max(x);
        } else {
            hi = hi.min(x);
        }
        if err.abs() <= 1e-15 * p.min(1.0 - p).max(1e-300) {
            break;
        }
        let log_pdf = (a - 1.0) * x.ln() + (b - 1.0) * (-x).ln_1p() - lbeta;
        let pdf = if log_pdf < -740.0 { 0.0 } else { log_pdf.exp() };
        let mut xn = if pdf > 0.0 {
            let t = err / pdf;
            let adj = 0.5 * t * ((a - 1.0) / x - (b - 1.0) / (1.0 - x));
            let denom = 1.0 - adj;
            x - if denom.abs() > 0.2 { t / denom } else { t }
        } else {
            -1.0
        };
        if !(xn > lo && xn < hi) {
            xn = 0.5 * (lo + hi);
        }
        if (xn - x).abs() <= 1e-15 * x.max(1e-30) {
            x = xn;
            break;
        }
        x = xn;
    }
    Ok(x)
}

pub fn norm_s_cdf(z: f64) -> f64 {
    0.5 * erfc_exact(-z * FRAC_1_SQRT_2)
}

pub fn norm_s_pdf(z: f64) -> f64 {
    (-0.5 * z * z).exp() / SQRT_2PI
}

pub fn norm_s_inv(p: f64) -> Result<f64, CalcError> {
    if !p.is_finite() || p <= 0.0 || p >= 1.0 {
        return Err(CalcError::Num);
    }
    Ok(norm_s_inv_raw(p))
}

fn norm_s_inv_raw(p: f64) -> f64 {
    if p == 0.5 {
        return 0.0;
    }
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
    let mut x = if p < p_low {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= p_high {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    let e = if p < 0.5 {
        0.5 * erfc_exact(-x * FRAC_1_SQRT_2) - p
    } else {
        (1.0 - p) - 0.5 * erfc_exact(x * FRAC_1_SQRT_2)
    };
    let u = e * SQRT_2PI * (0.5 * x * x).exp();
    if u.is_finite() {
        x -= u / (1.0 + 0.5 * x * u);
    }
    x
}

mod bessel;
mod distributions;
mod regression_tests;

pub use bessel::{bessel_i, bessel_j, bessel_k, bessel_y};
pub use distributions::{
    fn_beta_dist, fn_beta_inv, fn_binom_dist, fn_binom_dist_range, fn_binom_inv, fn_chisq_dist,
    fn_chisq_dist_rt, fn_chisq_inv, fn_chisq_inv_rt, fn_chisq_test, fn_confidence_norm,
    fn_confidence_t, fn_expon_dist, fn_f_dist, fn_f_dist_rt, fn_f_inv, fn_f_inv_rt, fn_fisher,
    fn_fisherinv, fn_gamma_dist, fn_gamma_inv, fn_hypgeom_dist, fn_lognorm_dist, fn_lognorm_inv,
    fn_negbinom_dist, fn_norm_dist, fn_norm_inv, fn_percentrank, fn_permut, fn_permutationa,
    fn_poisson_dist, fn_prob, fn_rank, fn_t_dist, fn_t_dist_2t, fn_t_dist_rt, fn_t_inv,
    fn_t_inv_2t, fn_trimmean, fn_weibull_dist,
};
pub use regression_tests::{
    fn_f_test, fn_forecast, fn_frequency, fn_kurt, fn_linest_logest, fn_mode_mult,
    fn_pearson_correl, fn_seriessum, fn_skew, fn_steyx, fn_sumx_pair, fn_t_test, fn_trend_growth,
    fn_z_test,
};
