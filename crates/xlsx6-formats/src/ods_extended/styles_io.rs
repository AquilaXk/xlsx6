use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use xlsx6_formula::WorkbookView;
use xlsx6_grid::{
    BorderEdge, BorderKind, BorderSpec, CellAddr, CellRect, CellValue, ColorSpec, FillSpec,
    FontSpec, HAlign, SheetId, Style, StyleId, VAlign,
};
use xlsx6_ooxml::{
    get_attr_local, read_opc_zip, reject_dtd_and_entities, write_opc_zip, xml_escape, OoxmlError,
    XmlEvent, XmlTokenReader,
};

use xlsx6_edit::{EngineError, WorkbookEngine};

use super::parity_io::{
    apply_ods_page_setup_from_styles_xml, format_ods_multiple_operations,
    parse_ods_multiple_operations, parse_ods_parity_extensions, write_ods_styles_xml,
    write_sheet_ods_extensions, write_workbook_ods_extensions, OdsWorkbookExtras,
    MAX_ODS_XML_BYTES, MAX_ODS_XML_DEPTH,
};
use super::{excel_formula_to_openformula, openformula_to_excel_full, MAX_ODS_EXTENDED_CELLS};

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
    pub vertical_text: bool,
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
                        if get_attr_local(attrs, "direction") == Some("ttb") {
                            cs.vertical_text = true;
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
/// `office:automatic-styles`, full OpenFormula translations, merged cell spans,
/// conditional formatting, autofilters, tables, sparklines, page setup, scenarios,
/// data tables (`of:MULTIPLE.OPERATIONS`), and named ranges.
pub fn export_ods_styled_bytes(engine: &WorkbookEngine) -> Result<Vec<u8>, EngineError> {
    export_ods_with_extras(engine, &OdsWorkbookExtras::default())
}

/// Export a full styled OpenDocument 1.3 Spreadsheet (`.ods`) archive including
/// auxiliary [`OdsWorkbookExtras`] (custom shapes and vertical-text cells).
pub fn export_ods_with_extras(
    engine: &WorkbookEngine,
    extras: &OdsWorkbookExtras,
) -> Result<Vec<u8>, EngineError> {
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

    let styles_xml = write_ods_styles_xml(engine);
    parts.insert("styles.xml".to_owned(), styles_xml.into_bytes());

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

    if !extras.vertical_text_cells.is_empty() {
        auto_styles_xml.push_str(
            r#"<style:style style:name="ce_ttb" style:family="table-cell"><style:table-cell-properties style:direction="ttb"/></style:style>"#,
        );
    }

    let mut content = String::with_capacity(8192);
    content.push_str(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0" office:version="1.3">"#,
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
                if extras.vertical_text_cells.contains(&(sheet_id, addr)) {
                    content.push_str(r#" table:style-name="ce_ttb""#);
                } else if let Some(sname) = used_styles.get(&cell.style.0) {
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
                if let Some(dt_spec) = engine.data_table_formulas().get(&(sheet_id, addr)) {
                    let of_dt = format_ods_multiple_operations(dt_spec, addr);
                    let _ = write!(content, r#" table:formula="{}""#, xml_escape(&of_dt));
                } else if let Some(formula) = cell.raw_formula.as_deref() {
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
        write_sheet_ods_extensions(&mut content, engine, sheet_id, extras);
        content.push_str("</table:table>");
    }

    write_workbook_ods_extensions(&mut content, engine);
    content.push_str("</office:spreadsheet></office:body></office:document-content>");
    parts.insert("content.xml".to_owned(), content.into_bytes());

    Ok(write_opc_zip(&parts))
}

/// Import a styled `.ods` archive into a `WorkbookEngine`, preserving cell styles,
/// merged cell spans, values, OpenFormula translations, conditional formatting,
/// autofilters, tables, sparklines, page setup, scenarios, data tables, and named ranges.
pub fn import_ods_styled_bytes(bytes: &[u8]) -> Result<WorkbookEngine, EngineError> {
    import_ods_with_extras(bytes).map(|(eng, _)| eng)
}

/// Import a styled `.ods` archive into `(WorkbookEngine, OdsWorkbookExtras)` including
/// custom shapes and vertical-text cell locations with Fail-Closed XML/byte/depth limits.
pub fn import_ods_with_extras(
    bytes: &[u8],
) -> Result<(WorkbookEngine, OdsWorkbookExtras), EngineError> {
    let parts = read_opc_zip(bytes).map_err(EngineError::Ooxml)?;
    let content_bytes =
        parts
            .get("content.xml")
            .ok_or(EngineError::Ooxml(OoxmlError::InvalidZipContainer(
                "missing ODS content.xml",
            )))?;
    if content_bytes.len() > MAX_ODS_XML_BYTES {
        return Err(EngineError::Ooxml(OoxmlError::SecurityLimitExceeded(
            "ODS content.xml exceeds byte cap",
        )));
    }
    let content_xml = std::str::from_utf8(content_bytes)
        .map_err(|_| EngineError::Ooxml(OoxmlError::MalformedXml("invalid UTF-8 content.xml")))?;
    reject_dtd_and_entities(content_xml).map_err(EngineError::Ooxml)?;

    let (mut cell_styles, _, _) = parse_ods_styles_xml(content_xml).map_err(EngineError::Ooxml)?;
    if let Some(s_bytes) = parts.get("styles.xml") {
        if s_bytes.len() > MAX_ODS_XML_BYTES {
            return Err(EngineError::Ooxml(OoxmlError::SecurityLimitExceeded(
                "ODS styles.xml exceeds byte cap",
            )));
        }
        if let Ok(s_xml) = std::str::from_utf8(s_bytes) {
            if let Ok((extra_cs, _, _)) = parse_ods_styles_xml(s_xml) {
                for (k, v) in extra_cs {
                    cell_styles.entry(k).or_insert(v);
                }
            }
        }
    }

    let mut engine = WorkbookEngine::new("Sheet1");
    let mut extras = OdsWorkbookExtras::default();
    let mut style_id_map: HashMap<String, StyleId> = HashMap::new();
    let mut vertical_style_names: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    for (name, def) in &cell_styles {
        let st = ods_cell_style_to_grid_style(def);
        let sid = engine.styles_registry_mut().intern_style(&st);
        style_id_map.insert(name.clone(), sid);
        if def.vertical_text {
            vertical_style_names.insert(name.clone());
        }
    }

    // Identify scenario tables first so we do not create duplicate visible worksheets for them
    let mut scenario_table_names: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    {
        let mut scan = XmlTokenReader::with_max_depth(content_xml, MAX_ODS_XML_DEPTH)
            .map_err(EngineError::Ooxml)?;
        let mut cur_tname: Option<String> = None;
        loop {
            match scan.next_event().map_err(EngineError::Ooxml)? {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name: "table",
                    attrs_raw,
                    ..
                } => {
                    cur_tname = get_attr_local(attrs_raw, "name").map(str::to_owned);
                }
                XmlEvent::StartElement {
                    local_name: "scenario",
                    ..
                } => {
                    if let Some(tn) = &cur_tname {
                        scenario_table_names.insert(tn.clone());
                    }
                }
                _ => {}
            }
        }
    }

    let mut reader = XmlTokenReader::with_max_depth(content_xml, MAX_ODS_XML_DEPTH)
        .map_err(EngineError::Ooxml)?;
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
    let mut cur_raw_formula: Option<String> = None;
    let mut cur_style_id: StyleId = StyleId(0);
    let mut cur_is_vertical = false;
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
                    if scenario_table_names.contains(sname) {
                        cur_sheet = None;
                        cur_row = 0;
                        continue;
                    }
                    let sid = if first_sheet {
                        first_sheet = false;
                        let id = SheetId(0);
                        if let Some(sh) = engine.sheet_mut_by_id(SheetId(0)) {
                            sh.name = sname.to_owned();
                        }
                        id
                    } else {
                        engine.add_sheet(sname)
                    };
                    cur_sheet = Some(sid);
                    cur_row = 0;
                }
                "table-row" if cur_sheet.is_some() => {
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
                "table-cell" | "covered-table-cell" if cur_sheet.is_some() => {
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
                    cur_raw_formula = get_attr_local(attrs, "formula").map(str::to_owned);
                    cur_formula = cur_raw_formula.as_deref().map(openformula_to_excel_full);
                    let style_name_attr = get_attr_local(attrs, "style-name");
                    cur_is_vertical =
                        style_name_attr.is_some_and(|sn| vertical_style_names.contains(sn));
                    cur_style_id = style_name_attr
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
                            if cur_is_vertical {
                                extras.vertical_text_cells.insert((
                                    sid,
                                    CellAddr {
                                        row: cur_row,
                                        col: cur_col,
                                    },
                                ));
                            }
                            if let Some(raw_f) = cur_raw_formula.as_deref() {
                                let anchor = CellAddr {
                                    row: cur_row,
                                    col: cur_col,
                                };
                                if let Some(dt) = parse_ods_multiple_operations(raw_f, anchor) {
                                    let _ = engine.register_data_table_formula(sid, anchor, dt);
                                }
                            }
                            commit_ods_cell(
                                &mut engine,
                                &OdsCellCommit {
                                    sid,
                                    row: cur_row,
                                    start_col: cur_col,
                                    repeat: cur_col_repeat,
                                    val_type: cur_val_type.as_deref(),
                                    num_val: cur_num_val,
                                    bool_val: cur_bool_val,
                                    formula: cur_formula.as_deref(),
                                    style_id: cur_style_id,
                                    span: cur_span,
                                    text: "",
                                },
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
                        if cur_is_vertical {
                            extras.vertical_text_cells.insert((
                                sid,
                                CellAddr {
                                    row: cur_row,
                                    col: cur_col,
                                },
                            ));
                        }
                        if let Some(raw_f) = cur_raw_formula.as_deref() {
                            let anchor = CellAddr {
                                row: cur_row,
                                col: cur_col,
                            };
                            if let Some(dt) = parse_ods_multiple_operations(raw_f, anchor) {
                                let _ = engine.register_data_table_formula(sid, anchor, dt);
                            }
                        }
                        commit_ods_cell(
                            &mut engine,
                            &OdsCellCommit {
                                sid,
                                row: cur_row,
                                start_col: cur_col,
                                repeat: cur_col_repeat,
                                val_type: cur_val_type.as_deref(),
                                num_val: cur_num_val,
                                bool_val: cur_bool_val,
                                formula: cur_formula.as_deref(),
                                style_id: cur_style_id,
                                span: cur_span,
                                text: &cur_text,
                            },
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

    if let Some(s_bytes) = parts.get("styles.xml") {
        if let Ok(s_xml) = std::str::from_utf8(s_bytes) {
            apply_ods_page_setup_from_styles_xml(s_xml, &mut engine).map_err(EngineError::Ooxml)?;
        }
    }
    parse_ods_parity_extensions(content_xml, &mut engine, &mut extras)
        .map_err(EngineError::Ooxml)?;

    engine.recalculate_all();
    Ok((engine, extras))
}

struct OdsCellCommit<'a> {
    sid: SheetId,
    row: u32,
    start_col: u16,
    repeat: u16,
    val_type: Option<&'a str>,
    num_val: Option<f64>,
    bool_val: Option<bool>,
    formula: Option<&'a str>,
    style_id: StyleId,
    span: Option<(u32, u16)>,
    text: &'a str,
}

fn commit_ods_cell(
    engine: &mut WorkbookEngine,
    cell: &OdsCellCommit<'_>,
    budget: &mut usize,
) -> Result<(), EngineError> {
    let OdsCellCommit {
        sid,
        row,
        start_col,
        repeat,
        val_type,
        num_val,
        bool_val,
        formula,
        style_id,
        span,
        text,
    } = *cell;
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
                let _ = engine.set_styled(sid, addr, xlsx6_edit::Formula(f), st);
            } else {
                let _ = engine.set(sid, addr, xlsx6_edit::Formula(f));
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
                let _ = engine.set_styled(sid, addr, xlsx6_edit::CellInput::Value(cv), st);
            } else if cv != CellValue::Blank {
                let _ = engine.set(sid, addr, xlsx6_edit::CellInput::Value(cv));
            }
        }
        if offset == 0 {
            if let Some((rs, cs)) = span {
                if let Some(sheet) = engine.sheet_mut_by_id(sid) {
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
