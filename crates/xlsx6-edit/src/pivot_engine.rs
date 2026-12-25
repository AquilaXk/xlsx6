use std::collections::{BTreeSet, HashMap, HashSet};

use xlsx6_grid::{serial_to_ymd_with_system, CellAddr, CellRect, CellValue, DateSystem, SheetId};

mod eval;

/// Input dataset backing a pivot table (either an explicit cell range or a named spreadsheet table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PivotSource {
    Range { sheet: SheetId, rect: CellRect },
    Table { name: String },
}

/// Summary aggregation function applied to a pivot value field.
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
    /// Returns the default spreadsheet caption prefix (such as `"Sum of "`) for this summary function.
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

/// Post-aggregation display calculation (`Show Values As`) for a pivot value field.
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

/// Reference item used by relative `ShowValuesAs` comparisons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PivotBaseItem {
    Specific(String),
    Previous,
    Next,
}

/// Calendar granularity used when grouping date values in a pivot field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateBucketKind {
    Years,
    Quarters,
    Months,
    Days,
    Hours,
}

/// Uniform numeric binning bounds and step size for pivot field grouping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumericBinSpec {
    pub start: f64,
    pub end: f64,
    pub step: f64,
}

/// Optional date or numeric bucketing transformation applied to a pivot axis field.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldBucketing {
    None,
    Date(DateBucketKind),
    NumericBins(NumericBinSpec),
}

/// Ordering policy for distinct items along a pivot row or column axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PivotFieldSortMode {
    Ascending,
    Descending,
    ByValueAsc(usize),
    ByValueDesc(usize),
    CustomList(Vec<String>),
}

/// Visual report layout form used when materializing a pivot table onto a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotLayoutForm {
    Compact,
    Outline,
    Tabular,
}

/// Configuration for a row or column grouping field in a pivot table.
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
    /// Creates a `PivotAxisField` with ascending sort, no bucketing, and all items allowed.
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

/// Report-level filter restricting pivot source rows to `selected_items`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotFilterField {
    pub field_name: String,
    pub selected_items: HashSet<String>,
}

/// Specification for an aggregated value metric in a pivot table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotValueField {
    pub field_name: String,
    pub caption: Option<String>,
    pub summary_fn: PivotSummaryFn,
    pub show_values_as: ShowValuesAs,
    pub num_fmt: Option<String>,
}

impl PivotValueField {
    /// Creates a `PivotValueField` with normal display mode and default caption.
    pub fn new(field_name: impl Into<String>, summary_fn: PivotSummaryFn) -> Self {
        Self {
            field_name: field_name.into(),
            caption: None,
            summary_fn,
            show_values_as: ShowValuesAs::Normal,
            num_fmt: None,
        }
    }

    /// Returns the explicit caption if non-empty, otherwise builds the default `"<Op> of <Field>"` caption.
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

/// Derived pivot field defined by an expression referencing other source fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalculatedPivotField {
    pub name: String,
    pub formula: String,
    pub num_fmt: Option<String>,
}

/// Interactive slicer filtering one or more linked pivot tables on a shared field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotSlicerSpec {
    pub name: String,
    pub field_name: String,
    pub active_items: Option<BTreeSet<String>>,
    pub linked_pivots: Vec<String>,
}

/// Complete definition of a pivot table, its source, axes, values, filters, and layout.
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
    /// Creates a new `PivotTableSpec` targeting `(target_sheet, target_top_left)` with empty axes and values.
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

/// Single evaluated data or subtotal row inside an `EvaluatedPivotCube`.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedPivotRow {
    pub keys: Vec<String>,
    pub is_subtotal: bool,
    pub subtotal_depth: Option<usize>,
    pub values: Vec<Option<f64>>,
}

/// Aggregated multidimensional pivot result ready for querying or worksheet rendering.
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
