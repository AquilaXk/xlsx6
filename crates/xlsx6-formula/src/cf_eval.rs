use self::eval_helpers::{
    cell_display_text_plain, compare_cell_values_cf, eval_cf_formula_bool, eval_cf_formula_scalar,
    eval_cfvo_numeric, matches_time_period, normalize_dup_key, CfRangeStats,
};
use std::collections::HashMap;
use xlsx6_grid::{
    apply_single_dxf, resolve_color_scale_cell, resolve_data_bar_cell, resolve_icon_set_cell,
    CellAddr, CellIsOperator, CellValue, CfRule, CfRuleKind, CfTextOperator,
    ColorScaleStopResolved, DataBarRangeBounds, DxfCascadeMask, ExtendedCellStyle, SheetId, Sqref,
    Style, StyleId, StyleRegistry,
};

use crate::{QueryPlanContext, WorkbookView};

mod eval_helpers {
    use std::collections::HashMap;
    use xlsx6_grid::{
        civil_to_unix_days, compute_percentile_inc, serial_to_ymd_with_system, CalcError, CellAddr,
        CellValue, CfTimePeriod, Cfvo, CfvoType, DateSystem, SheetId, SparseSheet, Sqref,
    };

    use crate::{
        evaluate_cell_with_mode, parse_formula, translate_expr_copy, FormulaEvalMode,
        QueryPlanContext, WorkbookView,
    };

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub enum DupKey {
        NumberBits(u64),
        TextUpper(String),
        Bool(bool),
        Error(CalcError),
    }

    pub fn normalize_dup_key(v: &CellValue) -> Option<DupKey> {
        match v {
            CellValue::Blank => None,
            CellValue::Number(n) => {
                if !n.is_finite() {
                    None
                } else {
                    let norm = if *n == 0.0 { 0.0 } else { *n };
                    Some(DupKey::NumberBits(norm.to_bits()))
                }
            }
            CellValue::Text(s) => {
                if s.is_empty() {
                    None
                } else {
                    Some(DupKey::TextUpper(s.to_uppercase()))
                }
            }
            CellValue::Bool(b) => Some(DupKey::Bool(*b)),
            CellValue::Error(e) => Some(DupKey::Error(*e)),
        }
    }

    pub struct CfRangeStats {
        pub sorted_nums: Vec<f64>,
        pub min_val: f64,
        pub max_val: f64,
        pub mean: Option<f64>,
        pub sample_std_dev: Option<f64>,
        pub dup_counts: HashMap<DupKey, usize>,
    }

    impl CfRangeStats {
        pub fn compute(sheet: &SparseSheet, sqref: &Sqref) -> Self {
            let coords = sqref.unique_coords();
            let mut nums = Vec::new();
            let mut dup_counts: HashMap<DupKey, usize> = HashMap::new();
            for c in coords {
                let val = sheet.get_value(c);
                if let Some(dk) = normalize_dup_key(&val) {
                    *dup_counts.entry(dk).or_insert(0) += 1;
                }
                if let CellValue::Number(n) = val {
                    if n.is_finite() {
                        nums.push(if n == 0.0 { 0.0 } else { n });
                    }
                }
            }
            nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let (min_val, max_val, mean, sample_std_dev) = if nums.is_empty() {
                (0.0, 0.0, None, None)
            } else {
                let lo = nums[0];
                let hi = nums[nums.len() - 1];
                let sum: f64 = nums.iter().copied().sum();
                let m = sum / (nums.len() as f64);
                let sd = if nums.len() >= 2 {
                    let var_sum: f64 = nums.iter().map(|x| (*x - m) * (*x - m)).sum();
                    Some((var_sum / ((nums.len() - 1) as f64)).sqrt())
                } else {
                    Some(0.0)
                };
                (lo, hi, Some(m), sd)
            };
            Self {
                sorted_nums: nums,
                min_val,
                max_val,
                mean,
                sample_std_dev,
                dup_counts,
            }
        }
    }

    pub fn eval_cf_formula_scalar(
        raw_formula: &str,
        anchor: CellAddr,
        target: CellAddr,
        sheet_id: SheetId,
        wb: &dyn WorkbookView,
        plan: &mut QueryPlanContext,
    ) -> CellValue {
        let trimmed = raw_formula.trim();
        if trimmed.is_empty() {
            return CellValue::Blank;
        }
        if let Ok(lit_num) = trimmed.parse::<f64>() {
            if lit_num.is_finite() {
                return CellValue::Number(lit_num);
            }
        }
        let with_eq = if trimmed.starts_with('=') {
            trimmed.to_owned()
        } else {
            format!("={}", trimmed)
        };
        let parsed = match parse_formula(&with_eq) {
            Ok(ast) => ast,
            Err(_) => return CellValue::Error(CalcError::Value),
        };
        let dr = (target.row as i32) - (anchor.row as i32);
        let dc = (target.col as i32) - (anchor.col as i32);
        let shifted = if dr == 0 && dc == 0 {
            parsed
        } else {
            translate_expr_copy(&parsed, dr as i64, dc as i64)
        };
        evaluate_cell_with_mode(
            &shifted,
            sheet_id,
            target,
            wb,
            plan,
            FormulaEvalMode::LegacyScalar,
        )
        .into_scalar()
    }

    pub fn eval_cf_formula_bool(
        raw_formula: &str,
        anchor: CellAddr,
        target: CellAddr,
        sheet_id: SheetId,
        wb: &dyn WorkbookView,
        plan: &mut QueryPlanContext,
    ) -> bool {
        match eval_cf_formula_scalar(raw_formula, anchor, target, sheet_id, wb, plan) {
            CellValue::Bool(b) => b,
            CellValue::Number(n) => n.is_finite() && n != 0.0,
            _ => false,
        }
    }

    pub fn eval_cfvo_numeric(
        cfvo: &Cfvo,
        is_max_end: bool,
        stats: &CfRangeStats,
        anchor: CellAddr,
        sheet_id: SheetId,
        wb: &dyn WorkbookView,
        plan: &mut QueryPlanContext,
    ) -> Option<f64> {
        match cfvo.kind {
            CfvoType::Min | CfvoType::AutoMin => {
                if stats.sorted_nums.is_empty() {
                    None
                } else {
                    Some(stats.min_val)
                }
            }
            CfvoType::Max | CfvoType::AutoMax => {
                if stats.sorted_nums.is_empty() {
                    None
                } else {
                    Some(stats.max_val)
                }
            }
            CfvoType::Percent => {
                if stats.sorted_nums.is_empty() {
                    return None;
                }
                let pct = cfvo
                    .val
                    .as_deref()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .unwrap_or(if is_max_end { 100.0 } else { 0.0 });
                let frac = (pct / 100.0).clamp(0.0, 1.0);
                Some(stats.min_val + frac * (stats.max_val - stats.min_val))
            }
            CfvoType::Percentile => {
                let pct = cfvo
                    .val
                    .as_deref()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .unwrap_or(50.0);
                compute_percentile_inc(&stats.sorted_nums, pct)
            }
            CfvoType::Num => {
                let raw = cfvo.val.as_deref()?.trim();
                if let Ok(v) = raw.parse::<f64>() {
                    if v.is_finite() {
                        return Some(v);
                    }
                }
                match eval_cf_formula_scalar(raw, anchor, anchor, sheet_id, wb, plan) {
                    CellValue::Number(n) if n.is_finite() => Some(n),
                    CellValue::Blank => Some(0.0),
                    _ => None,
                }
            }
            CfvoType::Formula => {
                let raw = cfvo.val.as_deref()?.trim();
                match eval_cf_formula_scalar(raw, anchor, anchor, sheet_id, wb, plan) {
                    CellValue::Number(n) if n.is_finite() => Some(n),
                    CellValue::Blank => Some(0.0),
                    _ => None,
                }
            }
        }
    }

    fn excel_type_rank(v: &CellValue) -> u8 {
        match v {
            CellValue::Number(_) => 0,
            CellValue::Text(_) => 1,
            CellValue::Bool(_) => 2,
            CellValue::Blank => 0,
            CellValue::Error(_) => 3,
        }
    }

    fn coerce_blank_for_cmp(v: &CellValue, peer: &CellValue) -> CellValue {
        match (v, peer) {
            (CellValue::Blank, CellValue::Text(_)) => CellValue::Text(String::new()),
            (CellValue::Blank, CellValue::Bool(_)) => CellValue::Bool(false),
            (CellValue::Blank, _) => CellValue::Number(0.0),
            _ => v.clone(),
        }
    }

    pub fn compare_cell_values_cf(lhs: &CellValue, rhs: &CellValue) -> Option<std::cmp::Ordering> {
        if matches!(lhs, CellValue::Error(_)) || matches!(rhs, CellValue::Error(_)) {
            return None;
        }
        let a = coerce_blank_for_cmp(lhs, rhs);
        let b = coerce_blank_for_cmp(rhs, lhs);
        match (&a, &b) {
            (CellValue::Number(x), CellValue::Number(y)) => {
                if (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0) && x == y {
                    Some(std::cmp::Ordering::Equal)
                } else {
                    x.partial_cmp(y)
                }
            }
            (CellValue::Text(x), CellValue::Text(y)) => {
                Some(x.to_uppercase().cmp(&y.to_uppercase()))
            }
            (CellValue::Bool(x), CellValue::Bool(y)) => Some(x.cmp(y)),
            _ => Some(excel_type_rank(&a).cmp(&excel_type_rank(&b))),
        }
    }

    pub fn cell_display_text_plain(v: &CellValue) -> Option<String> {
        match v {
            CellValue::Blank | CellValue::Error(_) => None,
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
        }
    }

    fn serial_to_unix_day(serial_day: i64, ds: DateSystem) -> Option<i64> {
        let (y, m, d) = serial_to_ymd_with_system(serial_day as f64, ds).ok()?;
        Some(civil_to_unix_days(y, m as i32, d as i32))
    }

    pub fn matches_time_period(
        cell_val: &CellValue,
        period: CfTimePeriod,
        today_serial: i64,
        ds: DateSystem,
    ) -> bool {
        let num = match cell_val {
            CellValue::Number(n) if n.is_finite() => *n,
            _ => return false,
        };
        let cell_day = num.floor() as i64;
        let cell_unix = match serial_to_unix_day(cell_day, ds) {
            Some(u) => u,
            None => return false,
        };
        let today_unix = match serial_to_unix_day(today_serial, ds) {
            Some(u) => u,
            None => return false,
        };
        let today_dow_sun0 = (today_unix + 4).rem_euclid(7);
        let this_week_sun = today_unix - today_dow_sun0;

        match period {
            CfTimePeriod::Today => cell_unix == today_unix,
            CfTimePeriod::Yesterday => cell_unix == today_unix - 1,
            CfTimePeriod::Tomorrow => cell_unix == today_unix + 1,
            CfTimePeriod::Last7Days => cell_unix >= today_unix - 6 && cell_unix <= today_unix,
            CfTimePeriod::ThisWeek => cell_unix >= this_week_sun && cell_unix <= this_week_sun + 6,
            CfTimePeriod::LastWeek => cell_unix >= this_week_sun - 7 && cell_unix < this_week_sun,
            CfTimePeriod::NextWeek => {
                cell_unix >= this_week_sun + 7 && cell_unix <= this_week_sun + 13
            }
            CfTimePeriod::ThisMonth => {
                let (cy, cm, _) = match serial_to_ymd_with_system(cell_day as f64, ds) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                let (ty, tm, _) = match serial_to_ymd_with_system(today_serial as f64, ds) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                cy == ty && cm == tm
            }
            CfTimePeriod::LastMonth => {
                let (cy, cm, _) = match serial_to_ymd_with_system(cell_day as f64, ds) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                let (ty, tm, _) = match serial_to_ymd_with_system(today_serial as f64, ds) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                let (ly, lm) = if tm == 1 { (ty - 1, 12) } else { (ty, tm - 1) };
                cy == ly && cm == lm
            }
            CfTimePeriod::NextMonth => {
                let (cy, cm, _) = match serial_to_ymd_with_system(cell_day as f64, ds) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                let (ty, tm, _) = match serial_to_ymd_with_system(today_serial as f64, ds) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                let (ny, nm) = if tm == 12 { (ty + 1, 1) } else { (ty, tm + 1) };
                cy == ny && cm == nm
            }
        }
    }

    pub fn fallback_today_serial(ds: DateSystem) -> i64 {
        xlsx6_grid::current_now_serial_with_system(ds).floor() as i64
    }
}

use self::eval_helpers as cf;

struct CandidateRule<'a> {
    block_idx: usize,
    sqref: &'a Sqref,
    rule: &'a CfRule,
}

pub fn evaluate_cell_conditional_formatting(
    wb: &dyn WorkbookView,
    sheet_id: SheetId,
    addr: CellAddr,
    styles: &StyleRegistry,
    plan: &mut QueryPlanContext,
) -> ExtendedCellStyle {
    let sheet = match wb.sheet(sheet_id) {
        Some(s) => s,
        None => return ExtendedCellStyle::from_base(Style::default()),
    };

    let style_id = sheet.get(addr).map(|c| c.style).unwrap_or(StyleId(0));
    let base_style = styles.resolve_style(style_id).unwrap_or_default();
    let mut result = ExtendedCellStyle::from_base(base_style);

    if sheet.conditional_formats.is_empty() {
        return result;
    }

    let mut candidates: Vec<CandidateRule<'_>> = Vec::new();
    for (b_idx, block) in sheet.conditional_formats.iter().enumerate() {
        if block.sqref.contains(addr) {
            for rule in &block.rules {
                candidates.push(CandidateRule {
                    block_idx: b_idx,
                    sqref: &block.sqref,
                    rule,
                });
            }
        }
    }
    if candidates.is_empty() {
        return result;
    }

    candidates.sort_by_key(|c| c.rule.priority);

    let cell_val = sheet.get_value(addr);
    let ds = wb.date_system();
    let today_serial = wb
        .now_serial()
        .map(|s| s.floor() as i64)
        .unwrap_or_else(|| cf::fallback_today_serial(ds));

    let mut stats_cache: HashMap<usize, CfRangeStats> = HashMap::new();
    let mut dxf_mask = DxfCascadeMask::default();

    for cand in candidates {
        let anchor = cand
            .sqref
            .bounding_top_left()
            .unwrap_or(CellAddr { row: 1, col: 1 });
        let rule = cand.rule;

        let matched = match &rule.kind {
            CfRuleKind::CellIs { operator, formulas } => {
                if cell_val.is_blank() || matches!(cell_val, CellValue::Error(_)) {
                    // Blank cells only match CellIs when explicitly comparing equal to blank/empty or notEqual
                    match operator {
                        CellIsOperator::NotEqual if !formulas.is_empty() => {
                            let rhs = eval_cf_formula_scalar(
                                &formulas[0],
                                anchor,
                                addr,
                                sheet_id,
                                wb,
                                plan,
                            );
                            if matches!(cell_val, CellValue::Error(_)) {
                                false
                            } else {
                                compare_cell_values_cf(&cell_val, &rhs)
                                    != Some(std::cmp::Ordering::Equal)
                            }
                        }
                        _ => false,
                    }
                } else {
                    eval_cell_is_rule(
                        *operator, formulas, &cell_val, anchor, addr, sheet_id, wb, plan,
                    )
                }
            }
            CfRuleKind::Expression { formula } => {
                eval_cf_formula_bool(formula, anchor, addr, sheet_id, wb, plan)
            }
            CfRuleKind::DuplicateValues | CfRuleKind::UniqueValues => {
                let stats = stats_cache
                    .entry(cand.block_idx)
                    .or_insert_with(|| CfRangeStats::compute(sheet, cand.sqref));
                match normalize_dup_key(&cell_val) {
                    Some(dk) => {
                        let cnt = stats.dup_counts.get(&dk).copied().unwrap_or(0);
                        if matches!(rule.kind, CfRuleKind::DuplicateValues) {
                            cnt >= 2
                        } else {
                            cnt == 1
                        }
                    }
                    None => false,
                }
            }
            CfRuleKind::Top10(spec) => match cell_val {
                CellValue::Number(v) if v.is_finite() => {
                    let stats = stats_cache
                        .entry(cand.block_idx)
                        .or_insert_with(|| CfRangeStats::compute(sheet, cand.sqref));
                    let n = stats.sorted_nums.len();
                    if n == 0 || spec.rank == 0 {
                        false
                    } else {
                        let k = if spec.percent {
                            (((n as u64) * (spec.rank as u64)) / 100).max(1) as usize
                        } else {
                            (spec.rank as usize).max(1)
                        }
                        .min(n);
                        if spec.bottom {
                            let cutoff = stats.sorted_nums[k - 1];
                            v <= cutoff
                        } else {
                            let cutoff = stats.sorted_nums[n - k];
                            v >= cutoff
                        }
                    }
                }
                _ => false,
            },
            CfRuleKind::AboveAverage(spec) => match cell_val {
                CellValue::Number(v) if v.is_finite() => {
                    let stats = stats_cache
                        .entry(cand.block_idx)
                        .or_insert_with(|| CfRangeStats::compute(sheet, cand.sqref));
                    match stats.mean {
                        Some(mean) => {
                            let sd = stats.sample_std_dev.unwrap_or(0.0);
                            let offset = (spec.std_dev.unwrap_or(0) as f64) * sd;
                            if spec.above {
                                let thresh = mean + offset;
                                if spec.equal_average {
                                    v >= thresh
                                } else {
                                    v > thresh
                                }
                            } else {
                                let thresh = mean - offset;
                                if spec.equal_average {
                                    v <= thresh
                                } else {
                                    v < thresh
                                }
                            }
                        }
                        None => false,
                    }
                }
                _ => false,
            },
            CfRuleKind::TextRule {
                operator,
                text,
                formula,
            } => {
                if !text.is_empty() {
                    match cell_display_text_plain(&cell_val) {
                        Some(disp) => {
                            let hay = disp.to_uppercase();
                            let needle = text.to_uppercase();
                            match operator {
                                CfTextOperator::ContainsText => hay.contains(&needle),
                                CfTextOperator::NotContainsText => !hay.contains(&needle),
                                CfTextOperator::BeginsWith => hay.starts_with(&needle),
                                CfTextOperator::EndsWith => hay.ends_with(&needle),
                            }
                        }
                        None => matches!(operator, CfTextOperator::NotContainsText),
                    }
                } else if let Some(f) = formula {
                    eval_cf_formula_bool(f, anchor, addr, sheet_id, wb, plan)
                } else {
                    false
                }
            }
            CfRuleKind::BlankErrorRule {
                blanks,
                errors,
                negated,
                ..
            } => {
                let raw = if *blanks {
                    match &cell_val {
                        CellValue::Blank => true,
                        CellValue::Text(s) => s.trim().is_empty(),
                        _ => false,
                    }
                } else if *errors {
                    matches!(cell_val, CellValue::Error(_))
                } else {
                    false
                };
                if *negated {
                    !raw
                } else {
                    raw
                }
            }
            CfRuleKind::TimePeriod { period, .. } => {
                matches_time_period(&cell_val, *period, today_serial, ds)
            }
            CfRuleKind::ColorScale(spec) => {
                if result.color_scale_argb.is_none() {
                    if let CellValue::Number(v) = cell_val {
                        if v.is_finite() && spec.cfvos.len() == spec.colors.len() {
                            let stats = stats_cache
                                .entry(cand.block_idx)
                                .or_insert_with(|| CfRangeStats::compute(sheet, cand.sqref));
                            let mut stops = Vec::with_capacity(spec.cfvos.len());
                            let mut ok = true;
                            for (idx, (cfvo, col)) in
                                spec.cfvos.iter().zip(spec.colors.iter()).enumerate()
                            {
                                let is_max = idx + 1 == spec.cfvos.len();
                                match eval_cfvo_numeric(
                                    cfvo, is_max, stats, anchor, sheet_id, wb, plan,
                                ) {
                                    Some(th) => {
                                        let argb =
                                            col.resolve_argb(&styles.theme).unwrap_or(0xFFFF_FFFF);
                                        stops.push(ColorScaleStopResolved {
                                            threshold: th,
                                            argb,
                                        });
                                    }
                                    None => {
                                        ok = false;
                                        break;
                                    }
                                }
                            }
                            if ok {
                                if let Some(argb) = resolve_color_scale_cell(v, &stops) {
                                    result.color_scale_argb = Some(argb);
                                    result.matched_rule_priorities.push(rule.priority);
                                }
                            }
                        }
                    }
                }
                false
            }
            CfRuleKind::DataBar(spec) => {
                if result.data_bar.is_none() {
                    if let CellValue::Number(v) = cell_val {
                        if v.is_finite() {
                            let stats = stats_cache
                                .entry(cand.block_idx)
                                .or_insert_with(|| CfRangeStats::compute(sheet, cand.sqref));
                            let lo_opt = eval_cfvo_numeric(
                                &spec.min_cfvo,
                                false,
                                stats,
                                anchor,
                                sheet_id,
                                wb,
                                plan,
                            );
                            let hi_opt = eval_cfvo_numeric(
                                &spec.max_cfvo,
                                true,
                                stats,
                                anchor,
                                sheet_id,
                                wb,
                                plan,
                            );
                            if let (Some(lo), Some(hi)) = (lo_opt, hi_opt) {
                                if let Some(db) = resolve_data_bar_cell(
                                    v,
                                    spec,
                                    DataBarRangeBounds {
                                        effective_min: lo,
                                        effective_max: hi,
                                    },
                                    &styles.theme,
                                ) {
                                    if !db.show_value {
                                        result.show_cell_value = false;
                                    }
                                    result.data_bar = Some(db);
                                    result.matched_rule_priorities.push(rule.priority);
                                }
                            }
                        }
                    }
                }
                false
            }
            CfRuleKind::IconSet(spec) => {
                if result.icon.is_none() {
                    if let CellValue::Number(v) = cell_val {
                        if v.is_finite() {
                            let stats = stats_cache
                                .entry(cand.block_idx)
                                .or_insert_with(|| CfRangeStats::compute(sheet, cand.sqref));
                            let mut thresholds = Vec::with_capacity(spec.cfvos.len());
                            let mut ok = true;
                            for (idx, cfvo) in spec.cfvos.iter().enumerate() {
                                let is_max = idx + 1 == spec.cfvos.len();
                                match eval_cfvo_numeric(
                                    cfvo, is_max, stats, anchor, sheet_id, wb, plan,
                                ) {
                                    Some(th) => thresholds.push((th, cfvo.gte)),
                                    None => {
                                        ok = false;
                                        break;
                                    }
                                }
                            }
                            if ok {
                                if !spec.show_value {
                                    result.show_cell_value = false;
                                }
                                if let Some(ic) = resolve_icon_set_cell(v, spec, &thresholds) {
                                    result.icon = Some(ic);
                                    result.matched_rule_priorities.push(rule.priority);
                                } else if !spec.custom_icons.is_empty() {
                                    result.matched_rule_priorities.push(rule.priority);
                                }
                            }
                        }
                    }
                }
                false
            }
        };

        if matched {
            result.matched_rule_priorities.push(rule.priority);
            if let Some(dxf_id) = rule.dxf_id {
                if let Some(dxf) = styles.resolve_dxf(dxf_id) {
                    apply_single_dxf(
                        &mut result.effective_style,
                        dxf,
                        &mut dxf_mask,
                        &styles.theme,
                    );
                }
            }
            if rule.stop_if_true {
                result.stopped_at_priority = Some(rule.priority);
                break;
            }
        }
    }

    result
}

#[allow(clippy::too_many_arguments)]
fn eval_cell_is_rule(
    operator: CellIsOperator,
    formulas: &[String],
    cell_val: &CellValue,
    anchor: CellAddr,
    target: CellAddr,
    sheet_id: SheetId,
    wb: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
) -> bool {
    if formulas.is_empty() {
        return false;
    }
    let v1 = eval_cf_formula_scalar(&formulas[0], anchor, target, sheet_id, wb, plan);
    if matches!(v1, CellValue::Error(_)) {
        return false;
    }
    match operator {
        CellIsOperator::GreaterThan => {
            compare_cell_values_cf(cell_val, &v1) == Some(std::cmp::Ordering::Greater)
        }
        CellIsOperator::GreaterThanOrEqual => matches!(
            compare_cell_values_cf(cell_val, &v1),
            Some(std::cmp::Ordering::Greater) | Some(std::cmp::Ordering::Equal)
        ),
        CellIsOperator::LessThan => {
            compare_cell_values_cf(cell_val, &v1) == Some(std::cmp::Ordering::Less)
        }
        CellIsOperator::LessThanOrEqual => matches!(
            compare_cell_values_cf(cell_val, &v1),
            Some(std::cmp::Ordering::Less) | Some(std::cmp::Ordering::Equal)
        ),
        CellIsOperator::Equal => {
            compare_cell_values_cf(cell_val, &v1) == Some(std::cmp::Ordering::Equal)
        }
        CellIsOperator::NotEqual => {
            compare_cell_values_cf(cell_val, &v1) != Some(std::cmp::Ordering::Equal)
        }
        CellIsOperator::Between | CellIsOperator::NotBetween => {
            if formulas.len() < 2 {
                return false;
            }
            let v2 = eval_cf_formula_scalar(&formulas[1], anchor, target, sheet_id, wb, plan);
            if matches!(v2, CellValue::Error(_)) {
                return false;
            }
            let (lo, hi) = if compare_cell_values_cf(&v1, &v2) == Some(std::cmp::Ordering::Greater)
            {
                (&v2, &v1)
            } else {
                (&v1, &v2)
            };
            let ge_lo = matches!(
                compare_cell_values_cf(cell_val, lo),
                Some(std::cmp::Ordering::Greater) | Some(std::cmp::Ordering::Equal)
            );
            let le_hi = matches!(
                compare_cell_values_cf(cell_val, hi),
                Some(std::cmp::Ordering::Less) | Some(std::cmp::Ordering::Equal)
            );
            let inside = ge_lo && le_hi;
            if operator == CellIsOperator::Between {
                inside
            } else {
                !inside
            }
        }
    }
}
