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
        CellValue::Bool(b) => {
            let b_txt = if *b { "TRUE" } else { "FALSE" };
            let sections = split_format_sections(fmt);
            if sections.len() >= 4 {
                return apply_text_section(sections[3], b_txt);
            }
            Ok(b_txt.to_owned())
        }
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

fn extract_section_condition(sec: &str) -> Option<(String, f64)> {
    let chars: Vec<char> = sec.chars().collect();
    let mut i = 0usize;
    let mut in_quote = false;
    while i < chars.len() {
        if chars[i] == '\\' && !in_quote {
            i += 2;
            continue;
        }
        if chars[i] == '"' {
            in_quote = !in_quote;
            i += 1;
            continue;
        }
        if chars[i] == '[' && !in_quote {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inside: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let t = inside.trim();
                let ops = ["<=", ">=", "<>", "<", ">", "="];
                for op in ops {
                    if let Some(rest) = t.strip_prefix(op) {
                        if let Ok(rhs) = rest.trim().parse::<f64>() {
                            return Some((op.to_owned(), rhs));
                        }
                    }
                }
                i += rel_end + 2;
                continue;
            }
        }
        i += 1;
    }
    None
}

fn eval_section_condition(n: f64, op: &str, rhs: f64) -> bool {
    match op {
        "<" => n < rhs,
        "<=" => n <= rhs,
        ">" => n > rhs,
        ">=" => n >= rhs,
        "=" => (n - rhs).abs() == 0.0,
        "<>" => (n - rhs).abs() != 0.0,
        _ => false,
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
    let num_secs = sections.len().min(3);
    let has_any_cond = sections[..num_secs]
        .iter()
        .any(|s| extract_section_condition(s).is_some());

    let (chosen_raw, explicit_neg_sec) = if has_any_cond {
        let mut matched: Option<(&str, bool)> = None;
        for (idx, sec) in sections[..num_secs].iter().enumerate() {
            if let Some((op, rhs)) = extract_section_condition(sec) {
                if eval_section_condition(n, &op, rhs) {
                    let suppress_neg = idx == 1 || matches!(op.as_str(), "<" | "<=") && rhs <= 0.0;
                    matched = Some((*sec, suppress_neg));
                    break;
                }
            } else {
                let suppress_neg = idx == 1 && num_secs >= 2;
                matched = Some((*sec, suppress_neg));
                break;
            }
        }
        match matched {
            Some(m) => m,
            None => return Ok(format_general_excel(n)),
        }
    } else if n < 0.0 && sections.len() >= 2 {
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
    let has_elapsed_h = lower.contains("[h]") || lower.contains("[hh]");
    let has_elapsed_m = lower.contains("[m]") || lower.contains("[mm]");
    let has_elapsed_s = lower.contains("[s]") || lower.contains("[ss]");
    let scale_i = 10i64.pow(subsec_digits as u32);
    let total_elapsed_ticks = (abs_n * 86_400.0 * (scale_i as f64) + 0.5).floor() as i64;
    let total_elapsed_secs = total_elapsed_ticks / scale_i;

    let chars: Vec<char> = sec.chars().collect();
    let mut out = String::with_capacity(sec.len() + 16);
    if n < 0.0 && date_1904 {
        out.push('-');
    }
    let mut i = 0usize;
    let mut prev_was_hour = false;
    let mut prev_was_sec = false;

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
                    match tl.as_str() {
                        "h" => {
                            let _ = write!(out, "{}", total_elapsed_secs / 3600);
                            prev_was_hour = true;
                            prev_was_sec = false;
                        }
                        "hh" => {
                            let _ = write!(out, "{:02}", total_elapsed_secs / 3600);
                            prev_was_hour = true;
                            prev_was_sec = false;
                        }
                        "m" => {
                            let _ = write!(out, "{}", total_elapsed_secs / 60);
                            prev_was_hour = false;
                            prev_was_sec = false;
                        }
                        "mm" => {
                            let _ = write!(out, "{:02}", total_elapsed_secs / 60);
                            prev_was_hour = false;
                            prev_was_sec = false;
                        }
                        "s" => {
                            let _ = write!(out, "{}", total_elapsed_secs);
                            prev_was_hour = false;
                            prev_was_sec = true;
                        }
                        "ss" => {
                            let _ = write!(out, "{:02}", total_elapsed_secs);
                            prev_was_hour = false;
                            prev_was_sec = true;
                        }
                        _ => {}
                    }
                    i += end + 2;
                    if prev_was_sec && i + 1 < chars.len() && chars[i] == '.' && chars[i + 1] == '0'
                    {
                        out.push('.');
                        i += 1;
                        let mut zlen = 0usize;
                        while i + zlen < chars.len() && chars[i + zlen] == '0' {
                            zlen += 1;
                        }
                        let _ = write!(out, "{:0width$}", subsec_val, width = zlen);
                        i += zlen;
                    }
                } else {
                    out.push('[');
                    i += 1;
                }
            }
            'a' | 'A' => {
                let rem: String = chars[i..].iter().take(5).collect();
                if rem.eq_ignore_ascii_case("am/pm") {
                    let tag = if hh < 12 { "AM" } else { "PM" };
                    out.push_str(tag);
                    i += 5;
                    prev_was_hour = false;
                    prev_was_sec = false;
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
                    prev_was_sec = false;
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
                prev_was_sec = false;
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
                prev_was_sec = false;
                i += len;
            }
            'h' | 'H' => {
                let mut len = 0usize;
                while i + len < chars.len() && chars[i + len].eq_ignore_ascii_case(&'h') {
                    len += 1;
                }
                let h_disp: i64 = if has_elapsed_h {
                    total_elapsed_secs / 3600
                } else if has_ampm {
                    let h12 = hh % 12;
                    if h12 == 0 {
                        12
                    } else {
                        h12 as i64
                    }
                } else {
                    hh as i64
                };
                if len == 1 {
                    let _ = write!(out, "{}", h_disp);
                } else {
                    let _ = write!(out, "{:02}", h_disp);
                }
                prev_was_hour = true;
                prev_was_sec = false;
                i += len;
            }
            's' | 'S' => {
                let mut len = 0usize;
                while i + len < chars.len() && chars[i + len].eq_ignore_ascii_case(&'s') {
                    len += 1;
                }
                let s_disp: i64 = if has_elapsed_s {
                    total_elapsed_secs
                } else {
                    ss as i64
                };
                if len == 1 {
                    let _ = write!(out, "{}", s_disp);
                } else {
                    let _ = write!(out, "{:02}", s_disp);
                }
                prev_was_hour = false;
                prev_was_sec = true;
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
                if len <= 2
                    && (prev_was_hour
                        || prev_was_sec
                        || next_is_sec
                        || has_elapsed_h
                        || has_elapsed_m)
                {
                    let m_disp: i64 = if has_elapsed_m {
                        total_elapsed_secs / 60
                    } else {
                        mm as i64
                    };
                    if len == 1 {
                        let _ = write!(out, "{}", m_disp);
                    } else {
                        let _ = write!(out, "{:02}", m_disp);
                    }
                    prev_was_hour = false;
                    prev_was_sec = false;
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
    ExpMarker(char, char),
}

fn format_numeric_section(
    raw_n: f64,
    sec: &str,
    explicit_neg_sec: bool,
) -> Result<String, CalcError> {
    let chars: Vec<char> = sec.chars().collect();
    let mut pct_cnt = 0i32;
    let mut sci_marker_idx: Option<usize> = None;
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
            'e' | 'E'
                if sci_marker_idx.is_none()
                    && i + 1 < chars.len()
                    && (chars[i + 1] == '+' || chars[i + 1] == '-') =>
            {
                if pending_commas_after_slot > 0 && !has_dot {
                    trailing_scale_commas += pending_commas_after_slot;
                    pending_commas_after_slot = 0;
                }
                sci_marker_idx = Some(toks.len());
                toks.push(NumTok::ExpMarker(ch, chars[i + 1]));
                i += 2;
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
    if sci_marker_idx.is_none() {
        if pct_cnt > 0 {
            work *= 100.0f64.powi(pct_cnt);
        }
        if trailing_scale_commas > 0 {
            work /= 1000.0f64.powi(trailing_scale_commas);
        }
    }

    if let Some(m_idx) = sci_marker_idx {
        let (exp_ch, sign_ch) = match toks[m_idx] {
            NumTok::ExpMarker(e, s) => (e, s),
            _ => ('E', '+'),
        };
        let mant_toks = &toks[..m_idx];
        let exp_toks = &toks[m_idx + 1..];

        let dot_pos = mant_toks
            .iter()
            .position(|t| matches!(t, NumTok::DecimalPoint));
        let (m_int_toks, m_dec_toks) = match dot_pos {
            Some(d) => (&mant_toks[..d], &mant_toks[d + 1..]),
            None => (mant_toks, &[][..]),
        };
        let m_int_slots: Vec<char> = m_int_toks
            .iter()
            .filter_map(|t| match t {
                NumTok::Slot(c) => Some(*c),
                _ => None,
            })
            .collect();
        let m_dec_slots: Vec<char> = m_dec_toks
            .iter()
            .filter_map(|t| match t {
                NumTok::Slot(c) => Some(*c),
                _ => None,
            })
            .collect();
        let exp_slots: Vec<char> = exp_toks
            .iter()
            .filter_map(|t| match t {
                NumTok::Slot(c) => Some(*c),
                _ => None,
            })
            .collect();

        let stride = m_int_slots.len().max(1) as i32;
        let dec_len = m_dec_slots.len();
        let neg = work < 0.0;
        let mag = work.abs();
        let (mant, exp_val) = if mag == 0.0 {
            (0.0, 0i32)
        } else {
            let top_e = mag.log10().floor() as i32;
            let e_raw = if stride == 1 {
                top_e
            } else {
                top_e.div_euclid(stride) * stride
            };
            let mut m = mag / 10.0f64.powi(e_raw);
            let m_round = round_half_away(m, dec_len as i32);
            if m_round >= 10.0f64.powi(stride) {
                m = m_round / 10.0f64.powi(stride);
                (m, e_raw + stride)
            } else {
                (m_round, e_raw)
            }
        };

        let (raw_int_d, raw_dec_d) = round_half_away_digits(mant.abs(), dec_len);
        let sig_int = raw_int_d.trim_start_matches('0');
        let n_m_int = m_int_slots.len();
        let mut int_out = vec![String::new(); n_m_int];
        if n_m_int > 0 {
            let sc: Vec<char> = if sig_int.is_empty() {
                vec!['0'; n_m_int]
            } else {
                sig_int.chars().collect()
            };
            if sc.len() > n_m_int {
                let ov = sc.len() - n_m_int;
                int_out[0] = sc[..=ov].iter().collect();
                for k in 1..n_m_int {
                    int_out[k] = sc[ov + k].to_string();
                }
            } else {
                let pad = n_m_int - sc.len();
                for k in 0..pad {
                    match m_int_slots[k] {
                        '0' => int_out[k] = "0".to_owned(),
                        '?' => int_out[k] = " ".to_owned(),
                        _ => {}
                    }
                }
                for (off, &ch) in sc.iter().enumerate() {
                    int_out[pad + off] = ch.to_string();
                }
            }
            if int_comma_between_slots {
                let grouped = group_int_slot_outputs(&int_out);
                for item in int_out.iter_mut() {
                    item.clear();
                }
                int_out[n_m_int - 1] = grouped;
            }
        }

        let mut s = String::new();
        if neg && mag != 0.0 {
            s.push('-');
        }
        let mut ic = 0usize;
        for t in m_int_toks {
            match t {
                NumTok::Lit(l) => s.push_str(l),
                NumTok::Slot(_) => {
                    s.push_str(&int_out[ic]);
                    ic += 1;
                }
                _ => {}
            }
        }
        if dot_pos.is_some() {
            let dec_chars: Vec<char> = raw_dec_d.chars().collect();
            let mut last_keep = 0usize;
            let mut last_sig_dec = 0usize;
            for (idx, &slot) in m_dec_slots.iter().enumerate() {
                let dch = dec_chars.get(idx).copied().unwrap_or('0');
                if slot == '0' || slot == '?' || dch != '0' {
                    last_keep = idx + 1;
                }
                if slot == '0' || dch != '0' {
                    last_sig_dec = idx + 1;
                }
            }
            s.push('.');
            let mut dc = 0usize;
            for t in m_dec_toks {
                match t {
                    NumTok::Lit(l) => s.push_str(l),
                    NumTok::Slot(sc) => {
                        if dc < last_keep {
                            let dch = dec_chars.get(dc).copied().unwrap_or('0');
                            if dch == '0' && *sc == '?' && dc >= last_sig_dec {
                                s.push(' ');
                            } else {
                                s.push(dch);
                            }
                        }
                        dc += 1;
                    }
                    _ => {}
                }
            }
        }

        s.push(exp_ch);
        let exp_sign: Option<char> = if exp_val < 0 {
            Some('-')
        } else if sign_ch == '+' {
            Some('+')
        } else {
            None
        };
        let exp_digits: Vec<char> = exp_val.abs().to_string().chars().collect();
        let n_e = exp_slots.len();
        let mut e_out = vec![String::new(); n_e];
        if n_e > 0 {
            if exp_digits.len() > n_e {
                let ov = exp_digits.len() - n_e;
                e_out[0] = exp_digits[..=ov].iter().collect();
                for k in 1..n_e {
                    e_out[k] = exp_digits[ov + k].to_string();
                }
            } else {
                let pad = n_e - exp_digits.len();
                for k in 0..pad {
                    match exp_slots[k] {
                        '0' => e_out[k] = "0".to_owned(),
                        '?' => e_out[k] = " ".to_owned(),
                        _ => {}
                    }
                }
                for (off, &ch) in exp_digits.iter().enumerate() {
                    e_out[pad + off] = ch.to_string();
                }
            }
        }
        let mut ec = 0usize;
        let mut sign_emitted = false;
        for t in exp_toks {
            match t {
                NumTok::Lit(l) => s.push_str(l),
                NumTok::Slot(_) => {
                    if !sign_emitted {
                        if let Some(sc) = exp_sign {
                            s.push(sc);
                        }
                        sign_emitted = true;
                    }
                    s.push_str(&e_out[ec]);
                    ec += 1;
                }
                _ => {}
            }
        }
        if !sign_emitted {
            if let Some(sc) = exp_sign {
                s.push(sc);
            }
        }
        return Ok(s);
    }

    // Fraction format support when an unquoted `/` separates numerator slots from denominator slots/digits
    if let Some(slash_idx) = toks
        .iter()
        .position(|t| matches!(t, NumTok::Lit(l) if l == "/"))
    {
        let left_toks = &toks[..slash_idx];
        let right_toks = &toks[slash_idx + 1..];
        let has_left_slot = left_toks.iter().any(|t| matches!(t, NumTok::Slot(_)));
        let right_has_slot = right_toks.iter().any(|t| matches!(t, NumTok::Slot(_)));
        let fixed_den: Option<u64> = if !right_has_slot {
            let digits: String = right_toks
                .iter()
                .filter_map(|t| match t {
                    NumTok::Lit(l) if l.chars().all(|c| c.is_ascii_digit()) => Some(l.as_str()),
                    _ => None,
                })
                .collect();
            digits.parse::<u64>().ok().filter(|&d| d > 0)
        } else {
            None
        };
        if has_left_slot && (right_has_slot || fixed_den.is_some()) {
            return Ok(format_fraction_toks(work, left_toks, right_toks, fixed_den));
        }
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
            let grouped = group_int_slot_outputs(&slot_outputs);
            for item in slot_outputs.iter_mut() {
                item.clear();
            }
            slot_outputs[n_int_slots - 1] = grouped;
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
            NumTok::DecimalPoint | NumTok::ExpMarker(_, _) => {}
        }
    }
    if n_int_slots == 0 && !significant_int.is_empty() {
        out.push_str(significant_int);
    }

    if dot_idx.is_some() {
        out.push('.');
        let dec_chars: Vec<char> = raw_dec_digits.chars().collect();
        let mut last_keep = 0usize;
        for (idx, &slot) in dec_slots.iter().enumerate() {
            let dch = dec_chars.get(idx).copied().unwrap_or('0');
            if slot == '0' || slot == '?' || dch != '0' {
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
                NumTok::DecimalPoint | NumTok::ExpMarker(_, _) => {}
            }
        }
    }

    Ok(out)
}

fn format_fraction_toks(
    work: f64,
    left_toks: &[NumTok],
    right_toks: &[NumTok],
    fixed_den: Option<u64>,
) -> String {
    // Split left_toks into optional integer-part tokens and numerator tokens
    // A break occurs at the last non-slot separator between two slot groups.
    let slot_positions: Vec<usize> = left_toks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| matches!(t, NumTok::Slot(_)).then_some(i))
        .collect();
    let mut split_at: Option<usize> = None;
    for w in slot_positions.windows(2) {
        if w[1] > w[0] + 1 {
            // Separator literal(s) exist between slot w[0] and slot w[1]
            split_at = Some(w[0] + 1);
        }
    }
    let (int_toks, sep_toks, num_toks) = if let Some(sp) = split_at {
        let num_start = slot_positions
            .iter()
            .copied()
            .find(|&p| p >= sp)
            .unwrap_or(sp);
        (
            &left_toks[..sp],
            &left_toks[sp..num_start],
            &left_toks[num_start..],
        )
    } else {
        (&[][..], &[][..], left_toks)
    };

    let int_slots: Vec<char> = int_toks
        .iter()
        .filter_map(|t| match t {
            NumTok::Slot(c) => Some(*c),
            _ => None,
        })
        .collect();
    let num_slots: Vec<char> = num_toks
        .iter()
        .filter_map(|t| match t {
            NumTok::Slot(c) => Some(*c),
            _ => None,
        })
        .collect();
    let den_slots: Vec<char> = right_toks
        .iter()
        .filter_map(|t| match t {
            NumTok::Slot(c) => Some(*c),
            _ => None,
        })
        .collect();

    let has_int = !int_slots.is_empty();
    let max_den = match fixed_den {
        Some(d) => d.max(1),
        None => 10u64
            .pow(den_slots.len().min(6) as u32)
            .saturating_sub(1)
            .max(1),
    };
    let neg = work < 0.0;
    let mag = work.abs();
    let (mut whole, frac) = if has_int {
        let w = mag.floor() as u64;
        (w, (mag - (w as f64)).max(0.0))
    } else {
        (0u64, mag)
    };
    let (mut num, den) = match fixed_den {
        Some(d) => ((frac * (d as f64)).round() as u64, d),
        None => xlsx6_grid::formatter::fractions::best_rational_approx(frac, max_den),
    };
    if has_int && num >= den {
        whole += num / den;
        num %= den;
    }

    let fill_slots = |val: u64, slots: &[char], left_align_q: bool| -> Vec<String> {
        let mut out = vec![String::new(); slots.len()];
        if slots.is_empty() {
            return out;
        }
        let digs: Vec<char> = if val == 0 && slots.iter().all(|&s| s == '#') {
            Vec::new()
        } else {
            val.to_string().chars().collect()
        };
        if digs.len() > slots.len() {
            let ov = digs.len() - slots.len();
            out[0] = digs[..=ov].iter().collect();
            for k in 1..slots.len() {
                out[k] = digs[ov + k].to_string();
            }
        } else if left_align_q {
            for (k, &ch) in digs.iter().enumerate() {
                out[k] = ch.to_string();
            }
            for k in digs.len()..slots.len() {
                match slots[k] {
                    '0' => out[k] = "0".to_owned(),
                    '?' => out[k] = " ".to_owned(),
                    _ => {}
                }
            }
        } else {
            let pad = slots.len() - digs.len();
            for k in 0..pad {
                match slots[k] {
                    '0' => out[k] = "0".to_owned(),
                    '?' => out[k] = " ".to_owned(),
                    _ => {}
                }
            }
            for (off, &ch) in digs.iter().enumerate() {
                out[pad + off] = ch.to_string();
            }
        }
        out
    };

    let mut out = String::new();
    if neg && (whole > 0 || num > 0) {
        out.push('-');
    }
    if has_int {
        let hide_frac = num == 0 && !num_slots.contains(&'0');
        let hide_int = whole == 0
            && ((num > 0 && int_slots.iter().all(|&s| s != '0'))
                || (num == 0 && !hide_frac && int_slots.iter().all(|&s| s == '#')));
        let int_filled = if hide_int {
            int_slots
                .iter()
                .map(|&s| {
                    if s == '?' {
                        " ".to_owned()
                    } else {
                        String::new()
                    }
                })
                .collect()
        } else if whole == 0 && num == 0 && int_slots.iter().all(|&s| s == '#') {
            let mut v = vec![String::new(); int_slots.len()];
            if let Some(last) = v.last_mut() {
                *last = "0".to_owned();
            }
            v
        } else {
            fill_slots(whole, &int_slots, false)
        };
        let mut ic = 0usize;
        for t in int_toks {
            match t {
                NumTok::Lit(l) => out.push_str(l),
                NumTok::Slot(_) => {
                    out.push_str(&int_filled[ic]);
                    ic += 1;
                }
                _ => {}
            }
        }
        let blank_q =
            int_slots.contains(&'?') || num_slots.contains(&'?') || den_slots.contains(&'?');
        for t in sep_toks {
            if let NumTok::Lit(l) = t {
                if hide_int {
                    if int_slots.contains(&'?') || num_slots.contains(&'?') {
                        for _ in l.chars() {
                            out.push(' ');
                        }
                    }
                } else if hide_frac {
                    if blank_q {
                        for _ in l.chars() {
                            out.push(' ');
                        }
                    }
                } else {
                    out.push_str(l);
                }
            }
        }
        if hide_frac {
            let last_den_idx = if fixed_den.is_some() {
                right_toks
                    .iter()
                    .rposition(|t| matches!(t, NumTok::Lit(l) if !l.is_empty() && l.chars().all(|c| c.is_ascii_digit())))
            } else {
                right_toks
                    .iter()
                    .rposition(|t| matches!(t, NumTok::Slot(_)))
            };
            let den_end = last_den_idx.map(|i| i + 1).unwrap_or(0);
            if blank_q {
                let mut hidden_w = 1usize; // '/'
                for t in num_toks {
                    match t {
                        NumTok::Slot(_) => hidden_w += 1,
                        NumTok::Lit(l) => hidden_w += l.chars().count(),
                        _ => {}
                    }
                }
                for t in &right_toks[..den_end] {
                    match t {
                        NumTok::Slot(_) => hidden_w += 1,
                        NumTok::Lit(l) => hidden_w += l.chars().count(),
                        _ => {}
                    }
                }
                for _ in 0..hidden_w {
                    out.push(' ');
                }
            }
            for t in &right_toks[den_end..] {
                if let NumTok::Lit(l) = t {
                    out.push_str(l);
                }
            }
            return out;
        }
    }

    let num_filled = if !has_int && num == 0 && num_slots.iter().all(|&s| s == '#') {
        let mut v = vec![String::new(); num_slots.len()];
        if let Some(last) = v.last_mut() {
            *last = "0".to_owned();
        }
        v
    } else {
        fill_slots(num, &num_slots, false)
    };
    let mut nc = 0usize;
    for t in num_toks {
        match t {
            NumTok::Lit(l) => out.push_str(l),
            NumTok::Slot(_) => {
                out.push_str(&num_filled[nc]);
                nc += 1;
            }
            _ => {}
        }
    }
    out.push('/');
    if fixed_den.is_some() {
        for t in right_toks {
            if let NumTok::Lit(l) = t {
                out.push_str(l);
            }
        }
    } else {
        let den_left_align = !den_slots.contains(&'0');
        let den_filled = fill_slots(den, &den_slots, den_left_align);
        let mut dc = 0usize;
        for t in right_toks {
            match t {
                NumTok::Lit(l) => out.push_str(l),
                NumTok::Slot(_) => {
                    out.push_str(&den_filled[dc]);
                    dc += 1;
                }
                _ => {}
            }
        }
    }
    out
}

fn group_int_slot_outputs(slots: &[String]) -> String {
    let combined = slots.concat();
    let bytes = combined.as_bytes();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 3);
    let mut saw_space = false;
    let mut saw_digit = false;
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            if saw_digit {
                out.push(',');
            } else if saw_space {
                out.push(' ');
            }
        }
        if b == b' ' {
            saw_space = true;
        } else {
            saw_digit = true;
        }
        out.push(b as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_scientific_zero_and_fraction_edge_cases_match_spec() {
        assert_eq!(
            fn_text_format(&CellValue::Number(0.0), "|####.####|e-|#|", false).expect("sci zero"),
            "|0000.|e|0|"
        );
        assert_eq!(
            fn_text_format(&CellValue::Number(0.0), "|????.????|e+|?|", false).expect("sci q"),
            "|0000.    |e|+0|"
        );
        assert_eq!(
            fn_text_format(&CellValue::Number(0.0), "|#\\:#=/=#|", false).expect("frac hide"),
            "|0|"
        );
        assert_eq!(
            fn_text_format(&CellValue::Number(0.0), "|#\\:#=/=?|", false).expect("frac blank"),
            "|0      |"
        );
        assert_eq!(
            fn_text_format(&CellValue::Number(23.75), "|#\\:? ?0#/000", false).expect("frac den0"),
            "|2:3  03/004"
        );
        assert_eq!(
            fn_text_format(&CellValue::Number(0.0), "|#_#/#|", false).expect("pure zero"),
            "|0 /1|"
        );
        assert_eq!(
            fn_text_format(&CellValue::Number(0.75), "|#\\:?=/=#|", false).expect("hide int sep"),
            "| 3=/=4|"
        );
    }
}
