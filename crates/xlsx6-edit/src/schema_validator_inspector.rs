use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId, SheetVisibility, StoredCell};

use crate::find_replace::CompiledPattern;
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Dominant value type inferred for a worksheet column during profiling or schema validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InferredColumnKind {
    Empty,
    Integer,
    Float,
    Boolean,
    Text,
    Mixed,
}

/// Statistical and type-inference profile summary for a single worksheet column.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnDataProfile {
    pub column_index: u16,
    pub header_name: String,
    pub inferred_kind: InferredColumnKind,
    pub total_rows: usize,
    pub null_count: usize,
    pub distinct_count: usize,
    pub error_count: usize,
    pub numeric_min: Option<f64>,
    pub numeric_max: Option<f64>,
    pub numeric_mean: Option<f64>,
    pub numeric_median: Option<f64>,
    pub min_text_len: Option<usize>,
    pub max_text_len: Option<usize>,
    pub outlier_rows_iqr: Vec<u32>,
}

/// Statistical threshold rule used to flag numeric outliers in a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlierMethod {
    TukeyIqr15,
    ZScore30,
}

/// Foreign-key reference pointing to a parent sheet and column header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeyRef {
    pub parent_sheet: String,
    pub parent_col_header: String,
}

/// Validation constraints (type, nullability, uniqueness, bounds, patterns, and FK) for one column.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSchemaRule {
    pub header_name: String,
    pub required_kind: Option<InferredColumnKind>,
    pub allow_nulls: bool,
    pub unique: bool,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub regex_pattern: Option<String>,
    pub allowed_enum_values: Option<Vec<String>>,
    pub foreign_key: Option<ForeignKeyRef>,
}

impl ColumnSchemaRule {
    /// Creates a non-null `ColumnSchemaRule` requiring values of type `kind`.
    pub fn required(header_name: impl Into<String>, kind: InferredColumnKind) -> Self {
        Self {
            header_name: header_name.into(),
            required_kind: Some(kind),
            allow_nulls: false,
            unique: false,
            min_value: None,
            max_value: None,
            regex_pattern: None,
            allowed_enum_values: None,
            foreign_key: None,
        }
    }
}

/// Declarative table schema contract checked against a worksheet range.
#[derive(Debug, Clone, PartialEq)]
pub struct TableSchemaContract {
    pub contract_name: String,
    pub columns: Vec<ColumnSchemaRule>,
    pub composite_primary_key: Vec<String>,
    pub reject_unknown_extra_columns: bool,
}

/// Specific schema rule breach detected during contract validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaViolationKind {
    MissingRequiredColumn(String),
    UnexpectedExtraColumn(String),
    NullDisallowed,
    TypeMismatch {
        expected: InferredColumnKind,
        actual: String,
    },
    DuplicateUniqueKey(String),
    OutOfNumericRange,
    RegexMismatch,
    DisallowedEnumValue(String),
    BrokenForeignKey {
        target_sheet: String,
        missing_key: String,
    },
}

/// Single schema violation with sheet, optional cell coordinate, column name, and failure kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaViolation {
    pub sheet: SheetId,
    pub addr: Option<CellAddr>,
    pub column_name: String,
    pub kind: SchemaViolationKind,
}

/// Masking strategy applied when redacting PII values during workbook sanitization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedactionStrategy {
    FixedMask,
    PartialMaskKeepEnds,
    DeterministicHashHex,
}

/// Policy flags controlling PII redaction and metadata purging during workbook sanitization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkbookSanitizerPolicy {
    pub redact_emails: bool,
    pub redact_credit_cards_luhn: bool,
    pub redact_phone_numbers: bool,
    pub purge_hidden_sheets: bool,
    pub purge_cell_notes: bool,
    pub strategy: RedactionStrategy,
}

impl Default for WorkbookSanitizerPolicy {
    fn default() -> Self {
        Self {
            redact_emails: true,
            redact_credit_cards_luhn: true,
            redact_phone_numbers: true,
            purge_hidden_sheets: false,
            purge_cell_notes: false,
            strategy: RedactionStrategy::PartialMaskKeepEnds,
        }
    }
}

/// Counts of redacted values and purged artifacts produced by `sanitize_workbook_sensitive_data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizationReport {
    pub redacted_cells: usize,
    pub emails_redacted: usize,
    pub credit_cards_redacted: usize,
    pub phones_redacted: usize,
    pub hidden_sheets_purged: usize,
    pub notes_purged: usize,
}

fn passes_luhn_check(digits: &[u8]) -> bool {
    if digits.len() < 13 || digits.len() > 19 {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for &d in digits.iter().rev() {
        let mut v = d as u32;
        if double {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
        double = !double;
    }
    sum > 0 && (sum % 10) == 0
}

fn looks_like_email(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.contains(char::is_whitespace) || trimmed.len() < 5 {
        return false;
    }
    let parts: Vec<&str> = trimmed.split('@').collect();
    if parts.len() != 2 {
        return false;
    }
    let (local, domain) = (parts[0], parts[1]);
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

fn looks_like_credit_card(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed
        .chars()
        .any(|c| !c.is_ascii_digit() && c != ' ' && c != '-')
    {
        return false;
    }
    let digits: Vec<u8> = trimmed
        .chars()
        .filter(|c| c.is_ascii_digit())
        .map(|c| (c as u8) - b'0')
        .collect();
    passes_luhn_check(&digits)
}

fn looks_like_phone_number(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed
        .chars()
        .any(|c| !c.is_ascii_digit() && !matches!(c, '+' | '-' | '(' | ')' | ' ' | '.'))
    {
        return false;
    }
    let has_phone_punct = trimmed.chars().any(|c| matches!(c, '+' | '-' | '(' | ')'));
    let digit_cnt = trimmed.chars().filter(|c| c.is_ascii_digit()).count();
    has_phone_punct && (10..=15).contains(&digit_cnt)
}

fn apply_redaction(raw: &str, tag: &str, strategy: RedactionStrategy) -> String {
    match strategy {
        RedactionStrategy::FixedMask => format!("[REDACTED_{}]", tag),
        RedactionStrategy::PartialMaskKeepEnds => {
            let chars: Vec<char> = raw.trim().chars().collect();
            if chars.len() <= 4 {
                "****".to_owned()
            } else {
                let head: String = chars[..2].iter().collect();
                let tail: String = chars[chars.len() - 2..].iter().collect();
                format!("{}***{}", head, tail)
            }
        }
        RedactionStrategy::DeterministicHashHex => {
            let digest = crate::sha256_digest(raw.trim().as_bytes());
            let mut hex = String::with_capacity(16);
            for &b in &digest[..8] {
                let _ = write!(hex, "{:02x}", b);
            }
            format!("{}_{}", tag.to_lowercase(), hex)
        }
    }
}

fn norm_cell_key(v: &CellValue) -> String {
    match v {
        CellValue::Blank => String::new(),
        CellValue::Number(n) if n.is_finite() => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{:.10}", n + 0.0)
            }
        }
        CellValue::Number(_) => "#NUM!".to_owned(),
        CellValue::Text(s) => s.trim().to_owned(),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.as_excel_str().to_owned(),
    }
}

impl WorkbookEngine {
    /// Profiles every column in `rect`, computing inferred types, null counts, distinct counts, and numeric stats.
    pub fn profile_range_columns(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
    ) -> Result<Vec<ColumnDataProfile>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let start_r = if has_headers && rect.min_row < rect.max_row {
            rect.min_row + 1
        } else {
            rect.min_row
        };
        let total_rows = if start_r <= rect.max_row {
            (rect.max_row - start_r + 1) as usize
        } else {
            0
        };

        let mut profiles = Vec::with_capacity((rect.max_col - rect.min_col + 1) as usize);

        for c in rect.min_col..=rect.max_col {
            let header_name = if has_headers {
                let s = norm_cell_key(&sh.get_value(CellAddr {
                    row: rect.min_row,
                    col: c,
                }));
                if s.is_empty() {
                    format!("Column{}", c - rect.min_col + 1)
                } else {
                    s
                }
            } else {
                format!("Column{}", c - rect.min_col + 1)
            };

            let mut null_count = 0usize;
            let mut err_count = 0usize;
            let mut int_cnt = 0usize;
            let mut float_cnt = 0usize;
            let mut bool_cnt = 0usize;
            let mut txt_cnt = 0usize;
            let mut distinct = HashSet::new();
            let mut nums_with_rows: Vec<(f64, u32)> = Vec::new();
            let mut min_tlen: Option<usize> = None;
            let mut max_tlen: Option<usize> = None;

            for r in start_r..=rect.max_row {
                let v = sh.get_value(CellAddr { row: r, col: c });
                match v {
                    CellValue::Blank => {
                        null_count += 1;
                    }
                    CellValue::Error(e) => {
                        err_count += 1;
                        distinct.insert(format!("E:{}", e.as_excel_str()));
                    }
                    CellValue::Bool(b) => {
                        bool_cnt += 1;
                        distinct.insert(format!("B:{}", b));
                    }
                    CellValue::Number(n) if n.is_finite() => {
                        if n.fract() == 0.0 {
                            int_cnt += 1;
                        } else {
                            float_cnt += 1;
                        }
                        distinct.insert(format!("N:{:.11}", n + 0.0));
                        nums_with_rows.push((n, r));
                    }
                    CellValue::Number(_) => {
                        err_count += 1;
                    }
                    CellValue::Text(s) => {
                        txt_cnt += 1;
                        let clen = s.chars().count();
                        min_tlen = Some(min_tlen.map_or(clen, |m| m.min(clen)));
                        max_tlen = Some(max_tlen.map_or(clen, |m| m.max(clen)));
                        distinct.insert(format!("T:{}", s));
                    }
                }
            }

            let non_null = int_cnt + float_cnt + bool_cnt + txt_cnt;
            let inferred_kind = if non_null == 0 {
                InferredColumnKind::Empty
            } else if int_cnt == non_null {
                InferredColumnKind::Integer
            } else if int_cnt + float_cnt == non_null {
                InferredColumnKind::Float
            } else if bool_cnt == non_null {
                InferredColumnKind::Boolean
            } else if txt_cnt == non_null {
                InferredColumnKind::Text
            } else {
                InferredColumnKind::Mixed
            };

            let mut sorted_nums: Vec<f64> = nums_with_rows.iter().map(|p| p.0).collect();
            sorted_nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

            let (n_min, n_max, n_mean, n_med, outliers) = if sorted_nums.is_empty() {
                (None, None, None, None, Vec::new())
            } else {
                let len = sorted_nums.len();
                let mean = sorted_nums.iter().sum::<f64>() / (len as f64);
                let med = if len % 2 == 1 {
                    sorted_nums[len / 2]
                } else {
                    0.5 * (sorted_nums[len / 2 - 1] + sorted_nums[len / 2])
                };
                let mut outlier_rows = Vec::new();
                if len >= 4 {
                    let q1 = sorted_nums[len / 4];
                    let q3 = sorted_nums[(3 * len) / 4];
                    let iqr = q3 - q1;
                    let lo_fence = q1 - 1.5 * iqr;
                    let hi_fence = q3 + 1.5 * iqr;
                    for &(nv, rw) in &nums_with_rows {
                        if nv < lo_fence || nv > hi_fence {
                            outlier_rows.push(rw);
                        }
                    }
                }
                (
                    sorted_nums.first().copied(),
                    sorted_nums.last().copied(),
                    Some(mean),
                    Some(med),
                    outlier_rows,
                )
            };

            profiles.push(ColumnDataProfile {
                column_index: c,
                header_name,
                inferred_kind,
                total_rows,
                null_count,
                distinct_count: distinct.len(),
                error_count: err_count,
                numeric_min: n_min,
                numeric_max: n_max,
                numeric_mean: n_mean,
                numeric_median: n_med,
                min_text_len: min_tlen,
                max_text_len: max_tlen,
                outlier_rows_iqr: outliers,
            });
        }

        Ok(profiles)
    }

    /// Detects numeric outlier cells in `col_rect` using the chosen `OutlierMethod`.
    pub fn detect_column_outliers(
        &self,
        sheet: impl IntoSheetSelector,
        col_rect: CellRect,
        has_header: bool,
        method: OutlierMethod,
    ) -> Result<Vec<(CellAddr, f64)>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let r0 = if has_header {
            col_rect.min_row + 1
        } else {
            col_rect.min_row
        };
        let mut pts: Vec<(CellAddr, f64)> = Vec::new();
        for r in r0..=col_rect.max_row {
            let addr = CellAddr {
                row: r,
                col: col_rect.min_col,
            };
            if let CellValue::Number(n) = sh.get_value(addr) {
                if n.is_finite() {
                    pts.push((addr, n));
                }
            }
        }
        if pts.len() < 4 {
            return Ok(Vec::new());
        }

        match method {
            OutlierMethod::TukeyIqr15 => {
                let mut vals: Vec<f64> = pts.iter().map(|p| p.1).collect();
                vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let n = vals.len();
                let q1 = vals[n / 4];
                let q3 = vals[(3 * n) / 4];
                let iqr = q3 - q1;
                let lo = q1 - 1.5 * iqr;
                let hi = q3 + 1.5 * iqr;
                Ok(pts.into_iter().filter(|&(_, v)| v < lo || v > hi).collect())
            }
            OutlierMethod::ZScore30 => {
                let nf = pts.len() as f64;
                let mean = pts.iter().map(|p| p.1).sum::<f64>() / nf;
                let std = (pts.iter().map(|p| (p.1 - mean).powi(2)).sum::<f64>() / nf).sqrt();
                if std < 1e-15 {
                    return Ok(Vec::new());
                }
                Ok(pts
                    .into_iter()
                    .filter(|&(_, v)| ((v - mean) / std).abs() > 3.0)
                    .collect())
            }
        }
    }

    /// Validates a worksheet range against `contract` and returns all `SchemaViolation` findings.
    pub fn validate_range_against_schema_contract(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        contract: &TableSchemaContract,
    ) -> Result<Vec<SchemaViolation>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let mut violations = Vec::new();

        let mut header_to_col: HashMap<String, (u16, String)> = HashMap::new();
        for c in rect.min_col..=rect.max_col {
            let h = norm_cell_key(&sh.get_value(CellAddr {
                row: rect.min_row,
                col: c,
            }));
            if !h.is_empty() {
                header_to_col.insert(h.to_uppercase(), (c, h));
            }
        }

        if contract.reject_unknown_extra_columns {
            for (c, actual_h) in header_to_col.values() {
                if !contract
                    .columns
                    .iter()
                    .any(|rl| rl.header_name.eq_ignore_ascii_case(actual_h))
                {
                    violations.push(SchemaViolation {
                        sheet: sid,
                        addr: Some(CellAddr {
                            row: rect.min_row,
                            col: *c,
                        }),
                        column_name: actual_h.clone(),
                        kind: SchemaViolationKind::UnexpectedExtraColumn(actual_h.clone()),
                    });
                }
            }
        }

        for rule in &contract.columns {
            let col = match header_to_col.get(&rule.header_name.to_uppercase()) {
                Some(&(c, _)) => c,
                None => {
                    violations.push(SchemaViolation {
                        sheet: sid,
                        addr: None,
                        column_name: rule.header_name.clone(),
                        kind: SchemaViolationKind::MissingRequiredColumn(rule.header_name.clone()),
                    });
                    continue;
                }
            };

            let compiled_rx = match &rule.regex_pattern {
                Some(pat) => Some(CompiledPattern::compile(pat, true)?),
                None => None,
            };

            let fk_set: Option<HashSet<String>> = match &rule.foreign_key {
                Some(fk) => {
                    let p_sid = self
                        .sheet_id(&fk.parent_sheet)
                        .ok_or_else(|| EngineError::SheetNotFound(fk.parent_sheet.clone()))?;
                    let p_sh = &self.sheets[p_sid.0 as usize];
                    let ext = p_sh.extent();
                    let mut keys = HashSet::new();
                    if let Some(ex) = ext {
                        let mut p_col = None;
                        for pc in ex.min_col..=ex.max_col {
                            let ph = norm_cell_key(&p_sh.get_value(CellAddr {
                                row: ex.min_row,
                                col: pc,
                            }));
                            if ph.eq_ignore_ascii_case(&fk.parent_col_header) {
                                p_col = Some(pc);
                                break;
                            }
                        }
                        if let Some(pc) = p_col {
                            for pr in (ex.min_row + 1)..=ex.max_row {
                                let k =
                                    norm_cell_key(&p_sh.get_value(CellAddr { row: pr, col: pc }));
                                if !k.is_empty() {
                                    keys.insert(k);
                                }
                            }
                        }
                    }
                    Some(keys)
                }
                None => None,
            };

            let mut seen_unique: HashSet<String> = HashSet::new();

            for r in (rect.min_row + 1)..=rect.max_row {
                let addr = CellAddr { row: r, col };
                let val = sh.get_value(addr);

                if val.is_blank() {
                    if !rule.allow_nulls {
                        violations.push(SchemaViolation {
                            sheet: sid,
                            addr: Some(addr),
                            column_name: rule.header_name.clone(),
                            kind: SchemaViolationKind::NullDisallowed,
                        });
                    }
                    continue;
                }

                if let Some(req_kind) = rule.required_kind {
                    let type_ok = match (req_kind, &val) {
                        (InferredColumnKind::Integer, CellValue::Number(n)) => {
                            n.is_finite() && n.fract() == 0.0
                        }
                        (InferredColumnKind::Float, CellValue::Number(n)) => n.is_finite(),
                        (InferredColumnKind::Boolean, CellValue::Bool(_)) => true,
                        (InferredColumnKind::Text, CellValue::Text(_)) => true,
                        (InferredColumnKind::Mixed, _) => !matches!(val, CellValue::Error(_)),
                        _ => false,
                    };
                    if !type_ok {
                        violations.push(SchemaViolation {
                            sheet: sid,
                            addr: Some(addr),
                            column_name: rule.header_name.clone(),
                            kind: SchemaViolationKind::TypeMismatch {
                                expected: req_kind,
                                actual: norm_cell_key(&val),
                            },
                        });
                        continue;
                    }
                }

                let key_str = norm_cell_key(&val);
                if rule.unique && !seen_unique.insert(key_str.clone()) {
                    violations.push(SchemaViolation {
                        sheet: sid,
                        addr: Some(addr),
                        column_name: rule.header_name.clone(),
                        kind: SchemaViolationKind::DuplicateUniqueKey(key_str.clone()),
                    });
                }

                if let CellValue::Number(n) = val {
                    if rule.min_value.is_some_and(|lo| n < lo)
                        || rule.max_value.is_some_and(|hi| n > hi)
                    {
                        violations.push(SchemaViolation {
                            sheet: sid,
                            addr: Some(addr),
                            column_name: rule.header_name.clone(),
                            kind: SchemaViolationKind::OutOfNumericRange,
                        });
                    }
                }

                if let Some(ref rx) = compiled_rx {
                    let matched_full = rx
                        .find_first(&key_str)
                        .is_some_and(|sp| sp.start == 0 && sp.end == key_str.len());
                    if !matched_full {
                        violations.push(SchemaViolation {
                            sheet: sid,
                            addr: Some(addr),
                            column_name: rule.header_name.clone(),
                            kind: SchemaViolationKind::RegexMismatch,
                        });
                    }
                }

                if let Some(ref enums) = rule.allowed_enum_values {
                    if !enums.iter().any(|e| e.eq_ignore_ascii_case(&key_str)) {
                        violations.push(SchemaViolation {
                            sheet: sid,
                            addr: Some(addr),
                            column_name: rule.header_name.clone(),
                            kind: SchemaViolationKind::DisallowedEnumValue(key_str.clone()),
                        });
                    }
                }

                if let (Some(ref fk), Some(ref allowed_fk)) = (&rule.foreign_key, &fk_set) {
                    if !allowed_fk.contains(&key_str) {
                        violations.push(SchemaViolation {
                            sheet: sid,
                            addr: Some(addr),
                            column_name: rule.header_name.clone(),
                            kind: SchemaViolationKind::BrokenForeignKey {
                                target_sheet: fk.parent_sheet.clone(),
                                missing_key: key_str,
                            },
                        });
                    }
                }
            }
        }

        if !contract.composite_primary_key.is_empty() {
            let pk_cols: Vec<u16> = contract
                .composite_primary_key
                .iter()
                .filter_map(|nm| header_to_col.get(&nm.to_uppercase()).map(|p| p.0))
                .collect();
            if pk_cols.len() == contract.composite_primary_key.len() {
                let mut seen_pk: HashSet<String> = HashSet::new();
                for r in (rect.min_row + 1)..=rect.max_row {
                    let tuple_s = pk_cols
                        .iter()
                        .map(|&c| norm_cell_key(&sh.get_value(CellAddr { row: r, col: c })))
                        .collect::<Vec<_>>()
                        .join("|");
                    if !tuple_s.replace('|', "").is_empty() && !seen_pk.insert(tuple_s.clone()) {
                        violations.push(SchemaViolation {
                            sheet: sid,
                            addr: Some(CellAddr {
                                row: r,
                                col: pk_cols[0],
                            }),
                            column_name: contract.composite_primary_key.join("+"),
                            kind: SchemaViolationKind::DuplicateUniqueKey(tuple_s),
                        });
                    }
                }
            }
        }

        Ok(violations)
    }

    /// Redacts PII and purges hidden sheets or notes across the workbook according to `policy`.
    pub fn sanitize_workbook_sensitive_data(
        &mut self,
        policy: WorkbookSanitizerPolicy,
    ) -> Result<SanitizationReport, EngineError> {
        self.run_checkpointed_edit(|eng| {
            let mut report = SanitizationReport {
                redacted_cells: 0,
                emails_redacted: 0,
                credit_cards_redacted: 0,
                phones_redacted: 0,
                hidden_sheets_purged: 0,
                notes_purged: 0,
            };

            if policy.purge_hidden_sheets {
                let visible_cnt = eng
                    .sheets
                    .iter()
                    .filter(|s| s.visibility == SheetVisibility::Visible)
                    .count();
                if visible_cnt >= 1 {
                    let mut idx = eng.sheets.len();
                    while idx > 0 {
                        idx -= 1;
                        if eng.sheets[idx].visibility != SheetVisibility::Visible
                            && eng.sheets.len() > 1
                        {
                            let _ = eng.delete_sheet(SheetId(idx as u16));
                            report.hidden_sheets_purged += 1;
                        }
                    }
                }
            }

            if policy.purge_cell_notes {
                report.notes_purged = eng.editor_meta.cell_notes.len();
                eng.editor_meta.cell_notes.clear();
            }

            for s_idx in 0..eng.sheets.len() {
                let text_coords: Vec<(CellAddr, String)> = eng.sheets[s_idx]
                    .iter_all_rows()
                    .into_iter()
                    .flat_map(|(r, cells)| {
                        cells.into_iter().filter_map(move |(c, sc)| {
                            if sc.raw_formula.is_some() || sc.is_spill_ghost {
                                return None;
                            }
                            match &sc.value {
                                CellValue::Text(s) => {
                                    Some((CellAddr { row: r, col: c }, s.clone()))
                                }
                                _ => None,
                            }
                        })
                    })
                    .collect();

                for (addr, txt) in text_coords {
                    let replacement = if policy.redact_emails && looks_like_email(&txt) {
                        report.emails_redacted += 1;
                        Some(apply_redaction(&txt, "EMAIL", policy.strategy))
                    } else if policy.redact_credit_cards_luhn && looks_like_credit_card(&txt) {
                        report.credit_cards_redacted += 1;
                        Some(apply_redaction(&txt, "CARD", policy.strategy))
                    } else if policy.redact_phone_numbers && looks_like_phone_number(&txt) {
                        report.phones_redacted += 1;
                        Some(apply_redaction(&txt, "PHONE", policy.strategy))
                    } else {
                        None
                    };

                    if let Some(masked) = replacement {
                        if let Some(existing) = eng.sheets[s_idx].get(addr).cloned() {
                            eng.sheets[s_idx].set_cell(
                                addr,
                                StoredCell {
                                    value: CellValue::Text(masked),
                                    ..existing
                                },
                            );
                            report.redacted_cells += 1;
                        }
                    }
                }
            }

            if report.redacted_cells > 0 {
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(report)
        })
    }
}
