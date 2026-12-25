#![allow(clippy::too_many_arguments, clippy::type_complexity)]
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

pub fn fn_accrint(
    iss_raw: f64,
    fi_raw: f64,
    sett_raw: f64,
    rate: f64,
    par: f64,
    freq_raw: f64,
    basis_raw: f64,
    calc_method: bool,
    date_1904: bool,
) -> Result<f64, CalcError> {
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
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if rate < 0.0 || yld < 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(price_raw(
        sett, mat, rate, yld, redemption, freq, basis, date_1904,
    )?))
}

fn price_raw(
    sett: f64,
    mat: f64,
    rate: f64,
    yld: f64,
    redemption: f64,
    freq: i32,
    basis: i32,
    date_1904: bool,
) -> Result<f64, CalcError> {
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
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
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
        price_raw(sett, mat, rate, y, redemption, freq, basis, date_1904)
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
    sett_i: i64,
    mat_i: i64,
    iss_i: i64,
    fc_i: i64,
    rate: f64,
    yld: f64,
    redemption: f64,
    freq: i32,
    basis: i32,
    date_1904: bool,
) -> Result<f64, CalcError> {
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
    sett: f64,
    mat: f64,
    iss: f64,
    fc: f64,
    rate: f64,
    yld: f64,
    redemption: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if rate < 0.0 || yld < 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    let (si, mi, ii, fi) = (
        sett.trunc() as i64,
        mat.trunc() as i64,
        iss.trunc() as i64,
        fc.trunc() as i64,
    );
    if !(ii <= si && si < fi && fi < mi) {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(oddf_price_raw(
        si, mi, ii, fi, rate, yld, redemption, freq, basis, date_1904,
    )?))
}

pub fn fn_oddfyield(
    sett: f64,
    mat: f64,
    iss: f64,
    fc: f64,
    rate: f64,
    pr: f64,
    redemption: f64,
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
    let (freq, basis) = validate_freq_basis(freq_raw, basis_raw)?;
    if rate < 0.0 || pr <= 0.0 || redemption <= 0.0 {
        return Err(CalcError::Num);
    }
    let (si, mi, ii, fi) = (
        sett.trunc() as i64,
        mat.trunc() as i64,
        iss.trunc() as i64,
        fc.trunc() as i64,
    );
    if !(ii <= si && si < fi && fi < mi) {
        return Err(CalcError::Num);
    }
    solve_yield_secant_newton(rate.max(0.05), pr, |y| {
        oddf_price_raw(si, mi, ii, fi, rate, y, redemption, freq, basis, date_1904)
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
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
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
    freq_raw: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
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

fn tbill_dsm_valid(sett: f64, mat: f64) -> Result<f64, CalcError> {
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
    // Excel vendor quirk: CUMIPMT/CUMPRINC rounds start_period via ceil and end_period via floor.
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
            if f.abs() <= 1e-10 {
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
            if (rn - r).abs() <= 1e-13 * r.abs().max(1.0) {
                let (fn_val, _) = eval_f(rn);
                if fn_val.abs() <= 1e-7 {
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

#[derive(Debug, Clone)]
enum ReNode {
    Seq(Vec<ReNode>),
    Alt(Vec<ReNode>),
    Repeat {
        inner: Box<ReNode>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
    },
    Group {
        inner: Box<ReNode>,
        cap_idx: Option<usize>,
    },
    AnchorStart,
    AnchorEnd,
    WordBoundary(bool),
    Dot,
    Lit(char),
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
}

#[derive(Debug, Clone)]
enum ClassItem {
    Single(char),
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

const MAX_REGEX_PATTERN_CHARS: usize = 4_096;
const MAX_REGEX_PARSE_DEPTH: usize = 64;
const MAX_REGEX_QUANTIFIER_BOUND: usize = 4_096;
const MAX_REGEX_SHARED_STEPS: usize = 100_000;

struct ReParser {
    chars: Vec<char>,
    pos: usize,
    next_cap: usize,
}

impl ReParser {
    fn new(pat: &str) -> Result<Self, CalcError> {
        if pat.len() > MAX_REGEX_PATTERN_CHARS * 4 || pat.chars().count() > MAX_REGEX_PATTERN_CHARS
        {
            return Err(CalcError::Value);
        }
        Ok(Self {
            chars: pat.chars().collect(),
            pos: 0,
            next_cap: 1,
        })
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn parse_alt(&mut self, depth: usize) -> Result<ReNode, CalcError> {
        if depth > MAX_REGEX_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let mut branches = vec![self.parse_seq(depth + 1)?];
        while self.peek() == Some('|') {
            self.bump();
            branches.push(self.parse_seq(depth + 1)?);
        }
        if branches.len() == 1 {
            branches.pop().ok_or(CalcError::Value)
        } else {
            Ok(ReNode::Alt(branches))
        }
    }

    fn parse_seq(&mut self, depth: usize) -> Result<ReNode, CalcError> {
        if depth > MAX_REGEX_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == ')' || c == '|' {
                break;
            }
            let atom = self.parse_atom(depth + 1)?;
            let quantified = self.parse_quantifier(atom)?;
            items.push(quantified);
        }
        Ok(ReNode::Seq(items))
    }

    fn parse_atom(&mut self, depth: usize) -> Result<ReNode, CalcError> {
        if depth > MAX_REGEX_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let c = self.bump().ok_or(CalcError::Value)?;
        match c {
            '^' => Ok(ReNode::AnchorStart),
            '$' => Ok(ReNode::AnchorEnd),
            '.' => Ok(ReNode::Dot),
            '(' => {
                let cap_idx = if self.peek() == Some('?') {
                    self.bump();
                    if self.bump() != Some(':') {
                        return Err(CalcError::Value);
                    }
                    None
                } else {
                    let idx = self.next_cap;
                    self.next_cap += 1;
                    Some(idx)
                };
                let inner = self.parse_alt(depth + 1)?;
                if self.bump() != Some(')') {
                    return Err(CalcError::Value);
                }
                Ok(ReNode::Group {
                    inner: Box::new(inner),
                    cap_idx,
                })
            }
            '[' => self.parse_class(),
            '\\' => {
                let esc = self.bump().ok_or(CalcError::Value)?;
                match esc {
                    'd' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Digit(true)],
                    }),
                    'D' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Digit(false)],
                    }),
                    'w' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Word(true)],
                    }),
                    'W' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Word(false)],
                    }),
                    's' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Space(true)],
                    }),
                    'S' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Space(false)],
                    }),
                    'b' => Ok(ReNode::WordBoundary(true)),
                    'B' => Ok(ReNode::WordBoundary(false)),
                    'n' => Ok(ReNode::Lit('\n')),
                    'r' => Ok(ReNode::Lit('\r')),
                    't' => Ok(ReNode::Lit('\t')),
                    other => Ok(ReNode::Lit(other)),
                }
            }
            '*' | '+' | '?' | ')' => Err(CalcError::Value),
            other => Ok(ReNode::Lit(other)),
        }
    }

    fn parse_class(&mut self) -> Result<ReNode, CalcError> {
        let mut negated = false;
        if self.peek() == Some('^') {
            self.bump();
            negated = true;
        }
        let mut items = Vec::new();
        let mut first = true;
        while let Some(c) = self.bump() {
            if c == ']' && !first {
                return Ok(ReNode::Class { negated, items });
            }
            first = false;
            let item = if c == '\\' {
                let esc = self.bump().ok_or(CalcError::Value)?;
                match esc {
                    'd' => ClassItem::Digit(true),
                    'D' => ClassItem::Digit(false),
                    'w' => ClassItem::Word(true),
                    'W' => ClassItem::Word(false),
                    's' => ClassItem::Space(true),
                    'S' => ClassItem::Space(false),
                    'n' => ClassItem::Single('\n'),
                    'r' => ClassItem::Single('\r'),
                    't' => ClassItem::Single('\t'),
                    o => ClassItem::Single(o),
                }
            } else {
                ClassItem::Single(c)
            };
            if let ClassItem::Single(start_ch) = item {
                if self.peek() == Some('-') && self.chars.get(self.pos + 1) != Some(&']') {
                    self.bump();
                    let end_raw = self.bump().ok_or(CalcError::Value)?;
                    let end_ch = if end_raw == '\\' {
                        self.bump().ok_or(CalcError::Value)?
                    } else {
                        end_raw
                    };
                    items.push(ClassItem::Range(start_ch, end_ch));
                    continue;
                }
            }
            items.push(item);
        }
        Err(CalcError::Value)
    }

    fn parse_quantifier(&mut self, atom: ReNode) -> Result<ReNode, CalcError> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.bump();
                (0, None)
            }
            Some('+') => {
                self.bump();
                (1, None)
            }
            Some('?') => {
                self.bump();
                (0, Some(1))
            }
            Some('{') => {
                let saved = self.pos;
                self.bump();
                match self.try_parse_braced_quant()? {
                    Some((mn, mx)) => (mn, mx),
                    None => {
                        self.pos = saved;
                        return Ok(atom);
                    }
                }
            }
            _ => return Ok(atom),
        };
        let greedy = if self.peek() == Some('?') {
            self.bump();
            false
        } else {
            true
        };
        Ok(ReNode::Repeat {
            inner: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    fn try_parse_braced_quant(&mut self) -> Result<Option<(usize, Option<usize>)>, CalcError> {
        let mut s1 = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                s1.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if s1.is_empty() {
            return Ok(None);
        }
        let min: usize = s1.parse().map_err(|_| CalcError::Value)?;
        if min > MAX_REGEX_QUANTIFIER_BOUND {
            return Err(CalcError::Value);
        }
        let sep = match self.bump() {
            Some(ch) => ch,
            None => return Ok(None),
        };
        match sep {
            '}' => Ok(Some((min, Some(min)))),
            ',' => {
                if self.peek() == Some('}') {
                    self.bump();
                    return Ok(Some((min, None)));
                }
                let mut s2 = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        s2.push(c);
                        self.bump();
                    } else {
                        break;
                    }
                }
                if s2.is_empty() || self.bump() != Some('}') {
                    return Ok(None);
                }
                let max: usize = s2.parse().map_err(|_| CalcError::Value)?;
                if max < min || max > MAX_REGEX_QUANTIFIER_BOUND {
                    return Err(CalcError::Value);
                }
                Ok(Some((min, Some(max))))
            }
            _ => Ok(None),
        }
    }
}

fn compile_regex(pat: &str) -> Result<(ReNode, usize), CalcError> {
    let mut p = ReParser::new(pat)?;
    let root = p.parse_alt(0)?;
    if p.pos != p.chars.len() {
        return Err(CalcError::Value);
    }
    Ok((root, p.next_cap - 1))
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn char_eq(a: char, b: char, ci: bool) -> bool {
    if !ci {
        a == b
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

fn match_class_item(it: &ClassItem, ch: char, ci: bool) -> bool {
    match it {
        ClassItem::Single(c) => char_eq(*c, ch, ci),
        ClassItem::Range(lo, hi) => {
            if !ci {
                ch >= *lo && ch <= *hi
            } else {
                let cl = ch.to_lowercase().next().unwrap_or(ch);
                let ll = lo.to_lowercase().next().unwrap_or(*lo);
                let hl = hi.to_lowercase().next().unwrap_or(*hi);
                (cl >= ll && cl <= hl) || (ch >= *lo && ch <= *hi)
            }
        }
        ClassItem::Digit(pos) => ch.is_ascii_digit() == *pos,
        ClassItem::Word(pos) => is_word_char(ch) == *pos,
        ClassItem::Space(pos) => ch.is_whitespace() == *pos,
    }
}

struct ReMatch {
    start: usize,
    end: usize,
    caps: Vec<Option<(usize, usize)>>,
}

fn match_nodes(
    nodes: &[ReNode],
    text: &[char],
    pos: usize,
    ci: bool,
    caps: &mut Vec<Option<(usize, usize)>>,
    steps: &mut usize,
    depth: usize,
) -> Result<Option<usize>, CalcError> {
    *steps += 1;
    if *steps > MAX_REGEX_SHARED_STEPS || depth > 512 {
        return Err(CalcError::Value);
    }
    let first = match nodes.first() {
        None => return Ok(Some(pos)),
        Some(n) => n,
    };
    let rest = &nodes[1..];
    match first {
        ReNode::Seq(sub) => {
            let mut combined = Vec::with_capacity(sub.len() + rest.len());
            combined.extend_from_slice(sub);
            combined.extend_from_slice(rest);
            match_nodes(&combined, text, pos, ci, caps, steps, depth + 1)
        }
        ReNode::Alt(branches) => {
            let saved_caps = caps.clone();
            for br in branches {
                let mut combined = Vec::with_capacity(1 + rest.len());
                combined.push(br.clone());
                combined.extend_from_slice(rest);
                if let Some(end) = match_nodes(&combined, text, pos, ci, caps, steps, depth + 1)? {
                    return Ok(Some(end));
                }
                *caps = saved_caps.clone();
            }
            Ok(None)
        }
        ReNode::AnchorStart => {
            if pos == 0 {
                match_nodes(rest, text, pos, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::AnchorEnd => {
            if pos == text.len() {
                match_nodes(rest, text, pos, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::WordBoundary(want_boundary) => {
            let left_w = pos > 0 && is_word_char(text[pos - 1]);
            let right_w = pos < text.len() && is_word_char(text[pos]);
            let is_b = left_w != right_w;
            if is_b == *want_boundary {
                match_nodes(rest, text, pos, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Dot => {
            if pos < text.len() && text[pos] != '\n' {
                match_nodes(rest, text, pos + 1, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Lit(c) => {
            if pos < text.len() && char_eq(*c, text[pos], ci) {
                match_nodes(rest, text, pos + 1, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Class { negated, items } => {
            if pos >= text.len() {
                return Ok(None);
            }
            let ch = text[pos];
            let hit = items.iter().any(|it| match_class_item(it, ch, ci));
            if hit != *negated {
                match_nodes(rest, text, pos + 1, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Group { inner, cap_idx } => {
            let saved = caps.clone();
            if let Some(mid) = match_nodes(
                std::slice::from_ref(inner.as_ref()),
                text,
                pos,
                ci,
                caps,
                steps,
                depth + 1,
            )? {
                if let Some(idx) = cap_idx {
                    if *idx <= caps.len() {
                        caps[*idx - 1] = Some((pos, mid));
                    }
                }
                if let Some(end) = match_nodes(rest, text, mid, ci, caps, steps, depth + 1)? {
                    return Ok(Some(end));
                }
            }
            *caps = saved;
            Ok(None)
        }
        ReNode::Repeat {
            inner,
            min,
            max,
            greedy,
        } => {
            let mut states: Vec<(usize, Vec<Option<(usize, usize)>>)> = Vec::new();
            let mut cur_pos = pos;
            let mut cur_caps = caps.clone();
            states.push((cur_pos, cur_caps.clone()));
            let limit = max.unwrap_or(text.len() - pos + 1);
            for count in 0..limit {
                let mut tmp_caps = cur_caps.clone();
                match match_nodes(
                    std::slice::from_ref(inner.as_ref()),
                    text,
                    cur_pos,
                    ci,
                    &mut tmp_caps,
                    steps,
                    depth + 1,
                )? {
                    Some(next_pos) => {
                        if next_pos == cur_pos && count >= *min {
                            break;
                        }
                        cur_pos = next_pos;
                        cur_caps = tmp_caps;
                        states.push((cur_pos, cur_caps.clone()));
                    }
                    None => break,
                }
            }
            if states.len() <= *min {
                return Ok(None);
            }
            let valid = &states[*min..];
            if *greedy {
                for (p_try, c_try) in valid.iter().rev() {
                    let mut c_work = c_try.clone();
                    if let Some(end) =
                        match_nodes(rest, text, *p_try, ci, &mut c_work, steps, depth + 1)?
                    {
                        *caps = c_work;
                        return Ok(Some(end));
                    }
                }
            } else {
                for (p_try, c_try) in valid.iter() {
                    let mut c_work = c_try.clone();
                    if let Some(end) =
                        match_nodes(rest, text, *p_try, ci, &mut c_work, steps, depth + 1)?
                    {
                        *caps = c_work;
                        return Ok(Some(end));
                    }
                }
            }
            Ok(None)
        }
    }
}

fn find_all_matches(
    root: &ReNode,
    num_caps: usize,
    text: &[char],
    ci: bool,
    max_matches: usize,
) -> Result<Vec<ReMatch>, CalcError> {
    let mut out = Vec::new();
    let mut idx = 0usize;
    let mut shared_steps = 0usize;
    let slice = std::slice::from_ref(root);
    while idx <= text.len() && out.len() < max_matches {
        let mut caps = vec![None; num_caps];
        if let Some(end) = match_nodes(slice, text, idx, ci, &mut caps, &mut shared_steps, 0)? {
            out.push(ReMatch {
                start: idx,
                end,
                caps,
            });
            if end == idx {
                idx += 1;
            } else {
                idx = end;
            }
        } else {
            idx += 1;
        }
    }
    Ok(out)
}

pub fn fn_regextest(text: &str, pattern: &str, case_opt: i32) -> Result<bool, CalcError> {
    if !matches!(case_opt, 0 | 1) {
        return Err(CalcError::Value);
    }
    let (root, num_caps) = compile_regex(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let hits = find_all_matches(&root, num_caps, &chars, case_opt == 1, 1)?;
    Ok(!hits.is_empty())
}

pub fn fn_regexextract(
    text: &str,
    pattern: &str,
    return_mode: i32,
    case_opt: i32,
) -> Result<ArrayGrid, CalcError> {
    if !matches!(return_mode, 0..=2) || !matches!(case_opt, 0 | 1) {
        return Err(CalcError::Value);
    }
    let (root, num_caps) = compile_regex(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let max_m = if return_mode == 1 { usize::MAX } else { 1 };
    let hits = find_all_matches(&root, num_caps, &chars, case_opt == 1, max_m)?;
    if hits.is_empty() {
        return Err(CalcError::NotAvailable);
    }
    match return_mode {
        0 => {
            let s: String = chars[hits[0].start..hits[0].end].iter().collect();
            ArrayGrid::new(1, 1, vec![CellValue::Text(s)])
        }
        1 => {
            if hits.len() > xlsx6_grid::EXCEL_MAX_COLS as usize {
                return Err(CalcError::Value);
            }
            let vals: Vec<CellValue> = hits
                .iter()
                .map(|m| CellValue::Text(chars[m.start..m.end].iter().collect()))
                .collect();
            let c = u16::try_from(vals.len()).map_err(|_| CalcError::Value)?;
            ArrayGrid::new(1, c, vals)
        }
        _ => {
            if num_caps == 0 {
                let s: String = chars[hits[0].start..hits[0].end].iter().collect();
                return ArrayGrid::new(1, 1, vec![CellValue::Text(s)]);
            }
            if num_caps > xlsx6_grid::EXCEL_MAX_COLS as usize {
                return Err(CalcError::Value);
            }
            let vals: Vec<CellValue> = hits[0]
                .caps
                .iter()
                .map(|cap| match cap {
                    Some((a, b)) => CellValue::Text(chars[*a..*b].iter().collect()),
                    None => CellValue::Error(CalcError::NotAvailable),
                })
                .collect();
            let c = u16::try_from(num_caps).map_err(|_| CalcError::Value)?;
            ArrayGrid::new(1, c, vals)
        }
    }
}

pub fn fn_regexreplace(
    text: &str,
    pattern: &str,
    replacement: &str,
    occurrence: i32,
    case_opt: i32,
) -> Result<String, CalcError> {
    if occurrence < 0 || !matches!(case_opt, 0 | 1) {
        return Err(CalcError::Value);
    }
    let (root, num_caps) = compile_regex(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let hits = find_all_matches(&root, num_caps, &chars, case_opt == 1, usize::MAX)?;
    if hits.is_empty() {
        return Ok(text.to_owned());
    }
    let mut out = String::with_capacity(text.len().min(32_767));
    let mut char_budget = 0usize;
    let push_checked = |out: &mut String, budget: &mut usize, ch: char| -> Result<(), CalcError> {
        *budget += 1;
        if *budget > crate::array_val::MAX_CELL_TEXT_CHARS {
            return Err(CalcError::Value);
        }
        out.push(ch);
        Ok(())
    };
    let mut cursor = 0usize;
    for (idx, m) in hits.iter().enumerate() {
        let one_based = (idx + 1) as i32;
        if occurrence == 0 || occurrence == one_based {
            for &ch in &chars[cursor..m.start] {
                push_checked(&mut out, &mut char_budget, ch)?;
            }
            expand_replacement_bounded(&mut out, &mut char_budget, replacement, &chars, m)?;
            cursor = m.end;
        }
    }
    for &ch in &chars[cursor..] {
        push_checked(&mut out, &mut char_budget, ch)?;
    }
    Ok(out)
}

fn expand_replacement_bounded(
    out: &mut String,
    char_budget: &mut usize,
    rep: &str,
    chars: &[char],
    m: &ReMatch,
) -> Result<(), CalcError> {
    let rchars: Vec<char> = rep.chars().collect();
    let mut i = 0usize;
    let mut push_ch = |ch: char| -> Result<(), CalcError> {
        *char_budget += 1;
        if *char_budget > crate::array_val::MAX_CELL_TEXT_CHARS {
            return Err(CalcError::Value);
        }
        out.push(ch);
        Ok(())
    };
    while i < rchars.len() {
        if (rchars[i] == '$' || rchars[i] == '\\') && i + 1 < rchars.len() {
            let nxt = rchars[i + 1];
            if nxt == '$' || nxt == '\\' {
                push_ch(nxt)?;
                i += 2;
                continue;
            }
            if nxt == '0' || nxt == '&' {
                for &c in &chars[m.start..m.end] {
                    push_ch(c)?;
                }
                i += 2;
                continue;
            }
            if nxt.is_ascii_digit() {
                let g = (nxt as usize) - ('0' as usize);
                if g >= 1 && g <= m.caps.len() {
                    if let Some((a, b)) = m.caps[g - 1] {
                        for &c in &chars[a..b] {
                            push_ch(c)?;
                        }
                    }
                }
                i += 2;
                continue;
            }
        }
        push_ch(rchars[i])?;
        i += 1;
    }
    Ok(())
}

pub fn fn_duration_mduration(
    sett: f64,
    mat: f64,
    coupon: f64,
    yld: f64,
    freq_raw: f64,
    basis_raw: f64,
    modified: bool,
    date_1904: bool,
) -> Result<f64, CalcError> {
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

pub fn fn_amorlinc(
    cost: f64,
    purchased: f64,
    first_period: f64,
    salvage: f64,
    period_raw: f64,
    rate: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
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

fn yearfrac_bond(d1: Ymd, d2: Ymd, basis: i32, date_1904: bool) -> Result<(f64, f64), CalcError> {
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

pub fn fn_amordegrc(
    cost: f64,
    purchased: f64,
    first_period: f64,
    salvage: f64,
    period_raw: f64,
    rate: f64,
    basis_raw: f64,
    date_1904: bool,
) -> Result<f64, CalcError> {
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
