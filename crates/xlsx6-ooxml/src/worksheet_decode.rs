use crate::package_decode::{extract_attr, shift_a1_formula};
use crate::*;
use std::collections::HashMap;
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, ColSpanWidth, PageMargins, PageOrientation,
    PageSetup, SparseSheet, StoredCell, StyleId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

#[allow(dead_code)]
pub(crate) struct ParsedFormulaTag {
    f_type: String,
    aca: bool,
    si: Option<u32>,
    ref_range: Option<String>,
    body: String,
}

pub(crate) fn extract_cell_formula_tag(cell_body: &str) -> Option<ParsedFormulaTag> {
    let mut cursor = cell_body;
    while let Some(pos) = cursor.find("<f") {
        let next_ch = cursor.as_bytes().get(pos + 2).copied();
        if !matches!(
            next_ch,
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            cursor = &cursor[pos + 2..];
            continue;
        }
        let rest = &cursor[pos..];
        let gt = rest.find('>')?;
        let header = &rest[..gt];
        let f_type = extract_attr(header, "t").unwrap_or("normal").to_owned();
        let aca = extract_attr(header, "aca")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let si = extract_attr(header, "si").and_then(|s| s.trim().parse::<u32>().ok());
        let ref_range = extract_attr(header, "ref").map(|s| s.to_owned());
        if header.ends_with('/') {
            return Some(ParsedFormulaTag {
                f_type,
                aca,
                si,
                ref_range,
                body: String::new(),
            });
        }
        let after = &rest[gt + 1..];
        let end = after.find("</f>")?;
        return Some(ParsedFormulaTag {
            f_type,
            aca,
            si,
            ref_range,
            body: xml_unescape(&after[..end]),
        });
    }
    None
}

#[cfg(test)]
pub(crate) fn parse_worksheet_xml(
    name: &str,
    xml: &str,
    sst: &[String],
) -> Result<SparseSheet, OoxmlError> {
    let pairs: Vec<(String, Option<String>)> = sst.iter().map(|s| (s.clone(), None)).collect();
    let mut total_cells = 0usize;
    let (sheet, _) = parse_worksheet_xml_with_modes_and_limits(
        name,
        xml,
        &pairs,
        &HashMap::new(),
        &OoxmlSecurityLimits::default(),
        &mut total_cells,
    )?;
    Ok(sheet)
}

#[derive(Default)]
pub(crate) struct ActiveCellState {
    addr: Option<CellAddr>,
    style_id: StyleId,
    cell_type: String,
    has_cm: bool,
    vm_idx: Option<u32>,
    has_f: bool,
    f_type: String,
    f_aca: bool,
    f_si: Option<u32>,
    f_ref: Option<String>,
    f_dt2d: bool,
    f_dtr: bool,
    f_r1: Option<String>,
    f_r2: Option<String>,
    f_body: String,
    has_v: bool,
    v_body: String,
    has_is: bool,
    is_text: String,
    is_phon: String,
}

pub(crate) fn parse_worksheet_xml_with_modes_and_limits(
    name: &str,
    xml: &str,
    sst: &[(String, Option<String>)],
    vm_errors: &HashMap<u32, CalcError>,
    limits: &OoxmlSecurityLimits,
    total_cells_decoded: &mut usize,
) -> Result<(SparseSheet, Vec<(CellAddr, OoxmlFormulaKind)>), OoxmlError> {
    let _ = extract_cell_formula_tag;
    let mut sheet = SparseSheet::new(name);
    let mut formula_modes: Vec<(CellAddr, OoxmlFormulaKind)> = Vec::new();
    let mut shared_masters: HashMap<u32, (CellAddr, String)> = HashMap::new();
    let mut pre_spilled_rects: Vec<(CellAddr, CellRect)> = Vec::new();

    let (parsed_sv, legacy_fp) = views_xml::parse_sheet_view_xml(xml);
    sheet.show_grid_lines = parsed_sv.show_grid_lines;
    sheet.sheet_view = parsed_sv;
    sheet.freeze_pane = legacy_fp;
    sheet.tab_color = views_xml::parse_sheet_tab_color(xml);
    sheet.header_footer = views_xml::parse_header_footer_xml(xml);
    if sheet.hyperlinks.is_empty() {
        sheet.hyperlinks = hyperlinks_xml::parse_worksheet_hyperlinks(xml, None);
    }
    sheet.auto_filter = autofilter_xml::parse_worksheet_auto_filter(xml);
    if let Some(ref af) = sheet.auto_filter {
        if af.filter_mode && !sheet.active_filter_rects.contains(&af.range) {
            sheet.active_filter_rects.push(af.range);
        }
    }
    sheet.conditional_formats = cf_xml::parse_worksheet_conditional_formatting(xml);

    let mut fit_to_page = false;
    let mut pending_page_setup: Option<(PageOrientation, u16, u16, u16)> = None;

    let mut reader = XmlTokenReader::with_max_depth(xml, limits.max_xml_depth)?;
    let mut in_sheet_data = false;
    let mut in_row = false;
    let mut current_row_num = 0u32;
    let mut implicit_row = 0u32;
    let mut implicit_col = 0u16;

    let mut in_cell = false;
    let mut in_f = false;
    let mut in_v = false;
    let mut in_is = false;
    let mut in_rph = false;
    let mut in_is_t = false;
    let mut cell_st = ActiveCellState::default();

    let commit_cell = |cs: ActiveCellState,
                       sheet: &mut SparseSheet,
                       formula_modes: &mut Vec<(CellAddr, OoxmlFormulaKind)>,
                       shared_masters: &mut HashMap<u32, (CellAddr, String)>,
                       pre_spilled_rects: &mut Vec<(CellAddr, CellRect)>,
                       total_cells_decoded: &mut usize|
     -> Result<(), OoxmlError> {
        let addr = match cs.addr {
            Some(a) => a,
            None => return Ok(()),
        };
        *total_cells_decoded = total_cells_decoded
            .checked_add(1)
            .ok_or(OoxmlError::SecurityLimitExceeded("cell count overflow"))?;
        if *total_cells_decoded > limits.max_cells_per_workbook {
            return Err(OoxmlError::SecurityLimitExceeded(
                "workbook cell count exceeds security limit",
            ));
        }

        let raw_formula = if !cs.has_f {
            None
        } else if cs.f_type == "shared" {
            formula_modes.push((addr, OoxmlFormulaKind::LegacyScalar));
            if !cs.f_body.trim().is_empty() {
                if let Some(si) = cs.f_si {
                    shared_masters.insert(si, (addr, cs.f_body.clone()));
                }
                Some(format!("={}", cs.f_body))
            } else if let Some(si) = cs.f_si {
                if let Some((master_addr, master_body)) = shared_masters.get(&si) {
                    let dr = (addr.row as i64) - (master_addr.row as i64);
                    let dc = (addr.col as i64) - (master_addr.col as i64);
                    Some(format!("={}", shift_a1_formula(master_body, dr, dc)))
                } else {
                    None
                }
            } else {
                None
            }
        } else if cs.f_type == "array" {
            let target_rect = cs
                .f_ref
                .as_deref()
                .and_then(|r| CellRect::from_a1_range(r).ok())
                .unwrap_or(CellRect {
                    min_row: addr.row,
                    min_col: addr.col,
                    max_row: addr.row,
                    max_col: addr.col,
                });
            if cs.has_cm {
                formula_modes.push((addr, OoxmlFormulaKind::DynamicArray));
                pre_spilled_rects.push((addr, target_rect));
            } else {
                formula_modes.push((addr, OoxmlFormulaKind::FixedCseArray(target_rect)));
                if target_rect.min_row != target_rect.max_row
                    || target_rect.min_col != target_rect.max_col
                {
                    pre_spilled_rects.push((addr, target_rect));
                }
            }
            if cs.f_body.trim().is_empty() {
                None
            } else {
                Some(format!("={}", cs.f_body))
            }
        } else if cs.f_type == "dataTable" {
            let ref_range = cs
                .f_ref
                .as_deref()
                .and_then(|r| {
                    if r.contains(':') {
                        CellRect::from_a1_range(r).ok()
                    } else {
                        CellAddr::from_a1(r).ok().map(CellRect::single)
                    }
                })
                .unwrap_or(CellRect::single(addr));
            let r1 = cs
                .f_r1
                .as_deref()
                .and_then(|s| CellAddr::from_a1(s.trim()).ok());
            let r2 = cs
                .f_r2
                .as_deref()
                .and_then(|s| CellAddr::from_a1(s.trim()).ok());
            formula_modes.push((
                addr,
                OoxmlFormulaKind::DataTable {
                    ref_range,
                    dt2d: cs.f_dt2d,
                    dtr: cs.f_dtr,
                    r1,
                    r2,
                },
            ));
            if cs.f_body.trim().is_empty() {
                None
            } else {
                Some(format!("={}", cs.f_body))
            }
        } else {
            if cs.has_cm {
                formula_modes.push((addr, OoxmlFormulaKind::DynamicArray));
            } else if cs.f_aca {
                formula_modes.push((
                    addr,
                    OoxmlFormulaKind::FixedCseArray(CellRect {
                        min_row: addr.row,
                        min_col: addr.col,
                        max_row: addr.row,
                        max_col: addr.col,
                    }),
                ));
            } else {
                formula_modes.push((addr, OoxmlFormulaKind::LegacyScalar));
            }
            if cs.f_body.trim().is_empty() {
                None
            } else {
                Some(format!("={}", cs.f_body))
            }
        };

        let value = match cs.cell_type.as_str() {
            "s" => {
                if !cs.has_v {
                    CellValue::Blank
                } else {
                    let trimmed = cs.v_body.trim();
                    if trimmed.is_empty() {
                        CellValue::Blank
                    } else {
                        let idx: usize = trimmed
                            .parse()
                            .map_err(|_| OoxmlError::MalformedXml("bad SST index"))?;
                        let (s, phon_opt) = sst
                            .get(idx)
                            .ok_or(OoxmlError::InvalidSharedStringIndex(idx))?;
                        if let Some(ph) = phon_opt {
                            sheet
                                .phonetic_cells
                                .insert((addr.row, addr.col), ph.clone());
                        }
                        CellValue::Text(s.clone())
                    }
                }
            }
            "inlineStr" => {
                if !cs.is_phon.is_empty() {
                    sheet
                        .phonetic_cells
                        .insert((addr.row, addr.col), cs.is_phon.clone());
                }
                if cs.has_is {
                    CellValue::Text(cs.is_text)
                } else if cs.has_v {
                    CellValue::Text(xml_unescape_xstring(&cs.v_body))
                } else {
                    CellValue::Blank
                }
            }
            "str" => {
                if !cs.has_v {
                    CellValue::Blank
                } else {
                    let s = xml_unescape_xstring(&cs.v_body);
                    if let Some(ref rf) = raw_formula {
                        let up = rf
                            .trim_start_matches('=')
                            .trim()
                            .trim_start_matches("_xlfn.")
                            .trim_start_matches("_XLFN.")
                            .to_ascii_uppercase();
                        let head_fn = up.split('(').next().unwrap_or("");
                        let is_str_fn = up.starts_with('"')
                            || up.contains('&')
                            || matches!(
                                head_fn,
                                "IF" | "IFS"
                                    | "CHOOSE"
                                    | "SWITCH"
                                    | "IFERROR"
                                    | "IFNA"
                                    | "INDEX"
                                    | "XLOOKUP"
                                    | "VLOOKUP"
                                    | "HLOOKUP"
                                    | "LOOKUP"
                                    | "T"
                                    | "CHAR"
                                    | "UNICHAR"
                                    | "REPT"
                                    | "TEXTBEFORE"
                                    | "TEXTAFTER"
                                    | "FORMULATEXT"
                                    | "ENCODEURL"
                                    | "ROMAN"
                                    | "BASE"
                                    | "DEC2BIN"
                                    | "DEC2HEX"
                                    | "DEC2OCT"
                                    | "BIN2HEX"
                                    | "BIN2OCT"
                                    | "HEX2BIN"
                                    | "HEX2OCT"
                                    | "OCT2BIN"
                                    | "OCT2HEX"
                                    | "DOLLAR"
                                    | "FIXED"
                                    | "BAHTTEXT"
                                    | "PHONETIC"
                                    | "ASC"
                                    | "DBCS"
                                    | "JIS"
                            )
                            || up.starts_with("IM")
                            || up.contains("UPPER")
                            || up.contains("LOWER")
                            || up.contains("LEFT")
                            || up.contains("RIGHT")
                            || up.contains("MID")
                            || up.contains("TRIM")
                            || up.contains("CLEAN")
                            || up.contains("PROPER")
                            || up.contains("VALUETOTEXT")
                            || up.contains("ARRAYTOTEXT")
                            || up.contains("TEXT")
                            || up.contains("CONCAT")
                            || up.contains("SUBSTITUTE")
                            || up.contains("REPLACE");
                        if !is_str_fn {
                            if let Some(ce) = CalcError::from_excel_str(s.trim()) {
                                CellValue::Error(ce)
                            } else {
                                CellValue::Text(s)
                            }
                        } else {
                            CellValue::Text(s)
                        }
                    } else {
                        CellValue::Text(s)
                    }
                }
            }
            "d" => {
                if cs.has_v {
                    CellValue::Text(xml_unescape_xstring(&cs.v_body))
                } else {
                    CellValue::Blank
                }
            }
            "b" => {
                if !cs.has_v {
                    CellValue::Blank
                } else {
                    let t = cs.v_body.trim();
                    CellValue::Bool(t == "1" || t.eq_ignore_ascii_case("true"))
                }
            }
            "e" => {
                if !cs.has_v {
                    CellValue::Blank
                } else {
                    let mut err =
                        CalcError::from_excel_str(cs.v_body.trim()).unwrap_or(CalcError::Value);
                    if err == CalcError::Value {
                        if let Some(vm) = cs.vm_idx {
                            if let Some(&rich_err) = vm_errors.get(&vm) {
                                err = rich_err;
                            }
                        }
                    }
                    CellValue::Error(err)
                }
            }
            _ => {
                if !cs.has_v {
                    if cs.has_is {
                        CellValue::Text(cs.is_text)
                    } else {
                        CellValue::Blank
                    }
                } else {
                    let t = cs.v_body.trim();
                    if t.is_empty() {
                        CellValue::Blank
                    } else {
                        match t.parse::<f64>() {
                            Ok(n) if n.is_finite() => CellValue::Number(n),
                            Ok(_) => CellValue::Error(CalcError::Num),
                            Err(_) => return Err(OoxmlError::MalformedXml("bad numeric cell")),
                        }
                    }
                }
            }
        };

        sheet.set_cell(
            addr,
            StoredCell {
                raw_formula,
                value,
                style: cs.style_id,
                is_spill_ghost: false,
            },
        );
        Ok(())
    };

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => {
                if !in_sheet_data {
                    match local_name {
                        "pageSetUpPr" => {
                            if let Some(v) = get_attr_local(attrs_raw, "fitToPage") {
                                fit_to_page = v == "1" || v.eq_ignore_ascii_case("true");
                            }
                        }
                        "sheetFormatPr" => {
                            if let Some(bcw) = get_attr_local(attrs_raw, "baseColWidth")
                                .and_then(|s| s.parse::<u8>().ok())
                            {
                                sheet.base_col_width = bcw;
                            }
                            if let Some(drh) = get_attr_local(attrs_raw, "defaultRowHeight")
                                .and_then(|s| s.parse::<f64>().ok())
                            {
                                sheet.default_row_height = drh;
                            }
                            sheet.default_col_width = get_attr_local(attrs_raw, "defaultColWidth")
                                .and_then(|s| s.parse::<f64>().ok());
                        }
                        "col" => {
                            let fallback_w = sheet.default_col_width.unwrap_or(11.5);
                            let min_c = get_attr_local(attrs_raw, "min")
                                .and_then(|s| s.parse::<u16>().ok())
                                .unwrap_or(1);
                            let max_c = get_attr_local(attrs_raw, "max")
                                .and_then(|s| s.parse::<u16>().ok())
                                .unwrap_or(min_c);
                            let width = get_attr_local(attrs_raw, "width")
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(fallback_w);
                            let hidden = get_attr_local(attrs_raw, "hidden")
                                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                .unwrap_or(false);
                            if min_c >= 1 && max_c <= EXCEL_MAX_COLS && min_c <= max_c {
                                sheet.col_widths.push(ColSpanWidth {
                                    min_col: min_c,
                                    max_col: max_c,
                                    width,
                                    hidden,
                                });
                                if let Some(sid) = get_attr_local(attrs_raw, "style")
                                    .and_then(|s| s.trim().parse::<u16>().ok())
                                    .filter(|&v| v > 0)
                                {
                                    sheet.col_style_spans.push((min_c, max_c, StyleId(sid)));
                                }
                            }
                        }
                        "mergeCell" => {
                            if let Some(r_str) = get_attr_local(attrs_raw, "ref") {
                                if let Ok(rect) = CellRect::from_a1_range(&xml_unescape(r_str)) {
                                    sheet.add_merge(rect);
                                }
                            }
                        }
                        "printOptions" => {
                            let flag = |attr: &str| {
                                get_attr_local(attrs_raw, attr)
                                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                    .unwrap_or(false)
                            };
                            sheet.set_print_options_flags(
                                flag("gridLines"),
                                flag("headings"),
                                flag("horizontalCentered"),
                                flag("verticalCentered"),
                            );
                        }
                        "pageMargins" => {
                            let mut pm = PageMargins::default();
                            if let Some(v) =
                                get_attr_local(attrs_raw, "left").and_then(|s| s.parse().ok())
                            {
                                pm.left = v;
                            }
                            if let Some(v) =
                                get_attr_local(attrs_raw, "right").and_then(|s| s.parse().ok())
                            {
                                pm.right = v;
                            }
                            if let Some(v) =
                                get_attr_local(attrs_raw, "top").and_then(|s| s.parse().ok())
                            {
                                pm.top = v;
                            }
                            if let Some(v) =
                                get_attr_local(attrs_raw, "bottom").and_then(|s| s.parse().ok())
                            {
                                pm.bottom = v;
                            }
                            if let Some(v) =
                                get_attr_local(attrs_raw, "header").and_then(|s| s.parse().ok())
                            {
                                pm.header = v;
                            }
                            if let Some(v) =
                                get_attr_local(attrs_raw, "footer").and_then(|s| s.parse().ok())
                            {
                                pm.footer = v;
                            }
                            sheet.page_margins = pm;
                        }
                        "pageSetup" => {
                            let orient = match get_attr_local(attrs_raw, "orientation") {
                                Some("landscape") => PageOrientation::Landscape,
                                _ => PageOrientation::Portrait,
                            };
                            // ECMA-376 §18.3.1.64: omitted paperSize on <pageSetup> defaults to US Letter (1),
                            // while explicit paperSize="0" preserves undefined/system-default (0).
                            let paper = match get_attr_local(attrs_raw, "paperSize") {
                                Some(s) => s.parse().unwrap_or(0),
                                None => 1,
                            };
                            if let Some(sc) = get_attr_local(attrs_raw, "scale")
                                .and_then(|s| s.parse::<u16>().ok())
                            {
                                sheet.page_scale_pct = Some(sc.clamp(10, 400));
                            }
                            let fw = get_attr_local(attrs_raw, "fitToWidth")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(1);
                            let fh = get_attr_local(attrs_raw, "fitToHeight")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(1);
                            pending_page_setup = Some((orient, paper, fw, fh));
                        }
                        "sheetData" if !self_closing => {
                            in_sheet_data = true;
                        }
                        _ => {}
                    }
                    continue;
                }

                // Inside <sheetData> (supports prefixed <x:row>, <x:c>, <x:f>, <x:v>, <x:is>)
                if !in_row && local_name == "row" {
                    let row_num = match get_attr_local(attrs_raw, "r") {
                        Some(r_str) => {
                            let explicit_r = r_str
                                .trim()
                                .parse::<u32>()
                                .map_err(|_| OoxmlError::MalformedXml("invalid row r attribute"))?;
                            if explicit_r == 0 || explicit_r > EXCEL_MAX_ROWS {
                                return Err(OoxmlError::SecurityLimitExceeded(
                                    "worksheet row index out of spreadsheet 1..=1048576 bounds",
                                ));
                            }
                            implicit_row = explicit_r;
                            explicit_r
                        }
                        None => {
                            let next_r = implicit_row.checked_add(1).ok_or(
                                OoxmlError::SecurityLimitExceeded("implicit row u32 overflow"),
                            )?;
                            if next_r == 0 || next_r > EXCEL_MAX_ROWS {
                                return Err(OoxmlError::SecurityLimitExceeded(
                                    "implicit row exceeds EXCEL_MAX_ROWS",
                                ));
                            }
                            implicit_row = next_r;
                            next_r
                        }
                    };
                    if let Some(ht) =
                        get_attr_local(attrs_raw, "ht").and_then(|s| s.parse::<f64>().ok())
                    {
                        sheet.set_row_height(row_num, ht);
                    }
                    if let Some(hid) = get_attr_local(attrs_raw, "hidden") {
                        if hid == "1" || hid.eq_ignore_ascii_case("true") {
                            sheet.row_props.entry(row_num).or_default().hidden = true;
                        }
                    }
                    let custom_fmt = get_attr_local(attrs_raw, "customFormat")
                        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                        .unwrap_or(false);
                    if custom_fmt {
                        if let Some(rs) = get_attr_local(attrs_raw, "s")
                            .and_then(|s| s.trim().parse::<u16>().ok())
                            .filter(|&v| v > 0)
                        {
                            sheet.row_styles.insert(row_num, StyleId(rs));
                        }
                    }
                    if !self_closing {
                        in_row = true;
                        current_row_num = row_num;
                        implicit_col = 0;
                    }
                    continue;
                }

                if in_row && !in_cell && local_name == "c" {
                    let addr = match get_attr_local(attrs_raw, "r") {
                        Some(coord_str) => {
                            let parsed = CellAddr::from_a1(coord_str.trim())
                                .map_err(|_| OoxmlError::MalformedXml("bad cell A1"))?;
                            implicit_col = parsed.col;
                            parsed
                        }
                        None => {
                            let next_c = implicit_col
                                .checked_add(1)
                                .ok_or(OoxmlError::MalformedXml("implicit column u16 overflow"))?;
                            let a = CellAddr::new(current_row_num, next_c).map_err(|_| {
                                OoxmlError::MalformedXml("implicit cell out of bounds")
                            })?;
                            implicit_col = next_c;
                            a
                        }
                    };
                    let style_id = get_attr_local(attrs_raw, "s")
                        .and_then(|s| s.trim().parse::<u16>().ok())
                        .map(StyleId)
                        .unwrap_or(StyleId(0));
                    if self_closing {
                        if style_id.0 > 0 {
                            *total_cells_decoded = total_cells_decoded
                                .checked_add(1)
                                .ok_or(OoxmlError::SecurityLimitExceeded("cell count overflow"))?;
                            if *total_cells_decoded > limits.max_cells_per_workbook {
                                return Err(OoxmlError::SecurityLimitExceeded(
                                    "workbook cell count exceeds security limit",
                                ));
                            }
                            sheet.set_cell(
                                addr,
                                StoredCell {
                                    raw_formula: None,
                                    value: CellValue::Blank,
                                    style: style_id,
                                    is_spill_ghost: false,
                                },
                            );
                        }
                    } else {
                        in_cell = true;
                        cell_st = ActiveCellState {
                            addr: Some(addr),
                            style_id,
                            cell_type: get_attr_local(attrs_raw, "t").unwrap_or("n").to_owned(),
                            has_cm: get_attr_local(attrs_raw, "cm").is_some(),
                            vm_idx: get_attr_local(attrs_raw, "vm")
                                .and_then(|s| s.trim().parse::<u32>().ok()),
                            ..ActiveCellState::default()
                        };
                    }
                    continue;
                }

                if in_cell {
                    match local_name {
                        "f" => {
                            cell_st.has_f = true;
                            cell_st.f_type = get_attr_local(attrs_raw, "t")
                                .unwrap_or("normal")
                                .to_owned();
                            cell_st.f_aca = get_attr_local(attrs_raw, "aca")
                                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                .unwrap_or(false);
                            cell_st.f_si = get_attr_local(attrs_raw, "si")
                                .and_then(|s| s.trim().parse::<u32>().ok());
                            cell_st.f_ref = get_attr_local(attrs_raw, "ref").map(xml_unescape);
                            cell_st.f_dt2d = get_attr_local(attrs_raw, "dt2D")
                                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                .unwrap_or(false);
                            cell_st.f_dtr = get_attr_local(attrs_raw, "dtr")
                                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                .unwrap_or(false);
                            cell_st.f_r1 = get_attr_local(attrs_raw, "r1").map(xml_unescape);
                            cell_st.f_r2 = get_attr_local(attrs_raw, "r2").map(xml_unescape);
                            if !self_closing {
                                in_f = true;
                            }
                        }
                        "v" if !self_closing => {
                            cell_st.has_v = true;
                            in_v = true;
                        }
                        "v" if self_closing => {
                            cell_st.has_v = true;
                        }
                        "is" if !self_closing => {
                            cell_st.has_is = true;
                            in_is = true;
                        }
                        "is" if self_closing => {
                            cell_st.has_is = true;
                        }
                        "rPh" if in_is && !self_closing => {
                            in_rph = true;
                        }
                        "t" if in_is && !self_closing => {
                            in_is_t = true;
                        }
                        _ => {}
                    }
                }
            }
            XmlEvent::EndElement { local_name, .. } => {
                if !in_sheet_data {
                    continue;
                }
                if in_cell {
                    match local_name {
                        "f" => in_f = false,
                        "v" => in_v = false,
                        "t" if in_is => in_is_t = false,
                        "rPh" if in_is => in_rph = false,
                        "is" => {
                            in_is = false;
                            in_rph = false;
                            in_is_t = false;
                        }
                        "c" => {
                            in_cell = false;
                            in_f = false;
                            in_v = false;
                            in_is = false;
                            in_rph = false;
                            in_is_t = false;
                            let finished = std::mem::take(&mut cell_st);
                            commit_cell(
                                finished,
                                &mut sheet,
                                &mut formula_modes,
                                &mut shared_masters,
                                &mut pre_spilled_rects,
                                total_cells_decoded,
                            )?;
                        }
                        _ => {}
                    }
                } else if in_row && local_name == "row" {
                    in_row = false;
                } else if local_name == "sheetData" {
                    in_sheet_data = false;
                }
            }
            XmlEvent::Text(raw) => {
                if in_f {
                    let unesc = xml_unescape(raw);
                    if unesc.contains('\r') {
                        cell_st
                            .f_body
                            .push_str(&unesc.replace("\r\n", "\n").replace('\r', "\n"));
                    } else {
                        cell_st.f_body.push_str(&unesc);
                    }
                } else if in_v {
                    cell_st.v_body.push_str(&xml_unescape(raw));
                } else if in_is && in_is_t {
                    let dec = xml_unescape_xstring(raw);
                    if in_rph {
                        cell_st.is_phon.push_str(&dec);
                    } else {
                        cell_st.is_text.push_str(&dec);
                    }
                }
            }
            XmlEvent::CData(raw) => {
                if in_f {
                    cell_st.f_body.push_str(raw);
                } else if in_v {
                    cell_st.v_body.push_str(raw);
                } else if in_is && in_is_t {
                    if in_rph {
                        cell_st.is_phon.push_str(raw);
                    } else {
                        cell_st.is_text.push_str(raw);
                    }
                }
            }
        }
    }

    if let Some((orient, paper, fw, fh)) = pending_page_setup {
        sheet.page_setup = Some(PageSetup {
            orientation: orient,
            paper_size: paper,
            fit_to_page,
            fit_to_width: fw,
            fit_to_height: fh,
        });
    }

    // O(populated) bitmask traversal replacing 17.1-billion full-grid loop on huge <f t="array" ref="A1:XFD1048576">
    for (anchor, rect) in pre_spilled_rects {
        let populated_coords: Vec<CellAddr> = sheet
            .iter_populated_in_rect(rect.min_row, rect.min_col, rect.max_row, rect.max_col)
            .into_iter()
            .filter_map(|(pos, existing)| {
                if pos != anchor && existing.raw_formula.is_none() {
                    Some(pos)
                } else {
                    None
                }
            })
            .collect();
        for pos in populated_coords {
            if let Some(mut existing) = sheet.get(pos).cloned() {
                existing.is_spill_ghost = true;
                sheet.set_cell(pos, existing);
            }
        }
    }

    sheet.sync_hidden_bitboards_from_row_props();
    Ok((sheet, formula_modes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn print_options_and_omitted_paper_size_decode_and_roundtrip() {
        let mut sheet = SparseSheet::new("PrintOpts");
        sheet.set_print_options_flags(true, true, true, false);
        sheet.page_setup = Some(PageSetup {
            orientation: PageOrientation::Portrait,
            paper_size: 1,
            fit_to_page: false,
            fit_to_width: 0,
            fit_to_height: 0,
        });
        let encoded = crate::encode_xlsx(&[sheet], &BTreeMap::new());
        let decoded = crate::decode_xlsx(&encoded).expect("decode printOptions roundtrip");
        assert_eq!(
            decoded.sheets[0].print_options_flags(),
            (true, true, true, false)
        );
        assert_eq!(
            decoded.sheets[0].page_setup.as_ref().map(|p| p.paper_size),
            Some(1)
        );

        let xml_omitted = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData/>
  <printOptions gridLines="1" headings="1" horizontalCentered="1" verticalCentered="0"/>
  <pageSetup orientation="portrait"/>
</worksheet>"#;
        let sh_omitted = parse_worksheet_xml("S1", xml_omitted, &[]).expect("parse omitted");
        assert_eq!(sh_omitted.print_options_flags(), (true, true, true, false));
        assert_eq!(
            sh_omitted.page_setup.as_ref().map(|p| p.paper_size),
            Some(1),
            "omitted paperSize on <pageSetup> must default to 1 (US Letter)"
        );

        let xml_zero = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData/>
  <pageSetup paperSize="0" orientation="portrait"/>
</worksheet>"#;
        let sh_zero = parse_worksheet_xml("S2", xml_zero, &[]).expect("parse paperSize=0");
        assert_eq!(
            sh_zero.page_setup.as_ref().map(|p| p.paper_size),
            Some(0),
            "explicit paperSize=\"0\" must be preserved as 0"
        );
    }
}
