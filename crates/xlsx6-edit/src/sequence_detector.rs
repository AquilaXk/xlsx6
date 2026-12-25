use xlsx6_grid::{
    civil_to_unix_days, is_date_or_time_builtin_id, lookup_builtin_num_fmt_id,
    serial_to_ymd_with_system, ymd_to_serial_with_system, CellValue, DateSystem,
};

/// Fill-series extrapolation mode used by `WorkbookEngine::autofill_range`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillSeriesMode {
    Auto,
    CopyCells,
    LinearTrend,
    GrowthTrend,
    DateDay,
    DateWeekday,
    DateMonth,
    DateYear,
}

/// Value and optional number format of one seed cell inspected by the sequence detector.
#[derive(Debug, Clone, PartialEq)]
pub struct SeedSample {
    pub value: CellValue,
    pub num_fmt: Option<String>,
}

const CYCLIC_LISTS: &[&[&str]] = &[
    &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    &[
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    &[
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    &[
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    &["Q1", "Q2", "Q3", "Q4"],
    &["1st Quarter", "2nd Quarter", "3rd Quarter", "4th Quarter"],
    &["월", "화", "수", "목", "금", "토", "일"],
    &[
        "월요일",
        "화요일",
        "수요일",
        "목요일",
        "금요일",
        "토요일",
        "일요일",
    ],
    &[
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    &["1분기", "2분기", "3분기", "4분기"],
    &["第1四半期", "第2四半期", "第3四半期", "第4四半期"],
    &["Lun", "Mar", "Mer", "Jeu", "Ven", "Sam", "Dim"],
    &["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
];

fn match_case_style(template: &str, target: &str) -> String {
    let alpha_chars: Vec<char> = template.chars().filter(|c| c.is_alphabetic()).collect();
    if !alpha_chars.is_empty() && alpha_chars.iter().all(|c| c.is_uppercase()) {
        target.to_uppercase()
    } else if !alpha_chars.is_empty() && alpha_chars.iter().all(|c| c.is_lowercase()) {
        target.to_lowercase()
    } else {
        target.to_owned()
    }
}

fn find_cyclic_match(s: &str) -> Option<(&'static [&'static str], usize)> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    for &list in CYCLIC_LISTS {
        for (idx, &entry) in list.iter().enumerate() {
            if trimmed.eq_ignore_ascii_case(entry) || trimmed == entry {
                return Some((list, idx));
            }
        }
    }
    None
}

fn parse_prefix_number_suffix(s: &str) -> Option<(String, i64, usize, String)> {
    let bytes = s.as_bytes();
    let mut end_digit = None;
    for i in (0..bytes.len()).rev() {
        if bytes[i].is_ascii_digit() {
            end_digit = Some(i);
            break;
        }
    }
    let hi = end_digit?;
    let mut lo = hi;
    while lo > 0 && bytes[lo - 1].is_ascii_digit() {
        lo -= 1;
    }
    let width = hi - lo + 1;
    let num_val = s[lo..=hi].parse::<i64>().ok()?;
    let prefix = s[..lo].to_owned();
    let suffix = s[hi + 1..].to_owned();
    Some((prefix, num_val, width, suffix))
}

/// Returns `true` if a spreadsheet number format string represents a date or time format.
pub fn is_date_formatted_code(code_opt: Option<&str>) -> bool {
    let code = match code_opt {
        Some(c) => c.trim(),
        None => return false,
    };
    if let Some(bid) = lookup_builtin_num_fmt_id(code) {
        if is_date_or_time_builtin_id(bid) {
            return true;
        }
    }
    let lower = code.to_ascii_lowercase();
    (lower.contains('y') && (lower.contains('m') || lower.contains('d')))
        || (lower.contains('d') && lower.contains('m'))
}

fn is_end_of_month(y: i32, m: u32, d: u32) -> bool {
    let max_d = days_in_month(y, m);
    d == max_d
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
            if leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn advance_months_serial(
    base_serial: f64,
    delta_months: i32,
    preserve_eom: bool,
    ds: DateSystem,
) -> f64 {
    let frac = base_serial - base_serial.floor();
    let (y, m, d) = match serial_to_ymd_with_system(base_serial.floor(), ds) {
        Ok(v) => v,
        Err(_) => return base_serial + (delta_months as f64) * 30.0,
    };
    let total_m = (y * 12 + (m as i32 - 1)) + delta_months;
    let ny = total_m.div_euclid(12);
    let nm = (total_m.rem_euclid(12) + 1) as u32;
    let max_nd = days_in_month(ny, nm);
    let nd = if preserve_eom { max_nd } else { d.min(max_nd) };
    ymd_to_serial_with_system(ny, nm as i32, nd as i32, ds).unwrap_or(base_serial) + frac
}

fn advance_weekdays_serial(base_serial: f64, step_weekdays: i64, ds: DateSystem) -> f64 {
    let frac = base_serial - base_serial.floor();
    let mut cur = base_serial.floor();
    let dir = if step_weekdays >= 0 { 1.0 } else { -1.0 };
    let mut rem = step_weekdays.unsigned_abs();
    while rem > 0 {
        cur += dir;
        if let Ok((y, m, d)) = serial_to_ymd_with_system(cur, ds) {
            let u = civil_to_unix_days(y, m as i32, d as i32);
            let dow_mon0 = (u + 3).rem_euclid(7);
            if dow_mon0 < 5 {
                rem -= 1;
            }
        } else {
            rem -= 1;
        }
    }
    cur + frac
}

/// Computes Ordinary Least Squares (`OLS`) linear fit `y = intercept + slope * x` over `(x_i, y_i)`.
pub fn ols_linear_fit(points: &[(f64, f64)]) -> (f64, f64) {
    if points.is_empty() {
        return (0.0, 0.0);
    }
    if points.len() == 1 {
        return (points[0].1, 0.0);
    }
    let n = points.len() as f64;
    let sum_x: f64 = points.iter().map(|p| p.0).sum();
    let sum_y: f64 = points.iter().map(|p| p.1).sum();
    let mean_x = sum_x / n;
    let mean_y = sum_y / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for &(x, y) in points {
        let dx = x - mean_x;
        num += dx * (y - mean_y);
        den += dx * dx;
    }
    let slope = if den.abs() < 1e-12 { 0.0 } else { num / den };
    let intercept = mean_y - slope * mean_x;
    (intercept, slope)
}

/// Generates `target_count` auto-filled values in `forward` (`true` = Down/Right, `false` = Up/Left) order.
pub fn generate_autofill_values(
    seeds: &[SeedSample],
    target_count: usize,
    forward: bool,
    mode: FillSeriesMode,
    ds: DateSystem,
) -> Vec<(CellValue, usize)> {
    if seeds.is_empty() || target_count == 0 {
        return Vec::new();
    }
    let m = seeds.len();

    if mode == FillSeriesMode::CopyCells {
        let mut out = Vec::with_capacity(target_count);
        for k in 0..target_count {
            let src_idx = if forward { k % m } else { (m - 1) - (k % m) };
            out.push((seeds[src_idx].value.clone(), src_idx));
        }
        return out;
    }

    let all_numbers = seeds
        .iter()
        .all(|s| matches!(s.value, CellValue::Number(n) if n.is_finite()));

    if all_numbers {
        let nums: Vec<f64> = seeds
            .iter()
            .map(|s| match s.value {
                CellValue::Number(n) => n,
                _ => 0.0,
            })
            .collect();
        let any_date_fmt = seeds
            .iter()
            .any(|s| is_date_formatted_code(s.num_fmt.as_deref()));

        if matches!(
            mode,
            FillSeriesMode::DateDay
                | FillSeriesMode::DateWeekday
                | FillSeriesMode::DateMonth
                | FillSeriesMode::DateYear
        ) || (mode == FillSeriesMode::Auto && any_date_fmt)
        {
            return generate_date_series(&nums, target_count, forward, mode, ds);
        }

        if mode == FillSeriesMode::GrowthTrend && nums.iter().all(|&v| v > 0.0) {
            let log_pts: Vec<(f64, f64)> = nums
                .iter()
                .enumerate()
                .map(|(i, &v)| (i as f64, v.ln()))
                .collect();
            let (ln_a, ln_b) = ols_linear_fit(&log_pts);
            let mut out = Vec::with_capacity(target_count);
            for k in 0..target_count {
                let x = if forward {
                    (m + k) as f64
                } else {
                    -((k + 1) as f64)
                };
                let src_idx = if forward { k % m } else { (m - 1) - (k % m) };
                out.push((CellValue::Number((ln_a + ln_b * x).exp()), src_idx));
            }
            return out;
        }

        if m == 1 {
            let step = if mode == FillSeriesMode::LinearTrend {
                1.0
            } else {
                0.0
            };
            let mut out = Vec::with_capacity(target_count);
            for k in 0..target_count {
                let delta = ((k + 1) as f64) * step * (if forward { 1.0 } else { -1.0 });
                out.push((CellValue::Number(nums[0] + delta), 0));
            }
            return out;
        }

        let pts: Vec<(f64, f64)> = nums
            .iter()
            .enumerate()
            .map(|(i, &v)| (i as f64, v))
            .collect();
        let (intercept, slope) = ols_linear_fit(&pts);
        let mut out = Vec::with_capacity(target_count);
        for k in 0..target_count {
            let x = if forward {
                (m + k) as f64
            } else {
                -((k + 1) as f64)
            };
            let val = intercept + slope * x;
            let snapped = if (val - val.round()).abs() < 1e-11 {
                val.round()
            } else {
                val
            };
            let src_idx = if forward { k % m } else { (m - 1) - (k % m) };
            out.push((CellValue::Number(snapped), src_idx));
        }
        return out;
    }

    // Text cyclical lists (Mon..Sun, Jan..Dec, Q1..Q4, Korean/Japanese/French/German weekdays & quarters)
    let first_text = match &seeds[0].value {
        CellValue::Text(s) => Some(s.as_str()),
        _ => None,
    };
    if let Some(ft) = first_text {
        if let Some((list, idx0)) = find_cyclic_match(ft) {
            let step: isize = if m >= 2 {
                if let CellValue::Text(ref s1) = seeds[1].value {
                    if let Some((list1, idx1)) = find_cyclic_match(s1) {
                        if std::ptr::eq(list, list1) {
                            (idx1 as isize) - (idx0 as isize)
                        } else {
                            1
                        }
                    } else {
                        1
                    }
                } else {
                    1
                }
            } else {
                1
            };
            let all_in_list = seeds.iter().enumerate().all(|(i, sd)| match &sd.value {
                CellValue::Text(t) => find_cyclic_match(t)
                    .map(|(l, ix)| {
                        std::ptr::eq(l, list)
                            && ix
                                == ((idx0 as isize) + (i as isize) * step)
                                    .rem_euclid(list.len() as isize)
                                    as usize
                    })
                    .unwrap_or(false),
                _ => false,
            });
            if all_in_list {
                let mut out = Vec::with_capacity(target_count);
                for k in 0..target_count {
                    let pos = if forward {
                        (idx0 as isize) + ((m + k) as isize) * step
                    } else {
                        (idx0 as isize) - ((k + 1) as isize) * step
                    };
                    let wrapped = pos.rem_euclid(list.len() as isize) as usize;
                    let src_idx = if forward { k % m } else { (m - 1) - (k % m) };
                    let tmpl = match &seeds[src_idx].value {
                        CellValue::Text(t) => t.as_str(),
                        _ => ft,
                    };
                    out.push((
                        CellValue::Text(match_case_style(tmpl, list[wrapped])),
                        src_idx,
                    ));
                }
                return out;
            }
        }

        // Alphanumeric prefix + zero-padded integer + suffix pattern ("Item 01", "Item 02" -> "Item 03")
        if let Some((p0, n0, w0, s0)) = parse_prefix_number_suffix(ft) {
            let mut step_int = 1i64;
            let mut pattern_matches = true;
            if m >= 2 {
                if let CellValue::Text(ref t1) = seeds[1].value {
                    if let Some((p1, n1, _, s1)) = parse_prefix_number_suffix(t1) {
                        if p1 == p0 && s1 == s0 {
                            step_int = n1 - n0;
                        } else {
                            pattern_matches = false;
                        }
                    } else {
                        pattern_matches = false;
                    }
                } else {
                    pattern_matches = false;
                }
                for (i, sd) in seeds.iter().enumerate().skip(2) {
                    if let CellValue::Text(ref ti) = sd.value {
                        if let Some((pi, ni, _, si)) = parse_prefix_number_suffix(ti) {
                            if pi != p0 || si != s0 || ni != n0 + (i as i64) * step_int {
                                pattern_matches = false;
                                break;
                            }
                        } else {
                            pattern_matches = false;
                            break;
                        }
                    } else {
                        pattern_matches = false;
                        break;
                    }
                }
            }
            if pattern_matches {
                let mut out = Vec::with_capacity(target_count);
                for k in 0..target_count {
                    let next_n = if forward {
                        n0 + ((m + k) as i64) * step_int
                    } else {
                        n0 - ((k + 1) as i64) * step_int
                    };
                    let formatted_num = if next_n >= 0 {
                        format!("{:0width$}", next_n, width = w0)
                    } else {
                        format!("{}", next_n)
                    };
                    let src_idx = if forward { k % m } else { (m - 1) - (k % m) };
                    out.push((
                        CellValue::Text(format!("{}{}{}", p0, formatted_num, s0)),
                        src_idx,
                    ));
                }
                return out;
            }
        }
    }

    // Fallback: tile/cycle seed values cleanly
    let mut out = Vec::with_capacity(target_count);
    for k in 0..target_count {
        let src_idx = if forward { k % m } else { (m - 1) - (k % m) };
        out.push((seeds[src_idx].value.clone(), src_idx));
    }
    out
}

fn generate_date_series(
    nums: &[f64],
    target_count: usize,
    forward: bool,
    mode: FillSeriesMode,
    ds: DateSystem,
) -> Vec<(CellValue, usize)> {
    let m = nums.len();
    let mut inferred_mode = mode;
    let mut month_step = 1i32;
    let mut preserve_eom = false;

    if inferred_mode == FillSeriesMode::Auto {
        if m == 1 {
            inferred_mode = FillSeriesMode::DateDay;
        } else if let (Ok((y0, m0, d0)), Ok((y1, m1, d1))) = (
            serial_to_ymd_with_system(nums[0].floor(), ds),
            serial_to_ymd_with_system(nums[1].floor(), ds),
        ) {
            let dm = (y1 - y0) * 12 + (m1 as i32 - m0 as i32);
            if dm != 0 && (d0 == d1 || (is_end_of_month(y0, m0, d0) && is_end_of_month(y1, m1, d1)))
            {
                inferred_mode = FillSeriesMode::DateMonth;
                month_step = dm;
                preserve_eom = is_end_of_month(y0, m0, d0) && is_end_of_month(y1, m1, d1);
            } else {
                inferred_mode = FillSeriesMode::DateDay;
            }
        } else {
            inferred_mode = FillSeriesMode::DateDay;
        }
    } else if inferred_mode == FillSeriesMode::DateYear {
        inferred_mode = FillSeriesMode::DateMonth;
        month_step = 12;
    } else if inferred_mode == FillSeriesMode::DateMonth {
        if let Ok((y0, m0, d0)) = serial_to_ymd_with_system(nums[0].floor(), ds) {
            preserve_eom = is_end_of_month(y0, m0, d0);
        }
    }

    let day_step = if m >= 2 { nums[1] - nums[0] } else { 1.0 };
    let mut out = Vec::with_capacity(target_count);
    for k in 0..target_count {
        let src_idx = if forward { k % m } else { (m - 1) - (k % m) };
        let val = match inferred_mode {
            FillSeriesMode::DateMonth => {
                let steps = if forward {
                    (m + k) as i32
                } else {
                    -((k + 1) as i32)
                };
                advance_months_serial(nums[0], steps * month_step, preserve_eom, ds)
            }
            FillSeriesMode::DateWeekday => {
                let anchor = if forward { nums[m - 1] } else { nums[0] };
                let steps = if forward {
                    (k + 1) as i64
                } else {
                    -((k + 1) as i64)
                };
                advance_weekdays_serial(anchor, steps, ds)
            }
            _ => {
                let x = if forward {
                    (m + k) as f64
                } else {
                    -((k + 1) as f64)
                };
                nums[0] + x * day_step
            }
        };
        out.push((CellValue::Number(val), src_idx));
    }
    out
}
