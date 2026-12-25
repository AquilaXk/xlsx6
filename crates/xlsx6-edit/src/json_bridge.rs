#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;

use xlsx6_formula::FillAxisDirection;
use xlsx6_grid::{
    AboveAverageSpec, AutoFilterSpec, BorderEdge, BorderKind, BorderSpec, CalcError, CalcMode,
    CalcPrSpec, CellAddr, CellIsOperator, CellRect, CellValue, CfRule, CfRuleKind, CfTextOperator,
    CfTimePeriod, Cfvo, CfvoType, ColorFilterSpec, ColorScaleSpec, ColorSpec,
    ConditionalFormattingBlock, CustomCfIcon, CustomFilterClause, CustomFilterOp,
    CustomFiltersSpec, DataBarAxisPosition, DataBarDirection, DataBarSpec, DateGroupItem,
    DateGroupingLevel, DateSystem, DefinedNameRecord, DiscreteFilters, DxfId, DynamicFilterSpec,
    DynamicFilterType, FillSpec, FilterColumnPredicate, FilterColumnSpec, FontSpec, GridLocaleId,
    HAlign, HyperlinkSpec, HyperlinkTarget, IconSetKind, IconSetSpec, PageMargins, PageOrientation,
    PageSetup, SheetId, SheetVisibility, SortByKind, SortConditionSpec, SortStateSpec, Sqref,
    Style, StyleRegistry, Top10FilterSpec, Top10Spec, VAlign,
};

use crate::editor_meta::EditorMetadata;
use crate::financial_model_builder::ConsolidateFunction;
use crate::find_replace::{MatchMode, SearchDirection, SearchScope, SearchTarget, ValueTypeMask};
use crate::goal_seek_stats::{
    ConstraintRelation, ScenarioCellEntry, SolverConstraintSpec, SolverObjectiveKind,
    SolverVariableSpec, VariableDomain,
};
use crate::named_styles::NamedCellStyleEntry;
use crate::outline_print::{SheetOutlineSpec, SheetPrintLayoutSpec};
use crate::pivot_engine::{
    CalculatedPivotField, DateBucketKind, FieldBucketing, NumericBinSpec, PivotAxisField,
    PivotBaseItem, PivotFieldSortMode, PivotFilterField, PivotLayoutForm, PivotSlicerSpec,
    PivotSource, PivotSummaryFn, PivotTableSpec, PivotValueField, ShowValuesAs,
};
use crate::power_query_etl::{
    ComputedColExpr, DataColumnType, EtlAggFn, FillNullDirection, JoinKind, RowFilterPredicate,
    WindowFunctionKind,
};
use crate::protection_audit::{ColumnParseFormat, ProtectedEditRange, TextSplitMode};
use crate::schema_validator_inspector::RedactionStrategy;
use crate::sparklines_charts::{
    AxisScaleKind, ChartAxisSpec, ChartKind, ChartSeriesSpec, ChartSpec, LegendPlacement,
    SparklineAxisMode, SparklineEmptyMode, SparklineGroupSpec, SparklineItemSpec, SparklineKind,
    SparklinePalette, TrendlineKind, TrendlineSpec,
};
use crate::{
    BorderPreset, CellNote, CellProtectionFlags, CollabOp, ConsolidateOptions, DataValidationKind,
    DataValidationRule, EditorAction, EngineError, EtlStep, FillSeriesMode, FindQuery,
    GoToSpecialKind, GoalSeekOptions, PasteMathOp, PasteMode, PasteSpecialOptions, QueryDataFrame,
    ScenarioSpec, SheetProtectionSpec, SpreadsheetSolverModel, StylePatch, SubtotalSpec,
    TableTotalsFn, TextCaseTransform, TextToColumnsSpec, ThreadedReply, ValidationErrorStyle,
    WorkbookProtectionSpec, WorkbookSanitizerPolicy,
};

pub const MAX_JSON_DEPTH: usize = 64;
pub const MAX_JSON_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_obj(&self) -> Result<&BTreeMap<String, JsonValue>, String> {
        match self {
            JsonValue::Object(m) => Ok(m),
            _ => Err("expected JSON object".to_owned()),
        }
    }

    pub fn as_arr(&self) -> Result<&[JsonValue], String> {
        match self {
            JsonValue::Array(a) => Ok(a),
            _ => Err("expected JSON array".to_owned()),
        }
    }

    pub fn as_str(&self) -> Result<&str, String> {
        match self {
            JsonValue::Str(s) => Ok(s.as_str()),
            _ => Err("expected JSON string".to_owned()),
        }
    }

    pub fn as_bool(&self) -> Result<bool, String> {
        match self {
            JsonValue::Bool(b) => Ok(*b),
            _ => Err("expected JSON boolean".to_owned()),
        }
    }

    pub fn to_compact_string(&self) -> String {
        let mut out = String::new();
        self.write_into(&mut out);
        out
    }

    fn write_into(&self, out: &mut String) {
        match self {
            JsonValue::Null => out.push_str("null"),
            JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            JsonValue::Number(n) => {
                if n.is_finite() {
                    if *n == 0.0 {
                        out.push('0');
                    } else {
                        let _ = write!(out, "{}", n);
                    }
                } else {
                    let _ = write!(out, "{{\"$f64_bits\":\"{:016x}\"}}", n.to_bits());
                }
            }
            JsonValue::Str(s) => write_escaped_json_str(out, s),
            JsonValue::Array(items) => {
                out.push('[');
                for (i, it) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    it.write_into(out);
                }
                out.push(']');
            }
            JsonValue::Object(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_escaped_json_str(out, k);
                    out.push(':');
                    v.write_into(out);
                }
                out.push('}');
            }
        }
    }

    pub fn parse(input: &str) -> Result<Self, String> {
        if input.len() > MAX_JSON_BYTES {
            return Err("JSON payload exceeds maximum size limit".to_owned());
        }
        let bytes = input.as_bytes();
        let (val, end_pos) = parse_value(bytes, 0, 0)?;
        let trailing = skip_ws(bytes, end_pos);
        if trailing != bytes.len() {
            return Err("unexpected trailing characters after JSON value".to_owned());
        }
        Ok(val)
    }
}

fn write_escaped_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

fn parse_string(bytes: &[u8], mut i: usize) -> Result<(String, usize), String> {
    if i >= bytes.len() || bytes[i] != b'"' {
        return Err("expected '\"' at start of string".to_owned());
    }
    i += 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Ok((out, i + 1));
        }
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return Err("unterminated JSON string escape".to_owned());
            }
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{0008}'),
                b'f' => out.push('\u{000C}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    if i + 4 >= bytes.len() {
                        return Err("truncated \\uXXXX escape".to_owned());
                    }
                    let hex1 = std::str::from_utf8(&bytes[i + 1..=i + 4])
                        .map_err(|_| "invalid UTF-8 in \\u escape".to_owned())?;
                    let u1 = u16::from_str_radix(hex1, 16)
                        .map_err(|_| "invalid hex in \\u escape".to_owned())?;
                    i += 4;
                    if (0xD800..=0xDBFF).contains(&u1)
                        && i + 6 < bytes.len()
                        && bytes[i + 1] == b'\\'
                        && bytes[i + 2] == b'u'
                    {
                        if let Ok(hex2) = std::str::from_utf8(&bytes[i + 3..=i + 6]) {
                            if let Ok(u2) = u16::from_str_radix(hex2, 16) {
                                if (0xDC00..=0xDFFF).contains(&u2) {
                                    let cp = 0x10000
                                        + (((u1 as u32) - 0xD800) << 10)
                                        + ((u2 as u32) - 0xDC00);
                                    if let Some(ch) = char::from_u32(cp) {
                                        out.push(ch);
                                        i += 6;
                                        i += 1;
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                    let ch = char::from_u32(u1 as u32).unwrap_or('\u{FFFD}');
                    out.push(ch);
                }
                _ => return Err("invalid JSON escape character".to_owned()),
            }
            i += 1;
        } else {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\\' {
                i += 1;
            }
            let seg = std::str::from_utf8(&bytes[start..i])
                .map_err(|_| "invalid UTF-8 in JSON string".to_owned())?;
            out.push_str(seg);
        }
    }
    Err("unterminated JSON string".to_owned())
}

fn parse_value(bytes: &[u8], pos: usize, depth: usize) -> Result<(JsonValue, usize), String> {
    if depth > MAX_JSON_DEPTH {
        return Err("JSON nesting depth exceeds limit".to_owned());
    }
    let i = skip_ws(bytes, pos);
    if i >= bytes.len() {
        return Err("unexpected end of JSON".to_owned());
    }
    match bytes[i] {
        b'n' => {
            if bytes[i..].starts_with(b"null") {
                Ok((JsonValue::Null, i + 4))
            } else {
                Err("invalid literal starting with 'n'".to_owned())
            }
        }
        b't' => {
            if bytes[i..].starts_with(b"true") {
                Ok((JsonValue::Bool(true), i + 4))
            } else {
                Err("invalid literal starting with 't'".to_owned())
            }
        }
        b'f' => {
            if bytes[i..].starts_with(b"false") {
                Ok((JsonValue::Bool(false), i + 5))
            } else {
                Err("invalid literal starting with 'f'".to_owned())
            }
        }
        b'"' => {
            let (s, next) = parse_string(bytes, i)?;
            Ok((JsonValue::Str(s), next))
        }
        b'[' => {
            let mut cur = skip_ws(bytes, i + 1);
            let mut items = Vec::new();
            if cur < bytes.len() && bytes[cur] == b']' {
                return Ok((JsonValue::Array(items), cur + 1));
            }
            loop {
                let (val, next) = parse_value(bytes, cur, depth + 1)?;
                items.push(val);
                cur = skip_ws(bytes, next);
                if cur >= bytes.len() {
                    return Err("unterminated JSON array".to_owned());
                }
                if bytes[cur] == b',' {
                    cur += 1;
                    continue;
                }
                if bytes[cur] == b']' {
                    return Ok((JsonValue::Array(items), cur + 1));
                }
                return Err("expected ',' or ']' in JSON array".to_owned());
            }
        }
        b'{' => {
            let mut cur = skip_ws(bytes, i + 1);
            let mut map = BTreeMap::new();
            if cur < bytes.len() && bytes[cur] == b'}' {
                return Ok((JsonValue::Object(map), cur + 1));
            }
            loop {
                cur = skip_ws(bytes, cur);
                let (key, after_k) = parse_string(bytes, cur)?;
                cur = skip_ws(bytes, after_k);
                if cur >= bytes.len() || bytes[cur] != b':' {
                    return Err("expected ':' after object key".to_owned());
                }
                let (val, after_v) = parse_value(bytes, cur + 1, depth + 1)?;
                map.insert(key, val);
                cur = skip_ws(bytes, after_v);
                if cur >= bytes.len() {
                    return Err("unterminated JSON object".to_owned());
                }
                if bytes[cur] == b',' {
                    cur += 1;
                    continue;
                }
                if bytes[cur] == b'}' {
                    return Ok((JsonValue::Object(map), cur + 1));
                }
                return Err("expected ',' or '}' in JSON object".to_owned());
            }
        }
        _ => {
            let mut end = i;
            while end < bytes.len()
                && (bytes[end].is_ascii_digit()
                    || matches!(bytes[end], b'-' | b'+' | b'.' | b'e' | b'E'))
            {
                end += 1;
            }
            if end == i {
                return Err("unexpected token in JSON".to_owned());
            }
            let s = std::str::from_utf8(&bytes[i..end])
                .map_err(|_| "invalid UTF-8 in JSON number".to_owned())?;
            let num: f64 = s
                .parse()
                .map_err(|_| format!("invalid JSON number '{}'", s))?;
            Ok((JsonValue::Number(num), end))
        }
    }
}

pub trait JsonCodec: Sized {
    fn to_json(&self) -> JsonValue;
    fn from_json(v: &JsonValue) -> Result<Self, String>;
}

fn req_field<T: JsonCodec>(obj: &BTreeMap<String, JsonValue>, key: &str) -> Result<T, String> {
    let val = obj
        .get(key)
        .ok_or_else(|| format!("missing JSON field '{}'", key))?;
    T::from_json(val)
}

fn req_str<'a>(obj: &'a BTreeMap<String, JsonValue>, key: &str) -> Result<&'a str, String> {
    obj.get(key)
        .ok_or_else(|| format!("missing JSON string field '{}'", key))?
        .as_str()
}

impl JsonCodec for bool {
    fn to_json(&self) -> JsonValue {
        JsonValue::Bool(*self)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        v.as_bool()
    }
}

impl JsonCodec for String {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.clone())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(v.as_str()?.to_owned())
    }
}

impl JsonCodec for char {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.to_string())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let s = v.as_str()?;
        let mut chs = s.chars();
        let c = chs.next().ok_or_else(|| "empty char string".to_owned())?;
        if chs.next().is_some() {
            return Err("expected single-char string".to_owned());
        }
        Ok(c)
    }
}

impl JsonCodec for f64 {
    fn to_json(&self) -> JsonValue {
        JsonValue::Number(*self)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        match v {
            JsonValue::Number(n) => Ok(*n),
            JsonValue::Object(m) => {
                if let Some(JsonValue::Str(hex)) = m.get("$f64_bits") {
                    let bits = u64::from_str_radix(hex, 16)
                        .map_err(|_| "invalid $f64_bits hex".to_owned())?;
                    Ok(f64::from_bits(bits))
                } else {
                    Err("expected JSON number".to_owned())
                }
            }
            _ => Err("expected JSON number".to_owned()),
        }
    }
}

macro_rules! impl_int_json {
    ($($t:ty),*) => {
        $(
            impl JsonCodec for $t {
                fn to_json(&self) -> JsonValue {
                    JsonValue::Number(*self as f64)
                }
                fn from_json(v: &JsonValue) -> Result<Self, String> {
                    match v {
                        JsonValue::Number(n) if n.is_finite() => Ok(n.trunc() as $t),
                        JsonValue::Str(s) => s.parse::<$t>().map_err(|_| "invalid int string".to_owned()),
                        _ => Err("expected integer JSON number".to_owned()),
                    }
                }
            }
        )*
    };
}

impl_int_json!(u8, u16, u32, usize, i8, i16, i32);

impl JsonCodec for i64 {
    fn to_json(&self) -> JsonValue {
        if self.unsigned_abs() <= (1u64 << 53) {
            JsonValue::Number(*self as f64)
        } else {
            JsonValue::Str(self.to_string())
        }
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        match v {
            JsonValue::Number(n) if n.is_finite() => Ok(n.trunc() as i64),
            JsonValue::Str(s) => s
                .parse::<i64>()
                .map_err(|_| "invalid i64 string".to_owned()),
            _ => Err("expected i64 number or string".to_owned()),
        }
    }
}

impl<T: JsonCodec> JsonCodec for Option<T> {
    fn to_json(&self) -> JsonValue {
        match self {
            None => JsonValue::Null,
            Some(inner) => {
                // Disambiguate Option<Option<T>> when inner serializes to Null
                let encoded = inner.to_json();
                if matches!(encoded, JsonValue::Null) {
                    let mut m = BTreeMap::new();
                    m.insert("$some".to_owned(), JsonValue::Null);
                    JsonValue::Object(m)
                } else {
                    encoded
                }
            }
        }
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        match v {
            JsonValue::Null => Ok(None),
            JsonValue::Object(m) if m.len() == 1 && m.contains_key("$some") => {
                let inner_v = match m.get("$some") {
                    Some(x) => x,
                    None => &JsonValue::Null,
                };
                Ok(Some(T::from_json(inner_v)?))
            }
            other => Ok(Some(T::from_json(other)?)),
        }
    }
}

impl<T: JsonCodec> JsonCodec for Box<T> {
    fn to_json(&self) -> JsonValue {
        (**self).to_json()
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(Box::new(T::from_json(v)?))
    }
}

impl<T: JsonCodec> JsonCodec for Vec<T> {
    fn to_json(&self) -> JsonValue {
        JsonValue::Array(self.iter().map(|x| x.to_json()).collect())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let arr = v.as_arr()?;
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            out.push(T::from_json(item)?);
        }
        Ok(out)
    }
}

impl JsonCodec for [u8; 32] {
    fn to_json(&self) -> JsonValue {
        let mut hex = String::with_capacity(64);
        for b in self {
            let _ = write!(hex, "{:02x}", b);
        }
        JsonValue::Str(hex)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let s = v.as_str()?;
        if s.len() != 64 {
            return Err("expected 64-char hex digest".to_owned());
        }
        let mut out = [0u8; 32];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
                .map_err(|_| "invalid hex byte".to_owned())?;
        }
        Ok(out)
    }
}

impl JsonCodec for BTreeSet<String> {
    fn to_json(&self) -> JsonValue {
        JsonValue::Array(self.iter().cloned().map(JsonValue::Str).collect())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let arr = v.as_arr()?;
        let mut out = BTreeSet::new();
        for it in arr {
            out.insert(it.as_str()?.to_owned());
        }
        Ok(out)
    }
}

impl JsonCodec for HashSet<String> {
    fn to_json(&self) -> JsonValue {
        let mut sorted: Vec<String> = self.iter().cloned().collect();
        sorted.sort();
        JsonValue::Array(sorted.into_iter().map(JsonValue::Str).collect())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let arr = v.as_arr()?;
        let mut out = HashSet::with_capacity(arr.len());
        for it in arr {
            out.insert(it.as_str()?.to_owned());
        }
        Ok(out)
    }
}

impl<K: JsonCodec + Ord, V: JsonCodec> JsonCodec for BTreeMap<K, V> {
    fn to_json(&self) -> JsonValue {
        let mut entries = Vec::with_capacity(self.len());
        for (k, v) in self {
            entries.push(JsonValue::Array(vec![k.to_json(), v.to_json()]));
        }
        JsonValue::Array(entries)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let arr = v.as_arr()?;
        let mut out = BTreeMap::new();
        for pair in arr {
            let p = pair.as_arr()?;
            if p.len() != 2 {
                return Err("expected [key, val] pair".to_owned());
            }
            out.insert(K::from_json(&p[0])?, V::from_json(&p[1])?);
        }
        Ok(out)
    }
}

impl<A: JsonCodec, B: JsonCodec> JsonCodec for (A, B) {
    fn to_json(&self) -> JsonValue {
        JsonValue::Array(vec![self.0.to_json(), self.1.to_json()])
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let arr = v.as_arr()?;
        if arr.len() != 2 {
            return Err("expected 2-tuple array".to_owned());
        }
        Ok((A::from_json(&arr[0])?, B::from_json(&arr[1])?))
    }
}

impl<A: JsonCodec, B: JsonCodec, C: JsonCodec> JsonCodec for (A, B, C) {
    fn to_json(&self) -> JsonValue {
        JsonValue::Array(vec![self.0.to_json(), self.1.to_json(), self.2.to_json()])
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let arr = v.as_arr()?;
        if arr.len() != 3 {
            return Err("expected 3-tuple array".to_owned());
        }
        Ok((
            A::from_json(&arr[0])?,
            B::from_json(&arr[1])?,
            C::from_json(&arr[2])?,
        ))
    }
}

macro_rules! impl_unit_enum_json {
    ($ty:ty, $($var:ident),+ $(,)?) => {
        impl JsonCodec for $ty {
            fn to_json(&self) -> JsonValue {
                let s = match self {
                    $(Self::$var => stringify!($var),)+
                };
                JsonValue::Str(s.to_owned())
            }
            fn from_json(v: &JsonValue) -> Result<Self, String> {
                match v.as_str()? {
                    $(stringify!($var) => Ok(Self::$var),)+
                    other => Err(format!("unknown {} variant '{}'", stringify!($ty), other)),
                }
            }
        }
    };
}

macro_rules! impl_struct_json {
    ($ty:ident { $($field:ident),* $(,)? }) => {
        impl JsonCodec for $ty {
            fn to_json(&self) -> JsonValue {
                let mut m = BTreeMap::new();
                $(
                    m.insert(stringify!($field).to_owned(), self.$field.to_json());
                )*
                JsonValue::Object(m)
            }
            fn from_json(v: &JsonValue) -> Result<Self, String> {
                let obj = v.as_obj()?;
                Ok(Self {
                    $(
                        $field: req_field(obj, stringify!($field))?,
                    )*
                })
            }
        }
    };
}

impl JsonCodec for SheetId {
    fn to_json(&self) -> JsonValue {
        self.0.to_json()
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(SheetId(u16::from_json(v)?))
    }
}

impl JsonCodec for DxfId {
    fn to_json(&self) -> JsonValue {
        self.0.to_json()
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(DxfId(u32::from_json(v)?))
    }
}

impl JsonCodec for CellAddr {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.to_a1())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        match v {
            JsonValue::Str(s) => CellAddr::from_a1(s).map_err(|e| format!("{:?}", e)),
            JsonValue::Object(obj) => {
                let row: u32 = req_field(obj, "row")?;
                let col: u16 = req_field(obj, "col")?;
                CellAddr::new(row, col).map_err(|e| format!("{:?}", e))
            }
            _ => Err("expected A1 string or {row,col} for CellAddr".to_owned()),
        }
    }
}

impl JsonCodec for CellRect {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.to_a1_range())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        match v {
            JsonValue::Str(s) => CellRect::from_a1_range_lenient(s).map_err(|e| format!("{:?}", e)),
            JsonValue::Object(obj) => {
                let min_row: u32 = req_field(obj, "min_row")?;
                let min_col: u16 = req_field(obj, "min_col")?;
                let max_row: u32 = req_field(obj, "max_row")?;
                let max_col: u16 = req_field(obj, "max_col")?;
                CellRect::new(min_row, min_col, max_row, max_col).map_err(|e| format!("{:?}", e))
            }
            _ => Err("expected A1 range string or object for CellRect".to_owned()),
        }
    }
}

impl JsonCodec for Sqref {
    fn to_json(&self) -> JsonValue {
        self.0.to_json()
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(Sqref(Vec::<CellRect>::from_json(v)?))
    }
}

impl JsonCodec for CalcError {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.as_excel_str().to_owned())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let s = v.as_str()?;
        CalcError::from_excel_str(s).ok_or_else(|| format!("unknown CalcError '{}'", s))
    }
}

impl JsonCodec for CellValue {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            CellValue::Blank => {
                m.insert("kind".to_owned(), JsonValue::Str("Blank".to_owned()));
            }
            CellValue::Number(n) => {
                m.insert("kind".to_owned(), JsonValue::Str("Number".to_owned()));
                m.insert("val".to_owned(), n.to_json());
            }
            CellValue::Text(s) => {
                m.insert("kind".to_owned(), JsonValue::Str("Text".to_owned()));
                m.insert("val".to_owned(), s.to_json());
            }
            CellValue::Bool(b) => {
                m.insert("kind".to_owned(), JsonValue::Str("Bool".to_owned()));
                m.insert("val".to_owned(), b.to_json());
            }
            CellValue::Error(e) => {
                m.insert("kind".to_owned(), JsonValue::Str("Error".to_owned()));
                m.insert("val".to_owned(), e.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "kind")? {
            "Blank" => Ok(CellValue::Blank),
            "Number" => Ok(CellValue::Number(req_field(obj, "val")?)),
            "Text" => Ok(CellValue::Text(req_field(obj, "val")?)),
            "Bool" => Ok(CellValue::Bool(req_field(obj, "val")?)),
            "Error" => Ok(CellValue::Error(req_field(obj, "val")?)),
            other => Err(format!("unknown CellValue kind '{}'", other)),
        }
    }
}

// Unit enums
impl_unit_enum_json!(PageOrientation, Portrait, Landscape);
impl_unit_enum_json!(DateSystem, Excel1900, Excel1904, Proleptic1900);
impl_unit_enum_json!(
    GridLocaleId,
    EnUs,
    EnGb,
    EnAu,
    EnCa,
    KoKr,
    JaJp,
    DeDe,
    DeAt,
    DeCh,
    FrFr,
    FrCa,
    FrCh,
    EsEs,
    EsMx,
    EsAr
);
impl_unit_enum_json!(BorderKind, None, Thin, Medium, Thick, Double, Dashed, Dotted);
impl_unit_enum_json!(HAlign, General, Left, Center, Right, Fill, Justify);
impl_unit_enum_json!(VAlign, Bottom, Center, Top);
impl_unit_enum_json!(SheetVisibility, Visible, Hidden, VeryHidden);
impl_unit_enum_json!(CalcMode, Auto, AutoNoTable, Manual);
impl_unit_enum_json!(FillAxisDirection, Down, Up, Right, Left);
impl_unit_enum_json!(DataBarDirection, Context, LeftToRight, RightToLeft);
impl_unit_enum_json!(DataBarAxisPosition, Automatic, Midpoint, None);
impl_unit_enum_json!(
    IconSetKind,
    Arrows3,
    Arrows3Gray,
    Flags3,
    TrafficLights3Unrimmed,
    TrafficLights3Rimmed,
    Signs3,
    Symbols3Circled,
    Symbols3Uncircled,
    Stars3,
    Triangles3,
    Arrows4,
    Arrows4Gray,
    RedToBlack4,
    Rating4,
    TrafficLights4,
    Arrows5,
    Arrows5Gray,
    Rating5,
    Quarters5,
    Boxes5,
    NoIcons
);
impl_unit_enum_json!(
    CellIsOperator,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
    Equal,
    NotEqual,
    Between,
    NotBetween
);
impl_unit_enum_json!(
    CfTimePeriod,
    Today,
    Yesterday,
    Tomorrow,
    Last7Days,
    ThisWeek,
    LastWeek,
    NextWeek,
    ThisMonth,
    LastMonth,
    NextMonth
);
impl_unit_enum_json!(
    CfTextOperator,
    ContainsText,
    NotContainsText,
    BeginsWith,
    EndsWith
);
impl_unit_enum_json!(CfvoType, Min, Max, AutoMin, AutoMax, Num, Percent, Percentile, Formula);
impl_unit_enum_json!(DateGroupingLevel, Year, Month, Day, Hour, Minute, Second);
impl_unit_enum_json!(
    CustomFilterOp,
    Equal,
    NotEqual,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual
);
impl_unit_enum_json!(
    DynamicFilterType,
    Null,
    AboveAverage,
    BelowAverage,
    Today,
    Yesterday,
    Tomorrow,
    ThisWeek,
    LastWeek,
    NextWeek,
    ThisMonth,
    LastMonth,
    NextMonth,
    ThisQuarter,
    LastQuarter,
    NextQuarter,
    ThisYear,
    LastYear,
    NextYear,
    YearToDate,
    Q1,
    Q2,
    Q3,
    Q4,
    M1,
    M2,
    M3,
    M4,
    M5,
    M6,
    M7,
    M8,
    M9,
    M10,
    M11,
    M12
);
impl_unit_enum_json!(SortByKind, Value, CellColor, FontColor, Icon);
impl_unit_enum_json!(
    BorderPreset,
    NoBorders,
    AllBorders,
    Outline,
    ThickBoxBorder,
    InsideGrid,
    InsideHorizontal,
    InsideVertical,
    TopEdge,
    BottomEdge,
    LeftEdge,
    RightEdge,
    TopAndBottom,
    TopAndThickBottom,
    TopAndDoubleBottom
);
impl_unit_enum_json!(
    PasteMode,
    All,
    ValuesOnly,
    FormulasOnly,
    FormatsOnly,
    ColumnWidthsOnly,
    AllExceptBorders,
    ValuesAndNumberFormats,
    FormulasAndNumberFormats
);
impl_unit_enum_json!(PasteMathOp, None, Add, Subtract, Multiply, Divide);
impl_unit_enum_json!(
    ConsolidateFunction,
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
    VarP
);
impl_unit_enum_json!(SearchTarget, Values, Formulas, FormattedDisplay, Notes);
impl_unit_enum_json!(SearchDirection, ByRows, ByColumns);
impl_unit_enum_json!(
    MatchMode,
    Substring,
    EntireCell,
    ExcelWildcard,
    PatternRegex
);
impl_unit_enum_json!(VariableDomain, Continuous, NonNegative, Integer, Binary);
impl_unit_enum_json!(ConstraintRelation, LessEqual, Equal, GreaterEqual);
impl_unit_enum_json!(
    PivotSummaryFn,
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
    VarP
);
impl_unit_enum_json!(DateBucketKind, Years, Quarters, Months, Days, Hours);
impl_unit_enum_json!(PivotLayoutForm, Compact, Outline, Tabular);
impl_unit_enum_json!(
    DataColumnType,
    Any,
    Number,
    Int64,
    Text,
    Logical,
    DateSerial
);
impl_unit_enum_json!(
    EtlAggFn,
    Sum,
    Average,
    Min,
    Max,
    CountRows,
    CountNonBlank,
    CountDistinct,
    Median,
    StdDevSample,
    TextConcatComma
);
impl_unit_enum_json!(JoinKind, Inner, LeftOuter, RightOuter, FullOuter, LeftAnti, RightAnti);
impl_unit_enum_json!(FillNullDirection, Down, Up);
impl_unit_enum_json!(TextCaseTransform, Upper, Lower, ProperTitle, Sentence);
impl_unit_enum_json!(
    ColumnParseFormat,
    General,
    Text,
    DateYmd,
    DateMdy,
    DateDmy,
    SkipColumn
);
impl_unit_enum_json!(
    RedactionStrategy,
    FixedMask,
    PartialMaskKeepEnds,
    DeterministicHashHex
);
impl_unit_enum_json!(
    FillSeriesMode,
    Auto,
    CopyCells,
    LinearTrend,
    GrowthTrend,
    DateDay,
    DateWeekday,
    DateMonth,
    DateYear
);
impl_unit_enum_json!(SparklineKind, Line, Column, WinLoss);
impl_unit_enum_json!(SparklineEmptyMode, Gaps, Zero, Span);
impl_unit_enum_json!(
    ChartKind,
    ColumnClustered,
    ColumnStacked,
    ColumnPercentStacked,
    BarClustered,
    BarStacked,
    BarPercentStacked,
    Line,
    LineMarkers,
    Area,
    AreaStacked,
    Scatter,
    Pie,
    Doughnut,
    Radar,
    Waterfall,
    Histogram,
    BoxWhisker
);
impl_unit_enum_json!(AxisScaleKind, Linear, Log10);
impl_unit_enum_json!(LegendPlacement, None, Right, Bottom, Top, Left);
impl_unit_enum_json!(
    TableTotalsFn,
    None,
    Sum,
    Average,
    Count,
    CountNums,
    Max,
    Min,
    StdDev,
    Var
);
impl_unit_enum_json!(
    DataValidationKind,
    Any,
    Whole,
    Decimal,
    List,
    Date,
    Time,
    TextLength,
    Custom
);
impl_unit_enum_json!(ValidationErrorStyle, Stop, Warning, Information);

// Tagged payload enums
impl JsonCodec for ColorSpec {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            ColorSpec::Auto => {
                m.insert("type".to_owned(), JsonValue::Str("Auto".to_owned()));
            }
            ColorSpec::Argb(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Argb".to_owned()));
                m.insert("val".to_owned(), v.to_json());
            }
            ColorSpec::Theme { index, tint_bp } => {
                m.insert("type".to_owned(), JsonValue::Str("Theme".to_owned()));
                m.insert("index".to_owned(), index.to_json());
                m.insert("tint_bp".to_owned(), tint_bp.to_json());
            }
            ColorSpec::Indexed(i) => {
                m.insert("type".to_owned(), JsonValue::Str("Indexed".to_owned()));
                m.insert("val".to_owned(), i.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Auto" => Ok(ColorSpec::Auto),
            "Argb" => Ok(ColorSpec::Argb(req_field(obj, "val")?)),
            "Theme" => Ok(ColorSpec::Theme {
                index: req_field(obj, "index")?,
                tint_bp: req_field(obj, "tint_bp")?,
            }),
            "Indexed" => Ok(ColorSpec::Indexed(req_field(obj, "val")?)),
            o => Err(format!("unknown ColorSpec '{}'", o)),
        }
    }
}

impl JsonCodec for FillSpec {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            FillSpec::None => {
                m.insert("type".to_owned(), JsonValue::Str("None".to_owned()));
            }
            FillSpec::Gray125 => {
                m.insert("type".to_owned(), JsonValue::Str("Gray125".to_owned()));
            }
            FillSpec::Solid(c) => {
                m.insert("type".to_owned(), JsonValue::Str("Solid".to_owned()));
                m.insert("color".to_owned(), c.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "None" => Ok(FillSpec::None),
            "Gray125" => Ok(FillSpec::Gray125),
            "Solid" => Ok(FillSpec::Solid(req_field(obj, "color")?)),
            o => Err(format!("unknown FillSpec '{}'", o)),
        }
    }
}

impl JsonCodec for HyperlinkTarget {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            HyperlinkTarget::ExternalUrl(s) => {
                m.insert("type".to_owned(), JsonValue::Str("ExternalUrl".to_owned()));
                m.insert("val".to_owned(), s.to_json());
            }
            HyperlinkTarget::InternalLocation(s) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("InternalLocation".to_owned()),
                );
                m.insert("val".to_owned(), s.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "ExternalUrl" => Ok(HyperlinkTarget::ExternalUrl(req_field(obj, "val")?)),
            "InternalLocation" => Ok(HyperlinkTarget::InternalLocation(req_field(obj, "val")?)),
            o => Err(format!("unknown HyperlinkTarget '{}'", o)),
        }
    }
}

impl JsonCodec for CfRuleKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            CfRuleKind::CellIs { operator, formulas } => {
                m.insert("type".to_owned(), JsonValue::Str("CellIs".to_owned()));
                m.insert("operator".to_owned(), operator.to_json());
                m.insert("formulas".to_owned(), formulas.to_json());
            }
            CfRuleKind::Expression { formula } => {
                m.insert("type".to_owned(), JsonValue::Str("Expression".to_owned()));
                m.insert("formula".to_owned(), formula.to_json());
            }
            CfRuleKind::ColorScale(s) => {
                m.insert("type".to_owned(), JsonValue::Str("ColorScale".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::DataBar(s) => {
                m.insert("type".to_owned(), JsonValue::Str("DataBar".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::IconSet(s) => {
                m.insert("type".to_owned(), JsonValue::Str("IconSet".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::Top10(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Top10".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::AboveAverage(s) => {
                m.insert("type".to_owned(), JsonValue::Str("AboveAverage".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::DuplicateValues => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DuplicateValues".to_owned()),
                );
            }
            CfRuleKind::UniqueValues => {
                m.insert("type".to_owned(), JsonValue::Str("UniqueValues".to_owned()));
            }
            CfRuleKind::TextRule {
                operator,
                text,
                formula,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("TextRule".to_owned()));
                m.insert("operator".to_owned(), operator.to_json());
                m.insert("text".to_owned(), text.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CfRuleKind::BlankErrorRule {
                blanks,
                errors,
                negated,
                formula,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("BlankErrorRule".to_owned()),
                );
                m.insert("blanks".to_owned(), blanks.to_json());
                m.insert("errors".to_owned(), errors.to_json());
                m.insert("negated".to_owned(), negated.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CfRuleKind::TimePeriod { period, formula } => {
                m.insert("type".to_owned(), JsonValue::Str("TimePeriod".to_owned()));
                m.insert("period".to_owned(), period.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "CellIs" => Ok(CfRuleKind::CellIs {
                operator: req_field(obj, "operator")?,
                formulas: req_field(obj, "formulas")?,
            }),
            "Expression" => Ok(CfRuleKind::Expression {
                formula: req_field(obj, "formula")?,
            }),
            "ColorScale" => Ok(CfRuleKind::ColorScale(req_field(obj, "spec")?)),
            "DataBar" => Ok(CfRuleKind::DataBar(req_field(obj, "spec")?)),
            "IconSet" => Ok(CfRuleKind::IconSet(req_field(obj, "spec")?)),
            "Top10" => Ok(CfRuleKind::Top10(req_field(obj, "spec")?)),
            "AboveAverage" => Ok(CfRuleKind::AboveAverage(req_field(obj, "spec")?)),
            "DuplicateValues" => Ok(CfRuleKind::DuplicateValues),
            "UniqueValues" => Ok(CfRuleKind::UniqueValues),
            "TextRule" => Ok(CfRuleKind::TextRule {
                operator: req_field(obj, "operator")?,
                text: req_field(obj, "text")?,
                formula: req_field(obj, "formula")?,
            }),
            "BlankErrorRule" => Ok(CfRuleKind::BlankErrorRule {
                blanks: req_field(obj, "blanks")?,
                errors: req_field(obj, "errors")?,
                negated: req_field(obj, "negated")?,
                formula: req_field(obj, "formula")?,
            }),
            "TimePeriod" => Ok(CfRuleKind::TimePeriod {
                period: req_field(obj, "period")?,
                formula: req_field(obj, "formula")?,
            }),
            o => Err(format!("unknown CfRuleKind '{}'", o)),
        }
    }
}

impl JsonCodec for FilterColumnPredicate {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            FilterColumnPredicate::Values(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Values".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Custom(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Custom".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Dynamic(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Dynamic".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Top10(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Top10".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Color(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Color".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Icon { icon_set, icon_id } => {
                m.insert("type".to_owned(), JsonValue::Str("Icon".to_owned()));
                m.insert("icon_set".to_owned(), icon_set.to_json());
                m.insert("icon_id".to_owned(), icon_id.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Values" => Ok(FilterColumnPredicate::Values(req_field(obj, "spec")?)),
            "Custom" => Ok(FilterColumnPredicate::Custom(req_field(obj, "spec")?)),
            "Dynamic" => Ok(FilterColumnPredicate::Dynamic(req_field(obj, "spec")?)),
            "Top10" => Ok(FilterColumnPredicate::Top10(req_field(obj, "spec")?)),
            "Color" => Ok(FilterColumnPredicate::Color(req_field(obj, "spec")?)),
            "Icon" => Ok(FilterColumnPredicate::Icon {
                icon_set: req_field(obj, "icon_set")?,
                icon_id: req_field(obj, "icon_id")?,
            }),
            o => Err(format!("unknown FilterColumnPredicate '{}'", o)),
        }
    }
}

impl JsonCodec for SearchScope {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            SearchScope::Selection(s, r) => {
                m.insert("type".to_owned(), JsonValue::Str("Selection".to_owned()));
                m.insert("sheet".to_owned(), s.to_json());
                m.insert("rect".to_owned(), r.to_json());
            }
            SearchScope::Sheet(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Sheet".to_owned()));
                m.insert("sheet".to_owned(), s.to_json());
            }
            SearchScope::Workbook => {
                m.insert("type".to_owned(), JsonValue::Str("Workbook".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Selection" => Ok(SearchScope::Selection(
                req_field(obj, "sheet")?,
                req_field(obj, "rect")?,
            )),
            "Sheet" => Ok(SearchScope::Sheet(req_field(obj, "sheet")?)),
            "Workbook" => Ok(SearchScope::Workbook),
            o => Err(format!("unknown SearchScope '{}'", o)),
        }
    }
}

impl JsonCodec for GoToSpecialKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            GoToSpecialKind::Blanks => {
                m.insert("type".to_owned(), JsonValue::Str("Blanks".to_owned()));
            }
            GoToSpecialKind::Constants(mask) => {
                m.insert("type".to_owned(), JsonValue::Str("Constants".to_owned()));
                m.insert("mask".to_owned(), mask.to_json());
            }
            GoToSpecialKind::Formulas(mask) => {
                m.insert("type".to_owned(), JsonValue::Str("Formulas".to_owned()));
                m.insert("mask".to_owned(), mask.to_json());
            }
            GoToSpecialKind::Notes => {
                m.insert("type".to_owned(), JsonValue::Str("Notes".to_owned()));
            }
            GoToSpecialKind::ConditionalFormats => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ConditionalFormats".to_owned()),
                );
            }
            GoToSpecialKind::DataValidations => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DataValidations".to_owned()),
                );
            }
            GoToSpecialKind::VisibleCellsOnly => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("VisibleCellsOnly".to_owned()),
                );
            }
            GoToSpecialKind::RowDifferences { comparison_col } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RowDifferences".to_owned()),
                );
                m.insert("comparison_col".to_owned(), comparison_col.to_json());
            }
            GoToSpecialKind::ColumnDifferences { comparison_row } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ColumnDifferences".to_owned()),
                );
                m.insert("comparison_row".to_owned(), comparison_row.to_json());
            }
            GoToSpecialKind::LastCell => {
                m.insert("type".to_owned(), JsonValue::Str("LastCell".to_owned()));
            }
            GoToSpecialKind::MergedCells => {
                m.insert("type".to_owned(), JsonValue::Str("MergedCells".to_owned()));
            }
            GoToSpecialKind::SpillRanges => {
                m.insert("type".to_owned(), JsonValue::Str("SpillRanges".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Blanks" => Ok(GoToSpecialKind::Blanks),
            "Constants" => Ok(GoToSpecialKind::Constants(req_field(obj, "mask")?)),
            "Formulas" => Ok(GoToSpecialKind::Formulas(req_field(obj, "mask")?)),
            "Notes" => Ok(GoToSpecialKind::Notes),
            "ConditionalFormats" => Ok(GoToSpecialKind::ConditionalFormats),
            "DataValidations" => Ok(GoToSpecialKind::DataValidations),
            "VisibleCellsOnly" => Ok(GoToSpecialKind::VisibleCellsOnly),
            "RowDifferences" => Ok(GoToSpecialKind::RowDifferences {
                comparison_col: req_field(obj, "comparison_col")?,
            }),
            "ColumnDifferences" => Ok(GoToSpecialKind::ColumnDifferences {
                comparison_row: req_field(obj, "comparison_row")?,
            }),
            "LastCell" => Ok(GoToSpecialKind::LastCell),
            "MergedCells" => Ok(GoToSpecialKind::MergedCells),
            "SpillRanges" => Ok(GoToSpecialKind::SpillRanges),
            o => Err(format!("unknown GoToSpecialKind '{}'", o)),
        }
    }
}

impl JsonCodec for SolverObjectiveKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            SolverObjectiveKind::Maximize => {
                m.insert("type".to_owned(), JsonValue::Str("Maximize".to_owned()));
            }
            SolverObjectiveKind::Minimize => {
                m.insert("type".to_owned(), JsonValue::Str("Minimize".to_owned()));
            }
            SolverObjectiveKind::ValueOf(x) => {
                m.insert("type".to_owned(), JsonValue::Str("ValueOf".to_owned()));
                m.insert("val".to_owned(), x.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Maximize" => Ok(SolverObjectiveKind::Maximize),
            "Minimize" => Ok(SolverObjectiveKind::Minimize),
            "ValueOf" => Ok(SolverObjectiveKind::ValueOf(req_field(obj, "val")?)),
            o => Err(format!("unknown SolverObjectiveKind '{}'", o)),
        }
    }
}

impl JsonCodec for PivotSource {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            PivotSource::Range { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("Range".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            PivotSource::Table { name } => {
                m.insert("type".to_owned(), JsonValue::Str("Table".to_owned()));
                m.insert("name".to_owned(), name.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Range" => Ok(PivotSource::Range {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "Table" => Ok(PivotSource::Table {
                name: req_field(obj, "name")?,
            }),
            o => Err(format!("unknown PivotSource '{}'", o)),
        }
    }
}

impl JsonCodec for PivotBaseItem {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            PivotBaseItem::Specific(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Specific".to_owned()));
                m.insert("val".to_owned(), s.to_json());
            }
            PivotBaseItem::Previous => {
                m.insert("type".to_owned(), JsonValue::Str("Previous".to_owned()));
            }
            PivotBaseItem::Next => {
                m.insert("type".to_owned(), JsonValue::Str("Next".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Specific" => Ok(PivotBaseItem::Specific(req_field(obj, "val")?)),
            "Previous" => Ok(PivotBaseItem::Previous),
            "Next" => Ok(PivotBaseItem::Next),
            o => Err(format!("unknown PivotBaseItem '{}'", o)),
        }
    }
}

impl JsonCodec for ShowValuesAs {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            ShowValuesAs::Normal => {
                m.insert("type".to_owned(), JsonValue::Str("Normal".to_owned()));
            }
            ShowValuesAs::PercentOfGrandTotal => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfGrandTotal".to_owned()),
                );
            }
            ShowValuesAs::PercentOfColumnTotal => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfColumnTotal".to_owned()),
                );
            }
            ShowValuesAs::PercentOfRowTotal => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfRowTotal".to_owned()),
                );
            }
            ShowValuesAs::PercentOfParentRow => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfParentRow".to_owned()),
                );
            }
            ShowValuesAs::DifferenceFrom {
                base_field,
                base_item,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DifferenceFrom".to_owned()),
                );
                m.insert("base_field".to_owned(), base_field.to_json());
                m.insert("base_item".to_owned(), base_item.to_json());
            }
            ShowValuesAs::PercentDifferenceFrom {
                base_field,
                base_item,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentDifferenceFrom".to_owned()),
                );
                m.insert("base_field".to_owned(), base_field.to_json());
                m.insert("base_item".to_owned(), base_item.to_json());
            }
            ShowValuesAs::RunningTotalIn { base_field } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RunningTotalIn".to_owned()),
                );
                m.insert("base_field".to_owned(), base_field.to_json());
            }
            ShowValuesAs::Index => {
                m.insert("type".to_owned(), JsonValue::Str("Index".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Normal" => Ok(ShowValuesAs::Normal),
            "PercentOfGrandTotal" => Ok(ShowValuesAs::PercentOfGrandTotal),
            "PercentOfColumnTotal" => Ok(ShowValuesAs::PercentOfColumnTotal),
            "PercentOfRowTotal" => Ok(ShowValuesAs::PercentOfRowTotal),
            "PercentOfParentRow" => Ok(ShowValuesAs::PercentOfParentRow),
            "DifferenceFrom" => Ok(ShowValuesAs::DifferenceFrom {
                base_field: req_field(obj, "base_field")?,
                base_item: req_field(obj, "base_item")?,
            }),
            "PercentDifferenceFrom" => Ok(ShowValuesAs::PercentDifferenceFrom {
                base_field: req_field(obj, "base_field")?,
                base_item: req_field(obj, "base_item")?,
            }),
            "RunningTotalIn" => Ok(ShowValuesAs::RunningTotalIn {
                base_field: req_field(obj, "base_field")?,
            }),
            "Index" => Ok(ShowValuesAs::Index),
            o => Err(format!("unknown ShowValuesAs '{}'", o)),
        }
    }
}

impl JsonCodec for FieldBucketing {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            FieldBucketing::None => {
                m.insert("type".to_owned(), JsonValue::Str("None".to_owned()));
            }
            FieldBucketing::Date(k) => {
                m.insert("type".to_owned(), JsonValue::Str("Date".to_owned()));
                m.insert("kind".to_owned(), k.to_json());
            }
            FieldBucketing::NumericBins(b) => {
                m.insert("type".to_owned(), JsonValue::Str("NumericBins".to_owned()));
                m.insert("bins".to_owned(), b.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "None" => Ok(FieldBucketing::None),
            "Date" => Ok(FieldBucketing::Date(req_field(obj, "kind")?)),
            "NumericBins" => Ok(FieldBucketing::NumericBins(req_field(obj, "bins")?)),
            o => Err(format!("unknown FieldBucketing '{}'", o)),
        }
    }
}

impl JsonCodec for PivotFieldSortMode {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            PivotFieldSortMode::Ascending => {
                m.insert("type".to_owned(), JsonValue::Str("Ascending".to_owned()));
            }
            PivotFieldSortMode::Descending => {
                m.insert("type".to_owned(), JsonValue::Str("Descending".to_owned()));
            }
            PivotFieldSortMode::ByValueAsc(i) => {
                m.insert("type".to_owned(), JsonValue::Str("ByValueAsc".to_owned()));
                m.insert("idx".to_owned(), i.to_json());
            }
            PivotFieldSortMode::ByValueDesc(i) => {
                m.insert("type".to_owned(), JsonValue::Str("ByValueDesc".to_owned()));
                m.insert("idx".to_owned(), i.to_json());
            }
            PivotFieldSortMode::CustomList(l) => {
                m.insert("type".to_owned(), JsonValue::Str("CustomList".to_owned()));
                m.insert("list".to_owned(), l.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Ascending" => Ok(PivotFieldSortMode::Ascending),
            "Descending" => Ok(PivotFieldSortMode::Descending),
            "ByValueAsc" => Ok(PivotFieldSortMode::ByValueAsc(req_field(obj, "idx")?)),
            "ByValueDesc" => Ok(PivotFieldSortMode::ByValueDesc(req_field(obj, "idx")?)),
            "CustomList" => Ok(PivotFieldSortMode::CustomList(req_field(obj, "list")?)),
            o => Err(format!("unknown PivotFieldSortMode '{}'", o)),
        }
    }
}

impl JsonCodec for RowFilterPredicate {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            RowFilterPredicate::NotNull { col } => {
                m.insert("type".to_owned(), JsonValue::Str("NotNull".to_owned()));
                m.insert("col".to_owned(), col.to_json());
            }
            RowFilterPredicate::IsNull { col } => {
                m.insert("type".to_owned(), JsonValue::Str("IsNull".to_owned()));
                m.insert("col".to_owned(), col.to_json());
            }
            RowFilterPredicate::Equals { col, target } => {
                m.insert("type".to_owned(), JsonValue::Str("Equals".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("target".to_owned(), target.to_json());
            }
            RowFilterPredicate::NotEquals { col, target } => {
                m.insert("type".to_owned(), JsonValue::Str("NotEquals".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("target".to_owned(), target.to_json());
            }
            RowFilterPredicate::GreaterThan { col, bound } => {
                m.insert("type".to_owned(), JsonValue::Str("GreaterThan".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::GreaterOrEqual { col, bound } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("GreaterOrEqual".to_owned()),
                );
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::LessThan { col, bound } => {
                m.insert("type".to_owned(), JsonValue::Str("LessThan".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::LessOrEqual { col, bound } => {
                m.insert("type".to_owned(), JsonValue::Str("LessOrEqual".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::Between { col, lo, hi } => {
                m.insert("type".to_owned(), JsonValue::Str("Between".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("lo".to_owned(), lo.to_json());
                m.insert("hi".to_owned(), hi.to_json());
            }
            RowFilterPredicate::TextContains {
                col,
                needle,
                case_sensitive,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("TextContains".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("needle".to_owned(), needle.to_json());
                m.insert("case_sensitive".to_owned(), case_sensitive.to_json());
            }
            RowFilterPredicate::TextStartsWith {
                col,
                prefix,
                case_sensitive,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("TextStartsWith".to_owned()),
                );
                m.insert("col".to_owned(), col.to_json());
                m.insert("prefix".to_owned(), prefix.to_json());
                m.insert("case_sensitive".to_owned(), case_sensitive.to_json());
            }
            RowFilterPredicate::TextEndsWith {
                col,
                suffix,
                case_sensitive,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("TextEndsWith".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("suffix".to_owned(), suffix.to_json());
                m.insert("case_sensitive".to_owned(), case_sensitive.to_json());
            }
            RowFilterPredicate::InSet { col, items } => {
                m.insert("type".to_owned(), JsonValue::Str("InSet".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("items".to_owned(), items.to_json());
            }
            RowFilterPredicate::And(v) => {
                m.insert("type".to_owned(), JsonValue::Str("And".to_owned()));
                m.insert("items".to_owned(), v.to_json());
            }
            RowFilterPredicate::Or(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Or".to_owned()));
                m.insert("items".to_owned(), v.to_json());
            }
            RowFilterPredicate::Not(inner) => {
                m.insert("type".to_owned(), JsonValue::Str("Not".to_owned()));
                m.insert("inner".to_owned(), inner.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "NotNull" => Ok(RowFilterPredicate::NotNull {
                col: req_field(obj, "col")?,
            }),
            "IsNull" => Ok(RowFilterPredicate::IsNull {
                col: req_field(obj, "col")?,
            }),
            "Equals" => Ok(RowFilterPredicate::Equals {
                col: req_field(obj, "col")?,
                target: req_field(obj, "target")?,
            }),
            "NotEquals" => Ok(RowFilterPredicate::NotEquals {
                col: req_field(obj, "col")?,
                target: req_field(obj, "target")?,
            }),
            "GreaterThan" => Ok(RowFilterPredicate::GreaterThan {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "GreaterOrEqual" => Ok(RowFilterPredicate::GreaterOrEqual {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "LessThan" => Ok(RowFilterPredicate::LessThan {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "LessOrEqual" => Ok(RowFilterPredicate::LessOrEqual {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "Between" => Ok(RowFilterPredicate::Between {
                col: req_field(obj, "col")?,
                lo: req_field(obj, "lo")?,
                hi: req_field(obj, "hi")?,
            }),
            "TextContains" => Ok(RowFilterPredicate::TextContains {
                col: req_field(obj, "col")?,
                needle: req_field(obj, "needle")?,
                case_sensitive: req_field(obj, "case_sensitive")?,
            }),
            "TextStartsWith" => Ok(RowFilterPredicate::TextStartsWith {
                col: req_field(obj, "col")?,
                prefix: req_field(obj, "prefix")?,
                case_sensitive: req_field(obj, "case_sensitive")?,
            }),
            "TextEndsWith" => Ok(RowFilterPredicate::TextEndsWith {
                col: req_field(obj, "col")?,
                suffix: req_field(obj, "suffix")?,
                case_sensitive: req_field(obj, "case_sensitive")?,
            }),
            "InSet" => Ok(RowFilterPredicate::InSet {
                col: req_field(obj, "col")?,
                items: req_field(obj, "items")?,
            }),
            "And" => Ok(RowFilterPredicate::And(req_field(obj, "items")?)),
            "Or" => Ok(RowFilterPredicate::Or(req_field(obj, "items")?)),
            "Not" => Ok(RowFilterPredicate::Not(req_field(obj, "inner")?)),
            o => Err(format!("unknown RowFilterPredicate '{}'", o)),
        }
    }
}

impl JsonCodec for ComputedColExpr {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            ComputedColExpr::Const(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Const".to_owned()));
                m.insert("val".to_owned(), v.to_json());
            }
            ComputedColExpr::Column(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Column".to_owned()));
                m.insert("col".to_owned(), s.to_json());
            }
            ComputedColExpr::Add(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Add".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Sub(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Sub".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Mul(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Mul".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Div(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Div".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Concat { parts, separator } => {
                m.insert("type".to_owned(), JsonValue::Str("Concat".to_owned()));
                m.insert("parts".to_owned(), parts.to_json());
                m.insert("separator".to_owned(), separator.to_json());
            }
            ComputedColExpr::Coalesce(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Coalesce".to_owned()));
                m.insert("parts".to_owned(), v.to_json());
            }
            ComputedColExpr::Round(e, d) => {
                m.insert("type".to_owned(), JsonValue::Str("Round".to_owned()));
                m.insert("expr".to_owned(), e.to_json());
                m.insert("digits".to_owned(), d.to_json());
            }
            ComputedColExpr::IfGtZero {
                cond,
                when_pos,
                otherwise,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("IfGtZero".to_owned()));
                m.insert("cond".to_owned(), cond.to_json());
                m.insert("when_pos".to_owned(), when_pos.to_json());
                m.insert("otherwise".to_owned(), otherwise.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Const" => Ok(ComputedColExpr::Const(req_field(obj, "val")?)),
            "Column" => Ok(ComputedColExpr::Column(req_field(obj, "col")?)),
            "Add" => Ok(ComputedColExpr::Add(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Sub" => Ok(ComputedColExpr::Sub(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Mul" => Ok(ComputedColExpr::Mul(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Div" => Ok(ComputedColExpr::Div(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Concat" => Ok(ComputedColExpr::Concat {
                parts: req_field(obj, "parts")?,
                separator: req_field(obj, "separator")?,
            }),
            "Coalesce" => Ok(ComputedColExpr::Coalesce(req_field(obj, "parts")?)),
            "Round" => Ok(ComputedColExpr::Round(
                req_field(obj, "expr")?,
                req_field(obj, "digits")?,
            )),
            "IfGtZero" => Ok(ComputedColExpr::IfGtZero {
                cond: req_field(obj, "cond")?,
                when_pos: req_field(obj, "when_pos")?,
                otherwise: req_field(obj, "otherwise")?,
            }),
            o => Err(format!("unknown ComputedColExpr '{}'", o)),
        }
    }
}

impl JsonCodec for WindowFunctionKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            WindowFunctionKind::RowNumber => {
                m.insert("type".to_owned(), JsonValue::Str("RowNumber".to_owned()));
            }
            WindowFunctionKind::Rank => {
                m.insert("type".to_owned(), JsonValue::Str("Rank".to_owned()));
            }
            WindowFunctionKind::DenseRank => {
                m.insert("type".to_owned(), JsonValue::Str("DenseRank".to_owned()));
            }
            WindowFunctionKind::CumulativeSum { value_col } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("CumulativeSum".to_owned()),
                );
                m.insert("value_col".to_owned(), value_col.to_json());
            }
            WindowFunctionKind::MovingAverage { value_col, window } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MovingAverage".to_owned()),
                );
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("window".to_owned(), window.to_json());
            }
            WindowFunctionKind::Lag { value_col, offset } => {
                m.insert("type".to_owned(), JsonValue::Str("Lag".to_owned()));
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("offset".to_owned(), offset.to_json());
            }
            WindowFunctionKind::Lead { value_col, offset } => {
                m.insert("type".to_owned(), JsonValue::Str("Lead".to_owned()));
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("offset".to_owned(), offset.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "RowNumber" => Ok(WindowFunctionKind::RowNumber),
            "Rank" => Ok(WindowFunctionKind::Rank),
            "DenseRank" => Ok(WindowFunctionKind::DenseRank),
            "CumulativeSum" => Ok(WindowFunctionKind::CumulativeSum {
                value_col: req_field(obj, "value_col")?,
            }),
            "MovingAverage" => Ok(WindowFunctionKind::MovingAverage {
                value_col: req_field(obj, "value_col")?,
                window: req_field(obj, "window")?,
            }),
            "Lag" => Ok(WindowFunctionKind::Lag {
                value_col: req_field(obj, "value_col")?,
                offset: req_field(obj, "offset")?,
            }),
            "Lead" => Ok(WindowFunctionKind::Lead {
                value_col: req_field(obj, "value_col")?,
                offset: req_field(obj, "offset")?,
            }),
            o => Err(format!("unknown WindowFunctionKind '{}'", o)),
        }
    }
}

impl JsonCodec for EtlStep {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            EtlStep::SelectColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SelectColumns".to_owned()),
                );
                m.insert("cols".to_owned(), v.to_json());
            }
            EtlStep::RemoveColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RemoveColumns".to_owned()),
                );
                m.insert("cols".to_owned(), v.to_json());
            }
            EtlStep::RenameColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RenameColumns".to_owned()),
                );
                m.insert("pairs".to_owned(), v.to_json());
            }
            EtlStep::ChangeColumnTypes(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ChangeColumnTypes".to_owned()),
                );
                m.insert("pairs".to_owned(), v.to_json());
            }
            EtlStep::FilterRows(p) => {
                m.insert("type".to_owned(), JsonValue::Str("FilterRows".to_owned()));
                m.insert("pred".to_owned(), p.to_json());
            }
            EtlStep::SortRows(v) => {
                m.insert("type".to_owned(), JsonValue::Str("SortRows".to_owned()));
                m.insert("keys".to_owned(), v.to_json());
            }
            EtlStep::KeepTopRows(n) => {
                m.insert("type".to_owned(), JsonValue::Str("KeepTopRows".to_owned()));
                m.insert("n".to_owned(), n.to_json());
            }
            EtlStep::SkipTopRows(n) => {
                m.insert("type".to_owned(), JsonValue::Str("SkipTopRows".to_owned()));
                m.insert("n".to_owned(), n.to_json());
            }
            EtlStep::DistinctByColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DistinctByColumns".to_owned()),
                );
                m.insert("cols".to_owned(), v.to_json());
            }
            EtlStep::FillBlankCells { columns, direction } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("FillBlankCells".to_owned()),
                );
                m.insert("columns".to_owned(), columns.to_json());
                m.insert("direction".to_owned(), direction.to_json());
            }
            EtlStep::ReplaceTextInColumns {
                columns,
                old_text,
                new_text,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ReplaceTextInColumns".to_owned()),
                );
                m.insert("columns".to_owned(), columns.to_json());
                m.insert("old_text".to_owned(), old_text.to_json());
                m.insert("new_text".to_owned(), new_text.to_json());
            }
            EtlStep::SplitColumnByDelimiter {
                column,
                delimiter,
                new_names,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SplitColumnByDelimiter".to_owned()),
                );
                m.insert("column".to_owned(), column.to_json());
                m.insert("delimiter".to_owned(), delimiter.to_json());
                m.insert("new_names".to_owned(), new_names.to_json());
            }
            EtlStep::MergeColumns {
                columns,
                separator,
                output_name,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("MergeColumns".to_owned()));
                m.insert("columns".to_owned(), columns.to_json());
                m.insert("separator".to_owned(), separator.to_json());
                m.insert("output_name".to_owned(), output_name.to_json());
            }
            EtlStep::UnpivotColumns {
                id_columns,
                attribute_col_name,
                value_col_name,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UnpivotColumns".to_owned()),
                );
                m.insert("id_columns".to_owned(), id_columns.to_json());
                m.insert(
                    "attribute_col_name".to_owned(),
                    attribute_col_name.to_json(),
                );
                m.insert("value_col_name".to_owned(), value_col_name.to_json());
            }
            EtlStep::PivotColumn {
                pivot_col,
                value_col,
                agg,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("PivotColumn".to_owned()));
                m.insert("pivot_col".to_owned(), pivot_col.to_json());
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("agg".to_owned(), agg.to_json());
            }
            EtlStep::GroupByAggregate {
                key_columns,
                aggregations,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("GroupByAggregate".to_owned()),
                );
                m.insert("key_columns".to_owned(), key_columns.to_json());
                m.insert("aggregations".to_owned(), aggregations.to_json());
            }
            EtlStep::JoinWithFrame {
                right,
                left_keys,
                right_keys,
                kind,
                right_prefix,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("JoinWithFrame".to_owned()),
                );
                m.insert("right".to_owned(), right.to_json());
                m.insert("left_keys".to_owned(), left_keys.to_json());
                m.insert("right_keys".to_owned(), right_keys.to_json());
                m.insert("kind".to_owned(), kind.to_json());
                m.insert("right_prefix".to_owned(), right_prefix.to_json());
            }
            EtlStep::AppendUnion(df) => {
                m.insert("type".to_owned(), JsonValue::Str("AppendUnion".to_owned()));
                m.insert("df".to_owned(), df.to_json());
            }
            EtlStep::AddIndexColumn {
                name,
                start_at,
                step,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddIndexColumn".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("start_at".to_owned(), start_at.to_json());
                m.insert("step".to_owned(), step.to_json());
            }
            EtlStep::AddComputedColumn { name, expr } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddComputedColumn".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("expr".to_owned(), expr.to_json());
            }
            EtlStep::AddWindowColumn {
                name,
                partition_by,
                order_by,
                kind,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddWindowColumn".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("partition_by".to_owned(), partition_by.to_json());
                m.insert("order_by".to_owned(), order_by.to_json());
                m.insert("kind".to_owned(), kind.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "SelectColumns" => Ok(EtlStep::SelectColumns(req_field(obj, "cols")?)),
            "RemoveColumns" => Ok(EtlStep::RemoveColumns(req_field(obj, "cols")?)),
            "RenameColumns" => Ok(EtlStep::RenameColumns(req_field(obj, "pairs")?)),
            "ChangeColumnTypes" => Ok(EtlStep::ChangeColumnTypes(req_field(obj, "pairs")?)),
            "FilterRows" => Ok(EtlStep::FilterRows(req_field(obj, "pred")?)),
            "SortRows" => Ok(EtlStep::SortRows(req_field(obj, "keys")?)),
            "KeepTopRows" => Ok(EtlStep::KeepTopRows(req_field(obj, "n")?)),
            "SkipTopRows" => Ok(EtlStep::SkipTopRows(req_field(obj, "n")?)),
            "DistinctByColumns" => Ok(EtlStep::DistinctByColumns(req_field(obj, "cols")?)),
            "FillBlankCells" => Ok(EtlStep::FillBlankCells {
                columns: req_field(obj, "columns")?,
                direction: req_field(obj, "direction")?,
            }),
            "ReplaceTextInColumns" => Ok(EtlStep::ReplaceTextInColumns {
                columns: req_field(obj, "columns")?,
                old_text: req_field(obj, "old_text")?,
                new_text: req_field(obj, "new_text")?,
            }),
            "SplitColumnByDelimiter" => Ok(EtlStep::SplitColumnByDelimiter {
                column: req_field(obj, "column")?,
                delimiter: req_field(obj, "delimiter")?,
                new_names: req_field(obj, "new_names")?,
            }),
            "MergeColumns" => Ok(EtlStep::MergeColumns {
                columns: req_field(obj, "columns")?,
                separator: req_field(obj, "separator")?,
                output_name: req_field(obj, "output_name")?,
            }),
            "UnpivotColumns" => Ok(EtlStep::UnpivotColumns {
                id_columns: req_field(obj, "id_columns")?,
                attribute_col_name: req_field(obj, "attribute_col_name")?,
                value_col_name: req_field(obj, "value_col_name")?,
            }),
            "PivotColumn" => Ok(EtlStep::PivotColumn {
                pivot_col: req_field(obj, "pivot_col")?,
                value_col: req_field(obj, "value_col")?,
                agg: req_field(obj, "agg")?,
            }),
            "GroupByAggregate" => Ok(EtlStep::GroupByAggregate {
                key_columns: req_field(obj, "key_columns")?,
                aggregations: req_field(obj, "aggregations")?,
            }),
            "JoinWithFrame" => Ok(EtlStep::JoinWithFrame {
                right: req_field(obj, "right")?,
                left_keys: req_field(obj, "left_keys")?,
                right_keys: req_field(obj, "right_keys")?,
                kind: req_field(obj, "kind")?,
                right_prefix: req_field(obj, "right_prefix")?,
            }),
            "AppendUnion" => Ok(EtlStep::AppendUnion(req_field(obj, "df")?)),
            "AddIndexColumn" => Ok(EtlStep::AddIndexColumn {
                name: req_field(obj, "name")?,
                start_at: req_field(obj, "start_at")?,
                step: req_field(obj, "step")?,
            }),
            "AddComputedColumn" => Ok(EtlStep::AddComputedColumn {
                name: req_field(obj, "name")?,
                expr: req_field(obj, "expr")?,
            }),
            "AddWindowColumn" => Ok(EtlStep::AddWindowColumn {
                name: req_field(obj, "name")?,
                partition_by: req_field(obj, "partition_by")?,
                order_by: req_field(obj, "order_by")?,
                kind: req_field(obj, "kind")?,
            }),
            o => Err(format!("unknown EtlStep '{}'", o)),
        }
    }
}

impl JsonCodec for CollabOp {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            CollabOp::NoOp => {
                m.insert("type".to_owned(), JsonValue::Str("NoOp".to_owned()));
            }
            CollabOp::SetCellValue { sheet, addr, value } => {
                m.insert("type".to_owned(), JsonValue::Str("SetCellValue".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("value".to_owned(), value.to_json());
            }
            CollabOp::SetCellFormula {
                sheet,
                addr,
                formula,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellFormula".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CollabOp::ClearRange { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("ClearRange".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            CollabOp::PatchRangeStyle { sheet, rect, patch } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PatchRangeStyle".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("patch".to_owned(), patch.to_json());
            }
            CollabOp::InsertRows {
                sheet,
                at_row,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("InsertRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_row".to_owned(), at_row.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::DeleteRows {
                sheet,
                at_row,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("DeleteRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_row".to_owned(), at_row.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::InsertCols {
                sheet,
                at_col,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("InsertCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_col".to_owned(), at_col.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::DeleteCols {
                sheet,
                at_col,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("DeleteCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_col".to_owned(), at_col.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::SetRowHeight {
                sheet,
                row,
                height_pt,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("SetRowHeight".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("row".to_owned(), row.to_json());
                m.insert("height_pt".to_owned(), height_pt.to_json());
            }
            CollabOp::SetColWidth {
                sheet,
                col,
                width_chars,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("SetColWidth".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("col".to_owned(), col.to_json());
                m.insert("width_chars".to_owned(), width_chars.to_json());
            }
            CollabOp::SetRowsHidden {
                sheet,
                min_row,
                max_row,
                hidden,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetRowsHidden".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_row".to_owned(), min_row.to_json());
                m.insert("max_row".to_owned(), max_row.to_json());
                m.insert("hidden".to_owned(), hidden.to_json());
            }
            CollabOp::SetColsHidden {
                sheet,
                min_col,
                max_col,
                hidden,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetColsHidden".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_col".to_owned(), min_col.to_json());
                m.insert("max_col".to_owned(), max_col.to_json());
                m.insert("hidden".to_owned(), hidden.to_json());
            }
            CollabOp::AddMerge { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("AddMerge".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            CollabOp::RemoveMerge { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("RemoveMerge".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            CollabOp::InsertSheet { at_index, name } => {
                m.insert("type".to_owned(), JsonValue::Str("InsertSheet".to_owned()));
                m.insert("at_index".to_owned(), at_index.to_json());
                m.insert("name".to_owned(), name.to_json());
            }
            CollabOp::RenameSheet { sheet, new_name } => {
                m.insert("type".to_owned(), JsonValue::Str("RenameSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("new_name".to_owned(), new_name.to_json());
            }
            CollabOp::DeleteSheet { sheet } => {
                m.insert("type".to_owned(), JsonValue::Str("DeleteSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
            }
            CollabOp::UpsertDefinedName {
                name,
                local_sheet,
                formula,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UpsertDefinedName".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("local_sheet".to_owned(), local_sheet.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CollabOp::DeleteDefinedName { name, local_sheet } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DeleteDefinedName".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("local_sheet".to_owned(), local_sheet.to_json());
            }
            CollabOp::SetCellNoteText {
                sheet,
                addr,
                author,
                text,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellNoteText".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("author".to_owned(), author.to_json());
                m.insert("text".to_owned(), text.to_json());
            }
            CollabOp::Batch(ops) => {
                m.insert("type".to_owned(), JsonValue::Str("Batch".to_owned()));
                m.insert("ops".to_owned(), ops.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "NoOp" => Ok(CollabOp::NoOp),
            "SetCellValue" => Ok(CollabOp::SetCellValue {
                sheet: req_field(obj, "sheet")?,
                addr: req_field(obj, "addr")?,
                value: req_field(obj, "value")?,
            }),
            "SetCellFormula" => Ok(CollabOp::SetCellFormula {
                sheet: req_field(obj, "sheet")?,
                addr: req_field(obj, "addr")?,
                formula: req_field(obj, "formula")?,
            }),
            "ClearRange" => Ok(CollabOp::ClearRange {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "PatchRangeStyle" => Ok(CollabOp::PatchRangeStyle {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
                patch: req_field(obj, "patch")?,
            }),
            "InsertRows" => Ok(CollabOp::InsertRows {
                sheet: req_field(obj, "sheet")?,
                at_row: req_field(obj, "at_row")?,
                count: req_field(obj, "count")?,
            }),
            "DeleteRows" => Ok(CollabOp::DeleteRows {
                sheet: req_field(obj, "sheet")?,
                at_row: req_field(obj, "at_row")?,
                count: req_field(obj, "count")?,
            }),
            "InsertCols" => Ok(CollabOp::InsertCols {
                sheet: req_field(obj, "sheet")?,
                at_col: req_field(obj, "at_col")?,
                count: req_field(obj, "count")?,
            }),
            "DeleteCols" => Ok(CollabOp::DeleteCols {
                sheet: req_field(obj, "sheet")?,
                at_col: req_field(obj, "at_col")?,
                count: req_field(obj, "count")?,
            }),
            "SetRowHeight" => Ok(CollabOp::SetRowHeight {
                sheet: req_field(obj, "sheet")?,
                row: req_field(obj, "row")?,
                height_pt: req_field(obj, "height_pt")?,
            }),
            "SetColWidth" => Ok(CollabOp::SetColWidth {
                sheet: req_field(obj, "sheet")?,
                col: req_field(obj, "col")?,
                width_chars: req_field(obj, "width_chars")?,
            }),
            "SetRowsHidden" => Ok(CollabOp::SetRowsHidden {
                sheet: req_field(obj, "sheet")?,
                min_row: req_field(obj, "min_row")?,
                max_row: req_field(obj, "max_row")?,
                hidden: req_field(obj, "hidden")?,
            }),
            "SetColsHidden" => Ok(CollabOp::SetColsHidden {
                sheet: req_field(obj, "sheet")?,
                min_col: req_field(obj, "min_col")?,
                max_col: req_field(obj, "max_col")?,
                hidden: req_field(obj, "hidden")?,
            }),
            "AddMerge" => Ok(CollabOp::AddMerge {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "RemoveMerge" => Ok(CollabOp::RemoveMerge {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "InsertSheet" => Ok(CollabOp::InsertSheet {
                at_index: req_field(obj, "at_index")?,
                name: req_field(obj, "name")?,
            }),
            "RenameSheet" => Ok(CollabOp::RenameSheet {
                sheet: req_field(obj, "sheet")?,
                new_name: req_field(obj, "new_name")?,
            }),
            "DeleteSheet" => Ok(CollabOp::DeleteSheet {
                sheet: req_field(obj, "sheet")?,
            }),
            "UpsertDefinedName" => Ok(CollabOp::UpsertDefinedName {
                name: req_field(obj, "name")?,
                local_sheet: req_field(obj, "local_sheet")?,
                formula: req_field(obj, "formula")?,
            }),
            "DeleteDefinedName" => Ok(CollabOp::DeleteDefinedName {
                name: req_field(obj, "name")?,
                local_sheet: req_field(obj, "local_sheet")?,
            }),
            "SetCellNoteText" => Ok(CollabOp::SetCellNoteText {
                sheet: req_field(obj, "sheet")?,
                addr: req_field(obj, "addr")?,
                author: req_field(obj, "author")?,
                text: req_field(obj, "text")?,
            }),
            "Batch" => Ok(CollabOp::Batch(req_field(obj, "ops")?)),
            o => Err(format!("unknown CollabOp '{}'", o)),
        }
    }
}

impl JsonCodec for TextSplitMode {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            TextSplitMode::Delimited {
                delimiters,
                treat_consecutive_as_one,
                text_qualifier,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("Delimited".to_owned()));
                m.insert("delimiters".to_owned(), delimiters.to_json());
                m.insert(
                    "treat_consecutive_as_one".to_owned(),
                    treat_consecutive_as_one.to_json(),
                );
                m.insert("text_qualifier".to_owned(), text_qualifier.to_json());
            }
            TextSplitMode::FixedWidth {
                break_char_positions,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("FixedWidth".to_owned()));
                m.insert(
                    "break_char_positions".to_owned(),
                    break_char_positions.to_json(),
                );
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Delimited" => Ok(TextSplitMode::Delimited {
                delimiters: req_field(obj, "delimiters")?,
                treat_consecutive_as_one: req_field(obj, "treat_consecutive_as_one")?,
                text_qualifier: req_field(obj, "text_qualifier")?,
            }),
            "FixedWidth" => Ok(TextSplitMode::FixedWidth {
                break_char_positions: req_field(obj, "break_char_positions")?,
            }),
            o => Err(format!("unknown TextSplitMode '{}'", o)),
        }
    }
}

impl JsonCodec for SparklineAxisMode {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            SparklineAxisMode::Individual => {
                m.insert("type".to_owned(), JsonValue::Str("Individual".to_owned()));
            }
            SparklineAxisMode::Group => {
                m.insert("type".to_owned(), JsonValue::Str("Group".to_owned()));
            }
            SparklineAxisMode::Custom(x) => {
                m.insert("type".to_owned(), JsonValue::Str("Custom".to_owned()));
                m.insert("val".to_owned(), x.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Individual" => Ok(SparklineAxisMode::Individual),
            "Group" => Ok(SparklineAxisMode::Group),
            "Custom" => Ok(SparklineAxisMode::Custom(req_field(obj, "val")?)),
            o => Err(format!("unknown SparklineAxisMode '{}'", o)),
        }
    }
}

impl JsonCodec for TrendlineKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            TrendlineKind::Linear => {
                m.insert("type".to_owned(), JsonValue::Str("Linear".to_owned()));
            }
            TrendlineKind::Exponential => {
                m.insert("type".to_owned(), JsonValue::Str("Exponential".to_owned()));
            }
            TrendlineKind::Logarithmic => {
                m.insert("type".to_owned(), JsonValue::Str("Logarithmic".to_owned()));
            }
            TrendlineKind::Power => {
                m.insert("type".to_owned(), JsonValue::Str("Power".to_owned()));
            }
            TrendlineKind::Polynomial { degree } => {
                m.insert("type".to_owned(), JsonValue::Str("Polynomial".to_owned()));
                m.insert("degree".to_owned(), degree.to_json());
            }
            TrendlineKind::MovingAverage { period } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MovingAverage".to_owned()),
                );
                m.insert("period".to_owned(), period.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Linear" => Ok(TrendlineKind::Linear),
            "Exponential" => Ok(TrendlineKind::Exponential),
            "Logarithmic" => Ok(TrendlineKind::Logarithmic),
            "Power" => Ok(TrendlineKind::Power),
            "Polynomial" => Ok(TrendlineKind::Polynomial {
                degree: req_field(obj, "degree")?,
            }),
            "MovingAverage" => Ok(TrendlineKind::MovingAverage {
                period: req_field(obj, "period")?,
            }),
            o => Err(format!("unknown TrendlineKind '{}'", o)),
        }
    }
}

// Structs
impl_struct_json!(PageMargins {
    left,
    right,
    top,
    bottom,
    header,
    footer
});
impl_struct_json!(PageSetup {
    orientation,
    paper_size,
    fit_to_page,
    fit_to_width,
    fit_to_height
});
impl_struct_json!(FontSpec {
    name,
    size_half_pt,
    bold,
    italic,
    underline,
    strike,
    color
});
impl_struct_json!(BorderEdge { kind, color });
impl_struct_json!(BorderSpec {
    left,
    right,
    top,
    bottom
});
impl_struct_json!(Style {
    font,
    fill,
    border,
    num_fmt,
    h_align,
    v_align,
    wrap_text,
    indent
});
impl_struct_json!(CalcPrSpec {
    calc_id,
    calc_mode,
    full_calc_on_load,
    iterate,
    iterate_count,
    iterate_delta,
    force_full_calc
});
impl_struct_json!(DefinedNameRecord {
    name,
    local_sheet_id,
    formula,
    hidden,
    comment
});
impl_struct_json!(HyperlinkSpec {
    range,
    target,
    location_fragment,
    display,
    tooltip,
    uid
});
impl_struct_json!(Cfvo { kind, val, gte });
impl_struct_json!(ColorScaleSpec { cfvos, colors });
impl_struct_json!(DataBarSpec {
    min_cfvo,
    max_cfvo,
    fill_color,
    border_color,
    negative_fill_color,
    negative_border_color,
    axis_color,
    min_length_pct,
    max_length_pct,
    show_value,
    gradient,
    border,
    negative_fill_same_as_positive,
    negative_border_same_as_positive,
    direction,
    axis_position,
    x14_id
});
impl_struct_json!(CustomCfIcon { icon_set, icon_id });
impl_struct_json!(IconSetSpec {
    set,
    cfvos,
    show_value,
    reverse,
    custom_icons
});
impl_struct_json!(Top10Spec {
    rank,
    percent,
    bottom
});
impl_struct_json!(AboveAverageSpec {
    above,
    equal_average,
    std_dev
});
impl_struct_json!(CfRule {
    kind,
    dxf_id,
    priority,
    stop_if_true,
    guid
});
impl_struct_json!(ConditionalFormattingBlock {
    sqref,
    rules,
    is_x14_only
});
impl_struct_json!(DateGroupItem {
    grouping,
    year,
    month,
    day,
    hour,
    minute,
    second
});
impl_struct_json!(DiscreteFilters {
    blank,
    values,
    date_groups
});
impl_struct_json!(CustomFilterClause { operator, val });
impl_struct_json!(CustomFiltersSpec { and_join, clauses });
impl_struct_json!(DynamicFilterSpec { kind, val, max_val });
impl_struct_json!(Top10FilterSpec {
    top,
    percent,
    val,
    filter_val
});
impl_struct_json!(ColorFilterSpec { dxf_id, cell_color });
impl_struct_json!(FilterColumnSpec {
    col_id,
    hidden_button,
    show_button,
    predicate
});
impl_struct_json!(SortConditionSpec {
    range,
    descending,
    sort_by,
    dxf_id,
    icon_set,
    icon_id,
    custom_list
});
impl_struct_json!(SortStateSpec {
    range,
    case_sensitive,
    column_sort,
    conditions
});
impl_struct_json!(AutoFilterSpec {
    range,
    filter_mode,
    columns,
    sort_state,
    uid
});
impl_struct_json!(PasteSpecialOptions {
    mode,
    math_op,
    skip_blanks,
    transpose
});
impl_struct_json!(StylePatch {
    font_name,
    font_size_pt,
    bold,
    italic,
    underline,
    strike,
    font_color,
    fill,
    num_fmt,
    h_align,
    v_align,
    wrap_text,
    indent
});
impl_struct_json!(ConsolidateOptions {
    function,
    use_top_row_labels,
    use_left_column_labels
});
impl_struct_json!(SubtotalSpec {
    group_by_col_offset,
    function,
    target_col_offsets,
    ignore_hidden_rows,
    summary_below_data,
    include_grand_total
});
impl_struct_json!(FindQuery {
    pattern,
    target,
    scope,
    direction,
    match_mode,
    case_sensitive,
    skip_hidden_rows_and_cols,
    numeric_tolerance
});
impl_struct_json!(ValueTypeMask {
    numbers,
    text,
    logicals,
    errors
});
impl_struct_json!(GoalSeekOptions {
    max_iterations,
    tolerance,
    initial_step,
    lower_bound,
    upper_bound,
    commit_solution
});
impl_struct_json!(ScenarioCellEntry { sheet, addr, value });
impl_struct_json!(ScenarioSpec {
    name,
    author,
    comment,
    locked,
    hidden,
    changing_cells
});
impl_struct_json!(SolverVariableSpec {
    sheet,
    addr,
    domain,
    lower_bound,
    upper_bound
});
impl_struct_json!(SolverConstraintSpec {
    lhs_sheet,
    lhs_addr,
    relation,
    rhs_constant,
    rhs_cell
});
impl_struct_json!(SpreadsheetSolverModel {
    objective_sheet,
    objective_addr,
    objective_kind,
    variables,
    constraints,
    max_iterations,
    tolerance,
    commit_solution
});
impl_struct_json!(NamedCellStyleEntry {
    name,
    builtin_id,
    style
});
impl_struct_json!(SheetOutlineSpec {
    summary_below,
    summary_right,
    row_levels,
    row_collapsed,
    col_levels,
    col_collapsed
});
impl_struct_json!(SheetPrintLayoutSpec {
    print_area,
    repeat_rows,
    repeat_cols,
    manual_row_breaks,
    manual_col_breaks
});
impl_struct_json!(NumericBinSpec { start, end, step });
impl_struct_json!(PivotAxisField {
    field_name,
    caption,
    sort_mode,
    bucketing,
    allowed_items,
    show_subtotals,
    top_n_by_value
});
impl_struct_json!(PivotFilterField {
    field_name,
    selected_items
});
impl_struct_json!(PivotValueField {
    field_name,
    caption,
    summary_fn,
    show_values_as,
    num_fmt
});
impl_struct_json!(CalculatedPivotField {
    name,
    formula,
    num_fmt
});
impl_struct_json!(PivotSlicerSpec {
    name,
    field_name,
    active_items,
    linked_pivots
});
impl_struct_json!(PivotTableSpec {
    name,
    source,
    target_sheet,
    target_top_left,
    row_fields,
    col_fields,
    filter_fields,
    value_fields,
    calculated_fields,
    layout_form,
    show_row_grand_totals,
    show_col_grand_totals,
    style_name,
    empty_cell_display
});
impl_struct_json!(QueryDataFrame {
    columns,
    col_types,
    rows
});
impl_struct_json!(CellProtectionFlags {
    locked,
    formula_hidden
});
impl_struct_json!(ProtectedEditRange {
    title,
    rect,
    password_hash_xor16
});
impl_struct_json!(SheetProtectionSpec {
    enabled,
    legacy_password_hash,
    agile_sha256_salt,
    agile_sha256_spin_count,
    agile_sha256_digest,
    select_locked_cells,
    select_unlocked_cells,
    format_cells,
    format_columns,
    format_rows,
    insert_columns,
    insert_rows,
    insert_hyperlinks,
    delete_columns,
    delete_rows,
    sort,
    auto_filter,
    pivot_tables,
    objects,
    scenarios,
    allow_edit_ranges
});
impl_struct_json!(WorkbookProtectionSpec {
    lock_structure,
    lock_windows,
    legacy_password_hash
});
impl_struct_json!(TextToColumnsSpec {
    mode,
    column_formats
});
impl_struct_json!(WorkbookSanitizerPolicy {
    redact_emails,
    redact_credit_cards_luhn,
    redact_phone_numbers,
    purge_hidden_sheets,
    purge_cell_notes,
    strategy
});
impl_struct_json!(SparklinePalette {
    series_argb,
    negative_argb,
    axis_argb,
    markers_argb,
    first_argb,
    last_argb,
    high_argb,
    low_argb
});
impl_struct_json!(SparklineItemSpec {
    data_sheet,
    data_rect,
    location
});
impl_struct_json!(SparklineGroupSpec {
    uid,
    kind,
    empty_mode,
    min_axis_mode,
    max_axis_mode,
    line_weight_pt,
    show_markers,
    show_high,
    show_low,
    show_first,
    show_last,
    show_negative,
    display_x_axis,
    display_hidden,
    right_to_left,
    date_axis_rect,
    palette,
    items
});
impl_struct_json!(TrendlineSpec {
    kind,
    forward_periods,
    backward_periods,
    display_equation,
    display_r_squared,
    stroke_argb
});
impl_struct_json!(ChartAxisSpec {
    title,
    scale,
    min_override,
    max_override,
    major_unit_override,
    show_major_gridlines,
    num_fmt
});
impl_struct_json!(ChartSeriesSpec {
    name,
    categories_range,
    values_range,
    x_values_range,
    color,
    show_data_labels,
    trendline
});
impl_struct_json!(ChartSpec {
    id,
    title,
    kind,
    anchor_sheet,
    anchor_rect,
    width_px,
    height_px,
    x_axis,
    y_axis,
    legend,
    series
});
impl_struct_json!(DataValidationRule {
    sqref,
    kind,
    operator,
    formula1,
    formula2,
    allow_blank,
    show_dropdown,
    show_input_message,
    show_error_message,
    error_style,
    prompt_title,
    prompt_body,
    error_title,
    error_body
});
impl_struct_json!(ThreadedReply {
    author,
    text,
    created_utc_serial
});
impl_struct_json!(CellNote {
    author,
    text,
    created_utc_serial,
    resolved,
    replies
});

impl JsonCodec for EditorAction {
    fn to_json(&self) -> JsonValue {
        match self {
            EditorAction::SetUserInput {
                sheet,
                addr,
                raw_input,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetUserInput".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("raw_input".to_owned(), raw_input.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetCellValue { sheet, addr, value } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetCellValue".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("value".to_owned(), value.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetCellFormulaA1 {
                sheet,
                addr,
                formula,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellFormulaA1".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("formula".to_owned(), formula.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetCellFormulaR1C1 {
                sheet,
                addr,
                r1c1_formula,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellFormulaR1C1".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("r1c1_formula".to_owned(), r1c1_formula.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetCellFormulaLocalized {
                sheet,
                addr,
                localized_formula,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellFormulaLocalized".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("localized_formula".to_owned(), localized_formula.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ClearCell { sheet, addr } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("ClearCell".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ClearRangeContents { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ClearRangeContents".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ClearRangeFormats { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ClearRangeFormats".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ClearRangeAll { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ClearRangeAll".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::InsertRows {
                sheet,
                at_row,
                count,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("InsertRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_row".to_owned(), at_row.to_json());
                m.insert("count".to_owned(), count.to_json());
                JsonValue::Object(m)
            }
            EditorAction::DeleteRows {
                sheet,
                at_row,
                count,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("DeleteRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_row".to_owned(), at_row.to_json());
                m.insert("count".to_owned(), count.to_json());
                JsonValue::Object(m)
            }
            EditorAction::MoveRows {
                sheet,
                src_row,
                count,
                dst_row,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("MoveRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("src_row".to_owned(), src_row.to_json());
                m.insert("count".to_owned(), count.to_json());
                m.insert("dst_row".to_owned(), dst_row.to_json());
                JsonValue::Object(m)
            }
            EditorAction::InsertCols {
                sheet,
                at_col,
                count,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("InsertCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_col".to_owned(), at_col.to_json());
                m.insert("count".to_owned(), count.to_json());
                JsonValue::Object(m)
            }
            EditorAction::DeleteCols {
                sheet,
                at_col,
                count,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("DeleteCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_col".to_owned(), at_col.to_json());
                m.insert("count".to_owned(), count.to_json());
                JsonValue::Object(m)
            }
            EditorAction::MoveCols {
                sheet,
                src_col,
                count,
                dst_col,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("MoveCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("src_col".to_owned(), src_col.to_json());
                m.insert("count".to_owned(), count.to_json());
                m.insert("dst_col".to_owned(), dst_col.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetRowHeight {
                sheet,
                row,
                height_pt,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetRowHeight".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("row".to_owned(), row.to_json());
                m.insert("height_pt".to_owned(), height_pt.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetDefaultRowHeight { sheet, height_pt } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetDefaultRowHeight".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("height_pt".to_owned(), height_pt.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetColWidth {
                sheet,
                min_col,
                max_col,
                width_chars,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetColWidth".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_col".to_owned(), min_col.to_json());
                m.insert("max_col".to_owned(), max_col.to_json());
                m.insert("width_chars".to_owned(), width_chars.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetRowsHidden {
                sheet,
                min_row,
                max_row,
                hidden,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetRowsHidden".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_row".to_owned(), min_row.to_json());
                m.insert("max_row".to_owned(), max_row.to_json());
                m.insert("hidden".to_owned(), hidden.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetColsHidden {
                sheet,
                min_col,
                max_col,
                hidden,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetColsHidden".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_col".to_owned(), min_col.to_json());
                m.insert("max_col".to_owned(), max_col.to_json());
                m.insert("hidden".to_owned(), hidden.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AutofitColumns {
                sheet,
                min_col,
                max_col,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AutofitColumns".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_col".to_owned(), min_col.to_json());
                m.insert("max_col".to_owned(), max_col.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AutofitRows {
                sheet,
                min_row,
                max_row,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("AutofitRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_row".to_owned(), min_row.to_json());
                m.insert("max_row".to_owned(), max_row.to_json());
                JsonValue::Object(m)
            }
            EditorAction::InsertSheet { at_index, name } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("InsertSheet".to_owned()));
                m.insert("at_index".to_owned(), at_index.to_json());
                m.insert("name".to_owned(), name.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RenameSheet { sheet, new_name } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("RenameSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("new_name".to_owned(), new_name.to_json());
                JsonValue::Object(m)
            }
            EditorAction::DeleteSheet { sheet } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("DeleteSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                JsonValue::Object(m)
            }
            EditorAction::DuplicateSheet {
                source_sheet,
                new_name,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DuplicateSheet".to_owned()),
                );
                m.insert("source_sheet".to_owned(), source_sheet.to_json());
                m.insert("new_name".to_owned(), new_name.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ReorderSheet {
                sheet,
                target_index,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("ReorderSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("target_index".to_owned(), target_index.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetSheetVisibility { sheet, visibility } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetSheetVisibility".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("visibility".to_owned(), visibility.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetSheetTabColor { sheet, color } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetSheetTabColor".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("color".to_owned(), color.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetSheetZoom { sheet, zoom_pct } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetSheetZoom".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("zoom_pct".to_owned(), zoom_pct.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetShowGridLines { sheet, visible } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetShowGridLines".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("visible".to_owned(), visible.to_json());
                JsonValue::Object(m)
            }
            EditorAction::FreezeRowsAndCols {
                sheet,
                frozen_rows,
                frozen_cols,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("FreezeRowsAndCols".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("frozen_rows".to_owned(), frozen_rows.to_json());
                m.insert("frozen_cols".to_owned(), frozen_cols.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetActiveSelection {
                sheet,
                active_cell,
                selection_rect,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetActiveSelection".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("active_cell".to_owned(), active_cell.to_json());
                m.insert("selection_rect".to_owned(), selection_rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ApplyStyleToRange { sheet, rect, style } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ApplyStyleToRange".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("style".to_owned(), style.to_json());
                JsonValue::Object(m)
            }
            EditorAction::PatchRangeStyle { sheet, rect, patch } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PatchRangeStyle".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("patch".to_owned(), patch.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetRowDefaultStyle { sheet, row, style } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetRowDefaultStyle".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("row".to_owned(), row.to_json());
                m.insert("style".to_owned(), style.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetColDefaultStyle { sheet, col, style } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetColDefaultStyle".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("col".to_owned(), col.to_json());
                m.insert("style".to_owned(), style.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ToggleBold { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("ToggleBold".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ToggleItalic { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("ToggleItalic".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AdjustDecimalPlaces { sheet, rect, delta } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AdjustDecimalPlaces".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("delta".to_owned(), delta.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AdjustIndent { sheet, rect, delta } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("AdjustIndent".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("delta".to_owned(), delta.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RegisterNamedCellStyle { name, style } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RegisterNamedCellStyle".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("style".to_owned(), style.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ApplyNamedCellStyle {
                sheet,
                rect,
                style_name,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ApplyNamedCellStyle".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("style_name".to_owned(), style_name.to_json());
                JsonValue::Object(m)
            }
            EditorAction::CopyFormatBrushAndApply {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_rect,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("CopyFormatBrushAndApply".to_owned()),
                );
                m.insert("source_sheet".to_owned(), source_sheet.to_json());
                m.insert("source_rect".to_owned(), source_rect.to_json());
                m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
                m.insert("dest_rect".to_owned(), dest_rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetRangeBorderPreset {
                sheet,
                rect,
                preset,
                color,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetRangeBorderPreset".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("preset".to_owned(), preset.to_json());
                m.insert("color".to_owned(), color.to_json());
                JsonValue::Object(m)
            }
            EditorAction::MergeAndStyleRange {
                sheet,
                rect,
                top_left_value,
                style,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MergeAndStyleRange".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("top_left_value".to_owned(), top_left_value.to_json());
                m.insert("style".to_owned(), style.to_json());
                JsonValue::Object(m)
            }
            EditorAction::MergeAcrossRows { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MergeAcrossRows".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::UnmergeRange { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("UnmergeRange".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::CopyPasteRange {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_top_left,
                options,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("CopyPasteRange".to_owned()),
                );
                m.insert("source_sheet".to_owned(), source_sheet.to_json());
                m.insert("source_rect".to_owned(), source_rect.to_json());
                m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
                m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
                m.insert("options".to_owned(), options.to_json());
                JsonValue::Object(m)
            }
            EditorAction::CutPasteRange {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_top_left,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("CutPasteRange".to_owned()),
                );
                m.insert("source_sheet".to_owned(), source_sheet.to_json());
                m.insert("source_rect".to_owned(), source_rect.to_json());
                m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
                m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ImportDelimitedText {
                sheet,
                top_left,
                text,
                delimiter,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ImportDelimitedText".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("top_left".to_owned(), top_left.to_json());
                m.insert("text".to_owned(), text.to_json());
                m.insert("delimiter".to_owned(), delimiter.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ImportMarkdownTable {
                sheet,
                top_left,
                markdown,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ImportMarkdownTable".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("top_left".to_owned(), top_left.to_json());
                m.insert("markdown".to_owned(), markdown.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ImportJsonRecords {
                sheet,
                top_left,
                json,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ImportJsonRecords".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("top_left".to_owned(), top_left.to_json());
                m.insert("json".to_owned(), json.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AutoFillRange {
                sheet,
                seed_rect,
                direction,
                step_count,
                mode,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AutoFillRange".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("seed_rect".to_owned(), seed_rect.to_json());
                m.insert("direction".to_owned(), direction.to_json());
                m.insert("step_count".to_owned(), step_count.to_json());
                m.insert("mode".to_owned(), mode.to_json());
                JsonValue::Object(m)
            }
            EditorAction::FillDown { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("FillDown".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::FillRight { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("FillRight".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::UpsertDefinedName { record } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UpsertDefinedName".to_owned()),
                );
                m.insert("record".to_owned(), record.to_json());
                JsonValue::Object(m)
            }
            EditorAction::DeleteDefinedName {
                name,
                local_sheet_id,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DeleteDefinedName".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("local_sheet_id".to_owned(), local_sheet_id.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RenameDefinedName { old_name, new_name } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RenameDefinedName".to_owned()),
                );
                m.insert("old_name".to_owned(), old_name.to_json());
                m.insert("new_name".to_owned(), new_name.to_json());
                JsonValue::Object(m)
            }
            EditorAction::CreateTable {
                sheet,
                name,
                rect,
                has_headers,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("CreateTable".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("name".to_owned(), name.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("has_headers".to_owned(), has_headers.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RenameTable { old_name, new_name } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("RenameTable".to_owned()));
                m.insert("old_name".to_owned(), old_name.to_json());
                m.insert("new_name".to_owned(), new_name.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ResizeTable { name, new_rect } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("ResizeTable".to_owned()));
                m.insert("name".to_owned(), name.to_json());
                m.insert("new_rect".to_owned(), new_rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetTableTotalsRow {
                name,
                enabled,
                functions,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetTableTotalsRow".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("enabled".to_owned(), enabled.to_json());
                m.insert("functions".to_owned(), functions.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetTableCalculatedColumn {
                name,
                col_name,
                formula,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetTableCalculatedColumn".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("col_name".to_owned(), col_name.to_json());
                m.insert("formula".to_owned(), formula.to_json());
                JsonValue::Object(m)
            }
            EditorAction::DeleteTable {
                name,
                convert_to_range,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("DeleteTable".to_owned()));
                m.insert("name".to_owned(), name.to_json());
                m.insert("convert_to_range".to_owned(), convert_to_range.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetAutoFilter { sheet, spec } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetAutoFilter".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("spec".to_owned(), spec.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ApplyAutoFilter { sheet } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ApplyAutoFilter".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ClearAutoFilter { sheet } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ClearAutoFilter".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SortRange {
                sheet,
                sort_state,
                has_header,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SortRange".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("sort_state".to_owned(), sort_state.to_json());
                m.insert("has_header".to_owned(), has_header.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AddConditionalFormatting { sheet, block } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddConditionalFormatting".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("block".to_owned(), block.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ClearConditionalFormatting { sheet } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ClearConditionalFormatting".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetHyperlink { sheet, spec } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetHyperlink".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("spec".to_owned(), spec.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RemoveHyperlinksInRange { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RemoveHyperlinksInRange".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AddDataValidation { sheet, rule } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddDataValidation".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rule".to_owned(), rule.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ClearDataValidationsInRange { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ClearDataValidationsInRange".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetCellNote { sheet, addr, note } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetCellNote".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("note".to_owned(), note.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ReplyToCellNote {
                sheet,
                addr,
                author,
                reply_text,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ReplyToCellNote".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("author".to_owned(), author.to_json());
                m.insert("reply_text".to_owned(), reply_text.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetCellNoteResolved {
                sheet,
                addr,
                resolved,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellNoteResolved".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("resolved".to_owned(), resolved.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RemoveCellNote { sheet, addr } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RemoveCellNote".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                JsonValue::Object(m)
            }
            EditorAction::GroupRows {
                sheet,
                min_row,
                max_row,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("GroupRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_row".to_owned(), min_row.to_json());
                m.insert("max_row".to_owned(), max_row.to_json());
                JsonValue::Object(m)
            }
            EditorAction::UngroupRows {
                sheet,
                min_row,
                max_row,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("UngroupRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_row".to_owned(), min_row.to_json());
                m.insert("max_row".to_owned(), max_row.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetRowGroupCollapsed {
                sheet,
                summary_row,
                collapsed,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetRowGroupCollapsed".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("summary_row".to_owned(), summary_row.to_json());
                m.insert("collapsed".to_owned(), collapsed.to_json());
                JsonValue::Object(m)
            }
            EditorAction::GroupCols {
                sheet,
                min_col,
                max_col,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("GroupCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_col".to_owned(), min_col.to_json());
                m.insert("max_col".to_owned(), max_col.to_json());
                JsonValue::Object(m)
            }
            EditorAction::UngroupCols {
                sheet,
                min_col,
                max_col,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("UngroupCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_col".to_owned(), min_col.to_json());
                m.insert("max_col".to_owned(), max_col.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetPrintArea { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetPrintArea".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::InsertManualPageBreak {
                sheet,
                row_after,
                col_after,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("InsertManualPageBreak".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("row_after".to_owned(), row_after.to_json());
                m.insert("col_after".to_owned(), col_after.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetPageMargins { sheet, margins } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetPageMargins".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("margins".to_owned(), margins.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetPageSetup { sheet, setup } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetPageSetup".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("setup".to_owned(), setup.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ProtectSheet {
                sheet,
                spec,
                password,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("ProtectSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("spec".to_owned(), spec.to_json());
                m.insert("password".to_owned(), password.to_json());
                JsonValue::Object(m)
            }
            EditorAction::UnprotectSheet { sheet, password } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UnprotectSheet".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("password".to_owned(), password.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetRangeProtectionFlags { sheet, rect, flags } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetRangeProtectionFlags".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("flags".to_owned(), flags.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ProtectWorkbookStructure {
                lock_structure,
                lock_windows,
                password,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ProtectWorkbookStructure".to_owned()),
                );
                m.insert("lock_structure".to_owned(), lock_structure.to_json());
                m.insert("lock_windows".to_owned(), lock_windows.to_json());
                m.insert("password".to_owned(), password.to_json());
                JsonValue::Object(m)
            }
            EditorAction::UnprotectWorkbookStructure { password } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UnprotectWorkbookStructure".to_owned()),
                );
                m.insert("password".to_owned(), password.to_json());
                JsonValue::Object(m)
            }
            EditorAction::FindAll { query } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("FindAll".to_owned()));
                m.insert("query".to_owned(), query.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ReplaceAll {
                query,
                replacement,
                require_valid_formulas,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("ReplaceAll".to_owned()));
                m.insert("query".to_owned(), query.to_json());
                m.insert("replacement".to_owned(), replacement.to_json());
                m.insert(
                    "require_valid_formulas".to_owned(),
                    require_valid_formulas.to_json(),
                );
                JsonValue::Object(m)
            }
            EditorAction::GoToSpecial {
                sheet,
                scope_rect,
                kind,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("GoToSpecial".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("scope_rect".to_owned(), scope_rect.to_json());
                m.insert("kind".to_owned(), kind.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RemoveDuplicates {
                sheet,
                rect,
                has_header,
                key_cols,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RemoveDuplicates".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("has_header".to_owned(), has_header.to_json());
                m.insert("key_cols".to_owned(), key_cols.to_json());
                JsonValue::Object(m)
            }
            EditorAction::TrimAndCleanRange { sheet, rect } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("TrimAndCleanRange".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ChangeTextCaseRange { sheet, rect, mode } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ChangeTextCaseRange".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("mode".to_owned(), mode.to_json());
                JsonValue::Object(m)
            }
            EditorAction::TextToColumns {
                sheet,
                source_col_rect,
                dest_top_left,
                spec,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("TextToColumns".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("source_col_rect".to_owned(), source_col_rect.to_json());
                m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
                m.insert("spec".to_owned(), spec.to_json());
                JsonValue::Object(m)
            }
            EditorAction::FlashFillColumn {
                sheet,
                source_col,
                target_col,
                min_row,
                max_row,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("FlashFillColumn".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("source_col".to_owned(), source_col.to_json());
                m.insert("target_col".to_owned(), target_col.to_json());
                m.insert("min_row".to_owned(), min_row.to_json());
                m.insert("max_row".to_owned(), max_row.to_json());
                JsonValue::Object(m)
            }
            EditorAction::GoalSeek {
                target_sheet,
                target_addr,
                desired_value,
                changing_sheet,
                changing_addr,
                options,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("GoalSeek".to_owned()));
                m.insert("target_sheet".to_owned(), target_sheet.to_json());
                m.insert("target_addr".to_owned(), target_addr.to_json());
                m.insert("desired_value".to_owned(), desired_value.to_json());
                m.insert("changing_sheet".to_owned(), changing_sheet.to_json());
                m.insert("changing_addr".to_owned(), changing_addr.to_json());
                m.insert("options".to_owned(), options.to_json());
                JsonValue::Object(m)
            }
            EditorAction::MaterializeDataTable2D {
                sheet,
                table_rect,
                row_header_input,
                col_side_input,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MaterializeDataTable2D".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("table_rect".to_owned(), table_rect.to_json());
                m.insert("row_header_input".to_owned(), row_header_input.to_json());
                m.insert("col_side_input".to_owned(), col_side_input.to_json());
                JsonValue::Object(m)
            }
            EditorAction::UpsertScenario { spec } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UpsertScenario".to_owned()),
                );
                m.insert("spec".to_owned(), spec.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ApplyScenario { name } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ApplyScenario".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SolveLinearModel { model } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SolveLinearModel".to_owned()),
                );
                m.insert("model".to_owned(), model.to_json());
                JsonValue::Object(m)
            }
            EditorAction::MaterializePivotTable { spec } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MaterializePivotTable".to_owned()),
                );
                m.insert("spec".to_owned(), spec.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AddSparklineGroup { sheet, group } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddSparklineGroup".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("group".to_owned(), group.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ExecuteEtlPipeline {
                source_sheet,
                source_rect,
                steps,
                target_sheet,
                target_top_left,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ExecuteEtlPipeline".to_owned()),
                );
                m.insert("source_sheet".to_owned(), source_sheet.to_json());
                m.insert("source_rect".to_owned(), source_rect.to_json());
                m.insert("steps".to_owned(), steps.to_json());
                m.insert("target_sheet".to_owned(), target_sheet.to_json());
                m.insert("target_top_left".to_owned(), target_top_left.to_json());
                JsonValue::Object(m)
            }
            EditorAction::ConsolidateRanges {
                sources,
                dest_sheet,
                dest_top_left,
                options,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ConsolidateRanges".to_owned()),
                );
                m.insert("sources".to_owned(), sources.to_json());
                m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
                m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
                m.insert("options".to_owned(), options.to_json());
                JsonValue::Object(m)
            }
            EditorAction::InsertAutomaticSubtotals {
                sheet,
                rect,
                has_headers,
                spec,
            } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("InsertAutomaticSubtotals".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("has_headers".to_owned(), has_headers.to_json());
                m.insert("spec".to_owned(), spec.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SanitizeSensitiveData { policy } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SanitizeSensitiveData".to_owned()),
                );
                m.insert("policy".to_owned(), policy.to_json());
                JsonValue::Object(m)
            }
            EditorAction::QuickStats {
                sheet,
                rect,
                visible_only,
            } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("QuickStats".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("visible_only".to_owned(), visible_only.to_json());
                JsonValue::Object(m)
            }
            EditorAction::AuditWorkbookHealth => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AuditWorkbookHealth".to_owned()),
                );
                JsonValue::Object(m)
            }
            EditorAction::ApplyCollabOp { op } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ApplyCollabOp".to_owned()),
                );
                m.insert("op".to_owned(), op.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetDateSystem { date_system } => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetDateSystem".to_owned()),
                );
                m.insert("date_system".to_owned(), date_system.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetLocale { locale } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetLocale".to_owned()));
                m.insert("locale".to_owned(), locale.to_json());
                JsonValue::Object(m)
            }
            EditorAction::SetCalcPr { calc_pr } => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("SetCalcPr".to_owned()));
                m.insert("calc_pr".to_owned(), calc_pr.to_json());
                JsonValue::Object(m)
            }
            EditorAction::RecalculateAll => {
                let mut m = BTreeMap::new();
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RecalculateAll".to_owned()),
                );
                JsonValue::Object(m)
            }
            EditorAction::Undo => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("Undo".to_owned()));
                JsonValue::Object(m)
            }
            EditorAction::Redo => {
                let mut m = BTreeMap::new();
                m.insert("type".to_owned(), JsonValue::Str("Redo".to_owned()));
                JsonValue::Object(m)
            }
        }
    }

    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        let tag = req_str(obj, "type")?;
        match tag {
            "SetUserInput" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let raw_input = req_field(obj, "raw_input")?;
                Ok(EditorAction::SetUserInput {
                    sheet,
                    addr,
                    raw_input,
                })
            }
            "SetCellValue" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let value = req_field(obj, "value")?;
                Ok(EditorAction::SetCellValue { sheet, addr, value })
            }
            "SetCellFormulaA1" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let formula = req_field(obj, "formula")?;
                Ok(EditorAction::SetCellFormulaA1 {
                    sheet,
                    addr,
                    formula,
                })
            }
            "SetCellFormulaR1C1" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let r1c1_formula = req_field(obj, "r1c1_formula")?;
                Ok(EditorAction::SetCellFormulaR1C1 {
                    sheet,
                    addr,
                    r1c1_formula,
                })
            }
            "SetCellFormulaLocalized" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let localized_formula = req_field(obj, "localized_formula")?;
                Ok(EditorAction::SetCellFormulaLocalized {
                    sheet,
                    addr,
                    localized_formula,
                })
            }
            "ClearCell" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                Ok(EditorAction::ClearCell { sheet, addr })
            }
            "ClearRangeContents" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::ClearRangeContents { sheet, rect })
            }
            "ClearRangeFormats" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::ClearRangeFormats { sheet, rect })
            }
            "ClearRangeAll" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::ClearRangeAll { sheet, rect })
            }
            "InsertRows" => {
                let sheet = req_field(obj, "sheet")?;
                let at_row = req_field(obj, "at_row")?;
                let count = req_field(obj, "count")?;
                Ok(EditorAction::InsertRows {
                    sheet,
                    at_row,
                    count,
                })
            }
            "DeleteRows" => {
                let sheet = req_field(obj, "sheet")?;
                let at_row = req_field(obj, "at_row")?;
                let count = req_field(obj, "count")?;
                Ok(EditorAction::DeleteRows {
                    sheet,
                    at_row,
                    count,
                })
            }
            "MoveRows" => {
                let sheet = req_field(obj, "sheet")?;
                let src_row = req_field(obj, "src_row")?;
                let count = req_field(obj, "count")?;
                let dst_row = req_field(obj, "dst_row")?;
                Ok(EditorAction::MoveRows {
                    sheet,
                    src_row,
                    count,
                    dst_row,
                })
            }
            "InsertCols" => {
                let sheet = req_field(obj, "sheet")?;
                let at_col = req_field(obj, "at_col")?;
                let count = req_field(obj, "count")?;
                Ok(EditorAction::InsertCols {
                    sheet,
                    at_col,
                    count,
                })
            }
            "DeleteCols" => {
                let sheet = req_field(obj, "sheet")?;
                let at_col = req_field(obj, "at_col")?;
                let count = req_field(obj, "count")?;
                Ok(EditorAction::DeleteCols {
                    sheet,
                    at_col,
                    count,
                })
            }
            "MoveCols" => {
                let sheet = req_field(obj, "sheet")?;
                let src_col = req_field(obj, "src_col")?;
                let count = req_field(obj, "count")?;
                let dst_col = req_field(obj, "dst_col")?;
                Ok(EditorAction::MoveCols {
                    sheet,
                    src_col,
                    count,
                    dst_col,
                })
            }
            "SetRowHeight" => {
                let sheet = req_field(obj, "sheet")?;
                let row = req_field(obj, "row")?;
                let height_pt = req_field(obj, "height_pt")?;
                Ok(EditorAction::SetRowHeight {
                    sheet,
                    row,
                    height_pt,
                })
            }
            "SetDefaultRowHeight" => {
                let sheet = req_field(obj, "sheet")?;
                let height_pt = req_field(obj, "height_pt")?;
                Ok(EditorAction::SetDefaultRowHeight { sheet, height_pt })
            }
            "SetColWidth" => {
                let sheet = req_field(obj, "sheet")?;
                let min_col = req_field(obj, "min_col")?;
                let max_col = req_field(obj, "max_col")?;
                let width_chars = req_field(obj, "width_chars")?;
                Ok(EditorAction::SetColWidth {
                    sheet,
                    min_col,
                    max_col,
                    width_chars,
                })
            }
            "SetRowsHidden" => {
                let sheet = req_field(obj, "sheet")?;
                let min_row = req_field(obj, "min_row")?;
                let max_row = req_field(obj, "max_row")?;
                let hidden = req_field(obj, "hidden")?;
                Ok(EditorAction::SetRowsHidden {
                    sheet,
                    min_row,
                    max_row,
                    hidden,
                })
            }
            "SetColsHidden" => {
                let sheet = req_field(obj, "sheet")?;
                let min_col = req_field(obj, "min_col")?;
                let max_col = req_field(obj, "max_col")?;
                let hidden = req_field(obj, "hidden")?;
                Ok(EditorAction::SetColsHidden {
                    sheet,
                    min_col,
                    max_col,
                    hidden,
                })
            }
            "AutofitColumns" => {
                let sheet = req_field(obj, "sheet")?;
                let min_col = req_field(obj, "min_col")?;
                let max_col = req_field(obj, "max_col")?;
                Ok(EditorAction::AutofitColumns {
                    sheet,
                    min_col,
                    max_col,
                })
            }
            "AutofitRows" => {
                let sheet = req_field(obj, "sheet")?;
                let min_row = req_field(obj, "min_row")?;
                let max_row = req_field(obj, "max_row")?;
                Ok(EditorAction::AutofitRows {
                    sheet,
                    min_row,
                    max_row,
                })
            }
            "InsertSheet" => {
                let at_index = req_field(obj, "at_index")?;
                let name = req_field(obj, "name")?;
                Ok(EditorAction::InsertSheet { at_index, name })
            }
            "RenameSheet" => {
                let sheet = req_field(obj, "sheet")?;
                let new_name = req_field(obj, "new_name")?;
                Ok(EditorAction::RenameSheet { sheet, new_name })
            }
            "DeleteSheet" => {
                let sheet = req_field(obj, "sheet")?;
                Ok(EditorAction::DeleteSheet { sheet })
            }
            "DuplicateSheet" => {
                let source_sheet = req_field(obj, "source_sheet")?;
                let new_name = req_field(obj, "new_name")?;
                Ok(EditorAction::DuplicateSheet {
                    source_sheet,
                    new_name,
                })
            }
            "ReorderSheet" => {
                let sheet = req_field(obj, "sheet")?;
                let target_index = req_field(obj, "target_index")?;
                Ok(EditorAction::ReorderSheet {
                    sheet,
                    target_index,
                })
            }
            "SetSheetVisibility" => {
                let sheet = req_field(obj, "sheet")?;
                let visibility = req_field(obj, "visibility")?;
                Ok(EditorAction::SetSheetVisibility { sheet, visibility })
            }
            "SetSheetTabColor" => {
                let sheet = req_field(obj, "sheet")?;
                let color = req_field(obj, "color")?;
                Ok(EditorAction::SetSheetTabColor { sheet, color })
            }
            "SetSheetZoom" => {
                let sheet = req_field(obj, "sheet")?;
                let zoom_pct = req_field(obj, "zoom_pct")?;
                Ok(EditorAction::SetSheetZoom { sheet, zoom_pct })
            }
            "SetShowGridLines" => {
                let sheet = req_field(obj, "sheet")?;
                let visible = req_field(obj, "visible")?;
                Ok(EditorAction::SetShowGridLines { sheet, visible })
            }
            "FreezeRowsAndCols" => {
                let sheet = req_field(obj, "sheet")?;
                let frozen_rows = req_field(obj, "frozen_rows")?;
                let frozen_cols = req_field(obj, "frozen_cols")?;
                Ok(EditorAction::FreezeRowsAndCols {
                    sheet,
                    frozen_rows,
                    frozen_cols,
                })
            }
            "SetActiveSelection" => {
                let sheet = req_field(obj, "sheet")?;
                let active_cell = req_field(obj, "active_cell")?;
                let selection_rect = req_field(obj, "selection_rect")?;
                Ok(EditorAction::SetActiveSelection {
                    sheet,
                    active_cell,
                    selection_rect,
                })
            }
            "ApplyStyleToRange" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let style = req_field(obj, "style")?;
                Ok(EditorAction::ApplyStyleToRange { sheet, rect, style })
            }
            "PatchRangeStyle" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let patch = req_field(obj, "patch")?;
                Ok(EditorAction::PatchRangeStyle { sheet, rect, patch })
            }
            "SetRowDefaultStyle" => {
                let sheet = req_field(obj, "sheet")?;
                let row = req_field(obj, "row")?;
                let style = req_field(obj, "style")?;
                Ok(EditorAction::SetRowDefaultStyle { sheet, row, style })
            }
            "SetColDefaultStyle" => {
                let sheet = req_field(obj, "sheet")?;
                let col = req_field(obj, "col")?;
                let style = req_field(obj, "style")?;
                Ok(EditorAction::SetColDefaultStyle { sheet, col, style })
            }
            "ToggleBold" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::ToggleBold { sheet, rect })
            }
            "ToggleItalic" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::ToggleItalic { sheet, rect })
            }
            "AdjustDecimalPlaces" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let delta = req_field(obj, "delta")?;
                Ok(EditorAction::AdjustDecimalPlaces { sheet, rect, delta })
            }
            "AdjustIndent" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let delta = req_field(obj, "delta")?;
                Ok(EditorAction::AdjustIndent { sheet, rect, delta })
            }
            "RegisterNamedCellStyle" => {
                let name = req_field(obj, "name")?;
                let style = req_field(obj, "style")?;
                Ok(EditorAction::RegisterNamedCellStyle { name, style })
            }
            "ApplyNamedCellStyle" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let style_name = req_field(obj, "style_name")?;
                Ok(EditorAction::ApplyNamedCellStyle {
                    sheet,
                    rect,
                    style_name,
                })
            }
            "CopyFormatBrushAndApply" => {
                let source_sheet = req_field(obj, "source_sheet")?;
                let source_rect = req_field(obj, "source_rect")?;
                let dest_sheet = req_field(obj, "dest_sheet")?;
                let dest_rect = req_field(obj, "dest_rect")?;
                Ok(EditorAction::CopyFormatBrushAndApply {
                    source_sheet,
                    source_rect,
                    dest_sheet,
                    dest_rect,
                })
            }
            "SetRangeBorderPreset" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let preset = req_field(obj, "preset")?;
                let color = req_field(obj, "color")?;
                Ok(EditorAction::SetRangeBorderPreset {
                    sheet,
                    rect,
                    preset,
                    color,
                })
            }
            "MergeAndStyleRange" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let top_left_value = req_field(obj, "top_left_value")?;
                let style = req_field(obj, "style")?;
                Ok(EditorAction::MergeAndStyleRange {
                    sheet,
                    rect,
                    top_left_value,
                    style,
                })
            }
            "MergeAcrossRows" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::MergeAcrossRows { sheet, rect })
            }
            "UnmergeRange" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::UnmergeRange { sheet, rect })
            }
            "CopyPasteRange" => {
                let source_sheet = req_field(obj, "source_sheet")?;
                let source_rect = req_field(obj, "source_rect")?;
                let dest_sheet = req_field(obj, "dest_sheet")?;
                let dest_top_left = req_field(obj, "dest_top_left")?;
                let options = req_field(obj, "options")?;
                Ok(EditorAction::CopyPasteRange {
                    source_sheet,
                    source_rect,
                    dest_sheet,
                    dest_top_left,
                    options,
                })
            }
            "CutPasteRange" => {
                let source_sheet = req_field(obj, "source_sheet")?;
                let source_rect = req_field(obj, "source_rect")?;
                let dest_sheet = req_field(obj, "dest_sheet")?;
                let dest_top_left = req_field(obj, "dest_top_left")?;
                Ok(EditorAction::CutPasteRange {
                    source_sheet,
                    source_rect,
                    dest_sheet,
                    dest_top_left,
                })
            }
            "ImportDelimitedText" => {
                let sheet = req_field(obj, "sheet")?;
                let top_left = req_field(obj, "top_left")?;
                let text = req_field(obj, "text")?;
                let delimiter = req_field(obj, "delimiter")?;
                Ok(EditorAction::ImportDelimitedText {
                    sheet,
                    top_left,
                    text,
                    delimiter,
                })
            }
            "ImportMarkdownTable" => {
                let sheet = req_field(obj, "sheet")?;
                let top_left = req_field(obj, "top_left")?;
                let markdown = req_field(obj, "markdown")?;
                Ok(EditorAction::ImportMarkdownTable {
                    sheet,
                    top_left,
                    markdown,
                })
            }
            "ImportJsonRecords" => {
                let sheet = req_field(obj, "sheet")?;
                let top_left = req_field(obj, "top_left")?;
                let json = req_field(obj, "json")?;
                Ok(EditorAction::ImportJsonRecords {
                    sheet,
                    top_left,
                    json,
                })
            }
            "AutoFillRange" => {
                let sheet = req_field(obj, "sheet")?;
                let seed_rect = req_field(obj, "seed_rect")?;
                let direction = req_field(obj, "direction")?;
                let step_count = req_field(obj, "step_count")?;
                let mode = req_field(obj, "mode")?;
                Ok(EditorAction::AutoFillRange {
                    sheet,
                    seed_rect,
                    direction,
                    step_count,
                    mode,
                })
            }
            "FillDown" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::FillDown { sheet, rect })
            }
            "FillRight" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::FillRight { sheet, rect })
            }
            "UpsertDefinedName" => {
                let record = req_field(obj, "record")?;
                Ok(EditorAction::UpsertDefinedName { record })
            }
            "DeleteDefinedName" => {
                let name = req_field(obj, "name")?;
                let local_sheet_id = req_field(obj, "local_sheet_id")?;
                Ok(EditorAction::DeleteDefinedName {
                    name,
                    local_sheet_id,
                })
            }
            "RenameDefinedName" => {
                let old_name = req_field(obj, "old_name")?;
                let new_name = req_field(obj, "new_name")?;
                Ok(EditorAction::RenameDefinedName { old_name, new_name })
            }
            "CreateTable" => {
                let sheet = req_field(obj, "sheet")?;
                let name = req_field(obj, "name")?;
                let rect = req_field(obj, "rect")?;
                let has_headers = req_field(obj, "has_headers")?;
                Ok(EditorAction::CreateTable {
                    sheet,
                    name,
                    rect,
                    has_headers,
                })
            }
            "RenameTable" => {
                let old_name = req_field(obj, "old_name")?;
                let new_name = req_field(obj, "new_name")?;
                Ok(EditorAction::RenameTable { old_name, new_name })
            }
            "ResizeTable" => {
                let name = req_field(obj, "name")?;
                let new_rect = req_field(obj, "new_rect")?;
                Ok(EditorAction::ResizeTable { name, new_rect })
            }
            "SetTableTotalsRow" => {
                let name = req_field(obj, "name")?;
                let enabled = req_field(obj, "enabled")?;
                let functions = req_field(obj, "functions")?;
                Ok(EditorAction::SetTableTotalsRow {
                    name,
                    enabled,
                    functions,
                })
            }
            "SetTableCalculatedColumn" => {
                let name = req_field(obj, "name")?;
                let col_name = req_field(obj, "col_name")?;
                let formula = req_field(obj, "formula")?;
                Ok(EditorAction::SetTableCalculatedColumn {
                    name,
                    col_name,
                    formula,
                })
            }
            "DeleteTable" => {
                let name = req_field(obj, "name")?;
                let convert_to_range = req_field(obj, "convert_to_range")?;
                Ok(EditorAction::DeleteTable {
                    name,
                    convert_to_range,
                })
            }
            "SetAutoFilter" => {
                let sheet = req_field(obj, "sheet")?;
                let spec = req_field(obj, "spec")?;
                Ok(EditorAction::SetAutoFilter { sheet, spec })
            }
            "ApplyAutoFilter" => {
                let sheet = req_field(obj, "sheet")?;
                Ok(EditorAction::ApplyAutoFilter { sheet })
            }
            "ClearAutoFilter" => {
                let sheet = req_field(obj, "sheet")?;
                Ok(EditorAction::ClearAutoFilter { sheet })
            }
            "SortRange" => {
                let sheet = req_field(obj, "sheet")?;
                let sort_state = req_field(obj, "sort_state")?;
                let has_header = req_field(obj, "has_header")?;
                Ok(EditorAction::SortRange {
                    sheet,
                    sort_state,
                    has_header,
                })
            }
            "AddConditionalFormatting" => {
                let sheet = req_field(obj, "sheet")?;
                let block = req_field(obj, "block")?;
                Ok(EditorAction::AddConditionalFormatting { sheet, block })
            }
            "ClearConditionalFormatting" => {
                let sheet = req_field(obj, "sheet")?;
                Ok(EditorAction::ClearConditionalFormatting { sheet })
            }
            "SetHyperlink" => {
                let sheet = req_field(obj, "sheet")?;
                let spec = req_field(obj, "spec")?;
                Ok(EditorAction::SetHyperlink { sheet, spec })
            }
            "RemoveHyperlinksInRange" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::RemoveHyperlinksInRange { sheet, rect })
            }
            "AddDataValidation" => {
                let sheet = req_field(obj, "sheet")?;
                let rule = req_field(obj, "rule")?;
                Ok(EditorAction::AddDataValidation { sheet, rule })
            }
            "ClearDataValidationsInRange" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::ClearDataValidationsInRange { sheet, rect })
            }
            "SetCellNote" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let note = req_field(obj, "note")?;
                Ok(EditorAction::SetCellNote { sheet, addr, note })
            }
            "ReplyToCellNote" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let author = req_field(obj, "author")?;
                let reply_text = req_field(obj, "reply_text")?;
                Ok(EditorAction::ReplyToCellNote {
                    sheet,
                    addr,
                    author,
                    reply_text,
                })
            }
            "SetCellNoteResolved" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                let resolved = req_field(obj, "resolved")?;
                Ok(EditorAction::SetCellNoteResolved {
                    sheet,
                    addr,
                    resolved,
                })
            }
            "RemoveCellNote" => {
                let sheet = req_field(obj, "sheet")?;
                let addr = req_field(obj, "addr")?;
                Ok(EditorAction::RemoveCellNote { sheet, addr })
            }
            "GroupRows" => {
                let sheet = req_field(obj, "sheet")?;
                let min_row = req_field(obj, "min_row")?;
                let max_row = req_field(obj, "max_row")?;
                Ok(EditorAction::GroupRows {
                    sheet,
                    min_row,
                    max_row,
                })
            }
            "UngroupRows" => {
                let sheet = req_field(obj, "sheet")?;
                let min_row = req_field(obj, "min_row")?;
                let max_row = req_field(obj, "max_row")?;
                Ok(EditorAction::UngroupRows {
                    sheet,
                    min_row,
                    max_row,
                })
            }
            "SetRowGroupCollapsed" => {
                let sheet = req_field(obj, "sheet")?;
                let summary_row = req_field(obj, "summary_row")?;
                let collapsed = req_field(obj, "collapsed")?;
                Ok(EditorAction::SetRowGroupCollapsed {
                    sheet,
                    summary_row,
                    collapsed,
                })
            }
            "GroupCols" => {
                let sheet = req_field(obj, "sheet")?;
                let min_col = req_field(obj, "min_col")?;
                let max_col = req_field(obj, "max_col")?;
                Ok(EditorAction::GroupCols {
                    sheet,
                    min_col,
                    max_col,
                })
            }
            "UngroupCols" => {
                let sheet = req_field(obj, "sheet")?;
                let min_col = req_field(obj, "min_col")?;
                let max_col = req_field(obj, "max_col")?;
                Ok(EditorAction::UngroupCols {
                    sheet,
                    min_col,
                    max_col,
                })
            }
            "SetPrintArea" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::SetPrintArea { sheet, rect })
            }
            "InsertManualPageBreak" => {
                let sheet = req_field(obj, "sheet")?;
                let row_after = req_field(obj, "row_after")?;
                let col_after = req_field(obj, "col_after")?;
                Ok(EditorAction::InsertManualPageBreak {
                    sheet,
                    row_after,
                    col_after,
                })
            }
            "SetPageMargins" => {
                let sheet = req_field(obj, "sheet")?;
                let margins = req_field(obj, "margins")?;
                Ok(EditorAction::SetPageMargins { sheet, margins })
            }
            "SetPageSetup" => {
                let sheet = req_field(obj, "sheet")?;
                let setup = req_field(obj, "setup")?;
                Ok(EditorAction::SetPageSetup { sheet, setup })
            }
            "ProtectSheet" => {
                let sheet = req_field(obj, "sheet")?;
                let spec = req_field(obj, "spec")?;
                let password = req_field(obj, "password")?;
                Ok(EditorAction::ProtectSheet {
                    sheet,
                    spec,
                    password,
                })
            }
            "UnprotectSheet" => {
                let sheet = req_field(obj, "sheet")?;
                let password = req_field(obj, "password")?;
                Ok(EditorAction::UnprotectSheet { sheet, password })
            }
            "SetRangeProtectionFlags" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let flags = req_field(obj, "flags")?;
                Ok(EditorAction::SetRangeProtectionFlags { sheet, rect, flags })
            }
            "ProtectWorkbookStructure" => {
                let lock_structure = req_field(obj, "lock_structure")?;
                let lock_windows = req_field(obj, "lock_windows")?;
                let password = req_field(obj, "password")?;
                Ok(EditorAction::ProtectWorkbookStructure {
                    lock_structure,
                    lock_windows,
                    password,
                })
            }
            "UnprotectWorkbookStructure" => {
                let password = req_field(obj, "password")?;
                Ok(EditorAction::UnprotectWorkbookStructure { password })
            }
            "FindAll" => {
                let query = req_field(obj, "query")?;
                Ok(EditorAction::FindAll { query })
            }
            "ReplaceAll" => {
                let query = req_field(obj, "query")?;
                let replacement = req_field(obj, "replacement")?;
                let require_valid_formulas = req_field(obj, "require_valid_formulas")?;
                Ok(EditorAction::ReplaceAll {
                    query,
                    replacement,
                    require_valid_formulas,
                })
            }
            "GoToSpecial" => {
                let sheet = req_field(obj, "sheet")?;
                let scope_rect = req_field(obj, "scope_rect")?;
                let kind = req_field(obj, "kind")?;
                Ok(EditorAction::GoToSpecial {
                    sheet,
                    scope_rect,
                    kind,
                })
            }
            "RemoveDuplicates" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let has_header = req_field(obj, "has_header")?;
                let key_cols = req_field(obj, "key_cols")?;
                Ok(EditorAction::RemoveDuplicates {
                    sheet,
                    rect,
                    has_header,
                    key_cols,
                })
            }
            "TrimAndCleanRange" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                Ok(EditorAction::TrimAndCleanRange { sheet, rect })
            }
            "ChangeTextCaseRange" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let mode = req_field(obj, "mode")?;
                Ok(EditorAction::ChangeTextCaseRange { sheet, rect, mode })
            }
            "TextToColumns" => {
                let sheet = req_field(obj, "sheet")?;
                let source_col_rect = req_field(obj, "source_col_rect")?;
                let dest_top_left = req_field(obj, "dest_top_left")?;
                let spec = req_field(obj, "spec")?;
                Ok(EditorAction::TextToColumns {
                    sheet,
                    source_col_rect,
                    dest_top_left,
                    spec,
                })
            }
            "FlashFillColumn" => {
                let sheet = req_field(obj, "sheet")?;
                let source_col = req_field(obj, "source_col")?;
                let target_col = req_field(obj, "target_col")?;
                let min_row = req_field(obj, "min_row")?;
                let max_row = req_field(obj, "max_row")?;
                Ok(EditorAction::FlashFillColumn {
                    sheet,
                    source_col,
                    target_col,
                    min_row,
                    max_row,
                })
            }
            "GoalSeek" => {
                let target_sheet = req_field(obj, "target_sheet")?;
                let target_addr = req_field(obj, "target_addr")?;
                let desired_value = req_field(obj, "desired_value")?;
                let changing_sheet = req_field(obj, "changing_sheet")?;
                let changing_addr = req_field(obj, "changing_addr")?;
                let options = req_field(obj, "options")?;
                Ok(EditorAction::GoalSeek {
                    target_sheet,
                    target_addr,
                    desired_value,
                    changing_sheet,
                    changing_addr,
                    options,
                })
            }
            "MaterializeDataTable2D" => {
                let sheet = req_field(obj, "sheet")?;
                let table_rect = req_field(obj, "table_rect")?;
                let row_header_input = req_field(obj, "row_header_input")?;
                let col_side_input = req_field(obj, "col_side_input")?;
                Ok(EditorAction::MaterializeDataTable2D {
                    sheet,
                    table_rect,
                    row_header_input,
                    col_side_input,
                })
            }
            "UpsertScenario" => {
                let spec = req_field(obj, "spec")?;
                Ok(EditorAction::UpsertScenario { spec })
            }
            "ApplyScenario" => {
                let name = req_field(obj, "name")?;
                Ok(EditorAction::ApplyScenario { name })
            }
            "SolveLinearModel" => {
                let model = req_field(obj, "model")?;
                Ok(EditorAction::SolveLinearModel { model })
            }
            "MaterializePivotTable" => {
                let spec = req_field(obj, "spec")?;
                Ok(EditorAction::MaterializePivotTable { spec })
            }
            "AddSparklineGroup" => {
                let sheet = req_field(obj, "sheet")?;
                let group = req_field(obj, "group")?;
                Ok(EditorAction::AddSparklineGroup { sheet, group })
            }
            "ExecuteEtlPipeline" => {
                let source_sheet = req_field(obj, "source_sheet")?;
                let source_rect = req_field(obj, "source_rect")?;
                let steps = req_field(obj, "steps")?;
                let target_sheet = req_field(obj, "target_sheet")?;
                let target_top_left = req_field(obj, "target_top_left")?;
                Ok(EditorAction::ExecuteEtlPipeline {
                    source_sheet,
                    source_rect,
                    steps,
                    target_sheet,
                    target_top_left,
                })
            }
            "ConsolidateRanges" => {
                let sources = req_field(obj, "sources")?;
                let dest_sheet = req_field(obj, "dest_sheet")?;
                let dest_top_left = req_field(obj, "dest_top_left")?;
                let options = req_field(obj, "options")?;
                Ok(EditorAction::ConsolidateRanges {
                    sources,
                    dest_sheet,
                    dest_top_left,
                    options,
                })
            }
            "InsertAutomaticSubtotals" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let has_headers = req_field(obj, "has_headers")?;
                let spec = req_field(obj, "spec")?;
                Ok(EditorAction::InsertAutomaticSubtotals {
                    sheet,
                    rect,
                    has_headers,
                    spec,
                })
            }
            "SanitizeSensitiveData" => {
                let policy = req_field(obj, "policy")?;
                Ok(EditorAction::SanitizeSensitiveData { policy })
            }
            "QuickStats" => {
                let sheet = req_field(obj, "sheet")?;
                let rect = req_field(obj, "rect")?;
                let visible_only = req_field(obj, "visible_only")?;
                Ok(EditorAction::QuickStats {
                    sheet,
                    rect,
                    visible_only,
                })
            }
            "AuditWorkbookHealth" => Ok(EditorAction::AuditWorkbookHealth),
            "ApplyCollabOp" => {
                let op = req_field(obj, "op")?;
                Ok(EditorAction::ApplyCollabOp { op })
            }
            "SetDateSystem" => {
                let date_system = req_field(obj, "date_system")?;
                Ok(EditorAction::SetDateSystem { date_system })
            }
            "SetLocale" => {
                let locale = req_field(obj, "locale")?;
                Ok(EditorAction::SetLocale { locale })
            }
            "SetCalcPr" => {
                let calc_pr = req_field(obj, "calc_pr")?;
                Ok(EditorAction::SetCalcPr { calc_pr })
            }
            "RecalculateAll" => Ok(EditorAction::RecalculateAll),
            "Undo" => Ok(EditorAction::Undo),
            "Redo" => Ok(EditorAction::Redo),
            other => Err(format!("unknown EditorAction variant '{}'", other)),
        }
    }
}

pub fn encode_editor_action_json(action: &EditorAction) -> String {
    action.to_json().to_compact_string()
}

pub fn decode_editor_action_json(json: &str) -> Result<EditorAction, EngineError> {
    let val = JsonValue::parse(json).map_err(EngineError::InvalidActionPayload)?;
    EditorAction::from_json(&val).map_err(EngineError::InvalidActionPayload)
}

pub fn encode_action_batch_json(actions: &[EditorAction]) -> String {
    actions.to_vec().to_json().to_compact_string()
}

pub fn decode_action_batch_json(json: &str) -> Result<Vec<EditorAction>, EngineError> {
    let val = JsonValue::parse(json).map_err(EngineError::InvalidActionPayload)?;
    Vec::<EditorAction>::from_json(&val).map_err(EngineError::InvalidActionPayload)
}

// --- Lossless 15-field EditorMetadata JSON package codec (`xl/xlsx6Metadata.json`) ---

pub const XLSX6_METADATA_PART_PATH: &str = "xl/xlsx6Metadata.json";

pub fn is_editor_metadata_empty(meta: &EditorMetadata) -> bool {
    meta.custom_named_styles.is_empty()
        && meta.sheet_outlines.is_empty()
        && meta.print_layouts.is_empty()
        && meta.row_default_styles.is_empty()
        && meta.col_default_styles.is_empty()
        && meta.data_validations.is_empty()
        && meta.cell_notes.is_empty()
        && meta.sheet_protections.is_empty()
        && meta.cell_protection_flags.is_empty()
        && !meta.workbook_protection.lock_structure
        && !meta.workbook_protection.lock_windows
        && meta.workbook_protection.legacy_password_hash.is_none()
        && meta.scenarios.is_empty()
        && meta.pivot_tables.is_empty()
        && meta.pivot_slicers.is_empty()
        && meta.sparkline_groups.is_empty()
        && meta.charts.is_empty()
}

pub fn encode_editor_metadata_json(
    meta: &EditorMetadata,
    styles: &StyleRegistry,
) -> Option<String> {
    if is_editor_metadata_empty(meta) {
        return None;
    }
    let mut row_styles: Vec<((SheetId, u32), Style)> = meta
        .row_default_styles
        .iter()
        .map(|(&k, &sid)| (k, styles.resolve_style(sid).unwrap_or_default()))
        .collect();
    row_styles.sort_by_key(|((s, r), _)| (s.0, *r));

    let mut col_styles: Vec<((SheetId, u16), Style)> = meta
        .col_default_styles
        .iter()
        .map(|(&k, &sid)| (k, styles.resolve_style(sid).unwrap_or_default()))
        .collect();
    col_styles.sort_by_key(|((s, c), _)| (s.0, *c));

    let notes_vec: Vec<((SheetId, CellAddr), CellNote)> = meta
        .cell_notes
        .iter()
        .map(|(&k, v)| (k, v.clone()))
        .collect();
    let pflags_vec: Vec<((SheetId, CellAddr), CellProtectionFlags)> = meta
        .cell_protection_flags
        .iter()
        .map(|(&k, &v)| (k, v))
        .collect();

    let mut m = BTreeMap::new();
    m.insert("version".to_owned(), 1u32.to_json());
    m.insert(
        "custom_named_styles".to_owned(),
        meta.custom_named_styles.to_json(),
    );
    m.insert("sheet_outlines".to_owned(), meta.sheet_outlines.to_json());
    m.insert("print_layouts".to_owned(), meta.print_layouts.to_json());
    m.insert("row_default_styles".to_owned(), row_styles.to_json());
    m.insert("col_default_styles".to_owned(), col_styles.to_json());
    m.insert(
        "data_validations".to_owned(),
        meta.data_validations.to_json(),
    );
    m.insert("cell_notes".to_owned(), notes_vec.to_json());
    m.insert(
        "sheet_protections".to_owned(),
        meta.sheet_protections.to_json(),
    );
    m.insert("cell_protection_flags".to_owned(), pflags_vec.to_json());
    m.insert(
        "workbook_protection".to_owned(),
        meta.workbook_protection.to_json(),
    );
    m.insert("scenarios".to_owned(), meta.scenarios.to_json());
    m.insert("pivot_tables".to_owned(), meta.pivot_tables.to_json());
    m.insert("pivot_slicers".to_owned(), meta.pivot_slicers.to_json());
    m.insert(
        "sparkline_groups".to_owned(),
        meta.sparkline_groups.to_json(),
    );
    m.insert("charts".to_owned(), meta.charts.to_json());

    Some(JsonValue::Object(m).to_compact_string())
}

pub fn decode_editor_metadata_json(
    json: &str,
    styles: &mut StyleRegistry,
) -> Result<EditorMetadata, String> {
    let val = JsonValue::parse(json)?;
    let obj = val.as_obj()?;

    let row_styles: Vec<((SheetId, u32), Style)> = req_field(obj, "row_default_styles")?;
    let mut row_default_styles = std::collections::HashMap::with_capacity(row_styles.len());
    for (k, st) in row_styles {
        let sid = styles.intern_style(&st);
        row_default_styles.insert(k, sid);
    }

    let col_styles: Vec<((SheetId, u16), Style)> = req_field(obj, "col_default_styles")?;
    let mut col_default_styles = std::collections::HashMap::with_capacity(col_styles.len());
    for (k, st) in col_styles {
        let sid = styles.intern_style(&st);
        col_default_styles.insert(k, sid);
    }

    let notes_vec: Vec<((SheetId, CellAddr), CellNote)> = req_field(obj, "cell_notes")?;
    let mut cell_notes = BTreeMap::new();
    for (k, n) in notes_vec {
        cell_notes.insert(k, n);
    }

    let pflags_vec: Vec<((SheetId, CellAddr), CellProtectionFlags)> =
        req_field(obj, "cell_protection_flags")?;
    let mut cell_protection_flags = BTreeMap::new();
    for (k, pf) in pflags_vec {
        cell_protection_flags.insert(k, pf);
    }

    Ok(EditorMetadata {
        custom_named_styles: req_field(obj, "custom_named_styles")?,
        sheet_outlines: req_field(obj, "sheet_outlines")?,
        print_layouts: req_field(obj, "print_layouts")?,
        row_default_styles,
        col_default_styles,
        data_validations: req_field(obj, "data_validations")?,
        cell_notes,
        sheet_protections: req_field(obj, "sheet_protections")?,
        cell_protection_flags,
        workbook_protection: req_field(obj, "workbook_protection")?,
        scenarios: req_field(obj, "scenarios")?,
        pivot_tables: req_field(obj, "pivot_tables")?,
        pivot_slicers: req_field(obj, "pivot_slicers")?,
        sparkline_groups: req_field(obj, "sparkline_groups")?,
        charts: req_field(obj, "charts")?,
    })
}
