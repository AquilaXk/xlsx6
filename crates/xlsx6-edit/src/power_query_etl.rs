use std::collections::HashSet;

use xlsx6_grid::{
    parse_formatted_input, CellAddr, CellRect, CellValue, DateSystem, GridLocaleId, StoredCell,
};

use crate::clipboard::parse_rfc4180_delimited;
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

mod steps;
/// Logical data type assigned to a column in a `QueryDataFrame`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataColumnType {
    Any,
    Number,
    Int64,
    Text,
    Logical,
    DateSerial,
}

/// In-memory tabular dataframe processed by the built-in ETL pipeline.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryDataFrame {
    pub columns: Vec<String>,
    pub col_types: Vec<DataColumnType>,
    pub rows: Vec<Vec<CellValue>>,
}

/// Boolean predicate tree used to filter rows in a `QueryDataFrame`.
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

/// Aggregation function supported by `EtlStep::GroupBy`.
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

/// Relational join strategy supported by `EtlStep::Join`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    LeftOuter,
    RightOuter,
    FullOuter,
    LeftAnti,
    RightAnti,
}

/// Direction used when filling null or blank cells from neighboring rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillNullDirection {
    Down,
    Up,
}

/// Expression tree evaluated per row to derive a computed ETL column.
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

/// Analytic window function computed over partitioned and ordered ETL rows.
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

/// Single composable transformation step executed by `QueryDataFrame::run_pipeline`.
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
    /// Creates a `QueryDataFrame` with `DataColumnType::Any` assigned to every column.
    pub fn new(columns: Vec<String>, rows: Vec<Vec<CellValue>>) -> Self {
        let k = columns.len();
        Self {
            columns,
            col_types: vec![DataColumnType::Any; k],
            rows,
        }
    }

    /// Parses delimited CSV text into a `QueryDataFrame` using the given locale and date system.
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

    /// Looks up a column's 0-based index using trimmed ASCII case-insensitive matching.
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

    /// Executes a sequence of `EtlStep` transformations in order and returns the resulting dataframe.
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
    /// Extracts a `QueryDataFrame` from a rectangular cell range on `sheet`.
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

    /// Extracts a `QueryDataFrame` from a named spreadsheet table in the workbook.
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

    /// Runs an ETL pipeline on `source_frame` and writes the output headers and rows onto `target_sheet`.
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
