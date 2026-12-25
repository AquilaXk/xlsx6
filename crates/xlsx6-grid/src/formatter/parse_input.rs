use crate::bitgrid::{CalcError, CellValue};
use crate::date_system::{ymd_to_serial_with_system, DateSystem};
use crate::locale::{CurrencyPlacement, DateOrder, GridLocaleId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParsedInputKind {
    Blank,
    Formula,
    EscapedText,
    PlainText,
    Boolean,
    Error,
    Integer,
    Float,
    GroupedNumber,
    Currency,
    Percentage,
    Scientific,
    Fraction,
    Date,
    Time,
    DateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedUserInput {
    pub kind: ParsedInputKind,
    pub value: CellValue,
    pub raw_formula: Option<String>,
    pub inferred_num_fmt: Option<String>,
}

pub fn parse_formatted_input(
    raw: &str,
    locale: GridLocaleId,
    system: DateSystem,
) -> ParsedUserInput {
    if raw.is_empty() {
        return ParsedUserInput {
            kind: ParsedInputKind::Blank,
            value: CellValue::Blank,
            raw_formula: None,
            inferred_num_fmt: None,
        };
    }

    if let Some(escaped) = raw.strip_prefix('\'') {
        return ParsedUserInput {
            kind: ParsedInputKind::EscapedText,
            value: CellValue::Text(escaped.to_owned()),
            raw_formula: None,
            inferred_num_fmt: None,
        };
    }

    if let Some(expr) = raw.strip_prefix('=') {
        return ParsedUserInput {
            kind: ParsedInputKind::Formula,
            value: CellValue::Blank,
            raw_formula: Some(expr.to_owned()),
            inferred_num_fmt: None,
        };
    }

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedUserInput {
            kind: ParsedInputKind::PlainText,
            value: CellValue::Text(raw.to_owned()),
            raw_formula: None,
            inferred_num_fmt: None,
        };
    }

    if let Some(b) = locale.match_boolean_literal(trimmed) {
        return ParsedUserInput {
            kind: ParsedInputKind::Boolean,
            value: CellValue::Bool(b),
            raw_formula: None,
            inferred_num_fmt: None,
        };
    }

    if let Some(err) = CalcError::from_excel_str(&trimmed.to_ascii_uppercase()) {
        return ParsedUserInput {
            kind: ParsedInputKind::Error,
            value: CellValue::Error(err),
            raw_formula: None,
            inferred_num_fmt: None,
        };
    }

    if let Some(res) = try_parse_percentage(trimmed, locale) {
        return res;
    }

    if let Some(res) = try_parse_currency(trimmed, locale) {
        return res;
    }

    if let Some(res) = try_parse_number_or_scientific(trimmed, locale) {
        return res;
    }

    if let Some(res) = try_parse_mixed_fraction(trimmed) {
        return res;
    }

    if let Some(res) = try_parse_datetime_or_date_or_time(trimmed, locale, system) {
        return res;
    }

    ParsedUserInput {
        kind: ParsedInputKind::PlainText,
        value: CellValue::Text(raw.to_owned()),
        raw_formula: None,
        inferred_num_fmt: None,
    }
}

fn try_parse_percentage(trimmed: &str, locale: GridLocaleId) -> Option<ParsedUserInput> {
    let body = trimmed.strip_suffix('%')?.trim();
    let (num, _, frac_digits) = parse_localized_number(body, locale)?;
    let fmt = if frac_digits > 0 { "0.00%" } else { "0%" };
    Some(ParsedUserInput {
        kind: ParsedInputKind::Percentage,
        value: CellValue::Number(num / 100.0),
        raw_formula: None,
        inferred_num_fmt: Some(fmt.to_owned()),
    })
}

fn try_parse_currency(trimmed: &str, locale: GridLocaleId) -> Option<ParsedUserInput> {
    let mut s = trimmed;
    let mut neg_parens = false;
    if s.starts_with('(') && s.ends_with(')') && s.len() >= 3 {
        neg_parens = true;
        s = s[1..s.len() - 1].trim();
    }

    let mut explicit_sign = 1.0f64;
    if let Some(r) = s.strip_prefix('-') {
        explicit_sign = -1.0;
        s = r.trim();
    } else if let Some(r) = s.strip_prefix('+') {
        s = r.trim();
    }

    let spec = locale.spec();
    let known_symbols = [
        spec.currency_symbol,
        "$",
        "€",
        "£",
        "₩",
        "¥",
        "CHF",
        "USD",
        "EUR",
        "GBP",
        "KRW",
        "JPY",
    ];

    let mut matched_sym: Option<&str> = None;
    let mut num_part: Option<&str> = None;
    let mut sym_is_prefix = matches!(
        spec.currency_placement,
        CurrencyPlacement::PrefixNoSpace | CurrencyPlacement::PrefixWithSpace
    );

    for sym in known_symbols {
        if sym.is_empty() {
            continue;
        }
        if let Some(rest) = s.strip_prefix(sym) {
            matched_sym = Some(sym);
            num_part = Some(rest.trim());
            sym_is_prefix = true;
            break;
        }
        if let Some(rest) = s.strip_suffix(sym) {
            matched_sym = Some(sym);
            num_part = Some(rest.trim());
            sym_is_prefix = false;
            break;
        }
    }

    let sym = matched_sym?;
    let mut rest = num_part?;
    if let Some(r) = rest.strip_prefix('-') {
        explicit_sign *= -1.0;
        rest = r.trim();
    } else if let Some(r) = rest.strip_prefix('+') {
        rest = r.trim();
    }

    let (val_raw, _, frac_digits) = parse_localized_number(rest, locale)?;
    let sign = if neg_parens {
        -explicit_sign.abs()
    } else {
        explicit_sign
    };
    let val = val_raw * sign;

    let dec_part = if frac_digits > 0 { ".00" } else { "" };
    let quoted_sym = if sym == "$" {
        "$".to_owned()
    } else {
        format!("\"{}\"", sym)
    };
    let fmt = if sym_is_prefix {
        if neg_parens {
            format!(
                "{}#,##0{}_);({}#,##0{})",
                quoted_sym, dec_part, quoted_sym, dec_part
            )
        } else {
            format!(
                "{}#,##0{};-{}#,##0{}",
                quoted_sym, dec_part, quoted_sym, dec_part
            )
        }
    } else {
        format!(
            "#,##0{} {};-#,##0{} {}",
            dec_part, quoted_sym, dec_part, quoted_sym
        )
    };

    Some(ParsedUserInput {
        kind: ParsedInputKind::Currency,
        value: CellValue::Number(val),
        raw_formula: None,
        inferred_num_fmt: Some(fmt),
    })
}

fn try_parse_number_or_scientific(trimmed: &str, locale: GridLocaleId) -> Option<ParsedUserInput> {
    let mut s = trimmed;
    let mut neg_parens = false;
    if s.starts_with('(') && s.ends_with(')') && s.len() >= 3 {
        neg_parens = true;
        s = s[1..s.len() - 1].trim();
    }

    if let Some(e_pos) = s.find(['E', 'e']) {
        if e_pos > 0 && e_pos + 1 < s.len() {
            let mant_str = &s[..e_pos];
            let exp_str = &s[e_pos + 1..];
            if let Ok(exp_i) = exp_str.parse::<i32>() {
                if let Some((mant_v, _, _)) = parse_localized_number(mant_str, locale) {
                    let full = format!("{:.15e}", mant_v)
                        .split_once('e')
                        .and_then(|(m, e0)| {
                            e0.parse::<i32>()
                                .ok()
                                .and_then(|b0| format!("{}e{}", m, b0 + exp_i).parse::<f64>().ok())
                        })
                        .unwrap_or_else(|| mant_v * 10f64.powi(exp_i));
                    if full.is_finite() {
                        let signed = if neg_parens { -full.abs() } else { full };
                        return Some(ParsedUserInput {
                            kind: ParsedInputKind::Scientific,
                            value: CellValue::Number(signed),
                            raw_formula: None,
                            inferred_num_fmt: Some("0.00E+00".to_owned()),
                        });
                    }
                }
            }
        }
    }

    if s.len() > 1
        && s.starts_with('0')
        && s.as_bytes()
            .get(1)
            .map(|b| b.is_ascii_digit())
            .unwrap_or(false)
    {
        return None;
    }

    let (mut val, had_grouping, frac_digits) = parse_localized_number(s, locale)?;
    if neg_parens {
        val = -val.abs();
    }
    let (kind, fmt) = if had_grouping || neg_parens {
        let code = if frac_digits > 0 { "#,##0.00" } else { "#,##0" };
        (ParsedInputKind::GroupedNumber, Some(code.to_owned()))
    } else if frac_digits > 0 {
        (ParsedInputKind::Float, None)
    } else {
        (ParsedInputKind::Integer, None)
    };

    Some(ParsedUserInput {
        kind,
        value: CellValue::Number(val),
        raw_formula: None,
        inferred_num_fmt: fmt,
    })
}

fn parse_localized_number(s: &str, locale: GridLocaleId) -> Option<(f64, bool, usize)> {
    let spec = locale.spec();
    let mut work = s.trim();
    if work.is_empty() {
        return None;
    }

    let mut sign = 1.0f64;
    if let Some(r) = work.strip_prefix('-') {
        sign = -1.0;
        work = r;
    } else if let Some(r) = work.strip_prefix('+') {
        work = r;
    }
    if work.is_empty() {
        return None;
    }

    let (int_part, frac_part) = match work.split_once(spec.decimal_sep) {
        Some((i, f)) => {
            if f.contains(spec.decimal_sep) {
                return None;
            }
            (i, Some(f))
        }
        None => (work, None),
    };

    let mut had_grouping = false;
    let mut clean_int = String::with_capacity(int_part.len());

    let is_grp = |c: char| -> bool { c == spec.group_sep || spec.alt_group_sep == Some(c) };

    if int_part.chars().any(is_grp) {
        had_grouping = true;
        let groups: Vec<&str> = int_part.split(is_grp).collect();
        if groups.is_empty() || groups[0].is_empty() || groups[0].len() > 3 {
            return None;
        }
        if !groups[0].chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        clean_int.push_str(groups[0]);
        for g in &groups[1..] {
            if g.len() != 3 || !g.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            clean_int.push_str(g);
        }
    } else {
        if !int_part.is_empty() && !int_part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        clean_int.push_str(int_part);
    }

    let mut frac_digits = 0usize;
    let mut ascii_num = String::with_capacity(clean_int.len() + 16);
    if clean_int.is_empty() {
        if frac_part.map(|f| f.is_empty()).unwrap_or(true) {
            return None;
        }
        ascii_num.push('0');
    } else {
        ascii_num.push_str(&clean_int);
    }

    if let Some(fp) = frac_part {
        if !fp.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        frac_digits = fp.len();
        ascii_num.push('.');
        if fp.is_empty() {
            ascii_num.push('0');
        } else {
            ascii_num.push_str(fp);
        }
    }

    let parsed = ascii_num.parse::<f64>().ok()?;
    if !parsed.is_finite() {
        return None;
    }
    Some((parsed * sign, had_grouping, frac_digits))
}

fn try_parse_mixed_fraction(trimmed: &str) -> Option<ParsedUserInput> {
    let (sign, rest) = if let Some(r) = trimmed.strip_prefix('-') {
        (-1.0, r.trim())
    } else if let Some(r) = trimmed.strip_prefix('+') {
        (1.0, r.trim())
    } else {
        (1.0, trimmed)
    };

    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() != 2 {
        return None;
    }
    let whole = parts[0].parse::<u64>().ok()?;
    let (num_s, den_s) = parts[1].split_once('/')?;
    let num = num_s.parse::<u64>().ok()?;
    let den = den_s.parse::<u64>().ok()?;
    if den == 0 {
        return None;
    }
    let val = sign * ((whole as f64) + (num as f64) / (den as f64));
    let fmt = if den >= 10 { "# ??/??" } else { "# ?/?" };
    Some(ParsedUserInput {
        kind: ParsedInputKind::Fraction,
        value: CellValue::Number(val),
        raw_formula: None,
        inferred_num_fmt: Some(fmt.to_owned()),
    })
}

fn try_parse_datetime_or_date_or_time(
    trimmed: &str,
    locale: GridLocaleId,
    system: DateSystem,
) -> Option<ParsedUserInput> {
    if let Some((time_frac, time_fmt)) = parse_time_only(trimmed, locale) {
        return Some(ParsedUserInput {
            kind: ParsedInputKind::Time,
            value: CellValue::Number(time_frac),
            raw_formula: None,
            inferred_num_fmt: Some(time_fmt),
        });
    }

    if let Some((serial, date_fmt)) = parse_date_only(trimmed, locale, system) {
        return Some(ParsedUserInput {
            kind: ParsedInputKind::Date,
            value: CellValue::Number(serial),
            raw_formula: None,
            inferred_num_fmt: Some(date_fmt),
        });
    }

    if let Some((d_str, t_str)) = split_date_and_time(trimmed) {
        if let (Some((d_ser, _)), Some((t_frac, _))) = (
            parse_date_only(d_str, locale, system),
            parse_time_only(t_str, locale),
        ) {
            return Some(ParsedUserInput {
                kind: ParsedInputKind::DateTime,
                value: CellValue::Number(d_ser + t_frac),
                raw_formula: None,
                inferred_num_fmt: Some(locale.spec().datetime_format.to_owned()),
            });
        }
    }

    None
}

fn split_date_and_time(s: &str) -> Option<(&str, &str)> {
    if let Some((d, t)) = s.split_once('T') {
        if t.contains(':') {
            return Some((d.trim(), t.trim_end_matches('Z').trim()));
        }
    }
    for (idx, ch) in s.char_indices() {
        if ch.is_whitespace() {
            let left = s[..idx].trim();
            let right = s[idx..].trim();
            if !left.is_empty() && right.contains(':') {
                return Some((left, right));
            }
        }
    }
    None
}

fn parse_time_only(s: &str, locale: GridLocaleId) -> Option<(f64, String)> {
    if !s.contains(':') {
        return None;
    }
    let spec = locale.spec();
    let mut body = s.trim();
    let mut is_pm: Option<bool> = None;

    for (marker, pm_flag) in [
        (spec.am_text, false),
        (spec.pm_text, true),
        ("AM", false),
        ("PM", true),
        ("am", false),
        ("pm", true),
        ("a. m.", false),
        ("p. m.", true),
    ] {
        if marker.is_empty() {
            continue;
        }
        if let Some(rest) = strip_ci_prefix(body, marker) {
            is_pm = Some(pm_flag);
            body = rest.trim();
            break;
        }
        if let Some(rest) = strip_ci_suffix(body, marker) {
            is_pm = Some(pm_flag);
            body = rest.trim();
            break;
        }
    }

    let parts: Vec<&str> = body.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mut hh = parts[0].trim().parse::<u32>().ok()?;
    let mm = parts[1].trim().parse::<u32>().ok()?;
    let (ss, has_subsec) = if parts.len() == 3 {
        let s_raw = parts[2].trim().replace(',', ".");
        let has_dot = s_raw.contains('.');
        let sv = s_raw.parse::<f64>().ok()?;
        (sv, has_dot)
    } else {
        (0.0, false)
    };

    if mm > 59 || !(0.0..60.0).contains(&ss) {
        return None;
    }

    if let Some(pm) = is_pm {
        if !(1..=12).contains(&hh) {
            return None;
        }
        if pm && hh < 12 {
            hh += 12;
        } else if !pm && hh == 12 {
            hh = 0;
        }
    } else if hh >= 24 {
        let frac = ((hh as f64) * 3600.0 + (mm as f64) * 60.0 + ss) / 86_400.0;
        return Some((frac, "[h]:mm:ss".to_owned()));
    }

    let frac = ((hh as f64) * 3600.0 + (mm as f64) * 60.0 + ss) / 86_400.0;
    let fmt = if has_subsec {
        "mm:ss.0".to_owned()
    } else if is_pm.is_some() {
        if parts.len() == 3 {
            spec.long_time_format.to_owned()
        } else {
            spec.short_time_format.to_owned()
        }
    } else if parts.len() == 3 {
        "h:mm:ss".to_owned()
    } else {
        "h:mm".to_owned()
    };
    Some((frac, fmt))
}

fn strip_ci_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() || !s.is_char_boundary(prefix.len()) {
        return None;
    }
    if s[..prefix.len()].to_lowercase() == prefix.to_lowercase() {
        let rem = &s[prefix.len()..];
        if rem.starts_with(char::is_whitespace)
            || rem
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
        {
            return Some(rem);
        }
    }
    None
}

fn strip_ci_suffix<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if s.len() < suffix.len() {
        return None;
    }
    let idx = s.len() - suffix.len();
    if !s.is_char_boundary(idx) {
        return None;
    }
    if s[idx..].to_lowercase() == suffix.to_lowercase() {
        let rem = &s[..idx];
        if rem.ends_with(char::is_whitespace)
            || rem
                .chars()
                .last()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
        {
            return Some(rem);
        }
    }
    None
}

fn normalize_two_digit_year(y: i32) -> i32 {
    if (0..=29).contains(&y) {
        2000 + y
    } else if (30..=99).contains(&y) {
        1900 + y
    } else {
        y
    }
}

fn parse_date_only(s: &str, locale: GridLocaleId, system: DateSystem) -> Option<(f64, String)> {
    let trimmed = s.trim();

    if let Some((y, m, d)) = parse_cjk_date(trimmed) {
        let serial = ymd_to_serial_with_system(y, m as i32, d as i32, system).ok()?;
        let fmt = match locale {
            GridLocaleId::KoKr => "yyyy\"년\" m\"월\" d\"일\"",
            GridLocaleId::JaJp => "yyyy\"年\"m\"月\"d\"日\"",
            _ => "yyyy-mm-dd",
        };
        return Some((serial, fmt.to_owned()));
    }

    for sep in ['-', '/', '.'] {
        if trimmed.contains(sep) {
            let parts: Vec<&str> = trimmed
                .split(sep)
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .collect();
            if parts.len() == 3 {
                if parts[0].len() == 4 {
                    if let (Ok(y), Ok(m), Ok(d)) = (
                        parts[0].parse::<i32>(),
                        parts[1].parse::<u32>(),
                        parts[2].parse::<u32>(),
                    ) {
                        let serial =
                            ymd_to_serial_with_system(y, m as i32, d as i32, system).ok()?;
                        let fmt = if sep == '/' {
                            "yyyy/mm/dd"
                        } else {
                            "yyyy-mm-dd"
                        };
                        return Some((serial, fmt.to_owned()));
                    }
                }

                if let Some(m) = locale.match_month_name(parts[1]) {
                    if let (Ok(a), Ok(b)) = (parts[0].parse::<i32>(), parts[2].parse::<i32>()) {
                        let (y, d) = if parts[0].len() == 4 {
                            (a, b as u32)
                        } else {
                            (normalize_two_digit_year(b), a as u32)
                        };
                        let serial =
                            ymd_to_serial_with_system(y, (m as u32) as i32, d as i32, system)
                                .ok()?;
                        return Some((serial, "d-mmm-yy".to_owned()));
                    }
                }

                if let (Ok(a), Ok(b), Ok(c)) = (
                    parts[0].parse::<i32>(),
                    parts[1].parse::<i32>(),
                    parts[2].parse::<i32>(),
                ) {
                    let order = if sep == '.' {
                        DateOrder::Dmy
                    } else {
                        locale.spec().date_order
                    };
                    let (y, m, d) = match order {
                        DateOrder::Ymd => (normalize_two_digit_year(a), b as u32, c as u32),
                        DateOrder::Mdy => (normalize_two_digit_year(c), a as u32, b as u32),
                        DateOrder::Dmy => (normalize_two_digit_year(c), b as u32, a as u32),
                    };
                    let serial = ymd_to_serial_with_system(y, m as i32, d as i32, system).ok()?;
                    return Some((serial, locale.spec().short_date_format.to_owned()));
                }
            } else if parts.len() == 2 && (sep == '/' || sep == '-') {
                if let Some(m) = locale.match_month_name(parts[1]) {
                    if let Ok(d) = parts[0].parse::<u32>() {
                        let serial =
                            ymd_to_serial_with_system(2026, (m as u32) as i32, d as i32, system)
                                .ok()?;
                        return Some((serial, "d-mmm".to_owned()));
                    }
                }
                if let Some(m) = locale.match_month_name(parts[0]) {
                    if let Ok(d_or_y) = parts[1].parse::<i32>() {
                        if (1..=31).contains(&d_or_y) {
                            let serial = ymd_to_serial_with_system(
                                2026,
                                (m as u32) as i32,
                                (d_or_y as u32) as i32,
                                system,
                            )
                            .ok()?;
                            return Some((serial, "d-mmm".to_owned()));
                        } else {
                            let y = normalize_two_digit_year(d_or_y);
                            let serial =
                                ymd_to_serial_with_system(y, (m as u32) as i32, 1, system).ok()?;
                            return Some((serial, "mmm-yy".to_owned()));
                        }
                    }
                }
            }
        }
    }

    let tokens: Vec<&str> = trimmed
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() == 3 {
        if let Some(m) = locale.match_month_name(tokens[0]) {
            if let (Ok(d), Ok(y_raw)) = (tokens[1].parse::<u32>(), tokens[2].parse::<i32>()) {
                let y = normalize_two_digit_year(y_raw);
                let serial =
                    ymd_to_serial_with_system(y, (m as u32) as i32, d as i32, system).ok()?;
                return Some((serial, "mmm d, yyyy".to_owned()));
            }
        }
        if let Some(m) = locale.match_month_name(tokens[1]) {
            let d_str = tokens[0].trim_end_matches('.');
            if let (Ok(d), Ok(y_raw)) = (d_str.parse::<u32>(), tokens[2].parse::<i32>()) {
                let y = normalize_two_digit_year(y_raw);
                let serial =
                    ymd_to_serial_with_system(y, (m as u32) as i32, d as i32, system).ok()?;
                return Some((serial, "d mmm yyyy".to_owned()));
            }
        }
    }

    None
}

fn parse_cjk_date(s: &str) -> Option<(i32, u32, u32)> {
    let (y_part, rem1) = s.split_once('년').or_else(|| s.split_once('年'))?;
    let (m_part, rem2) = rem1.split_once('월').or_else(|| rem1.split_once('月'))?;
    let d_part = rem2
        .strip_suffix('일')
        .or_else(|| rem2.strip_suffix('日'))?;
    let y = normalize_two_digit_year(y_part.trim().parse::<i32>().ok()?);
    let m = m_part.trim().parse::<u32>().ok()?;
    let d = d_part.trim().parse::<u32>().ok()?;
    Some((y, m, d))
}
