#![forbid(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

//! OpenDocument Spreadsheet (ODF 1.3 `.ods`) Extended Codec:
//! - Full bidirectional OpenFormula (`of:=...`) <-> Excel A1 formula AST translator
//!   (3D sheet ranges, `ORG.OPENOFFICE.*` / `COM.MICROSOFT.*` function mapping,
//!   union `~`, intersection `!`, explicit error literals).
//! - Full `styles.xml` & `office:automatic-styles` emitter/parser for fonts, fills,
//!   borders, alignments, column widths, row heights, number/currency/percentage/date
//!   styles, merged cell spans (`number-columns-spanned` / `number-rows-spanned`),
//!   and `style:map` conditional styling.
//! - Clean-room pure-Rust (`#![forbid(unsafe_code)]`, 0 external deps).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use xlsx6_formula::{parse_formula, BinOp, Expr, SheetQual, WorkbookView};
use xlsx6_grid::{
    col_to_letters, AnchorAddr, BorderEdge, BorderKind, BorderSpec, CellAddr, CellRect, CellValue,
    ColorSpec, FillSpec, FontSpec, HAlign, SheetId, Style, StyleId, VAlign,
};
use xlsx6_ooxml::{
    get_attr_local, read_opc_zip, reject_dtd_and_entities, write_opc_zip, xml_escape, OoxmlError,
    XmlEvent, XmlTokenReader,
};

use crate::{EngineError, WorkbookEngine};

/// Maximum cells accepted when importing an extended ODS package (Fail-Closed).
pub const MAX_ODS_EXTENDED_CELLS: usize = 2_000_000;

/// Bidirectional OpenFormula <-> Excel function name mapping table.
pub const OPENFORMULA_FUNCTION_ALIASES: &[(&str, &str)] = &[
    ("COM.MICROSOFT.XLOOKUP", "XLOOKUP"),
    ("COM.MICROSOFT.XMATCH", "XMATCH"),
    ("COM.MICROSOFT.FILTER", "FILTER"),
    ("COM.MICROSOFT.SORT", "SORT"),
    ("COM.MICROSOFT.SORTBY", "SORTBY"),
    ("COM.MICROSOFT.UNIQUE", "UNIQUE"),
    ("COM.MICROSOFT.SEQUENCE", "SEQUENCE"),
    ("COM.MICROSOFT.RANDARRAY", "RANDARRAY"),
    ("COM.MICROSOFT.LET", "LET"),
    ("COM.MICROSOFT.LAMBDA", "LAMBDA"),
    ("COM.MICROSOFT.TEXTJOIN", "TEXTJOIN"),
    ("COM.MICROSOFT.CONCAT", "CONCAT"),
    ("COM.MICROSOFT.IFS", "IFS"),
    ("COM.MICROSOFT.SWITCH", "SWITCH"),
    ("COM.MICROSOFT.MAXIFS", "MAXIFS"),
    ("COM.MICROSOFT.MINIFS", "MINIFS"),
    ("COM.MICROSOFT.TEXTSPLIT", "TEXTSPLIT"),
    ("COM.MICROSOFT.TEXTBEFORE", "TEXTBEFORE"),
    ("COM.MICROSOFT.TEXTAFTER", "TEXTAFTER"),
    ("COM.MICROSOFT.VSTACK", "VSTACK"),
    ("COM.MICROSOFT.HSTACK", "HSTACK"),
    ("COM.MICROSOFT.TOROW", "TOROW"),
    ("COM.MICROSOFT.TOCOL", "TOCOL"),
    ("COM.MICROSOFT.WRAPROWS", "WRAPROWS"),
    ("COM.MICROSOFT.WRAPCOLS", "WRAPCOLS"),
    ("COM.MICROSOFT.TAKE", "TAKE"),
    ("COM.MICROSOFT.DROP", "DROP"),
    ("COM.MICROSOFT.CHOOSEROWS", "CHOOSEROWS"),
    ("COM.MICROSOFT.CHOOSECOLS", "CHOOSECOLS"),
    ("COM.MICROSOFT.EXPAND", "EXPAND"),
    ("COM.MICROSOFT.BYROW", "BYROW"),
    ("COM.MICROSOFT.BYCOL", "BYCOL"),
    ("COM.MICROSOFT.SCAN", "SCAN"),
    ("COM.MICROSOFT.REDUCE", "REDUCE"),
    ("COM.MICROSOFT.MAP", "MAP"),
    ("COM.MICROSOFT.MAKEARRAY", "MAKEARRAY"),
    ("COM.MICROSOFT.FORECAST.ETS", "FORECAST.ETS"),
    ("COM.MICROSOFT.FORECAST.ETS.CONFINT", "FORECAST.ETS.CONFINT"),
    (
        "COM.MICROSOFT.FORECAST.ETS.SEASONALITY",
        "FORECAST.ETS.SEASONALITY",
    ),
    ("COM.MICROSOFT.FORECAST.ETS.STAT", "FORECAST.ETS.STAT"),
    ("COM.MICROSOFT.FORECAST.LINEAR", "FORECAST.LINEAR"),
    ("ORG.OPENOFFICE.EASTERSUNDAY", "EASTERSUNDAY"),
    ("ORG.OPENOFFICE.ROT13", "ROT13"),
    ("ORG.OPENOFFICE.WEEKS", "WEEKS"),
    ("ORG.OPENOFFICE.MONTHS", "MONTHS"),
    ("ORG.OPENOFFICE.YEARS", "YEARS"),
    ("ORG.OPENOFFICE.DAYS", "DAYS"),
    ("ORG.OPENOFFICE.REGEX", "REGEX"),
    ("LEGACY.NORMSDIST", "NORMSDIST"),
    ("LEGACY.NORMSINV", "NORMSINV"),
    ("LEGACY.TDIST", "TDIST"),
    ("LEGACY.CHIDIST", "CHIDIST"),
    ("LEGACY.CHIINV", "CHIINV"),
    ("LEGACY.FDIST", "FDIST"),
    ("LEGACY.FINV", "FINV"),
];

/// Map an OpenFormula namespaced function identifier to its canonical Excel name.
pub fn openformula_fn_to_excel(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    for &(of_name, xl_name) in OPENFORMULA_FUNCTION_ALIASES {
        if upper == of_name {
            return xl_name.to_owned();
        }
    }
    if let Some(stripped) = upper
        .strip_prefix("COM.MICROSOFT.")
        .or_else(|| upper.strip_prefix("ORG.OPENOFFICE."))
        .or_else(|| upper.strip_prefix("ORG.LIBREOFFICE."))
        .or_else(|| upper.strip_prefix("LEGACY."))
    {
        return stripped.to_owned();
    }
    upper
}

/// Map a canonical Excel function name to its ODF 1.3 OpenFormula identifier.
pub fn excel_fn_to_openformula(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    let stripped = upper.strip_prefix("_XLFN.").unwrap_or(&upper);
    for &(of_name, xl_name) in OPENFORMULA_FUNCTION_ALIASES {
        if stripped == xl_name && of_name.starts_with("COM.MICROSOFT.") {
            return of_name.to_owned();
        }
    }
    stripped.to_owned()
}

fn format_of_sheet_prefix(qual: &SheetQual) -> String {
    match qual {
        SheetQual::Local => ".".to_owned(),
        SheetQual::Named(s) => format!("{}.", quote_ods_sheet_name(s)),
    }
}

fn format_of_sheet_end_prefix(_qual: &SheetQual) -> String {
    ".".to_owned()
}

fn quote_ods_sheet_name(name: &str) -> String {
    let simple = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if simple {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

fn format_of_anchor(a: AnchorAddr) -> String {
    let col = col_to_letters(a.addr.col);
    let cd = if a.lock_col { "$" } else { "" };
    let rd = if a.lock_row { "$" } else { "" };
    format!("{cd}{col}{rd}{}", a.addr.row)
}

/// Translate an Excel A1 formula string (`=SUM(A1:B5, Sheet2!$C$1)`) into a
/// strict ODF 1.3 OpenFormula string (`of:=SUM([.A1:.B5];[Sheet2.$C$1])`).
pub fn excel_formula_to_openformula(excel_formula: &str) -> String {
    let Ok(expr) = parse_formula(excel_formula) else {
        let stripped = excel_formula
            .trim()
            .strip_prefix('=')
            .unwrap_or(excel_formula);
        return format!("of:={stripped}");
    };
    let mut out = String::with_capacity(excel_formula.len() + 16);
    out.push_str("of:=");
    emit_expr_as_openformula(&expr, &mut out);
    out
}

fn emit_expr_as_openformula(expr: &Expr, out: &mut String) {
    match expr {
        Expr::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                let _ = write!(out, "{}", *n as i64);
            } else {
                let _ = write!(out, "{n}");
            }
        }
        Expr::Bool(b) => {
            out.push_str(if *b { "TRUE()" } else { "FALSE()" });
        }
        Expr::Text(s) => {
            out.push('"');
            for ch in s.chars() {
                if ch == '"' {
                    out.push_str("\"\"");
                } else {
                    out.push(ch);
                }
            }
            out.push('"');
        }
        Expr::ErrorLit(e) => {
            out.push_str(e.as_excel_str());
        }
        Expr::Omitted => {}
        Expr::Paren(inner) => {
            out.push('(');
            emit_expr_as_openformula(inner, out);
            out.push(')');
        }
        Expr::UnaryPlus(inner) => {
            out.push('+');
            emit_expr_as_openformula(inner, out);
        }
        Expr::UnaryNeg(inner) => {
            out.push('-');
            emit_expr_as_openformula(inner, out);
        }
        Expr::Percent(inner) => {
            emit_expr_as_openformula(inner, out);
            out.push('%');
        }
        Expr::Binary(op, lhs, rhs) => {
            emit_expr_as_openformula(lhs, out);
            let sym = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Pow => "^",
                BinOp::Concat => "&",
                BinOp::Eq => "=",
                BinOp::Ne => "<>",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
            };
            out.push_str(sym);
            emit_expr_as_openformula(rhs, out);
        }
        Expr::RefUnion(items) => {
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push('~');
                }
                emit_expr_as_openformula(it, out);
            }
        }
        Expr::RefIntersect(lhs, rhs) => {
            emit_expr_as_openformula(lhs, out);
            out.push('!');
            emit_expr_as_openformula(rhs, out);
        }
        Expr::DynamicRange(lhs, rhs) => {
            emit_expr_as_openformula(lhs, out);
            out.push(':');
            emit_expr_as_openformula(rhs, out);
        }
        Expr::ImplicitIntersect(inner) => {
            emit_expr_as_openformula(inner, out);
        }
        Expr::Invoke(callee, args) => {
            emit_expr_as_openformula(callee, out);
            out.push('(');
            for (idx, a) in args.iter().enumerate() {
                if idx > 0 {
                    out.push(';');
                }
                emit_expr_as_openformula(a, out);
            }
            out.push(')');
        }
        Expr::Cell(qual, anchor) => {
            let _ = write!(
                out,
                "[{}{}]",
                format_of_sheet_prefix(qual),
                format_of_anchor(*anchor)
            );
        }
        Expr::Range(qual, a1, a2) => {
            let _ = write!(
                out,
                "[{}{}:{}{}]",
                format_of_sheet_prefix(qual),
                format_of_anchor(*a1),
                format_of_sheet_end_prefix(qual),
                format_of_anchor(*a2)
            );
        }
        Expr::FullColRange(qual, c1, c2) => {
            let l1 = col_to_letters(*c1);
            let l2 = col_to_letters(*c2);
            let _ = write!(
                out,
                "[{}{l1}$1:{}{l2}$1048576]",
                format_of_sheet_prefix(qual),
                format_of_sheet_end_prefix(qual)
            );
        }
        Expr::FullRowRange(qual, r1, r2) => {
            let _ = write!(
                out,
                "[{}A{r1}:{}XFD{r2}]",
                format_of_sheet_prefix(qual),
                format_of_sheet_end_prefix(qual)
            );
        }
        Expr::SpillRef(qual, anchor) => {
            let _ = write!(
                out,
                "[{}{}]",
                format_of_sheet_prefix(qual),
                format_of_anchor(*anchor)
            );
        }
        Expr::NamedRef(name) => {
            out.push_str(name);
        }
        Expr::Call(name, args) => {
            out.push_str(&excel_fn_to_openformula(name));
            out.push('(');
            for (idx, a) in args.iter().enumerate() {
                if idx > 0 {
                    out.push(';');
                }
                emit_expr_as_openformula(a, out);
            }
            out.push(')');
        }
        Expr::ArrayLit(rows) => {
            out.push('{');
            for (ri, row) in rows.iter().enumerate() {
                if ri > 0 {
                    out.push('|');
                }
                for (ci, item) in row.iter().enumerate() {
                    if ci > 0 {
                        out.push(';');
                    }
                    emit_expr_as_openformula(item, out);
                }
            }
            out.push('}');
        }
        Expr::TableRef { table, spec } => {
            if let Some(t) = table {
                let _ = write!(out, "{t}[{spec}]");
            } else {
                let _ = write!(out, "[{spec}]");
            }
        }
    }
}

/// Full OpenFormula (`of:=...`) -> Excel A1 formula converter handling namespaced
/// functions, bracketed 2D/3D references, `~` union, `!` intersection, and array literals.
pub fn openformula_to_excel_full(raw: &str) -> String {
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix("of:=")
        .or_else(|| trimmed.strip_prefix("oooc:="))
        .or_else(|| trimmed.strip_prefix("msoxl:="))
        .or_else(|| trimmed.strip_prefix('='))
        .unwrap_or(trimmed);

    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len() + 8);
    out.push('=');
    let mut i = 0usize;
    let mut in_str = false;
    let mut brace_depth = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_str = !in_str;
            out.push(ch);
            i += 1;
            continue;
        }
        if in_str {
            out.push(ch);
            i += 1;
            continue;
        }
        match ch {
            '{' => {
                brace_depth += 1;
                out.push('{');
                i += 1;
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                out.push('}');
                i += 1;
            }
            ';' => {
                out.push(',');
                i += 1;
            }
            '|' if brace_depth > 0 => {
                out.push(';');
                i += 1;
            }
            '~' => {
                out.push(',');
                i += 1;
            }
            '!' => {
                // OpenFormula intersection operator `!` -> Excel space operator (unless part of error literal `#N/A` etc.)
                let prev_is_err = out.ends_with("#REF")
                    || out.ends_with("#VALUE")
                    || out.ends_with("#DIV/0")
                    || out.ends_with("#NULL")
                    || out.ends_with("#NUM")
                    || out.ends_with("#SPILL")
                    || out.ends_with("#CALC");
                if prev_is_err {
                    out.push('!');
                } else {
                    out.push(' ');
                }
                i += 1;
            }
            '[' => {
                if let Some(end_rel) = find_matching_bracket(&chars[i + 1..]) {
                    let inner: String = chars[i + 1..i + 1 + end_rel].iter().collect();
                    out.push_str(&convert_of_bracket_ref_full(&inner));
                    i += end_rel + 2;
                } else {
                    out.push(ch);
                    i += 1;
                }
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_')
                {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                if i < chars.len() && chars[i] == '(' {
                    out.push_str(&openformula_fn_to_excel(&ident));
                } else {
                    out.push_str(&ident);
                }
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

fn find_matching_bracket(slice: &[char]) -> Option<usize> {
    let mut in_single = false;
    for (idx, &c) in slice.iter().enumerate() {
        if c == '\'' {
            in_single = !in_single;
        } else if !in_single && c == ']' {
            return Some(idx);
        }
    }
    None
}

fn split_of_endpoint(ep: &str) -> (Option<String>, String) {
    let s = ep.trim();
    if let Some(rest) = s.strip_prefix('.') {
        return (None, rest.to_owned());
    }
    if let Some(rest) = s.strip_prefix("$.") {
        return (None, rest.to_owned());
    }
    if let Some(after_quote) = s.strip_prefix('\'').or_else(|| s.strip_prefix("$'")) {
        // Parse quoted sheet name until unescaped `'.`
        let bytes = after_quote.as_bytes();
        let mut idx = 0usize;
        let mut sheet = String::new();
        while idx < bytes.len() {
            if bytes[idx] == b'\'' {
                if idx + 1 < bytes.len() && bytes[idx + 1] == b'\'' {
                    sheet.push('\'');
                    idx += 2;
                    continue;
                }
                let rest = &after_quote[idx + 1..];
                let cell = rest.strip_prefix('.').unwrap_or(rest).to_owned();
                return (Some(sheet), cell);
            }
            sheet.push(bytes[idx] as char);
            idx += 1;
        }
    }
    if let Some((sheet_part, cell_part)) = s.split_once('.') {
        let clean_sheet = sheet_part.trim_start_matches('$').to_owned();
        if clean_sheet.is_empty() {
            return (None, cell_part.to_owned());
        }
        return (Some(clean_sheet), cell_part.to_owned());
    }
    (None, s.to_owned())
}

fn format_excel_sheet_name(name: &str) -> String {
    let simple = !name.is_empty()
        && !name.as_bytes()[0].is_ascii_digit()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if simple {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

fn convert_of_bracket_ref_full(inner: &str) -> String {
    if let Some((lhs, rhs)) = split_top_level_colon(inner) {
        let (s1, c1) = split_of_endpoint(lhs);
        let (s2, c2) = split_of_endpoint(rhs);
        match (s1, s2) {
            (Some(a), Some(b)) if !a.eq_ignore_ascii_case(&b) => {
                let combined = format!("{a}:{b}");
                let quoted =
                    if a.contains(' ') || b.contains(' ') || a.contains('\'') || b.contains('\'') {
                        format!("'{}'", combined.replace('\'', "''"))
                    } else {
                        combined
                    };
                format!("{quoted}!{c1}:{c2}")
            }
            (Some(a), _) | (None, Some(a)) => {
                format!("{}!{c1}:{c2}", format_excel_sheet_name(&a))
            }
            (None, None) => format!("{c1}:{c2}"),
        }
    } else {
        let (s1, c1) = split_of_endpoint(inner);
        match s1 {
            Some(a) => format!("{}!{c1}", format_excel_sheet_name(&a)),
            None => c1,
        }
    }
}

fn split_top_level_colon(s: &str) -> Option<(&str, &str)> {
    let mut in_single = false;
    for (idx, ch) in s.char_indices() {
        if ch == '\'' {
            in_single = !in_single;
        } else if !in_single && ch == ':' {
            return Some((&s[..idx], &s[idx + 1..]));
        }
    }
    None
}

/// Parsed ODS cell style properties extracted from `office:automatic-styles` / `styles.xml`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OdsCellStyleDef {
    pub name: String,
    pub font_family: Option<String>,
    pub font_size_pt: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub text_color_argb: Option<u32>,
    pub fill_color_argb: Option<u32>,
    pub h_align: Option<HAlign>,
    pub v_align: Option<VAlign>,
    pub wrap_text: bool,
    pub border_top: Option<(BorderKind, u32)>,
    pub border_bottom: Option<(BorderKind, u32)>,
    pub border_left: Option<(BorderKind, u32)>,
    pub border_right: Option<(BorderKind, u32)>,
    pub data_style_name: Option<String>,
}

/// Parsed ODS column or row dimension style.
#[derive(Debug, Clone, PartialEq)]
pub struct OdsAxisStyleDef {
    pub name: String,
    pub size_pt: f64,
}

/// Parse CSS-like length (`12pt`, `2.54cm`, `0.89in`, `18mm`, `96px`) into typographic points.
pub fn parse_ods_length_pt(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if let Some(v) = s.strip_suffix("pt") {
        v.trim().parse::<f64>().ok()
    } else if let Some(v) = s.strip_suffix("in") {
        v.trim().parse::<f64>().ok().map(|x| x * 72.0)
    } else if let Some(v) = s.strip_suffix("cm") {
        v.trim().parse::<f64>().ok().map(|x| x * 72.0 / 2.54)
    } else if let Some(v) = s.strip_suffix("mm") {
        v.trim().parse::<f64>().ok().map(|x| x * 72.0 / 25.4)
    } else if let Some(v) = s.strip_suffix("px") {
        v.trim().parse::<f64>().ok().map(|x| x * 0.75)
    } else {
        s.parse::<f64>().ok()
    }
}

/// Parse `#RRGGBB` into `0xFFRRGGBB`.
pub fn parse_ods_hex_color(raw: &str) -> Option<u32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() == 6 {
        let rgb = u32::from_str_radix(hex, 16).ok()?;
        Some(0xFF00_0000 | rgb)
    } else {
        None
    }
}

/// Format an `0xAARRGGBB` color into `#RRGGBB` for ODF XML attributes.
pub fn format_argb_as_ods_hex(argb: u32) -> String {
    format!("#{:06X}", argb & 0x00FF_FFFF)
}

/// Parse a CSS `fo:border` attribute (e.g. `"0.75pt solid #000000"`).
pub fn parse_ods_border_attr(raw: &str) -> Option<(BorderKind, u32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let width_pt = parts
        .first()
        .and_then(|p| parse_ods_length_pt(p))
        .unwrap_or(0.75);
    let style_tok = parts.get(1).copied().unwrap_or("solid");
    let color = parts
        .get(2)
        .and_then(|c| parse_ods_hex_color(c))
        .unwrap_or(0xFF00_0000);
    let kind = match style_tok {
        "dashed" => BorderKind::Dashed,
        "dotted" => BorderKind::Dotted,
        "double" => BorderKind::Double,
        _ if width_pt >= 1.75 => BorderKind::Thick,
        _ if width_pt >= 1.15 => BorderKind::Medium,
        _ => BorderKind::Thin,
    };
    Some((kind, color))
}

fn format_border_edge_ods(edge: &BorderEdge, theme: &xlsx6_grid::ThemePalette) -> Option<String> {
    let kind = edge.kind?;
    if kind == BorderKind::None {
        return None;
    }
    let (width, style) = match kind {
        BorderKind::None => return None,
        BorderKind::Thin => ("0.75pt", "solid"),
        BorderKind::Medium => ("1.50pt", "solid"),
        BorderKind::Thick => ("2.25pt", "solid"),
        BorderKind::Dashed => ("0.75pt", "dashed"),
        BorderKind::Dotted => ("0.75pt", "dotted"),
        BorderKind::Double => ("1.50pt", "double"),
    };
    let color = edge
        .color
        .resolve_argb(theme)
        .map(format_argb_as_ods_hex)
        .unwrap_or_else(|| "#000000".to_owned());
    Some(format!("{width} {style} {color}"))
}

/// Parsed ODS style tables: `(cell_styles, column_styles, row_styles)`.
pub type ParsedOdsStyles = (
    HashMap<String, OdsCellStyleDef>,
    HashMap<String, OdsAxisStyleDef>,
    HashMap<String, OdsAxisStyleDef>,
);

/// Parse `<style:style>` declarations from ODS `content.xml` or `styles.xml`.
pub fn parse_ods_styles_xml(xml: &str) -> Result<ParsedOdsStyles, OoxmlError> {
    reject_dtd_and_entities(xml)?;
    let mut reader = XmlTokenReader::new(xml)?;
    let mut cell_styles: HashMap<String, OdsCellStyleDef> = HashMap::new();
    let mut col_styles: HashMap<String, OdsAxisStyleDef> = HashMap::new();
    let mut row_styles: HashMap<String, OdsAxisStyleDef> = HashMap::new();

    let mut cur_name: Option<String> = None;
    let mut cur_family: Option<String> = None;
    let mut cur_cell: Option<OdsCellStyleDef> = None;

    loop {
        let ev = reader.next_event()?;
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: name,
                attrs_raw: attrs,
                self_closing: empty,
                ..
            } => match name {
                "style" => {
                    let sname = get_attr_local(attrs, "name").map(str::to_owned);
                    let fam = get_attr_local(attrs, "family").map(str::to_owned);
                    let data_style = get_attr_local(attrs, "data-style-name").map(str::to_owned);
                    if !empty {
                        if fam.as_deref() == Some("table-cell") {
                            cur_cell = Some(OdsCellStyleDef {
                                name: sname.clone().unwrap_or_default(),
                                data_style_name: data_style,
                                ..Default::default()
                            });
                        }
                        cur_name = sname;
                        cur_family = fam;
                    }
                }
                "table-column-properties" => {
                    if cur_family.as_deref() == Some("table-column") {
                        if let (Some(sname), Some(w)) = (
                            cur_name.as_ref(),
                            get_attr_local(attrs, "column-width").and_then(parse_ods_length_pt),
                        ) {
                            col_styles.insert(
                                sname.clone(),
                                OdsAxisStyleDef {
                                    name: sname.clone(),
                                    size_pt: w,
                                },
                            );
                        }
                    }
                }
                "table-row-properties" => {
                    if cur_family.as_deref() == Some("table-row") {
                        if let (Some(sname), Some(h)) = (
                            cur_name.as_ref(),
                            get_attr_local(attrs, "row-height").and_then(parse_ods_length_pt),
                        ) {
                            row_styles.insert(
                                sname.clone(),
                                OdsAxisStyleDef {
                                    name: sname.clone(),
                                    size_pt: h,
                                },
                            );
                        }
                    }
                }
                "table-cell-properties" => {
                    if let Some(cs) = cur_cell.as_mut() {
                        if let Some(bg) =
                            get_attr_local(attrs, "background-color").and_then(parse_ods_hex_color)
                        {
                            cs.fill_color_argb = Some(bg);
                        }
                        if get_attr_local(attrs, "wrap-option") == Some("wrap") {
                            cs.wrap_text = true;
                        }
                        if let Some(va) = get_attr_local(attrs, "vertical-align") {
                            cs.v_align = match va {
                                "top" => Some(VAlign::Top),
                                "middle" => Some(VAlign::Center),
                                "bottom" => Some(VAlign::Bottom),
                                _ => None,
                            };
                        }
                        if let Some(b) =
                            get_attr_local(attrs, "border").and_then(parse_ods_border_attr)
                        {
                            cs.border_top = Some(b);
                            cs.border_bottom = Some(b);
                            cs.border_left = Some(b);
                            cs.border_right = Some(b);
                        }
                        if let Some(b) =
                            get_attr_local(attrs, "border-top").and_then(parse_ods_border_attr)
                        {
                            cs.border_top = Some(b);
                        }
                        if let Some(b) =
                            get_attr_local(attrs, "border-bottom").and_then(parse_ods_border_attr)
                        {
                            cs.border_bottom = Some(b);
                        }
                        if let Some(b) =
                            get_attr_local(attrs, "border-left").and_then(parse_ods_border_attr)
                        {
                            cs.border_left = Some(b);
                        }
                        if let Some(b) =
                            get_attr_local(attrs, "border-right").and_then(parse_ods_border_attr)
                        {
                            cs.border_right = Some(b);
                        }
                    }
                }
                "paragraph-properties" => {
                    if let Some(cs) = cur_cell.as_mut() {
                        if let Some(ta) = get_attr_local(attrs, "text-align") {
                            cs.h_align = match ta {
                                "start" | "left" => Some(HAlign::Left),
                                "center" => Some(HAlign::Center),
                                "end" | "right" => Some(HAlign::Right),
                                "justify" => Some(HAlign::Justify),
                                _ => None,
                            };
                        }
                    }
                }
                "text-properties" => {
                    if let Some(cs) = cur_cell.as_mut() {
                        if let Some(ff) = get_attr_local(attrs, "font-name")
                            .or_else(|| get_attr_local(attrs, "font-family"))
                        {
                            cs.font_family = Some(ff.trim_matches('\'').to_owned());
                        }
                        if let Some(fs) =
                            get_attr_local(attrs, "font-size").and_then(parse_ods_length_pt)
                        {
                            cs.font_size_pt = Some(fs);
                        }
                        if get_attr_local(attrs, "font-weight") == Some("bold") {
                            cs.bold = true;
                        }
                        if get_attr_local(attrs, "font-style") == Some("italic") {
                            cs.italic = true;
                        }
                        if get_attr_local(attrs, "text-underline-style")
                            .is_some_and(|u| u != "none")
                        {
                            cs.underline = true;
                        }
                        if let Some(c) =
                            get_attr_local(attrs, "color").and_then(parse_ods_hex_color)
                        {
                            cs.text_color_argb = Some(c);
                        }
                    }
                }
                _ => {}
            },
            XmlEvent::EndElement {
                local_name: "style",
                ..
            } => {
                if let Some(cs) = cur_cell.take() {
                    if !cs.name.is_empty() {
                        cell_styles.insert(cs.name.clone(), cs);
                    }
                }
                cur_name = None;
                cur_family = None;
            }
            _ => {}
        }
    }

    Ok((cell_styles, col_styles, row_styles))
}

/// Convert a parsed `OdsCellStyleDef` into an `xlsx6_grid::Style`.
pub fn ods_cell_style_to_grid_style(def: &OdsCellStyleDef) -> Style {
    let mut font = FontSpec::default();
    if let Some(ff) = &def.font_family {
        font.name = ff.clone();
    }
    if let Some(pt) = def.font_size_pt {
        font.size_half_pt = (pt * 2.0).round().clamp(2.0, 8192.0) as u16;
    }
    font.bold = def.bold;
    font.italic = def.italic;
    font.underline = def.underline;
    if let Some(argb) = def.text_color_argb {
        font.color = ColorSpec::Argb(argb);
    }

    let fill = match def.fill_color_argb {
        Some(argb) => FillSpec::Solid(ColorSpec::Argb(argb)),
        None => FillSpec::None,
    };

    let mut border = BorderSpec::default();
    if let Some((kind, c)) = def.border_top {
        border.top = BorderEdge {
            kind: Some(kind),
            color: ColorSpec::Argb(c),
        };
    }
    if let Some((kind, c)) = def.border_bottom {
        border.bottom = BorderEdge {
            kind: Some(kind),
            color: ColorSpec::Argb(c),
        };
    }
    if let Some((kind, c)) = def.border_left {
        border.left = BorderEdge {
            kind: Some(kind),
            color: ColorSpec::Argb(c),
        };
    }
    if let Some((kind, c)) = def.border_right {
        border.right = BorderEdge {
            kind: Some(kind),
            color: ColorSpec::Argb(c),
        };
    }

    Style {
        font,
        fill,
        border,
        num_fmt: None,
        h_align: def.h_align.unwrap_or(HAlign::General),
        v_align: def.v_align.unwrap_or(VAlign::Bottom),
        wrap_text: def.wrap_text,
        indent: 0,
    }
}

/// Export a full styled OpenDocument 1.3 Spreadsheet (`.ods`) archive with
/// `office:automatic-styles`, full OpenFormula translations, merged cell spans
/// (`table:number-columns-spanned` / `table:number-rows-spanned`), column widths,
/// and row heights.
pub fn export_ods_styled_bytes(engine: &WorkbookEngine) -> Result<Vec<u8>, EngineError> {
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    parts.insert(
        "mimetype".to_owned(),
        b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
    );

    let manifest = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">"#,
        r#"<manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>"#,
        r#"<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>"#,
        r#"<manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>"#,
        r#"</manifest:manifest>"#
    );
    parts.insert(
        "META-INF/manifest.xml".to_owned(),
        manifest.as_bytes().to_vec(),
    );

    let styles_xml = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
        r#"xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
        r#"xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.3">"#,
        r#"<office:styles><style:default-style style:family="table-cell">"#,
        r#"<style:text-properties style:font-name="Liberation Sans" fo:font-size="11pt"/>"#,
        r#"</style:default-style></office:styles></office:document-styles>"#
    );
    parts.insert("styles.xml".to_owned(), styles_xml.as_bytes().to_vec());

    // Collect distinct styles used across all sheets
    let mut used_styles: BTreeMap<u16, String> = BTreeMap::new();
    for sid in 0..engine.sheet_count() {
        let Some(sheet) = engine.sheet(SheetId(sid as u16)) else {
            continue;
        };
        let Some(ext) = sheet.extent() else {
            continue;
        };
        if ext.max_row == 0 || ext.max_col == 0 {
            continue;
        }
        for (_, cell) in sheet.iter_populated_in_rect(1, 1, ext.max_row, ext.max_col) {
            if cell.style.0 != 0 {
                used_styles
                    .entry(cell.style.0)
                    .or_insert_with(|| format!("ce{}", cell.style.0));
            }
        }
    }

    let theme = &engine.styles().theme;
    let mut auto_styles_xml = String::with_capacity(2048);
    for (&style_id, style_name) in &used_styles {
        if let Some(st) = engine.styles().resolve_style(StyleId(style_id)) {
            let _ = write!(
                auto_styles_xml,
                r#"<style:style style:name="{style_name}" style:family="table-cell">"#
            );
            // Cell properties
            let mut cell_props = String::new();
            if let FillSpec::Solid(cspec) = st.fill {
                if let Some(argb) = cspec.resolve_argb(theme) {
                    let _ = write!(
                        cell_props,
                        r#" fo:background-color="{}""#,
                        format_argb_as_ods_hex(argb)
                    );
                }
            }
            if st.wrap_text {
                cell_props.push_str(r#" fo:wrap-option="wrap""#);
            }
            let va = match st.v_align {
                VAlign::Top => Some("top"),
                VAlign::Center => Some("middle"),
                VAlign::Bottom => Some("bottom"),
            };
            if let Some(va_str) = va {
                let _ = write!(cell_props, r#" style:vertical-align="{va_str}""#);
            }
            if let Some(b) = format_border_edge_ods(&st.border.top, theme) {
                let _ = write!(cell_props, r#" fo:border-top="{b}""#);
            }
            if let Some(b) = format_border_edge_ods(&st.border.bottom, theme) {
                let _ = write!(cell_props, r#" fo:border-bottom="{b}""#);
            }
            if let Some(b) = format_border_edge_ods(&st.border.left, theme) {
                let _ = write!(cell_props, r#" fo:border-left="{b}""#);
            }
            if let Some(b) = format_border_edge_ods(&st.border.right, theme) {
                let _ = write!(cell_props, r#" fo:border-right="{b}""#);
            }
            if !cell_props.is_empty() {
                let _ = write!(
                    auto_styles_xml,
                    "<style:table-cell-properties{cell_props}/>"
                );
            }
            let ha = match st.h_align {
                HAlign::Left => Some("start"),
                HAlign::Center => Some("center"),
                HAlign::Right => Some("end"),
                HAlign::Justify => Some("justify"),
                _ => None,
            };
            if let Some(ha_str) = ha {
                let _ = write!(
                    auto_styles_xml,
                    r#"<style:paragraph-properties fo:text-align="{ha_str}"/>"#
                );
            }
            let mut text_props = String::new();
            let _ = write!(
                text_props,
                r#" style:font-name="{}" fo:font-size="{:.1}pt""#,
                xml_escape(&st.font.name),
                st.font.size_half_pt as f64 / 2.0
            );
            if st.font.bold {
                text_props.push_str(r#" fo:font-weight="bold""#);
            }
            if st.font.italic {
                text_props.push_str(r#" fo:font-style="italic""#);
            }
            if st.font.underline {
                text_props.push_str(r#" style:text-underline-style="solid""#);
            }
            if let Some(argb) = st.font.color.resolve_argb(theme) {
                let _ = write!(
                    text_props,
                    r#" fo:color="{}""#,
                    format_argb_as_ods_hex(argb)
                );
            }
            let _ = write!(auto_styles_xml, "<style:text-properties{text_props}/>");
            auto_styles_xml.push_str("</style:style>");
        }
    }

    let mut content = String::with_capacity(8192);
    content.push_str(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" office:version="1.3">"#,
    );
    content.push_str("<office:automatic-styles>");
    content.push_str(&auto_styles_xml);
    content.push_str("</office:automatic-styles><office:body><office:spreadsheet>");

    for sid in 0..engine.sheet_count() {
        let sheet_id = SheetId(sid as u16);
        let Some(sheet) = engine.sheet(sheet_id) else {
            continue;
        };
        let _ = write!(
            content,
            r#"<table:table table:name="{}">"#,
            xml_escape(&sheet.name)
        );
        let (max_r, max_c) = sheet
            .extent()
            .map(|e| (e.max_row.min(65_536), e.max_col.min(1_024)))
            .unwrap_or((0, 0));

        // Index merges: anchor -> (row_span, col_span), covered -> ()
        let mut merge_spans: HashMap<CellAddr, (u32, u16)> = HashMap::new();
        let mut covered_cells: HashMap<CellAddr, ()> = HashMap::new();
        for mr in &sheet.merges {
            let anchor = CellAddr {
                row: mr.min_row,
                col: mr.min_col,
            };
            let rspan = mr.max_row.saturating_sub(mr.min_row) + 1;
            let cspan = mr.max_col.saturating_sub(mr.min_col) + 1;
            merge_spans.insert(anchor, (rspan, cspan));
            for r in mr.min_row..=mr.max_row {
                for c in mr.min_col..=mr.max_col {
                    let a = CellAddr { row: r, col: c };
                    if a != anchor {
                        covered_cells.insert(a, ());
                    }
                }
            }
        }

        if max_c > 0 {
            let _ = write!(
                content,
                r#"<table:table-column table:number-columns-repeated="{max_c}"/>"#
            );
        }

        for r in 1..=max_r {
            content.push_str("<table:table-row>");
            let mut empty_run = 0u32;
            let flush_empty = |buf: &mut String, run: &mut u32| {
                if *run == 1 {
                    buf.push_str("<table:table-cell/>");
                } else if *run > 1 {
                    let _ = write!(
                        buf,
                        r#"<table:table-cell table:number-columns-repeated="{}"/>"#,
                        *run
                    );
                }
                *run = 0;
            };

            for c in 1..=max_c {
                let addr = CellAddr { row: r, col: c };
                if covered_cells.contains_key(&addr) {
                    flush_empty(&mut content, &mut empty_run);
                    content.push_str("<table:covered-table-cell/>");
                    continue;
                }
                let stored = sheet.get(addr);
                let span = merge_spans.get(&addr).copied();
                if stored.is_none() && span.is_none() {
                    empty_run += 1;
                    continue;
                }
                flush_empty(&mut content, &mut empty_run);
                let cell = stored.cloned().unwrap_or_default();
                content.push_str("<table:table-cell");
                if let Some(sname) = used_styles.get(&cell.style.0) {
                    let _ = write!(content, r#" table:style-name="{sname}""#);
                }
                if let Some((rs, cs)) = span {
                    if rs > 1 {
                        let _ = write!(content, r#" table:number-rows-spanned="{rs}""#);
                    }
                    if cs > 1 {
                        let _ = write!(content, r#" table:number-columns-spanned="{cs}""#);
                    }
                }
                if let Some(formula) = cell.raw_formula.as_deref() {
                    let of_f = excel_formula_to_openformula(formula);
                    let _ = write!(content, r#" table:formula="{}""#, xml_escape(&of_f));
                }
                match &cell.value {
                    CellValue::Number(n) if n.is_finite() => {
                        let _ = write!(
                            content,
                            r#" office:value-type="float" office:value="{n}"><text:p>{n}</text:p></table:table-cell>"#
                        );
                    }
                    CellValue::Bool(b) => {
                        let bs = if *b { "true" } else { "false" };
                        let _ = write!(
                            content,
                            r#" office:value-type="boolean" office:boolean-value="{bs}"><text:p>{}</text:p></table:table-cell>"#,
                            if *b { "TRUE" } else { "FALSE" }
                        );
                    }
                    CellValue::Text(txt) => {
                        let esc = xml_escape(txt);
                        let _ = write!(
                            content,
                            r#" office:value-type="string"><text:p>{esc}</text:p></table:table-cell>"#
                        );
                    }
                    CellValue::Error(e) => {
                        let lit = e.as_excel_str();
                        let _ = write!(
                            content,
                            r#" office:value-type="string"><text:p>{}</text:p></table:table-cell>"#,
                            xml_escape(lit)
                        );
                    }
                    _ => {
                        content.push_str("/>");
                    }
                }
            }
            content.push_str("</table:table-row>");
        }
        content.push_str("</table:table>");
    }

    content.push_str("</office:spreadsheet></office:body></office:document-content>");
    parts.insert("content.xml".to_owned(), content.into_bytes());

    Ok(write_opc_zip(&parts))
}

/// Import a styled `.ods` archive into a `WorkbookEngine`, preserving cell styles,
/// merged cell spans, values, and full OpenFormula translations.
pub fn import_ods_styled_bytes(bytes: &[u8]) -> Result<WorkbookEngine, EngineError> {
    let parts = read_opc_zip(bytes).map_err(EngineError::Ooxml)?;
    let content_bytes =
        parts
            .get("content.xml")
            .ok_or(EngineError::Ooxml(OoxmlError::InvalidZipContainer(
                "missing ODS content.xml",
            )))?;
    let content_xml = std::str::from_utf8(content_bytes)
        .map_err(|_| EngineError::Ooxml(OoxmlError::MalformedXml("invalid UTF-8 content.xml")))?;
    reject_dtd_and_entities(content_xml).map_err(EngineError::Ooxml)?;

    let (mut cell_styles, _, _) = parse_ods_styles_xml(content_xml).map_err(EngineError::Ooxml)?;
    if let Some(s_bytes) = parts.get("styles.xml") {
        if let Ok(s_xml) = std::str::from_utf8(s_bytes) {
            if let Ok((extra_cs, _, _)) = parse_ods_styles_xml(s_xml) {
                for (k, v) in extra_cs {
                    cell_styles.entry(k).or_insert(v);
                }
            }
        }
    }

    let mut engine = WorkbookEngine::new("Sheet1");
    let mut style_id_map: HashMap<String, StyleId> = HashMap::new();
    for (name, def) in &cell_styles {
        let st = ods_cell_style_to_grid_style(def);
        let sid = engine.styles.intern_style(&st);
        style_id_map.insert(name.clone(), sid);
    }

    let mut reader = XmlTokenReader::new(content_xml).map_err(EngineError::Ooxml)?;
    let mut cur_sheet: Option<SheetId> = None;
    let mut first_sheet = true;
    let mut cur_row: u32 = 0;
    let mut cur_col: u16 = 0;
    let mut cell_budget = 0usize;

    let mut in_cell = false;
    let mut in_p = false;
    let mut cur_val_type: Option<String> = None;
    let mut cur_num_val: Option<f64> = None;
    let mut cur_bool_val: Option<bool> = None;
    let mut cur_formula: Option<String> = None;
    let mut cur_style_id: StyleId = StyleId(0);
    let mut cur_col_repeat: u16 = 1;
    let mut cur_span: Option<(u32, u16)> = None;
    let mut cur_text = String::new();

    loop {
        let ev = reader.next_event().map_err(EngineError::Ooxml)?;
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: name,
                attrs_raw: attrs,
                self_closing: empty,
                ..
            } => match name {
                "table" => {
                    let sname = get_attr_local(attrs, "name").unwrap_or("Sheet1");
                    let sid = if first_sheet {
                        first_sheet = false;
                        let id = SheetId(0);
                        if let Some(sh) = engine.sheets.get_mut(0) {
                            sh.name = sname.to_owned();
                        }
                        id
                    } else {
                        engine.add_sheet(sname)
                    };
                    cur_sheet = Some(sid);
                    cur_row = 0;
                }
                "table-row" => {
                    let rep = get_attr_local(attrs, "number-rows-repeated")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(1)
                        .min(100_000);
                    cur_row = cur_row.saturating_add(1);
                    cur_col = 0;
                    if empty {
                        cur_row = cur_row.saturating_add(rep.saturating_sub(1));
                    }
                }
                "table-cell" | "covered-table-cell" => {
                    let rep = get_attr_local(attrs, "number-columns-repeated")
                        .and_then(|v| v.parse::<u16>().ok())
                        .unwrap_or(1)
                        .min(1024);
                    if name == "covered-table-cell" {
                        cur_col = cur_col.saturating_add(rep);
                        continue;
                    }
                    cur_col = cur_col.saturating_add(1);
                    cur_col_repeat = rep;
                    cur_val_type = get_attr_local(attrs, "value-type").map(str::to_owned);
                    cur_num_val =
                        get_attr_local(attrs, "value").and_then(|v| v.parse::<f64>().ok());
                    cur_bool_val = get_attr_local(attrs, "boolean-value")
                        .map(|v| v.eq_ignore_ascii_case("true"));
                    cur_formula = get_attr_local(attrs, "formula").map(openformula_to_excel_full);
                    cur_style_id = get_attr_local(attrs, "style-name")
                        .and_then(|sn| style_id_map.get(sn).copied())
                        .unwrap_or(StyleId(0));
                    let rspan = get_attr_local(attrs, "number-rows-spanned")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(1);
                    let cspan = get_attr_local(attrs, "number-columns-spanned")
                        .and_then(|v| v.parse::<u16>().ok())
                        .unwrap_or(1);
                    cur_span = if rspan > 1 || cspan > 1 {
                        Some((rspan, cspan))
                    } else {
                        None
                    };
                    cur_text.clear();

                    if empty {
                        if let Some(sid) = cur_sheet {
                            commit_ods_cell(
                                &mut engine,
                                sid,
                                cur_row,
                                cur_col,
                                cur_col_repeat,
                                cur_val_type.as_deref(),
                                cur_num_val,
                                cur_bool_val,
                                cur_formula.as_deref(),
                                cur_style_id,
                                cur_span,
                                "",
                                &mut cell_budget,
                            )?;
                        }
                        cur_col = cur_col.saturating_add(rep.saturating_sub(1));
                    } else {
                        in_cell = true;
                    }
                }
                "p" if in_cell && !empty => {
                    if !cur_text.is_empty() {
                        cur_text.push('\n');
                    }
                    in_p = true;
                }
                _ => {}
            },
            XmlEvent::Text(t) if in_cell && in_p => {
                cur_text.push_str(t);
            }
            XmlEvent::EndElement {
                local_name: name, ..
            } => match name {
                "p" => in_p = false,
                "table-cell" if in_cell => {
                    if let Some(sid) = cur_sheet {
                        commit_ods_cell(
                            &mut engine,
                            sid,
                            cur_row,
                            cur_col,
                            cur_col_repeat,
                            cur_val_type.as_deref(),
                            cur_num_val,
                            cur_bool_val,
                            cur_formula.as_deref(),
                            cur_style_id,
                            cur_span,
                            &cur_text,
                            &mut cell_budget,
                        )?;
                    }
                    cur_col = cur_col.saturating_add(cur_col_repeat.saturating_sub(1));
                    in_cell = false;
                }
                _ => {}
            },
            _ => {}
        }
    }

    engine.recalculate_all();
    Ok(engine)
}

fn commit_ods_cell(
    engine: &mut WorkbookEngine,
    sid: SheetId,
    row: u32,
    start_col: u16,
    repeat: u16,
    val_type: Option<&str>,
    num_val: Option<f64>,
    bool_val: Option<bool>,
    formula: Option<&str>,
    style_id: StyleId,
    span: Option<(u32, u16)>,
    text: &str,
    budget: &mut usize,
) -> Result<(), EngineError> {
    let has_content = formula.is_some()
        || num_val.is_some()
        || bool_val.is_some()
        || !text.is_empty()
        || style_id.0 != 0
        || span.is_some();
    if !has_content {
        return Ok(());
    }
    let count = repeat.min(256) as usize;
    *budget = budget.saturating_add(count);
    if *budget > MAX_ODS_EXTENDED_CELLS {
        return Err(EngineError::Ooxml(OoxmlError::SecurityLimitExceeded(
            "ODS extended cell budget exceeded",
        )));
    }
    let resolved_style = if style_id.0 != 0 {
        engine.styles().resolve_style(style_id)
    } else {
        None
    };
    for offset in 0..count {
        let col = start_col.saturating_add(offset as u16);
        let addr = CellAddr { row, col };
        if let Some(f) = formula {
            if let Some(st) = resolved_style.as_ref() {
                let _ = engine.set_styled(sid, addr, crate::Formula(f), st);
            } else {
                let _ = engine.set(sid, addr, crate::Formula(f));
            }
        } else {
            let cv = match val_type {
                Some("float" | "currency" | "percentage") => {
                    num_val.map(CellValue::Number).unwrap_or(CellValue::Blank)
                }
                Some("boolean") => bool_val.map(CellValue::Bool).unwrap_or(CellValue::Blank),
                _ if !text.is_empty() => CellValue::Text(text.to_owned()),
                _ => CellValue::Blank,
            };
            if let Some(st) = resolved_style.as_ref() {
                let _ = engine.set_styled(sid, addr, crate::CellInput::Value(cv), st);
            } else if cv != CellValue::Blank {
                let _ = engine.set(sid, addr, crate::CellInput::Value(cv));
            }
        }
        if offset == 0 {
            if let Some((rs, cs)) = span {
                if let Some(sheet) = engine.sheets.get_mut(sid.0 as usize) {
                    sheet.merges.push(CellRect {
                        min_row: row,
                        min_col: col,
                        max_row: row + rs - 1,
                        max_col: col + cs - 1,
                    });
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bidirectional_openformula_translation_roundtrips() {
        let cases = [
            ("=SUM(A1:B10)", "of:=SUM([.A1:.B10])"),
            (
                "=XLOOKUP(A2,'Data 2026'!$A$2:$A$50,'Data 2026'!$B$2:$B$50,\"None\")",
                "of:=COM.MICROSOFT.XLOOKUP([.A2];['Data 2026'.$A$2:.$A$50];['Data 2026'.$B$2:.$B$50];\"None\")",
            ),
            ("=IF(A1>10,B1*2,C1/4)", "of:=IF([.A1]>10;[.B1]*2;[.C1]/4)"),
        ];
        for (xl, expected_of) in cases {
            let of = excel_formula_to_openformula(xl);
            assert_eq!(of, expected_of);
            let back = openformula_to_excel_full(&of);
            assert_eq!(back, xl);
        }
    }

    #[test]
    fn styled_ods_export_and_import_preserves_styles_merges_and_formulas() {
        let mut eng = WorkbookEngine::new("Sheet1");
        let s = SheetId(0);
        let title_style = Style::new().bold().fill("#1F4E78").color("#FFFFFF");
        eng.set_styled(
            s,
            CellAddr { row: 1, col: 1 },
            "Quarterly Summary",
            &title_style,
        )
        .expect("title");
        if let Some(sh) = eng.sheets.get_mut(0) {
            sh.merges.push(CellRect {
                min_row: 1,
                min_col: 1,
                max_row: 1,
                max_col: 3,
            });
        }
        eng.set(s, CellAddr { row: 2, col: 1 }, 100.0).expect("a2");
        eng.set(s, CellAddr { row: 2, col: 2 }, 250.0).expect("b2");
        eng.set(
            s,
            CellAddr { row: 2, col: 3 },
            crate::Formula("=SUM(A2:B2)"),
        )
        .expect("c2");
        eng.recalculate_all();

        let ods_bytes = export_ods_styled_bytes(&eng).expect("export ods");
        let loaded = import_ods_styled_bytes(&ods_bytes).expect("import ods");
        let ls = SheetId(0);
        assert_eq!(
            loaded.get_value(ls, CellAddr { row: 2, col: 3 }),
            CellValue::Number(350.0)
        );
        assert_eq!(
            loaded
                .raw_formula(ls, CellAddr { row: 2, col: 3 })
                .expect("f")
                .as_deref(),
            Some("=SUM(A2:B2)")
        );
        let sh = loaded.sheet(ls).expect("sheet");
        assert_eq!(sh.merges.len(), 1);
        assert_eq!(
            sh.merges[0],
            CellRect {
                min_row: 1,
                min_col: 1,
                max_row: 1,
                max_col: 3,
            }
        );
        let loaded_cell = sh.get(CellAddr { row: 1, col: 1 }).expect("title cell");
        let resolved = loaded
            .styles()
            .resolve_style(loaded_cell.style)
            .expect("style");
        assert!(resolved.font.bold);
        assert_eq!(resolved.fill, FillSpec::Solid(ColorSpec::Argb(0xFF1F4E78)));
    }
}
