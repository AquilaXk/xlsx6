use crate::array_val::ArrayGrid;
use crate::fn_datetime::{excel_date_to_serial, excel_serial_to_ymd};
use crate::normalize_excel_f64;
use xlsx6_grid::{CalcError, CellValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Ymd {
    y: i32,
    m: u32,
    d: u32,
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn serial_to_date(serial: i64, date_1904: bool) -> Result<Ymd, CalcError> {
    if serial < 1 {
        return Err(CalcError::Num);
    }
    let (y, m, d) = excel_serial_to_ymd(serial as f64, date_1904)?;
    Ok(Ymd { y, m, d })
}

fn date_to_serial(dt: Ymd, date_1904: bool) -> i64 {
    excel_date_to_serial(dt.y, dt.m as i32, dt.d as i32, date_1904).unwrap_or(0.0) as i64
}

fn is_eom(dt: Ymd) -> bool {
    dt.d == days_in_month(dt.y, dt.m)
}

fn step_months(anchor: Ymd, delta_months: i32, preserve_eom: bool) -> Ymd {
    let total = anchor.y * 12 + (anchor.m as i32 - 1) + delta_months;
    let y = total.div_euclid(12);
    let m = (total.rem_euclid(12) + 1) as u32;
    let last = days_in_month(y, m);
    let d = if preserve_eom {
        last
    } else {
        anchor.d.min(last)
    };
    Ymd { y, m, d }
}

fn days_actual(d1: Ymd, d2: Ymd, date_1904: bool) -> i64 {
    date_to_serial(d2, date_1904) - date_to_serial(d1, date_1904)
}

fn days_30_360_us_signed(d1: Ymd, d2: Ymd, method_psa: bool) -> i64 {
    let (y1, m1, mut day1) = (d1.y as i64, d1.m as i64, d1.d as i64);
    let (y2, m2, mut day2) = (d2.y as i64, d2.m as i64, d2.d as i64);
    let eom1 = d1.m == 2 && d1.d == days_in_month(d1.y, 2);
    let eom2 = d2.m == 2 && d2.d == days_in_month(d2.y, 2);
    if method_psa && eom1 && eom2 {
        day2 = 30;
    }
    if method_psa && eom1 {
        day1 = 30;
    }
    if day2 == 31 && (day1 == 30 || day1 == 31) {
        day2 = 30;
    }
    if day1 == 31 {
        day1 = 30;
    }
    (y2 - y1) * 360 + (m2 - m1) * 30 + (day2 - day1)
}

fn days_30_360_eu_signed(d1: Ymd, d2: Ymd) -> i64 {
    let (y1, m1, day1) = (d1.y as i64, d1.m as i64, d1.d.min(30) as i64);
    let (y2, m2, day2) = (d2.y as i64, d2.m as i64, d2.d.min(30) as i64);
    (y2 - y1) * 360 + (m2 - m1) * 30 + (day2 - day1)
}

fn day_count_signed(d1: Ymd, d2: Ymd, basis: i32, date_1904: bool) -> i64 {
    match basis {
        0 => days_30_360_us_signed(d1, d2, true),
        1..=3 => days_actual(d1, d2, date_1904),
        4 => days_30_360_eu_signed(d1, d2),
        _ => 0,
    }
}

fn day_count_coup_bs(pcd: Ymd, sett: Ymd, basis: i32, date_1904: bool) -> i64 {
    match basis {
        0 => days_30_360_us_signed(pcd, sett, true),
        1..=3 => days_actual(pcd, sett, date_1904),
        4 => days_30_360_eu_signed(pcd, sett),
        _ => 0,
    }
}

fn period_length(p_start: Ymd, p_end: Ymd, freq: i32, basis: i32, date_1904: bool) -> f64 {
    match basis {
        0 | 2 | 4 => 360.0 / (freq as f64),
        3 => 365.0 / (freq as f64),
        1 => days_actual(p_start, p_end, date_1904) as f64,
        _ => 0.0,
    }
}

fn validate_freq_basis(freq_raw: f64, basis_raw: f64) -> Result<(i32, i32), CalcError> {
    if !freq_raw.is_finite() || !basis_raw.is_finite() {
        return Err(CalcError::Num);
    }
    let freq = freq_raw.trunc() as i32;
    let basis = basis_raw.trunc() as i32;
    if !matches!(freq, 1 | 2 | 4) || !(0..=4).contains(&basis) {
        return Err(CalcError::Num);
    }
    Ok((freq, basis))
}

struct CoupSchedule {
    pcd: Ymd,
    ncd: Ymd,
    num: i32,
}

fn find_coupon_schedule(
    sett_raw: f64,
    mat_raw: f64,
    freq: i32,
    date_1904: bool,
) -> Result<CoupSchedule, CalcError> {
    let sett_i = sett_raw.trunc() as i64;
    let mat_i = mat_raw.trunc() as i64;
    if sett_i >= mat_i {
        return Err(CalcError::Num);
    }
    let sett = serial_to_date(sett_i, date_1904)?;
    let mat = serial_to_date(mat_i, date_1904)?;
    let eom = is_eom(mat);
    let mstep = 12 / freq;

    let mut num = 1i32;
    loop {
        let cand_pcd = step_months(mat, -num * mstep, eom);
        if cand_pcd <= sett {
            let ncd = step_months(mat, -(num - 1) * mstep, eom);
            return Ok(CoupSchedule {
                pcd: cand_pcd,
                ncd,
                num,
            });
        }
        num += 1;
        if num > 2400 {
            return Err(CalcError::Num);
        }
    }
}

pub fn fn_couppcd(
    sett: f64,
    mat: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, _) = validate_freq_basis(freq_raw, basis_raw)?;
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    Ok(date_to_serial(sch.pcd, date_1904) as f64)
}

pub fn fn_coupncd(
    sett: f64,
    mat: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, _) = validate_freq_basis(freq_raw, basis_raw)?;
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    Ok(date_to_serial(sch.ncd, date_1904) as f64)
}

pub fn fn_coupnum(
    sett: f64,
    mat: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, _) = validate_freq_basis(freq_raw, basis_raw)?;
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    Ok(sch.num as f64)
}

pub fn fn_coupdays(
    sett: f64,
    mat: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if basis == 1 {
        let si = sett.trunc() as i64;
        let mi = mat.trunc() as i64;
        if si >= mi {
            return Err(CalcError::Num);
        }
        let s_dt = serial_to_date(si, date_1904)?;
        let mut cur = serial_to_date(mi, date_1904)?;
        let mstep = 12 / freq;
        let mut next_dt = cur;
        while cur > s_dt {
            next_dt = cur;
            cur = step_months(cur, -mstep, false);
        }
        return Ok(days_actual(cur, next_dt, date_1904) as f64);
    }
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    Ok(period_length(sch.pcd, sch.ncd, freq, basis, date_1904))
}

pub fn fn_coupdaybs(
    sett: f64,
    mat: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    let sett_dt = serial_to_date(sett.trunc() as i64, date_1904)?;
    Ok(day_count_coup_bs(sch.pcd, sett_dt, basis, date_1904) as f64)
}

pub fn fn_coupdaysnc(
    sett: f64,
    mat: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    let sett_dt = serial_to_date(sett.trunc() as i64, date_1904)?;
    match basis {
        0 => {
            let e = 360 / freq;
            let bs = days_30_360_us_signed(sch.pcd, sett_dt, true) as i32;
            Ok((e - bs) as f64)
        }
        4 => {
            let e = 360 / freq;
            let bs = days_30_360_eu_signed(sch.pcd, sett_dt) as i32;
            Ok((e - bs) as f64)
        }
        1..=3 => Ok(days_actual(sett_dt, sch.ncd, date_1904) as f64),
        _ => Err(CalcError::Num),
    }
}

/// Day-count and coupon frequency convention shared across bond/security pricing functions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BondConvention {
    pub freq_raw: f64,
    pub basis_raw: f64,
    pub date_1904: bool,
}

/// Core date schedule for odd-first-period bonds (`ODDFPRICE`/`ODDFYIELD`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OddFirstSchedule {
    pub sett: f64,
    pub mat: f64,
    pub iss: f64,
    pub fc: f64,
}

/// Parameters for French accounting depreciation (`AMORLINC` / `AMORDEGRC`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrenchAmorParams {
    pub cost: f64,
    pub purchased: f64,
    pub first_period: f64,
    pub salvage: f64,
    pub period_raw: f64,
    pub rate: f64,
    pub basis_raw: f64,
    pub date_1904: bool,
}

pub fn fn_accrint(
    iss_raw: f64,
    fi_raw: f64,
    sett_raw: f64,
    rate: f64,
    par: f64,
    conv: BondConvention,
    calc_method: bool,
) -> Result<f64, CalcError> {
    let BondConvention {
        freq_raw,
        basis_raw,
        date_1904,
    } = conv;
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if !rate.is_finite() || !par.is_finite() || rate <= 0.0 || par <= 0.0 {
        return Err(CalcError::Num);
    }
    let iss_i = iss_raw.trunc() as i64;
    let fi_i = fi_raw.trunc() as i64;
    let sett_i = sett_raw.trunc() as i64;
    if iss_i >= sett_i || fi_i <= iss_i {
        return Err(CalcError::Num);
    }
    let iss = serial_to_date(iss_i, date_1904)?;
    let fi = serial_to_date(fi_i, date_1904)?;
    let sett = serial_to_date(sett_i, date_1904)?;
    let eom = is_eom(fi);
    let mstep = 12 / freq;
    let pcd_fi = step_months(fi, -mstep, eom);
    if !date_1904 && pcd_fi.y < 1900 {
        return Err(CalcError::Num);
    }
    let e_fi = period_length(pcd_fi, fi, freq, basis, date_1904);
    let cpn = par * (rate / (freq as f64));

    if iss > pcd_fi {
        if sett <= fi || !calc_method {
            let d = day_count_signed(iss, sett, basis, date_1904) as f64;
            return Ok(normalize_excel_f64(cpn * (d / e_fi)));
        }
        let d_pre = day_count_signed(iss, fi, basis, date_1904) as f64 / e_fi;
        let mut k_post = 0i32;
        while step_months(fi, (k_post + 1) * mstep, eom) < sett {
            k_post += 1;
        }
        let post_anchor = step_months(fi, k_post * mstep, eom);
        let d_post = day_count_signed(post_anchor, sett, basis, date_1904) as f64 / e_fi;
        return Ok(normalize_excel_f64(
            cpn * (d_pre + (k_post as f64) + d_post),
        ));
    }

    let mut k_iss = -1i32;
    while step_months(fi, k_iss * mstep, eom) > iss {
        k_iss -= 1;
        if k_iss < -2400 {
            return Err(CalcError::Num);
        }
    }
    let p_iss_start = step_months(fi, k_iss * mstep, eom);
    let p_iss_end = step_months(fi, (k_iss + 1) * mstep, eom);

    if sett > fi && calc_method {
        let (frac_first, pre_full) = if iss == p_iss_start {
            (0.0, (-k_iss) as f64)
        } else {
            let df = day_count_signed(iss, p_iss_end, basis, date_1904) as f64;
            let ef = period_length(p_iss_start, p_iss_end, freq, basis, date_1904);
            (df / ef, (-(k_iss + 1)) as f64)
        };
        let mut k_post = 0i32;
        while step_months(fi, (k_post + 1) * mstep, eom) < sett {
            k_post += 1;
        }
        let post_anchor = step_months(fi, k_post * mstep, eom);
        let frac_last = day_count_signed(post_anchor, sett, basis, date_1904) as f64 / e_fi;
        return Ok(normalize_excel_f64(
            cpn * (frac_first + pre_full + (k_post as f64) + frac_last),
        ));
    }

    if iss == pcd_fi {
        let d = day_count_signed(pcd_fi, sett, basis, date_1904) as f64;
        return Ok(normalize_excel_f64(cpn * (d / e_fi)));
    }

    let (frac_first, mut full_cnt) = if iss == p_iss_start {
        (0.0, ((-1) - k_iss) as f64)
    } else {
        let df = day_count_signed(iss, p_iss_end, basis, date_1904) as f64;
        let ef = period_length(p_iss_start, p_iss_end, freq, basis, date_1904);
        (df / ef, ((-1) - (k_iss + 1)) as f64)
    };
    if !calc_method {
        full_cnt = 0.0;
    }
    let frac_last = day_count_signed(pcd_fi, sett, basis, date_1904) as f64 / e_fi;
    Ok(normalize_excel_f64(
        cpn * (frac_first + full_cnt + frac_last),
    ))
}

fn year_fraction_accrintm(d1: Ymd, d2: Ymd, basis: i32, date_1904: bool) -> f64 {
    match basis {
        0 => days_30_360_us_signed(d1, d2, true) as f64 / 360.0,
        1 => {
            let days = days_actual(d1, d2, date_1904) as f64;
            let crosses_leap = if d1.y == d2.y {
                is_leap(d1.y)
            } else if d2.y == d1.y + 1 && (d2.m < d1.m || (d2.m == d1.m && d2.d <= d1.d)) {
                (is_leap(d1.y) && d1.m <= 2)
                    || (is_leap(d2.y) && (d2.m > 2 || (d2.m == 2 && d2.d == 29)))
            } else {
                let mut leap_yrs = 0;
                for y in d1.y..=d2.y {
                    if is_leap(y) {
                        leap_yrs += 1;
                    }
                }
                return days / (365.0 + (leap_yrs as f64) / ((d2.y - d1.y + 1) as f64));
            };
            days / if crosses_leap { 366.0 } else { 365.0 }
        }
        2 => days_actual(d1, d2, date_1904) as f64 / 360.0,
        3 => days_actual(d1, d2, date_1904) as f64 / 365.0,
        4 => days_30_360_eu_signed(d1, d2) as f64 / 360.0,
        _ => 0.0,
    }
}

pub fn fn_accrintm(
    iss_raw: f64,
    mat_raw: f64,
    rate: f64,
    par: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let basis = basis_raw.trunc() as i32;
    if !(0..=4).contains(&basis) || rate <= 0.0 || par <= 0.0 {
        return Err(CalcError::Num);
    }
    let iss_i = iss_raw.trunc() as i64;
    let mat_i = mat_raw.trunc() as i64;
    if iss_i >= mat_i {
        return Err(CalcError::Num);
    }
    let iss = serial_to_date(iss_i, date_1904)?;
    let mat = serial_to_date(mat_i, date_1904)?;
    let yf = year_fraction_accrintm(iss, mat, basis, date_1904);
    Ok(normalize_excel_f64(par * rate * yf))
}

pub fn fn_price(
    sett: f64,
    mat: f64,
    rate: f64,
    yld: f64,
    redemption: f64,
    conv: BondConvention,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(conv.freq_raw, conv.basis_raw)?;
    if rate < 0.0 || yld < 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(price_raw(
        (sett, mat),
        rate,
        yld,
        redemption,
        (freq, basis, conv.date_1904),
    )?))
}

fn price_raw(
    dates: (f64, f64),
    rate: f64,
    yld: f64,
    redemption: f64,
    conv: (i32, i32, bool),
) -> Result<f64, CalcError> {
    let (sett, mat) = dates;
    let (freq, basis, date_1904) = conv;
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    let n = sch.num;
    let e = period_length(sch.pcd, sch.ncd, freq, basis, date_1904);
    let a = fn_coupdaybs(sett, mat, freq as f64, basis as f64, date_1904)?;
    let dsc = if basis == 1 {
        fn_coupdaysnc(sett, mat, freq as f64, basis as f64, date_1904)?
    } else {
        e - a
    };
    let f = freq as f64;
    let cpn = 100.0 * rate / f;
    if n == 1 {
        let t1 = redemption + cpn;
        let t2 = 1.0 + (dsc / e) * (yld / f);
        let t3 = cpn * (a / e);
        return Ok(t1 / t2 - t3);
    }
    let w = dsc / e;
    let disc_base = 1.0 + yld / f;
    let mut pv = redemption / disc_base.powf((n - 1) as f64 + w);
    for k in 1..=n {
        pv += cpn / disc_base.powf((k - 1) as f64 + w);
    }
    pv -= cpn * (a / e);
    Ok(pv)
}

pub fn fn_yield(
    sett: f64,
    mat: f64,
    rate: f64,
    pr: f64,
    redemption: f64,
    conv: BondConvention,
) -> Result<f64, CalcError> {
    let BondConvention {
        freq_raw,
        basis_raw,
        date_1904,
    } = conv;
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if rate < 0.0 || pr <= 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    let sch = find_coupon_schedule(sett, mat, freq, date_1904)?;
    let n = sch.num;
    let e = period_length(sch.pcd, sch.ncd, freq, basis, date_1904);
    let a = fn_coupdaybs(sett, mat, freq as f64, basis as f64, date_1904)?;
    let dsc = if basis == 1 {
        fn_coupdaysnc(sett, mat, freq as f64, basis as f64, date_1904)?
    } else {
        e - a
    };
    let f = freq as f64;
    if n == 1 {
        let cpn = rate / f;
        let num = ((redemption / 100.0 + cpn) - (pr / 100.0 + (a / e) * cpn)) * f * (e / dsc);
        let den = pr / 100.0 + (a / e) * cpn;
        return Ok(normalize_excel_f64(num / den));
    }
    solve_yield_secant_newton(rate.max(0.05), pr, |y| {
        price_raw((sett, mat), rate, y, redemption, (freq, basis, date_1904))
    })
}

fn solve_yield_secant_newton<F>(
    guess: f64,
    target_price: f64,
    eval_price: F,
) -> Result<f64, CalcError>
where
    F: Fn(f64) -> Result<f64, CalcError>,
{
    let mut y = guess.max(1e-4);
    for _ in 0..100 {
        let p = eval_price(y)?;
        let err = p - target_price;
        if err.abs() <= 1e-12 {
            return Ok(normalize_excel_f64(y));
        }
        let h = 1e-7 * y.abs().max(1.0);
        let p_hi = eval_price(y + h)?;
        let dp = (p_hi - p) / h;
        if dp.abs() < 1e-15 {
            break;
        }
        let mut yn = y - err / dp;
        if yn <= -0.99 {
            yn = 0.5 * (y - 0.99);
        }
        if (yn - y).abs() <= 1e-14 * y.abs().max(1.0) {
            return Ok(normalize_excel_f64(yn));
        }
        y = yn;
    }
    Err(CalcError::Num)
}

fn oddf_price_raw(
    dates: (i64, i64, i64, i64),
    rate: f64,
    yld: f64,
    redemption: f64,
    conv: (i32, i32, bool),
) -> Result<f64, CalcError> {
    let (sett_i, mat_i, iss_i, fc_i) = dates;
    let (freq, basis, date_1904) = conv;
    let sett = serial_to_date(sett_i, date_1904)?;
    let mat = serial_to_date(mat_i, date_1904)?;
    let iss = serial_to_date(iss_i, date_1904)?;
    let fc = serial_to_date(fc_i, date_1904)?;
    let eom = is_eom(mat);
    let mstep = 12 / freq;

    let mut n_post = 0i32;
    loop {
        let dt = step_months(mat, -n_post * mstep, eom);
        if dt == fc {
            break;
        }
        if dt < fc || n_post > 2400 {
            return Err(CalcError::Num);
        }
        n_post += 1;
    }
    let n = n_post + 1;
    let f = freq as f64;
    let cpn = 100.0 * rate / f;
    let disc = 1.0 + yld / f;

    let pcd_fc = step_months(fc, -mstep, eom);
    let e_fc = period_length(pcd_fc, fc, freq, basis, date_1904);

    if iss >= pcd_fc {
        let dfc = day_count_signed(iss, fc, basis, date_1904) as f64;
        let a = day_count_signed(iss, sett, basis, date_1904) as f64;
        let dsc = if matches!(basis, 0 | 4) {
            dfc - a
        } else {
            days_actual(sett, fc, date_1904) as f64
        };
        let w = dsc / e_fc;
        let mut pv = redemption / disc.powf((n - 1) as f64 + w);
        pv += (cpn * dfc / e_fc) / disc.powf(w);
        for k in 2..=n {
            pv += cpn / disc.powf((k - 1) as f64 + w);
        }
        pv -= cpn * (a / e_fc);
        Ok(pv)
    } else {
        let mut k_iss = -1i32;
        while step_months(fc, k_iss * mstep, eom) > iss {
            k_iss -= 1;
        }
        let mut nc_i_sum = 0.0f64;
        for j in k_iss..0 {
            let qs = step_months(fc, j * mstep, eom);
            let qe = step_months(fc, (j + 1) * mstep, eom);
            let ej = if matches!(basis, 0 | 4) {
                360.0 / f
            } else if basis == 3 {
                365.0 / f
            } else if basis == 2 {
                360.0 / f
            } else {
                days_actual(qs, qe, date_1904) as f64
            };
            let dcj = if iss > qs {
                if matches!(basis, 0 | 4) {
                    day_count_signed(iss, qe, basis, date_1904) as f64
                } else {
                    days_actual(iss, qe, date_1904) as f64
                }
            } else {
                ej
            };
            nc_i_sum += dcj / ej;
        }

        let mut k_sett = -1i32;
        while step_months(fc, k_sett * mstep, eom) > sett {
            k_sett -= 1;
        }
        let mut a_sum = 0.0f64;
        for j in k_iss..=k_sett {
            let qs = step_months(fc, j * mstep, eom);
            let qe = step_months(fc, (j + 1) * mstep, eom);
            let start_d = if iss > qs { iss } else { qs };
            let end_d = if sett < qe { sett } else { qe };
            if end_d > start_d {
                let ej = if matches!(basis, 0 | 4 | 2) {
                    360.0 / f
                } else if basis == 3 {
                    365.0 / f
                } else {
                    days_actual(qs, qe, date_1904) as f64
                };
                let aj = if matches!(basis, 0 | 4) {
                    day_count_signed(start_d, end_d, basis, date_1904) as f64
                } else {
                    days_actual(start_d, end_d, date_1904) as f64
                };
                a_sum += aj / ej;
            }
        }

        let mut dsc_q_sum = 0.0f64;
        for j in k_sett..0 {
            let qs = step_months(fc, j * mstep, eom);
            let qe = step_months(fc, (j + 1) * mstep, eom);
            let start_d = if sett > qs { sett } else { qs };
            let ej = if matches!(basis, 0 | 2 | 4) {
                360.0 / f
            } else if basis == 3 {
                365.0 / f
            } else {
                days_actual(qs, qe, date_1904) as f64
            };
            let dj = if sett >= qs {
                if matches!(basis, 0 | 4) {
                    day_count_signed(start_d, qe, basis, date_1904) as f64
                } else {
                    days_actual(start_d, qe, date_1904) as f64
                }
            } else {
                ej
            };
            dsc_q_sum += dj / ej;
        }

        let mut pv = redemption / disc.powf((n - 1) as f64 + dsc_q_sum);
        pv += (cpn * nc_i_sum) / disc.powf(dsc_q_sum);
        for k in 2..=n {
            pv += cpn / disc.powf((k - 1) as f64 + dsc_q_sum);
        }
        pv -= cpn * a_sum;
        Ok(pv)
    }
}

pub fn fn_oddfprice(
    sched: OddFirstSchedule,
    rate: f64,
    yld: f64,
    redemption: f64,
    conv: BondConvention,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(conv.freq_raw, conv.basis_raw)?;
    if rate < 0.0 || yld < 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    let (si, mi, ii, fi) = (
        sched.sett.trunc() as i64,
        sched.mat.trunc() as i64,
        sched.iss.trunc() as i64,
        sched.fc.trunc() as i64,
    );
    if !(ii <= si && si < fi && fi < mi) {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(oddf_price_raw(
        (si, mi, ii, fi),
        rate,
        yld,
        redemption,
        (freq, basis, conv.date_1904),
    )?))
}

pub fn fn_oddfyield(
    sched: OddFirstSchedule,
    rate: f64,
    pr: f64,
    redemption: f64,
    conv: BondConvention,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(conv.freq_raw, conv.basis_raw)?;
    if rate < 0.0 || pr <= 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    let (si, mi, ii, fi) = (
        sched.sett.trunc() as i64,
        sched.mat.trunc() as i64,
        sched.iss.trunc() as i64,
        sched.fc.trunc() as i64,
    );
    if !(ii <= si && si < fi && fi < mi) {
        return Err(CalcError::Num);
    }
    solve_yield_secant_newton(rate.max(0.05), pr, |y| {
        oddf_price_raw(
            (si, mi, ii, fi),
            rate,
            y,
            redemption,
            (freq, basis, conv.date_1904),
        )
    })
}

fn oddl_components(
    sett_i: i64,
    mat_i: i64,
    li_i: i64,
    freq: i32,
    basis: i32,
    date_1904: bool,
) -> Result<(f64, f64, f64), CalcError> {
    let sett = serial_to_date(sett_i, date_1904)?;
    let mat = serial_to_date(mat_i, date_1904)?;
    let li = serial_to_date(li_i, date_1904)?;
    let eom = is_eom(li) && is_eom(mat);
    let mstep = 12 / freq;
    let f = freq as f64;

    let mut dci_sum = 0.0f64;
    let mut a_sum = 0.0f64;
    let mut dsc_sum = 0.0f64;

    let mut j = 0i32;
    loop {
        let qs = step_months(li, j * mstep, eom);
        if qs >= mat {
            break;
        }
        let qe = step_months(li, (j + 1) * mstep, eom);
        let ej = if basis == 0 {
            days_30_360_us_signed(qs, qe, true) as f64
        } else if basis == 4 {
            360.0 / f
        } else {
            days_actual(qs, qe, date_1904) as f64
        };

        let end_mat = if mat < qe { mat } else { qe };
        let d_mat = if end_mat == qe {
            ej
        } else if matches!(basis, 0 | 4) {
            day_count_signed(qs, end_mat, basis, date_1904) as f64
        } else {
            days_actual(qs, end_mat, date_1904) as f64
        };
        dci_sum += d_mat / ej;

        if sett > qs {
            let end_a = if sett < qe { sett } else { qe };
            let d_a = if end_a == qe {
                ej
            } else if matches!(basis, 0 | 4) {
                day_count_signed(qs, end_a, basis, date_1904) as f64
            } else {
                days_actual(qs, end_a, date_1904) as f64
            };
            a_sum += d_a / ej;
        }

        if end_mat > sett {
            let start_s = if sett > qs { sett } else { qs };
            let d_s = if start_s == qs && end_mat == qe {
                ej
            } else if basis == 0 && sett > qs && end_mat == qe {
                ej - (days_30_360_us_signed(qs, sett, false) as f64)
            } else if matches!(basis, 0 | 4) {
                day_count_signed(start_s, end_mat, basis, date_1904) as f64
            } else {
                days_actual(start_s, end_mat, date_1904) as f64
            };
            dsc_sum += d_s / ej;
        }

        j += 1;
        if j > 2400 {
            return Err(CalcError::Num);
        }
    }
    Ok((dci_sum, a_sum, dsc_sum))
}

pub fn fn_oddlprice(
    sett: f64,
    mat: f64,
    li: f64,
    rate: f64,
    yld: f64,
    redemption: f64,
    conv: BondConvention,
) -> Result<f64, CalcError> {
    let BondConvention {
        freq_raw,
        basis_raw,
        date_1904,
    } = conv;
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if rate < 0.0 || yld < 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    let (si, mi, lii) = (sett.trunc() as i64, mat.trunc() as i64, li.trunc() as i64);
    if !(lii <= si && si < mi) {
        return Err(CalcError::Num);
    }
    let (dci, a, dsc) = oddl_components(si, mi, lii, freq, basis, date_1904)?;
    let f = freq as f64;
    let cpn = 100.0 * rate / f;
    let num = redemption + dci * cpn;
    let den = 1.0 + dsc * (yld / f);
    Ok(normalize_excel_f64(num / den - a * cpn))
}

pub fn fn_oddlyield(
    sett: f64,
    mat: f64,
    li: f64,
    rate: f64,
    pr: f64,
    redemption: f64,
    conv: BondConvention,
) -> Result<f64, CalcError> {
    let BondConvention {
        freq_raw,
        basis_raw,
        date_1904,
    } = conv;
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if rate < 0.0 || pr <= 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    let (si, mi, lii) = (sett.trunc() as i64, mat.trunc() as i64, li.trunc() as i64);
    if !(lii <= si && si < mi) {
        return Err(CalcError::Num);
    }
    let (dci, a, dsc) = oddl_components(si, mi, lii, freq, basis, date_1904)?;
    let f = freq as f64;
    let cpn = 100.0 * rate / f;
    let clean_plus_acc = pr + a * cpn;
    let y = ((redemption + dci * cpn - clean_plus_acc) / clean_plus_acc) * (f / dsc);
    Ok(normalize_excel_f64(y))
}

mod deprec_tbill;
mod regex_engine;

pub use deprec_tbill::{
    fn_amordegrc, fn_amorlinc, fn_cumipmt_cumprinc, fn_db, fn_ddb, fn_duration_mduration,
    fn_pricedisc, fn_pricemat, fn_received, fn_tbilleq, fn_tbillprice, fn_tbillyield, fn_xirr,
    fn_yielddisc, fn_yieldmat,
};
pub use regex_engine::{fn_regexextract, fn_regexreplace, fn_regextest};
