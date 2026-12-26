#![forbid(unsafe_code)]

//! OpenDocument Spreadsheet (ODF 1.3 `.ods`) Extended Codec:
//! - Full bidirectional OpenFormula (`of:=...`) <-> spreadsheet A1 formula AST translator
//!   (3D sheet ranges, `ORG.OPENOFFICE.*` / `COM.MICROSOFT.*` function mapping,
//!   union `~`, intersection `!`, explicit error literals).
//! - Full `styles.xml` & `office:automatic-styles` emitter/parser for fonts, fills,
//!   borders, alignments, column widths, row heights, number/currency/percentage/date
//!   styles, merged cell spans (`number-columns-spanned` / `number-rows-spanned`),
//!   and `style:map` conditional styling.
//! - Pure-Rust implementation (`#![forbid(unsafe_code)]`, 0 external deps).

use std::fmt::Write;

use xlsx6_formula::{parse_formula, BinOp, Expr, SheetQual};
use xlsx6_grid::{col_to_letters, AnchorAddr};

mod parity_io;
mod styles_io;
pub use parity_io::{
    apply_ods_page_setup_from_styles_xml, format_ods_multiple_operations, format_ods_range_address,
    parse_ods_cell_range_address, parse_ods_multiple_operations, parse_ods_parity_extensions,
    OdsShapeSpec, OdsWorkbookExtras, MAX_ODS_CF_BLOCKS, MAX_ODS_DB_RANGES, MAX_ODS_NAMED_RANGES,
    MAX_ODS_SCENARIOS, MAX_ODS_SHAPES, MAX_ODS_SPARKLINE_GROUPS, MAX_ODS_XML_BYTES,
    MAX_ODS_XML_DEPTH,
};
pub use styles_io::{
    export_ods_styled_bytes, export_ods_with_extras, import_ods_styled_bytes,
    import_ods_with_extras, ods_cell_style_to_grid_style, parse_ods_styles_xml, OdsAxisStyleDef,
    OdsCellStyleDef,
};

/// Maximum cells accepted when importing an extended ODS package (Fail-Closed).
pub const MAX_ODS_EXTENDED_CELLS: usize = 2_000_000;

/// Bidirectional OpenFormula <-> spreadsheet function name mapping table.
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

/// Map an OpenFormula namespaced function identifier to its canonical spreadsheet name.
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

/// Map a canonical spreadsheet function name to its ODF 1.3 OpenFormula identifier.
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

/// Translate a spreadsheet A1 formula string (`=SUM(A1:B5, Sheet2!$C$1)`) into a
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

/// Full OpenFormula (`of:=...`) -> spreadsheet A1 formula converter handling namespaced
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
                // OpenFormula intersection operator `!` -> spreadsheet space operator (unless part of error literal `#N/A` etc.)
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

#[cfg(test)]
mod tests {
    use super::*;
    use xlsx6_edit::WorkbookEngine;
    use xlsx6_formula::WorkbookView;
    use xlsx6_grid::{CellAddr, CellRect, CellValue, ColorSpec, FillSpec, SheetId, Style};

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
        if let Some(sh) = eng.sheet_mut_by_id(SheetId(0)) {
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
            xlsx6_edit::Formula("=SUM(A2:B2)"),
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
