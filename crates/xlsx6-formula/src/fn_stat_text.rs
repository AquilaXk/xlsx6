#![allow(clippy::needless_range_loop)]
use crate::fn_datetime::{excel_serial_to_ymd, serial_weekday_mon0};
use crate::normalize_excel_f64;
use std::fmt::Write;
use xlsx6_grid::{CalcError, CellValue};

pub fn fn_median(mut nums: Vec<f64>) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::Num);
    }
    nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = nums.len() / 2;
    if nums.len() % 2 == 1 {
        Ok(nums[mid])
    } else {
        Ok(normalize_excel_f64((nums[mid - 1] + nums[mid]) * 0.5))
    }
}

pub fn fn_mode_sngl(nums: &[f64]) -> Result<f64, CalcError> {
    if nums.len() < 2 {
        return Err(CalcError::NotAvailable);
    }
    let mut best_val = 0.0f64;
    let mut best_cnt = 1usize;
    for (i, &v) in nums.iter().enumerate() {
        let mut cnt = 1usize;
        for &w in &nums[i + 1..] {
            if (v - w).abs() <= 1e-12 {
                cnt += 1;
            }
        }
        if cnt > best_cnt {
            best_cnt = cnt;
            best_val = v;
        }
    }
    if best_cnt < 2 {
        Err(CalcError::NotAvailable)
    } else {
        Ok(best_val)
    }
}

pub fn fn_kth_order(mut nums: Vec<f64>, k_f: f64, largest: bool) -> Result<f64, CalcError> {
    let n = nums.len();
    if n == 0 || !k_f.is_finite() || k_f < 1.0 || k_f > (n as f64) {
        return Err(CalcError::Num);
    }
    nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if largest {
        let k_ceil = k_f.ceil() as usize;
        Ok(nums[n - k_ceil])
    } else {
        let k_floor = k_f.floor() as usize;
        Ok(nums[k_floor - 1])
    }
}

pub fn fn_percentile(mut nums: Vec<f64>, p: f64, exclusive: bool) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::Num);
    }
    nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = nums.len();
    if exclusive {
        let nf = n as f64;
        let lo_b = 1.0 / (nf + 1.0);
        let hi_b = nf / (nf + 1.0);
        if p < lo_b - 1e-15 || p > hi_b + 1e-15 {
            return Err(CalcError::Num);
        }
        let pos = (p * (nf + 1.0) - 1.0).max(0.0).min((n - 1) as f64);
        let lo = pos.floor() as usize;
        let frac = pos - (lo as f64);
        if lo + 1 >= n {
            Ok(nums[n - 1])
        } else {
            Ok(normalize_excel_f64(
                nums[lo] + frac * (nums[lo + 1] - nums[lo]),
            ))
        }
    } else {
        if !(0.0..=1.0).contains(&p) {
            return Err(CalcError::Num);
        }
        if n == 1 {
            return Ok(nums[0]);
        }
        let pos = p * ((n - 1) as f64);
        let lo = pos.floor() as usize;
        let frac = pos - (lo as f64);
        if lo + 1 >= n {
            Ok(nums[n - 1])
        } else {
            Ok(normalize_excel_f64(
                nums[lo] + frac * (nums[lo + 1] - nums[lo]),
            ))
        }
    }
}

pub fn fn_variance(nums: &[f64], sample: bool) -> Result<f64, CalcError> {
    let n = nums.len();
    if (sample && n < 2) || (!sample && n == 0) {
        return Err(CalcError::DivZero);
    }
    let mean = nums.iter().sum::<f64>() / (n as f64);
    let ss: f64 = nums.iter().map(|&x| (x - mean) * (x - mean)).sum();
    let denom = if sample { (n - 1) as f64 } else { n as f64 };
    let v = ss / denom;
    if !v.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(v))
}

pub fn fn_covariance(xs: &[f64], ys: &[f64], sample: bool) -> Result<f64, CalcError> {
    if xs.len() != ys.len() {
        return Err(CalcError::NotAvailable);
    }
    let n = xs.len();
    if (sample && n < 2) || (!sample && n == 0) {
        return Err(CalcError::DivZero);
    }
    let mx = xs.iter().sum::<f64>() / (n as f64);
    let my = ys.iter().sum::<f64>() / (n as f64);
    let cov: f64 = xs
        .iter()
        .zip(ys.iter())
        .map(|(&x, &y)| (x - mx) * (y - my))
        .sum();
    let denom = if sample { (n - 1) as f64 } else { n as f64 };
    Ok(normalize_excel_f64(cov / denom))
}

pub fn fn_linear_fit(ys: &[f64], xs: &[f64]) -> Result<(f64, f64, f64), CalcError> {
    if ys.len() != xs.len() || ys.is_empty() {
        return Err(CalcError::NotAvailable);
    }
    if ys.len() < 2 {
        return Err(CalcError::DivZero);
    }
    let n = xs.len() as f64;
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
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
    if sxx == 0.0 {
        return Err(CalcError::DivZero);
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let r = if syy == 0.0 {
        return Err(CalcError::DivZero);
    } else {
        sxy / (sxx * syy).sqrt()
    };
    Ok((
        normalize_excel_f64(slope),
        normalize_excel_f64(intercept),
        normalize_excel_f64(r),
    ))
}

pub fn excel_wildcard_match(pattern: &str, text: &str) -> bool {
    let p_chars: Vec<char> = pattern.to_lowercase().chars().collect();
    let t_chars: Vec<char> = text.to_lowercase().chars().collect();
    wildcard_rec(&p_chars, 0, &t_chars, 0)
}

fn wildcard_rec(p: &[char], start_pi: usize, t: &[char], start_ti: usize) -> bool {
    // Iterative O(N + M) two-pointer matcher with '~' escape handling (zero recursion, immune to ReDoS).
    let mut pi = start_pi;
    let mut ti = start_ti;
    let mut star_next_pi: Option<usize> = None;
    let mut star_match_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() {
            match p[pi] {
                '~' => {
                    let (lit, step) = if pi + 1 < p.len() {
                        (p[pi + 1], 2)
                    } else {
                        ('~', 1)
                    };
                    if t[ti] == lit {
                        pi += step;
                        ti += 1;
                        continue;
                    }
                }
                '?' => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                '*' => {
                    while pi < p.len() && p[pi] == '*' {
                        pi += 1;
                    }
                    if pi == p.len() {
                        return true;
                    }
                    star_next_pi = Some(pi);
                    star_match_ti = ti;
                    continue;
                }
                ch if t[ti] == ch => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                _ => {}
            }
        }
        if let Some(saved_pi) = star_next_pi {
            star_match_ti += 1;
            ti = star_match_ti;
            pi = saved_pi;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn fn_find_or_search(
    needle: &str,
    haystack: &str,
    start_num: usize,
    case_insensitive_wild: bool,
) -> Result<f64, CalcError> {
    if start_num == 0 {
        return Err(CalcError::Value);
    }
    let h_chars: Vec<char> = haystack.chars().collect();
    if case_insensitive_wild {
        if start_num > h_chars.len() {
            return Err(CalcError::Value);
        }
    } else if start_num > h_chars.len() + 1 {
        return Err(CalcError::Value);
    }
    if needle.is_empty() {
        return Ok(start_num as f64);
    }
    if !case_insensitive_wild {
        let n_chars: Vec<char> = needle.chars().collect();
        if n_chars.len() + (start_num - 1) > h_chars.len() {
            return Err(CalcError::Value);
        }
        for i in (start_num - 1)..=(h_chars.len() - n_chars.len()) {
            if h_chars[i..i + n_chars.len()] == n_chars[..] {
                return Ok((i + 1) as f64);
            }
        }
        Err(CalcError::Value)
    } else {
        let mut tildes = 0usize;
        for ch in needle.chars().rev() {
            if ch == '~' {
                tildes += 1;
            } else {
                break;
            }
        }
        let clean_needle = if (tildes & 1) == 1 {
            &needle[..needle.len() - 1]
        } else {
            needle
        };
        if clean_needle.is_empty() {
            return Ok(start_num as f64);
        }
        let pat_str = format!("{}*", clean_needle);
        for i in (start_num - 1)..=h_chars.len() {
            let tail: String = h_chars[i..].iter().collect();
            if excel_wildcard_match(&pat_str, &tail) {
                return Ok((i + 1) as f64);
            }
        }
        Err(CalcError::Value)
    }
}

pub fn fn_numbervalue(text: &str, dec_sep: char, grp_sep: char) -> Result<f64, CalcError> {
    if dec_sep == grp_sep {
        return Err(CalcError::Value);
    }
    let mut t: String = text
        .chars()
        .filter(|c| !matches!(*c, ' ' | '\t' | '\n' | '\r'))
        .collect();
    if t.is_empty() {
        return Ok(0.0);
    }
    let mut pct_count = 0i32;
    while t.ends_with('%') {
        pct_count += 1;
        t.pop();
    }
    if t.is_empty() && pct_count > 0 {
        return Ok(0.0);
    }
    let mut cleaned = String::with_capacity(t.len());
    let mut seen_dec = false;
    for ch in t.chars() {
        if ch == dec_sep {
            if seen_dec {
                return Err(CalcError::Value);
            }
            seen_dec = true;
            cleaned.push('.');
        } else if ch == grp_sep {
            if seen_dec {
                return Err(CalcError::Value);
            }
        } else {
            cleaned.push(ch);
        }
    }
    if cleaned.eq_ignore_ascii_case("inf")
        || cleaned.eq_ignore_ascii_case("+inf")
        || cleaned.eq_ignore_ascii_case("-inf")
        || cleaned.eq_ignore_ascii_case("infinity")
        || cleaned.eq_ignore_ascii_case("nan")
    {
        return Err(CalcError::Value);
    }
    let mut val: f64 = cleaned.parse().map_err(|_| CalcError::Value)?;
    if !val.is_finite() {
        return Err(CalcError::Value);
    }
    if pct_count > 0 {
        val /= 100f64.powi(pct_count);
    }
    Ok(normalize_excel_f64(val))
}

pub fn fn_encode_url(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{:02X}", b);
        }
    }
    out
}

pub fn fn_text_format(val: &CellValue, fmt: &str, date_1904: bool) -> Result<String, CalcError> {
    let sys = if date_1904 {
        xlsx6_grid::DateSystem::Excel1904
    } else {
        xlsx6_grid::DateSystem::Excel1900
    };
    fn_text_format_sys(val, fmt, sys)
}

pub fn fn_text_format_sys(
    val: &CellValue,
    fmt: &str,
    sys: xlsx6_grid::DateSystem,
) -> Result<String, CalcError> {
    match val {
        CellValue::Error(e) => Err(*e),
        CellValue::Text(s) => {
            if fmt == "@" || fmt.is_empty() || fmt.eq_ignore_ascii_case("General") {
                return Ok(s.clone());
            }
            let sections = split_format_sections(fmt);
            if sections.len() >= 4 {
                return apply_text_section(sections[3], s);
            }
            if let Ok(n) = s.trim().parse::<f64>() {
                if n.is_finite() {
                    return format_number_mask_sys(n, fmt, sys);
                }
            }
            Ok(s.clone())
        }
        CellValue::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_owned()),
        CellValue::Blank => format_number_mask_sys(0.0, fmt, sys),
        CellValue::Number(n) => format_number_mask_sys(*n, fmt, sys),
    }
}

fn split_format_sections(raw_fmt: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = raw_fmt.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut in_quote = false;
    let mut in_bracket = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && !in_quote {
            i += 2;
            continue;
        }
        if b == b'"' && !in_bracket {
            in_quote = !in_quote;
        } else if b == b'[' && !in_quote {
            in_bracket = true;
        } else if b == b']' && !in_quote {
            in_bracket = false;
        } else if b == b';' && !in_quote && !in_bracket {
            out.push(&raw_fmt[start..i]);
            start = i + 1;
        }
        i += 1;
    }
    out.push(&raw_fmt[start..]);
    out
}

fn apply_text_section(sec: &str, text: &str) -> Result<String, CalcError> {
    let cleaned = strip_conditions_and_colors(sec);
    let chars: Vec<char> = cleaned.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    out.push(chars[i]);
                    i += 1;
                }
                i += 1;
            }
            '\\' => {
                if i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                }
                i += 2;
            }
            '_' => {
                out.push(' ');
                i += 2;
            }
            '*' => {
                i += 2;
            }
            '@' => {
                out.push_str(text);
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Ok(out)
}

fn strip_conditions_and_colors(sec: &str) -> String {
    let chars: Vec<char> = sec.chars().collect();
    let mut out = String::with_capacity(sec.len());
    let mut i = 0usize;
    let mut in_quote = false;
    while i < chars.len() {
        if chars[i] == '\\' && !in_quote {
            out.push(chars[i]);
            if i + 1 < chars.len() {
                out.push(chars[i + 1]);
            }
            i += 2;
            continue;
        }
        if chars[i] == '"' {
            in_quote = !in_quote;
            out.push('"');
            i += 1;
            continue;
        }
        if chars[i] == '[' && !in_quote {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inside: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let il = inside.trim().to_ascii_lowercase();
                if matches!(il.as_str(), "h" | "hh" | "m" | "mm" | "s" | "ss") {
                    out.push('[');
                    out.push_str(&inside);
                    out.push(']');
                }
                i += rel_end + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn format_general_excel(n: f64) -> String {
    if n == 0.0 {
        return "0".to_owned();
    }
    let abs_n = n.abs();
    let fixed_too_wide = if abs_n < 1e-4 {
        let sci15 = format!("{:.14e}", abs_n);
        let p: Vec<&str> = sci15.split('e').collect();
        if p.len() == 2 {
            let e: i32 = p[1].parse().unwrap_or(0);
            let sig = p[0].replace('.', "");
            let sig_t = sig.trim_end_matches('0');
            e < 0 && ((-e - 1) as usize) + sig_t.len() > 9
        } else {
            false
        }
    } else {
        false
    };
    if !(1e-9..1e11).contains(&abs_n) || fixed_too_wide {
        let s = format!("{:.5E}", n);
        if let Some(e_pos) = s.find('E') {
            let mant = s[..e_pos].trim_end_matches('0').trim_end_matches('.');
            let exp_val: i32 = s[e_pos + 1..].parse().unwrap_or(0);
            let sign = if exp_val >= 0 { '+' } else { '-' };
            return format!("{}E{}{:02}", mant, sign, exp_val.abs());
        }
        return s;
    }
    if n.fract() == 0.0 {
        return format!("{}", n as i64);
    }
    let int_digits = if abs_n < 1.0 {
        0usize
    } else {
        (abs_n.log10().floor() as usize) + 1
    };
    let dec_places = if abs_n < 1.0 {
        9usize
    } else {
        10usize.saturating_sub(int_digits)
    };
    let rounded = round_half_away(n, dec_places as i32);
    let s = format!("{:.*}", dec_places, rounded);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

fn round_half_away(val: f64, decimals: i32) -> f64 {
    if val == 0.0 || !val.is_finite() {
        return val;
    }
    let sign = if val < 0.0 { -1.0 } else { 1.0 };
    let mag = val.abs();
    if decimals >= 0 {
        let scale = 10.0f64.powi(decimals);
        let scaled = mag * scale;
        let snapped = if ((scaled + 0.5) - (scaled + 0.5).round()).abs() <= 1e-11 * scaled.max(1.0)
        {
            (scaled + 0.5).round()
        } else {
            (scaled + 0.5).floor()
        };
        sign * (snapped / scale)
    } else {
        let scale = 10.0f64.powi(-decimals);
        let scaled = mag / scale;
        sign * ((scaled + 0.5).floor() * scale)
    }
}

fn round_half_away_digits(mag_in: f64, decimals: usize) -> (String, String) {
    if !mag_in.is_finite() || mag_in == 0.0 {
        return ("0".to_owned(), "0".repeat(decimals));
    }
    let sci = format!("{:.14e}", mag_in.abs());
    let parts: Vec<&str> = sci.split('e').collect();
    if parts.len() == 2 {
        if let Ok(exp) = parts[1].parse::<i32>() {
            let raw_digits: Vec<u8> = parts[0]
                .bytes()
                .filter(|b| b.is_ascii_digit())
                .map(|b| b - b'0')
                .collect();
            // Value is d0.d1..d14 * 10^exp; shifted by `decimals` places -> 10^(exp + decimals)
            let shift = exp + (decimals as i32);
            if shift < -1 {
                return ("0".to_owned(), "0".repeat(decimals));
            }
            let int_len = (shift + 1) as usize;
            let mut digs: Vec<u8> = Vec::with_capacity(int_len + 2);
            for idx in 0..int_len {
                digs.push(raw_digits.get(idx).copied().unwrap_or(0));
            }
            let next_d = if shift == -1 {
                raw_digits.first().copied().unwrap_or(0)
            } else {
                raw_digits.get(int_len).copied().unwrap_or(0)
            };
            if next_d >= 5 {
                let mut carry = 1u8;
                for d in digs.iter_mut().rev() {
                    let s = *d + carry;
                    if s >= 10 {
                        *d = s - 10;
                        carry = 1;
                    } else {
                        *d = s;
                        carry = 0;
                        break;
                    }
                }
                if carry > 0 {
                    digs.insert(0, 1);
                }
            }
            let mut full: String = digs.into_iter().map(|d| (b'0' + d) as char).collect();
            if full.is_empty() {
                full.push('0');
            }
            if decimals == 0 {
                let trimmed = full.trim_start_matches('0');
                return (
                    if trimmed.is_empty() {
                        "0".to_owned()
                    } else {
                        trimmed.to_owned()
                    },
                    String::new(),
                );
            }
            if full.len() <= decimals {
                let pad = "0".repeat(decimals - full.len());
                return ("0".to_owned(), format!("{}{}", pad, full));
            } else {
                let split = full.len() - decimals;
                let ip = full[..split].trim_start_matches('0');
                let ip_s = if ip.is_empty() {
                    "0".to_owned()
                } else {
                    ip.to_owned()
                };
                return (ip_s, full[split..].to_owned());
            }
        }
    }
    let full = format!("{:.0}", mag_in.abs());
    if decimals == 0 {
        return (full, String::new());
    }
    if full.len() <= decimals {
        let pad = "0".repeat(decimals - full.len());
        ("0".to_owned(), format!("{}{}", pad, full))
    } else {
        let split = full.len() - decimals;
        (full[..split].to_owned(), full[split..].to_owned())
    }
}

fn format_number_mask_sys(
    n: f64,
    raw_fmt: &str,
    sys: xlsx6_grid::DateSystem,
) -> Result<String, CalcError> {
    if raw_fmt.is_empty() {
        return Ok(String::new());
    }
    let sections = split_format_sections(raw_fmt);
    let (chosen_raw, explicit_neg_sec) = if n < 0.0 && sections.len() >= 2 {
        (sections[1], true)
    } else if n == 0.0 && sections.len() >= 3 {
        (sections[2], false)
    } else {
        (sections[0], false)
    };
    let chosen = strip_conditions_and_colors(chosen_raw);
    if chosen.trim().eq_ignore_ascii_case("general") {
        let v = if explicit_neg_sec { n.abs() } else { n };
        return Ok(format_general_excel(v));
    }

    let (has_date_tok, has_num_tok) = classify_mask_tokens(&chosen);
    if has_date_tok && has_num_tok {
        return Err(CalcError::Value);
    }
    if has_date_tok {
        return format_datetime_mask_sys(n, &chosen, sys);
    }
    format_numeric_section(n, &chosen, explicit_neg_sec)
}

fn classify_mask_tokens(sec: &str) -> (bool, bool) {
    let chars: Vec<char> = sec.chars().collect();
    let mut has_date = false;
    let mut has_num = false;
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    i += 1;
                }
                i += 1;
            }
            '\\' | '_' | '*' => {
                i += 2;
            }
            '[' => {
                if let Some(end) = chars[i + 1..].iter().position(|&c| c == ']') {
                    has_date = true;
                    i += end + 2;
                } else {
                    i += 1;
                }
            }
            'e' | 'E' => {
                if i + 1 < chars.len() && (chars[i + 1] == '+' || chars[i + 1] == '-') {
                    has_num = true;
                    i += 2;
                } else {
                    has_date = true;
                    i += 1;
                }
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                has_date = true;
                i += 1;
            }
            '0' => {
                if has_date && i > 0 && (chars[i - 1] == '.' || chars[i - 1] == '0') {
                    i += 1;
                } else {
                    has_num = true;
                    i += 1;
                }
            }
            '#' | '?' => {
                has_num = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    (has_date, has_num)
}

fn format_datetime_mask_sys(
    n: f64,
    sec: &str,
    sys: xlsx6_grid::DateSystem,
) -> Result<String, CalcError> {
    let date_1904 = matches!(sys, xlsx6_grid::DateSystem::Excel1904);
    let is_proleptic = matches!(sys, xlsx6_grid::DateSystem::Proleptic1900);
    if n < 0.0 && !date_1904 && !is_proleptic {
        return Err(CalcError::Value);
    }
    let mut subsec_digits = 0usize;
    if let Some(p) = sec.find(".0") {
        for b in sec[p + 1..].bytes() {
            if b == b'0' {
                subsec_digits += 1;
            } else {
                break;
            }
        }
    }
    let scale_sub = 10f64.powi(subsec_digits as i32);
    let abs_n = (n.abs() * 86_400.0 * scale_sub + 0.5).floor() / (86_400.0 * scale_sub);
    let (y, m, d, hh, mm, ss, subsec_val, w_mon0) = if is_proleptic && n < 0.0 {
        let (y0, m0, d0) =
            xlsx6_grid::serial_to_ymd_with_system(n, sys).map_err(|_| CalcError::Value)?;
        let frac = (n - n.floor()).abs();
        let total_ticks = (frac * 86_400.0 * scale_sub + 0.5).floor() as i64;
        let scale_i = 10i64.pow(subsec_digits as u32);
        let sec_whole = (total_ticks / scale_i) % 86_400;
        let sub_v = total_ticks % scale_i;
        let w_m0 = ((n.floor() as i64 - 2).rem_euclid(7)) as usize;
        (
            y0,
            m0,
            d0,
            (sec_whole / 3600) as u32,
            ((sec_whole % 3600) / 60) as u32,
            (sec_whole % 60) as u32,
            sub_v,
            w_m0,
        )
    } else {
        let (y0, m0, d0) = excel_serial_to_ymd(abs_n, date_1904).map_err(|_| CalcError::Value)?;
        let total_ticks = ((abs_n - abs_n.floor()) * 86_400.0 * scale_sub + 0.5).floor() as i64;
        let scale_i = 10i64.pow(subsec_digits as u32);
        let sec_whole = (total_ticks / scale_i) % 86_400;
        let sub_v = total_ticks % scale_i;
        let w_m0 = serial_weekday_mon0(abs_n, date_1904).map_err(|_| CalcError::Value)? as usize;
        (
            y0,
            m0,
            d0,
            (sec_whole / 3600) as u32,
            ((sec_whole % 3600) / 60) as u32,
            (sec_whole % 60) as u32,
            sub_v,
            w_m0,
        )
    };

    const MONTH_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MONTH_LONG: [&str; 12] = [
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
    ];
    const DAY_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const DAY_LONG: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];

    let lower = sec.to_ascii_lowercase();
    let has_ampm = lower.contains("am/pm") || lower.contains("a/p");

    let chars: Vec<char> = sec.chars().collect();
    let mut out = String::with_capacity(sec.len() + 16);
    if n < 0.0 && date_1904 {
        out.push('-');
    }
    let mut i = 0usize;
    let mut prev_was_hour = false;

    while i < chars.len() {
        let ch = chars[i];
        match ch {
            '"' => {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    out.push(chars[i]);
                    i += 1;
                }
                i += 1;
            }
            '\\' => {
                if i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                }
                i += 2;
            }
            '_' => {
                out.push(' ');
                i += 2;
            }
            '*' => {
                i += 2;
            }
            '[' => {
                if let Some(end) = chars[i + 1..].iter().position(|&c| c == ']') {
                    let tok: String = chars[i + 1..i + 1 + end].iter().collect();
                    let tl = tok.trim().to_ascii_lowercase();
                    let total_secs = (abs_n * 86_400.0).round() as i64;
                    match tl.as_str() {
                        "h" => {
                            let _ = write!(out, "{}", total_secs / 3600);
                            prev_was_hour = true;
                        }
                        "hh" => {
                            let _ = write!(out, "{:02}", total_secs / 3600);
                            prev_was_hour = true;
                        }
                        "m" => {
                            let _ = write!(out, "{}", total_secs / 60);
                            prev_was_hour = false;
                        }
                        "mm" => {
                            let _ = write!(out, "{:02}", total_secs / 60);
                            prev_was_hour = false;
                        }
                        "s" => {
                            let _ = write!(out, "{}", total_secs);
                            prev_was_hour = false;
                        }
                        "ss" => {
                            let _ = write!(out, "{:02}", total_secs);
                            prev_was_hour = false;
                        }
                        _ => {}
                    }
                    i += end + 2;
                } else {
                    out.push('[');
                    i += 1;
                }
            }
            'a' | 'A' => {
                let rem: String = chars[i..].iter().take(5).collect();
                if rem.eq_ignore_ascii_case("am/pm") {
                    let is_upper = chars[i].is_ascii_uppercase();
                    let tag = if hh < 12 {
                        if is_upper {
                            "AM"
                        } else {
                            "am"
                        }
                    } else if is_upper {
                        "PM"
                    } else {
                        "pm"
                    };
                    out.push_str(tag);
                    i += 5;
                    prev_was_hour = false;
                } else if rem
                    .chars()
                    .take(3)
                    .collect::<String>()
                    .eq_ignore_ascii_case("a/p")
                {
                    let is_upper = chars[i].is_ascii_uppercase();
                    let tag = if hh < 12 {
                        if is_upper {
                            "A"
                        } else {
                            "a"
                        }
                    } else if is_upper {
                        "P"
                    } else {
                        "p"
                    };
                    out.push_str(tag);
                    i += 3;
                    prev_was_hour = false;
                } else {
                    out.push(ch);
                    i += 1;
                }
            }
            'y' | 'Y' | 'e' | 'E' => {
                let low_c = ch.to_ascii_lowercase();
                let mut len = 0usize;
                while i + len < chars.len() && chars[i + len].to_ascii_lowercase() == low_c {
                    len += 1;
                }
                if low_c == 'e' || len >= 3 {
                    let _ = write!(out, "{:04}", y);
                } else {
                    let _ = write!(out, "{:02}", y % 100);
                }
                prev_was_hour = false;
                i += len;
            }
            'd' | 'D' => {
                let mut len = 0usize;
                while i + len < chars.len() && chars[i + len].eq_ignore_ascii_case(&'d') {
                    len += 1;
                }
                match len {
                    1 => {
                        let _ = write!(out, "{}", d);
                    }
                    2 => {
                        let _ = write!(out, "{:02}", d);
                    }
                    3 => out.push_str(DAY_SHORT[w_mon0]),
                    _ => out.push_str(DAY_LONG[w_mon0]),
                }
                prev_was_hour = false;
                i += len;
            }
            'h' | 'H' => {
                let mut len = 0usize;
                while i + len < chars.len() && chars[i + len].eq_ignore_ascii_case(&'h') {
                    len += 1;
                }
                let h_disp = if has_ampm {
                    let h12 = hh % 12;
                    if h12 == 0 {
                        12
                    } else {
                        h12
                    }
                } else {
                    hh
                };
                if len == 1 {
                    let _ = write!(out, "{}", h_disp);
                } else {
                    let _ = write!(out, "{:02}", h_disp);
                }
                prev_was_hour = true;
                i += len;
            }
            's' | 'S' => {
                let mut len = 0usize;
                while i + len < chars.len() && chars[i + len].eq_ignore_ascii_case(&'s') {
                    len += 1;
                }
                if len == 1 {
                    let _ = write!(out, "{}", ss);
                } else {
                    let _ = write!(out, "{:02}", ss);
                }
                prev_was_hour = false;
                i += len;
                if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1] == '0' {
                    out.push('.');
                    i += 1;
                    let mut zlen = 0usize;
                    while i + zlen < chars.len() && chars[i + zlen] == '0' {
                        zlen += 1;
                    }
                    let _ = write!(out, "{:0width$}", subsec_val, width = zlen);
                    i += zlen;
                }
            }
            'm' | 'M' => {
                let mut len = 0usize;
                while i + len < chars.len() && chars[i + len].eq_ignore_ascii_case(&'m') {
                    len += 1;
                }
                let mut next_is_sec = false;
                let mut k = i + len;
                while k < chars.len() && (chars[k] == ':' || chars[k] == ' ') {
                    k += 1;
                }
                if k < chars.len() && chars[k].eq_ignore_ascii_case(&'s') {
                    next_is_sec = true;
                }
                if len <= 2 && (prev_was_hour || next_is_sec) {
                    if len == 1 {
                        let _ = write!(out, "{}", mm);
                    } else {
                        let _ = write!(out, "{:02}", mm);
                    }
                    prev_was_hour = false;
                } else {
                    let m_idx = (m.saturating_sub(1) as usize).min(11);
                    match len {
                        1 => {
                            let _ = write!(out, "{}", m);
                        }
                        2 => {
                            let _ = write!(out, "{:02}", m);
                        }
                        3 => out.push_str(MONTH_SHORT[m_idx]),
                        4 => out.push_str(MONTH_LONG[m_idx]),
                        _ => out.push(MONTH_LONG[m_idx].chars().next().unwrap_or('J')),
                    }
                    prev_was_hour = false;
                }
                i += len;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum NumTok {
    Lit(String),
    Slot(char),
    DecimalPoint,
}

fn format_numeric_section(
    raw_n: f64,
    sec: &str,
    explicit_neg_sec: bool,
) -> Result<String, CalcError> {
    let chars: Vec<char> = sec.chars().collect();
    let mut pct_cnt = 0i32;
    let mut sci_pos: Option<(usize, char, usize)> = None;
    let mut toks: Vec<NumTok> = Vec::new();
    let mut has_dot = false;
    let mut int_comma_between_slots = false;
    let mut trailing_scale_commas = 0i32;

    let mut i = 0usize;
    let mut seen_slot = false;
    let mut pending_commas_after_slot = 0i32;

    while i < chars.len() {
        let ch = chars[i];
        match ch {
            '"' => {
                if pending_commas_after_slot > 0 && !has_dot {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                i += 1;
                let mut lit = String::new();
                while i < chars.len() && chars[i] != '"' {
                    lit.push(chars[i]);
                    i += 1;
                }
                i += 1;
                toks.push(NumTok::Lit(lit));
            }
            '\\' => {
                if pending_commas_after_slot > 0 && !has_dot {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                if i + 1 < chars.len() {
                    toks.push(NumTok::Lit(chars[i + 1].to_string()));
                }
                i += 2;
            }
            '_' => {
                if pending_commas_after_slot > 0 && !has_dot {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                toks.push(NumTok::Lit(" ".to_owned()));
                i += 2;
            }
            '*' => {
                i += 2;
            }
            'e' | 'E' if i + 1 < chars.len() && (chars[i + 1] == '+' || chars[i + 1] == '-') => {
                if pending_commas_after_slot > 0 && !has_dot {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                let sign_ch = chars[i + 1];
                i += 2;
                let mut exp_zeros = 0usize;
                while i < chars.len() && (chars[i] == '0' || chars[i] == '#' || chars[i] == '?') {
                    if chars[i] == '0' {
                        exp_zeros += 1;
                    }
                    i += 1;
                }
                sci_pos = Some((toks.len(), sign_ch, exp_zeros.max(1)));
            }
            '0' | '#' | '?' => {
                if pending_commas_after_slot > 0 {
                    if !has_dot {
                        int_comma_between_slots = true;
                    }
                    pending_commas_after_slot = 0;
                }
                seen_slot = true;
                toks.push(NumTok::Slot(ch));
                i += 1;
            }
            '.' if !has_dot => {
                if pending_commas_after_slot > 0 {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                has_dot = true;
                toks.push(NumTok::DecimalPoint);
                i += 1;
            }
            ',' if seen_slot => {
                pending_commas_after_slot += 1;
                i += 1;
            }
            '%' => {
                if pending_commas_after_slot > 0 && !has_dot {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                pct_cnt += 1;
                toks.push(NumTok::Lit("%".to_owned()));
                i += 1;
            }
            other => {
                if pending_commas_after_slot > 0 && !has_dot {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                toks.push(NumTok::Lit(other.to_string()));
                i += 1;
            }
        }
    }
    if pending_commas_after_slot > 0 {
        trailing_scale_commas += pending_commas_after_slot;
    }

    let mut work = if explicit_neg_sec { raw_n.abs() } else { raw_n };
    if pct_cnt > 0 {
        work *= 100.0f64.powi(pct_cnt);
    }
    if trailing_scale_commas > 0 {
        work /= 1000.0f64.powi(trailing_scale_commas);
    }

    if let Some((_pos, sign_ch, exp_zeros)) = sci_pos {
        let mut int_slots = 0usize;
        let mut dec_slots = 0usize;
        let mut after_dot = false;
        for t in &toks {
            match t {
                NumTok::DecimalPoint => after_dot = true,
                NumTok::Slot(_) => {
                    if after_dot {
                        dec_slots += 1;
                    } else {
                        int_slots += 1;
                    }
                }
                _ => {}
            }
        }
        let int_w = int_slots.max(1);
        let neg = work < 0.0;
        let mag = work.abs();
        let (mant, exp_val) = if mag == 0.0 {
            (0.0, 0i32)
        } else {
            let e_raw = mag.log10().floor() as i32 - (int_w as i32 - 1);
            let mut m = mag / 10.0f64.powi(e_raw);
            let m_round = round_half_away(m, dec_slots as i32);
            if m_round >= 10.0f64.powi(int_w as i32) {
                m = m_round / 10.0;
                (m, e_raw + 1)
            } else {
                (m_round, e_raw)
            }
        };
        let exp_str = if exp_val < 0 {
            format!("E-{:0width$}", -exp_val, width = exp_zeros)
        } else if sign_ch == '+' {
            format!("E+{:0width$}", exp_val, width = exp_zeros)
        } else {
            format!("E{:0width$}", exp_val, width = exp_zeros)
        };
        let mut s = String::new();
        if neg {
            s.push('-');
        }
        let _ = write!(s, "{:.*}", dec_slots, mant);
        s.push_str(&exp_str);
        return Ok(s);
    }

    let dot_idx = toks.iter().position(|t| matches!(t, NumTok::DecimalPoint));
    let int_toks = match dot_idx {
        Some(d) => &toks[..d],
        None => &toks[..],
    };
    let dec_toks = match dot_idx {
        Some(d) => &toks[d + 1..],
        None => &[],
    };

    let int_slots: Vec<char> = int_toks
        .iter()
        .filter_map(|t| match t {
            NumTok::Slot(c) => Some(*c),
            _ => None,
        })
        .collect();
    let dec_slots: Vec<char> = dec_toks
        .iter()
        .filter_map(|t| match t {
            NumTok::Slot(c) => Some(*c),
            _ => None,
        })
        .collect();

    if int_slots.is_empty() && dec_slots.is_empty() {
        let mut s = String::new();
        for t in &toks {
            if let NumTok::Lit(l) = t {
                s.push_str(l);
            }
        }
        return Ok(s);
    }

    let neg = work < 0.0;
    let mag = work.abs();
    let (raw_int_digits, raw_dec_digits) = round_half_away_digits(mag, dec_slots.len());
    let all_zero_after_round =
        raw_int_digits.bytes().all(|b| b == b'0') && raw_dec_digits.bytes().all(|b| b == b'0');
    let show_neg = neg && !all_zero_after_round;

    let significant_int = raw_int_digits.trim_start_matches('0');
    let n_int_slots = int_slots.len();

    let mut slot_outputs: Vec<String> = vec![String::new(); n_int_slots];
    if n_int_slots > 0 {
        let sig_chars: Vec<char> = significant_int.chars().collect();
        if sig_chars.len() > n_int_slots {
            let overflow = sig_chars.len() - n_int_slots;
            let first_chunk: String = sig_chars[..=overflow].iter().collect();
            slot_outputs[0] = first_chunk;
            for k in 1..n_int_slots {
                slot_outputs[k] = sig_chars[overflow + k].to_string();
            }
        } else {
            let pad_slots = n_int_slots - sig_chars.len();
            for k in 0..pad_slots {
                match int_slots[k] {
                    '0' => slot_outputs[k] = "0".to_owned(),
                    '?' => slot_outputs[k] = " ".to_owned(),
                    _ => {}
                }
            }
            for (offset, &ch) in sig_chars.iter().enumerate() {
                slot_outputs[pad_slots + offset] = ch.to_string();
            }
        }

        if int_comma_between_slots {
            let combined: String = slot_outputs.concat();
            let trimmed = combined.trim();
            if !trimmed.is_empty() {
                let grouped = add_thousands_commas(trimmed);
                for item in slot_outputs.iter_mut() {
                    item.clear();
                }
                slot_outputs[n_int_slots - 1] = grouped;
            }
        }
    }

    let mut out = String::new();
    if show_neg {
        out.push('-');
    }
    let mut slot_cursor = 0usize;
    for t in int_toks {
        match t {
            NumTok::Lit(l) => out.push_str(l),
            NumTok::Slot(_) => {
                out.push_str(&slot_outputs[slot_cursor]);
                slot_cursor += 1;
            }
            NumTok::DecimalPoint => {}
        }
    }
    if n_int_slots == 0 && !significant_int.is_empty() {
        out.push_str(significant_int);
    }

    if dot_idx.is_some() {
        out.push('.');
        let dec_chars: Vec<char> = raw_dec_digits.chars().collect();
        let mut last_keep = 0usize;
        for idx in 0..dec_slots.len() {
            let dch = dec_chars.get(idx).copied().unwrap_or('0');
            if dec_slots[idx] == '0' || dec_slots[idx] == '?' || dch != '0' {
                last_keep = idx + 1;
            }
        }
        let mut d_cursor = 0usize;
        for t in dec_toks {
            match t {
                NumTok::Lit(l) => out.push_str(l),
                NumTok::Slot(sc) => {
                    if d_cursor < last_keep {
                        let dch = dec_chars.get(d_cursor).copied().unwrap_or('0');
                        if dch == '0' && *sc == '?' && d_cursor + 1 == last_keep {
                            out.push(' ');
                        } else {
                            out.push(dch);
                        }
                    }
                    d_cursor += 1;
                }
                NumTok::DecimalPoint => {}
            }
        }
    }

    Ok(out)
}

fn add_thousands_commas(digits: &str) -> String {
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}
