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
    // Excel vendor quirk: T.INV(0, 1) returns #DIV/0!, whereas T.INV(0, df >= 2) returns #NUM!.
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

fn binom_pmf(k: i64, n: i64, p: f64) -> f64 {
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

fn bessel_j_series(x: f64, n: usize) -> f64 {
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

fn bessel_j_large(x: f64, n: usize) -> f64 {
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

fn bessel_j_miller(x: f64, n: usize, j0_ref: f64) -> f64 {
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

fn bessel_jy_asymptotic(x: f64, n: usize) -> (f64, f64) {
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

fn bessel_y0_series(x: f64) -> f64 {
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

fn bessel_y1_wronskian(x: f64) -> f64 {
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

fn bessel_i_series(x: f64, n: usize) -> f64 {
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

fn bessel_i_asymptotic(x: f64, n: usize) -> f64 {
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

fn bessel_k01_small(x: f64) -> (f64, f64) {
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

fn bessel_k01_large(x: f64) -> (f64, f64) {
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

struct OlsFit {
    slopes_user_order: Vec<f64>,
    se_slopes_user_order: Vec<f64>,
    intercept: f64,
    se_intercept: Option<f64>,
    r2: f64,
    se_y: Option<f64>,
    f_stat: Option<f64>,
    df: f64,
    ss_reg: f64,
    ss_resid: f64,
}

fn extract_regression_xy(
    y_grid: &ArrayGrid,
    x_opt: Option<&ArrayGrid>,
) -> Result<(Vec<f64>, usize, Vec<Vec<f64>>, bool), CalcError> {
    let mut ys = Vec::with_capacity((y_grid.rows as usize) * (y_grid.cols as usize));
    for v in &y_grid.data {
        match v {
            CellValue::Error(e) => return Err(*e),
            CellValue::Number(n) => ys.push(*n),
            _ => return Err(CalcError::Value),
        }
    }
    if ys.is_empty() {
        return Err(CalcError::Value);
    }
    let y_is_col = y_grid.rows >= (y_grid.cols as u32);
    let n_obs = ys.len();

    match x_opt {
        None => {
            let col: Vec<f64> = (1..=n_obs).map(|i| i as f64).collect();
            Ok((ys, n_obs, vec![col], y_is_col))
        }
        Some(xg) => {
            for v in &xg.data {
                match v {
                    CellValue::Error(e) => return Err(*e),
                    CellValue::Number(_) => {}
                    _ => return Err(CalcError::Value),
                }
            }
            let yr = y_grid.rows as usize;
            let yc = y_grid.cols as usize;
            let xr = xg.rows as usize;
            let xc = xg.cols as usize;
            if yr > 1 && yc == 1 {
                if xr != yr {
                    return Err(CalcError::Ref);
                }
                let mut cols = Vec::with_capacity(xc);
                for c in 0..xc {
                    let mut v = Vec::with_capacity(yr);
                    for r in 0..yr {
                        if let CellValue::Number(n) = xg.get(r as u32, c as u16) {
                            v.push(*n);
                        }
                    }
                    cols.push(v);
                }
                Ok((ys, yr, cols, true))
            } else if yr == 1 && yc > 1 {
                if xc != yc {
                    return Err(CalcError::Ref);
                }
                let mut cols = Vec::with_capacity(xr);
                for r in 0..xr {
                    let mut v = Vec::with_capacity(yc);
                    for c in 0..yc {
                        if let CellValue::Number(n) = xg.get(r as u32, c as u16) {
                            v.push(*n);
                        }
                    }
                    cols.push(v);
                }
                Ok((ys, yc, cols, false))
            } else if yr == 1 && yc == 1 {
                if xr != 1 || xc != 1 {
                    return Err(CalcError::Ref);
                }
                let x0 = match &xg.data[0] {
                    CellValue::Number(n) => *n,
                    _ => return Err(CalcError::Value),
                };
                Ok((ys, 1, vec![vec![x0]], true))
            } else {
                if xr != yr || xc != yc {
                    return Err(CalcError::Ref);
                }
                let mut col = Vec::with_capacity(n_obs);
                for v in &xg.data {
                    if let CellValue::Number(n) = v {
                        col.push(*n);
                    }
                }
                Ok((ys, n_obs, vec![col], true))
            }
        }
    }
}

fn solve_ols(ys: &[f64], x_cols: &[Vec<f64>], has_const: bool) -> Result<OlsFit, CalcError> {
    let n = ys.len();
    let k = x_cols.len();
    if n == 0 || k == 0 {
        return Err(CalcError::Value);
    }

    let p_tot = k + if has_const { 1 } else { 0 };
    let mut mat = vec![vec![0.0f64; p_tot]; n];
    let mut shifts = vec![0.0f64; p_tot];
    let mut pre_norms = vec![0.0f64; p_tot];
    let mut non_const_col = vec![true; p_tot];

    if has_const {
        for r in 0..n {
            mat[r][0] = 1.0;
        }
        pre_norms[0] = (n as f64).sqrt();
        for j in 0..k {
            let col = &x_cols[j];
            let mut sq = 0.0f64;
            let mut c_min = f64::INFINITY;
            let mut c_max = f64::NEG_INFINITY;
            for &v in col {
                sq += v * v;
                if v < c_min {
                    c_min = v;
                }
                if v > c_max {
                    c_max = v;
                }
            }
            pre_norms[1 + j] = sq.sqrt();
            if c_max == c_min {
                non_const_col[1 + j] = false;
                for r in 0..n {
                    mat[r][1 + j] = col[r];
                }
            } else if (c_max - c_min) < 0.05 * col[0].abs() {
                shifts[1 + j] = col[0];
                for r in 0..n {
                    mat[r][1 + j] = col[r] - col[0];
                }
            } else {
                for r in 0..n {
                    mat[r][1 + j] = col[r];
                }
            }
        }
    } else {
        for j in 0..k {
            let col = &x_cols[j];
            let sq: f64 = col.iter().map(|v| v * v).sum();
            pre_norms[j] = sq.sqrt();
            if sq == 0.0 {
                non_const_col[j] = false;
            }
            for r in 0..n {
                mat[r][j] = col[r];
            }
        }
    }

    let mut rhs = ys.to_vec();
    let start = if has_const {
        let mut v: Vec<f64> = (0..n).map(|r| mat[r][0]).collect();
        let nv = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if nv > 0.0 {
            v[0] += if v[0] >= 0.0 { nv } else { -nv };
            let un = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if un > 0.0 {
                for x in v.iter_mut() {
                    *x /= un;
                }
                for c in 0..p_tot {
                    let dot: f64 = (0..n).map(|r| v[r] * mat[r][c]).sum();
                    for r in 0..n {
                        mat[r][c] -= 2.0 * v[r] * dot;
                    }
                }
                let rdot: f64 = (0..n).map(|r| v[r] * rhs[r]).sum();
                for r in 0..n {
                    rhs[r] -= 2.0 * v[r] * rdot;
                }
            }
        }
        1usize
    } else {
        0usize
    };

    let mut post_norms = vec![0.0f64; p_tot];
    for j in 0..p_tot {
        post_norms[j] = (start..n)
            .map(|r| mat[r][j] * mat[r][j])
            .sum::<f64>()
            .sqrt();
    }

    let mut perm: Vec<usize> = (0..p_tot).collect();
    let tol = 5.5e-7f64;
    let mut steps_used = 0usize;
    let max_steps = k.min(n.saturating_sub(start));

    for s in 0..max_steps {
        let row_k = start + s;
        let mut best = row_k;
        let mut best_rn = -1.0f64;
        for j in row_k..p_tot {
            let rn = (row_k..n)
                .map(|r| mat[r][j] * mat[r][j])
                .sum::<f64>()
                .sqrt();
            if rn > best_rn {
                best_rn = rn;
                best = j;
            }
        }
        let orig_j = perm[best];
        if best_rn < tol * post_norms[orig_j] {
            break;
        }
        if best != row_k {
            for r in 0..n {
                mat[r].swap(row_k, best);
            }
            perm.swap(row_k, best);
        }
        if non_const_col[orig_j] && best_rn > 0.0 {
            let mlen = n - row_k;
            let mut v: Vec<f64> = (0..mlen).map(|i| mat[row_k + i][row_k]).collect();
            let nv = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if nv > 0.0 {
                v[0] += if v[0] >= 0.0 { nv } else { -nv };
                let un = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                if un > 0.0 {
                    for x in v.iter_mut() {
                        *x /= un;
                    }
                    for c in row_k..p_tot {
                        let dot: f64 = (0..mlen).map(|i| v[i] * mat[row_k + i][c]).sum();
                        for i in 0..mlen {
                            mat[row_k + i][c] -= 2.0 * v[i] * dot;
                        }
                    }
                    let rdot: f64 = (0..mlen).map(|i| v[i] * rhs[row_k + i]).sum();
                    for i in 0..mlen {
                        rhs[row_k + i] -= 2.0 * v[i] * rdot;
                    }
                }
            }
        }
        steps_used += 1;
    }

    let tot_active = start + steps_used;
    let mut valid_diag = vec![false; tot_active];
    for i in 0..tot_active {
        let oj = perm[i];
        if non_const_col[oj] && mat[i][i].abs() > tol * post_norms[oj] && mat[i][i].abs() > 0.0 {
            valid_diag[i] = true;
        }
    }

    let mut beta_piv = vec![0.0f64; tot_active];
    for i in (0..tot_active).rev() {
        if valid_diag[i] {
            let mut s_val = rhs[i];
            for m in (i + 1)..tot_active {
                s_val -= mat[i][m] * beta_piv[m];
            }
            beta_piv[i] = s_val / mat[i][i];
        }
    }

    let mut coeffs_full = vec![0.0f64; p_tot];
    for i in 0..tot_active {
        coeffs_full[perm[i]] = beta_piv[i];
    }
    if has_const {
        for j in 1..p_tot {
            if shifts[j] != 0.0 {
                coeffs_full[0] -= shifts[j] * coeffs_full[j];
            }
        }
    }

    let ss_reg: f64 = (start..tot_active).map(|r| rhs[r] * rhs[r]).sum();
    let ss_resid: f64 = (tot_active..n).map(|r| rhs[r] * rhs[r]).sum();
    let ss_tot = ss_reg + ss_resid;
    let r2 = if ss_tot <= 0.0 {
        if ss_resid <= 1e-24 {
            1.0
        } else {
            0.0
        }
    } else {
        (ss_reg / ss_tot).clamp(0.0, 1.0)
    };

    let df = (n.saturating_sub(tot_active)) as f64;
    let mse = if df > 0.0 { Some(ss_resid / df) } else { None };
    let se_y = mse.map(|v| v.sqrt());

    let mut r_mat = vec![vec![0.0f64; tot_active]; tot_active];
    for r in 0..tot_active {
        for c in r..tot_active {
            r_mat[r][c] = mat[r][c];
        }
    }
    if has_const {
        let neg_sqrt_n = -(n as f64).sqrt();
        for c in 1..tot_active {
            let oj = perm[c];
            if shifts[oj] != 0.0 {
                r_mat[0][c] += neg_sqrt_n * shifts[oj];
            }
        }
    }

    let mut r_inv = vec![vec![0.0f64; tot_active]; tot_active];
    for i in (0..tot_active).rev() {
        if !valid_diag[i] {
            continue;
        }
        r_inv[i][i] = 1.0 / r_mat[i][i];
        for j in (i + 1)..tot_active {
            if !valid_diag[j] {
                continue;
            }
            let mut sum = 0.0f64;
            for l in (i + 1)..=j {
                if valid_diag[l] {
                    sum += r_mat[i][l] * r_inv[l][j];
                }
            }
            r_inv[i][j] = -sum / r_mat[i][i];
        }
    }

    let mut se_full = vec![0.0f64; p_tot];
    if let Some(s2) = mse {
        for i in 0..tot_active {
            if valid_diag[i] {
                let norm_sq: f64 = (i..tot_active).map(|j| r_inv[i][j] * r_inv[i][j]).sum();
                se_full[perm[i]] = (s2 * norm_sq).max(0.0).sqrt();
            }
        }
    }

    let intercept = if has_const { coeffs_full[0] } else { 0.0 };
    let se_intercept = if has_const {
        mse.map(|_| se_full[0])
    } else {
        None
    };
    let offset = if has_const { 1 } else { 0 };
    let slopes_user: Vec<f64> = (0..k).map(|j| coeffs_full[offset + j]).collect();
    let se_slopes_user: Vec<f64> = (0..k).map(|j| se_full[offset + j]).collect();

    let reg_df = steps_used;
    let f_stat = match mse {
        Some(s2) if s2 > 0.0 && reg_df > 0 => Some((ss_reg / (reg_df as f64)) / s2),
        Some(s2) if s2 > 0.0 && reg_df == 0 => Some(0.0),
        _ => None,
    };

    Ok(OlsFit {
        slopes_user_order: slopes_user,
        se_slopes_user_order: se_slopes_user,
        intercept,
        se_intercept,
        r2,
        se_y,
        f_stat,
        df,
        ss_reg,
        ss_resid,
    })
}

pub fn fn_linest_logest(
    y_grid: &ArrayGrid,
    x_opt: Option<&ArrayGrid>,
    has_const: bool,
    stats: bool,
    is_logest: bool,
) -> Result<ArrayGrid, CalcError> {
    let (mut ys, _n, x_cols, _y_is_col) = extract_regression_xy(y_grid, x_opt)?;
    if is_logest {
        for y in &mut ys {
            if *y <= 0.0 {
                return Err(CalcError::Num);
            }
            *y = y.ln();
        }
    }
    let fit = solve_ols(&ys, &x_cols, has_const)?;
    let k = x_cols.len();
    let out_cols = (k + 1) as u16;
    let out_rows = if stats { 5u32 } else { 1u32 };
    let mut data =
        vec![CellValue::Error(CalcError::NotAvailable); (out_rows as usize) * (out_cols as usize)];

    for (pos, j) in (0..k).rev().enumerate() {
        let v = if is_logest {
            fit.slopes_user_order[j].exp()
        } else {
            fit.slopes_user_order[j]
        };
        data[pos] = CellValue::Number(normalize_excel_f64(v));
    }
    let b_val = if has_const {
        if is_logest {
            fit.intercept.exp()
        } else {
            fit.intercept
        }
    } else if is_logest {
        1.0
    } else {
        0.0
    };
    data[k] = CellValue::Number(normalize_excel_f64(b_val));

    if stats {
        let row_stride = out_cols as usize;
        for (pos, j) in (0..k).rev().enumerate() {
            data[row_stride + pos] = match fit.se_y {
                Some(_) => CellValue::Number(normalize_excel_f64(fit.se_slopes_user_order[j])),
                None => CellValue::Error(CalcError::Num),
            };
        }
        data[row_stride + k] = if !has_const {
            CellValue::Error(CalcError::NotAvailable)
        } else {
            match fit.se_intercept {
                Some(se) => CellValue::Number(normalize_excel_f64(se)),
                None => CellValue::Error(CalcError::Num),
            }
        };

        data[2 * row_stride] = CellValue::Number(normalize_excel_f64(fit.r2));
        data[2 * row_stride + 1] = match fit.se_y {
            Some(sey) => CellValue::Number(normalize_excel_f64(sey)),
            None => CellValue::Error(CalcError::Num),
        };

        data[3 * row_stride] = match fit.f_stat {
            Some(f) if f.is_finite() => CellValue::Number(normalize_excel_f64(f)),
            _ => CellValue::Error(CalcError::Num),
        };
        data[3 * row_stride + 1] = CellValue::Number(fit.df);

        data[4 * row_stride] = CellValue::Number(normalize_excel_f64(fit.ss_reg));
        data[4 * row_stride + 1] = CellValue::Number(normalize_excel_f64(fit.ss_resid));
    }

    Ok(ArrayGrid {
        rows: out_rows,
        cols: out_cols,
        data,
    })
}

pub fn fn_trend_growth(
    y_grid: &ArrayGrid,
    x_opt: Option<&ArrayGrid>,
    new_x_opt: Option<&ArrayGrid>,
    has_const: bool,
    is_growth: bool,
) -> Result<ArrayGrid, CalcError> {
    let (mut ys, _n, x_cols, y_is_col) = extract_regression_xy(y_grid, x_opt)?;
    if is_growth {
        for y in &mut ys {
            if *y <= 0.0 {
                return Err(CalcError::Num);
            }
            *y = y.ln();
        }
    }
    let fit = solve_ols(&ys, &x_cols, has_const)?;
    let k = x_cols.len();

    match new_x_opt {
        None => {
            let m = x_cols[0].len();
            let mut out = Vec::with_capacity(m);
            for i in 0..m {
                let mut lin = if has_const { fit.intercept } else { 0.0 };
                for j in 0..k {
                    lin += fit.slopes_user_order[j] * x_cols[j][i];
                }
                let val = if is_growth { lin.exp() } else { lin };
                if !val.is_finite() {
                    return Err(CalcError::Num);
                }
                out.push(CellValue::Number(normalize_excel_f64(val)));
            }
            Ok(ArrayGrid {
                rows: y_grid.rows,
                cols: y_grid.cols,
                data: out,
            })
        }
        Some(nx) => {
            for v in &nx.data {
                match v {
                    CellValue::Error(e) => return Err(*e),
                    CellValue::Number(_) => {}
                    _ => return Err(CalcError::Value),
                }
            }
            if k == 1 {
                let mut out = Vec::with_capacity(nx.data.len());
                for v in &nx.data {
                    let xv = match v {
                        CellValue::Number(n) => *n,
                        _ => return Err(CalcError::Value),
                    };
                    let lin = (if has_const { fit.intercept } else { 0.0 })
                        + fit.slopes_user_order[0] * xv;
                    let val = if is_growth { lin.exp() } else { lin };
                    if !val.is_finite() {
                        return Err(CalcError::Num);
                    }
                    out.push(CellValue::Number(normalize_excel_f64(val)));
                }
                Ok(ArrayGrid {
                    rows: nx.rows,
                    cols: nx.cols,
                    data: out,
                })
            } else if y_is_col {
                if (nx.cols as usize) != k {
                    return Err(CalcError::Ref);
                }
                let m = nx.rows;
                let mut out = Vec::with_capacity(m as usize);
                for r in 0..m {
                    let mut lin = if has_const { fit.intercept } else { 0.0 };
                    for c in 0..k {
                        if let CellValue::Number(xv) = nx.get(r, c as u16) {
                            lin += fit.slopes_user_order[c] * (*xv);
                        }
                    }
                    let val = if is_growth { lin.exp() } else { lin };
                    if !val.is_finite() {
                        return Err(CalcError::Num);
                    }
                    out.push(CellValue::Number(normalize_excel_f64(val)));
                }
                Ok(ArrayGrid {
                    rows: m,
                    cols: 1,
                    data: out,
                })
            } else {
                if (nx.rows as usize) != k {
                    return Err(CalcError::Ref);
                }
                let m = nx.cols;
                let mut out = Vec::with_capacity(m as usize);
                for c in 0..m {
                    let mut lin = if has_const { fit.intercept } else { 0.0 };
                    for r in 0..k {
                        if let CellValue::Number(xv) = nx.get(r as u32, c) {
                            lin += fit.slopes_user_order[r] * (*xv);
                        }
                    }
                    let val = if is_growth { lin.exp() } else { lin };
                    if !val.is_finite() {
                        return Err(CalcError::Num);
                    }
                    out.push(CellValue::Number(normalize_excel_f64(val)));
                }
                Ok(ArrayGrid {
                    rows: 1,
                    cols: m,
                    data: out,
                })
            }
        }
    }
}

pub fn fn_skew(nums: &[f64], population: bool) -> Result<f64, CalcError> {
    let n = nums.len();
    if n < 3 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mean = nums.iter().sum::<f64>() / nf;
    let m2: f64 = nums.iter().map(|&x| (x - mean) * (x - mean)).sum();
    if m2 <= 0.0 {
        return Err(CalcError::DivZero);
    }
    if population {
        let sd = (m2 / nf).sqrt();
        if sd == 0.0 {
            return Err(CalcError::DivZero);
        }
        let m3: f64 = nums.iter().map(|&x| ((x - mean) / sd).powi(3)).sum();
        Ok(normalize_excel_f64(m3 / nf))
    } else {
        let sd = (m2 / (nf - 1.0)).sqrt();
        if sd == 0.0 {
            return Err(CalcError::DivZero);
        }
        let m3: f64 = nums.iter().map(|&x| ((x - mean) / sd).powi(3)).sum();
        Ok(normalize_excel_f64(m3 * nf / ((nf - 1.0) * (nf - 2.0))))
    }
}

pub fn fn_kurt(nums: &[f64]) -> Result<f64, CalcError> {
    let n = nums.len();
    if n < 4 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mean = nums.iter().sum::<f64>() / nf;
    let m2: f64 = nums.iter().map(|&x| (x - mean) * (x - mean)).sum();
    if m2 <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let sd = (m2 / (nf - 1.0)).sqrt();
    if sd == 0.0 {
        return Err(CalcError::DivZero);
    }
    let m4: f64 = nums.iter().map(|&x| ((x - mean) / sd).powi(4)).sum();
    let t1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * m4;
    let t2 = (3.0 * (nf - 1.0) * (nf - 1.0)) / ((nf - 2.0) * (nf - 3.0));
    Ok(normalize_excel_f64(t1 - t2))
}

pub fn fn_mode_mult(nums: &[f64]) -> Result<ArrayGrid, CalcError> {
    let mut counts: Vec<(f64, usize)> = Vec::new();
    let mut max_cnt = 0usize;
    for &x in nums {
        if let Some(entry) = counts.iter_mut().find(|(v, _)| (*v - x).abs() <= 1e-12) {
            entry.1 += 1;
            if entry.1 > max_cnt {
                max_cnt = entry.1;
            }
        } else {
            counts.push((x, 1));
            if 1 > max_cnt {
                max_cnt = 1;
            }
        }
    }
    if max_cnt < 2 {
        return Err(CalcError::NotAvailable);
    }
    let modes: Vec<CellValue> = counts
        .into_iter()
        .filter(|(_, c)| *c == max_cnt)
        .map(|(v, _)| CellValue::Number(normalize_excel_f64(v)))
        .collect();
    ArrayGrid::new(modes.len() as u32, 1, modes)
}

pub fn fn_frequency(data: &[f64], bins: &[f64]) -> Result<ArrayGrid, CalcError> {
    if bins.is_empty() {
        return ArrayGrid::new(1, 1, vec![CellValue::Number(data.len() as f64)]);
    }
    let mut indexed_bins: Vec<(usize, f64)> = bins.iter().copied().enumerate().collect();
    indexed_bins.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut bin_counts = vec![0usize; bins.len() + 1];
    for &x in data {
        let mut placed = false;
        for &(orig_idx, b_val) in &indexed_bins {
            if x <= b_val {
                bin_counts[orig_idx] += 1;
                placed = true;
                break;
            }
        }
        if !placed {
            bin_counts[bins.len()] += 1;
        }
    }
    let out: Vec<CellValue> = bin_counts
        .into_iter()
        .map(|c| CellValue::Number(c as f64))
        .collect();
    ArrayGrid::new(out.len() as u32, 1, out)
}

pub fn fn_sumx_pair(gx: &ArrayGrid, gy: &ArrayGrid, kind: u8) -> Result<f64, CalcError> {
    for v in gx.data.iter().chain(gy.data.iter()) {
        if let CellValue::Error(e) = v {
            return Err(*e);
        }
    }
    if gx.data.len() != gy.data.len() {
        return Err(CalcError::NotAvailable);
    }
    let mut acc = 0.0f64;
    for (vx, vy) in gx.data.iter().zip(gy.data.iter()) {
        if let (CellValue::Number(x), CellValue::Number(y)) = (vx, vy) {
            let term = match kind {
                0 => x * x - y * y,
                1 => x * x + y * y,
                _ => (x - y) * (x - y),
            };
            acc += term;
        }
    }
    if !acc.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(acc))
}

pub fn fn_seriessum(x: f64, n: f64, m: f64, coeffs: &[f64]) -> Result<f64, CalcError> {
    if !x.is_finite() || !n.is_finite() || !m.is_finite() || coeffs.is_empty() {
        return Err(CalcError::Value);
    }
    let mut acc = 0.0f64;
    for (i, &c) in coeffs.iter().enumerate() {
        let exp = n + (i as f64) * m;
        if x == 0.0 && exp <= 0.0 {
            return Err(CalcError::Num);
        }
        let p = x.powf(exp);
        if !p.is_finite() {
            return Err(CalcError::Num);
        }
        acc += c * p;
    }
    if !acc.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(acc))
}

fn paired_numeric_xy(gy: &ArrayGrid, gx: &ArrayGrid) -> Result<(Vec<f64>, Vec<f64>), CalcError> {
    for v in gy.data.iter().chain(gx.data.iter()) {
        if let CellValue::Error(e) = v {
            return Err(*e);
        }
    }
    if gy.data.len() != gx.data.len() || gy.data.is_empty() {
        return Err(CalcError::NotAvailable);
    }
    let mut ys = Vec::new();
    let mut xs = Vec::new();
    for (vy, vx) in gy.data.iter().zip(gx.data.iter()) {
        if let (CellValue::Number(y), CellValue::Number(x)) = (vy, vx) {
            ys.push(*y);
            xs.push(*x);
        }
    }
    Ok((ys, xs))
}

pub fn fn_pearson_correl(gy: &ArrayGrid, gx: &ArrayGrid) -> Result<f64, CalcError> {
    let (ys, xs) = paired_numeric_xy(gy, gx)?;
    let n = ys.len();
    if n < 2 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mx = xs.iter().sum::<f64>() / nf;
    let my = ys.iter().sum::<f64>() / nf;
    let mut sxx = 0.0f64;
    let mut syy = 0.0f64;
    let mut sxy = 0.0f64;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    if sxx <= 0.0 || syy <= 0.0 {
        return Err(CalcError::DivZero);
    }
    Ok(normalize_excel_f64(
        (sxy / (sxx * syy).sqrt()).clamp(-1.0, 1.0),
    ))
}

pub fn fn_steyx(gy: &ArrayGrid, gx: &ArrayGrid) -> Result<f64, CalcError> {
    let (ys, xs) = paired_numeric_xy(gy, gx)?;
    let n = ys.len();
    if n < 3 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mx = xs.iter().sum::<f64>() / nf;
    let my = ys.iter().sum::<f64>() / nf;
    let mut sxx = 0.0f64;
    let mut syy = 0.0f64;
    let mut sxy = 0.0f64;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    if sxx <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let sse = (syy - (sxy * sxy) / sxx).max(0.0);
    Ok(normalize_excel_f64((sse / (nf - 2.0)).sqrt()))
}

pub fn fn_forecast(x0: f64, gy: &ArrayGrid, gx: &ArrayGrid) -> Result<f64, CalcError> {
    if !x0.is_finite() {
        return Err(CalcError::Value);
    }
    let (ys, xs) = paired_numeric_xy(gy, gx)?;
    let n = ys.len();
    if n == 0 {
        return Err(CalcError::NotAvailable);
    }
    let nf = n as f64;
    let mx = xs.iter().sum::<f64>() / nf;
    let my = ys.iter().sum::<f64>() / nf;
    let mut sxx = 0.0f64;
    let mut sxy = 0.0f64;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        sxx += dx * dx;
        sxy += dx * (y - my);
    }
    if sxx <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let b = sxy / sxx;
    let a = my - b * mx;
    Ok(normalize_excel_f64(a + b * x0))
}

pub fn fn_f_test(a: &[f64], b: &[f64]) -> Result<f64, CalcError> {
    if a.len() < 2 || b.len() < 2 {
        return Err(CalcError::DivZero);
    }
    let n1 = a.len() as f64;
    let n2 = b.len() as f64;
    let m1 = a.iter().sum::<f64>() / n1;
    let m2 = b.iter().sum::<f64>() / n2;
    let v1 = a.iter().map(|&x| (x - m1) * (x - m1)).sum::<f64>() / (n1 - 1.0);
    let v2 = b.iter().map(|&x| (x - m2) * (x - m2)).sum::<f64>() / (n2 - 1.0);
    if v1 <= 0.0 || v2 <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let p_lower = fn_f_dist(v1 / v2, n1 - 1.0, n2 - 1.0, true)?;
    let p = 2.0 * p_lower.min(1.0 - p_lower);
    Ok(normalize_excel_f64(p.clamp(0.0, 1.0)))
}

pub fn fn_t_test(
    g1: &ArrayGrid,
    g2: &ArrayGrid,
    tails_raw: f64,
    kind_raw: f64,
) -> Result<f64, CalcError> {
    let tails = tails_raw.trunc() as i32;
    let kind = kind_raw.trunc() as i32;
    if !matches!(tails, 1 | 2) || !matches!(kind, 1..=3) {
        return Err(CalcError::Num);
    }
    for v in g1.data.iter().chain(g2.data.iter()) {
        if let CellValue::Error(e) = v {
            return Err(*e);
        }
    }
    let (t_abs, df) = if kind == 1 {
        let (xs, ys) = paired_numeric_xy(g1, g2)?;
        let n = xs.len();
        if n < 2 {
            return Err(CalcError::DivZero);
        }
        let nf = n as f64;
        let diffs: Vec<f64> = xs.iter().zip(ys.iter()).map(|(a, b)| a - b).collect();
        let md = diffs.iter().sum::<f64>() / nf;
        let vd = diffs.iter().map(|&d| (d - md) * (d - md)).sum::<f64>() / (nf - 1.0);
        if vd <= 0.0 {
            return Err(CalcError::DivZero);
        }
        (md.abs() / (vd / nf).sqrt(), nf - 1.0)
    } else {
        let a: Vec<f64> = g1
            .data
            .iter()
            .filter_map(|v| {
                if let CellValue::Number(n) = v {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        let b: Vec<f64> = g2
            .data
            .iter()
            .filter_map(|v| {
                if let CellValue::Number(n) = v {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        if a.len() < 2 || b.len() < 2 {
            return Err(CalcError::DivZero);
        }
        let n1 = a.len() as f64;
        let n2 = b.len() as f64;
        let m1 = a.iter().sum::<f64>() / n1;
        let m2 = b.iter().sum::<f64>() / n2;
        let v1 = a.iter().map(|&x| (x - m1) * (x - m1)).sum::<f64>() / (n1 - 1.0);
        let v2 = b.iter().map(|&x| (x - m2) * (x - m2)).sum::<f64>() / (n2 - 1.0);
        if kind == 2 {
            let df_p = n1 + n2 - 2.0;
            let sp2 = ((n1 - 1.0) * v1 + (n2 - 1.0) * v2) / df_p;
            if sp2 <= 0.0 {
                return Err(CalcError::DivZero);
            }
            let se = (sp2 * (1.0 / n1 + 1.0 / n2)).sqrt();
            ((m1 - m2).abs() / se, df_p)
        } else {
            let s1 = v1 / n1;
            let s2 = v2 / n2;
            let sum_s = s1 + s2;
            if sum_s <= 0.0 {
                return Err(CalcError::DivZero);
            }
            let df_w = (sum_s * sum_s) / ((s1 * s1) / (n1 - 1.0) + (s2 * s2) / (n2 - 1.0));
            ((m1 - m2).abs() / sum_s.sqrt(), df_w)
        }
    };
    let u = df / (df + t_abs * t_abs);
    let p_two = betainc(u, 0.5 * df, 0.5)?;
    let p = if tails == 1 { 0.5 * p_two } else { p_two };
    Ok(normalize_excel_f64(p))
}

pub fn fn_z_test(nums: &[f64], x: f64, sigma_opt: Option<f64>) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::NotAvailable);
    }
    let nf = nums.len() as f64;
    let mean = nums.iter().sum::<f64>() / nf;
    let sigma = match sigma_opt {
        Some(s) => {
            if s <= 0.0 {
                return Err(CalcError::Num);
            }
            s
        }
        None => {
            if nums.len() < 2 {
                return Err(CalcError::DivZero);
            }
            let var = nums.iter().map(|&v| (v - mean) * (v - mean)).sum::<f64>() / (nf - 1.0);
            if var <= 0.0 {
                return Err(CalcError::DivZero);
            }
            var.sqrt()
        }
    };
    let z = (mean - x) / (sigma / nf.sqrt());
    let p = 1.0 - norm_s_cdf(z);
    Ok(normalize_excel_f64(p))
}
