use super::*;

pub(super) fn tbill_dsm_valid(sett: f64, mat: f64) -> Result<f64, CalcError> {
    if sett < 0.0 || mat < 0.0 || !sett.is_finite() || !mat.is_finite() {
        return Err(CalcError::Num);
    }
    let si = sett.trunc() as i64;
    let mi = mat.trunc() as i64;
    if si >= mi {
        return Err(CalcError::Num);
    }
    let max_mat = crate::fn_datetime::fn_edate(si as f64, 12.0, false)?.trunc() as i64;
    if mi > max_mat {
        return Err(CalcError::Num);
    }
    Ok((mi - si) as f64)
}

pub fn fn_tbilleq(sett: f64, mat: f64, discount: f64) -> Result<f64, CalcError> {
    let dsm = tbill_dsm_valid(sett, mat)?;
    if discount <= 0.0 {
        return Err(CalcError::Num);
    }
    let denom = 360.0 - discount * dsm;
    if denom <= 0.0 {
        return Err(CalcError::Num);
    }
    if dsm <= 182.0 {
        Ok(normalize_excel_f64((365.0 * discount) / denom))
    } else {
        let price = 1.0 - discount * dsm / 360.0;
        if price <= 0.0 {
            return Err(CalcError::Num);
        }
        let x = if dsm == 366.0 { 1.0 } else { dsm / 365.0 };
        let disc = x * x - (2.0 * x - 1.0) * (1.0 - 1.0 / price);
        if disc < 0.0 {
            return Err(CalcError::Num);
        }
        Ok(normalize_excel_f64(
            2.0 * (disc.sqrt() - x) / (2.0 * x - 1.0),
        ))
    }
}

pub fn fn_tbillprice(sett: f64, mat: f64, discount: f64) -> Result<f64, CalcError> {
    let dsm = tbill_dsm_valid(sett, mat)?;
    if discount <= 0.0 {
        return Err(CalcError::Num);
    }
    let val = 100.0 * (1.0 - (discount * dsm) / 360.0);
    if val <= 0.0 {
        Err(CalcError::Num)
    } else {
        Ok(normalize_excel_f64(val))
    }
}

pub fn fn_tbillyield(sett: f64, mat: f64, pr: f64) -> Result<f64, CalcError> {
    let dsm = tbill_dsm_valid(sett, mat)?;
    if pr <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(((100.0 - pr) / pr) * (360.0 / dsm)))
}

pub fn fn_db(
    cost: f64,
    salvage: f64,
    life: f64,
    period: f64,
    month_opt: Option<f64>,
) -> Result<f64, CalcError> {
    let month = month_opt.unwrap_or(12.0).trunc() as i32;
    if cost < 0.0 || salvage < 0.0 || life <= 0.0 || period <= 0.0 || !(1..=12).contains(&month) {
        return Err(CalcError::Num);
    }
    let max_period = life + if month < 12 { 1.0 } else { 0.0 };
    if period > max_period {
        return Err(CalcError::Num);
    }
    if cost == 0.0 {
        return Ok(0.0);
    }
    let rate = if salvage == 0.0 {
        1.0
    } else {
        let raw = 1.0 - (salvage / cost).powf(1.0 / life);
        (raw * 1000.0).round() / 1000.0
    };
    let p_target = period.trunc() as i32;
    if p_target < 1 {
        return Err(CalcError::Num);
    }
    let first = cost * rate * (month as f64) / 12.0;
    if p_target == 1 {
        return Ok(normalize_excel_f64(first));
    }
    let mut total_depr = first;
    let life_i = life.trunc() as i32;
    for p in 2..=p_target {
        let d = if p == life_i + 1 && month < 12 {
            (cost - total_depr) * rate * ((12 - month) as f64) / 12.0
        } else {
            (cost - total_depr) * rate
        };
        if p == p_target {
            return Ok(normalize_excel_f64(d));
        }
        total_depr += d;
    }
    Ok(0.0)
}

pub fn fn_ddb(
    cost: f64,
    salvage: f64,
    life: f64,
    period: f64,
    factor_opt: Option<f64>,
) -> Result<f64, CalcError> {
    let factor = factor_opt.unwrap_or(2.0);
    if cost < 0.0 || salvage < 0.0 || life <= 0.0 || period <= 0.0 || period > life || factor <= 0.0
    {
        return Err(CalcError::Num);
    }
    if cost == 0.0 || cost <= salvage {
        return Ok(0.0);
    }
    let rate = (factor / life).min(1.0);
    let max_depr = (cost - salvage).max(0.0);
    if rate >= 1.0 {
        return Ok(if period <= 1.0 {
            normalize_excel_f64(max_depr)
        } else {
            0.0
        });
    }
    let prior = if period <= 1.0 {
        0.0
    } else {
        (cost * (1.0 - (1.0 - rate).powf(period - 1.0))).min(max_depr)
    };
    let book = cost - prior;
    let factor_p = if period < 1.0 {
        1.0 - (1.0 - rate).powf(period)
    } else {
        rate
    };
    let depr = (book * factor_p).min((max_depr - prior).max(0.0));
    Ok(normalize_excel_f64(depr))
}

pub fn fn_cumipmt_cumprinc(
    rate: f64,
    nper: f64,
    pv: f64,
    start_raw: f64,
    end_raw: f64,
    pay_type_raw: f64,
    is_princ: bool,
) -> Result<f64, CalcError> {
    let pay_type = pay_type_raw.trunc() as i32;
    if rate <= 0.0 || nper <= 0.0 || pv <= 0.0 || !matches!(pay_type, 0 | 1) {
        return Err(CalcError::Num);
    }
    if start_raw < 1.0 || end_raw < 1.0 || start_raw > end_raw || end_raw > nper {
        return Err(CalcError::Num);
    }
    // spreadsheet vendor quirk: CUMIPMT/CUMPRINC rounds start_period via ceil and end_period via floor.
    let start_p = start_raw.ceil() as i64;
    let end_p = end_raw.floor() as i64;
    if start_p > end_p {
        return Ok(0.0);
    }
    let pmt = crate::fn_fin_eng::fn_pmt(rate, nper, pv, 0.0, pay_type as f64)?;
    let mut sum_ipmt = 0.0f64;
    let mut sum_ppmt = 0.0f64;
    for per in start_p..=end_p {
        let ip = if per == 1 && pay_type == 1 {
            0.0
        } else {
            let fv_prev = if pay_type == 1 {
                crate::fn_fin_eng::fn_fv(rate, (per - 2) as f64, pmt, pv, 1.0)? - pmt
            } else {
                crate::fn_fin_eng::fn_fv(rate, (per - 1) as f64, pmt, pv, 0.0)?
            };
            fv_prev * rate
        };
        sum_ipmt += ip;
        sum_ppmt += pmt - ip;
    }
    Ok(normalize_excel_f64(if is_princ {
        sum_ppmt
    } else {
        sum_ipmt
    }))
}

pub fn fn_xirr(flows: &[f64], dates: &[f64], guess: f64) -> Result<f64, CalcError> {
    if flows.len() != dates.len() || flows.len() < 2 {
        return Err(CalcError::Num);
    }
    let has_pos = flows.iter().any(|&v| v > 0.0);
    let has_neg = flows.iter().any(|&v| v < 0.0);
    if !has_pos || !has_neg {
        return Err(CalcError::Num);
    }
    let d0 = dates[0].trunc();
    let eval_f = |r: f64| -> (f64, f64) {
        let base = 1.0 + r;
        let mut f = 0.0f64;
        let mut df = 0.0f64;
        for (&cf, &dt) in flows.iter().zip(dates.iter()) {
            let t = (dt.trunc() - d0) / 365.0;
            let p = base.powf(-t);
            f += cf * p;
            if t != 0.0 {
                df -= cf * t * p / base;
            }
        }
        (f, df)
    };

    if guess > -1.0 {
        let mut r = guess;
        for _ in 0..80 {
            let (f, df) = eval_f(r);
            if !f.is_finite() || !df.is_finite() {
                break;
            }
            if f.abs() <= 1e-14 {
                return Ok(normalize_excel_f64(r));
            }
            if df.abs() < 1e-18 {
                break;
            }
            let step = f / df;
            let mut rn = r - step;
            if rn <= -0.999999999 {
                rn = 0.5 * (r - 1.0);
            }
            if (rn - r).abs() <= 1e-14 * r.abs().max(1.0) {
                let (fn_val, _) = eval_f(rn);
                if fn_val.abs() <= 1e-9 {
                    return Ok(normalize_excel_f64(rn));
                }
                break;
            }
            r = rn;
        }
    }

    let grid = [
        -0.999999, -0.9999, -0.999, -0.995, -0.99, -0.95, -0.9, -0.75, -0.5, -0.25, -0.1, 0.0,
        0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 50.0, 200.0, 1000.0, 10000.0,
    ];
    let mut prev_r = grid[0];
    let mut prev_f = eval_f(prev_r).0;
    for &curr_r in grid.iter().skip(1) {
        let curr_f = eval_f(curr_r).0;
        if prev_f.is_finite() && curr_f.is_finite() && prev_f * curr_f <= 0.0 {
            let mut lo = prev_r;
            let mut hi = curr_r;
            let mut flo = prev_f;
            for _ in 0..120 {
                let mid = 0.5 * (lo + hi);
                let (fm, _) = eval_f(mid);
                if fm.abs() <= 1e-12 || (hi - lo).abs() <= 1e-14 * mid.abs().max(1.0) {
                    return Ok(normalize_excel_f64(mid));
                }
                if flo * fm <= 0.0 {
                    hi = mid;
                } else {
                    lo = mid;
                    flo = fm;
                }
            }
            return Ok(normalize_excel_f64(0.5 * (lo + hi)));
        }
        prev_r = curr_r;
        prev_f = curr_f;
    }
    Err(CalcError::Num)
}

pub fn fn_duration_mduration(
    sett: f64,
    mat: f64,
    coupon: f64,
    yld: f64,
    conv: BondConvention,
    modified: bool,
) -> Result<f64, CalcError> {
    let BondConvention {
        freq_raw,
        basis_raw,
        date_1904,
    } = conv;
    if !coupon.is_finite() || !yld.is_finite() || coupon < 0.0 || yld < 0.0 {
        return Err(CalcError::Num);
    }
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    let sett_dt = serial_to_date(sett.trunc() as i64, date_1904)?;
    let e = period_length(sch.pcd, sch.ncd, freq, basis, date_1904);
    let a = day_count_coup_bs(sch.pcd, sett_dt, basis, date_1904) as f64;
    let dsc = if basis == 0 || basis == 4 {
        e - a
    } else {
        day_count_signed(sett_dt, sch.ncd, basis, date_1904) as f64
    };
    if e <= 0.0 {
        return Err(CalcError::Num);
    }
    let tau = dsc / e;
    let f_f = freq as f64;
    let c = 100.0 * coupon / f_f;
    let y_per = yld / f_f;
    let mut weighted_pv = 0.0f64;
    let mut total_pv = 0.0f64;
    for k in 1..=sch.num {
        let t_periods = ((k - 1) as f64) + tau;
        let cf = if k == sch.num { c + 100.0 } else { c };
        let disc = (1.0 + y_per).powf(t_periods);
        let pv = cf / disc;
        weighted_pv += (t_periods / f_f) * pv;
        total_pv += pv;
    }
    if total_pv <= 0.0 || !total_pv.is_finite() {
        return Err(CalcError::Num);
    }
    let mac = weighted_pv / total_pv;
    let out = if modified { mac / (1.0 + y_per) } else { mac };
    Ok(normalize_excel_f64(out))
}

pub fn fn_amorlinc(params: FrenchAmorParams) -> Result<f64, CalcError> {
    let FrenchAmorParams {
        cost,
        purchased,
        first_period,
        salvage,
        period_raw,
        rate,
        basis_raw,
        date_1904,
    } = params;
    if cost <= 0.0
        || salvage < 0.0
        || salvage > cost
        || rate <= 0.0
        || period_raw < 0.0
        || purchased > first_period
    {
        return Err(CalcError::Num);
    }
    let basis = basis_raw.trunc() as i32;
    if !matches!(basis, 0 | 1 | 3 | 4) {
        return Err(CalcError::Num);
    }
    let period = period_raw.trunc() as i64;
    let max_depr = cost - salvage;
    if max_depr == 0.0 {
        return Ok(0.0);
    }
    let d1 = serial_to_date(purchased.trunc() as i64, date_1904)?;
    let d2 = serial_to_date(first_period.trunc() as i64, date_1904)?;
    let yf = match basis {
        0 => (days_30_360_us_signed(d1, d2, true) as f64) / 360.0,
        4 => (days_30_360_eu_signed(d1, d2) as f64) / 360.0,
        3 => (days_actual(d1, d2, date_1904) as f64) / 365.0,
        1 => {
            let denom = if is_leap(d1.y) { 366.0 } else { 365.0 };
            (days_actual(d1, d2, date_1904) as f64) / denom
        }
        _ => return Err(CalcError::Num),
    };
    let full = cost * rate;
    let first_depr = (cost * rate * yf).min(max_depr);
    if period == 0 {
        return Ok(normalize_excel_f64(if first_depr == 0.0 {
            full.min(max_depr)
        } else {
            first_depr
        }));
    }
    let mut rem = max_depr
        - if first_depr == 0.0 {
            full.min(max_depr)
        } else {
            first_depr
        };
    for _ in 1..period {
        if rem <= 0.0 {
            return Ok(0.0);
        }
        rem = (rem - full).max(0.0);
    }
    Ok(normalize_excel_f64(rem.min(full).max(0.0)))
}

pub(super) fn yearfrac_bond(
    d1: Ymd,
    d2: Ymd,
    basis: i32,
    date_1904: bool,
) -> Result<(f64, f64), CalcError> {
    if !(0..=4).contains(&basis) {
        return Err(CalcError::Num);
    }
    match basis {
        0 => Ok((days_30_360_us_signed(d1, d2, true) as f64, 360.0)),
        2 => Ok((days_actual(d1, d2, date_1904) as f64, 360.0)),
        3 => Ok((days_actual(d1, d2, date_1904) as f64, 365.0)),
        4 => Ok((days_30_360_eu_signed(d1, d2) as f64, 360.0)),
        1 => {
            let dsm = days_actual(d1, d2, date_1904) as f64;
            let same_or_within_year = (d2.y == d1.y)
                || (d2.y == d1.y + 1 && (d2.m < d1.m || (d2.m == d1.m && d2.d <= d1.d)));
            let b = if same_or_within_year {
                let feb29_in_span = (is_leap(d1.y)
                    && (d1.m < 2 || (d1.m == 2 && d1.d <= 29))
                    && (d2.y > d1.y || d2.m > 2 || (d2.m == 2 && d2.d == 29)))
                    || (is_leap(d2.y) && d2.y > d1.y && (d2.m > 2 || (d2.m == 2 && d2.d == 29)));
                if feb29_in_span || (d1.y == d2.y && is_leap(d1.y)) {
                    366.0
                } else {
                    365.0
                }
            } else {
                let mut sum_days = 0.0;
                for y in d1.y..=d2.y {
                    sum_days += if is_leap(y) { 366.0 } else { 365.0 };
                }
                sum_days / ((d2.y - d1.y + 1) as f64)
            };
            Ok((dsm, b))
        }
        _ => Err(CalcError::Num),
    }
}

pub fn fn_pricedisc(
    sett: f64,
    mat: f64,
    discount: f64,
    redemption: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    if discount <= 0.0 || redemption <= 0.0 || !basis_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let s_i = sett.trunc() as i64;
    let m_i = mat.trunc() as i64;
    if s_i >= m_i {
        return Err(CalcError::Num);
    }
    let d_s = serial_to_date(s_i, date_1904)?;
    let d_m = serial_to_date(m_i, date_1904)?;
    let (dsm, b) = yearfrac_bond(d_s, d_m, basis_raw.trunc() as i32, date_1904)?;
    Ok(normalize_excel_f64(
        redemption - discount * redemption * (dsm / b),
    ))
}

pub fn fn_yielddisc(
    sett: f64,
    mat: f64,
    pr: f64,
    redemption: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    if pr <= 0.0 || redemption <= 0.0 || !basis_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let s_i = sett.trunc() as i64;
    let m_i = mat.trunc() as i64;
    if s_i >= m_i {
        return Err(CalcError::Num);
    }
    let d_s = serial_to_date(s_i, date_1904)?;
    let d_m = serial_to_date(m_i, date_1904)?;
    let (dsm, b) = yearfrac_bond(d_s, d_m, basis_raw.trunc() as i32, date_1904)?;
    if dsm <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(((redemption - pr) / pr) * (b / dsm)))
}

pub fn fn_received(
    sett: f64,
    mat: f64,
    investment: f64,
    discount: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    if investment <= 0.0 || discount <= 0.0 || !basis_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let s_i = sett.trunc() as i64;
    let m_i = mat.trunc() as i64;
    if s_i >= m_i {
        return Err(CalcError::Num);
    }
    let d_s = serial_to_date(s_i, date_1904)?;
    let d_m = serial_to_date(m_i, date_1904)?;
    let (dim, b) = yearfrac_bond(d_s, d_m, basis_raw.trunc() as i32, date_1904)?;
    let denom = 1.0 - discount * (dim / b);
    if denom <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(investment / denom))
}

pub fn fn_pricemat(
    sett: f64,
    mat: f64,
    issue: f64,
    rate: f64,
    yld: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    if rate < 0.0 || yld < 0.0 || !basis_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let s_i = sett.trunc() as i64;
    let m_i = mat.trunc() as i64;
    let i_i = issue.trunc() as i64;
    if s_i >= m_i || i_i > s_i {
        return Err(CalcError::Num);
    }
    let basis = basis_raw.trunc() as i32;
    let d_s = serial_to_date(s_i, date_1904)?;
    let d_m = serial_to_date(m_i, date_1904)?;
    let d_i = serial_to_date(i_i, date_1904)?;
    let (dim, b) = yearfrac_bond(d_i, d_m, basis, date_1904)?;
    let (a, _) = yearfrac_bond(d_i, d_s, basis, date_1904)?;
    let (dsm, _) = yearfrac_bond(d_s, d_m, basis, date_1904)?;
    let denom = 1.0 + (dsm / b) * yld;
    if denom <= 0.0 {
        return Err(CalcError::Num);
    }
    let res = (100.0 + (dim / b) * rate * 100.0) / denom - (a / b) * rate * 100.0;
    Ok(normalize_excel_f64(res))
}

pub fn fn_yieldmat(
    sett: f64,
    mat: f64,
    issue: f64,
    rate: f64,
    pr: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    if rate < 0.0 || pr <= 0.0 || !basis_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let s_i = sett.trunc() as i64;
    let m_i = mat.trunc() as i64;
    let i_i = issue.trunc() as i64;
    if s_i >= m_i || i_i > s_i {
        return Err(CalcError::Num);
    }
    let basis = basis_raw.trunc() as i32;
    let d_s = serial_to_date(s_i, date_1904)?;
    let d_m = serial_to_date(m_i, date_1904)?;
    let d_i = serial_to_date(i_i, date_1904)?;
    let (dim, b) = yearfrac_bond(d_i, d_m, basis, date_1904)?;
    let (a, _) = yearfrac_bond(d_i, d_s, basis, date_1904)?;
    let (dsm, _) = yearfrac_bond(d_s, d_m, basis, date_1904)?;
    if dsm <= 0.0 {
        return Err(CalcError::Num);
    }
    let num = (1.0 + (dim / b) * rate) - ((pr / 100.0) + (a / b) * rate);
    let den = (pr / 100.0) + (a / b) * rate;
    if den <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64((num / den) * (b / dsm)))
}

pub fn fn_amordegrc(params: FrenchAmorParams) -> Result<f64, CalcError> {
    let FrenchAmorParams {
        cost,
        purchased,
        first_period,
        salvage,
        period_raw,
        rate,
        basis_raw,
        date_1904,
    } = params;
    if cost <= 0.0
        || salvage < 0.0
        || salvage > cost
        || rate <= 0.0
        || period_raw < 0.0
        || purchased > first_period
    {
        return Err(CalcError::Num);
    }
    let basis = basis_raw.trunc() as i32;
    if !matches!(basis, 0 | 1 | 3 | 4) {
        return Err(CalcError::Num);
    }
    let life = 1.0 / rate;
    if (0.0..3.0).contains(&life) {
        return Err(CalcError::Num);
    }
    let coeff = if life < 5.0 {
        1.5
    } else if life <= 6.0 {
        2.0
    } else {
        2.5
    };
    let eff_rate = rate * coeff;
    let period = period_raw.trunc() as i64;
    let d1 = serial_to_date(purchased.trunc() as i64, date_1904)?;
    let d2 = serial_to_date(first_period.trunc() as i64, date_1904)?;
    let yf = match basis {
        0 => (days_30_360_us_signed(d1, d2, true) as f64) / 360.0,
        4 => (days_30_360_eu_signed(d1, d2) as f64) / 360.0,
        3 => (days_actual(d1, d2, date_1904) as f64) / 365.0,
        1 => {
            let denom = if is_leap(d1.y) { 366.0 } else { 365.0 };
            (days_actual(d1, d2, date_1904) as f64) / denom
        }
        _ => return Err(CalcError::Num),
    };
    let max_depr = cost - salvage;
    if max_depr <= 0.0 {
        return Ok(0.0);
    }
    let mut depr = (cost * eff_rate * yf).round().min(max_depr);
    let mut book = cost - depr;
    if period == 0 {
        return Ok(normalize_excel_f64(depr));
    }
    let n_life = life.ceil() as i64;
    for p in 1..=period {
        if book <= salvage {
            return Ok(0.0);
        }
        let next_d = if p == n_life - 1 {
            (book * 0.5).round()
        } else if p >= n_life {
            book.round()
        } else {
            (book * eff_rate).round()
        };
        depr = next_d.min(book).max(0.0);
        book = (book - depr).max(0.0);
    }
    Ok(normalize_excel_f64(depr))
}
