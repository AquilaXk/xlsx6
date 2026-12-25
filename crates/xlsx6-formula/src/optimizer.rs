use std::collections::HashMap;
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, SheetId, SparseSheet, TableSpec,
};

use crate::robin_hood::RobinHoodLookupIndex;

pub trait WorkbookView {
    fn sheet(&self, id: SheetId) -> Option<&SparseSheet>;
    fn sheet_id_by_name(&self, name: &str) -> Option<SheetId>;
    fn sheet_count(&self) -> usize {
        1
    }
    fn date_1904(&self) -> bool {
        false
    }
    fn date_system(&self) -> DateSystem {
        if self.date_1904() {
            DateSystem::Excel1904
        } else {
            DateSystem::Excel1900
        }
    }
    fn now_serial(&self) -> Option<f64> {
        None
    }
    fn resolve_defined_name(&self, name: &str) -> Option<(SheetId, CellRect)>;
    fn resolve_defined_name_in_sheet(
        &self,
        _sheet: SheetId,
        name: &str,
    ) -> Option<(SheetId, CellRect)> {
        self.resolve_defined_name(name)
    }
    fn resolve_defined_formula(&self, _name: &str) -> Option<&str> {
        None
    }
    fn resolve_defined_formula_in_sheet(&self, _sheet: SheetId, name: &str) -> Option<&str> {
        self.resolve_defined_formula(name)
    }
    fn spill_rect_of(&self, _sheet: SheetId, _anchor: CellAddr) -> Option<CellRect> {
        None
    }
    fn resolve_table(
        &self,
        _sheet: SheetId,
        _caller: CellAddr,
        _table_name: Option<&str>,
    ) -> Option<&TableSpec> {
        None
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueryStats {
    pub formulas_evaluated: usize,
    pub cse_hits: usize,
    pub cse_stores: usize,
    pub zone_stripes_fast: usize,
    pub zone_stripes_pruned: usize,
    pub hash_index_builds: usize,
    pub hash_index_probes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LookupKey {
    NumBits(u64),
    TextLower(String),
    Bool(bool),
}

impl LookupKey {
    pub fn from_cell_value(v: &CellValue) -> Option<Self> {
        match v {
            CellValue::Number(n) => {
                let norm = if *n == 0.0 { 0.0f64 } else { *n };
                Some(LookupKey::NumBits(norm.to_bits()))
            }
            CellValue::Text(s) => Some(LookupKey::TextLower(s.to_lowercase())),
            CellValue::Bool(b) => Some(LookupKey::Bool(*b)),
            CellValue::Blank | CellValue::Error(_) => None,
        }
    }
}

#[derive(Debug)]
pub struct EvalBudget {
    pub max_steps: u64,
    pub steps_used: u64,
    pub timeout_ms: Option<u64>,
    #[cfg(not(target_arch = "wasm32"))]
    started_at: Option<std::time::Instant>,
}

impl Default for EvalBudget {
    fn default() -> Self {
        Self {
            max_steps: 5_000_000,
            steps_used: 0,
            timeout_ms: None,
            #[cfg(not(target_arch = "wasm32"))]
            started_at: None,
        }
    }
}

impl EvalBudget {
    pub fn with_limits(max_steps: u64, timeout_ms: Option<u64>) -> Self {
        Self {
            max_steps,
            steps_used: 0,
            timeout_ms,
            #[cfg(not(target_arch = "wasm32"))]
            started_at: timeout_ms.map(|_| std::time::Instant::now()),
        }
    }

    #[inline]
    pub fn tick(&mut self) -> Result<(), CalcError> {
        self.steps_used = self.steps_used.saturating_add(1);
        if self.steps_used > self.max_steps {
            return Err(CalcError::Calc);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if (self.steps_used & 0x3FF) == 0 {
            if let (Some(limit_ms), Some(st)) = (self.timeout_ms, self.started_at) {
                if st.elapsed().as_millis() as u64 > limit_ms {
                    return Err(CalcError::Calc);
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct QueryPlanContext {
    pub stats: QueryStats,
    pub budget: EvalBudget,
    pub rand_seed_state: u64,
    cse_cache: HashMap<u64, CellValue>,
    col_hash_indexes: HashMap<(SheetId, u16, u32, u32), RobinHoodLookupIndex>,
}

impl QueryPlanContext {
    #[inline]
    pub fn clear_cse_cache(&mut self) {
        self.cse_cache.clear();
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NumericAgg {
    pub count: u64,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
}

impl Default for NumericAgg {
    fn default() -> Self {
        Self {
            count: 0,
            sum: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }
}

#[derive(Debug, Clone)]
pub enum CompiledPredicate {
    EqNum(f64),
    NeNum(f64),
    Gt(f64),
    Ge(f64),
    Lt(f64),
    Le(f64),
    EqText(String),
    NeText(String),
    GtText(String),
    GeText(String),
    LtText(String),
    LeText(String),
    Wildcard(String),
    NotWildcard(String),
    EqBool(bool),
    NeBool(bool),
    EqError(CalcError),
    NeError(CalcError),
    IsEmptyOrBlank,
    IsTrulyBlank,
    NotTrulyBlank,
}

fn parse_num_crit(s: &str) -> Option<f64> {
    if s.is_empty() || s != s.trim() {
        let t = s.trim();
        if t.is_empty() {
            return None;
        }
        let n = t.parse::<f64>().ok()?;
        return if n.is_finite() { Some(n) } else { None };
    }
    let n = s.parse::<f64>().ok()?;
    if n.is_finite() {
        Some(n)
    } else {
        None
    }
}

fn parse_num_or_date_crit(s: &str, date_1904: bool) -> Option<f64> {
    if let Some(n) = parse_num_crit(s) {
        return Some(n);
    }
    let t = s.trim();
    if t.len() >= 6 && (t.contains('-') || t.contains('/')) && !t.contains('*') && !t.contains('?')
    {
        if let Ok(serial) = crate::fn_datetime::parse_datevalue(t, date_1904) {
            return Some(serial);
        }
    }
    None
}

impl CompiledPredicate {
    pub fn compile(criterion: &CellValue) -> Self {
        Self::compile_with_date_system(criterion, false)
    }

    pub fn compile_with_date_system(criterion: &CellValue, date_1904: bool) -> Self {
        match criterion {
            CellValue::Blank => CompiledPredicate::EqNum(0.0),
            CellValue::Number(n) => CompiledPredicate::EqNum(*n),
            CellValue::Bool(b) => CompiledPredicate::EqBool(*b),
            CellValue::Error(e) => CompiledPredicate::EqError(*e),
            CellValue::Text(s) => {
                if s.is_empty() {
                    return CompiledPredicate::IsEmptyOrBlank;
                }
                if let Some(rest) = s.strip_prefix(">=") {
                    return compile_rel_rhs(rest, RelKind::Ge, date_1904);
                } else if let Some(rest) = s.strip_prefix("<=") {
                    return compile_rel_rhs(rest, RelKind::Le, date_1904);
                } else if let Some(rest) = s.strip_prefix("<>") {
                    if rest.is_empty() {
                        return CompiledPredicate::NotTrulyBlank;
                    }
                    let rt = rest.trim();
                    if rt.eq_ignore_ascii_case("true") {
                        return CompiledPredicate::NeBool(true);
                    }
                    if rt.eq_ignore_ascii_case("false") {
                        return CompiledPredicate::NeBool(false);
                    }
                    if let Some(err) = CalcError::from_excel_str(&rt.to_ascii_uppercase()) {
                        return CompiledPredicate::NeError(err);
                    }
                    if let Some(n) = parse_num_or_date_crit(rest, date_1904) {
                        return CompiledPredicate::NeNum(n);
                    }
                    if rest.contains('*') || rest.contains('?') || rest.contains('~') {
                        return CompiledPredicate::NotWildcard(rest.to_owned());
                    }
                    return CompiledPredicate::NeText(rest.to_lowercase());
                } else if let Some(rest) = s.strip_prefix('>') {
                    return compile_rel_rhs(rest, RelKind::Gt, date_1904);
                } else if let Some(rest) = s.strip_prefix('<') {
                    return compile_rel_rhs(rest, RelKind::Lt, date_1904);
                } else if let Some(rest) = s.strip_prefix('=') {
                    if rest.is_empty() {
                        return CompiledPredicate::IsTrulyBlank;
                    }
                    return compile_eq_rhs(rest, date_1904);
                }
                compile_eq_rhs(s, date_1904)
            }
        }
    }

    #[inline]
    pub fn matches(&self, val: &CellValue) -> bool {
        match self {
            CompiledPredicate::EqNum(k) => match val {
                CellValue::Number(n) => (*n - *k).abs() <= 1e-12,
                CellValue::Text(s) => match parse_num_crit(s) {
                    Some(n) => (n - *k).abs() <= 1e-12,
                    None => false,
                },
                _ => false,
            },
            CompiledPredicate::NeNum(k) => match val {
                CellValue::Number(n) => (*n - *k).abs() > 1e-12,
                _ => true,
            },
            CompiledPredicate::Gt(k) => matches!(val, CellValue::Number(n) if *n > *k),
            CompiledPredicate::Ge(k) => matches!(val, CellValue::Number(n) if *n >= *k),
            CompiledPredicate::Lt(k) => matches!(val, CellValue::Number(n) if *n < *k),
            CompiledPredicate::Le(k) => matches!(val, CellValue::Number(n) if *n <= *k),
            CompiledPredicate::EqText(k) => match val {
                CellValue::Text(s) => s.to_lowercase() == *k,
                _ => false,
            },
            CompiledPredicate::NeText(k) => match val {
                CellValue::Text(s) => s.to_lowercase() != *k,
                _ => true,
            },
            CompiledPredicate::GtText(k) => match val {
                CellValue::Text(s) => s.to_lowercase() > *k,
                _ => false,
            },
            CompiledPredicate::GeText(k) => match val {
                CellValue::Text(s) => s.to_lowercase() >= *k,
                _ => false,
            },
            CompiledPredicate::LtText(k) => match val {
                CellValue::Text(s) => s.to_lowercase() < *k,
                _ => false,
            },
            CompiledPredicate::LeText(k) => match val {
                CellValue::Text(s) => s.to_lowercase() <= *k,
                _ => false,
            },
            CompiledPredicate::Wildcard(pat) => match val {
                CellValue::Text(s) => crate::fn_stat_text::excel_wildcard_match(pat, s),
                _ => false,
            },
            CompiledPredicate::NotWildcard(pat) => match val {
                CellValue::Text(s) => !crate::fn_stat_text::excel_wildcard_match(pat, s),
                _ => true,
            },
            CompiledPredicate::EqBool(b) => matches!(val, CellValue::Bool(v) if *v == *b),
            CompiledPredicate::NeBool(b) => match val {
                CellValue::Bool(v) => *v != *b,
                _ => true,
            },
            CompiledPredicate::EqError(e) => matches!(val, CellValue::Error(v) if *v == *e),
            CompiledPredicate::NeError(e) => match val {
                CellValue::Error(v) => *v != *e,
                _ => true,
            },
            CompiledPredicate::IsEmptyOrBlank => {
                val.is_blank() || matches!(val, CellValue::Text(s) if s.is_empty())
            }
            CompiledPredicate::IsTrulyBlank => val.is_blank(),
            CompiledPredicate::NotTrulyBlank => !val.is_blank(),
        }
    }

    #[inline]
    pub fn can_match_numeric_stripe(
        &self,
        numeric_count: u16,
        non_blank_count: u16,
        min: f64,
        max: f64,
    ) -> bool {
        match self {
            CompiledPredicate::Gt(k) => numeric_count > 0 && max > *k,
            CompiledPredicate::Ge(k) => numeric_count > 0 && max >= *k,
            CompiledPredicate::Lt(k) => numeric_count > 0 && min < *k,
            CompiledPredicate::Le(k) => numeric_count > 0 && min <= *k,
            CompiledPredicate::EqNum(k) => {
                (numeric_count > 0 && *k >= (min - 1e-11) && *k <= (max + 1e-11))
                    || (non_blank_count > numeric_count)
            }
            _ => true,
        }
    }
}

enum RelKind {
    Gt,
    Ge,
    Lt,
    Le,
}

fn compile_rel_rhs(rhs: &str, kind: RelKind, date_1904: bool) -> CompiledPredicate {
    if rhs.is_empty() {
        let lit = match kind {
            RelKind::Gt => ">",
            RelKind::Ge => ">=",
            RelKind::Lt => "<",
            RelKind::Le => "<=",
        };
        return CompiledPredicate::EqText(lit.to_owned());
    }
    if let Some(n) = parse_num_or_date_crit(rhs, date_1904) {
        return match kind {
            RelKind::Gt => CompiledPredicate::Gt(n),
            RelKind::Ge => CompiledPredicate::Ge(n),
            RelKind::Lt => CompiledPredicate::Lt(n),
            RelKind::Le => CompiledPredicate::Le(n),
        };
    }
    let low = rhs.to_lowercase();
    match kind {
        RelKind::Gt => CompiledPredicate::GtText(low),
        RelKind::Ge => CompiledPredicate::GeText(low),
        RelKind::Lt => CompiledPredicate::LtText(low),
        RelKind::Le => CompiledPredicate::LeText(low),
    }
}

fn compile_eq_rhs(rhs: &str, date_1904: bool) -> CompiledPredicate {
    let rt = rhs.trim();
    if rt.eq_ignore_ascii_case("true") {
        return CompiledPredicate::EqBool(true);
    }
    if rt.eq_ignore_ascii_case("false") {
        return CompiledPredicate::EqBool(false);
    }
    if let Some(err) = CalcError::from_excel_str(&rt.to_ascii_uppercase()) {
        return CompiledPredicate::EqError(err);
    }
    if let Some(n) = parse_num_or_date_crit(rhs, date_1904) {
        return CompiledPredicate::EqNum(n);
    }
    if rhs.contains('*') || rhs.contains('?') || rhs.contains('~') {
        return CompiledPredicate::Wildcard(rhs.to_owned());
    }
    CompiledPredicate::EqText(rhs.to_lowercase())
}

impl QueryPlanContext {
    pub fn new() -> Self {
        Self {
            rand_seed_state: 0x9E37_79B9_7F4A_7C15,
            ..Self::default()
        }
    }

    pub fn with_budget(budget: EvalBudget) -> Self {
        Self {
            budget,
            rand_seed_state: 0x9E37_79B9_7F4A_7C15,
            ..Self::default()
        }
    }

    #[inline]
    pub fn next_rand_unit(&mut self, salt: u64) -> f64 {
        if self.rand_seed_state == 0 {
            self.rand_seed_state = 0x9E37_79B9_7F4A_7C15;
        }
        self.rand_seed_state = self
            .rand_seed_state
            .wrapping_add(0x9E37_79B9_7F4A_7C15 ^ salt);
        let mut z = self.rand_seed_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    #[inline]
    pub fn get_cse(&mut self, fp: u64) -> Option<CellValue> {
        if let Some(v) = self.cse_cache.get(&fp) {
            self.stats.cse_hits += 1;
            Some(v.clone())
        } else {
            None
        }
    }

    #[inline]
    pub fn put_cse(&mut self, fp: u64, val: CellValue) {
        self.stats.cse_stores += 1;
        self.cse_cache.insert(fp, val);
    }

    pub fn aggregate_rect(
        &mut self,
        sheet: &SparseSheet,
        rect: CellRect,
        acc: &mut NumericAgg,
    ) -> Result<(), CalcError> {
        let ext = match sheet.extent() {
            Some(e) => e,
            None => return Ok(()),
        };
        let r1 = rect.min_row.max(ext.min_row);
        let r2 = rect.max_row.min(ext.max_row);
        let c1 = rect.min_col.max(ext.min_col);
        let c2 = rect.max_col.min(ext.max_col);
        if r1 > r2 || c1 > c2 {
            return Ok(());
        }

        if r2 - r1 >= 63 {
            for col in c1..=c2 {
                let first_stripe = (r1 - 1) >> 6;
                let last_stripe = (r2 - 1) >> 6;
                for s in first_stripe..=last_stripe {
                    let s_lo = (s << 6) + 1;
                    let s_hi = s_lo + 63;
                    if s_lo >= r1 && s_hi <= r2 {
                        if let Some(st) = sheet.peek_clean_stripe(col, s) {
                            if let Some(err) = st.first_error {
                                return Err(err);
                            }
                            self.stats.zone_stripes_fast += 1;
                            if st.numeric_count > 0 {
                                acc.count += st.numeric_count as u64;
                                acc.sum += st.sum;
                                if st.min < acc.min {
                                    acc.min = st.min;
                                }
                                if st.max > acc.max {
                                    acc.max = st.max;
                                }
                            }
                            continue;
                        }
                    }
                    let lo = s_lo.max(r1);
                    let hi = s_hi.min(r2);
                    for (_, cell) in sheet.iter_populated_in_rect(lo, col, hi, col) {
                        match &cell.value {
                            CellValue::Number(n) => {
                                acc.count += 1;
                                acc.sum += *n;
                                if *n < acc.min {
                                    acc.min = *n;
                                }
                                if *n > acc.max {
                                    acc.max = *n;
                                }
                            }
                            CellValue::Error(e) => return Err(*e),
                            _ => {}
                        }
                    }
                }
            }
            return Ok(());
        }

        for (_, cell) in sheet.iter_populated_in_rect(r1, c1, r2, c2) {
            match &cell.value {
                CellValue::Number(n) => {
                    acc.count += 1;
                    acc.sum += *n;
                    if *n < acc.min {
                        acc.min = *n;
                    }
                    if *n > acc.max {
                        acc.max = *n;
                    }
                }
                CellValue::Error(e) => return Err(*e),
                _ => {}
            }
        }
        Ok(())
    }

    pub fn filter_aggregate(
        &mut self,
        sum_col: Option<(&SparseSheet, u16)>,
        criteria: &[(&SparseSheet, u16, CompiledPredicate)],
        r1: u32,
        r2: u32,
    ) -> Result<(u64, f64), CalcError> {
        if criteria.is_empty() || r1 > r2 {
            return Ok((0, 0.0));
        }

        let all_match_blank = criteria
            .iter()
            .all(|(_, _, p)| p.matches(&CellValue::Blank));
        let mut max_pop_row = 0u32;
        for (sh, _, _) in criteria {
            if let Some(ext) = sh.extent() {
                max_pop_row = max_pop_row.max(ext.max_row);
            }
        }
        if let Some((s_sh, _)) = sum_col {
            if let Some(ext) = s_sh.extent() {
                max_pop_row = max_pop_row.max(ext.max_row);
            }
        }

        let scan_end = r2.min(max_pop_row);
        if r1 > scan_end {
            let tail_blanks = if all_match_blank && sum_col.is_none() {
                (r2 - r1 + 1) as u64
            } else {
                0
            };
            return Ok((tail_blanks, 0.0));
        }

        let (lead_sheet, lead_col, lead_pred) = &criteria[0];
        let lead_matches_blank = lead_pred.matches(&CellValue::Blank);
        let first_stripe = (r1 - 1) >> 6;
        let last_stripe = (scan_end - 1) >> 6;
        let mut count = 0u64;
        let mut sum = 0.0f64;

        for s in first_stripe..=last_stripe {
            let s_lo = ((s << 6) + 1).max(r1);
            let s_hi = ((s << 6) + 64).min(scan_end);

            if !lead_matches_blank {
                if let Some(st) = lead_sheet.peek_clean_stripe(*lead_col, s) {
                    if !lead_pred.can_match_numeric_stripe(
                        st.numeric_count,
                        st.non_blank_count,
                        st.min,
                        st.max,
                    ) {
                        self.stats.zone_stripes_pruned += 1;
                        continue;
                    }
                }
            }

            for row in s_lo..=s_hi {
                let mut matched = true;
                for (c_sheet, c_col, pred) in criteria {
                    let v = c_sheet.get_value(CellAddr { row, col: *c_col });
                    if !pred.matches(&v) {
                        matched = false;
                        break;
                    }
                }
                if matched {
                    if let Some((s_sheet, s_col)) = sum_col {
                        match s_sheet.get_value(CellAddr { row, col: s_col }) {
                            CellValue::Number(n) => {
                                count += 1;
                                sum += n;
                            }
                            CellValue::Error(e) => return Err(e),
                            _ => {}
                        }
                    } else {
                        count += 1;
                    }
                }
            }
        }

        if all_match_blank && sum_col.is_none() && r2 > scan_end {
            count += (r2 - scan_end) as u64;
        }

        Ok((count, sum))
    }

    pub fn aggregate_rect_fast(
        &mut self,
        sheet: &SparseSheet,
        rect: CellRect,
    ) -> Result<NumericAgg, CalcError> {
        let mut acc = NumericAgg::default();
        self.aggregate_rect(sheet, rect, &mut acc)?;
        Ok(acc)
    }

    pub fn probe_exact_col_match(
        &mut self,
        sheet_id: SheetId,
        sheet: &SparseSheet,
        col: u16,
        r1: u32,
        r2: u32,
        needle: &CellValue,
    ) -> Result<u32, CalcError> {
        let effective_needle = match needle {
            CellValue::Blank => CellValue::Number(0.0),
            other => other.clone(),
        };
        let key = LookupKey::from_cell_value(&effective_needle).ok_or(CalcError::NotAvailable)?;
        let index_id = (sheet_id, col, r1, r2);
        if let std::collections::hash_map::Entry::Vacant(e) = self.col_hash_indexes.entry(index_id)
        {
            self.stats.hash_index_builds += 1;
            let capped_r2 = sheet.extent().map(|e| r2.min(e.max_row)).unwrap_or(r1);
            let idx = if r1 <= capped_r2 {
                RobinHoodLookupIndex::build_from_sheet_col(sheet, col, r1, capped_r2)
            } else {
                RobinHoodLookupIndex::with_capacity(0)
            };
            e.insert(idx);
        }
        self.stats.hash_index_probes += 1;
        self.col_hash_indexes
            .get_mut(&index_id)
            .and_then(|idx| idx.probe_pair(&key).map(|(first, _)| first))
            .ok_or(CalcError::NotAvailable)
    }

    /// Probes the Robin-Hood index for the last occurrence (`search_mode = -1`).
    pub fn probe_exact_col_match_last(
        &mut self,
        sheet_id: SheetId,
        sheet: &SparseSheet,
        col: u16,
        r1: u32,
        r2: u32,
        needle: &CellValue,
    ) -> Result<u32, CalcError> {
        let effective_needle = match needle {
            CellValue::Blank => CellValue::Number(0.0),
            other => other.clone(),
        };
        let key = LookupKey::from_cell_value(&effective_needle).ok_or(CalcError::NotAvailable)?;
        let index_id = (sheet_id, col, r1, r2);
        if let std::collections::hash_map::Entry::Vacant(e) = self.col_hash_indexes.entry(index_id)
        {
            self.stats.hash_index_builds += 1;
            let capped_r2 = sheet.extent().map(|e| r2.min(e.max_row)).unwrap_or(r1);
            let idx = if r1 <= capped_r2 {
                RobinHoodLookupIndex::build_from_sheet_col(sheet, col, r1, capped_r2)
            } else {
                RobinHoodLookupIndex::with_capacity(0)
            };
            e.insert(idx);
        }
        self.stats.hash_index_probes += 1;
        self.col_hash_indexes
            .get_mut(&index_id)
            .and_then(|idx| idx.probe_pair(&key).map(|(_, last)| last))
            .ok_or(CalcError::NotAvailable)
    }
}
