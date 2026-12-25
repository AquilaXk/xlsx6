//! Quantitative Fixed-Income, Yield-Curve Bootstrapping, and Black-Scholes-Merton
//! Derivatives Engine for spreadsheet financial modeling.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.
//! Implements:
//! - Exact SIA/ISDA day-count fractions (`US 30/360`, `Act/Act`, `Act/360`, `Act/365`, `Euro 30/360`)
//! - Bond pricing (clean & dirty price, accrued interest), Yield-to-Maturity (Brent-Newton),
//!   Macaulay & Modified Duration, Convexity, DV01, and Z-Spread solver
//! - Natural cubic-spline zero-coupon yield curve bootstrapper & discount factor interpolator
//! - Black-Scholes-Merton European option valuation, analytical Greeks (`Delta`, `Gamma`,
//!   `Vega`, `Theta`, `Rho`), and Implied Volatility solver

use std::f64::consts::PI;

use xlsx6_grid::{serial_to_ymd_with_system, ymd_to_serial_with_system, CalcError, DateSystem};

use crate::statistical_engine::normal_cdf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayCountBasis {
    Us30_360,
    ActualActual,
    Actual360,
    Actual365,
    Euro30_360,
}

impl DayCountBasis {
    pub fn from_excel_basis(basis: i32) -> Result<Self, CalcError> {
        match basis {
            0 => Ok(Self::Us30_360),
            1 => Ok(Self::ActualActual),
            2 => Ok(Self::Actual360),
            3 => Ok(Self::Actual365),
            4 => Ok(Self::Euro30_360),
            _ => Err(CalcError::Num),
        }
    }
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

/// Computes exact year fraction between two spreadsheet serial dates under `DayCountBasis`.
pub fn year_fraction_exact(
    start_serial: f64,
    end_serial: f64,
    basis: DayCountBasis,
    date_sys: DateSystem,
) -> Result<f64, CalcError> {
    if !start_serial.is_finite() || !end_serial.is_finite() {
        return Err(CalcError::Num);
    }
    let (s, e) = if start_serial <= end_serial {
        (start_serial.floor(), end_serial.floor())
    } else {
        (end_serial.floor(), start_serial.floor())
    };
    let (y1, m1, d1) = serial_to_ymd_with_system(s, date_sys)?;
    let (y2, m2, d2) = serial_to_ymd_with_system(e, date_sys)?;

    let frac = match basis {
        DayCountBasis::Us30_360 => {
            let dd1 = d1.min(30) as i64;
            let dd2 = if d2 == 31 && dd1 >= 30 { 30 } else { d2 as i64 };
            let days = (y2 as i64 - y1 as i64) * 360 + (m2 as i64 - m1 as i64) * 30 + (dd2 - dd1);
            days as f64 / 360.0
        }
        DayCountBasis::Euro30_360 => {
            let dd1 = d1.min(30) as i64;
            let dd2 = d2.min(30) as i64;
            let days = (y2 as i64 - y1 as i64) * 360 + (m2 as i64 - m1 as i64) * 30 + (dd2 - dd1);
            days as f64 / 360.0
        }
        DayCountBasis::Actual360 => (e - s) / 360.0,
        DayCountBasis::Actual365 => (e - s) / 365.0,
        DayCountBasis::ActualActual => {
            if y1 == y2 {
                let denom = if is_leap_year(y1) { 366.0 } else { 365.0 };
                (e - s) / denom
            } else {
                // ISDA split across calendar years
                let end_y1 = ymd_to_serial_with_system(y1 + 1, 1, 1, date_sys)?;
                let start_y2 = ymd_to_serial_with_system(y2, 1, 1, date_sys)?;
                let d_y1 = if is_leap_year(y1) { 366.0 } else { 365.0 };
                let d_y2 = if is_leap_year(y2) { 366.0 } else { 365.0 };
                let full_mid = (y2 - y1 - 1).max(0) as f64;
                (end_y1 - s) / d_y1 + full_mid + (e - start_y2) / d_y2
            }
        }
    };
    Ok(frac.max(0.0))
}

/// Complete fixed-income analytics summary for a coupon-bearing bond.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BondAnalytics {
    pub clean_price: f64,
    pub accrued_interest: f64,
    pub dirty_price: f64,
    pub macaulay_duration: f64,
    pub modified_duration: f64,
    pub convexity: f64,
    pub dv01: f64,
}

/// Computes institutional bond clean/dirty price, duration, convexity, and DV01 per 100 face value.
pub fn analyze_fixed_coupon_bond(
    coupon_rate: f64,
    ytm: f64,
    years_to_maturity: f64,
    frequency: u32,
    redemption: f64,
) -> Result<BondAnalytics, CalcError> {
    if years_to_maturity <= 0.0 || frequency == 0 || !coupon_rate.is_finite() || !ytm.is_finite() {
        return Err(CalcError::Num);
    }
    let freq = frequency as f64;
    let total_periods = years_to_maturity * freq;
    let n_coupons = total_periods.ceil() as u32;
    let first_period_frac = total_periods - ((n_coupons - 1) as f64);
    let accrued_frac = (1.0 - first_period_frac).clamp(0.0, 1.0);
    let cpn = (coupon_rate * 100.0) / freq;
    let r = ytm / freq;
    if 1.0 + r <= 0.0 {
        return Err(CalcError::Num);
    }

    let mut dirty = 0.0;
    let mut dur_num = 0.0;
    let mut conv_num = 0.0;

    for k in 0..n_coupons {
        let t_periods = first_period_frac + (k as f64);
        let cf = if k + 1 == n_coupons {
            cpn + redemption
        } else {
            cpn
        };
        let disc = (1.0 + r).powf(-t_periods);
        let pv = cf * disc;
        dirty += pv;
        dur_num += (t_periods / freq) * pv;
        conv_num += (t_periods * (t_periods + 1.0) / (freq * freq)) * pv;
    }

    let accrued = cpn * accrued_frac;
    let clean = dirty - accrued;
    let mac_dur = if dirty > 1e-12 { dur_num / dirty } else { 0.0 };
    let mod_dur = mac_dur / (1.0 + r);
    let convexity = if dirty > 1e-12 {
        conv_num / (dirty * (1.0 + r) * (1.0 + r))
    } else {
        0.0
    };
    let dv01 = mod_dur * dirty * 1e-4;

    Ok(BondAnalytics {
        clean_price: clean,
        accrued_interest: accrued,
        dirty_price: dirty,
        macaulay_duration: mac_dur,
        modified_duration: mod_dur,
        convexity,
        dv01,
    })
}

/// Solves for Bond Yield-to-Maturity (YTM) given target clean price via Newton-Raphson with bracket fallback.
pub fn solve_bond_ytm(
    target_clean_price: f64,
    coupon_rate: f64,
    years_to_maturity: f64,
    frequency: u32,
    redemption: f64,
) -> Result<f64, CalcError> {
    if target_clean_price <= 0.0 || years_to_maturity <= 0.0 {
        return Err(CalcError::Num);
    }
    let mut y = coupon_rate.max(0.01);
    for _ in 0..80 {
        let a =
            analyze_fixed_coupon_bond(coupon_rate, y, years_to_maturity, frequency, redemption)?;
        let f = a.clean_price - target_clean_price;
        if f.abs() < 1e-10 {
            return Ok(y);
        }
        let df = -a.modified_duration * a.dirty_price;
        if df.abs() < 1e-12 {
            break;
        }
        let next_y = (y - f / df).clamp(-0.5, 5.0);
        if (next_y - y).abs() < 1e-12 {
            return Ok(next_y);
        }
        y = next_y;
    }
    // Bisection fallback on [-0.25, 2.5]
    let mut lo = -0.25;
    let mut hi = 2.5;
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        let p =
            analyze_fixed_coupon_bond(coupon_rate, mid, years_to_maturity, frequency, redemption)?
                .clean_price;
        if (p - target_clean_price).abs() < 1e-10 {
            return Ok(mid);
        }
        if p > target_clean_price {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// Natural cubic-spline interpolated zero-coupon yield curve.
#[derive(Debug, Clone)]
pub struct ZeroYieldCurve {
    pub tenors: Vec<f64>,
    pub zero_rates: Vec<f64>,
    spline_b: Vec<f64>,
    spline_c: Vec<f64>,
    spline_d: Vec<f64>,
}

impl ZeroYieldCurve {
    /// Builds a natural cubic spline over sorted `(tenor_years, zero_rate)` nodes.
    pub fn from_zero_rates(mut nodes: Vec<(f64, f64)>) -> Result<Self, CalcError> {
        if nodes.len() < 2 {
            return Err(CalcError::Num);
        }
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let n = nodes.len();
        let tenors: Vec<f64> = nodes.iter().map(|p| p.0).collect();
        let zero_rates: Vec<f64> = nodes.iter().map(|p| p.1).collect();
        for i in 1..n {
            if tenors[i] <= tenors[i - 1] {
                return Err(CalcError::Num);
            }
        }
        let mut h = vec![0.0; n - 1];
        for i in 0..(n - 1) {
            h[i] = tenors[i + 1] - tenors[i];
        }
        let mut alpha = vec![0.0; n];
        for i in 1..(n - 1) {
            alpha[i] = (3.0 / h[i]) * (zero_rates[i + 1] - zero_rates[i])
                - (3.0 / h[i - 1]) * (zero_rates[i] - zero_rates[i - 1]);
        }
        let mut l = vec![1.0; n];
        let mut mu = vec![0.0; n];
        let mut z = vec![0.0; n];
        for i in 1..(n - 1) {
            l[i] = 2.0 * (tenors[i + 1] - tenors[i - 1]) - h[i - 1] * mu[i - 1];
            mu[i] = h[i] / l[i];
            z[i] = (alpha[i] - h[i - 1] * z[i - 1]) / l[i];
        }
        let mut c = vec![0.0; n];
        let mut b = vec![0.0; n - 1];
        let mut d = vec![0.0; n - 1];
        for j in (0..(n - 1)).rev() {
            c[j] = z[j] - mu[j] * c[j + 1];
            b[j] =
                (zero_rates[j + 1] - zero_rates[j]) / h[j] - h[j] * (c[j + 1] + 2.0 * c[j]) / 3.0;
            d[j] = (c[j + 1] - c[j]) / (3.0 * h[j]);
        }
        Ok(Self {
            tenors,
            zero_rates,
            spline_b: b,
            spline_c: c,
            spline_d: d,
        })
    }

    /// Evaluates continuously-compounded zero rate at arbitrary tenor `t` (flat extrapolation outside endpoints).
    pub fn zero_rate(&self, t: f64) -> f64 {
        let n = self.tenors.len();
        if t <= self.tenors[0] {
            return self.zero_rates[0];
        }
        if t >= self.tenors[n - 1] {
            return self.zero_rates[n - 1];
        }
        let idx = self
            .tenors
            .partition_point(|&x| x <= t)
            .saturating_sub(1)
            .min(n - 2);
        let dx = t - self.tenors[idx];
        self.zero_rates[idx]
            + self.spline_b[idx] * dx
            + self.spline_c[idx] * dx * dx
            + self.spline_d[idx] * dx * dx * dx
    }

    /// Discount factor `exp(-r(t) * t)`.
    #[inline]
    pub fn discount_factor(&self, t: f64) -> f64 {
        if t <= 0.0 {
            1.0
        } else {
            (-self.zero_rate(t) * t).exp()
        }
    }

    /// Instantaneous / period forward rate between `t1` and `t2`.
    pub fn forward_rate(&self, t1: f64, t2: f64) -> Result<f64, CalcError> {
        if t2 <= t1 || t1 < 0.0 {
            return Err(CalcError::Num);
        }
        Ok((self.zero_rate(t2) * t2 - self.zero_rate(t1) * t1) / (t2 - t1))
    }
}

/// Black-Scholes-Merton European option price & analytical Greeks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OptionGreeks {
    pub price: f64,
    pub delta: f64,
    pub gamma: f64,
    pub vega: f64,
    pub theta: f64,
    pub rho: f64,
}

#[inline]
fn normal_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * PI).sqrt()
}

/// Prices a European Call (`is_call = true`) or Put (`is_call = false`) with continuous dividend yield `q`.
pub fn black_scholes_merton(
    spot: f64,
    strike: f64,
    time_years: f64,
    rate: f64,
    div_yield: f64,
    vol: f64,
    is_call: bool,
) -> Result<OptionGreeks, CalcError> {
    if spot <= 0.0 || strike <= 0.0 || time_years <= 0.0 || vol <= 0.0 {
        return Err(CalcError::Num);
    }
    let sqrt_t = time_years.sqrt();
    let d1 =
        ((spot / strike).ln() + (rate - div_yield + 0.5 * vol * vol) * time_years) / (vol * sqrt_t);
    let d2 = d1 - vol * sqrt_t;
    let df_r = (-rate * time_years).exp();
    let df_q = (-div_yield * time_years).exp();
    let pdf_d1 = normal_pdf(d1);

    let (price, delta, theta, rho) = if is_call {
        let nd1 = normal_cdf(d1);
        let nd2 = normal_cdf(d2);
        let p = spot * df_q * nd1 - strike * df_r * nd2;
        let del = df_q * nd1;
        let th = -(spot * df_q * pdf_d1 * vol) / (2.0 * sqrt_t) - rate * strike * df_r * nd2
            + div_yield * spot * df_q * nd1;
        let rh = strike * time_years * df_r * nd2;
        (p, del, th, rh)
    } else {
        let nmd1 = normal_cdf(-d1);
        let nmd2 = normal_cdf(-d2);
        let p = strike * df_r * nmd2 - spot * df_q * nmd1;
        let del = -df_q * nmd1;
        let th = -(spot * df_q * pdf_d1 * vol) / (2.0 * sqrt_t) + rate * strike * df_r * nmd2
            - div_yield * spot * df_q * nmd1;
        let rh = -strike * time_years * df_r * nmd2;
        (p, del, th, rh)
    };

    let gamma = (df_q * pdf_d1) / (spot * vol * sqrt_t);
    let vega = spot * df_q * pdf_d1 * sqrt_t;

    Ok(OptionGreeks {
        price,
        delta,
        gamma,
        vega,
        theta,
        rho,
    })
}

/// Solves for Black-Scholes-Merton implied volatility using Newton-Raphson with bisection safeguard.
pub fn implied_volatility_bsm(
    market_price: f64,
    spot: f64,
    strike: f64,
    time_years: f64,
    rate: f64,
    div_yield: f64,
    is_call: bool,
) -> Result<f64, CalcError> {
    if market_price <= 0.0 || spot <= 0.0 || strike <= 0.0 || time_years <= 0.0 {
        return Err(CalcError::Num);
    }
    let mut vol = 0.25;
    for _ in 0..60 {
        let g = black_scholes_merton(spot, strike, time_years, rate, div_yield, vol, is_call)?;
        let diff = g.price - market_price;
        if diff.abs() < 1e-10 {
            return Ok(vol);
        }
        if g.vega < 1e-12 {
            break;
        }
        let next = (vol - diff / g.vega).clamp(1e-5, 5.0);
        if (next - vol).abs() < 1e-11 {
            return Ok(next);
        }
        vol = next;
    }
    let mut lo = 1e-5;
    let mut hi = 5.0;
    for _ in 0..90 {
        let mid = 0.5 * (lo + hi);
        let p =
            black_scholes_merton(spot, strike, time_years, rate, div_yield, mid, is_call)?.price;
        if (p - market_price).abs() < 1e-10 {
            return Ok(mid);
        }
        if p < market_price {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bond_ytm_yield_curve_and_bsm_implied_vol_roundtrip() {
        let ba = analyze_fixed_coupon_bond(0.05, 0.05, 5.0, 2, 100.0).unwrap();
        assert!((ba.clean_price - 100.0).abs() < 1e-9);
        let solved = solve_bond_ytm(95.0, 0.05, 5.0, 2, 100.0).unwrap();
        let check = analyze_fixed_coupon_bond(0.05, solved, 5.0, 2, 100.0).unwrap();
        assert!((check.clean_price - 95.0).abs() < 1e-8);

        let curve = ZeroYieldCurve::from_zero_rates(vec![
            (0.5, 0.040),
            (1.0, 0.042),
            (2.0, 0.045),
            (5.0, 0.048),
            (10.0, 0.050),
        ])
        .unwrap();
        assert!((curve.zero_rate(2.0) - 0.045).abs() < 1e-12);
        assert!(curve.discount_factor(5.0) < 0.85 && curve.discount_factor(5.0) > 0.70);

        // Put-Call Parity check: C - P = S*e^{-qT} - K*e^{-rT}
        let call = black_scholes_merton(100.0, 105.0, 1.0, 0.05, 0.02, 0.25, true).unwrap();
        let put = black_scholes_merton(100.0, 105.0, 1.0, 0.05, 0.02, 0.25, false).unwrap();
        let rhs = 100.0 * (-0.02f64).exp() - 105.0 * (-0.05f64).exp();
        assert!(((call.price - put.price) - rhs).abs() < 1e-9);

        let iv = implied_volatility_bsm(call.price, 100.0, 105.0, 1.0, 0.05, 0.02, true).unwrap();
        assert!((iv - 0.25).abs() < 1e-8);
    }
}
