use crate::normalize_excel_f64;
use std::collections::HashSet;
use xlsx6_grid::{ymd_to_serial_with_system, CalcError, DateSystem};

/// Howard Hinnant O(1) civil-to-days transformation (`1970-01-01 == 0`).
#[inline]
pub fn civil_to_unix_days(y: i32, m: i32, d: i32) -> i64 {
    let yr = (y as i64) - if m <= 2 { 1 } else { 0 };
    let era = if yr >= 0 { yr } else { yr - 399 } / 400;
    let yoe = (yr - era * 400) as u64;
    let mp = (m + if m > 2 { -3 } else { 9 }) as u64;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Howard Hinnant O(1) days-to-civil transformation (`1970-01-01 == 0`).
#[inline]
pub fn unix_days_to_civil(z_in: i64) -> (i32, u32, u32) {
    let z = z_in + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

#[inline]
pub fn is_gregorian_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

pub fn days_in_month_gregorian(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_gregorian_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Converts spreadsheet `(year, month, day)` with arbitrary month/day overflow into a spreadsheet serial integer,
/// faithfully reproducing the Lotus 1-2-3 `1900-02-29` (`serial = 60`) rule and optional `date_1904` base.
pub fn excel_date_to_serial(mut y: i32, m: i32, d: i32, date_1904: bool) -> Result<f64, CalcError> {
    if (0..1900).contains(&y) {
        y += 1900;
    }
    if y > 9999 {
        return Err(CalcError::Num);
    }

    let total_months = (y as i64) * 12 + ((m as i64) - 1);
    let norm_y = total_months.div_euclid(12) as i32;
    let norm_m = (total_months.rem_euclid(12) as i32) + 1;

    if norm_y == 1900 && norm_m == 2 && d == 29 && !date_1904 {
        return Ok(60.0);
    }

    let unix_first = civil_to_unix_days(norm_y, norm_m, 1);
    let target_unix = unix_first + ((d as i64) - 1);

    if date_1904 {
        let base_1904 = civil_to_unix_days(1904, 1, 1);
        let serial = target_unix - base_1904;
        if serial < 0 || norm_y > 9999 {
            return Err(CalcError::Num);
        }
        Ok(serial as f64)
    } else {
        let base_1900_jan1 = civil_to_unix_days(1900, 1, 1);
        let first_since_jan1 = unix_first - base_1900_jan1;
        let month_start_serial = if (norm_y, norm_m) <= (1900, 2) {
            first_since_jan1 + 1
        } else {
            first_since_jan1 + 2
        };
        let serial = month_start_serial + ((d as i64) - 1);
        if !(0..=2_958_465).contains(&serial) {
            return Err(CalcError::Num);
        }
        Ok(serial as f64)
    }
}

/// Unpacks a spreadsheet serial number into `(year, month, day)`, honoring `0 -> 1900-01-00` and `60 -> 1900-02-29`.
pub fn excel_serial_to_ymd(serial_f: f64, date_1904: bool) -> Result<(i32, u32, u32), CalcError> {
    if serial_f < 0.0 || !serial_f.is_finite() {
        return Err(CalcError::Num);
    }
    let s = serial_f.floor() as i64;
    if date_1904 {
        let base_1904 = civil_to_unix_days(1904, 1, 1);
        let (y, m, d) = unix_days_to_civil(base_1904 + s);
        if y > 9999 {
            return Err(CalcError::Num);
        }
        return Ok((y, m, d));
    }
    if s == 0 {
        return Ok((1900, 1, 0));
    }
    if s == 60 {
        return Ok((1900, 2, 29));
    }
    let base_1900_jan1 = civil_to_unix_days(1900, 1, 1);
    let offset = if s < 60 { s - 1 } else { s - 2 };
    let (y, m, d) = unix_days_to_civil(base_1900_jan1 + offset);
    if y > 9999 {
        return Err(CalcError::Num);
    }
    Ok((y, m, d))
}

/// Extracts `(hour, minute, second)` rounded to the nearest millisecond so `0.999999999` rolls cleanly
/// without binary float truncation drift.
pub fn excel_serial_to_hms(serial_f: f64) -> Result<(u32, u32, u32), CalcError> {
    if serial_f < 0.0 || !serial_f.is_finite() || serial_f >= 2_958_466.0 {
        return Err(CalcError::Num);
    }
    let abs_sec = (serial_f * 86_400.0).round() as i64;
    if abs_sec >= 2_958_466 * 86_400 {
        return Err(CalcError::Num);
    }
    let total_sec = abs_sec % 86_400;
    let h = (total_sec / 3600) as u32;
    let m = ((total_sec % 3600) / 60) as u32;
    let s = (total_sec % 60) as u32;
    Ok((h, m, s))
}

pub fn fn_time(h: f64, m: f64, s: f64) -> Result<f64, CalcError> {
    if h < 0.0 || m < 0.0 || s < 0.0 {
        let total = (h.trunc() as i64) * 3600 + (m.trunc() as i64) * 60 + (s.trunc() as i64);
        if total < 0 {
            return Err(CalcError::Num);
        }
        return Ok(normalize_excel_f64(((total % 86_400) as f64) / 86_400.0));
    }
    if h > 32767.0 || m > 32767.0 || s > 32767.0 {
        return Err(CalcError::Num);
    }
    let total = (h.trunc() as i64) * 3600 + (m.trunc() as i64) * 60 + (s.trunc() as i64);
    Ok(normalize_excel_f64(((total % 86_400) as f64) / 86_400.0))
}

fn parse_month_name_token(s: &str) -> Option<i32> {
    match s.trim().to_ascii_lowercase().as_str() {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

/// Parses Korean date literals such as `2026년 12월 26일`, `2026. 12. 26.`, or `2026.12.26`.
fn parse_korean_date_ymd(raw: &str) -> Option<(i32, i32, i32)> {
    let t = raw.trim();
    if let (Some(y_idx), Some(m_idx)) = (t.find('년'), t.find('월')) {
        if m_idx > y_idx {
            let y_str = t[..y_idx].trim();
            let m_str = t[y_idx + '년'.len_utf8()..m_idx].trim();
            let rest = t[m_idx + '월'.len_utf8()..].trim();
            let d_str = match rest.find('일') {
                Some(d_idx) => rest[..d_idx].trim(),
                None => rest.split_whitespace().next().unwrap_or(""),
            };
            let y: i32 = y_str.parse().ok()?;
            let m: i32 = m_str.parse().ok()?;
            let d: i32 = d_str.parse().ok()?;
            return Some((y, m, d));
        }
    }
    if t.ends_with('.') {
        let stripped = t.trim_end_matches('.');
        let parts: Vec<&str> = stripped.split('.').map(|p| p.trim()).collect();
        if parts.len() == 3 && !parts.iter().any(|p| p.is_empty()) {
            let p0: i32 = parts[0].parse().ok()?;
            let p1: i32 = parts[1].parse().ok()?;
            let p2: i32 = parts[2].parse().ok()?;
            if parts[0].len() == 4 || p0 > 31 {
                return Some((p0, p1, p2));
            }
        }
    }
    None
}

/// Parses Korean time literals such as `오전 9:30`, `오후 2:15:30`, `오후 2시 15분 30초`, `14시 5분`.
fn parse_korean_timevalue(text: &str) -> Option<Result<f64, CalcError>> {
    let trimmed = text.trim();
    let has_kr_ampm = trimmed.contains("오전") || trimmed.contains("오후");
    let has_kr_hms = trimmed.contains('시');
    if !has_kr_ampm && !has_kr_hms {
        return None;
    }
    let mut is_am = false;
    let mut is_pm = false;
    let mut work = trimmed.to_owned();
    if let Some(pos) = work.find("오전") {
        is_am = true;
        work.replace_range(pos..pos + "오전".len(), " ");
    } else if let Some(pos) = work.find("오후") {
        is_pm = true;
        work.replace_range(pos..pos + "오후".len(), " ");
    }
    let w = work.trim();
    let (mut h, m, s): (i64, i64, f64) = if let Some(h_idx) = w.find('시') {
        let h_tok = w[..h_idx].split_whitespace().last().unwrap_or("");
        let hh: i64 = match h_tok.parse() {
            Ok(v) => v,
            Err(_) => return Some(Err(CalcError::Value)),
        };
        let after_h = w[h_idx + '시'.len_utf8()..].trim();
        let (mm, after_m) = if let Some(m_idx) = after_h.find('분') {
            let mm_v: i64 = match after_h[..m_idx].trim().parse() {
                Ok(v) => v,
                Err(_) => return Some(Err(CalcError::Value)),
            };
            (mm_v, after_h[m_idx + '분'.len_utf8()..].trim())
        } else {
            (0, after_h)
        };
        let ss: f64 = if let Some(s_idx) = after_m.find('초') {
            match after_m[..s_idx].trim().parse() {
                Ok(v) => v,
                Err(_) => return Some(Err(CalcError::Value)),
            }
        } else if after_m.is_empty() {
            0.0
        } else {
            return Some(Err(CalcError::Value));
        };
        (hh, mm, ss)
    } else {
        let time_tok = w.split_whitespace().last().unwrap_or(w);
        let parts: Vec<&str> = time_tok.split(':').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Some(Err(CalcError::Value));
        }
        let hh: i64 = match parts[0].trim().parse() {
            Ok(v) => v,
            Err(_) => return Some(Err(CalcError::Value)),
        };
        let mm: i64 = if parts.len() >= 2 {
            match parts[1].trim().parse() {
                Ok(v) => v,
                Err(_) => return Some(Err(CalcError::Value)),
            }
        } else {
            0
        };
        let ss: f64 = if parts.len() == 3 {
            match parts[2].trim().parse() {
                Ok(v) => v,
                Err(_) => return Some(Err(CalcError::Value)),
            }
        } else {
            0.0
        };
        (hh, mm, ss)
    };
    if !(0..24).contains(&h)
        || !(0..60).contains(&m)
        || !(0.0..60.0).contains(&s)
        || ((is_am || is_pm) && h > 12)
    {
        return Some(Err(CalcError::Value));
    }
    if is_am && h == 12 {
        h = 0;
    } else if is_pm && h < 12 {
        h += 12;
    }
    let total_secs = (h as f64) * 3600.0 + (m as f64) * 60.0 + s;
    Some(Ok(total_secs / 86_400.0))
}

pub fn parse_datevalue(text: &str, date_1904: bool) -> Result<f64, CalcError> {
    parse_datevalue_with_order(text, date_1904, false)
}

pub fn parse_datevalue_with_order(
    text: &str,
    date_1904: bool,
    dmy_order: bool,
) -> Result<f64, CalcError> {
    let mut t = text.trim();
    if t.is_empty() {
        return Err(CalcError::Value);
    }
    let mut extra_days = 0.0f64;
    if let Some(colon_pos) = t.find(':') {
        let before_colon = &t[..colon_pos];
        if let Some(ws_idx) = before_colon.rfind(char::is_whitespace) {
            let time_part = t[ws_idx..].trim();
            let mut tp_up = time_part.to_ascii_uppercase();
            if let Some(r) = tp_up
                .strip_suffix("AM")
                .or_else(|| tp_up.strip_suffix("PM"))
            {
                tp_up = r.trim().to_owned();
            }
            let t_toks: Vec<&str> = tp_up.split(':').collect();
            if t_toks.len() < 2 || t_toks.len() > 3 {
                return Err(CalcError::Value);
            }
            let hh: i64 = t_toks[0].trim().parse().map_err(|_| CalcError::Value)?;
            let mm: i64 = t_toks[1].trim().parse().map_err(|_| CalcError::Value)?;
            let ss: f64 = if t_toks.len() == 3 {
                t_toks[2].trim().parse().map_err(|_| CalcError::Value)?
            } else {
                0.0
            };
            if hh < 0 || !(0..60).contains(&mm) || !(0.0..60.0).contains(&ss) {
                return Err(CalcError::Value);
            }
            extra_days = (hh / 24) as f64;
            t = t[..ws_idx].trim();
        }
    }

    let sep = if t.contains('-') {
        Some('-')
    } else if t.contains('/') {
        Some('/')
    } else {
        None
    };

    let (y, m, d) = if let Some(sp) = sep {
        let parts: Vec<&str> = t.split(sp).map(|p| p.trim()).collect();
        if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
            return Err(CalcError::Value);
        }
        if let Some(mn) = parse_month_name_token(parts[1]) {
            let p0: i32 = parts[0].parse().map_err(|_| CalcError::Value)?;
            let p2: i32 = parts[2].parse().map_err(|_| CalcError::Value)?;
            if parts[0].len() == 4 || p0 > 31 {
                (p0, mn, p2)
            } else {
                let yr = if parts[2].len() <= 2 && (0..100).contains(&p2) {
                    if p2 < 30 {
                        2000 + p2
                    } else {
                        1900 + p2
                    }
                } else {
                    p2
                };
                (yr, mn, p0)
            }
        } else if let Some(mn) = parse_month_name_token(parts[0]) {
            let d0: i32 = parts[1].parse().map_err(|_| CalcError::Value)?;
            let p2: i32 = parts[2].parse().map_err(|_| CalcError::Value)?;
            let yr = if parts[2].len() <= 2 && (0..100).contains(&p2) {
                if p2 < 30 {
                    2000 + p2
                } else {
                    1900 + p2
                }
            } else {
                p2
            };
            (yr, mn, d0)
        } else {
            let p0: i32 = parts[0].parse().map_err(|_| CalcError::Value)?;
            let p1: i32 = parts[1].parse().map_err(|_| CalcError::Value)?;
            let p2: i32 = parts[2].parse().map_err(|_| CalcError::Value)?;
            if parts[0].len() >= 4 || p0 > 31 {
                (p0, p1, p2)
            } else {
                let yr = if parts[2].len() <= 2 && (0..100).contains(&p2) {
                    if p2 < 30 {
                        2000 + p2
                    } else {
                        1900 + p2
                    }
                } else {
                    p2
                };
                if dmy_order {
                    (yr, p1, p0)
                } else if p0 <= 12 {
                    (yr, p0, p1)
                } else {
                    (yr, p1, p0)
                }
            }
        }
    } else if let Some((yr, mo, dy)) = parse_korean_date_ymd(t) {
        (yr, mo, dy)
    } else {
        return Err(CalcError::Value);
    };

    let min_year = if date_1904 { 1904 } else { 1900 };
    if y < min_year || y > 9999 || !(1..=12).contains(&m) || d < 1 {
        return Err(CalcError::Value);
    }
    let max_d = if y == 1900 && m == 2 && !date_1904 {
        29
    } else {
        days_in_month_gregorian(y, m as u32) as i32
    };
    if d > max_d {
        return Err(CalcError::Value);
    }
    let base_serial = excel_date_to_serial(y, m, d, date_1904).map_err(|_| CalcError::Value)?;
    let out = base_serial + extra_days;
    if out > 2_958_465.0 {
        Err(CalcError::Value)
    } else {
        Ok(out)
    }
}

pub fn parse_timevalue(text: &str) -> Result<f64, CalcError> {
    if let Some(frac) = parse_korean_timevalue(text) {
        return frac;
    }
    let mut t = text.trim().to_ascii_uppercase();
    while t.contains(" :") || t.contains(": ") {
        t = t.replace(" :", ":").replace(": ", ":");
    }
    let mut is_pm = false;
    let mut is_am = false;
    if let Some(rest) = t.strip_suffix("PM") {
        is_pm = true;
        t = rest.trim().to_owned();
    } else if let Some(rest) = t.strip_suffix("AM") {
        is_am = true;
        t = rest.trim().to_owned();
    } else if let Some(rest) = t.strip_suffix(" P") {
        is_pm = true;
        t = rest.trim().to_owned();
    } else if let Some(rest) = t.strip_suffix(" A") {
        is_am = true;
        t = rest.trim().to_owned();
    }
    let time_tok = t.split_whitespace().last().unwrap_or(&t);
    let parts: Vec<&str> = time_tok.split(':').collect();
    if parts.is_empty() || parts.len() > 3 || (parts.len() == 1 && !is_am && !is_pm) {
        return Err(CalcError::Value);
    }
    let mut h: i64 = parts[0].trim().parse().map_err(|_| CalcError::Value)?;
    let m: i64 = if parts.len() >= 2 {
        parts[1].trim().parse().map_err(|_| CalcError::Value)?
    } else {
        0
    };
    let s: f64 = if parts.len() == 3 {
        parts[2].trim().parse().map_err(|_| CalcError::Value)?
    } else {
        0.0
    };
    if h == 23 && m == 59 && (s - 60.0).abs() <= 1e-12 && !is_am && !is_pm {
        return Ok(0.0);
    }
    if h == 24 && m == 0 && s == 0.0 && !is_am && !is_pm {
        return Ok(0.0);
    }
    if !(0..24).contains(&h)
        || !(0..60).contains(&m)
        || !(0.0..60.0).contains(&s)
        || ((is_am || is_pm) && h > 12)
    {
        return Err(CalcError::Value);
    }
    if is_pm && h < 12 {
        h += 12;
    } else if is_am && h == 12 {
        h = 0;
    }
    let total_sec = (h as f64) * 3600.0 + (m as f64) * 60.0 + s;
    Ok(normalize_excel_f64((total_sec % 86_400.0) / 86_400.0))
}

pub fn fn_edate(start: f64, months_f: f64, date_1904: bool) -> Result<f64, CalcError> {
    let (mut y, mut m, mut d) = excel_serial_to_ymd(start, date_1904)?;
    if d == 0 {
        y = 1899;
        m = 12;
        d = 31;
    }
    let dm = months_f.trunc() as i64;
    let total_m = (y as i64) * 12 + ((m as i64) - 1) + dm;
    let ny = total_m.div_euclid(12) as i32;
    let nm = (total_m.rem_euclid(12) as u32) + 1;
    if (ny < 1900 && !(ny == 1899 && nm == 12 && d >= 31 && !date_1904)) || ny > 9999 {
        return Err(CalcError::Num);
    }
    let clamped_d = d.min(days_in_month_gregorian(ny, nm)) as i32;
    if ny == 1899 && nm == 12 && clamped_d == 31 && !date_1904 {
        return Ok(0.0);
    }
    excel_date_to_serial(ny, nm as i32, clamped_d, date_1904)
}

pub fn fn_eomonth(start: f64, months_f: f64, date_1904: bool) -> Result<f64, CalcError> {
    let (y, m, _) = excel_serial_to_ymd(start, date_1904)?;
    let dm = months_f.trunc() as i64;
    let total_m = (y as i64) * 12 + ((m as i64) - 1) + dm;
    let ny = total_m.div_euclid(12) as i32;
    let nm = (total_m.rem_euclid(12) as u32) + 1;
    if ny == 1899 && nm == 12 && !date_1904 {
        return Ok(0.0);
    }
    if !(1900..=9999).contains(&ny) {
        return Err(CalcError::Num);
    }
    let last_d = days_in_month_gregorian(ny, nm) as i32;
    excel_date_to_serial(ny, nm as i32, last_d, date_1904)
}

/// Returns 0-based Monday..Sunday (`0 = Monday .. 6 = Sunday`) matching ECMA-376's 1900 serial calendar.
#[inline]
pub fn serial_weekday_mon0(serial_f: f64, date_1904: bool) -> Result<u8, CalcError> {
    if serial_f < 0.0 || !serial_f.is_finite() {
        return Err(CalcError::Num);
    }
    let s = serial_f.floor() as i64;
    let mon0 = if date_1904 {
        // 1904-01-01 (serial 0) was Friday (4 in Mon=0..Sun=6).
        ((s + 4).rem_euclid(7)) as u8
    } else {
        // spreadsheet serial 1 (1900-01-01) treated as Sunday (6), serial 0 as Saturday (5), serial 61 (1900-03-01) Thursday (3).
        ((s + 5).rem_euclid(7)) as u8
    };
    Ok(mon0)
}

pub fn fn_weekday(serial_f: f64, ret_type: i32, date_1904: bool) -> Result<f64, CalcError> {
    let mon0 = serial_weekday_mon0(serial_f, date_1904)? as i32;
    let res = match ret_type {
        1 => ((mon0 + 1) % 7) + 1,
        2 => mon0 + 1,
        3 => mon0,
        11 => mon0 + 1,
        12 => ((mon0 + 6) % 7) + 1,
        13 => ((mon0 + 5) % 7) + 1,
        14 => ((mon0 + 4) % 7) + 1,
        15 => ((mon0 + 3) % 7) + 1,
        16 => ((mon0 + 2) % 7) + 1,
        17 => ((mon0 + 1) % 7) + 1,
        _ => return Err(CalcError::Num),
    };
    Ok(res as f64)
}

pub fn fn_isoweeknum(serial_f: f64, date_1904: bool) -> Result<f64, CalcError> {
    if serial_f < 0.0 || !serial_f.is_finite() {
        return Err(CalcError::Num);
    }
    let _ = excel_serial_to_ymd(serial_f, date_1904)?;
    let s = serial_f.floor() as i64;
    let mon0 = serial_weekday_mon0(serial_f, date_1904)? as i64;
    let thu_serial = s + (3 - mon0);
    if !date_1904 && thu_serial <= 0 {
        return Ok(52.0);
    }
    let (iso_year, _, _) = excel_serial_to_ymd(thu_serial as f64, date_1904)?;
    let jan1_serial = excel_date_to_serial(iso_year, 1, 1, date_1904)?.floor() as i64;
    let week = ((thu_serial - jan1_serial) / 7) + 1;
    Ok(week as f64)
}

pub fn fn_weeknum(serial_f: f64, ret_type: i32, date_1904: bool) -> Result<f64, CalcError> {
    if serial_f < 0.0 || !serial_f.is_finite() {
        return Err(CalcError::Num);
    }
    if ret_type == 21 {
        return fn_isoweeknum(serial_f, date_1904);
    }
    let start_mon0: i64 = match ret_type {
        1 | 17 => 6,
        2 | 11 => 0,
        12 => 1,
        13 => 2,
        14 => 3,
        15 => 4,
        16 => 5,
        _ => return Err(CalcError::Num),
    };
    let (y, _, _) = excel_serial_to_ymd(serial_f, date_1904)?;
    let jan1 = excel_date_to_serial(y, 1, 1, date_1904)?;
    let jan1_w = serial_weekday_mon0(jan1, date_1904)? as i64;
    let shift = (jan1_w - start_mon0).rem_euclid(7);
    let day_offset = (serial_f.floor() as i64) - (jan1.floor() as i64);
    Ok(((day_offset + shift).div_euclid(7) + 1) as f64)
}

/// Compiles ECMA-376's `weekend` code (`1..=7`, `11..=17`, or 7-char `"0000011"` mask) into a 7-bit `u8`
/// bitmask (`bit 0 = Monday .. bit 6 = Sunday`) so workdays compute via hardware `POPCNT`.
pub fn compile_weekend_bitmask(
    code: Option<i32>,
    mask_str: Option<&str>,
    allow_all_weekend: bool,
) -> Result<u8, CalcError> {
    if let Some(s) = mask_str {
        if s.len() != 7 {
            return Err(CalcError::Value);
        }
        let mut mask = 0u8;
        for (idx, b) in s.bytes().enumerate() {
            match b {
                b'1' => mask |= 1u8 << idx,
                b'0' => {}
                _ => return Err(CalcError::Value),
            }
        }
        if mask == 0b0111_1111 && !allow_all_weekend {
            return Err(CalcError::Value);
        }
        return Ok(mask);
    }
    let c = code.unwrap_or(1);
    let mask = match c {
        1 => (1 << 5) | (1 << 6),
        2 => (1 << 6) | (1 << 0),
        3 => (1 << 0) | (1 << 1),
        4 => (1 << 1) | (1 << 2),
        5 => (1 << 2) | (1 << 3),
        6 => (1 << 3) | (1 << 4),
        7 => (1 << 4) | (1 << 5),
        11 => 1 << 6,
        12 => 1 << 0,
        13 => 1 << 1,
        14 => 1 << 2,
        15 => 1 << 3,
        16 => 1 << 4,
        17 => 1 << 5,
        _ => return Err(CalcError::Num),
    };
    Ok(mask)
}

/// Bitmask + `POPCNT` accelerated `NETWORKDAYS` / `NETWORKDAYS.INTL` (`O(1)` over multi-year spans + `O(|holidays|)`).
pub fn fn_networkdays_bitmask(
    start_f: f64,
    end_f: f64,
    weekend_mask: u8,
    holidays: &[f64],
    date_1904: bool,
) -> Result<f64, CalcError> {
    let max_serial = if date_1904 { 2_957_003.0 } else { 2_958_465.0 };
    if start_f < 0.0 || end_f < 0.0 || start_f.floor() > max_serial || end_f.floor() > max_serial {
        return Err(CalcError::Num);
    }
    let s0 = start_f.floor() as i64;
    let e0 = end_f.floor() as i64;
    let sign = if e0 >= s0 { 1i64 } else { -1i64 };
    let (lo, hi) = if e0 >= s0 { (s0, e0) } else { (e0, s0) };

    let total_days = hi - lo + 1;
    let full_weeks = total_days / 7;
    let rem_days = total_days % 7;
    let workdays_per_week = (7 - weekend_mask.count_ones()) as i64;
    let mut count = full_weeks * workdays_per_week;

    let lo_w = serial_weekday_mon0(lo as f64, date_1904)? as i64;
    for d in 0..rem_days {
        let w = ((lo_w + d) % 7) as u8;
        if (weekend_mask & (1u8 << w)) == 0 {
            count += 1;
        }
    }

    if !holidays.is_empty() {
        let mut seen = HashSet::with_capacity(holidays.len());
        for &h_f in holidays {
            let h = h_f.floor() as i64;
            if h >= lo && h <= hi && seen.insert(h) {
                let hw = serial_weekday_mon0(h as f64, date_1904)?;
                if (weekend_mask & (1u8 << hw)) == 0 {
                    count -= 1;
                }
            }
        }
    }
    Ok((count * sign) as f64)
}

pub fn fn_workday_bitmask(
    start_f: f64,
    days_f: f64,
    weekend_mask: u8,
    holidays: &[f64],
    date_1904: bool,
) -> Result<f64, CalcError> {
    let max_serial = if date_1904 {
        2_957_003i64
    } else {
        2_958_465i64
    };
    if !start_f.is_finite()
        || !days_f.is_finite()
        || start_f < 0.0
        || start_f.floor() > max_serial as f64
    {
        return Err(CalcError::Num);
    }
    if (weekend_mask & 0x7F) == 0x7F {
        return Err(CalcError::Value);
    }
    if days_f.abs() > 4_000_000.0 {
        return Err(CalcError::Num);
    }
    let mut curr = start_f.floor() as i64;
    let mut rem = days_f.floor() as i64;
    if rem == 0 {
        let _ = excel_serial_to_ymd(curr as f64, date_1904)?;
        return Ok(curr as f64);
    }
    let step = if rem > 0 { 1i64 } else { -1i64 };
    rem = rem.abs();
    let workdays_per_week = (7 - (weekend_mask & 0x7F).count_ones()) as i64;

    if holidays.is_empty() && rem > workdays_per_week {
        let full_weeks = (rem - 1) / workdays_per_week;
        curr += step * full_weeks * 7;
        rem -= full_weeks * workdays_per_week;
        if curr < 0 || curr > max_serial {
            return Err(CalcError::Num);
        }
    }

    let hol_set: HashSet<i64> = holidays
        .iter()
        .filter(|h| h.is_finite())
        .map(|h| h.floor() as i64)
        .collect();

    while rem > 0 {
        curr += step;
        if curr < 0 || curr > max_serial {
            return Err(CalcError::Num);
        }
        let w = serial_weekday_mon0(curr as f64, date_1904)?;
        if (weekend_mask & (1u8 << w)) == 0 && !hol_set.contains(&curr) {
            rem -= 1;
        }
    }
    let _ = excel_serial_to_ymd(curr as f64, date_1904)?;
    Ok(curr as f64)
}

pub fn fn_days360(
    start_f: f64,
    end_f: f64,
    eu_method: bool,
    date_1904: bool,
) -> Result<f64, CalcError> {
    if start_f < 0.0 || end_f < 0.0 || !start_f.is_finite() || !end_f.is_finite() {
        return Err(CalcError::Num);
    }
    let s_round = (start_f * 86_400.0 + 0.5).floor() / 86_400.0;
    let e_round = (end_f * 86_400.0 + 0.5).floor() / 86_400.0;
    let (y1, m1, mut d1) = excel_serial_to_ymd(s_round, date_1904)?;
    let (y2, m2, mut d2) = excel_serial_to_ymd(e_round, date_1904)?;
    if eu_method {
        if d1 == 31 {
            d1 = 30;
        }
        if d2 == 31 {
            d2 = 30;
        }
    } else {
        let max_feb1 = if y1 == 1900 && !date_1904 {
            29
        } else {
            days_in_month_gregorian(y1, 2)
        };
        let last_feb1 = m1 == 2 && d1 == max_feb1;
        if d1 == 31 || last_feb1 {
            d1 = 30;
        }
        if d2 == 31 && d1 == 30 {
            d2 = 30;
        }
    }
    let res = ((y2 - y1) as i64) * 360 + ((m2 as i64 - m1 as i64) * 30) + (d2 as i64 - d1 as i64);
    Ok(res as f64)
}

pub fn fn_datedif(start_f: f64, end_f: f64, unit: &str, date_1904: bool) -> Result<f64, CalcError> {
    let s = start_f.floor();
    let e = end_f.floor();
    if s > e {
        return Err(CalcError::Num);
    }
    let (y1, m1, d1) = excel_serial_to_ymd(s, date_1904)?;
    let (y2, m2, d2) = excel_serial_to_ymd(e, date_1904)?;
    match unit.trim().to_ascii_uppercase().as_str() {
        "D" => Ok(e - s),
        "Y" => {
            let mut yrs = y2 - y1;
            if (m2, d2) < (m1, d1) {
                yrs -= 1;
            }
            Ok(yrs.max(0) as f64)
        }
        "M" => {
            let mut mos = (y2 - y1) * 12 + (m2 as i32 - m1 as i32);
            if d2 < d1 {
                mos -= 1;
            }
            Ok(mos.max(0) as f64)
        }
        "YM" => {
            let mut mos = m2 as i32 - m1 as i32;
            if d2 < d1 {
                mos -= 1;
            }
            if mos < 0 {
                mos += 12;
            }
            Ok(mos as f64)
        }
        "MD" => {
            if d2 >= d1 {
                Ok((d2 - d1) as f64)
            } else {
                let prev_m = if m2 == 1 { 12 } else { m2 - 1 };
                let prev_y = if m2 == 1 { y2 - 1 } else { y2 };
                let prev_dim = days_in_month_gregorian(prev_y, prev_m);
                Ok(((prev_dim + d2).saturating_sub(d1)) as f64)
            }
        }
        "YD" => {
            let cand_d1 = d1.min(days_in_month_gregorian(y2, m1));
            let mut anniv = excel_date_to_serial(y2, m1 as i32, cand_d1 as i32, date_1904)?;
            if anniv > e {
                let py = y2 - 1;
                let cd = d1.min(days_in_month_gregorian(py, m1));
                anniv = excel_date_to_serial(py, m1 as i32, cd as i32, date_1904)?;
            }
            Ok(e - anniv)
        }
        _ => Err(CalcError::Num),
    }
}

pub fn fn_yearfrac(
    start_f: f64,
    end_f: f64,
    basis: i32,
    date_1904: bool,
) -> Result<f64, CalcError> {
    if start_f < 0.0 || end_f < 0.0 {
        return Err(CalcError::Num);
    }
    let (lo, hi) = if start_f <= end_f {
        (start_f.floor(), end_f.floor())
    } else {
        (end_f.floor(), start_f.floor())
    };
    if lo == hi {
        return Ok(0.0);
    }
    let res = match basis {
        0 => {
            let (y1, m1, mut d1) = excel_serial_to_ymd(lo, date_1904)?;
            let (y2, m2, mut d2) = excel_serial_to_ymd(hi, date_1904)?;
            let max_f1 = if y1 == 1900 && !date_1904 {
                29
            } else {
                days_in_month_gregorian(y1, 2)
            };
            let max_f2 = if y2 == 1900 && !date_1904 {
                29
            } else {
                days_in_month_gregorian(y2, 2)
            };
            let lf1 = m1 == 2 && d1 == max_f1;
            let lf2 = m2 == 2 && d2 == max_f2;
            if lf1 && lf2 {
                d2 = 30;
            }
            if d1 == 31 || lf1 {
                d1 = 30;
            }
            if d2 == 31 && d1 == 30 {
                d2 = 30;
            }
            (((y2 - y1) as i64) * 360 + ((m2 as i64 - m1 as i64) * 30) + (d2 as i64 - d1 as i64))
                .abs() as f64
                / 360.0
        }
        1 => {
            let (y1, m1, d1) = excel_serial_to_ymd(lo, date_1904)?;
            let (y2, m2, d2) = excel_serial_to_ymd(hi, date_1904)?;
            let actual = hi - lo;
            if y1 == y2 {
                let denom = if is_gregorian_leap(y1) { 366.0 } else { 365.0 };
                actual / denom
            } else if y2 == y1 + 1 && (m2 < m1 || (m2 == m1 && d2 <= d1)) {
                let has_leap_day = (is_gregorian_leap(y1) && m1 <= 2)
                    || (is_gregorian_leap(y2) && (m2 > 2 || (m2 == 2 && d2 == 29)));
                actual / (if has_leap_day { 366.0 } else { 365.0 })
            } else {
                let mut total_days_in_years = 0.0;
                for y in y1..=y2 {
                    total_days_in_years += if is_gregorian_leap(y) { 366.0 } else { 365.0 };
                }
                let avg = total_days_in_years / ((y2 - y1 + 1) as f64);
                actual / avg
            }
        }
        2 => (hi - lo) / 360.0,
        3 => (hi - lo) / 365.0,
        4 => fn_days360(lo, hi, true, date_1904)?.abs() / 360.0,
        _ => return Err(CalcError::Num),
    };
    Ok(normalize_excel_f64(res))
}

pub fn fn_date_with_system(
    y_f: f64,
    m_f: f64,
    d_f: f64,
    sys: DateSystem,
) -> Result<f64, CalcError> {
    if !y_f.is_finite() || !m_f.is_finite() || !d_f.is_finite() {
        return Err(CalcError::Num);
    }
    if sys != DateSystem::Proleptic1900 {
        let yt = y_f.trunc();
        let mt = m_f.trunc();
        if !(0.0..10000.0).contains(&yt) || mt <= -32768.0 || mt >= 32767.0 {
            return Err(CalcError::Num);
        }
        let y = yt as i32;
        let m = mt as i32;
        let d = d_f.trunc().clamp(-32768.0, 32767.0) as i32;
        return ymd_to_serial_with_system(y, m, d, sys);
    }
    let y = y_f.trunc() as i32;
    let m = m_f.trunc() as i32;
    let d = d_f.trunc() as i32;
    ymd_to_serial_with_system(y, m, d, sys)
}
