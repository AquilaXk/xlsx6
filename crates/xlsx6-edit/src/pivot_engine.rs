#![allow(clippy::needless_range_loop)]
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use xlsx6_grid::{
    apply_single_dxf, lookup_builtin_table_or_pivot_style, serial_to_ymd_with_system, CellAddr,
    CellRect, CellValue, DateSystem, DxfCascadeMask, SheetId, StoredCell, Style,
    TableStyleElementKind,
};

use crate::{EngineError, WorkbookEngine};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PivotSource {
    Range { sheet: SheetId, rect: CellRect },
    Table { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PivotSummaryFn {
    Sum,
    Count,
    Average,
    Max,
    Min,
    Product,
    CountNums,
    StdDev,
    StdDevP,
    Var,
    VarP,
}

impl PivotSummaryFn {
    pub fn default_caption_prefix(self) -> &'static str {
        match self {
            PivotSummaryFn::Sum => "Sum of ",
            PivotSummaryFn::Count => "Count of ",
            PivotSummaryFn::Average => "Average of ",
            PivotSummaryFn::Max => "Max of ",
            PivotSummaryFn::Min => "Min of ",
            PivotSummaryFn::Product => "Product of ",
            PivotSummaryFn::CountNums => "Count Numbers of ",
            PivotSummaryFn::StdDev => "StdDev of ",
            PivotSummaryFn::StdDevP => "StdDevp of ",
            PivotSummaryFn::Var => "Var of ",
            PivotSummaryFn::VarP => "Varp of ",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowValuesAs {
    Normal,
    PercentOfGrandTotal,
    PercentOfColumnTotal,
    PercentOfRowTotal,
    PercentOfParentRow,
    DifferenceFrom {
        base_field: String,
        base_item: PivotBaseItem,
    },
    PercentDifferenceFrom {
        base_field: String,
        base_item: PivotBaseItem,
    },
    RunningTotalIn {
        base_field: String,
    },
    Index,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PivotBaseItem {
    Specific(String),
    Previous,
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateBucketKind {
    Years,
    Quarters,
    Months,
    Days,
    Hours,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumericBinSpec {
    pub start: f64,
    pub end: f64,
    pub step: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldBucketing {
    None,
    Date(DateBucketKind),
    NumericBins(NumericBinSpec),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PivotFieldSortMode {
    Ascending,
    Descending,
    ByValueAsc(usize),
    ByValueDesc(usize),
    CustomList(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotLayoutForm {
    Compact,
    Outline,
    Tabular,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PivotAxisField {
    pub field_name: String,
    pub caption: Option<String>,
    pub sort_mode: PivotFieldSortMode,
    pub bucketing: FieldBucketing,
    pub allowed_items: Option<HashSet<String>>,
    pub show_subtotals: bool,
    pub top_n_by_value: Option<(usize, usize, bool)>,
}

impl PivotAxisField {
    pub fn new(field_name: impl Into<String>) -> Self {
        Self {
            field_name: field_name.into(),
            caption: None,
            sort_mode: PivotFieldSortMode::Ascending,
            bucketing: FieldBucketing::None,
            allowed_items: None,
            show_subtotals: true,
            top_n_by_value: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotFilterField {
    pub field_name: String,
    pub selected_items: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotValueField {
    pub field_name: String,
    pub caption: Option<String>,
    pub summary_fn: PivotSummaryFn,
    pub show_values_as: ShowValuesAs,
    pub num_fmt: Option<String>,
}

impl PivotValueField {
    pub fn new(field_name: impl Into<String>, summary_fn: PivotSummaryFn) -> Self {
        Self {
            field_name: field_name.into(),
            caption: None,
            summary_fn,
            show_values_as: ShowValuesAs::Normal,
            num_fmt: None,
        }
    }

    pub fn effective_caption(&self) -> String {
        match &self.caption {
            Some(c) if !c.trim().is_empty() => c.clone(),
            _ => format!(
                "{}{}",
                self.summary_fn.default_caption_prefix(),
                self.field_name
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalculatedPivotField {
    pub name: String,
    pub formula: String,
    pub num_fmt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotSlicerSpec {
    pub name: String,
    pub field_name: String,
    pub active_items: Option<BTreeSet<String>>,
    pub linked_pivots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PivotTableSpec {
    pub name: String,
    pub source: PivotSource,
    pub target_sheet: SheetId,
    pub target_top_left: CellAddr,
    pub row_fields: Vec<PivotAxisField>,
    pub col_fields: Vec<PivotAxisField>,
    pub filter_fields: Vec<PivotFilterField>,
    pub value_fields: Vec<PivotValueField>,
    pub calculated_fields: Vec<CalculatedPivotField>,
    pub layout_form: PivotLayoutForm,
    pub show_row_grand_totals: bool,
    pub show_col_grand_totals: bool,
    pub style_name: String,
    pub empty_cell_display: Option<String>,
}

impl PivotTableSpec {
    pub fn new(
        name: impl Into<String>,
        source: PivotSource,
        target_sheet: SheetId,
        target_top_left: CellAddr,
    ) -> Self {
        Self {
            name: name.into(),
            source,
            target_sheet,
            target_top_left,
            row_fields: Vec::new(),
            col_fields: Vec::new(),
            filter_fields: Vec::new(),
            value_fields: Vec::new(),
            calculated_fields: Vec::new(),
            layout_form: PivotLayoutForm::Tabular,
            show_row_grand_totals: true,
            show_col_grand_totals: true,
            style_name: "PivotStyleMedium9".to_owned(),
            empty_cell_display: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BucketKey {
    sort_rank: i64,
    label: String,
}

impl PartialOrd for BucketKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BucketKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.sort_rank
            .cmp(&other.sort_rank)
            .then_with(|| self.label.to_lowercase().cmp(&other.label.to_lowercase()))
            .then_with(|| self.label.cmp(&other.label))
    }
}

#[derive(Debug, Clone, Default)]
struct MetricAccumulator {
    total_count: usize,
    numeric_vals: Vec<f64>,
}

impl MetricAccumulator {
    fn push(&mut self, val: &CellValue) {
        if !val.is_blank() {
            self.total_count += 1;
        }
        if let CellValue::Number(n) = val {
            if n.is_finite() {
                self.numeric_vals.push(*n);
            }
        }
    }

    fn evaluate(&self, summary: PivotSummaryFn) -> Option<f64> {
        match summary {
            PivotSummaryFn::Count => Some(self.total_count as f64),
            PivotSummaryFn::CountNums => Some(self.numeric_vals.len() as f64),
            PivotSummaryFn::Sum => {
                if self.numeric_vals.is_empty() {
                    None
                } else {
                    Some(self.numeric_vals.iter().sum())
                }
            }
            PivotSummaryFn::Average => {
                if self.numeric_vals.is_empty() {
                    None
                } else {
                    Some(self.numeric_vals.iter().sum::<f64>() / (self.numeric_vals.len() as f64))
                }
            }
            PivotSummaryFn::Max => {
                if self.numeric_vals.is_empty() {
                    None
                } else {
                    Some(
                        self.numeric_vals
                            .iter()
                            .copied()
                            .fold(f64::NEG_INFINITY, f64::max),
                    )
                }
            }
            PivotSummaryFn::Min => {
                if self.numeric_vals.is_empty() {
                    None
                } else {
                    Some(
                        self.numeric_vals
                            .iter()
                            .copied()
                            .fold(f64::INFINITY, f64::min),
                    )
                }
            }
            PivotSummaryFn::Product => {
                if self.numeric_vals.is_empty() {
                    None
                } else {
                    Some(self.numeric_vals.iter().product())
                }
            }
            PivotSummaryFn::Var => {
                let n = self.numeric_vals.len();
                if n < 2 {
                    None
                } else {
                    let mean = self.numeric_vals.iter().sum::<f64>() / (n as f64);
                    let ss: f64 = self.numeric_vals.iter().map(|&x| (x - mean).powi(2)).sum();
                    Some(ss / ((n - 1) as f64))
                }
            }
            PivotSummaryFn::VarP => {
                let n = self.numeric_vals.len();
                if n == 0 {
                    None
                } else {
                    let mean = self.numeric_vals.iter().sum::<f64>() / (n as f64);
                    let ss: f64 = self.numeric_vals.iter().map(|&x| (x - mean).powi(2)).sum();
                    Some(ss / (n as f64))
                }
            }
            PivotSummaryFn::StdDev => self.evaluate(PivotSummaryFn::Var).map(|v| v.sqrt()),
            PivotSummaryFn::StdDevP => self.evaluate(PivotSummaryFn::VarP).map(|v| v.sqrt()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedPivotRow {
    pub keys: Vec<String>,
    pub is_subtotal: bool,
    pub subtotal_depth: Option<usize>,
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedPivotCube {
    pub pivot_name: String,
    pub source_row_count: usize,
    pub filtered_row_count: usize,
    pub row_field_headers: Vec<String>,
    pub col_key_tuples: Vec<Vec<String>>,
    pub metric_captions: Vec<String>,
    pub rows: Vec<EvaluatedPivotRow>,
    pub grand_total_values: Vec<Option<f64>>,
}

fn bucket_cell_value(val: &CellValue, bucketing: &FieldBucketing, ds: DateSystem) -> BucketKey {
    match bucketing {
        FieldBucketing::None => match val {
            CellValue::Blank => BucketKey {
                sort_rank: i64::MAX - 1,
                label: "(blank)".to_owned(),
            },
            CellValue::Number(n) if n.is_finite() => {
                let lbl = if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{}", n)
                };
                BucketKey {
                    sort_rank: (*n * 1_000.0) as i64,
                    label: lbl,
                }
            }
            CellValue::Text(s) => BucketKey {
                sort_rank: 0,
                label: s.clone(),
            },
            CellValue::Bool(b) => BucketKey {
                sort_rank: if *b { 2 } else { 1 },
                label: if *b { "TRUE" } else { "FALSE" }.to_owned(),
            },
            CellValue::Error(e) => BucketKey {
                sort_rank: i64::MAX,
                label: e.as_excel_str().to_owned(),
            },
            CellValue::Number(_) => BucketKey {
                sort_rank: i64::MAX,
                label: "#NUM!".to_owned(),
            },
        },
        FieldBucketing::Date(kind) => {
            if let CellValue::Number(serial) = val {
                if serial.is_finite() && *serial >= 0.0 {
                    if let Ok((y, m, d)) = serial_to_ymd_with_system(*serial, ds) {
                        let frac = serial - serial.floor();
                        let hour = ((frac * 24.0 + 1e-9).floor() as i64).clamp(0, 23);
                        return match kind {
                            DateBucketKind::Years => BucketKey {
                                sort_rank: y as i64,
                                label: format!("{}", y),
                            },
                            DateBucketKind::Quarters => {
                                let q = ((m - 1) / 3) + 1;
                                BucketKey {
                                    sort_rank: (y as i64) * 10 + (q as i64),
                                    label: format!("{}-Q{}", y, q),
                                }
                            }
                            DateBucketKind::Months => {
                                let m_names = [
                                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep",
                                    "Oct", "Nov", "Dec",
                                ];
                                let mn = m_names
                                    .get((m.saturating_sub(1)) as usize)
                                    .copied()
                                    .unwrap_or("Jan");
                                BucketKey {
                                    sort_rank: (y as i64) * 100 + (m as i64),
                                    label: format!("{}-{:02} ({})", y, m, mn),
                                }
                            }
                            DateBucketKind::Days => BucketKey {
                                sort_rank: (y as i64) * 10_000 + (m as i64) * 100 + (d as i64),
                                label: format!("{:04}-{:02}-{:02}", y, m, d),
                            },
                            DateBucketKind::Hours => BucketKey {
                                sort_rank: hour,
                                label: format!("{:02}:00", hour),
                            },
                        };
                    }
                }
            }
            bucket_cell_value(val, &FieldBucketing::None, ds)
        }
        FieldBucketing::NumericBins(bin) => {
            if let CellValue::Number(v) = val {
                if v.is_finite() && bin.step > 0.0 {
                    if *v < bin.start {
                        return BucketKey {
                            sort_rank: i64::MIN + 1,
                            label: format!("<{}", bin.start),
                        };
                    }
                    if *v >= bin.end {
                        return BucketKey {
                            sort_rank: i64::MAX - 2,
                            label: format!(">={}", bin.end),
                        };
                    }
                    let idx = ((*v - bin.start) / bin.step).floor() as i64;
                    let lo = bin.start + (idx as f64) * bin.step;
                    let hi = (lo + bin.step).min(bin.end);
                    return BucketKey {
                        sort_rank: idx,
                        label: format!("{}-{}", lo, hi),
                    };
                }
            }
            bucket_cell_value(val, &FieldBucketing::None, ds)
        }
    }
}

#[derive(Debug, Clone)]
enum CalcToken {
    Num(f64),
    Field(String),
    Op(char),
    LParen,
    RParen,
}

fn tokenize_calc_pivot_formula(
    formula: &str,
    known_fields: &[String],
) -> Result<Vec<CalcToken>, String> {
    let s = formula.trim().trim_start_matches('=');
    let chars: Vec<char> = s.chars().collect();
    let mut sorted_fields: Vec<&String> = known_fields.iter().collect();
    sorted_fields.sort_by_key(|b| std::cmp::Reverse(b.len()));

    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '\'' || ch == '[' {
            let close = if ch == '\'' { '\'' } else { ']' };
            i += 1;
            let mut name = String::new();
            while i < chars.len() && chars[i] != close {
                name.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err("unclosed field quote in calculated pivot formula".to_owned());
            }
            i += 1;
            out.push(CalcToken::Field(name.trim().to_owned()));
            continue;
        }
        if ch == '(' {
            out.push(CalcToken::LParen);
            i += 1;
            continue;
        }
        if ch == ')' {
            out.push(CalcToken::RParen);
            i += 1;
            continue;
        }
        if matches!(ch, '+' | '-' | '*' | '/' | '^') {
            let is_unary = ch == '-'
                && (out.is_empty()
                    || matches!(out.last(), Some(CalcToken::Op(_)) | Some(CalcToken::LParen)));
            if is_unary {
                out.push(CalcToken::Num(0.0));
                out.push(CalcToken::Op('-'));
            } else {
                out.push(CalcToken::Op(ch));
            }
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            let mut num_s = String::new();
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                num_s.push(chars[i]);
                i += 1;
            }
            let v: f64 = num_s
                .parse()
                .map_err(|_| format!("invalid number '{}' in calculated field", num_s))?;
            out.push(CalcToken::Num(v));
            continue;
        }

        let rem: String = chars[i..].iter().collect();
        let mut matched_known = None;
        for &kf in &sorted_fields {
            if rem.len() >= kf.len() && rem[..kf.len()].eq_ignore_ascii_case(kf) {
                let next_ok = rem[kf.len()..]
                    .chars()
                    .next()
                    .map_or(true, |nc| !nc.is_alphanumeric() && nc != '_');
                if next_ok {
                    matched_known = Some(kf.clone());
                    i += kf.chars().count();
                    break;
                }
            }
        }
        if let Some(fld) = matched_known {
            out.push(CalcToken::Field(fld));
            continue;
        }

        let mut ident = String::new();
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
            ident.push(chars[i]);
            i += 1;
        }
        if ident.is_empty() {
            return Err(format!("unexpected character '{}' in calculated field", ch));
        }
        out.push(CalcToken::Field(ident));
    }
    Ok(out)
}

fn eval_calc_pivot_tokens(tokens: &[CalcToken], field_sums: &HashMap<String, f64>) -> Option<f64> {
    let prec = |op: char| -> u8 {
        match op {
            '+' | '-' => 1,
            '*' | '/' => 2,
            '^' => 3,
            _ => 0,
        }
    };
    let apply_op = |vals: &mut Vec<f64>, op: char| -> bool {
        if vals.len() < 2 {
            return false;
        }
        let b = match vals.pop() {
            Some(v) => v,
            None => return false,
        };
        let a = match vals.pop() {
            Some(v) => v,
            None => return false,
        };
        let res = match op {
            '+' => a + b,
            '-' => a - b,
            '*' => a * b,
            '/' => {
                if b.abs() < 1e-15 {
                    return false;
                }
                a / b
            }
            '^' => a.powf(b),
            _ => return false,
        };
        if !res.is_finite() {
            return false;
        }
        vals.push(res);
        true
    };

    let mut vals: Vec<f64> = Vec::new();
    let mut ops: Vec<char> = Vec::new();

    for tok in tokens {
        match tok {
            CalcToken::Num(v) => vals.push(*v),
            CalcToken::Field(f) => {
                let v = field_sums.get(&f.to_uppercase()).copied().unwrap_or(0.0);
                vals.push(v);
            }
            CalcToken::LParen => ops.push('('),
            CalcToken::RParen => {
                while let Some(&top) = ops.last() {
                    ops.pop();
                    if top == '(' {
                        break;
                    }
                    if !apply_op(&mut vals, top) {
                        return None;
                    }
                }
            }
            CalcToken::Op(op) => {
                while let Some(&top) = ops.last() {
                    if top != '(' && prec(top) >= prec(*op) {
                        ops.pop();
                        if !apply_op(&mut vals, top) {
                            return None;
                        }
                    } else {
                        break;
                    }
                }
                ops.push(*op);
            }
        }
    }
    while let Some(op) = ops.pop() {
        if op == '(' || !apply_op(&mut vals, op) {
            return None;
        }
    }
    if vals.len() == 1 {
        Some(vals[0])
    } else {
        None
    }
}

impl WorkbookEngine {
    fn resolve_pivot_source_rect(
        &self,
        source: &PivotSource,
    ) -> Result<(SheetId, CellRect), EngineError> {
        match source {
            PivotSource::Range { sheet, rect } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                Ok((*sheet, *rect))
            }
            PivotSource::Table { name } => {
                let tbl = self
                    .tables
                    .iter()
                    .find(|t| {
                        t.name.eq_ignore_ascii_case(name)
                            || t.display_name.eq_ignore_ascii_case(name)
                    })
                    .ok_or_else(|| EngineError::TableNotFound(name.clone()))?;
                let max_data_r = tbl.rect.max_row.saturating_sub(tbl.totals_rows);
                Ok((
                    tbl.sheet_id,
                    CellRect {
                        min_row: tbl.rect.min_row,
                        min_col: tbl.rect.min_col,
                        max_row: max_data_r.max(tbl.rect.min_row),
                        max_col: tbl.rect.max_col,
                    },
                ))
            }
        }
    }

    pub fn upsert_pivot_table(&mut self, spec: PivotTableSpec) -> Result<(), EngineError> {
        if spec.name.trim().is_empty() {
            return Err(EngineError::PivotConfigError(
                "pivot table name cannot be empty".to_owned(),
            ));
        }
        let _ = self.resolve_pivot_source_rect(&spec.source)?;
        self.run_checkpointed_edit(|eng| {
            let key = spec.name.to_uppercase();
            eng.editor_meta.pivot_tables.insert(key, spec);
            Ok(())
        })
    }

    pub fn upsert_pivot_slicer(&mut self, slicer: PivotSlicerSpec) -> Result<(), EngineError> {
        if slicer.name.trim().is_empty() {
            return Err(EngineError::PivotConfigError(
                "pivot slicer name cannot be empty".to_owned(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta
                .pivot_slicers
                .insert(slicer.name.to_uppercase(), slicer);
            Ok(())
        })
    }

    pub fn evaluate_pivot_cube(
        &self,
        spec: &PivotTableSpec,
    ) -> Result<EvaluatedPivotCube, EngineError> {
        if spec.value_fields.is_empty() && spec.calculated_fields.is_empty() {
            return Err(EngineError::PivotConfigError(
                "pivot table requires at least one value or calculated field".to_owned(),
            ));
        }

        let (src_sid, src_rect) = self.resolve_pivot_source_rect(&spec.source)?;
        if src_rect.max_row <= src_rect.min_row {
            return Err(EngineError::PivotConfigError(
                "pivot source must contain a header row and at least one data row".to_owned(),
            ));
        }

        let sh = &self.sheets[src_sid.0 as usize];
        let col_cnt = (src_rect.max_col - src_rect.min_col + 1) as usize;
        let mut headers = Vec::with_capacity(col_cnt);
        let mut header_index: HashMap<String, usize> = HashMap::with_capacity(col_cnt);

        for off in 0..col_cnt {
            let c = src_rect.min_col + (off as u16);
            let h_txt = match sh.get_value(CellAddr {
                row: src_rect.min_row,
                col: c,
            }) {
                CellValue::Text(s) if !s.trim().is_empty() => s.trim().to_owned(),
                CellValue::Number(n) => format!("{}", n),
                _ => format!("Column{}", off + 1),
            };
            header_index.insert(h_txt.to_uppercase(), off);
            headers.push(h_txt);
        }

        let lookup_col = |fname: &str| -> Result<usize, EngineError> {
            header_index
                .get(&fname.trim().to_uppercase())
                .copied()
                .ok_or_else(|| {
                    EngineError::PivotConfigError(format!(
                        "field '{}' not found in pivot source headers",
                        fname
                    ))
                })
        };

        let row_col_indices: Vec<usize> = spec
            .row_fields
            .iter()
            .map(|rf| lookup_col(&rf.field_name))
            .collect::<Result<_, _>>()?;
        let col_col_indices: Vec<usize> = spec
            .col_fields
            .iter()
            .map(|cf| lookup_col(&cf.field_name))
            .collect::<Result<_, _>>()?;
        let val_col_indices: Vec<usize> = spec
            .value_fields
            .iter()
            .map(|vf| lookup_col(&vf.field_name))
            .collect::<Result<_, _>>()?;
        let flt_col_indices: Vec<(usize, HashSet<String>)> = spec
            .filter_fields
            .iter()
            .map(|ff| {
                let idx = lookup_col(&ff.field_name)?;
                let up: HashSet<String> =
                    ff.selected_items.iter().map(|s| s.to_uppercase()).collect();
                Ok((idx, up))
            })
            .collect::<Result<_, EngineError>>()?;

        let mut active_slicer_filters: Vec<(usize, HashSet<String>)> = Vec::new();
        for sl in self.editor_meta.pivot_slicers.values() {
            if sl
                .linked_pivots
                .iter()
                .any(|pn| pn.eq_ignore_ascii_case(&spec.name))
            {
                if let Some(ref items) = sl.active_items {
                    if let Ok(cidx) = lookup_col(&sl.field_name) {
                        active_slicer_filters
                            .push((cidx, items.iter().map(|s| s.to_uppercase()).collect()));
                    }
                }
            }
        }

        let compiled_calcs: Vec<(String, Vec<CalcToken>)> = spec
            .calculated_fields
            .iter()
            .map(|cf| {
                let toks = tokenize_calc_pivot_formula(&cf.formula, &headers)
                    .map_err(EngineError::PivotConfigError)?;
                Ok((cf.name.clone(), toks))
            })
            .collect::<Result<_, EngineError>>()?;

        let source_row_count = (src_rect.max_row - src_rect.min_row) as usize;
        let mut filtered_records: Vec<Vec<CellValue>> = Vec::with_capacity(source_row_count);

        'row_scan: for r in (src_rect.min_row + 1)..=src_rect.max_row {
            let mut rec = Vec::with_capacity(col_cnt);
            let mut all_blank = true;
            for off in 0..col_cnt {
                let v = sh.get_value(CellAddr {
                    row: r,
                    col: src_rect.min_col + (off as u16),
                });
                if !v.is_blank() {
                    all_blank = false;
                }
                rec.push(v);
            }
            if all_blank {
                continue;
            }

            for (f_idx, allowed_up) in &flt_col_indices {
                let bk = bucket_cell_value(&rec[*f_idx], &FieldBucketing::None, self.date_system);
                if !allowed_up.contains(&bk.label.to_uppercase()) {
                    continue 'row_scan;
                }
            }
            for (s_idx, allowed_up) in &active_slicer_filters {
                let bk = bucket_cell_value(&rec[*s_idx], &FieldBucketing::None, self.date_system);
                if !allowed_up.contains(&bk.label.to_uppercase()) {
                    continue 'row_scan;
                }
            }

            for (axis_pos, rf) in spec.row_fields.iter().enumerate() {
                if let Some(ref allow) = rf.allowed_items {
                    let bk = bucket_cell_value(
                        &rec[row_col_indices[axis_pos]],
                        &rf.bucketing,
                        self.date_system,
                    );
                    if !allow.iter().any(|a| a.eq_ignore_ascii_case(&bk.label)) {
                        continue 'row_scan;
                    }
                }
            }
            for (axis_pos, cf) in spec.col_fields.iter().enumerate() {
                if let Some(ref allow) = cf.allowed_items {
                    let bk = bucket_cell_value(
                        &rec[col_col_indices[axis_pos]],
                        &cf.bucketing,
                        self.date_system,
                    );
                    if !allow.iter().any(|a| a.eq_ignore_ascii_case(&bk.label)) {
                        continue 'row_scan;
                    }
                }
            }

            filtered_records.push(rec);
        }

        let num_val_metrics = spec.value_fields.len();
        let num_calc_metrics = compiled_calcs.len();
        let total_metrics_per_col = num_val_metrics + num_calc_metrics;

        let mut row_tuples_set: BTreeSet<Vec<BucketKey>> = BTreeSet::new();
        let mut col_tuples_set: BTreeSet<Vec<BucketKey>> = BTreeSet::new();

        let mut cell_accums: HashMap<(Vec<String>, Vec<String>, usize), MetricAccumulator> =
            HashMap::new();
        let mut row_tot_accums: HashMap<(Vec<String>, usize), MetricAccumulator> = HashMap::new();
        let mut col_tot_accums: HashMap<(Vec<String>, usize), MetricAccumulator> = HashMap::new();
        let mut grand_accums: Vec<MetricAccumulator> =
            vec![MetricAccumulator::default(); num_val_metrics];

        let mut cell_raw_sums: HashMap<(Vec<String>, Vec<String>), HashMap<String, f64>> =
            HashMap::new();
        let mut row_raw_sums: HashMap<Vec<String>, HashMap<String, f64>> = HashMap::new();
        let mut col_raw_sums: HashMap<Vec<String>, HashMap<String, f64>> = HashMap::new();
        let mut grand_raw_sums: HashMap<String, f64> = HashMap::new();

        if filtered_records.is_empty() {
            col_tuples_set.insert(Vec::new());
        }

        for rec in &filtered_records {
            let r_bks: Vec<BucketKey> = spec
                .row_fields
                .iter()
                .enumerate()
                .map(|(i, rf)| {
                    bucket_cell_value(&rec[row_col_indices[i]], &rf.bucketing, self.date_system)
                })
                .collect();
            let c_bks: Vec<BucketKey> = spec
                .col_fields
                .iter()
                .enumerate()
                .map(|(i, cf)| {
                    bucket_cell_value(&rec[col_col_indices[i]], &cf.bucketing, self.date_system)
                })
                .collect();

            let r_lbls: Vec<String> = r_bks.iter().map(|b| b.label.clone()).collect();
            let c_lbls: Vec<String> = c_bks.iter().map(|b| b.label.clone()).collect();

            row_tuples_set.insert(r_bks);
            col_tuples_set.insert(c_bks);

            for (m_idx, &v_col) in val_col_indices.iter().enumerate() {
                let v = &rec[v_col];
                cell_accums
                    .entry((r_lbls.clone(), c_lbls.clone(), m_idx))
                    .or_default()
                    .push(v);
                row_tot_accums
                    .entry((r_lbls.clone(), m_idx))
                    .or_default()
                    .push(v);
                col_tot_accums
                    .entry((c_lbls.clone(), m_idx))
                    .or_default()
                    .push(v);
                grand_accums[m_idx].push(v);
            }

            if num_calc_metrics > 0 {
                for (c_off, hdr) in headers.iter().enumerate() {
                    if let CellValue::Number(n) = rec[c_off] {
                        if n.is_finite() {
                            let h_up = hdr.to_uppercase();
                            *cell_raw_sums
                                .entry((r_lbls.clone(), c_lbls.clone()))
                                .or_default()
                                .entry(h_up.clone())
                                .or_insert(0.0) += n;
                            *row_raw_sums
                                .entry(r_lbls.clone())
                                .or_default()
                                .entry(h_up.clone())
                                .or_insert(0.0) += n;
                            *col_raw_sums
                                .entry(c_lbls.clone())
                                .or_default()
                                .entry(h_up.clone())
                                .or_insert(0.0) += n;
                            *grand_raw_sums.entry(h_up).or_insert(0.0) += n;
                        }
                    }
                }
            }
        }

        if col_tuples_set.is_empty() {
            col_tuples_set.insert(Vec::new());
        }

        let mut ordered_col_bks: Vec<Vec<BucketKey>> = col_tuples_set.into_iter().collect();
        if let Some(first_cf) = spec.col_fields.first() {
            if matches!(first_cf.sort_mode, PivotFieldSortMode::Descending) {
                ordered_col_bks.reverse();
            }
        }
        let col_key_tuples: Vec<Vec<String>> = ordered_col_bks
            .iter()
            .map(|t| t.iter().map(|b| b.label.clone()).collect())
            .collect();

        let mut ordered_row_bks: Vec<Vec<BucketKey>> = row_tuples_set.into_iter().collect();
        if let Some(first_rf) = spec.row_fields.first() {
            match &first_rf.sort_mode {
                PivotFieldSortMode::Ascending => {}
                PivotFieldSortMode::Descending => ordered_row_bks.reverse(),
                PivotFieldSortMode::CustomList(order) => {
                    let rank_of = |lbl: &str| -> usize {
                        order
                            .iter()
                            .position(|o| o.eq_ignore_ascii_case(lbl))
                            .unwrap_or(usize::MAX)
                    };
                    ordered_row_bks.sort_by(|a, b| {
                        let ra = a.first().map(|k| rank_of(&k.label)).unwrap_or(usize::MAX);
                        let rb = b.first().map(|k| rank_of(&k.label)).unwrap_or(usize::MAX);
                        ra.cmp(&rb).then_with(|| a.cmp(b))
                    });
                }
                PivotFieldSortMode::ByValueAsc(v_idx) | PivotFieldSortMode::ByValueDesc(v_idx) => {
                    let desc = matches!(first_rf.sort_mode, PivotFieldSortMode::ByValueDesc(_));
                    let m_idx = (*v_idx).min(num_val_metrics.saturating_sub(1));
                    if num_val_metrics > 0 {
                        let sum_fn = spec.value_fields[m_idx].summary_fn;
                        ordered_row_bks.sort_by(|a, b| {
                            let al: Vec<String> = a.iter().map(|k| k.label.clone()).collect();
                            let bl: Vec<String> = b.iter().map(|k| k.label.clone()).collect();
                            let va = row_tot_accums
                                .get(&(al, m_idx))
                                .and_then(|acc| acc.evaluate(sum_fn))
                                .unwrap_or(f64::NEG_INFINITY);
                            let vb = row_tot_accums
                                .get(&(bl, m_idx))
                                .and_then(|acc| acc.evaluate(sum_fn))
                                .unwrap_or(f64::NEG_INFINITY);
                            let ord = va.partial_cmp(&vb).unwrap_or(std::cmp::Ordering::Equal);
                            if desc {
                                ord.reverse().then_with(|| a.cmp(b))
                            } else {
                                ord.then_with(|| a.cmp(b))
                            }
                        });
                    }
                }
            }

            if let Some((top_n, v_idx, largest)) = first_rf.top_n_by_value {
                let m_idx = v_idx.min(num_val_metrics.saturating_sub(1));
                if num_val_metrics > 0 && ordered_row_bks.len() > top_n {
                    let sum_fn = spec.value_fields[m_idx].summary_fn;
                    let mut scored: Vec<(f64, usize)> = ordered_row_bks
                        .iter()
                        .enumerate()
                        .map(|(idx, bks)| {
                            let rl: Vec<String> = bks.iter().map(|k| k.label.clone()).collect();
                            let v = row_tot_accums
                                .get(&(rl, m_idx))
                                .and_then(|acc| acc.evaluate(sum_fn))
                                .unwrap_or(0.0);
                            (v, idx)
                        })
                        .collect();
                    scored.sort_by(|a, b| {
                        let ord = a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal);
                        if largest {
                            ord.reverse()
                        } else {
                            ord
                        }
                    });
                    let keep: HashSet<usize> =
                        scored.into_iter().take(top_n).map(|(_, i)| i).collect();
                    ordered_row_bks = ordered_row_bks
                        .into_iter()
                        .enumerate()
                        .filter_map(|(i, b)| if keep.contains(&i) { Some(b) } else { None })
                        .collect();
                }
            }
        }

        let ordered_row_tuples: Vec<Vec<String>> = ordered_row_bks
            .iter()
            .map(|t| t.iter().map(|b| b.label.clone()).collect())
            .collect();

        let num_col_slots = col_key_tuples.len()
            + usize::from(spec.show_row_grand_totals && !spec.col_fields.is_empty());
        let total_data_cols = num_col_slots * total_metrics_per_col;

        let mut metric_captions = Vec::with_capacity(total_data_cols);
        for c_tuple in &col_key_tuples {
            let prefix = if c_tuple.is_empty() {
                String::new()
            } else {
                format!("{} - ", c_tuple.join(" / "))
            };
            for vf in &spec.value_fields {
                metric_captions.push(format!("{}{}", prefix, vf.effective_caption()));
            }
            for (cf_name, _) in &compiled_calcs {
                metric_captions.push(format!("{}{}", prefix, cf_name));
            }
        }
        if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
            for vf in &spec.value_fields {
                metric_captions.push(format!("Row Total - {}", vf.effective_caption()));
            }
            for (cf_name, _) in &compiled_calcs {
                metric_captions.push(format!("Row Total - {}", cf_name));
            }
        }

        let raw_grand_vals: Vec<Option<f64>> = (0..num_val_metrics)
            .map(|m| grand_accums[m].evaluate(spec.value_fields[m].summary_fn))
            .collect();

        let mut base_matrix: Vec<Vec<Option<f64>>> = Vec::with_capacity(ordered_row_tuples.len());
        for r_tup in &ordered_row_tuples {
            let mut row_vals = Vec::with_capacity(total_data_cols);
            for c_tup in &col_key_tuples {
                for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                    let raw = cell_accums
                        .get(&(r_tup.clone(), c_tup.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn));
                    row_vals.push(raw);
                }
                for (_, toks) in &compiled_calcs {
                    let sums = cell_raw_sums
                        .get(&(r_tup.clone(), c_tup.clone()))
                        .cloned()
                        .unwrap_or_default();
                    row_vals.push(eval_calc_pivot_tokens(toks, &sums));
                }
            }
            if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
                for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                    let raw = row_tot_accums
                        .get(&(r_tup.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn));
                    row_vals.push(raw);
                }
                for (_, toks) in &compiled_calcs {
                    let sums = row_raw_sums.get(r_tup).cloned().unwrap_or_default();
                    row_vals.push(eval_calc_pivot_tokens(toks, &sums));
                }
            }
            base_matrix.push(row_vals);
        }

        let mut running_accum = vec![0.0; total_data_cols];
        let mut transformed_rows: Vec<EvaluatedPivotRow> =
            Vec::with_capacity(ordered_row_tuples.len());

        for (r_idx, r_tup) in ordered_row_tuples.iter().enumerate() {
            let mut out_vals = Vec::with_capacity(total_data_cols);

            for (c_slot_idx, c_tup_opt) in col_key_tuples
                .iter()
                .map(Some)
                .chain(
                    if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
                        vec![None]
                    } else {
                        Vec::new()
                    },
                )
                .enumerate()
            {
                for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                    let flat_col = c_slot_idx * total_metrics_per_col + m_idx;
                    let raw_opt = base_matrix[r_idx][flat_col];
                    let grand_tot = raw_grand_vals[m_idx];
                    let row_tot = row_tot_accums
                        .get(&(r_tup.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn));
                    let col_tot = match c_tup_opt {
                        Some(ct) => col_tot_accums
                            .get(&(ct.clone(), m_idx))
                            .and_then(|acc| acc.evaluate(vf.summary_fn)),
                        None => grand_tot,
                    };

                    let transformed = match &vf.show_values_as {
                        ShowValuesAs::Normal => raw_opt,
                        ShowValuesAs::PercentOfGrandTotal => match (raw_opt, grand_tot) {
                            (Some(v), Some(gt)) if gt.abs() > 1e-15 => Some(v / gt),
                            _ => None,
                        },
                        ShowValuesAs::PercentOfColumnTotal => match (raw_opt, col_tot) {
                            (Some(v), Some(ct)) if ct.abs() > 1e-15 => Some(v / ct),
                            _ => None,
                        },
                        ShowValuesAs::PercentOfRowTotal => match (raw_opt, row_tot) {
                            (Some(v), Some(rt)) if rt.abs() > 1e-15 => Some(v / rt),
                            _ => None,
                        },
                        ShowValuesAs::PercentOfParentRow => {
                            if r_tup.len() <= 1 {
                                match (raw_opt, grand_tot) {
                                    (Some(v), Some(gt)) if gt.abs() > 1e-15 => Some(v / gt),
                                    _ => None,
                                }
                            } else {
                                let prefix = &r_tup[..r_tup.len() - 1];
                                let mut parent_sum = 0.0;
                                for (pr_idx, pr_tup) in ordered_row_tuples.iter().enumerate() {
                                    if pr_tup.starts_with(prefix) {
                                        if let Some(pv) = base_matrix[pr_idx][flat_col] {
                                            parent_sum += pv;
                                        }
                                    }
                                }
                                match raw_opt {
                                    Some(v) if parent_sum.abs() > 1e-15 => Some(v / parent_sum),
                                    _ => None,
                                }
                            }
                        }
                        ShowValuesAs::RunningTotalIn { .. } => {
                            if let Some(v) = raw_opt {
                                running_accum[flat_col] += v;
                            }
                            Some(running_accum[flat_col])
                        }
                        ShowValuesAs::Index => match (raw_opt, grand_tot, row_tot, col_tot) {
                            (Some(v), Some(gt), Some(rt), Some(ct)) if (rt * ct).abs() > 1e-15 => {
                                Some((v * gt) / (rt * ct))
                            }
                            _ => None,
                        },
                        ShowValuesAs::DifferenceFrom {
                            base_field,
                            base_item,
                        }
                        | ShowValuesAs::PercentDifferenceFrom {
                            base_field,
                            base_item,
                        } => {
                            let is_pct = matches!(
                                vf.show_values_as,
                                ShowValuesAs::PercentDifferenceFrom { .. }
                            );
                            let rf_pos = spec
                                .row_fields
                                .iter()
                                .position(|rf| rf.field_name.eq_ignore_ascii_case(base_field))
                                .unwrap_or(0);
                            let ref_row_idx = match base_item {
                                PivotBaseItem::Previous => {
                                    if r_idx > 0 {
                                        Some(r_idx - 1)
                                    } else {
                                        None
                                    }
                                }
                                PivotBaseItem::Next => {
                                    if r_idx + 1 < ordered_row_tuples.len() {
                                        Some(r_idx + 1)
                                    } else {
                                        None
                                    }
                                }
                                PivotBaseItem::Specific(target_lbl) => {
                                    ordered_row_tuples.iter().position(|cand| {
                                        cand.get(rf_pos)
                                            .is_some_and(|s| s.eq_ignore_ascii_case(target_lbl))
                                    })
                                }
                            };
                            match (
                                raw_opt,
                                ref_row_idx.and_then(|ri| base_matrix[ri][flat_col]),
                            ) {
                                (Some(cur), Some(base_v)) => {
                                    if is_pct {
                                        if base_v.abs() > 1e-15 {
                                            Some((cur - base_v) / base_v)
                                        } else {
                                            None
                                        }
                                    } else {
                                        Some(cur - base_v)
                                    }
                                }
                                _ => None,
                            }
                        }
                    };
                    out_vals.push(transformed);
                }

                for c_idx in 0..num_calc_metrics {
                    let flat_col = c_slot_idx * total_metrics_per_col + num_val_metrics + c_idx;
                    out_vals.push(base_matrix[r_idx][flat_col]);
                }
            }

            transformed_rows.push(EvaluatedPivotRow {
                keys: r_tup.clone(),
                is_subtotal: false,
                subtotal_depth: None,
                values: out_vals,
            });
        }

        let mut rows_with_subtotals: Vec<EvaluatedPivotRow> = Vec::new();
        if spec.row_fields.len() >= 2
            && spec.row_fields[0].show_subtotals
            && !transformed_rows.is_empty()
        {
            let mut group_start = 0usize;
            while group_start < transformed_rows.len() {
                let outer_key = transformed_rows[group_start].keys[0].clone();
                let mut group_end = group_start + 1;
                while group_end < transformed_rows.len()
                    && transformed_rows[group_end].keys[0] == outer_key
                {
                    group_end += 1;
                }
                for row in &transformed_rows[group_start..group_end] {
                    rows_with_subtotals.push(row.clone());
                }
                let mut sub_vals = vec![None; total_data_cols];
                for col in 0..total_data_cols {
                    let mut sum = 0.0;
                    let mut any = false;
                    for row in &transformed_rows[group_start..group_end] {
                        if let Some(v) = row.values[col] {
                            sum += v;
                            any = true;
                        }
                    }
                    if any {
                        sub_vals[col] = Some(sum);
                    }
                }
                let mut sub_keys = vec![String::new(); spec.row_fields.len()];
                sub_keys[0] = format!("{} Total", outer_key);
                rows_with_subtotals.push(EvaluatedPivotRow {
                    keys: sub_keys,
                    is_subtotal: true,
                    subtotal_depth: Some(0),
                    values: sub_vals,
                });
                group_start = group_end;
            }
        } else {
            rows_with_subtotals = transformed_rows;
        }

        let mut grand_total_values = Vec::with_capacity(total_data_cols);
        for c_tup_opt in col_key_tuples.iter().map(Some).chain(
            if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
                vec![None]
            } else {
                Vec::new()
            },
        ) {
            for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                let raw_gt = match c_tup_opt {
                    Some(ct) => col_tot_accums
                        .get(&(ct.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn)),
                    None => raw_grand_vals[m_idx],
                };
                let final_gt = match vf.show_values_as {
                    ShowValuesAs::PercentOfGrandTotal => match (raw_gt, raw_grand_vals[m_idx]) {
                        (Some(v), Some(gt)) if gt.abs() > 1e-15 => Some(v / gt),
                        _ => None,
                    },
                    ShowValuesAs::PercentOfColumnTotal => raw_gt.map(|_| 1.0),
                    _ => raw_gt,
                };
                grand_total_values.push(final_gt);
            }
            for (_, toks) in &compiled_calcs {
                let sums = match c_tup_opt {
                    Some(ct) => col_raw_sums.get(ct).cloned().unwrap_or_default(),
                    None => grand_raw_sums.clone(),
                };
                grand_total_values.push(eval_calc_pivot_tokens(toks, &sums));
            }
        }

        let row_field_headers: Vec<String> = spec
            .row_fields
            .iter()
            .map(|rf| rf.caption.clone().unwrap_or_else(|| rf.field_name.clone()))
            .collect();

        Ok(EvaluatedPivotCube {
            pivot_name: spec.name.clone(),
            source_row_count,
            filtered_row_count: filtered_records.len(),
            row_field_headers,
            col_key_tuples,
            metric_captions,
            rows: rows_with_subtotals,
            grand_total_values,
        })
    }

    pub fn query_pivot_data(
        &self,
        pivot_name: &str,
        metric_caption_or_field: &str,
        criteria: &[(&str, &str)],
    ) -> Result<Option<f64>, EngineError> {
        let spec = self
            .editor_meta
            .pivot_tables
            .get(&pivot_name.trim().to_uppercase())
            .ok_or_else(|| {
                EngineError::PivotConfigError(format!("pivot table '{}' not found", pivot_name))
            })?;
        let cube = self.evaluate_pivot_cube(spec)?;

        let mut row_match: BTreeMap<usize, &str> = BTreeMap::new();
        let mut col_match: BTreeMap<usize, &str> = BTreeMap::new();

        for &(fld, item) in criteria {
            if let Some(pos) = spec
                .row_fields
                .iter()
                .position(|rf| rf.field_name.eq_ignore_ascii_case(fld))
            {
                row_match.insert(pos, item);
            } else if let Some(pos) = spec
                .col_fields
                .iter()
                .position(|cf| cf.field_name.eq_ignore_ascii_case(fld))
            {
                col_match.insert(pos, item);
            } else {
                return Ok(None);
            }
        }

        let total_metrics_per_col = spec.value_fields.len() + spec.calculated_fields.len();
        let m_offset = spec
            .value_fields
            .iter()
            .position(|vf| {
                vf.field_name.eq_ignore_ascii_case(metric_caption_or_field)
                    || vf
                        .effective_caption()
                        .eq_ignore_ascii_case(metric_caption_or_field)
            })
            .or_else(|| {
                spec.calculated_fields
                    .iter()
                    .position(|cf| cf.name.eq_ignore_ascii_case(metric_caption_or_field))
                    .map(|idx| spec.value_fields.len() + idx)
            })
            .unwrap_or(0);

        let col_slot =
            if col_match.is_empty() && !spec.col_fields.is_empty() && spec.show_row_grand_totals {
                cube.col_key_tuples.len()
            } else {
                match cube.col_key_tuples.iter().position(|ct| {
                    col_match.iter().all(|(&pos, &want)| {
                        ct.get(pos).is_some_and(|s| s.eq_ignore_ascii_case(want))
                    })
                }) {
                    Some(idx) => idx,
                    None => return Ok(None),
                }
            };

        let flat_col = col_slot * total_metrics_per_col + m_offset;
        if row_match.is_empty() {
            return Ok(cube.grand_total_values.get(flat_col).copied().flatten());
        }

        for row in &cube.rows {
            if row.is_subtotal {
                continue;
            }
            if row_match.iter().all(|(&pos, &want)| {
                row.keys
                    .get(pos)
                    .is_some_and(|s| s.eq_ignore_ascii_case(want))
            }) {
                return Ok(row.values.get(flat_col).copied().flatten());
            }
        }
        Ok(None)
    }

    pub fn materialize_pivot_to_sheet(
        &mut self,
        spec: PivotTableSpec,
    ) -> Result<(CellRect, EvaluatedPivotCube), EngineError> {
        let cube = self.evaluate_pivot_cube(&spec)?;
        let dst_sid = spec.target_sheet;
        if (dst_sid.0 as usize) >= self.sheets.len() {
            return Err(EngineError::SheetNotFound(format!(
                "SheetId({})",
                dst_sid.0
            )));
        }

        let row_hdr_cols = if spec.layout_form == PivotLayoutForm::Compact {
            usize::from(!spec.row_fields.is_empty())
        } else {
            spec.row_fields.len()
        };
        let total_cols = (row_hdr_cols + cube.metric_captions.len()).max(1);
        let total_rows = 1 + cube.rows.len() + usize::from(spec.show_col_grand_totals);

        let out_rect = CellRect {
            min_row: spec.target_top_left.row,
            min_col: spec.target_top_left.col,
            max_row: spec.target_top_left.row + (total_rows as u32) - 1,
            max_col: spec.target_top_left.col + (total_cols as u16) - 1,
        };

        for r in out_rect.min_row..=out_rect.max_row {
            for c in out_rect.min_col..=out_rect.max_col {
                self.verify_sheet_cell_write_allowed(dst_sid, CellAddr { row: r, col: c })?;
            }
        }

        let cube_clone = cube.clone();
        self.run_checkpointed_edit(|eng| {
            let base_st = Style::new().font("Liberation Sans", 11.0);
            let pdef = lookup_builtin_table_or_pivot_style(&spec.style_name);
            let theme_snapshot = eng.styles.theme.clone();

            let build_elem_style = |kind: TableStyleElementKind, num_fmt: Option<&str>| -> Style {
                let mut st = base_st.clone();
                if let Some(ref def) = pdef {
                    if let Some(el) = def.element(kind) {
                        let mut mask = DxfCascadeMask::default();
                        apply_single_dxf(&mut st, &el.dxf, &mut mask, &theme_snapshot);
                    }
                }
                if let Some(nf) = num_fmt {
                    st.num_fmt = Some(nf.to_owned());
                }
                st
            };

            let hdr_style_id = eng
                .styles
                .intern_style(&build_elem_style(TableStyleElementKind::HeaderRow, None));
            let sub_style_id = eng.styles.intern_style(&build_elem_style(
                TableStyleElementKind::FirstSubtotalRow,
                None,
            ));
            let tot_style_id = eng
                .styles
                .intern_style(&build_elem_style(TableStyleElementKind::TotalRow, None));
            let stripe_style_id = eng.styles.intern_style(&build_elem_style(
                TableStyleElementKind::FirstRowStripe,
                None,
            ));
            let plain_style_id = eng
                .styles
                .intern_style(&build_elem_style(TableStyleElementKind::WholeTable, None));

            let s_idx = dst_sid.0 as usize;
            let r0 = spec.target_top_left.row;
            let c0 = spec.target_top_left.col;

            if spec.layout_form == PivotLayoutForm::Compact && !spec.row_fields.is_empty() {
                eng.sheets[s_idx].set_cell(
                    CellAddr { row: r0, col: c0 },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text("Row Labels".to_owned()),
                        style: hdr_style_id,
                        is_spill_ghost: false,
                    },
                );
            } else {
                for (i, rh) in cube_clone.row_field_headers.iter().enumerate() {
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: r0,
                            col: c0 + (i as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(rh.clone()),
                            style: hdr_style_id,
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            for (m_i, cap) in cube_clone.metric_captions.iter().enumerate() {
                eng.sheets[s_idx].set_cell(
                    CellAddr {
                        row: r0,
                        col: c0 + (row_hdr_cols as u16) + (m_i as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text(cap.clone()),
                        style: hdr_style_id,
                        is_spill_ghost: false,
                    },
                );
            }

            for (row_offset, prow) in cube_clone.rows.iter().enumerate() {
                let cur_r = r0 + 1 + (row_offset as u32);
                let row_sid = if prow.is_subtotal {
                    sub_style_id
                } else if row_offset % 2 == 0 {
                    stripe_style_id
                } else {
                    plain_style_id
                };

                if spec.layout_form == PivotLayoutForm::Compact && !spec.row_fields.is_empty() {
                    let label = prow
                        .keys
                        .iter()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" > ");
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: cur_r,
                            col: c0,
                        },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(label),
                            style: row_sid,
                            is_spill_ghost: false,
                        },
                    );
                } else {
                    for (k_i, key_s) in prow.keys.iter().enumerate() {
                        eng.sheets[s_idx].set_cell(
                            CellAddr {
                                row: cur_r,
                                col: c0 + (k_i as u16),
                            },
                            StoredCell {
                                raw_formula: None,
                                value: if key_s.is_empty() {
                                    CellValue::Blank
                                } else {
                                    CellValue::Text(key_s.clone())
                                },
                                style: row_sid,
                                is_spill_ghost: false,
                            },
                        );
                    }
                }

                for (v_i, val_opt) in prow.values.iter().enumerate() {
                    let cell_v = match val_opt {
                        Some(n) => CellValue::Number(*n),
                        None => match &spec.empty_cell_display {
                            Some(emp) => CellValue::Text(emp.clone()),
                            None => CellValue::Blank,
                        },
                    };
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: cur_r,
                            col: c0 + (row_hdr_cols as u16) + (v_i as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: cell_v,
                            style: row_sid,
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            if spec.show_col_grand_totals {
                let gt_r = r0 + 1 + (cube_clone.rows.len() as u32);
                if row_hdr_cols > 0 {
                    eng.sheets[s_idx].set_cell(
                        CellAddr { row: gt_r, col: c0 },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text("Grand Total".to_owned()),
                            style: tot_style_id,
                            is_spill_ghost: false,
                        },
                    );
                }
                for (v_i, val_opt) in cube_clone.grand_total_values.iter().enumerate() {
                    let cell_v = match val_opt {
                        Some(n) => CellValue::Number(*n),
                        None => CellValue::Blank,
                    };
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: gt_r,
                            col: c0 + (row_hdr_cols as u16) + (v_i as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: cell_v,
                            style: tot_style_id,
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            eng.editor_meta
                .pivot_tables
                .insert(spec.name.to_uppercase(), spec);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok((out_rect, cube))
    }

    pub fn drill_down_pivot_to_sheet(
        &mut self,
        pivot_name: &str,
        detail_sheet_name: &str,
        criteria: &[(&str, &str)],
    ) -> Result<(SheetId, usize), EngineError> {
        let spec = self
            .editor_meta
            .pivot_tables
            .get(&pivot_name.trim().to_uppercase())
            .cloned()
            .ok_or_else(|| {
                EngineError::PivotConfigError(format!("pivot table '{}' not found", pivot_name))
            })?;
        let (src_sid, src_rect) = self.resolve_pivot_source_rect(&spec.source)?;

        let col_cnt = (src_rect.max_col - src_rect.min_col + 1) as usize;
        let mut headers = Vec::with_capacity(col_cnt);
        let mut hdr_map: HashMap<String, (usize, FieldBucketing)> = HashMap::new();

        for off in 0..col_cnt {
            let h = match self.sheets[src_sid.0 as usize].get_value(CellAddr {
                row: src_rect.min_row,
                col: src_rect.min_col + (off as u16),
            }) {
                CellValue::Text(s) => s,
                CellValue::Number(n) => format!("{}", n),
                _ => format!("Column{}", off + 1),
            };
            let bucketing = spec
                .row_fields
                .iter()
                .chain(spec.col_fields.iter())
                .find(|af| af.field_name.eq_ignore_ascii_case(&h))
                .map(|af| af.bucketing.clone())
                .unwrap_or(FieldBucketing::None);
            hdr_map.insert(h.to_uppercase(), (off, bucketing));
            headers.push(h);
        }

        let mut resolved_crit = Vec::new();
        for &(fld, want) in criteria {
            let (idx, bkt) = hdr_map
                .get(&fld.trim().to_uppercase())
                .cloned()
                .ok_or_else(|| {
                    EngineError::PivotConfigError(format!("unknown drill-down field '{}'", fld))
                })?;
            resolved_crit.push((idx, bkt, want.to_owned()));
        }

        let mut matched_rows: Vec<Vec<CellValue>> = Vec::new();
        for r in (src_rect.min_row + 1)..=src_rect.max_row {
            let mut rec = Vec::with_capacity(col_cnt);
            for off in 0..col_cnt {
                rec.push(self.sheets[src_sid.0 as usize].get_value(CellAddr {
                    row: r,
                    col: src_rect.min_col + (off as u16),
                }));
            }
            if resolved_crit.iter().all(|(cidx, bkt, want)| {
                let bk = bucket_cell_value(&rec[*cidx], bkt, self.date_system);
                bk.label.eq_ignore_ascii_case(want)
            }) {
                matched_rows.push(rec);
            }
        }

        let detail_sid = self.insert_sheet_at(self.sheets.len(), detail_sheet_name)?;
        let count = matched_rows.len();
        let s_idx = detail_sid.0 as usize;
        for (c_off, h) in headers.into_iter().enumerate() {
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: 1,
                    col: 1 + (c_off as u16),
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(h),
                    style: Default::default(),
                    is_spill_ghost: false,
                },
            );
        }
        for (r_off, rec) in matched_rows.into_iter().enumerate() {
            for (c_off, v) in rec.into_iter().enumerate() {
                self.sheets[s_idx].set_cell(
                    CellAddr {
                        row: 2 + (r_off as u32),
                        col: 1 + (c_off as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: v,
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
        }

        Ok((detail_sid, count))
    }
}
