#![forbid(unsafe_code)]

//! Extended OpenDocument 1.3 (`.ods`) parity metadata codecs with Fail-Closed caps:
//! conditional formatting (`calcext:conditional-formats` & `style:map`), autofilters & tables
//! (`table:database-ranges`), sparklines (`calcext:sparkline-groups`), shapes (`draw:custom-shape`),
//! page setup (`style:page-layout` & `<style:master-page>`), scenarios (`table:scenario`),
//! data tables (`of:MULTIPLE.OPERATIONS`), vertical text (`style:direction="ttb"`), and
//! named ranges (`table:named-expressions`).

use std::collections::BTreeSet;
use std::fmt::Write;

use xlsx6_edit::{
    DataTableFormulaSpec, ScenarioCellEntry, ScenarioSpec, SparklineGroupSpec, SparklineItemSpec,
    SparklineKind, WorkbookEngine,
};
use xlsx6_formula::WorkbookView;
use xlsx6_grid::{
    AutoFilterSpec, CellAddr, CellIsOperator, CellRect, CellValue, CfRule, CfRuleKind,
    ConditionalFormattingBlock, DefinedNameRecord, HeaderFooterSpec, PageMargins, PageOrientation,
    PageSetup, SheetId, Sqref,
};
use xlsx6_ooxml::{
    get_attr_local, reject_dtd_and_entities, xml_escape, xml_unescape, OoxmlError, XmlEvent,
    XmlTokenReader,
};

use super::styles_io::parse_ods_length_pt;
use super::{excel_formula_to_openformula, openformula_to_excel_full};

/// Fail-Closed cap on individual ODS XML stream bytes (32 MiB).
pub const MAX_ODS_XML_BYTES: usize = 32 * 1024 * 1024;
/// Fail-Closed cap on ODS XML nesting depth.
pub const MAX_ODS_XML_DEPTH: usize = 64;
/// Fail-Closed cap on ODS named ranges / expressions.
pub const MAX_ODS_NAMED_RANGES: usize = 2_048;
/// Fail-Closed cap on ODS conditional formatting blocks per sheet.
pub const MAX_ODS_CF_BLOCKS: usize = 512;
/// Fail-Closed cap on ODS database ranges (tables / autofilters).
pub const MAX_ODS_DB_RANGES: usize = 512;
/// Fail-Closed cap on ODS sparkline groups per sheet.
pub const MAX_ODS_SPARKLINE_GROUPS: usize = 512;
/// Fail-Closed cap on ODS custom shapes per workbook.
pub const MAX_ODS_SHAPES: usize = 1_024;
/// Fail-Closed cap on ODS scenarios per workbook.
pub const MAX_ODS_SCENARIOS: usize = 512;

/// Parsed or emitted `draw:custom-shape` anchored on a worksheet.
#[derive(Debug, Clone, PartialEq)]
pub struct OdsShapeSpec {
    pub sheet: SheetId,
    pub name: String,
    pub shape_type: String,
    pub text: String,
    pub x_pt: f64,
    pub y_pt: f64,
    pub width_pt: f64,
    pub height_pt: f64,
}

/// Auxiliary ODS features (shapes and vertical-text cells) preserved alongside [`WorkbookEngine`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OdsWorkbookExtras {
    pub shapes: Vec<OdsShapeSpec>,
    pub vertical_text_cells: BTreeSet<(SheetId, CellAddr)>,
}

/// Parses an ODF cell/range address such as `Sheet1.A1:B5`, `$Sheet1.$A$1:.$B$5`, or `A1:B5`.
pub fn parse_ods_cell_range_address(
    raw: &str,
    sheets: &WorkbookEngine,
    default_sheet: SheetId,
) -> Option<(SheetId, CellRect)> {
    let trimmed = raw.trim().trim_matches(|c| c == '[' || c == ']');
    if trimmed.is_empty() {
        return None;
    }
    let (lhs, rhs_opt) = match trimmed.split_once(':') {
        Some((l, r)) => (l.trim(), Some(r.trim())),
        None => (trimmed, None),
    };
    let (sid, a1) = parse_ods_single_addr(lhs, sheets, default_sheet)?;
    let a2 = match rhs_opt {
        Some(r) => parse_ods_single_addr(r, sheets, sid)?.1,
        None => a1,
    };
    Some((
        sid,
        CellRect {
            min_row: a1.row.min(a2.row),
            max_row: a1.row.max(a2.row),
            min_col: a1.col.min(a2.col),
            max_col: a1.col.max(a2.col),
        },
    ))
}

fn parse_ods_single_addr(
    tok: &str,
    sheets: &WorkbookEngine,
    default_sheet: SheetId,
) -> Option<(SheetId, CellAddr)> {
    let clean = tok.trim();
    let (sheet_part, cell_part) = match clean.rfind('.') {
        Some(dot) => (&clean[..dot], &clean[dot + 1..]),
        None => ("", clean),
    };
    let s_unquoted = sheet_part
        .trim()
        .trim_start_matches('$')
        .trim_matches('\'')
        .replace("''", "'");
    let sid = if s_unquoted.is_empty() {
        default_sheet
    } else {
        sheets
            .sheet_id_by_name(&s_unquoted)
            .unwrap_or(default_sheet)
    };
    let a1_clean = cell_part.replace('$', "");
    let addr = CellAddr::from_a1(a1_clean.trim()).ok()?;
    Some((sid, addr))
}

/// Formats `(sheet_name, rect)` as an ODF range address `SheetName.A1:B5`.
pub fn format_ods_range_address(sheet_name: &str, rect: CellRect) -> String {
    let quoted = if sheet_name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !sheet_name.is_empty()
    {
        sheet_name.to_owned()
    } else {
        format!("'{}'", sheet_name.replace('\'', "''"))
    };
    let tl = CellAddr {
        row: rect.min_row,
        col: rect.min_col,
    }
    .to_a1();
    if rect.min_row == rect.max_row && rect.min_col == rect.max_col {
        format!("{quoted}.{tl}")
    } else {
        let br = CellAddr {
            row: rect.max_row,
            col: rect.max_col,
        }
        .to_a1();
        format!("{quoted}.{tl}:{quoted}.{br}")
    }
}

/// Translates `=TABLE(r1,r2)` to OpenFormula `of:=MULTIPLE.OPERATIONS(...)` if applicable.
pub fn format_ods_multiple_operations(spec: &DataTableFormulaSpec, anchor: CellAddr) -> String {
    let formula_addr = CellAddr {
        row: anchor.row.saturating_sub(1).max(1),
        col: anchor.col.saturating_sub(1).max(1),
    }
    .to_a1();
    match (spec.r1, spec.r2) {
        (Some(r1), Some(r2)) if spec.dt2d => format!(
            "of:=MULTIPLE.OPERATIONS([.${}];[.${}];[.${}];[.${}];[.${}])",
            formula_addr,
            r1.to_a1(),
            CellAddr {
                row: anchor.row,
                col: anchor.col.saturating_sub(1).max(1),
            }
            .to_a1(),
            r2.to_a1(),
            CellAddr {
                row: anchor.row.saturating_sub(1).max(1),
                col: anchor.col,
            }
            .to_a1(),
        ),
        (Some(r1), _) => format!(
            "of:=MULTIPLE.OPERATIONS([.${}];[.${}];[.${}])",
            formula_addr,
            r1.to_a1(),
            if spec.dtr {
                CellAddr {
                    row: anchor.row.saturating_sub(1).max(1),
                    col: anchor.col,
                }
                .to_a1()
            } else {
                CellAddr {
                    row: anchor.row,
                    col: anchor.col.saturating_sub(1).max(1),
                }
                .to_a1()
            }
        ),
        _ => "of:=MULTIPLE.OPERATIONS([.$A$1];[.$A$1];[.$A$1])".to_owned(),
    }
}

/// Attempts to parse an OpenFormula `MULTIPLE.OPERATIONS(f; r1; v1 [; r2; v2])` into a `DataTableFormulaSpec`.
pub fn parse_ods_multiple_operations(
    raw_formula: &str,
    anchor: CellAddr,
) -> Option<DataTableFormulaSpec> {
    let upper = raw_formula.to_ascii_uppercase();
    let idx = upper.find("MULTIPLE.OPERATIONS(")?;
    let inner_start = idx + "MULTIPLE.OPERATIONS(".len();
    let inner_end = raw_formula[inner_start..].rfind(')')? + inner_start;
    let args: Vec<&str> = raw_formula[inner_start..inner_end]
        .split([';', ','])
        .map(str::trim)
        .collect();
    if args.len() != 3 && args.len() != 5 {
        return None;
    }
    let parse_arg_addr = |s: &str| -> Option<CellAddr> {
        let stripped = s
            .trim()
            .trim_matches(|c| c == '[' || c == ']')
            .rsplit('.')
            .next()
            .unwrap_or("")
            .replace('$', "");
        CellAddr::from_a1(stripped.trim()).ok()
    };
    let r1 = parse_arg_addr(args[1])?;
    let r2 = if args.len() == 5 {
        parse_arg_addr(args[3])
    } else {
        None
    };
    let dt2d = r2.is_some();
    let v1 = parse_arg_addr(args[2]);
    let dtr = !dt2d && v1.is_some_and(|v| v.row < anchor.row);
    Some(DataTableFormulaSpec {
        ref_range: CellRect::single(anchor),
        dt2d,
        dtr,
        r1: Some(r1),
        r2,
    })
}

/// Emits `<office:document-styles>` including `<style:page-layout>` (orientation, margins, scale)
/// and `<style:master-page>` (`<style:header>`, `<style:footer>`) for every worksheet.
pub fn write_ods_styles_xml(engine: &WorkbookEngine) -> String {
    let mut xml = String::with_capacity(2048);
    xml.push_str(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.3">"#,
    );
    xml.push_str(
        r#"<office:styles><style:default-style style:family="table-cell"><style:text-properties style:font-name="Liberation Sans" fo:font-size="11pt"/></style:default-style></office:styles>"#,
    );
    xml.push_str("<office:automatic-styles>");
    for sid in 0..engine.sheet_count() {
        let Some(sh) = engine.sheet(SheetId(sid as u16)) else {
            continue;
        };
        let orient = match sh.page_setup.as_ref().map(|p| p.orientation) {
            Some(PageOrientation::Landscape) => "landscape",
            _ => "portrait",
        };
        let m = sh.page_margins;
        let _ = write!(
            xml,
            r#"<style:page-layout style:name="pm{sid}"><style:page-layout-properties style:print-orientation="{orient}" fo:margin-left="{:.3}in" fo:margin-right="{:.3}in" fo:margin-top="{:.3}in" fo:margin-bottom="{:.3}in""#,
            m.left, m.right, m.top, m.bottom
        );
        if let Some(pct) = sh.page_scale_pct {
            let _ = write!(xml, r#" style:scale-to="{pct}%""#);
        }
        if let Some(ps) = &sh.page_setup {
            if ps.fit_to_page {
                let _ = write!(
                    xml,
                    r#" style:scale-to-X="{}" style:scale-to-Y="{}""#,
                    ps.fit_to_width, ps.fit_to_height
                );
            }
        }
        xml.push_str("/></style:page-layout>");
    }
    xml.push_str("</office:automatic-styles><office:master-styles>");
    for sid in 0..engine.sheet_count() {
        let Some(sh) = engine.sheet(SheetId(sid as u16)) else {
            continue;
        };
        let _ = write!(
            xml,
            r#"<style:master-page style:name="mp{sid}" style:page-layout-name="pm{sid}">"#
        );
        if let Some(hf) = &sh.header_footer {
            if let Some(hdr) = &hf.odd_header {
                let _ = write!(
                    xml,
                    "<style:header><text:p>{}</text:p></style:header>",
                    xml_escape(hdr)
                );
            }
            if let Some(ftr) = &hf.odd_footer {
                let _ = write!(
                    xml,
                    "<style:footer><text:p>{}</text:p></style:footer>",
                    xml_escape(ftr)
                );
            }
        }
        xml.push_str("</style:master-page>");
    }
    xml.push_str("</office:master-styles></office:document-styles>");
    xml
}

/// Emits `<table:shapes>`, `<calcext:conditional-formats>`, and `<calcext:sparkline-groups>`
/// inside a `<table:table>` element.
pub fn write_sheet_ods_extensions(
    buf: &mut String,
    engine: &WorkbookEngine,
    sid: SheetId,
    extras: &OdsWorkbookExtras,
) {
    let Some(sheet) = engine.sheet(sid) else {
        return;
    };

    // 1. Custom shapes (<table:shapes><draw:custom-shape ...>)
    let sheet_shapes: Vec<&OdsShapeSpec> =
        extras.shapes.iter().filter(|s| s.sheet == sid).collect();
    if !sheet_shapes.is_empty() {
        buf.push_str("<table:shapes>");
        for sh in sheet_shapes.iter().take(MAX_ODS_SHAPES) {
            let _ = write!(
                buf,
                r#"<draw:custom-shape draw:name="{}" svg:x="{:.2}pt" svg:y="{:.2}pt" svg:width="{:.2}pt" svg:height="{:.2}pt">"#,
                xml_escape(&sh.name),
                sh.x_pt,
                sh.y_pt,
                sh.width_pt,
                sh.height_pt,
            );
            if !sh.text.is_empty() {
                let _ = write!(buf, "<text:p>{}</text:p>", xml_escape(&sh.text));
            }
            let _ = write!(
                buf,
                r#"<draw:enhanced-geometry draw:type="{}"/></draw:custom-shape>"#,
                xml_escape(&sh.shape_type)
            );
        }
        buf.push_str("</table:shapes>");
    }

    // 2. Conditional formatting (<calcext:conditional-formats>)
    if !sheet.conditional_formats.is_empty() {
        buf.push_str("<calcext:conditional-formats>");
        for block in sheet.conditional_formats.iter().take(MAX_ODS_CF_BLOCKS) {
            let target_range = block
                .sqref
                .0
                .iter()
                .map(|r| format_ods_range_address(&sheet.name, *r))
                .collect::<Vec<_>>()
                .join(" ");
            let _ = write!(
                buf,
                r#"<calcext:conditional-format calcext:target-range-address="{}">"#,
                xml_escape(&target_range)
            );
            for rule in &block.rules {
                let value_attr = match &rule.kind {
                    CfRuleKind::CellIs { operator, formulas } => {
                        let op_s = match operator {
                            CellIsOperator::GreaterThan => ">",
                            CellIsOperator::GreaterThanOrEqual => ">=",
                            CellIsOperator::LessThan => "<",
                            CellIsOperator::LessThanOrEqual => "<=",
                            CellIsOperator::Equal => "=",
                            CellIsOperator::NotEqual => "!=",
                            CellIsOperator::Between => "between",
                            CellIsOperator::NotBetween => "not-between",
                        };
                        let f0 = formulas.first().map(String::as_str).unwrap_or("0");
                        if matches!(
                            operator,
                            CellIsOperator::Between | CellIsOperator::NotBetween
                        ) {
                            let f1 = formulas.get(1).map(String::as_str).unwrap_or("0");
                            format!("{op_s}({f0},{f1})")
                        } else {
                            format!("{op_s}{f0}")
                        }
                    }
                    CfRuleKind::Expression { formula } => {
                        format!("formula-is({formula})")
                    }
                    CfRuleKind::DuplicateValues => "duplicate".to_owned(),
                    CfRuleKind::UniqueValues => "unique".to_owned(),
                    _ => "formula-is(TRUE)".to_owned(),
                };
                let _ = write!(
                    buf,
                    r#"<calcext:condition calcext:value="{}" calcext:apply-style-name="ce_cf_{}"/>"#,
                    xml_escape(&value_attr),
                    rule.priority
                );
            }
            buf.push_str("</calcext:conditional-format>");
        }
        buf.push_str("</calcext:conditional-formats>");
    }

    // 3. Sparklines (<calcext:sparkline-groups>)
    if let Ok(groups) = engine.sparkline_groups(sid) {
        if !groups.is_empty() {
            buf.push_str("<calcext:sparkline-groups>");
            for grp in groups.iter().take(MAX_ODS_SPARKLINE_GROUPS) {
                let kind_s = grp.kind.ooxml_str();
                let _ = write!(
                    buf,
                    r#"<calcext:sparkline-group calcext:type="{kind_s}" calcext:markers="{}" calcext:high="{}" calcext:low="{}"><calcext:sparklines>"#,
                    grp.show_markers, grp.show_high, grp.show_low
                );
                for item in &grp.items {
                    let data_sheet_name = item.data_sheet.as_deref().unwrap_or(&sheet.name);
                    let data_addr = format_ods_range_address(data_sheet_name, item.data_rect);
                    let loc_addr =
                        format_ods_range_address(&sheet.name, CellRect::single(item.location));
                    let _ = write!(
                        buf,
                        r#"<calcext:sparkline calcext:cell-address="{}" calcext:data-range="{}"/>"#,
                        xml_escape(&loc_addr),
                        xml_escape(&data_addr)
                    );
                }
                buf.push_str("</calcext:sparklines></calcext:sparkline-group>");
            }
            buf.push_str("</calcext:sparkline-groups>");
        }
    }
}

/// Emits workbook-level ODS sections (`<table:table>` scenarios, `<table:named-expressions>`,
/// and `<table:database-ranges>` for tables + autofilters) right before `</office:spreadsheet>`.
pub fn write_workbook_ods_extensions(buf: &mut String, engine: &WorkbookEngine) {
    // 1. Scenarios as ODF scenario tables (<table:table table:name="..."><table:scenario .../>...)
    for sc in engine.scenarios().into_iter().take(MAX_ODS_SCENARIOS) {
        let mut ranges_str = String::new();
        for (idx, cell) in sc.changing_cells.iter().enumerate() {
            if idx > 0 {
                ranges_str.push(' ');
            }
            let sname = engine
                .sheet(cell.sheet)
                .map(|s| s.name.as_str())
                .unwrap_or("Sheet1");
            ranges_str.push_str(&format_ods_range_address(
                sname,
                CellRect::single(cell.addr),
            ));
        }
        let _ = write!(
            buf,
            r#"<table:table table:name="{}"><table:scenario table:scenario-ranges="{}" table:comment="{}" table:is-active="false" table:protected="{}"/>"#,
            xml_escape(&sc.name),
            xml_escape(&ranges_str),
            xml_escape(&sc.comment),
            sc.locked
        );
        for cell in &sc.changing_cells {
            buf.push_str("<table:table-row><table:table-cell");
            match &cell.value {
                CellValue::Number(n) if n.is_finite() => {
                    let _ = write!(
                        buf,
                        r#" office:value-type="float" office:value="{n}"><text:p>{n}</text:p></table:table-cell>"#
                    );
                }
                CellValue::Text(s) => {
                    let _ = write!(
                        buf,
                        r#" office:value-type="string"><text:p>{}</text:p></table:table-cell>"#,
                        xml_escape(s)
                    );
                }
                CellValue::Bool(b) => {
                    let _ = write!(
                        buf,
                        r#" office:value-type="boolean" office:boolean-value="{}"><text:p>{}</text:p></table:table-cell>"#,
                        if *b { "true" } else { "false" },
                        if *b { "TRUE" } else { "FALSE" }
                    );
                }
                _ => buf.push_str("/>"),
            }
            buf.push_str("</table:table-row>");
        }
        buf.push_str("</table:table>");
    }

    // 2. Named ranges / expressions (<table:named-expressions>)
    let names = engine.defined_name_records();
    if !names.is_empty() {
        buf.push_str("<table:named-expressions>");
        for rec in names.iter().take(MAX_ODS_NAMED_RANGES) {
            let of_expr = excel_formula_to_openformula(&rec.formula);
            let _ = write!(
                buf,
                r#"<table:named-expression table:name="{}" table:expression="{}"/>"#,
                xml_escape(&rec.name),
                xml_escape(&of_expr)
            );
        }
        buf.push_str("</table:named-expressions>");
    }

    // 3. Database ranges for tables and autofilters (<table:database-ranges>)
    let mut db_entries = String::new();
    let mut emitted = 0usize;
    for tbl in engine.tables() {
        if emitted >= MAX_ODS_DB_RANGES {
            break;
        }
        let sname = engine
            .sheet(tbl.sheet_id)
            .map(|s| s.name.as_str())
            .unwrap_or("Sheet1");
        let target = format_ods_range_address(sname, tbl.rect);
        let has_af = engine
            .sheet(tbl.sheet_id)
            .and_then(|s| s.auto_filter.as_ref())
            .is_some_and(|af| af.range == tbl.rect);
        let _ = write!(
            db_entries,
            r#"<table:database-range table:name="{}" table:target-range-address="{}" table:display-filter-buttons="{}" table:contains-header="{}"/>"#,
            xml_escape(&tbl.name),
            xml_escape(&target),
            has_af,
            tbl.header_rows > 0
        );
        emitted += 1;
    }
    for sid in 0..engine.sheet_count() {
        if emitted >= MAX_ODS_DB_RANGES {
            break;
        }
        let sheet_id = SheetId(sid as u16);
        let Some(sh) = engine.sheet(sheet_id) else {
            continue;
        };
        let Some(af) = &sh.auto_filter else {
            continue;
        };
        let covered_by_table = engine
            .tables()
            .iter()
            .any(|t| t.sheet_id == sheet_id && t.rect == af.range);
        if covered_by_table {
            continue;
        }
        let target = format_ods_range_address(&sh.name, af.range);
        let _ = write!(
            db_entries,
            r#"<table:database-range table:name="__AutoFilter_{sid}" table:target-range-address="{}" table:display-filter-buttons="true"/>"#,
            xml_escape(&target)
        );
        emitted += 1;
    }
    if !db_entries.is_empty() {
        let _ = write!(
            buf,
            "<table:database-ranges>{db_entries}</table:database-ranges>"
        );
    }
}

/// Parses page setup, margins, scaling, and header/footer from ODS `styles.xml` into `engine`.
pub fn apply_ods_page_setup_from_styles_xml(
    styles_xml: &str,
    engine: &mut WorkbookEngine,
) -> Result<(), OoxmlError> {
    if styles_xml.len() > MAX_ODS_XML_BYTES {
        return Err(OoxmlError::SecurityLimitExceeded(
            "ODS styles.xml exceeds byte cap",
        ));
    }
    reject_dtd_and_entities(styles_xml)?;
    let mut reader = XmlTokenReader::with_max_depth(styles_xml, MAX_ODS_XML_DEPTH)?;
    let mut layouts: Vec<(String, PageSetup, PageMargins, Option<u16>)> = Vec::new();
    let mut cur_layout_name: Option<String> = None;
    let mut cur_ps = PageSetup {
        orientation: PageOrientation::Portrait,
        paper_size: 1,
        fit_to_page: false,
        fit_to_width: 1,
        fit_to_height: 1,
    };
    let mut cur_margins = PageMargins::default();
    let mut cur_scale: Option<u16> = None;

    let mut masters: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    let mut cur_master_layout: Option<String> = None;
    let mut in_header = false;
    let mut in_footer = false;
    let mut cur_hdr = String::new();
    let mut cur_ftr = String::new();

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "page-layout" if !self_closing => {
                    cur_layout_name = get_attr_local(attrs_raw, "name").map(str::to_owned);
                    cur_ps = PageSetup {
                        orientation: PageOrientation::Portrait,
                        paper_size: 1,
                        fit_to_page: false,
                        fit_to_width: 1,
                        fit_to_height: 1,
                    };
                    cur_margins = PageMargins::default();
                    cur_scale = None;
                }
                "page-layout-properties" if cur_layout_name.is_some() => {
                    if let Some(o) = get_attr_local(attrs_raw, "print-orientation") {
                        cur_ps.orientation = if o.eq_ignore_ascii_case("landscape") {
                            PageOrientation::Landscape
                        } else {
                            PageOrientation::Portrait
                        };
                    }
                    if let Some(v) =
                        get_attr_local(attrs_raw, "margin-left").and_then(parse_ods_length_pt)
                    {
                        cur_margins.left = v / 72.0;
                    }
                    if let Some(v) =
                        get_attr_local(attrs_raw, "margin-right").and_then(parse_ods_length_pt)
                    {
                        cur_margins.right = v / 72.0;
                    }
                    if let Some(v) =
                        get_attr_local(attrs_raw, "margin-top").and_then(parse_ods_length_pt)
                    {
                        cur_margins.top = v / 72.0;
                    }
                    if let Some(v) =
                        get_attr_local(attrs_raw, "margin-bottom").and_then(parse_ods_length_pt)
                    {
                        cur_margins.bottom = v / 72.0;
                    }
                    if let Some(sc) = get_attr_local(attrs_raw, "scale-to") {
                        if let Ok(pct) = sc.trim().trim_end_matches('%').parse::<u16>() {
                            cur_scale = Some(pct.clamp(10, 400));
                        }
                    }
                    let sx =
                        get_attr_local(attrs_raw, "scale-to-X").and_then(|s| s.parse::<u16>().ok());
                    let sy =
                        get_attr_local(attrs_raw, "scale-to-Y").and_then(|s| s.parse::<u16>().ok());
                    if sx.is_some() || sy.is_some() {
                        cur_ps.fit_to_page = true;
                        cur_ps.fit_to_width = sx.unwrap_or(1);
                        cur_ps.fit_to_height = sy.unwrap_or(1);
                    }
                }
                "master-page" if !self_closing => {
                    cur_master_layout =
                        get_attr_local(attrs_raw, "page-layout-name").map(str::to_owned);
                    cur_hdr.clear();
                    cur_ftr.clear();
                }
                "header" if cur_master_layout.is_some() && !self_closing => in_header = true,
                "footer" if cur_master_layout.is_some() && !self_closing => in_footer = true,
                _ => {}
            },
            XmlEvent::Text(txt) => {
                if in_header {
                    cur_hdr.push_str(&xml_unescape(txt));
                } else if in_footer {
                    cur_ftr.push_str(&xml_unescape(txt));
                }
            }
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "page-layout" => {
                    if let Some(name) = cur_layout_name.take() {
                        layouts.push((name, cur_ps, cur_margins, cur_scale));
                    }
                }
                "header" => in_header = false,
                "footer" => in_footer = false,
                "master-page" => {
                    if let Some(layout_name) = cur_master_layout.take() {
                        let h = (!cur_hdr.is_empty()).then(|| cur_hdr.clone());
                        let f = (!cur_ftr.is_empty()).then(|| cur_ftr.clone());
                        masters.push((layout_name, h, f));
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    for sid in 0..engine.sheet_count() {
        let sheet_id = SheetId(sid as u16);
        let entry = layouts.get(sid).or_else(|| layouts.first());
        let master = masters.get(sid).or_else(|| masters.first());
        if let Some((_, ps, margins, scale)) = entry {
            if let Some(sh) = engine.sheet_mut_by_id(sheet_id) {
                sh.page_setup = Some(*ps);
                sh.page_margins = *margins;
                sh.page_scale_pct = *scale;
                if let Some((_, hdr, ftr)) = master {
                    if hdr.is_some() || ftr.is_some() {
                        sh.header_footer = Some(HeaderFooterSpec {
                            odd_header: hdr.clone(),
                            odd_footer: ftr.clone(),
                            even_header: None,
                            even_footer: None,
                            first_header: None,
                            first_footer: None,
                            different_odd_even: false,
                            different_first: false,
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

/// Parses ODS parity extensions (`calcext:conditional-formats`, `table:database-ranges`,
/// `calcext:sparkline-groups`, `draw:custom-shape`, `table:named-expressions`, `table:scenario`)
/// from `content.xml` into `engine` and `extras` with Fail-Closed caps.
pub fn parse_ods_parity_extensions(
    content_xml: &str,
    engine: &mut WorkbookEngine,
    extras: &mut OdsWorkbookExtras,
) -> Result<(), OoxmlError> {
    if content_xml.len() > MAX_ODS_XML_BYTES {
        return Err(OoxmlError::SecurityLimitExceeded(
            "ODS content.xml exceeds byte cap",
        ));
    }
    reject_dtd_and_entities(content_xml)?;
    let mut reader = XmlTokenReader::with_max_depth(content_xml, MAX_ODS_XML_DEPTH)?;
    let mut cur_sheet: Option<SheetId> = None;
    let mut cur_table_name = String::new();

    let mut cur_cf_sqref: Option<Sqref> = None;
    let mut cur_cf_rules: Vec<CfRule> = Vec::new();
    let mut cf_count = 0usize;

    let mut cur_spark_group: Option<SparklineGroupSpec> = None;
    let mut spark_group_count = 0usize;

    let mut cur_shape: Option<OdsShapeSpec> = None;
    let mut in_shape_p = false;

    type PendingOdsScenario = (
        String,
        String,
        bool,
        Vec<(SheetId, CellAddr)>,
        Vec<CellValue>,
    );
    let mut cur_scenario: Option<PendingOdsScenario> = None;
    let mut in_sc_cell = false;
    let mut sc_val_type: Option<String> = None;
    let mut sc_num: Option<f64> = None;
    let mut sc_bool: Option<bool> = None;
    let mut sc_text = String::new();

    let mut named_count = 0usize;
    let mut db_count = 0usize;
    let mut scenario_count = 0usize;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "table" => {
                    let tname = get_attr_local(attrs_raw, "name").unwrap_or("Sheet1");
                    cur_table_name = xml_unescape(tname);
                    cur_sheet = engine.sheet_id_by_name(&cur_table_name);
                }
                "scenario" => {
                    if scenario_count < MAX_ODS_SCENARIOS {
                        scenario_count += 1;
                        let ranges_raw = get_attr_local(attrs_raw, "scenario-ranges").unwrap_or("");
                        let comment =
                            xml_unescape(get_attr_local(attrs_raw, "comment").unwrap_or(""));
                        let locked = get_attr_local(attrs_raw, "protected")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                        let mut targets = Vec::new();
                        for tok in ranges_raw.split_whitespace() {
                            if let Some((sid, rect)) =
                                parse_ods_cell_range_address(tok, engine, SheetId(0))
                            {
                                targets.push((
                                    sid,
                                    CellAddr {
                                        row: rect.min_row,
                                        col: rect.min_col,
                                    },
                                ));
                            }
                        }
                        cur_scenario =
                            Some((cur_table_name.clone(), comment, locked, targets, Vec::new()));
                    }
                }
                "table-cell" if cur_scenario.is_some() => {
                    sc_val_type = get_attr_local(attrs_raw, "value-type").map(str::to_owned);
                    sc_num = get_attr_local(attrs_raw, "value").and_then(|s| s.parse::<f64>().ok());
                    sc_bool = get_attr_local(attrs_raw, "boolean-value")
                        .map(|s| s.eq_ignore_ascii_case("true"));
                    sc_text.clear();
                    if !self_closing {
                        in_sc_cell = true;
                    }
                }
                "conditional-format" => {
                    if cf_count < MAX_ODS_CF_BLOCKS {
                        let target =
                            get_attr_local(attrs_raw, "target-range-address").unwrap_or("");
                        let def_sid = cur_sheet.unwrap_or(SheetId(0));
                        let mut rects = Vec::new();
                        for tok in target.split_whitespace() {
                            if let Some((_, r)) = parse_ods_cell_range_address(tok, engine, def_sid)
                            {
                                rects.push(r);
                            }
                        }
                        if !rects.is_empty() {
                            cur_cf_sqref = Some(Sqref(rects));
                            cur_cf_rules.clear();
                        }
                    }
                }
                "condition" if cur_cf_sqref.is_some() => {
                    let val_raw = xml_unescape(get_attr_local(attrs_raw, "value").unwrap_or(""));
                    let kind = parse_ods_cf_condition(&val_raw);
                    let prio = (cur_cf_rules.len() + 1) as u32;
                    cur_cf_rules.push(CfRule::new(prio, kind, None));
                }
                "sparkline-group" => {
                    if spark_group_count < MAX_ODS_SPARKLINE_GROUPS {
                        spark_group_count += 1;
                        let mut grp = SparklineGroupSpec::new_line(
                            format!("ods_sg_{spark_group_count}"),
                            Vec::new(),
                        );
                        grp.kind = match get_attr_local(attrs_raw, "type") {
                            Some("column") => SparklineKind::Column,
                            Some("stacked") => SparklineKind::WinLoss,
                            _ => SparklineKind::Line,
                        };
                        grp.show_markers =
                            get_attr_local(attrs_raw, "markers").is_some_and(|v| v == "true");
                        grp.show_high =
                            get_attr_local(attrs_raw, "high").is_some_and(|v| v == "true");
                        grp.show_low =
                            get_attr_local(attrs_raw, "low").is_some_and(|v| v == "true");
                        cur_spark_group = Some(grp);
                    }
                }
                "sparkline" => {
                    if let Some(grp) = cur_spark_group.as_mut() {
                        let def_sid = cur_sheet.unwrap_or(SheetId(0));
                        let loc = get_attr_local(attrs_raw, "cell-address")
                            .and_then(|a| parse_ods_cell_range_address(a, engine, def_sid));
                        let data = get_attr_local(attrs_raw, "data-range")
                            .and_then(|a| parse_ods_cell_range_address(a, engine, def_sid));
                        if let (Some((_, lrect)), Some((dsid, drect))) = (loc, data) {
                            let dsheet_name = engine.sheet(dsid).map(|s| s.name.clone());
                            grp.items.push(SparklineItemSpec {
                                data_sheet: dsheet_name,
                                data_rect: drect,
                                location: CellAddr {
                                    row: lrect.min_row,
                                    col: lrect.min_col,
                                },
                            });
                        }
                    }
                }
                "custom-shape" => {
                    if extras.shapes.len() < MAX_ODS_SHAPES {
                        let sh = OdsShapeSpec {
                            sheet: cur_sheet.unwrap_or(SheetId(0)),
                            name: xml_unescape(
                                get_attr_local(attrs_raw, "name").unwrap_or("Shape"),
                            ),
                            shape_type: "rectangle".to_owned(),
                            text: String::new(),
                            x_pt: get_attr_local(attrs_raw, "x")
                                .and_then(parse_ods_length_pt)
                                .unwrap_or(0.0),
                            y_pt: get_attr_local(attrs_raw, "y")
                                .and_then(parse_ods_length_pt)
                                .unwrap_or(0.0),
                            width_pt: get_attr_local(attrs_raw, "width")
                                .and_then(parse_ods_length_pt)
                                .unwrap_or(72.0),
                            height_pt: get_attr_local(attrs_raw, "height")
                                .and_then(parse_ods_length_pt)
                                .unwrap_or(36.0),
                        };
                        if self_closing {
                            extras.shapes.push(sh);
                        } else {
                            cur_shape = Some(sh);
                        }
                    }
                }
                "enhanced-geometry" => {
                    if let Some(sh) = cur_shape.as_mut() {
                        if let Some(ty) = get_attr_local(attrs_raw, "type") {
                            sh.shape_type = xml_unescape(ty);
                        }
                    }
                }
                "p" if cur_shape.is_some() && !self_closing => in_shape_p = true,
                "named-expression" | "named-range" => {
                    if named_count < MAX_ODS_NAMED_RANGES {
                        named_count += 1;
                        let name = xml_unescape(get_attr_local(attrs_raw, "name").unwrap_or(""));
                        let raw_expr = get_attr_local(attrs_raw, "expression")
                            .or_else(|| get_attr_local(attrs_raw, "cell-range-address"))
                            .unwrap_or("");
                        if !name.is_empty() && !raw_expr.is_empty() {
                            let formula = openformula_to_excel_full(&xml_unescape(raw_expr));
                            let _ = engine.upsert_defined_name_record(DefinedNameRecord {
                                name,
                                formula,
                                local_sheet_id: None,
                                comment: None,
                                hidden: false,
                            });
                        }
                    }
                }
                "database-range" => {
                    if db_count < MAX_ODS_DB_RANGES {
                        db_count += 1;
                        let name = xml_unescape(get_attr_local(attrs_raw, "name").unwrap_or(""));
                        let target =
                            get_attr_local(attrs_raw, "target-range-address").unwrap_or("");
                        let display_af = get_attr_local(attrs_raw, "display-filter-buttons")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                        if let Some((sid, rect)) =
                            parse_ods_cell_range_address(target, engine, SheetId(0))
                        {
                            if display_af {
                                if let Some(sh) = engine.sheet_mut_by_id(sid) {
                                    sh.auto_filter = Some(AutoFilterSpec::new(rect));
                                }
                            }
                            if !name.is_empty() && !name.starts_with("__AutoFilter_") {
                                let has_hdr = get_attr_local(attrs_raw, "contains-header")
                                    .map(|v| !v.eq_ignore_ascii_case("false"))
                                    .unwrap_or(true);
                                let _ = engine.create_table_from_range(sid, &name, rect, has_hdr);
                            }
                        }
                    }
                }
                _ => {}
            },
            XmlEvent::Text(txt) => {
                if in_shape_p {
                    if let Some(sh) = cur_shape.as_mut() {
                        sh.text.push_str(&xml_unescape(txt));
                    }
                } else if in_sc_cell {
                    sc_text.push_str(&xml_unescape(txt));
                }
            }
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "table-cell" if in_sc_cell => {
                    in_sc_cell = false;
                    if let Some((_, _, _, _, vals)) = cur_scenario.as_mut() {
                        let cv = match sc_val_type.as_deref() {
                            Some("float" | "currency" | "percentage") => {
                                sc_num.map(CellValue::Number).unwrap_or(CellValue::Blank)
                            }
                            Some("boolean") => {
                                sc_bool.map(CellValue::Bool).unwrap_or(CellValue::Blank)
                            }
                            _ if !sc_text.is_empty() => CellValue::Text(sc_text.clone()),
                            _ => CellValue::Blank,
                        };
                        vals.push(cv);
                    }
                }
                "table" => {
                    if let Some((name, comment, locked, targets, vals)) = cur_scenario.take() {
                        let mut cells = Vec::with_capacity(targets.len());
                        for (i, (sid, addr)) in targets.into_iter().enumerate() {
                            let val = vals.get(i).cloned().unwrap_or(CellValue::Blank);
                            cells.push(ScenarioCellEntry {
                                sheet: sid,
                                addr,
                                value: val,
                            });
                        }
                        if !cells.is_empty() {
                            let _ = engine.upsert_scenario(ScenarioSpec {
                                name,
                                author: String::new(),
                                comment,
                                locked,
                                hidden: false,
                                changing_cells: cells,
                            });
                        }
                    }
                }
                "conditional-format" => {
                    if let Some(sqref) = cur_cf_sqref.take() {
                        if !cur_cf_rules.is_empty() {
                            cf_count += 1;
                            if let Some(sid) = cur_sheet {
                                if let Some(sh) = engine.sheet_mut_by_id(sid) {
                                    sh.conditional_formats.push(ConditionalFormattingBlock::new(
                                        sqref,
                                        std::mem::take(&mut cur_cf_rules),
                                    ));
                                }
                            }
                        }
                    }
                }
                "sparkline-group" => {
                    if let Some(grp) = cur_spark_group.take() {
                        if !grp.items.is_empty() {
                            let target_sid = cur_sheet.unwrap_or(SheetId(0));
                            let _ = engine.add_sparkline_group(target_sid, grp);
                        }
                    }
                }
                "p" => in_shape_p = false,
                "custom-shape" => {
                    if let Some(sh) = cur_shape.take() {
                        extras.shapes.push(sh);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(())
}

fn parse_ods_cf_condition(raw: &str) -> CfRuleKind {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("duplicate") {
        return CfRuleKind::DuplicateValues;
    }
    if t.eq_ignore_ascii_case("unique") {
        return CfRuleKind::UniqueValues;
    }
    if let Some(rest) = t
        .strip_prefix("formula-is(")
        .and_then(|s| s.strip_suffix(')'))
    {
        return CfRuleKind::Expression {
            formula: rest.trim().to_owned(),
        };
    }
    if let Some(rest) = t.strip_prefix("between(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<String> = rest.split(',').map(|p| p.trim().to_owned()).collect();
        return CfRuleKind::CellIs {
            operator: CellIsOperator::Between,
            formulas: parts,
        };
    }
    if let Some(rest) = t
        .strip_prefix("not-between(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<String> = rest.split(',').map(|p| p.trim().to_owned()).collect();
        return CfRuleKind::CellIs {
            operator: CellIsOperator::NotBetween,
            formulas: parts,
        };
    }
    for (prefix, op) in [
        (">=", CellIsOperator::GreaterThanOrEqual),
        ("<=", CellIsOperator::LessThanOrEqual),
        ("!=", CellIsOperator::NotEqual),
        ("<>", CellIsOperator::NotEqual),
        (">", CellIsOperator::GreaterThan),
        ("<", CellIsOperator::LessThan),
        ("=", CellIsOperator::Equal),
    ] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return CfRuleKind::CellIs {
                operator: op,
                formulas: vec![rest.trim().to_owned()],
            };
        }
    }
    CfRuleKind::Expression {
        formula: t.to_owned(),
    }
}
