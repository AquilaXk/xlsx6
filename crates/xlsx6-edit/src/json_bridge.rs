#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;

use xlsx6_grid::{CellAddr, SheetId, Style, StyleRegistry};

use crate::editor_meta::EditorMetadata;
use crate::{CellNote, CellProtectionFlags, EditorAction, EngineError};

/// Maximum nesting depth permitted by the built-in Fail-Closed JSON parser.
pub const MAX_JSON_DEPTH: usize = 64;
/// Maximum payload size in bytes permitted by the built-in Fail-Closed JSON parser.
pub const MAX_JSON_BYTES: usize = 32 * 1024 * 1024;

/// Typed error returned by JSON parsing and [`JsonCodec`] decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JsonError(pub String);

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for JsonError {}

impl From<String> for JsonError {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for JsonError {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl From<JsonError> for String {
    fn from(e: JsonError) -> Self {
        e.0
    }
}

/// Owned zero-dependency JSON DOM value used by the wire protocol and metadata codecs.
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
    /// Extracts the underlying object map or returns a `JsonError`.
    pub fn as_obj(&self) -> Result<&BTreeMap<String, JsonValue>, JsonError> {
        match self {
            JsonValue::Object(m) => Ok(m),
            _ => Err(JsonError("expected JSON object".to_owned())),
        }
    }

    /// Extracts the underlying JSON array slice or returns a `JsonError`.
    pub fn as_arr(&self) -> Result<&[JsonValue], JsonError> {
        match self {
            JsonValue::Array(a) => Ok(a),
            _ => Err(JsonError("expected JSON array".to_owned())),
        }
    }

    /// Extracts the underlying string slice or returns a `JsonError`.
    pub fn as_str(&self) -> Result<&str, JsonError> {
        match self {
            JsonValue::Str(s) => Ok(s.as_str()),
            _ => Err(JsonError("expected JSON string".to_owned())),
        }
    }

    /// Extracts the underlying boolean value or returns a `JsonError`.
    pub fn as_bool(&self) -> Result<bool, JsonError> {
        match self {
            JsonValue::Bool(b) => Ok(*b),
            _ => Err(JsonError("expected JSON boolean".to_owned())),
        }
    }

    /// Serializes this `JsonValue` into a compact single-line JSON string.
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

    /// Parses a JSON string into a `JsonValue`, enforcing `MAX_JSON_BYTES` and `MAX_JSON_DEPTH`.
    pub fn parse(input: &str) -> Result<Self, JsonError> {
        if input.len() > MAX_JSON_BYTES {
            return Err(JsonError(
                "JSON payload exceeds maximum size limit".to_owned(),
            ));
        }
        let bytes = input.as_bytes();
        let (val, end_pos) = parse_value(bytes, 0, 0).map_err(JsonError)?;
        let trailing = skip_ws(bytes, end_pos);
        if trailing != bytes.len() {
            return Err(JsonError(
                "unexpected trailing characters after JSON value".to_owned(),
            ));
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

/// Trait for types that serialize to and deserialize from `JsonValue`.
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
    Ok(obj
        .get(key)
        .ok_or_else(|| format!("missing JSON string field '{}'", key))?
        .as_str()?)
}

impl JsonCodec for bool {
    fn to_json(&self) -> JsonValue {
        JsonValue::Bool(*self)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(v.as_bool()?)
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

mod action_decode;
mod action_encode;
mod domain_codecs;
mod etl_collab_codecs;
mod struct_codecs;

impl JsonCodec for EditorAction {
    fn to_json(&self) -> JsonValue {
        action_encode::encode_editor_action(self)
    }

    fn from_json(v: &JsonValue) -> Result<Self, String> {
        action_decode::decode_editor_action(v)
    }
}

/// Encodes a single `EditorAction` into a compact JSON string.
pub fn encode_editor_action_json(action: &EditorAction) -> String {
    action.to_json().to_compact_string()
}

/// Decodes a JSON string into a single `EditorAction`.
pub fn decode_editor_action_json(json: &str) -> Result<EditorAction, EngineError> {
    let val = JsonValue::parse(json).map_err(|e| EngineError::InvalidActionPayload(e.0))?;
    EditorAction::from_json(&val).map_err(EngineError::InvalidActionPayload)
}

/// Encodes a slice of `EditorAction` items into a compact JSON array string.
pub fn encode_action_batch_json(actions: &[EditorAction]) -> String {
    actions.to_vec().to_json().to_compact_string()
}

/// Decodes a JSON array string into a `Vec<EditorAction>`.
pub fn decode_action_batch_json(json: &str) -> Result<Vec<EditorAction>, EngineError> {
    let val = JsonValue::parse(json).map_err(|e| EngineError::InvalidActionPayload(e.0))?;
    Vec::<EditorAction>::from_json(&val).map_err(EngineError::InvalidActionPayload)
}

// --- Lossless 15-field EditorMetadata JSON package codec (`xl/xlsx6Metadata.json`) ---

/// OPC part path used to persist extended `xlsx6` editor metadata inside `.xlsx` packages.
pub const XLSX6_METADATA_PART_PATH: &str = "xl/xlsx6Metadata.json";

/// Returns `true` if `meta` has no custom styles, outlines, print layouts, or other extended metadata.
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
        && meta.ignored_errors.is_empty()
        && meta.watch_entries.is_empty()
        && meta.data_tables.is_empty()
}

/// Encodes non-empty `EditorMetadata` into a compact JSON string, returning `None` when empty.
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

/// Decodes an `EditorMetadata` JSON payload, interning referenced styles into `styles`.
pub fn decode_editor_metadata_json(
    json: &str,
    styles: &mut StyleRegistry,
) -> Result<EditorMetadata, JsonError> {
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
        ignored_errors: BTreeMap::new(),
        watch_entries: Vec::new(),
        data_tables: BTreeMap::new(),
    })
}
