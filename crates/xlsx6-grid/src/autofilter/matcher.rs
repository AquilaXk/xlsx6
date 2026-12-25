use crate::autofilter::types::{
    AutoFilterSpec, ColorFilterSpec, CustomFilterClause, CustomFilterOp, CustomFiltersSpec,
    DateGroupItem, DateGroupingLevel, DiscreteFilters, DynamicFilterSpec, DynamicFilterType,
    FilterColumnPredicate, Top10FilterSpec,
};
use crate::bitgrid::{CellValue, SparseSheet};
use crate::coord::{CellAddr, StyleId};
use crate::date_system::{civil_to_unix_days, serial_to_ymd_with_system, DateSystem};
use crate::formatter::format_cell_value;
use crate::locale::GridLocaleId;
use crate::style::{FillSpec, StyleRegistry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WildToken {
    Star,
    Question,
    Lit(char),
}

fn tokenize_excel_wildcard(pattern: &str) -> Vec<WildToken> {
    let mut tokens = Vec::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            if let Some(escaped) = chars.next() {
                for up in escaped.to_uppercase() {
                    tokens.push(WildToken::Lit(up));
                }
            } else {
                tokens.push(WildToken::Lit('~'));
            }
        } else if c == '*' {
            if !matches!(tokens.last(), Some(WildToken::Star)) {
                tokens.push(WildToken::Star);
            }
        } else if c == '?' {
            tokens.push(WildToken::Question);
        } else {
            for up in c.to_uppercase() {
                tokens.push(WildToken::Lit(up));
            }
        }
    }
    tokens
}

pub fn excel_wildcard_match_case_insensitive(pattern: &str, text: &str) -> bool {
    let toks = tokenize_excel_wildcard(pattern);
    let hay: Vec<char> = text.chars().flat_map(|c| c.to_uppercase()).collect();
    let (mut p_idx, mut t_idx) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while t_idx < hay.len() {
        if p_idx < toks.len()
            && (toks[p_idx] == WildToken::Question || toks[p_idx] == WildToken::Lit(hay[t_idx]))
        {
            p_idx += 1;
            t_idx += 1;
        } else if p_idx < toks.len() && toks[p_idx] == WildToken::Star {
            star_idx = Some(p_idx);
            match_idx = t_idx;
            p_idx += 1;
        } else if let Some(s_i) = star_idx {
            p_idx = s_i + 1;
            match_idx += 1;
            t_idx = match_idx;
        } else {
            return false;
        }
    }
    while p_idx < toks.len() && toks[p_idx] == WildToken::Star {
        p_idx += 1;
    }
    p_idx == toks.len()
}

fn contains_unescaped_wildcard(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            let _ = chars.next();
        } else if c == '*' || c == '?' {
            return true;
        }
    }
    false
}

fn unescape_tilde_pattern(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            if let Some(nxt) = chars.next() {
                out.push(nxt);
            } else {
                out.push('~');
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn cell_plain_or_formatted_strings(
    sheet: &SparseSheet,
    addr: CellAddr,
    styles: &StyleRegistry,
    ds: DateSystem,
) -> (CellValue, Option<String>, Option<String>) {
    let cell_opt = sheet.get(addr);
    let val = cell_opt
        .map(|c| c.value.clone())
        .unwrap_or(CellValue::Blank);
    let plain = match &val {
        CellValue::Blank => None,
        CellValue::Text(s) => Some(s.clone()),
        CellValue::Bool(b) => Some(if *b {
            "TRUE".to_owned()
        } else {
            "FALSE".to_owned()
        }),
        CellValue::Number(n) => {
            if !n.is_finite() {
                None
            } else if n.fract() == 0.0 && n.abs() < 1e15 {
                Some(format!("{}", *n as i64))
            } else {
                Some(format!("{}", n))
            }
        }
        CellValue::Error(e) => Some(e.as_excel_str().to_owned()),
    };
    let sid = cell_opt.map(|c| c.style).unwrap_or(StyleId(0));
    let fmt_code = styles
        .resolve_style(sid)
        .and_then(|st| st.num_fmt)
        .unwrap_or_else(|| "General".to_owned());
    let formatted = if matches!(val, CellValue::Blank) {
        None
    } else {
        Some(format_cell_value(&val, Some(&fmt_code), GridLocaleId::EnUs, ds).text)
    };
    (val, plain, formatted)
}

fn matches_date_group(serial: f64, dg: &DateGroupItem, ds: DateSystem) -> bool {
    if !serial.is_finite() {
        return false;
    }
    let (y, m, d) = match serial_to_ymd_with_system(serial, ds) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let frac = (serial - serial.floor()).max(0.0);
    let total_secs = (frac * 86_400.0).round() as u32 % 86_400;
    let hh = total_secs / 3600;
    let mm = (total_secs % 3600) / 60;
    let ss = total_secs % 60;

    match dg.grouping {
        DateGroupingLevel::Year => y == dg.year,
        DateGroupingLevel::Month => y == dg.year && Some(m) == dg.month,
        DateGroupingLevel::Day => y == dg.year && Some(m) == dg.month && Some(d) == dg.day,
        DateGroupingLevel::Hour => {
            y == dg.year && Some(m) == dg.month && Some(d) == dg.day && Some(hh) == dg.hour
        }
        DateGroupingLevel::Minute => {
            y == dg.year
                && Some(m) == dg.month
                && Some(d) == dg.day
                && Some(hh) == dg.hour
                && Some(mm) == dg.minute
        }
        DateGroupingLevel::Second => {
            y == dg.year
                && Some(m) == dg.month
                && Some(d) == dg.day
                && Some(hh) == dg.hour
                && Some(mm) == dg.minute
                && Some(ss) == dg.second
        }
    }
}

fn matches_discrete_filter(
    val: &CellValue,
    plain: Option<&str>,
    formatted: Option<&str>,
    df: &DiscreteFilters,
    ds: DateSystem,
) -> bool {
    let is_blank = match val {
        CellValue::Blank => true,
        CellValue::Text(s) => s.is_empty(),
        _ => false,
    };
    if is_blank {
        return df.blank;
    }
    for target in &df.values {
        if let Some(p) = plain {
            if p.eq_ignore_ascii_case(target) || p.to_uppercase() == target.to_uppercase() {
                return true;
            }
        }
        if let Some(f) = formatted {
            if f.eq_ignore_ascii_case(target) || f.to_uppercase() == target.to_uppercase() {
                return true;
            }
        }
        if let CellValue::Number(n) = val {
            if let Ok(tn) = target.trim().parse::<f64>() {
                if (*n - tn).abs() <= 1e-9 * n.abs().max(tn.abs()).max(1.0) {
                    return true;
                }
            }
        }
    }
    if let CellValue::Number(n) = val {
        for dg in &df.date_groups {
            if matches_date_group(*n, dg, ds) {
                return true;
            }
        }
    }
    false
}

fn matches_single_custom_clause(
    val: &CellValue,
    plain: Option<&str>,
    clause: &CustomFilterClause,
) -> bool {
    let raw_rhs = &clause.val;
    if matches!(
        clause.operator,
        CustomFilterOp::Equal | CustomFilterOp::NotEqual
    ) && contains_unescaped_wildcard(raw_rhs)
    {
        let matched = match val {
            CellValue::Text(s) => excel_wildcard_match_case_insensitive(raw_rhs, s),
            _ => match plain {
                Some(p) if matches!(val, CellValue::Text(_)) => {
                    excel_wildcard_match_case_insensitive(raw_rhs, p)
                }
                _ => false,
            },
        };
        return if clause.operator == CustomFilterOp::Equal {
            matched
        } else {
            !matched
        };
    }

    if let Ok(rhs_num) = raw_rhs.trim().parse::<f64>() {
        if rhs_num.is_finite() {
            return match val {
                CellValue::Number(x) if x.is_finite() => match clause.operator {
                    CustomFilterOp::Equal => (*x - rhs_num).abs() <= 1e-9 * x.abs().max(1.0),
                    CustomFilterOp::NotEqual => (*x - rhs_num).abs() > 1e-9 * x.abs().max(1.0),
                    CustomFilterOp::GreaterThan => *x > rhs_num,
                    CustomFilterOp::GreaterThanOrEqual => *x >= rhs_num,
                    CustomFilterOp::LessThan => *x < rhs_num,
                    CustomFilterOp::LessThanOrEqual => *x <= rhs_num,
                },
                _ => clause.operator == CustomFilterOp::NotEqual,
            };
        }
    }

    if raw_rhs.eq_ignore_ascii_case("TRUE") || raw_rhs.eq_ignore_ascii_case("FALSE") {
        let rhs_b = raw_rhs.eq_ignore_ascii_case("TRUE");
        if let CellValue::Bool(b) = val {
            return match clause.operator {
                CustomFilterOp::Equal => *b == rhs_b,
                CustomFilterOp::NotEqual => *b != rhs_b,
                CustomFilterOp::GreaterThan => *b && !rhs_b,
                CustomFilterOp::GreaterThanOrEqual => *b >= rhs_b,
                CustomFilterOp::LessThan => !*b && rhs_b,
                CustomFilterOp::LessThanOrEqual => *b <= rhs_b,
            };
        }
    }

    let lit_rhs = unescape_tilde_pattern(raw_rhs).to_uppercase();
    match val {
        CellValue::Text(s) => {
            let lhs = s.to_uppercase();
            match clause.operator {
                CustomFilterOp::Equal => lhs == lit_rhs,
                CustomFilterOp::NotEqual => lhs != lit_rhs,
                CustomFilterOp::GreaterThan => lhs > lit_rhs,
                CustomFilterOp::GreaterThanOrEqual => lhs >= lit_rhs,
                CustomFilterOp::LessThan => lhs < lit_rhs,
                CustomFilterOp::LessThanOrEqual => lhs <= lit_rhs,
            }
        }
        CellValue::Blank => {
            if lit_rhs.is_empty() {
                matches!(
                    clause.operator,
                    CustomFilterOp::Equal
                        | CustomFilterOp::GreaterThanOrEqual
                        | CustomFilterOp::LessThanOrEqual
                )
            } else {
                clause.operator == CustomFilterOp::NotEqual
            }
        }
        _ => clause.operator == CustomFilterOp::NotEqual,
    }
}

fn matches_custom_filters(val: &CellValue, plain: Option<&str>, spec: &CustomFiltersSpec) -> bool {
    if spec.clauses.is_empty() {
        return true;
    }
    if spec.and_join {
        spec.clauses
            .iter()
            .all(|c| matches_single_custom_clause(val, plain, c))
    } else {
        spec.clauses
            .iter()
            .any(|c| matches_single_custom_clause(val, plain, c))
    }
}

fn quarter_of_month(m: u32) -> u32 {
    ((m.saturating_sub(1)) / 3) + 1
}

fn matches_dynamic_filter(
    val: &CellValue,
    spec: &DynamicFilterSpec,
    col_mean: Option<f64>,
    today_serial: i64,
    ds: DateSystem,
) -> bool {
    let n = match val {
        CellValue::Number(v) if v.is_finite() => *v,
        _ => return false,
    };

    match spec.kind {
        DynamicFilterType::Null => false,
        DynamicFilterType::AboveAverage => {
            let avg = match col_mean.or(spec.val) {
                Some(a) => a,
                None => return false,
            };
            n > avg
        }
        DynamicFilterType::BelowAverage => {
            let avg = match col_mean.or(spec.val) {
                Some(a) => a,
                None => return false,
            };
            n < avg
        }
        _ => {
            let cell_day = n.floor() as i64;
            let (cy, cm, cd) = match serial_to_ymd_with_system(cell_day as f64, ds) {
                Ok(v) => v,
                Err(_) => return false,
            };
            let (ty, tm, td) = match serial_to_ymd_with_system(today_serial as f64, ds) {
                Ok(v) => v,
                Err(_) => return false,
            };
            let cell_unix = civil_to_unix_days(cy, cm as i32, cd as i32);
            let today_unix = civil_to_unix_days(ty, tm as i32, td as i32);
            let dow_sun0 = (today_unix + 4).rem_euclid(7);
            let week_sun = today_unix - dow_sun0;
            let cq = quarter_of_month(cm);
            let tq = quarter_of_month(tm);

            match spec.kind {
                DynamicFilterType::Today => cell_unix == today_unix,
                DynamicFilterType::Yesterday => cell_unix == today_unix - 1,
                DynamicFilterType::Tomorrow => cell_unix == today_unix + 1,
                DynamicFilterType::ThisWeek => cell_unix >= week_sun && cell_unix <= week_sun + 6,
                DynamicFilterType::LastWeek => cell_unix >= week_sun - 7 && cell_unix < week_sun,
                DynamicFilterType::NextWeek => {
                    cell_unix >= week_sun + 7 && cell_unix <= week_sun + 13
                }
                DynamicFilterType::ThisMonth => cy == ty && cm == tm,
                DynamicFilterType::LastMonth => {
                    let (ly, lm) = if tm == 1 { (ty - 1, 12) } else { (ty, tm - 1) };
                    cy == ly && cm == lm
                }
                DynamicFilterType::NextMonth => {
                    let (ny, nm) = if tm == 12 { (ty + 1, 1) } else { (ty, tm + 1) };
                    cy == ny && cm == nm
                }
                DynamicFilterType::ThisQuarter => cy == ty && cq == tq,
                DynamicFilterType::LastQuarter => {
                    let (ly, lq) = if tq == 1 { (ty - 1, 4) } else { (ty, tq - 1) };
                    cy == ly && cq == lq
                }
                DynamicFilterType::NextQuarter => {
                    let (ny, nq) = if tq == 4 { (ty + 1, 1) } else { (ty, tq + 1) };
                    cy == ny && cq == nq
                }
                DynamicFilterType::ThisYear => cy == ty,
                DynamicFilterType::LastYear => cy == ty - 1,
                DynamicFilterType::NextYear => cy == ty + 1,
                DynamicFilterType::YearToDate => cy == ty && cell_unix <= today_unix,
                DynamicFilterType::Q1 => cq == 1,
                DynamicFilterType::Q2 => cq == 2,
                DynamicFilterType::Q3 => cq == 3,
                DynamicFilterType::Q4 => cq == 4,
                DynamicFilterType::M1 => cm == 1,
                DynamicFilterType::M2 => cm == 2,
                DynamicFilterType::M3 => cm == 3,
                DynamicFilterType::M4 => cm == 4,
                DynamicFilterType::M5 => cm == 5,
                DynamicFilterType::M6 => cm == 6,
                DynamicFilterType::M7 => cm == 7,
                DynamicFilterType::M8 => cm == 8,
                DynamicFilterType::M9 => cm == 9,
                DynamicFilterType::M10 => cm == 10,
                DynamicFilterType::M11 => cm == 11,
                DynamicFilterType::M12 => cm == 12,
                _ => false,
            }
        }
    }
}

fn matches_top10_filter(val: &CellValue, spec: &Top10FilterSpec, sorted_col_nums: &[f64]) -> bool {
    let n = match val {
        CellValue::Number(v) if v.is_finite() => *v,
        _ => return false,
    };
    let len = sorted_col_nums.len();
    if len == 0 || spec.val <= 0.0 {
        return false;
    }
    let cutoff = match spec.filter_val {
        Some(fv) if fv.is_finite() => fv,
        _ => {
            let k = if spec.percent {
                (((len as f64) * spec.val / 100.0).floor() as usize).max(1)
            } else {
                (spec.val.floor() as usize).max(1)
            }
            .min(len);
            if spec.top {
                sorted_col_nums[len - k]
            } else {
                sorted_col_nums[k - 1]
            }
        }
    };
    if spec.top {
        n >= cutoff
    } else {
        n <= cutoff
    }
}

pub(crate) fn cell_fill_argb(
    sheet: &SparseSheet,
    addr: CellAddr,
    styles: &StyleRegistry,
) -> Option<u32> {
    let sid = sheet.get(addr).map(|c| c.style).unwrap_or(StyleId(0));
    let st = styles.resolve_style(sid)?;
    match st.fill {
        FillSpec::Solid(c) => c.resolve_argb(&styles.theme),
        _ => None,
    }
}

pub(crate) fn cell_font_argb(
    sheet: &SparseSheet,
    addr: CellAddr,
    styles: &StyleRegistry,
) -> Option<u32> {
    let sid = sheet.get(addr).map(|c| c.style).unwrap_or(StyleId(0));
    let st = styles.resolve_style(sid)?;
    st.font.color.resolve_argb(&styles.theme)
}

pub(crate) fn dxf_target_argb(
    dxf_id: Option<crate::cf::DxfId>,
    cell_color: bool,
    styles: &StyleRegistry,
) -> Option<u32> {
    let id = dxf_id?;
    let dxf = styles.resolve_dxf(id)?;
    if cell_color {
        match dxf.fill.as_ref().and_then(|f| f.effective_fill_spec()) {
            Some(FillSpec::Solid(c)) => c.resolve_argb(&styles.theme),
            _ => None,
        }
    } else {
        dxf.font
            .as_ref()
            .and_then(|f| f.color)
            .and_then(|c| c.resolve_argb(&styles.theme))
    }
}

fn matches_color_filter(
    sheet: &SparseSheet,
    addr: CellAddr,
    spec: &ColorFilterSpec,
    styles: &StyleRegistry,
) -> bool {
    let target = dxf_target_argb(spec.dxf_id, spec.cell_color, styles);
    let actual = if spec.cell_color {
        cell_fill_argb(sheet, addr, styles)
    } else {
        cell_font_argb(sheet, addr, styles)
    };
    actual == target
}

/// Evaluates row visibility `(row, is_visible)` for every data row `(range.min_row + 1)..=range.max_row`.
pub fn evaluate_auto_filter_row_visibility(
    sheet: &SparseSheet,
    af: &AutoFilterSpec,
    styles: &StyleRegistry,
    date_system: DateSystem,
    today_serial: i64,
) -> Vec<(u32, bool)> {
    let r0 = af.range.min_row;
    let r1 = af.range.max_row;
    if r0 >= r1 {
        return Vec::new();
    }
    let data_start = r0 + 1;
    let mut visibility: Vec<(u32, bool)> = (data_start..=r1).map(|r| (r, true)).collect();

    for fc in &af.columns {
        let pred = match &fc.predicate {
            Some(p) => p,
            None => continue,
        };
        let col = af.range.min_col.saturating_add(fc.col_id);
        if col > af.range.max_col {
            continue;
        }

        let mut sorted_nums = Vec::new();
        let mut col_mean = None;
        if matches!(
            pred,
            FilterColumnPredicate::Dynamic(_) | FilterColumnPredicate::Top10(_)
        ) {
            for r in data_start..=r1 {
                if let CellValue::Number(n) = sheet.get_value(CellAddr { row: r, col }) {
                    if n.is_finite() {
                        sorted_nums.push(n);
                    }
                }
            }
            sorted_nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            if !sorted_nums.is_empty() {
                let sum: f64 = sorted_nums.iter().copied().sum();
                col_mean = Some(sum / (sorted_nums.len() as f64));
            }
        }

        for (r, vis) in &mut visibility {
            if !*vis {
                continue;
            }
            let addr = CellAddr { row: *r, col };
            let (val, plain, formatted) =
                cell_plain_or_formatted_strings(sheet, addr, styles, date_system);
            let keep = match pred {
                FilterColumnPredicate::Values(df) => matches_discrete_filter(
                    &val,
                    plain.as_deref(),
                    formatted.as_deref(),
                    df,
                    date_system,
                ),
                FilterColumnPredicate::Custom(cf) => {
                    matches_custom_filters(&val, plain.as_deref(), cf)
                }
                FilterColumnPredicate::Dynamic(dyn_spec) => {
                    matches_dynamic_filter(&val, dyn_spec, col_mean, today_serial, date_system)
                }
                FilterColumnPredicate::Top10(t10) => matches_top10_filter(&val, t10, &sorted_nums),
                FilterColumnPredicate::Color(cspec) => {
                    matches_color_filter(sheet, addr, cspec, styles)
                }
                FilterColumnPredicate::Icon { .. } => true,
            };
            if !keep {
                *vis = false;
            }
        }
    }

    visibility
}

/// Applies `sheet.auto_filter` predicates directly to the 64-row `filter_hidden_stripes` bitboard and `row_props`.
pub fn apply_auto_filter_to_sheet(
    sheet: &mut SparseSheet,
    styles: &StyleRegistry,
    date_system: DateSystem,
    today_serial: i64,
) {
    sheet.clear_filter_hidden_rows();
    sheet.active_filter_rects.clear();

    let af = match sheet.auto_filter.clone() {
        Some(a) => a,
        None => return,
    };

    if !af.has_active_predicates() {
        if let Some(ref mut stored_af) = sheet.auto_filter {
            stored_af.filter_mode = false;
        }
        return;
    }

    let vis = evaluate_auto_filter_row_visibility(sheet, &af, styles, date_system, today_serial);
    let mut any_hidden = false;
    for (row, is_visible) in vis {
        if !is_visible {
            any_hidden = true;
            sheet.set_row_filter_hidden(row, true);
        } else {
            sheet.set_row_filter_hidden(row, false);
        }
    }

    if any_hidden {
        sheet.active_filter_rects.push(af.range);
    }
    if let Some(ref mut stored_af) = sheet.auto_filter {
        stored_af.filter_mode = any_hidden;
    }
}
