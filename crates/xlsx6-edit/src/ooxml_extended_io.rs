use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

use xlsx6_grid::{
    argb_to_rgb_hex, format_cell_value_with_width, parse_formatted_input, BorderKind, CellAddr,
    CellIsOperator, CellRect, CellValue, FillSpec, HAlign, ParsedInputKind, Sqref, StoredCell,
    VAlign,
};

use crate::{
    CellNote, DataValidationKind, DataValidationRule, EngineError, IntoSheetSelector,
    SheetProtectionSpec, ValidationErrorStyle, WorkbookEngine, WorkbookProtectionSpec,
};

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_xml_attr(s: &str) -> String {
    escape_html(s)
}

fn unescape_xml_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn extract_xml_attr(tag: &str, attr_name: &str) -> Option<String> {
    let needle_dq = format!("{}=\"", attr_name);
    if let Some(pos) = tag.find(&needle_dq) {
        let rest = &tag[pos + needle_dq.len()..];
        if let Some(end_q) = rest.find('"') {
            return Some(unescape_xml_entities(&rest[..end_q]));
        }
    }
    let needle_sq = format!("{}='", attr_name);
    if let Some(pos) = tag.find(&needle_sq) {
        let rest = &tag[pos + needle_sq.len()..];
        if let Some(end_q) = rest.find('\'') {
            return Some(unescape_xml_entities(&rest[..end_q]));
        }
    }
    None
}

fn extract_inner_tag_text(xml: &str, tag_name: &str) -> Option<String> {
    let open = format!("<{}>", tag_name);
    let close = format!("</{}>", tag_name);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(unescape_xml_entities(&xml[start..end]))
}

/// Serializes worksheet data-validation rules into an OOXML `<dataValidations>` XML fragment.
pub fn serialize_data_validations_xml(rules: &[DataValidationRule]) -> String {
    if rules.is_empty() {
        return String::new();
    }
    let mut out = format!("<dataValidations count=\"{}\">", rules.len());
    for rl in rules {
        let sq = rl
            .sqref
            .0
            .iter()
            .map(|r| {
                if r.min_row == r.max_row && r.min_col == r.max_col {
                    CellAddr {
                        row: r.min_row,
                        col: r.min_col,
                    }
                    .to_a1()
                } else {
                    r.to_a1_range()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        let type_attr = match rl.kind {
            DataValidationKind::Any => None,
            DataValidationKind::Whole => Some("whole"),
            DataValidationKind::Decimal => Some("decimal"),
            DataValidationKind::List => Some("list"),
            DataValidationKind::Date => Some("date"),
            DataValidationKind::Time => Some("time"),
            DataValidationKind::TextLength => Some("textLength"),
            DataValidationKind::Custom => Some("custom"),
        };
        let op_attr = match rl.operator {
            CellIsOperator::Between => "between",
            CellIsOperator::NotBetween => "notBetween",
            CellIsOperator::Equal => "equal",
            CellIsOperator::NotEqual => "notEqual",
            CellIsOperator::GreaterThan => "greaterThan",
            CellIsOperator::LessThan => "lessThan",
            CellIsOperator::GreaterThanOrEqual => "greaterThanOrEqual",
            CellIsOperator::LessThanOrEqual => "lessThanOrEqual",
        };
        let style_attr = match rl.error_style {
            ValidationErrorStyle::Stop => "stop",
            ValidationErrorStyle::Warning => "warning",
            ValidationErrorStyle::Information => "information",
        };

        out.push_str("<dataValidation");
        if let Some(tp) = type_attr {
            let _ = write!(out, " type=\"{}\"", tp);
        }
        if !matches!(
            rl.kind,
            DataValidationKind::Any | DataValidationKind::List | DataValidationKind::Custom
        ) && rl.operator != CellIsOperator::Between
        {
            let _ = write!(out, " operator=\"{}\"", op_attr);
        }
        if rl.error_style != ValidationErrorStyle::Stop {
            let _ = write!(out, " errorStyle=\"{}\"", style_attr);
        }
        if rl.allow_blank {
            out.push_str(" allowBlank=\"1\"");
        }
        if rl.kind == DataValidationKind::List && !rl.show_dropdown {
            out.push_str(" showDropDown=\"1\"");
        }
        if rl.show_input_message {
            out.push_str(" showInputMessage=\"1\"");
        }
        if rl.show_error_message {
            out.push_str(" showErrorMessage=\"1\"");
        }
        if let Some(ref pt) = rl.prompt_title {
            let _ = write!(out, " promptTitle=\"{}\"", escape_xml_attr(pt));
        }
        if let Some(ref pb) = rl.prompt_body {
            let _ = write!(out, " prompt=\"{}\"", escape_xml_attr(pb));
        }
        if let Some(ref et) = rl.error_title {
            let _ = write!(out, " errorTitle=\"{}\"", escape_xml_attr(et));
        }
        if let Some(ref eb) = rl.error_body {
            let _ = write!(out, " error=\"{}\"", escape_xml_attr(eb));
        }
        let _ = write!(out, " sqref=\"{}\"", escape_xml_attr(&sq));

        if rl.formula1.is_none() && rl.formula2.is_none() {
            out.push_str("/>");
        } else {
            out.push('>');
            if let Some(ref f1) = rl.formula1 {
                let _ = write!(out, "<formula1>{}</formula1>", escape_html(f1));
            }
            if let Some(ref f2) = rl.formula2 {
                let _ = write!(out, "<formula2>{}</formula2>", escape_html(f2));
            }
            out.push_str("</dataValidation>");
        }
    }
    out.push_str("</dataValidations>");
    out
}

/// Parses OOXML `<dataValidations>` XML into a vector of `DataValidationRule` definitions.
pub fn parse_data_validations_xml(xml: &str) -> Vec<DataValidationRule> {
    let mut rules = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel_start) = xml[cursor..].find("<dataValidation") {
        let start = cursor + rel_start;
        let after_name = xml[start..].chars().nth("<dataValidation".len());
        if after_name == Some('s') {
            cursor = start + "<dataValidations".len();
            continue;
        }
        let tag_end_rel = match xml[start..].find('>') {
            Some(e) => e,
            None => break,
        };
        let open_tag = &xml[start..=start + tag_end_rel];
        let self_closing = open_tag.ends_with("/>");

        let (inner, next_cursor) = if self_closing {
            ("", start + tag_end_rel + 1)
        } else {
            match xml[start + tag_end_rel + 1..].find("</dataValidation>") {
                Some(close_rel) => {
                    let body_start = start + tag_end_rel + 1;
                    let body_end = body_start + close_rel;
                    (
                        &xml[body_start..body_end],
                        body_end + "</dataValidation>".len(),
                    )
                }
                None => break,
            }
        };
        cursor = next_cursor;

        let sq_raw = match extract_xml_attr(open_tag, "sqref") {
            Some(s) => s,
            None => continue,
        };
        let mut rects = Vec::new();
        for tok in sq_raw.split_whitespace() {
            if tok.contains(':') {
                if let Ok(r) = CellRect::from_a1_range(tok) {
                    rects.push(r);
                }
            } else if let Ok(a) = CellAddr::from_a1(tok) {
                rects.push(CellRect::single(a));
            }
        }
        if rects.is_empty() {
            continue;
        }

        let kind = match extract_xml_attr(open_tag, "type").as_deref() {
            Some("whole") => DataValidationKind::Whole,
            Some("decimal") => DataValidationKind::Decimal,
            Some("list") => DataValidationKind::List,
            Some("date") => DataValidationKind::Date,
            Some("time") => DataValidationKind::Time,
            Some("textLength") => DataValidationKind::TextLength,
            Some("custom") => DataValidationKind::Custom,
            _ => DataValidationKind::Any,
        };
        let operator = match extract_xml_attr(open_tag, "operator").as_deref() {
            Some("notBetween") => CellIsOperator::NotBetween,
            Some("equal") => CellIsOperator::Equal,
            Some("notEqual") => CellIsOperator::NotEqual,
            Some("greaterThan") => CellIsOperator::GreaterThan,
            Some("lessThan") => CellIsOperator::LessThan,
            Some("greaterThanOrEqual") => CellIsOperator::GreaterThanOrEqual,
            Some("lessThanOrEqual") => CellIsOperator::LessThanOrEqual,
            _ => CellIsOperator::Between,
        };
        let error_style = match extract_xml_attr(open_tag, "errorStyle").as_deref() {
            Some("warning") => ValidationErrorStyle::Warning,
            Some("information") => ValidationErrorStyle::Information,
            _ => ValidationErrorStyle::Stop,
        };

        let flag_true = |attr: &str, default_val: bool| -> bool {
            match extract_xml_attr(open_tag, attr).as_deref() {
                Some("1") | Some("true") => true,
                Some("0") | Some("false") => false,
                _ => default_val,
            }
        };

        let hide_dd = flag_true("showDropDown", false);
        rules.push(DataValidationRule {
            sqref: Sqref(rects),
            kind,
            operator,
            formula1: extract_inner_tag_text(inner, "formula1"),
            formula2: extract_inner_tag_text(inner, "formula2"),
            allow_blank: flag_true("allowBlank", false),
            show_dropdown: !hide_dd,
            show_input_message: flag_true("showInputMessage", false),
            show_error_message: flag_true("showErrorMessage", false),
            error_style,
            prompt_title: extract_xml_attr(open_tag, "promptTitle"),
            prompt_body: extract_xml_attr(open_tag, "prompt"),
            error_title: extract_xml_attr(open_tag, "errorTitle"),
            error_body: extract_xml_attr(open_tag, "error"),
        });
    }
    rules
}

/// Serializes a `SheetProtectionSpec` into an OOXML `<sheetProtection .../>` XML element.
pub fn serialize_sheet_protection_xml(spec: &SheetProtectionSpec) -> String {
    if !spec.enabled {
        return String::new();
    }
    let mut out = String::from("<sheetProtection sheet=\"1\"");
    if let Some(h) = spec.legacy_password_hash {
        let _ = write!(out, " password=\"{:04X}\"", h);
    }
    let b = |flag: bool| if flag { "1" } else { "0" };
    let _ = write!(out, " objects=\"{}\"", b(spec.objects));
    let _ = write!(out, " scenarios=\"{}\"", b(spec.scenarios));
    let _ = write!(out, " formatCells=\"{}\"", b(!spec.format_cells));
    let _ = write!(out, " formatColumns=\"{}\"", b(!spec.format_columns));
    let _ = write!(out, " formatRows=\"{}\"", b(!spec.format_rows));
    let _ = write!(out, " insertColumns=\"{}\"", b(!spec.insert_columns));
    let _ = write!(out, " insertRows=\"{}\"", b(!spec.insert_rows));
    let _ = write!(out, " insertHyperlinks=\"{}\"", b(!spec.insert_hyperlinks));
    let _ = write!(out, " deleteColumns=\"{}\"", b(!spec.delete_columns));
    let _ = write!(out, " deleteRows=\"{}\"", b(!spec.delete_rows));
    let _ = write!(
        out,
        " selectLockedCells=\"{}\"",
        b(!spec.select_locked_cells)
    );
    let _ = write!(out, " sort=\"{}\"", b(!spec.sort));
    let _ = write!(out, " autoFilter=\"{}\"", b(!spec.auto_filter));
    let _ = write!(out, " pivotTables=\"{}\"", b(!spec.pivot_tables));
    let _ = write!(
        out,
        " selectUnlockedCells=\"{}\"",
        b(!spec.select_unlocked_cells)
    );
    out.push_str("/>");
    out
}

/// Parses an OOXML `<sheetProtection>` element into a `SheetProtectionSpec`, if present.
pub fn parse_sheet_protection_xml(xml: &str) -> Option<SheetProtectionSpec> {
    let start = xml.find("<sheetProtection")?;
    let end = xml[start..].find('>')? + start;
    let tag = &xml[start..=end];

    let is_one = |attr: &str, def: bool| -> bool {
        match extract_xml_attr(tag, attr).as_deref() {
            Some("1") | Some("true") => true,
            Some("0") | Some("false") => false,
            _ => def,
        }
    };
    if !is_one("sheet", false) {
        return None;
    }
    let pw_hash =
        extract_xml_attr(tag, "password").and_then(|hex| u16::from_str_radix(hex.trim(), 16).ok());

    Some(SheetProtectionSpec {
        enabled: true,
        legacy_password_hash: pw_hash,
        agile_sha256_salt: None,
        agile_sha256_spin_count: 100_000,
        agile_sha256_digest: None,
        objects: is_one("objects", false),
        scenarios: is_one("scenarios", false),
        format_cells: !is_one("formatCells", true),
        format_columns: !is_one("formatColumns", true),
        format_rows: !is_one("formatRows", true),
        insert_columns: !is_one("insertColumns", true),
        insert_rows: !is_one("insertRows", true),
        insert_hyperlinks: !is_one("insertHyperlinks", true),
        delete_columns: !is_one("deleteColumns", true),
        delete_rows: !is_one("deleteRows", true),
        select_locked_cells: !is_one("selectLockedCells", false),
        sort: !is_one("sort", true),
        auto_filter: !is_one("autoFilter", true),
        pivot_tables: !is_one("pivotTables", true),
        select_unlocked_cells: !is_one("selectUnlockedCells", false),
        allow_edit_ranges: Vec::new(),
    })
}

/// Serializes a `WorkbookProtectionSpec` into an OOXML `<workbookProtection .../>` XML element.
pub fn serialize_workbook_protection_xml(spec: &WorkbookProtectionSpec) -> String {
    if !spec.lock_structure && !spec.lock_windows && spec.legacy_password_hash.is_none() {
        return String::new();
    }
    let mut out = String::from("<workbookProtection");
    if spec.lock_structure {
        out.push_str(" lockStructure=\"1\"");
    }
    if spec.lock_windows {
        out.push_str(" lockWindows=\"1\"");
    }
    if let Some(h) = spec.legacy_password_hash {
        let _ = write!(out, " workbookPassword=\"{:04X}\"", h);
    }
    out.push_str("/>");
    out
}

/// Parses an OOXML `<workbookProtection>` element into a `WorkbookProtectionSpec`, if present.
pub fn parse_workbook_protection_xml(xml: &str) -> Option<WorkbookProtectionSpec> {
    let start = xml.find("<workbookProtection")?;
    let end = xml[start..].find('>')? + start;
    let tag = &xml[start..=end];

    let is_one = |attr: &str| -> bool {
        matches!(
            extract_xml_attr(tag, attr).as_deref(),
            Some("1") | Some("true")
        )
    };
    let pw = extract_xml_attr(tag, "workbookPassword")
        .and_then(|h| u16::from_str_radix(h.trim(), 16).ok());

    Some(WorkbookProtectionSpec {
        lock_structure: is_one("lockStructure"),
        lock_windows: is_one("lockWindows"),
        legacy_password_hash: pw,
    })
}

/// Serializes worksheet cell notes into a legacy OOXML `xl/comments*.xml` document.
pub fn serialize_legacy_comments_xml(notes: &[(CellAddr, &CellNote)]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let mut authors: Vec<String> = Vec::new();
    for (_, note) in notes {
        if !authors.iter().any(|a| a == &note.author) {
            authors.push(note.author.clone());
        }
    }
    if authors.is_empty() {
        authors.push("Author".to_owned());
    }

    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><comments xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><authors>",
    );
    for a in &authors {
        let _ = write!(out, "<author>{}</author>", escape_html(a));
    }
    out.push_str("</authors><commentList>");
    for (addr, note) in notes {
        let author_id = authors.iter().position(|a| a == &note.author).unwrap_or(0);
        let _ = write!(out,
            "<comment ref=\"{}\" authorId=\"{}\"><text><r><t xml:space=\"preserve\">{}</t></r></text></comment>",
            addr.to_a1(),
            author_id,
            escape_html(&note.text)
        );
    }
    out.push_str("</commentList></comments>");
    out
}

/// Parses a legacy OOXML `xl/comments*.xml` document into `(CellAddr, CellNote)` pairs.
pub fn parse_legacy_comments_xml(xml: &str) -> Vec<(CellAddr, CellNote)> {
    let mut authors = Vec::new();
    let mut a_cur = 0usize;
    while let Some(rel) = xml[a_cur..].find("<author>") {
        let st = a_cur + rel + "<author>".len();
        if let Some(end_rel) = xml[st..].find("</author>") {
            authors.push(unescape_xml_entities(&xml[st..st + end_rel]));
            a_cur = st + end_rel + "</author>".len();
        } else {
            break;
        }
    }

    let mut out = Vec::new();
    let mut c_cur = 0usize;
    while let Some(rel) = xml[c_cur..].find("<comment ") {
        let st = c_cur + rel;
        let tag_end = match xml[st..].find('>') {
            Some(e) => st + e,
            None => break,
        };
        let open_tag = &xml[st..=tag_end];
        let close_pos = match xml[tag_end + 1..].find("</comment>") {
            Some(ce) => tag_end + 1 + ce,
            None => break,
        };
        let body = &xml[tag_end + 1..close_pos];
        c_cur = close_pos + "</comment>".len();

        let addr = match extract_xml_attr(open_tag, "ref").and_then(|r| CellAddr::from_a1(&r).ok())
        {
            Some(a) => a,
            None => continue,
        };
        let aid = extract_xml_attr(open_tag, "authorId")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let author = authors
            .get(aid)
            .cloned()
            .unwrap_or_else(|| "Author".to_owned());

        let mut text_acc = String::new();
        let mut t_cur = 0usize;
        while let Some(t_rel) = body[t_cur..].find("<t") {
            let tst = t_cur + t_rel;
            let after_t = body[tst..].chars().nth(2);
            if after_t != Some('>') && after_t != Some(' ') {
                t_cur = tst + 2;
                continue;
            }
            if let Some(gt) = body[tst..].find('>') {
                let content_start = tst + gt + 1;
                if let Some(end_t) = body[content_start..].find("</t>") {
                    text_acc.push_str(&unescape_xml_entities(
                        &body[content_start..content_start + end_t],
                    ));
                    t_cur = content_start + end_t + 4;
                    continue;
                }
            }
            break;
        }

        out.push((addr, CellNote::plain(author, text_acc)));
    }
    out
}

/// Scalar JSON value parsed by `parse_json_array_of_records`.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonScalar {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
}

fn escape_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn skip_json_ws(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

fn parse_json_string_token(chars: &[char], mut i: usize) -> Result<(String, usize), String> {
    if i >= chars.len() || chars[i] != '"' {
        return Err("expected '\"' starting JSON string".to_owned());
    }
    i += 1;
    let mut out = String::new();
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            return Ok((out, i + 1));
        }
        if ch == '\\' {
            i += 1;
            if i >= chars.len() {
                return Err("unterminated escape in JSON string".to_owned());
            }
            match chars[i] {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000C}'),
                'u' => {
                    if i + 4 >= chars.len() {
                        return Err("truncated \\uXXXX escape in JSON string".to_owned());
                    }
                    let hex: String = chars[i + 1..=i + 4].iter().collect();
                    let cp = u32::from_str_radix(&hex, 16)
                        .map_err(|_| format!("invalid hex escape \\u{}", hex))?;
                    if let Some(decoded) = char::from_u32(cp) {
                        out.push(decoded);
                    }
                    i += 4;
                }
                other => out.push(other),
            }
            i += 1;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    Err("unterminated JSON string".to_owned())
}

fn parse_json_scalar_token(chars: &[char], mut i: usize) -> Result<(JsonScalar, usize), String> {
    i = skip_json_ws(chars, i);
    if i >= chars.len() {
        return Err("unexpected end of JSON input".to_owned());
    }
    let ch = chars[i];
    if ch == '"' {
        let (s, next) = parse_json_string_token(chars, i)?;
        return Ok((JsonScalar::String(s), next));
    }
    if chars[i..].starts_with(&['t', 'r', 'u', 'e']) {
        return Ok((JsonScalar::Bool(true), i + 4));
    }
    if chars[i..].starts_with(&['f', 'a', 'l', 's', 'e']) {
        return Ok((JsonScalar::Bool(false), i + 5));
    }
    if chars[i..].starts_with(&['n', 'u', 'l', 'l']) {
        return Ok((JsonScalar::Null, i + 4));
    }
    let start = i;
    while i < chars.len()
        && (chars[i].is_ascii_digit() || matches!(chars[i], '-' | '+' | '.' | 'e' | 'E'))
    {
        i += 1;
    }
    if i == start {
        return Err(format!("unexpected JSON token starting with '{}'", ch));
    }
    let num_s: String = chars[start..i].iter().collect();
    let v: f64 = num_s
        .parse()
        .map_err(|_| format!("invalid JSON number '{}'", num_s))?;
    Ok((JsonScalar::Number(v), i))
}

/// Parses a JSON array of flat objects into ordered `(key, JsonScalar)` field lists per record.
pub fn parse_json_array_of_records(
    input: &str,
) -> Result<Vec<Vec<(String, JsonScalar)>>, crate::EngineError> {
    parse_json_array_of_records_inner(input).map_err(crate::EngineError::ParseError)
}

fn parse_json_array_of_records_inner(
    input: &str,
) -> Result<Vec<Vec<(String, JsonScalar)>>, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = skip_json_ws(&chars, 0);
    if i >= chars.len() || chars[i] != '[' {
        return Err("expected '[' starting JSON array of objects".to_owned());
    }
    i = skip_json_ws(&chars, i + 1);
    let mut records = Vec::new();
    if i < chars.len() && chars[i] == ']' {
        return Ok(records);
    }

    loop {
        i = skip_json_ws(&chars, i);
        if i >= chars.len() || chars[i] != '{' {
            return Err("expected '{' starting JSON record object".to_owned());
        }
        i = skip_json_ws(&chars, i + 1);
        let mut fields = Vec::new();
        if i < chars.len() && chars[i] == '}' {
            i += 1;
        } else {
            loop {
                i = skip_json_ws(&chars, i);
                let (key, after_key) = parse_json_string_token(&chars, i)?;
                i = skip_json_ws(&chars, after_key);
                if i >= chars.len() || chars[i] != ':' {
                    return Err("expected ':' after JSON object key".to_owned());
                }
                let (val, after_val) = parse_json_scalar_token(&chars, i + 1)?;
                fields.push((key, val));
                i = skip_json_ws(&chars, after_val);
                if i < chars.len() && chars[i] == ',' {
                    i += 1;
                    continue;
                }
                if i < chars.len() && chars[i] == '}' {
                    i += 1;
                    break;
                }
                return Err("expected ',' or '}' inside JSON object".to_owned());
            }
        }
        records.push(fields);
        i = skip_json_ws(&chars, i);
        if i < chars.len() && chars[i] == ',' {
            i += 1;
            continue;
        }
        if i < chars.len() && chars[i] == ']' {
            break;
        }
        return Err("expected ',' or ']' inside JSON array".to_owned());
    }
    Ok(records)
}

impl WorkbookEngine {
    /// Exports `rect` on `sheet` as an inline-styled HTML `<table>` string.
    pub fn export_range_to_styled_html(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<String, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let s_idx = sid.0 as usize;

        let mut merge_anchor_spans: HashMap<CellAddr, (u32, u16)> = HashMap::new();
        let mut covered_by_merge: HashSet<CellAddr> = HashSet::new();

        let merges_copy = self.sheets[s_idx].merges.clone();
        for m in &merges_copy {
            if !m.intersects(rect) {
                continue;
            }
            let r0 = m.min_row.max(rect.min_row);
            let c0 = m.min_col.max(rect.min_col);
            let r1 = m.max_row.min(rect.max_row);
            let c1 = m.max_col.min(rect.max_col);
            let anchor = CellAddr { row: r0, col: c0 };
            merge_anchor_spans.insert(anchor, (r1 - r0 + 1, c1 - c0 + 1));
            for r in r0..=r1 {
                for c in c0..=c1 {
                    let pt = CellAddr { row: r, col: c };
                    if pt != anchor {
                        covered_by_merge.insert(pt);
                    }
                }
            }
        }

        let mut html =
            String::from("<table class=\"xlsx6-grid\" style=\"border-collapse:collapse;\">\n");
        for r in rect.min_row..=rect.max_row {
            if self.sheets[s_idx].is_row_hidden(r) {
                continue;
            }
            let rh_pt = self.sheets[s_idx]
                .row_props
                .get(&r)
                .and_then(|rp| rp.height)
                .unwrap_or(self.sheets[s_idx].default_row_height);
            let _ = writeln!(html, "  <tr style=\"height:{:.2}pt;\">", rh_pt);

            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                if covered_by_merge.contains(&addr) {
                    continue;
                }
                let hidden_col = self.sheets[s_idx]
                    .col_widths
                    .iter()
                    .any(|cw| c >= cw.min_col && c <= cw.max_col && (cw.hidden || cw.width <= 0.0));
                if hidden_col {
                    continue;
                }

                let resolved_st = match self.get_extended_cell_style(sid, addr) {
                    Ok(ext) => ext.effective_style,
                    Err(_) => self
                        .resolve_cascaded_cell_style(sid, addr)
                        .unwrap_or_default(),
                };
                let st = &resolved_st;
                let val = self.sheets[s_idx].get_value(addr);
                let formatted = format_cell_value_with_width(
                    &val,
                    st.num_fmt.as_deref(),
                    self.locale,
                    self.date_system,
                    None,
                );

                let mut css = Vec::new();
                css.push(format!(
                    "font-family:'{}',sans-serif",
                    escape_html(&st.font.name)
                ));
                css.push(format!(
                    "font-size:{:.1}pt",
                    (st.font.size_half_pt as f64) * 0.5
                ));
                if st.font.bold {
                    css.push("font-weight:bold".to_owned());
                }
                if st.font.italic {
                    css.push("font-style:italic".to_owned());
                }
                if st.font.underline && st.font.strike {
                    css.push("text-decoration:underline line-through".to_owned());
                } else if st.font.underline {
                    css.push("text-decoration:underline".to_owned());
                } else if st.font.strike {
                    css.push("text-decoration:line-through".to_owned());
                }

                if let Some(fc) = formatted.color {
                    css.push(format!("color:#{}", argb_to_rgb_hex(fc)));
                } else if let Some(argb) = st.font.color.resolve_argb(&self.styles.theme) {
                    css.push(format!("color:#{}", argb_to_rgb_hex(argb)));
                }

                if let FillSpec::Solid(fill_c) = st.fill {
                    if let Some(argb) = fill_c.resolve_argb(&self.styles.theme) {
                        css.push(format!("background-color:#{}", argb_to_rgb_hex(argb)));
                    }
                }

                let h_css = match st.h_align {
                    HAlign::Left => Some("left"),
                    HAlign::Center => Some("center"),
                    HAlign::Right => Some("right"),
                    HAlign::General => match val {
                        CellValue::Number(_) => Some("right"),
                        CellValue::Bool(_) | CellValue::Error(_) => Some("center"),
                        _ => Some("left"),
                    },
                    _ => None,
                };
                if let Some(ha) = h_css {
                    css.push(format!("text-align:{}", ha));
                }
                let v_css = match st.v_align {
                    VAlign::Top => "top",
                    VAlign::Center => "middle",
                    VAlign::Bottom => "bottom",
                };
                css.push(format!("vertical-align:{}", v_css));
                if st.wrap_text {
                    css.push("white-space:pre-wrap".to_owned());
                }

                let fmt_edge = |side: &str, edge: &xlsx6_grid::BorderEdge| -> Option<String> {
                    let kind = edge.kind?;
                    let px_style = match kind {
                        BorderKind::Thin => "1px solid",
                        BorderKind::Medium => "2px solid",
                        BorderKind::Thick => "3px solid",
                        BorderKind::Double => "3px double",
                        BorderKind::Dashed => "1px dashed",
                        BorderKind::Dotted => "1px dotted",
                        _ => "1px solid",
                    };
                    let hex = edge
                        .color
                        .resolve_argb(&self.styles.theme)
                        .map(argb_to_rgb_hex)
                        .unwrap_or_else(|| "000000".to_owned());
                    Some(format!("border-{}:{} #{}", side, px_style, hex))
                };
                if let Some(b) = fmt_edge("top", &st.border.top) {
                    css.push(b);
                }
                if let Some(b) = fmt_edge("bottom", &st.border.bottom) {
                    css.push(b);
                }
                if let Some(b) = fmt_edge("left", &st.border.left) {
                    css.push(b);
                }
                if let Some(b) = fmt_edge("right", &st.border.right) {
                    css.push(b);
                }
                css.push("padding:2px 6px".to_owned());

                let mut span_attrs = String::new();
                if let Some(&(rs, cs)) = merge_anchor_spans.get(&addr) {
                    if rs > 1 {
                        let _ = write!(span_attrs, " rowspan=\"{}\"", rs);
                    }
                    if cs > 1 {
                        let _ = write!(span_attrs, " colspan=\"{}\"", cs);
                    }
                }

                let _ = writeln!(
                    html,
                    "    <td{} style=\"{};\">{}</td>",
                    span_attrs,
                    css.join(";"),
                    escape_html(&formatted.text)
                );
            }
            html.push_str("  </tr>\n");
        }
        html.push_str("</table>");
        Ok(html)
    }

    /// Exports `rect` on `sheet` as a GitHub-flavored Markdown table string.
    pub fn export_range_to_markdown_table(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<String, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];

        let mut rows_txt: Vec<Vec<String>> = Vec::new();
        for r in rect.min_row..=rect.max_row {
            let mut row_cells = Vec::new();
            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                let st = self
                    .resolve_cascaded_cell_style(sid, addr)
                    .unwrap_or_default();
                let val = sh.get_value(addr);
                let fmt = format_cell_value_with_width(
                    &val,
                    st.num_fmt.as_deref(),
                    self.locale,
                    self.date_system,
                    None,
                );
                let escaped = fmt.text.replace('|', "\\|").replace('\n', " ");
                row_cells.push(escaped);
            }
            rows_txt.push(row_cells);
        }

        if rows_txt.is_empty() {
            return Ok(String::new());
        }
        let cols = rows_txt[0].len();
        let mut out = String::new();
        out.push_str("| ");
        out.push_str(&rows_txt[0].join(" | "));
        out.push_str(" |\n| ");
        out.push_str(&vec!["---"; cols].join(" | "));
        out.push_str(" |\n");

        for row in rows_txt.iter().skip(1) {
            out.push_str("| ");
            out.push_str(&row.join(" | "));
            out.push_str(" |\n");
        }
        Ok(out)
    }

    /// Parses a Markdown pipe table and writes its cells onto `sheet` starting at `top_left`.
    pub fn import_markdown_table_into_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        top_left: CellAddr,
        markdown: &str,
    ) -> Result<CellRect, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let mut parsed_rows: Vec<Vec<String>> = Vec::new();

        for line in markdown.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with('|') {
                continue;
            }
            let inner = trimmed.trim_start_matches('|').trim_end_matches('|');
            let cells: Vec<String> = inner
                .split('|')
                .map(|s| s.trim().replace("\\|", "|"))
                .collect();
            let is_separator = !cells.is_empty()
                && cells.iter().all(|c| {
                    !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ')
                });
            if is_separator {
                continue;
            }
            parsed_rows.push(cells);
        }

        if parsed_rows.is_empty() {
            return Ok(CellRect::single(top_left));
        }

        let max_cols = parsed_rows.iter().map(|r| r.len()).max().unwrap_or(1);
        let out_rect = CellRect {
            min_row: top_left.row,
            min_col: top_left.col,
            max_row: top_left.row + (parsed_rows.len() as u32) - 1,
            max_col: top_left.col + (max_cols as u16) - 1,
        };

        for r in out_rect.min_row..=out_rect.max_row {
            for c in out_rect.min_col..=out_rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }

        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for (ri, r_cells) in parsed_rows.into_iter().enumerate() {
                for (ci, raw) in r_cells.into_iter().enumerate() {
                    let addr = CellAddr {
                        row: top_left.row + (ri as u32),
                        col: top_left.col + (ci as u16),
                    };
                    let p = parse_formatted_input(&raw, eng.locale, eng.date_system);
                    let cell = match p.kind {
                        ParsedInputKind::Blank => StoredCell::default(),
                        ParsedInputKind::Formula => StoredCell {
                            raw_formula: Some(format!("={}", p.raw_formula.unwrap_or_default())),
                            value: CellValue::Blank,
                            style: Default::default(),
                            is_spill_ghost: false,
                        },
                        _ => StoredCell {
                            raw_formula: None,
                            value: p.value,
                            style: Default::default(),
                            is_spill_ghost: false,
                        },
                    };
                    eng.sheets[s_idx].set_cell(addr, cell);
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok(out_rect)
    }

    /// Exports `rect` on `sheet` (using its first row as headers) as a JSON array of objects.
    pub fn export_range_to_json_records(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<String, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        if rect.max_row < rect.min_row {
            return Ok("[]".to_owned());
        }

        let col_cnt = (rect.max_col - rect.min_col + 1) as usize;
        let mut keys = Vec::with_capacity(col_cnt);
        for off in 0..col_cnt {
            let c = rect.min_col + (off as u16);
            let k = match sh.get_value(CellAddr {
                row: rect.min_row,
                col: c,
            }) {
                CellValue::Text(s) if !s.trim().is_empty() => s.trim().to_owned(),
                CellValue::Number(n) => format!("{}", n),
                _ => format!("col_{}", off + 1),
            };
            keys.push(k);
        }

        let mut json = String::from("[\n");
        let mut first_obj = true;
        for r in (rect.min_row + 1)..=rect.max_row {
            if !first_obj {
                json.push_str(",\n");
            }
            first_obj = false;
            json.push_str("  {");
            for (off, key) in keys.iter().enumerate() {
                if off > 0 {
                    json.push_str(", ");
                }
                json.push_str(&escape_json_string(key));
                json.push(':');
                match sh.get_value(CellAddr {
                    row: r,
                    col: rect.min_col + (off as u16),
                }) {
                    CellValue::Blank => json.push_str("null"),
                    CellValue::Bool(b) => json.push_str(if b { "true" } else { "false" }),
                    CellValue::Number(n) if n.is_finite() => {
                        if n.fract() == 0.0 && n.abs() < 1e15 {
                            let _ = write!(json, "{}", n as i64);
                        } else {
                            let _ = write!(json, "{}", n);
                        }
                    }
                    CellValue::Number(_) => json.push_str("null"),
                    CellValue::Text(s) => json.push_str(&escape_json_string(&s)),
                    CellValue::Error(e) => json.push_str(&escape_json_string(e.as_excel_str())),
                }
            }
            json.push('}');
        }
        if !first_obj {
            json.push('\n');
        }
        json.push(']');
        Ok(json)
    }

    /// Imports a JSON array of objects onto `sheet` starting at `top_left`, writing headers on the first row.
    pub fn import_json_records_into_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        top_left: CellAddr,
        json_text: &str,
    ) -> Result<CellRect, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let records = parse_json_array_of_records(json_text)?;
        if records.is_empty() {
            return Ok(CellRect::single(top_left));
        }

        let mut ordered_headers: Vec<String> = Vec::new();
        for rec in &records {
            for (k, _) in rec {
                if !ordered_headers.iter().any(|h| h == k) {
                    ordered_headers.push(k.clone());
                }
            }
        }
        if ordered_headers.is_empty() {
            return Ok(CellRect::single(top_left));
        }

        let out_rect = CellRect {
            min_row: top_left.row,
            min_col: top_left.col,
            max_row: top_left.row + (records.len() as u32),
            max_col: top_left.col + (ordered_headers.len() as u16) - 1,
        };

        for r in out_rect.min_row..=out_rect.max_row {
            for c in out_rect.min_col..=out_rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }

        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            for (ci, hdr) in ordered_headers.iter().enumerate() {
                eng.sheets[s_idx].set_cell(
                    CellAddr {
                        row: top_left.row,
                        col: top_left.col + (ci as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text(hdr.clone()),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }

            for (ri, rec) in records.into_iter().enumerate() {
                let r = top_left.row + 1 + (ri as u32);
                let mut field_map: BTreeMap<String, JsonScalar> = BTreeMap::new();
                for (k, v) in rec {
                    field_map.insert(k, v);
                }
                for (ci, hdr) in ordered_headers.iter().enumerate() {
                    let c = top_left.col + (ci as u16);
                    let cv = match field_map.remove(hdr) {
                        Some(JsonScalar::Null) | None => CellValue::Blank,
                        Some(JsonScalar::Bool(b)) => CellValue::Bool(b),
                        Some(JsonScalar::Number(n)) => CellValue::Number(n),
                        Some(JsonScalar::String(s)) => CellValue::Text(s),
                    };
                    eng.sheets[s_idx].set_cell(
                        CellAddr { row: r, col: c },
                        StoredCell {
                            raw_formula: None,
                            value: cv,
                            style: Default::default(),
                            is_spill_ghost: false,
                        },
                    );
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok(out_rect)
    }
}
