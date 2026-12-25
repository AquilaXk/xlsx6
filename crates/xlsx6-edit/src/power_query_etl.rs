#![allow(clippy::type_complexity)]
use std::collections::{BTreeMap, HashMap, HashSet};

use xlsx6_grid::{
    parse_formatted_input, CellAddr, CellRect, CellValue, DateSystem, GridLocaleId, StoredCell,
};

use crate::clipboard::parse_rfc4180_delimited;
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataColumnType {
    Any,
    Number,
    Int64,
    Text,
    Logical,
    DateSerial,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueryDataFrame {
    pub columns: Vec<String>,
    pub col_types: Vec<DataColumnType>,
    pub rows: Vec<Vec<CellValue>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RowFilterPredicate {
    NotNull {
        col: String,
    },
    IsNull {
        col: String,
    },
    Equals {
        col: String,
        target: CellValue,
    },
    NotEquals {
        col: String,
        target: CellValue,
    },
    GreaterThan {
        col: String,
        bound: f64,
    },
    GreaterOrEqual {
        col: String,
        bound: f64,
    },
    LessThan {
        col: String,
        bound: f64,
    },
    LessOrEqual {
        col: String,
        bound: f64,
    },
    Between {
        col: String,
        lo: f64,
        hi: f64,
    },
    TextContains {
        col: String,
        needle: String,
        case_sensitive: bool,
    },
    TextStartsWith {
        col: String,
        prefix: String,
        case_sensitive: bool,
    },
    TextEndsWith {
        col: String,
        suffix: String,
        case_sensitive: bool,
    },
    InSet {
        col: String,
        items: Vec<String>,
    },
    And(Vec<RowFilterPredicate>),
    Or(Vec<RowFilterPredicate>),
    Not(Box<RowFilterPredicate>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtlAggFn {
    Sum,
    Average,
    Min,
    Max,
    CountRows,
    CountNonBlank,
    CountDistinct,
    Median,
    StdDevSample,
    TextConcatComma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    LeftOuter,
    RightOuter,
    FullOuter,
    LeftAnti,
    RightAnti,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillNullDirection {
    Down,
    Up,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ComputedColExpr {
    Const(CellValue),
    Column(String),
    Add(Box<ComputedColExpr>, Box<ComputedColExpr>),
    Sub(Box<ComputedColExpr>, Box<ComputedColExpr>),
    Mul(Box<ComputedColExpr>, Box<ComputedColExpr>),
    Div(Box<ComputedColExpr>, Box<ComputedColExpr>),
    Concat {
        parts: Vec<ComputedColExpr>,
        separator: String,
    },
    Coalesce(Vec<ComputedColExpr>),
    Round(Box<ComputedColExpr>, i32),
    IfGtZero {
        cond: Box<ComputedColExpr>,
        when_pos: Box<ComputedColExpr>,
        otherwise: Box<ComputedColExpr>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowFunctionKind {
    RowNumber,
    Rank,
    DenseRank,
    CumulativeSum { value_col: String },
    MovingAverage { value_col: String, window: usize },
    Lag { value_col: String, offset: usize },
    Lead { value_col: String, offset: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub enum EtlStep {
    SelectColumns(Vec<String>),
    RemoveColumns(Vec<String>),
    RenameColumns(Vec<(String, String)>),
    ChangeColumnTypes(Vec<(String, DataColumnType)>),
    FilterRows(RowFilterPredicate),
    SortRows(Vec<(String, bool)>),
    KeepTopRows(usize),
    SkipTopRows(usize),
    DistinctByColumns(Vec<String>),
    FillBlankCells {
        columns: Vec<String>,
        direction: FillNullDirection,
    },
    ReplaceTextInColumns {
        columns: Vec<String>,
        old_text: String,
        new_text: String,
    },
    SplitColumnByDelimiter {
        column: String,
        delimiter: String,
        new_names: Vec<String>,
    },
    MergeColumns {
        columns: Vec<String>,
        separator: String,
        output_name: String,
    },
    UnpivotColumns {
        id_columns: Vec<String>,
        attribute_col_name: String,
        value_col_name: String,
    },
    PivotColumn {
        pivot_col: String,
        value_col: String,
        agg: EtlAggFn,
    },
    GroupByAggregate {
        key_columns: Vec<String>,
        aggregations: Vec<(String, String, EtlAggFn)>,
    },
    JoinWithFrame {
        right: QueryDataFrame,
        left_keys: Vec<String>,
        right_keys: Vec<String>,
        kind: JoinKind,
        right_prefix: String,
    },
    AppendUnion(QueryDataFrame),
    AddIndexColumn {
        name: String,
        start_at: i64,
        step: i64,
    },
    AddComputedColumn {
        name: String,
        expr: ComputedColExpr,
    },
    AddWindowColumn {
        name: String,
        partition_by: Vec<String>,
        order_by: Option<(String, bool)>,
        kind: WindowFunctionKind,
    },
}

fn cell_key_norm(v: &CellValue) -> String {
    match v {
        CellValue::Blank => "B:".to_owned(),
        CellValue::Number(n) if n.is_finite() => format!("N:{:.11}", n + 0.0),
        CellValue::Number(_) => "E:#NUM!".to_owned(),
        CellValue::Text(s) => format!("T:{}", s.trim().to_lowercase()),
        CellValue::Bool(b) => format!("L:{}", b),
        CellValue::Error(e) => format!("E:{}", e.as_excel_str()),
    }
}

fn cell_display_plain(v: &CellValue) -> String {
    match v {
        CellValue::Blank => String::new(),
        CellValue::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        CellValue::Text(s) => s.clone(),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.as_excel_str().to_owned(),
    }
}

fn compare_cell_order(a: &CellValue, b: &CellValue) -> std::cmp::Ordering {
    let rank = |v: &CellValue| -> u8 {
        match v {
            CellValue::Number(_) => 0,
            CellValue::Text(_) => 1,
            CellValue::Bool(_) => 2,
            CellValue::Error(_) => 3,
            CellValue::Blank => 4,
        }
    };
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => {
            x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
        }
        (CellValue::Text(x), CellValue::Text(y)) => x
            .to_lowercase()
            .cmp(&y.to_lowercase())
            .then_with(|| x.cmp(y)),
        (CellValue::Bool(x), CellValue::Bool(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}

fn coerce_to_col_type(
    v: &CellValue,
    target: DataColumnType,
    locale: GridLocaleId,
    ds: DateSystem,
) -> CellValue {
    match target {
        DataColumnType::Any => v.clone(),
        DataColumnType::Number | DataColumnType::DateSerial => match v {
            CellValue::Number(_) => v.clone(),
            CellValue::Bool(b) => CellValue::Number(if *b { 1.0 } else { 0.0 }),
            CellValue::Text(s) => {
                let p = parse_formatted_input(s.trim(), locale, ds);
                match p.value {
                    CellValue::Number(n) => CellValue::Number(n),
                    _ => CellValue::Blank,
                }
            }
            _ => CellValue::Blank,
        },
        DataColumnType::Int64 => match coerce_to_col_type(v, DataColumnType::Number, locale, ds) {
            CellValue::Number(n) if n.is_finite() => CellValue::Number(n.trunc()),
            _ => CellValue::Blank,
        },
        DataColumnType::Text => {
            if v.is_blank() {
                CellValue::Blank
            } else {
                CellValue::Text(cell_display_plain(v))
            }
        }
        DataColumnType::Logical => match v {
            CellValue::Bool(b) => CellValue::Bool(*b),
            CellValue::Number(n) => CellValue::Bool(*n != 0.0),
            CellValue::Text(s) => match s.trim().to_ascii_uppercase().as_str() {
                "TRUE" | "YES" | "1" => CellValue::Bool(true),
                "FALSE" | "NO" | "0" => CellValue::Bool(false),
                _ => CellValue::Blank,
            },
            _ => CellValue::Blank,
        },
    }
}

fn evaluate_agg(values: &[CellValue], agg: EtlAggFn) -> CellValue {
    match agg {
        EtlAggFn::CountRows => CellValue::Number(values.len() as f64),
        EtlAggFn::CountNonBlank => {
            CellValue::Number(values.iter().filter(|v| !v.is_blank()).count() as f64)
        }
        EtlAggFn::CountDistinct => {
            let mut set = HashSet::new();
            for v in values {
                if !v.is_blank() {
                    set.insert(cell_key_norm(v));
                }
            }
            CellValue::Number(set.len() as f64)
        }
        EtlAggFn::TextConcatComma => {
            let parts: Vec<String> = values
                .iter()
                .filter(|v| !v.is_blank())
                .map(cell_display_plain)
                .collect();
            CellValue::Text(parts.join(", "))
        }
        _ => {
            let mut nums: Vec<f64> = values
                .iter()
                .filter_map(|v| match v {
                    CellValue::Number(n) if n.is_finite() => Some(*n),
                    _ => None,
                })
                .collect();
            if nums.is_empty() {
                return CellValue::Blank;
            }
            match agg {
                EtlAggFn::Sum => CellValue::Number(nums.iter().sum()),
                EtlAggFn::Average => {
                    CellValue::Number(nums.iter().sum::<f64>() / (nums.len() as f64))
                }
                EtlAggFn::Min => {
                    CellValue::Number(nums.iter().copied().fold(f64::INFINITY, f64::min))
                }
                EtlAggFn::Max => {
                    CellValue::Number(nums.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                }
                EtlAggFn::Median => {
                    nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let mid = nums.len() / 2;
                    let med = if nums.len() % 2 == 1 {
                        nums[mid]
                    } else {
                        0.5 * (nums[mid - 1] + nums[mid])
                    };
                    CellValue::Number(med)
                }
                EtlAggFn::StdDevSample => {
                    if nums.len() < 2 {
                        CellValue::Blank
                    } else {
                        let m = nums.iter().sum::<f64>() / (nums.len() as f64);
                        let ss: f64 = nums.iter().map(|&x| (x - m).powi(2)).sum();
                        CellValue::Number((ss / ((nums.len() - 1) as f64)).sqrt())
                    }
                }
                _ => CellValue::Blank,
            }
        }
    }
}

impl QueryDataFrame {
    pub fn new(columns: Vec<String>, rows: Vec<Vec<CellValue>>) -> Self {
        let k = columns.len();
        Self {
            columns,
            col_types: vec![DataColumnType::Any; k],
            rows,
        }
    }

    pub fn from_delimited_csv(
        text: &str,
        delimiter: char,
        locale: GridLocaleId,
        ds: DateSystem,
    ) -> Self {
        let raw_rows = parse_rfc4180_delimited(text, delimiter);
        if raw_rows.is_empty() {
            return Self::new(Vec::new(), Vec::new());
        }
        let cols: Vec<String> = raw_rows[0]
            .iter()
            .enumerate()
            .map(|(i, h)| {
                if h.trim().is_empty() {
                    format!("Column{}", i + 1)
                } else {
                    h.trim().to_owned()
                }
            })
            .collect();
        let k = cols.len();
        let mut rows = Vec::with_capacity(raw_rows.len().saturating_sub(1));
        for r in raw_rows.into_iter().skip(1) {
            let mut vals = Vec::with_capacity(k);
            for i in 0..k {
                let cell_txt = r.get(i).map(|s| s.as_str()).unwrap_or("");
                let parsed = parse_formatted_input(cell_txt, locale, ds);
                vals.push(parsed.value);
            }
            rows.push(vals);
        }
        Self::new(cols, rows)
    }

    pub fn col_index(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name.trim()))
    }

    fn eval_predicate(
        &self,
        row: &[CellValue],
        pred: &RowFilterPredicate,
    ) -> Result<bool, EngineError> {
        let get_v = |col: &str| -> Result<&CellValue, EngineError> {
            let idx = self.col_index(col).ok_or_else(|| {
                EngineError::InvalidActionPayload(format!("ETL column '{}' not found", col))
            })?;
            Ok(row.get(idx).unwrap_or(&CellValue::Blank))
        };

        match pred {
            RowFilterPredicate::NotNull { col } => Ok(!get_v(col)?.is_blank()),
            RowFilterPredicate::IsNull { col } => Ok(get_v(col)?.is_blank()),
            RowFilterPredicate::Equals { col, target } => {
                Ok(cell_key_norm(get_v(col)?) == cell_key_norm(target))
            }
            RowFilterPredicate::NotEquals { col, target } => {
                Ok(cell_key_norm(get_v(col)?) != cell_key_norm(target))
            }
            RowFilterPredicate::GreaterThan { col, bound } => match get_v(col)? {
                CellValue::Number(n) => Ok(*n > *bound),
                _ => Ok(false),
            },
            RowFilterPredicate::GreaterOrEqual { col, bound } => match get_v(col)? {
                CellValue::Number(n) => Ok(*n >= *bound),
                _ => Ok(false),
            },
            RowFilterPredicate::LessThan { col, bound } => match get_v(col)? {
                CellValue::Number(n) => Ok(*n < *bound),
                _ => Ok(false),
            },
            RowFilterPredicate::LessOrEqual { col, bound } => match get_v(col)? {
                CellValue::Number(n) => Ok(*n <= *bound),
                _ => Ok(false),
            },
            RowFilterPredicate::Between { col, lo, hi } => match get_v(col)? {
                CellValue::Number(n) => Ok(*n >= *lo && *n <= *hi),
                _ => Ok(false),
            },
            RowFilterPredicate::TextContains {
                col,
                needle,
                case_sensitive,
            } => {
                let s = cell_display_plain(get_v(col)?);
                if *case_sensitive {
                    Ok(s.contains(needle))
                } else {
                    Ok(s.to_lowercase().contains(&needle.to_lowercase()))
                }
            }
            RowFilterPredicate::TextStartsWith {
                col,
                prefix,
                case_sensitive,
            } => {
                let s = cell_display_plain(get_v(col)?);
                if *case_sensitive {
                    Ok(s.starts_with(prefix))
                } else {
                    Ok(s.to_lowercase().starts_with(&prefix.to_lowercase()))
                }
            }
            RowFilterPredicate::TextEndsWith {
                col,
                suffix,
                case_sensitive,
            } => {
                let s = cell_display_plain(get_v(col)?);
                if *case_sensitive {
                    Ok(s.ends_with(suffix))
                } else {
                    Ok(s.to_lowercase().ends_with(&suffix.to_lowercase()))
                }
            }
            RowFilterPredicate::InSet { col, items } => {
                let s = cell_display_plain(get_v(col)?);
                Ok(items.iter().any(|it| it.eq_ignore_ascii_case(&s)))
            }
            RowFilterPredicate::And(list) => {
                for p in list {
                    if !self.eval_predicate(row, p)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            RowFilterPredicate::Or(list) => {
                for p in list {
                    if self.eval_predicate(row, p)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            RowFilterPredicate::Not(inner) => Ok(!self.eval_predicate(row, inner)?),
        }
    }

    fn eval_computed_expr(
        &self,
        row: &[CellValue],
        expr: &ComputedColExpr,
    ) -> Result<CellValue, EngineError> {
        let to_num = |v: &CellValue| -> Option<f64> {
            match v {
                CellValue::Number(n) if n.is_finite() => Some(*n),
                CellValue::Blank => Some(0.0),
                _ => None,
            }
        };
        match expr {
            ComputedColExpr::Const(v) => Ok(v.clone()),
            ComputedColExpr::Column(nm) => {
                let idx = self.col_index(nm).ok_or_else(|| {
                    EngineError::InvalidActionPayload(format!("ETL column '{}' not found", nm))
                })?;
                Ok(row.get(idx).cloned().unwrap_or(CellValue::Blank))
            }
            ComputedColExpr::Add(a, b) => {
                let va = self.eval_computed_expr(row, a)?;
                let vb = self.eval_computed_expr(row, b)?;
                match (to_num(&va), to_num(&vb)) {
                    (Some(x), Some(y)) => Ok(CellValue::Number(x + y)),
                    _ => Ok(CellValue::Blank),
                }
            }
            ComputedColExpr::Sub(a, b) => {
                let va = self.eval_computed_expr(row, a)?;
                let vb = self.eval_computed_expr(row, b)?;
                match (to_num(&va), to_num(&vb)) {
                    (Some(x), Some(y)) => Ok(CellValue::Number(x - y)),
                    _ => Ok(CellValue::Blank),
                }
            }
            ComputedColExpr::Mul(a, b) => {
                let va = self.eval_computed_expr(row, a)?;
                let vb = self.eval_computed_expr(row, b)?;
                match (to_num(&va), to_num(&vb)) {
                    (Some(x), Some(y)) => Ok(CellValue::Number(x * y)),
                    _ => Ok(CellValue::Blank),
                }
            }
            ComputedColExpr::Div(a, b) => {
                let va = self.eval_computed_expr(row, a)?;
                let vb = self.eval_computed_expr(row, b)?;
                match (to_num(&va), to_num(&vb)) {
                    (Some(x), Some(y)) if y.abs() > 1e-15 => Ok(CellValue::Number(x / y)),
                    _ => Ok(CellValue::Blank),
                }
            }
            ComputedColExpr::Concat { parts, separator } => {
                let mut toks = Vec::with_capacity(parts.len());
                for p in parts {
                    let v = self.eval_computed_expr(row, p)?;
                    if !v.is_blank() {
                        toks.push(cell_display_plain(&v));
                    }
                }
                Ok(CellValue::Text(toks.join(separator)))
            }
            ComputedColExpr::Coalesce(items) => {
                for it in items {
                    let v = self.eval_computed_expr(row, it)?;
                    if !v.is_blank() {
                        return Ok(v);
                    }
                }
                Ok(CellValue::Blank)
            }
            ComputedColExpr::Round(inner, digits) => {
                let v = self.eval_computed_expr(row, inner)?;
                if let Some(x) = to_num(&v) {
                    let scale = 10.0f64.powi(*digits);
                    Ok(CellValue::Number((x * scale).round() / scale))
                } else {
                    Ok(CellValue::Blank)
                }
            }
            ComputedColExpr::IfGtZero {
                cond,
                when_pos,
                otherwise,
            } => {
                let cv = self.eval_computed_expr(row, cond)?;
                if to_num(&cv).unwrap_or(0.0) > 0.0 {
                    self.eval_computed_expr(row, when_pos)
                } else {
                    self.eval_computed_expr(row, otherwise)
                }
            }
        }
    }

    pub fn apply_step(
        self,
        step: &EtlStep,
        locale: GridLocaleId,
        ds: DateSystem,
    ) -> Result<Self, EngineError> {
        match step {
            EtlStep::SelectColumns(names) => {
                let mut idxs = Vec::with_capacity(names.len());
                let mut cols = Vec::with_capacity(names.len());
                let mut types = Vec::with_capacity(names.len());
                for nm in names {
                    let idx = self.col_index(nm).ok_or_else(|| {
                        EngineError::InvalidActionPayload(format!("ETL column '{}' not found", nm))
                    })?;
                    idxs.push(idx);
                    cols.push(self.columns[idx].clone());
                    types.push(self.col_types[idx]);
                }
                let rows = self
                    .rows
                    .into_iter()
                    .map(|r| idxs.iter().map(|&i| r[i].clone()).collect())
                    .collect();
                Ok(Self {
                    columns: cols,
                    col_types: types,
                    rows,
                })
            }

            EtlStep::RemoveColumns(drop_names) => {
                let keep_names: Vec<String> = self
                    .columns
                    .iter()
                    .filter(|c| !drop_names.iter().any(|d| d.eq_ignore_ascii_case(c)))
                    .cloned()
                    .collect();
                self.apply_step(&EtlStep::SelectColumns(keep_names), locale, ds)
            }

            EtlStep::RenameColumns(pairs) => {
                let mut next = self;
                for (old_n, new_n) in pairs {
                    if let Some(idx) = next.col_index(old_n) {
                        next.columns[idx] = new_n.clone();
                    }
                }
                Ok(next)
            }

            EtlStep::ChangeColumnTypes(specs) => {
                let mut next = self;
                for (col_n, dt) in specs {
                    let idx = next.col_index(col_n).ok_or_else(|| {
                        EngineError::InvalidActionPayload(format!(
                            "ETL column '{}' not found",
                            col_n
                        ))
                    })?;
                    next.col_types[idx] = *dt;
                    for row in &mut next.rows {
                        row[idx] = coerce_to_col_type(&row[idx], *dt, locale, ds);
                    }
                }
                Ok(next)
            }

            EtlStep::FilterRows(pred) => {
                let mut kept = Vec::with_capacity(self.rows.len());
                for r in &self.rows {
                    if self.eval_predicate(r, pred)? {
                        kept.push(r.clone());
                    }
                }
                Ok(Self {
                    columns: self.columns,
                    col_types: self.col_types,
                    rows: kept,
                })
            }

            EtlStep::SortRows(keys) => {
                let mut resolved_keys = Vec::with_capacity(keys.len());
                for (cn, asc) in keys {
                    let idx = self.col_index(cn).ok_or_else(|| {
                        EngineError::InvalidActionPayload(format!(
                            "ETL sort column '{}' not found",
                            cn
                        ))
                    })?;
                    resolved_keys.push((idx, *asc));
                }
                let mut next = self;
                next.rows.sort_by(|a, b| {
                    for &(idx, asc) in &resolved_keys {
                        let ord = compare_cell_order(&a[idx], &b[idx]);
                        if ord != std::cmp::Ordering::Equal {
                            return if asc { ord } else { ord.reverse() };
                        }
                    }
                    std::cmp::Ordering::Equal
                });
                Ok(next)
            }

            EtlStep::KeepTopRows(n) => {
                let mut next = self;
                next.rows.truncate(*n);
                Ok(next)
            }

            EtlStep::SkipTopRows(n) => {
                let mut next = self;
                if *n >= next.rows.len() {
                    next.rows.clear();
                } else {
                    next.rows.drain(0..*n);
                }
                Ok(next)
            }

            EtlStep::DistinctByColumns(key_cols) => {
                let idxs: Vec<usize> = if key_cols.is_empty() {
                    (0..self.columns.len()).collect()
                } else {
                    key_cols
                        .iter()
                        .map(|c| {
                            self.col_index(c).ok_or_else(|| {
                                EngineError::InvalidActionPayload(format!(
                                    "ETL distinct column '{}' not found",
                                    c
                                ))
                            })
                        })
                        .collect::<Result<_, _>>()?
                };
                let mut seen = HashSet::new();
                let mut kept = Vec::new();
                for r in self.rows {
                    let sig: Vec<String> = idxs.iter().map(|&i| cell_key_norm(&r[i])).collect();
                    if seen.insert(sig) {
                        kept.push(r);
                    }
                }
                Ok(Self {
                    columns: self.columns,
                    col_types: self.col_types,
                    rows: kept,
                })
            }

            EtlStep::FillBlankCells { columns, direction } => {
                let idxs: Vec<usize> = columns.iter().filter_map(|c| self.col_index(c)).collect();
                let mut next = self;
                for idx in idxs {
                    match direction {
                        FillNullDirection::Down => {
                            let mut carry: Option<CellValue> = None;
                            for row in &mut next.rows {
                                if row[idx].is_blank() {
                                    if let Some(ref c) = carry {
                                        row[idx] = c.clone();
                                    }
                                } else {
                                    carry = Some(row[idx].clone());
                                }
                            }
                        }
                        FillNullDirection::Up => {
                            let mut carry: Option<CellValue> = None;
                            for row in next.rows.iter_mut().rev() {
                                if row[idx].is_blank() {
                                    if let Some(ref c) = carry {
                                        row[idx] = c.clone();
                                    }
                                } else {
                                    carry = Some(row[idx].clone());
                                }
                            }
                        }
                    }
                }
                Ok(next)
            }

            EtlStep::ReplaceTextInColumns {
                columns,
                old_text,
                new_text,
            } => {
                let idxs: Vec<usize> = columns.iter().filter_map(|c| self.col_index(c)).collect();
                let mut next = self;
                for row in &mut next.rows {
                    for &idx in &idxs {
                        if let CellValue::Text(ref s) = row[idx] {
                            if s.contains(old_text) {
                                row[idx] = CellValue::Text(s.replace(old_text, new_text));
                            }
                        }
                    }
                }
                Ok(next)
            }

            EtlStep::SplitColumnByDelimiter {
                column,
                delimiter,
                new_names,
            } => {
                let idx = self.col_index(column).ok_or_else(|| {
                    EngineError::InvalidActionPayload(format!("ETL column '{}' not found", column))
                })?;
                let parts_cnt = new_names.len().max(2);
                let mut out_cols = Vec::new();
                let mut out_types = Vec::new();
                for (i, c) in self.columns.iter().enumerate() {
                    if i == idx {
                        for p in 0..parts_cnt {
                            let nm = new_names
                                .get(p)
                                .cloned()
                                .unwrap_or_else(|| format!("{}.{}", c, p + 1));
                            out_cols.push(nm);
                            out_types.push(DataColumnType::Text);
                        }
                    } else {
                        out_cols.push(c.clone());
                        out_types.push(self.col_types[i]);
                    }
                }

                let mut out_rows = Vec::with_capacity(self.rows.len());
                for r in self.rows {
                    let mut nr = Vec::with_capacity(out_cols.len());
                    for (i, v) in r.into_iter().enumerate() {
                        if i == idx {
                            let txt = cell_display_plain(&v);
                            let splits: Vec<&str> = txt.splitn(parts_cnt, delimiter).collect();
                            for p in 0..parts_cnt {
                                match splits.get(p) {
                                    Some(seg) if !seg.is_empty() => {
                                        nr.push(CellValue::Text((*seg).to_owned()))
                                    }
                                    _ => nr.push(CellValue::Blank),
                                }
                            }
                        } else {
                            nr.push(v);
                        }
                    }
                    out_rows.push(nr);
                }
                Ok(Self {
                    columns: out_cols,
                    col_types: out_types,
                    rows: out_rows,
                })
            }

            EtlStep::MergeColumns {
                columns,
                separator,
                output_name,
            } => {
                let merge_idxs: Vec<usize> = columns
                    .iter()
                    .map(|c| {
                        self.col_index(c).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!(
                                "ETL column '{}' not found",
                                c
                            ))
                        })
                    })
                    .collect::<Result<_, _>>()?;
                if merge_idxs.is_empty() {
                    return Ok(self);
                }
                let anchor = merge_idxs[0];
                let merge_set: HashSet<usize> = merge_idxs.iter().copied().collect();

                let mut out_cols = Vec::new();
                let mut out_types = Vec::new();
                for (i, c) in self.columns.iter().enumerate() {
                    if i == anchor {
                        out_cols.push(output_name.clone());
                        out_types.push(DataColumnType::Text);
                    } else if !merge_set.contains(&i) {
                        out_cols.push(c.clone());
                        out_types.push(self.col_types[i]);
                    }
                }

                let mut out_rows = Vec::with_capacity(self.rows.len());
                for r in self.rows {
                    let merged_s = merge_idxs
                        .iter()
                        .filter_map(|&mi| {
                            if r[mi].is_blank() {
                                None
                            } else {
                                Some(cell_display_plain(&r[mi]))
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(separator);

                    let mut nr = Vec::with_capacity(out_cols.len());
                    for (i, v) in r.into_iter().enumerate() {
                        if i == anchor {
                            nr.push(CellValue::Text(merged_s.clone()));
                        } else if !merge_set.contains(&i) {
                            nr.push(v);
                        }
                    }
                    out_rows.push(nr);
                }

                Ok(Self {
                    columns: out_cols,
                    col_types: out_types,
                    rows: out_rows,
                })
            }

            EtlStep::UnpivotColumns {
                id_columns,
                attribute_col_name,
                value_col_name,
            } => {
                let id_idxs: Vec<usize> = id_columns
                    .iter()
                    .map(|c| {
                        self.col_index(c).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!(
                                "ETL column '{}' not found",
                                c
                            ))
                        })
                    })
                    .collect::<Result<_, _>>()?;
                let id_set: HashSet<usize> = id_idxs.iter().copied().collect();
                let val_idxs: Vec<usize> = (0..self.columns.len())
                    .filter(|i| !id_set.contains(i))
                    .collect();

                let mut out_cols: Vec<String> =
                    id_idxs.iter().map(|&i| self.columns[i].clone()).collect();
                out_cols.push(attribute_col_name.clone());
                out_cols.push(value_col_name.clone());

                let mut out_rows = Vec::new();
                for r in &self.rows {
                    let prefix: Vec<CellValue> = id_idxs.iter().map(|&i| r[i].clone()).collect();
                    for &vi in &val_idxs {
                        if r[vi].is_blank() {
                            continue;
                        }
                        let mut nr = prefix.clone();
                        nr.push(CellValue::Text(self.columns[vi].clone()));
                        nr.push(r[vi].clone());
                        out_rows.push(nr);
                    }
                }
                Ok(Self::new(out_cols, out_rows))
            }

            EtlStep::PivotColumn {
                pivot_col,
                value_col,
                agg,
            } => {
                let p_idx = self.col_index(pivot_col).ok_or_else(|| {
                    EngineError::InvalidActionPayload(format!(
                        "ETL pivot column '{}' not found",
                        pivot_col
                    ))
                })?;
                let v_idx = self.col_index(value_col).ok_or_else(|| {
                    EngineError::InvalidActionPayload(format!(
                        "ETL value column '{}' not found",
                        value_col
                    ))
                })?;
                let key_idxs: Vec<usize> = (0..self.columns.len())
                    .filter(|&i| i != p_idx && i != v_idx)
                    .collect();

                let mut distinct_pivots: Vec<String> = Vec::new();
                let mut groups: Vec<(Vec<CellValue>, HashMap<String, Vec<CellValue>>)> = Vec::new();
                let mut group_lookup: HashMap<Vec<String>, usize> = HashMap::new();

                for r in self.rows {
                    let p_lbl = cell_display_plain(&r[p_idx]);
                    if !p_lbl.is_empty() && !distinct_pivots.contains(&p_lbl) {
                        distinct_pivots.push(p_lbl.clone());
                    }
                    let k_vals: Vec<CellValue> = key_idxs.iter().map(|&i| r[i].clone()).collect();
                    let k_sig: Vec<String> = k_vals.iter().map(cell_key_norm).collect();
                    let g_idx = *group_lookup.entry(k_sig).or_insert_with(|| {
                        groups.push((k_vals, HashMap::new()));
                        groups.len() - 1
                    });
                    groups[g_idx]
                        .1
                        .entry(p_lbl)
                        .or_default()
                        .push(r[v_idx].clone());
                }

                let mut out_cols: Vec<String> =
                    key_idxs.iter().map(|&i| self.columns[i].clone()).collect();
                out_cols.extend(distinct_pivots.iter().cloned());

                let mut out_rows = Vec::with_capacity(groups.len());
                for (mut k_vals, bucket_map) in groups {
                    for p_lbl in &distinct_pivots {
                        let cell = match bucket_map.get(p_lbl) {
                            Some(vals) => evaluate_agg(vals, *agg),
                            None => CellValue::Blank,
                        };
                        k_vals.push(cell);
                    }
                    out_rows.push(k_vals);
                }
                Ok(Self::new(out_cols, out_rows))
            }

            EtlStep::GroupByAggregate {
                key_columns,
                aggregations,
            } => {
                let k_idxs: Vec<usize> = key_columns
                    .iter()
                    .map(|c| {
                        self.col_index(c).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!(
                                "ETL key column '{}' not found",
                                c
                            ))
                        })
                    })
                    .collect::<Result<_, _>>()?;
                let agg_specs: Vec<(String, usize, EtlAggFn)> = aggregations
                    .iter()
                    .map(|(out_nm, src_col, fn_k)| {
                        let idx = if *fn_k == EtlAggFn::CountRows && src_col.is_empty() {
                            0
                        } else {
                            self.col_index(src_col).ok_or_else(|| {
                                EngineError::InvalidActionPayload(format!(
                                    "ETL aggregate column '{}' not found",
                                    src_col
                                ))
                            })?
                        };
                        Ok((out_nm.clone(), idx, *fn_k))
                    })
                    .collect::<Result<_, EngineError>>()?;

                let mut groups: Vec<(Vec<CellValue>, Vec<Vec<CellValue>>)> = Vec::new();
                let mut lookup: HashMap<Vec<String>, usize> = HashMap::new();

                for r in self.rows {
                    let k_vals: Vec<CellValue> = k_idxs.iter().map(|&i| r[i].clone()).collect();
                    let sig: Vec<String> = k_vals.iter().map(cell_key_norm).collect();
                    let g_idx = *lookup.entry(sig).or_insert_with(|| {
                        groups.push((k_vals, vec![Vec::new(); agg_specs.len()]));
                        groups.len() - 1
                    });
                    for (a_i, &(_, src_i, _)) in agg_specs.iter().enumerate() {
                        groups[g_idx].1[a_i]
                            .push(r.get(src_i).cloned().unwrap_or(CellValue::Blank));
                    }
                }

                let mut out_cols: Vec<String> =
                    k_idxs.iter().map(|&i| self.columns[i].clone()).collect();
                for (out_nm, _, _) in &agg_specs {
                    out_cols.push(out_nm.clone());
                }

                let mut out_rows = Vec::with_capacity(groups.len());
                for (mut k_vals, buckets) in groups {
                    for (a_i, &(_, _, agg_fn)) in agg_specs.iter().enumerate() {
                        k_vals.push(evaluate_agg(&buckets[a_i], agg_fn));
                    }
                    out_rows.push(k_vals);
                }

                Ok(Self::new(out_cols, out_rows))
            }

            EtlStep::JoinWithFrame {
                right,
                left_keys,
                right_keys,
                kind,
                right_prefix,
            } => {
                if left_keys.is_empty() || left_keys.len() != right_keys.len() {
                    return Err(EngineError::InvalidActionPayload(
                        "ETL join requires non-empty matching left_keys and right_keys".to_owned(),
                    ));
                }
                let l_idxs: Vec<usize> = left_keys
                    .iter()
                    .map(|c| {
                        self.col_index(c).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!("left key '{}' not found", c))
                        })
                    })
                    .collect::<Result<_, _>>()?;
                let r_idxs: Vec<usize> = right_keys
                    .iter()
                    .map(|c| {
                        right.col_index(c).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!(
                                "right key '{}' not found",
                                c
                            ))
                        })
                    })
                    .collect::<Result<_, _>>()?;

                let r_key_set: HashSet<usize> = r_idxs.iter().copied().collect();
                let r_payload_idxs: Vec<usize> = match kind {
                    JoinKind::LeftAnti => Vec::new(),
                    JoinKind::RightAnti => (0..right.columns.len()).collect(),
                    _ => (0..right.columns.len())
                        .filter(|i| !r_key_set.contains(i))
                        .collect(),
                };

                let mut right_hash: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
                for (ri, r_row) in right.rows.iter().enumerate() {
                    let sig: Vec<String> =
                        r_idxs.iter().map(|&i| cell_key_norm(&r_row[i])).collect();
                    right_hash.entry(sig).or_default().push(ri);
                }

                if *kind == JoinKind::RightAnti {
                    let mut left_sigs: HashSet<Vec<String>> = HashSet::new();
                    for l_row in &self.rows {
                        left_sigs
                            .insert(l_idxs.iter().map(|&i| cell_key_norm(&l_row[i])).collect());
                    }
                    let kept: Vec<Vec<CellValue>> = right
                        .rows
                        .iter()
                        .filter(|rr| {
                            let sig: Vec<String> =
                                r_idxs.iter().map(|&i| cell_key_norm(&rr[i])).collect();
                            !left_sigs.contains(&sig)
                        })
                        .cloned()
                        .collect();
                    return Ok(Self::new(right.columns.clone(), kept));
                }

                let mut out_cols = self.columns.clone();
                for &rpi in &r_payload_idxs {
                    let rc = &right.columns[rpi];
                    let nm = if right_prefix.is_empty()
                        && !out_cols.iter().any(|c| c.eq_ignore_ascii_case(rc))
                    {
                        rc.clone()
                    } else {
                        format!("{}{}", right_prefix, rc)
                    };
                    out_cols.push(nm);
                }

                let mut matched_right = vec![false; right.rows.len()];
                let mut out_rows = Vec::new();

                for l_row in &self.rows {
                    let sig: Vec<String> =
                        l_idxs.iter().map(|&i| cell_key_norm(&l_row[i])).collect();
                    match right_hash.get(&sig) {
                        Some(r_matches) if !r_matches.is_empty() => {
                            if *kind == JoinKind::LeftAnti {
                                continue;
                            }
                            for &ri in r_matches {
                                matched_right[ri] = true;
                                let mut combined = l_row.clone();
                                for &rpi in &r_payload_idxs {
                                    combined.push(right.rows[ri][rpi].clone());
                                }
                                out_rows.push(combined);
                            }
                        }
                        _ => {
                            if matches!(
                                kind,
                                JoinKind::LeftOuter | JoinKind::FullOuter | JoinKind::LeftAnti
                            ) {
                                let mut combined = l_row.clone();
                                for _ in &r_payload_idxs {
                                    combined.push(CellValue::Blank);
                                }
                                out_rows.push(combined);
                            }
                        }
                    }
                }

                if matches!(kind, JoinKind::RightOuter | JoinKind::FullOuter) {
                    if matches!(kind, JoinKind::RightOuter) {
                        out_rows.retain(|_| false);
                        matched_right.fill(false);
                        let mut left_hash: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
                        for (li, lr) in self.rows.iter().enumerate() {
                            let sig: Vec<String> =
                                l_idxs.iter().map(|&i| cell_key_norm(&lr[i])).collect();
                            left_hash.entry(sig).or_default().push(li);
                        }
                        for rr in &right.rows {
                            let sig: Vec<String> =
                                r_idxs.iter().map(|&i| cell_key_norm(&rr[i])).collect();
                            if let Some(l_matches) = left_hash.get(&sig) {
                                for &li in l_matches {
                                    let mut combined = self.rows[li].clone();
                                    for &rpi in &r_payload_idxs {
                                        combined.push(rr[rpi].clone());
                                    }
                                    out_rows.push(combined);
                                }
                            } else {
                                let mut combined = vec![CellValue::Blank; self.columns.len()];
                                for (k_pos, &li_col) in l_idxs.iter().enumerate() {
                                    combined[li_col] = rr[r_idxs[k_pos]].clone();
                                }
                                for &rpi in &r_payload_idxs {
                                    combined.push(rr[rpi].clone());
                                }
                                out_rows.push(combined);
                            }
                        }
                    } else {
                        for (ri, was_hit) in matched_right.into_iter().enumerate() {
                            if !was_hit {
                                let mut combined = vec![CellValue::Blank; self.columns.len()];
                                for (k_pos, &li_col) in l_idxs.iter().enumerate() {
                                    combined[li_col] = right.rows[ri][r_idxs[k_pos]].clone();
                                }
                                for &rpi in &r_payload_idxs {
                                    combined.push(right.rows[ri][rpi].clone());
                                }
                                out_rows.push(combined);
                            }
                        }
                    }
                }

                Ok(Self::new(out_cols, out_rows))
            }

            EtlStep::AppendUnion(other) => {
                let mut union_cols = self.columns.clone();
                for oc in &other.columns {
                    if !union_cols.iter().any(|c| c.eq_ignore_ascii_case(oc)) {
                        union_cols.push(oc.clone());
                    }
                }
                let mut out_rows = Vec::with_capacity(self.rows.len() + other.rows.len());
                for lr in &self.rows {
                    let mut r = vec![CellValue::Blank; union_cols.len()];
                    for (i, v) in lr.iter().enumerate() {
                        r[i] = v.clone();
                    }
                    out_rows.push(r);
                }
                let map_pos: Vec<usize> = other
                    .columns
                    .iter()
                    .map(|oc| {
                        union_cols
                            .iter()
                            .position(|uc| uc.eq_ignore_ascii_case(oc))
                            .unwrap_or(0)
                    })
                    .collect();
                for orow in &other.rows {
                    let mut r = vec![CellValue::Blank; union_cols.len()];
                    for (i, v) in orow.iter().enumerate() {
                        r[map_pos[i]] = v.clone();
                    }
                    out_rows.push(r);
                }
                Ok(Self::new(union_cols, out_rows))
            }

            EtlStep::AddIndexColumn {
                name,
                start_at,
                step,
            } => {
                let mut next = self;
                next.columns.push(name.clone());
                next.col_types.push(DataColumnType::Int64);
                for (i, row) in next.rows.iter_mut().enumerate() {
                    let val = start_at + (i as i64) * step;
                    row.push(CellValue::Number(val as f64));
                }
                Ok(next)
            }

            EtlStep::AddComputedColumn { name, expr } => {
                let mut computed_vals = Vec::with_capacity(self.rows.len());
                for row in &self.rows {
                    computed_vals.push(self.eval_computed_expr(row, expr)?);
                }
                let mut next = self;
                next.columns.push(name.clone());
                next.col_types.push(DataColumnType::Any);
                for (row, val) in next.rows.iter_mut().zip(computed_vals) {
                    row.push(val);
                }
                Ok(next)
            }

            EtlStep::AddWindowColumn {
                name,
                partition_by,
                order_by,
                kind,
            } => {
                let p_idxs: Vec<usize> = partition_by
                    .iter()
                    .map(|c| {
                        self.col_index(c).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!(
                                "window partition column '{}' not found",
                                c
                            ))
                        })
                    })
                    .collect::<Result<_, _>>()?;
                let ord_spec = match order_by {
                    Some((oc, asc)) => Some((
                        self.col_index(oc).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!(
                                "window order column '{}' not found",
                                oc
                            ))
                        })?,
                        *asc,
                    )),
                    None => None,
                };

                let val_col_idx = match kind {
                    WindowFunctionKind::CumulativeSum { value_col }
                    | WindowFunctionKind::MovingAverage { value_col, .. }
                    | WindowFunctionKind::Lag { value_col, .. }
                    | WindowFunctionKind::Lead { value_col, .. } => {
                        Some(self.col_index(value_col).ok_or_else(|| {
                            EngineError::InvalidActionPayload(format!(
                                "window value column '{}' not found",
                                value_col
                            ))
                        })?)
                    }
                    _ => None,
                };

                let mut partitions: BTreeMap<Vec<String>, Vec<usize>> = BTreeMap::new();
                for (ri, r) in self.rows.iter().enumerate() {
                    let sig: Vec<String> = p_idxs.iter().map(|&pi| cell_key_norm(&r[pi])).collect();
                    partitions.entry(sig).or_default().push(ri);
                }

                let mut out_col_vals = vec![CellValue::Blank; self.rows.len()];

                for (_, mut row_indices) in partitions {
                    if let Some((oi, asc)) = ord_spec {
                        row_indices.sort_by(|&a, &b| {
                            let ord = compare_cell_order(&self.rows[a][oi], &self.rows[b][oi]);
                            if asc {
                                ord
                            } else {
                                ord.reverse()
                            }
                        });
                    }

                    match kind {
                        WindowFunctionKind::RowNumber => {
                            for (pos, &ri) in row_indices.iter().enumerate() {
                                out_col_vals[ri] = CellValue::Number((pos + 1) as f64);
                            }
                        }
                        WindowFunctionKind::Rank | WindowFunctionKind::DenseRank => {
                            let is_dense = matches!(kind, WindowFunctionKind::DenseRank);
                            let mut cur_rank = 1usize;
                            let mut prev_norm: Option<String> = None;
                            for (pos, &ri) in row_indices.iter().enumerate() {
                                let cur_norm = ord_spec
                                    .map(|(oi, _)| cell_key_norm(&self.rows[ri][oi]))
                                    .unwrap_or_default();
                                if let Some(ref pn) = prev_norm {
                                    if &cur_norm != pn {
                                        if is_dense {
                                            cur_rank += 1;
                                        } else {
                                            cur_rank = pos + 1;
                                        }
                                    }
                                }
                                prev_norm = Some(cur_norm);
                                out_col_vals[ri] = CellValue::Number(cur_rank as f64);
                            }
                        }
                        WindowFunctionKind::CumulativeSum { .. } => {
                            let vi = match val_col_idx {
                                Some(idx) => idx,
                                None => continue,
                            };
                            let mut acc = 0.0;
                            for &ri in &row_indices {
                                if let CellValue::Number(n) = self.rows[ri][vi] {
                                    if n.is_finite() {
                                        acc += n;
                                    }
                                }
                                out_col_vals[ri] = CellValue::Number(acc);
                            }
                        }
                        WindowFunctionKind::MovingAverage { window, .. } => {
                            let vi = match val_col_idx {
                                Some(idx) => idx,
                                None => continue,
                            };
                            let win = (*window).max(1);
                            let mut recent: Vec<f64> = Vec::new();
                            for &ri in &row_indices {
                                let v = match self.rows[ri][vi] {
                                    CellValue::Number(n) if n.is_finite() => n,
                                    _ => 0.0,
                                };
                                recent.push(v);
                                if recent.len() > win {
                                    recent.remove(0);
                                }
                                let avg = recent.iter().sum::<f64>() / (recent.len() as f64);
                                out_col_vals[ri] = CellValue::Number(avg);
                            }
                        }
                        WindowFunctionKind::Lag { offset, .. } => {
                            let vi = match val_col_idx {
                                Some(idx) => idx,
                                None => continue,
                            };
                            for (pos, &ri) in row_indices.iter().enumerate() {
                                if pos >= *offset {
                                    let src_ri = row_indices[pos - *offset];
                                    out_col_vals[ri] = self.rows[src_ri][vi].clone();
                                }
                            }
                        }
                        WindowFunctionKind::Lead { offset, .. } => {
                            let vi = match val_col_idx {
                                Some(idx) => idx,
                                None => continue,
                            };
                            for (pos, &ri) in row_indices.iter().enumerate() {
                                if pos + *offset < row_indices.len() {
                                    let src_ri = row_indices[pos + *offset];
                                    out_col_vals[ri] = self.rows[src_ri][vi].clone();
                                }
                            }
                        }
                    }
                }

                let mut next = self;
                next.columns.push(name.clone());
                next.col_types.push(DataColumnType::Any);
                for (row, val) in next.rows.iter_mut().zip(out_col_vals) {
                    row.push(val);
                }
                Ok(next)
            }
        }
    }

    pub fn run_pipeline(
        mut self,
        steps: &[EtlStep],
        locale: GridLocaleId,
        ds: DateSystem,
    ) -> Result<Self, EngineError> {
        for step in steps {
            self = self.apply_step(step, locale, ds)?;
        }
        Ok(self)
    }
}

impl WorkbookEngine {
    pub fn extract_dataframe_from_range(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
    ) -> Result<QueryDataFrame, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let cols_cnt = (rect.max_col - rect.min_col + 1) as usize;
        let mut cols = Vec::with_capacity(cols_cnt);

        for off in 0..cols_cnt {
            let c = rect.min_col + (off as u16);
            if has_headers {
                let h = cell_display_plain(&sh.get_value(CellAddr {
                    row: rect.min_row,
                    col: c,
                }));
                if !h.trim().is_empty() {
                    cols.push(h.trim().to_owned());
                    continue;
                }
            }
            cols.push(format!("Column{}", off + 1));
        }

        let r0 = if has_headers {
            rect.min_row + 1
        } else {
            rect.min_row
        };
        let mut rows = Vec::new();
        if r0 <= rect.max_row {
            for r in r0..=rect.max_row {
                let mut row_vals = Vec::with_capacity(cols_cnt);
                let mut non_blank = false;
                for off in 0..cols_cnt {
                    let v = sh.get_value(CellAddr {
                        row: r,
                        col: rect.min_col + (off as u16),
                    });
                    if !v.is_blank() {
                        non_blank = true;
                    }
                    row_vals.push(v);
                }
                if non_blank {
                    rows.push(row_vals);
                }
            }
        }
        Ok(QueryDataFrame::new(cols, rows))
    }

    pub fn extract_dataframe_from_table(
        &self,
        table_name: &str,
    ) -> Result<QueryDataFrame, EngineError> {
        let tbl = self
            .tables
            .iter()
            .find(|t| {
                t.name.eq_ignore_ascii_case(table_name)
                    || t.display_name.eq_ignore_ascii_case(table_name)
            })
            .ok_or_else(|| EngineError::TableNotFound(table_name.to_owned()))?;
        let data_rect = CellRect {
            min_row: tbl.rect.min_row,
            min_col: tbl.rect.min_col,
            max_row: tbl
                .rect
                .max_row
                .saturating_sub(tbl.totals_rows)
                .max(tbl.rect.min_row),
            max_col: tbl.rect.max_col,
        };
        self.extract_dataframe_from_range(tbl.sheet_id, data_rect, tbl.header_rows > 0)
    }

    pub fn execute_etl_pipeline_to_sheet(
        &mut self,
        source_frame: QueryDataFrame,
        steps: &[EtlStep],
        target_sheet: impl IntoSheetSelector,
        target_top_left: CellAddr,
        create_structured_table_name: Option<&str>,
    ) -> Result<(CellRect, QueryDataFrame), EngineError> {
        let dst_sid = target_sheet.resolve_sheet(self)?;
        let out_frame = source_frame.run_pipeline(steps, self.locale, self.date_system)?;
        if out_frame.columns.is_empty() {
            return Ok((CellRect::single(target_top_left), out_frame));
        }

        let total_rows = 1 + out_frame.rows.len();
        let total_cols = out_frame.columns.len();
        let out_rect = CellRect {
            min_row: target_top_left.row,
            min_col: target_top_left.col,
            max_row: target_top_left.row + (total_rows as u32) - 1,
            max_col: target_top_left.col + (total_cols as u16) - 1,
        };

        for r in out_rect.min_row..=out_rect.max_row {
            for c in out_rect.min_col..=out_rect.max_col {
                self.verify_sheet_cell_write_allowed(dst_sid, CellAddr { row: r, col: c })?;
            }
        }

        let frame_clone = out_frame.clone();
        self.run_checkpointed_edit(|eng| {
            let s_idx = dst_sid.0 as usize;
            for (ci, col_nm) in frame_clone.columns.iter().enumerate() {
                eng.sheets[s_idx].set_cell(
                    CellAddr {
                        row: target_top_left.row,
                        col: target_top_left.col + (ci as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text(col_nm.clone()),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
            for (ri, r_vals) in frame_clone.rows.iter().enumerate() {
                for (ci, v) in r_vals.iter().enumerate() {
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: target_top_left.row + 1 + (ri as u32),
                            col: target_top_left.col + (ci as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: v.clone(),
                            style: Default::default(),
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        if let Some(tbl_name) = create_structured_table_name {
            if out_rect.max_row > out_rect.min_row {
                let _ = self.create_table_from_range(dst_sid, tbl_name, out_rect, true)?;
            }
        }

        Ok((out_rect, out_frame))
    }
}
