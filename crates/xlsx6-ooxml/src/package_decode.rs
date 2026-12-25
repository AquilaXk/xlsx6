use crate::worksheet_decode::parse_worksheet_xml_with_modes_and_limits;
use crate::*;
use std::collections::{BTreeMap, HashMap};
use xlsx6_grid::{
    col_to_letters, letters_to_col, AnchorAddr, CalcError, CellRect, CellValue, DateSystem,
    SheetId, SheetKind, SparseSheet, StyleRegistry, TableSpec, ThemePalette, WorkbookContentKind,
    EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

pub(crate) fn parse_app_name(app_xml: &str) -> Option<String> {
    extract_tag_bodies(app_xml, "<Application", "</Application>")
        .into_iter()
        .next()
        .map(|s| xml_unescape(s).trim().to_owned())
}

pub(crate) fn parse_vm_rich_errors(
    metadata_xml: Option<&str>,
    rich_value_xml: Option<&str>,
) -> HashMap<u32, CalcError> {
    let mut out = HashMap::new();
    let (meta_s, rv_s) = match (metadata_xml, rich_value_xml) {
        (Some(a), Some(b)) => (a, b),
        _ => return out,
    };
    let mut rv_errors: Vec<Option<CalcError>> = Vec::new();
    for rv_body in extract_tag_bodies(rv_s, "<rv", "</rv>") {
        let parsed_vals: Vec<i32> = extract_tag_bodies(rv_body, "<v", "</v>")
            .into_iter()
            .filter_map(|v| v.trim().parse::<i32>().ok())
            .collect();
        let err = if parsed_vals.len() >= 4 && parsed_vals[1] == 8 {
            Some(CalcError::Spill)
        } else if parsed_vals.len() >= 4 && parsed_vals[1] == 13 {
            Some(CalcError::Calc)
        } else {
            match parsed_vals.first().copied() {
                Some(13) => Some(CalcError::Calc),
                Some(8) => Some(CalcError::Spill),
                _ => None,
            }
        };
        rv_errors.push(err);
    }
    if rv_errors.is_empty() {
        return out;
    }
    let mut future_rvb: Vec<Option<usize>> = Vec::new();
    let mut search = meta_s;
    while let Some(pos) = search.find("<futureMetadata") {
        let after = &search[pos..];
        let close = match after.find("</futureMetadata>") {
            Some(c) => c,
            None => break,
        };
        let block = &after[..close];
        if block.contains("XLRICHVALUE") {
            for bk in extract_tag_bodies(block, "<bk", "</bk>") {
                let rvb_idx = styles_xml::extract_self_or_open_tags(bk, "<xlrd:rvb")
                    .into_iter()
                    .next()
                    .and_then(|t| extract_attr(t, "i"))
                    .and_then(|s| s.parse::<usize>().ok());
                future_rvb.push(rvb_idx);
            }
        }
        search = &after[close + 17..];
    }
    if let Some(vm_block) = extract_tag_bodies(meta_s, "<valueMetadata", "</valueMetadata>")
        .into_iter()
        .next()
    {
        for (idx0, bk) in extract_tag_bodies(vm_block, "<bk", "</bk>")
            .into_iter()
            .enumerate()
        {
            for rc in styles_xml::extract_self_or_open_tags(bk, "<rc") {
                if let Some(v_idx) = extract_attr(rc, "v").and_then(|s| s.parse::<usize>().ok()) {
                    if let Some(Some(rv_i)) = future_rvb.get(v_idx) {
                        if let Some(Some(ce)) = rv_errors.get(*rv_i) {
                            out.insert((idx0 as u32) + 1, *ce);
                        }
                    }
                }
            }
        }
    }
    out
}

pub(crate) fn detect_pinned_now_serial(sheets: &[SparseSheet]) -> Option<f64> {
    for prefer_meta in [true, false] {
        for sh in sheets {
            let is_meta = sh.name.eq_ignore_ascii_case("METADATA");
            if prefer_meta != is_meta {
                continue;
            }
            for (_, cells) in sh.iter_all_rows() {
                for (_, cell) in cells {
                    if let (Some(ref rf), CellValue::Number(n)) = (&cell.raw_formula, &cell.value) {
                        let up = rf
                            .trim()
                            .trim_start_matches('=')
                            .trim()
                            .to_ascii_uppercase();
                        if (up == "NOW()" || up == "TODAY()") && *n > 1000.0 && n.is_finite() {
                            return Some(*n);
                        }
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn resolve_office_document_path(
    entries: &BTreeMap<String, Vec<u8>>,
) -> Result<(String, String), OoxmlError> {
    if let Some(root_rels_raw) = entries.get("_rels/.rels") {
        let root_rels_str = std::str::from_utf8(root_rels_raw)
            .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 _rels/.rels"))?;
        let mut reader = XmlTokenReader::new(root_rels_str)?;
        loop {
            let ev = reader.next_event()?;
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name: "Relationship",
                    attrs_raw,
                    ..
                } => {
                    if let (Some(ty), Some(tgt)) = (
                        get_attr_local(attrs_raw, "Type"),
                        get_attr_local(attrs_raw, "Target"),
                    ) {
                        if ty.ends_with("/officeDocument") {
                            let clean = tgt.trim_start_matches('/').replace('\\', "/");
                            if entries.contains_key(&clean) {
                                let base_dir = match clean.rfind('/') {
                                    Some(slash) => format!("{}/", &clean[..slash]),
                                    None => String::new(),
                                };
                                return Ok((clean, base_dir));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if entries.contains_key("xl/workbook.xml") {
        return Ok(("xl/workbook.xml".to_owned(), "xl/".to_owned()));
    }
    if entries.contains_key("workbook.xml") {
        return Ok(("workbook.xml".to_owned(), String::new()));
    }
    Err(OoxmlError::MalformedXml("missing workbook.xml part"))
}

pub(crate) fn resolve_rel_target_with_base(base_dir: &str, target: &str) -> String {
    let clean = target.replace('\\', "/");
    if let Some(abs) = clean.strip_prefix('/') {
        return abs.to_owned();
    }
    let combined = if base_dir.is_empty() || clean.starts_with(base_dir) {
        clean
    } else {
        format!("{}{}", base_dir, clean)
    };
    let mut stack: Vec<&str> = Vec::new();
    for seg in combined.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        } else if seg == ".." {
            stack.pop();
        } else {
            stack.push(seg);
        }
    }
    stack.join("/")
}

pub fn decode_xlsx(bytes: &[u8]) -> Result<OoxmlPackage, OoxmlError> {
    decode_xlsx_with_limits(bytes, &OoxmlSecurityLimits::default())
}

pub fn decode_xlsx_with_limits(
    bytes: &[u8],
    limits: &OoxmlSecurityLimits,
) -> Result<OoxmlPackage, OoxmlError> {
    let mut entries = read_opc_zip_with_limits(bytes, &limits.zip)?;

    // Reject <!DOCTYPE and <!ENTITY across all XML/rels package entries Fail-Closed
    for (part_name, raw_bytes) in &entries {
        if part_name.ends_with(".xml") || part_name.ends_with(".rels") {
            if let Ok(s) = std::str::from_utf8(raw_bytes) {
                reject_dtd_and_entities(s)?;
            }
        }
    }

    let (wb_part_path, wb_base_dir) = resolve_office_document_path(&entries)?;
    let workbook_content_kind = entries
        .get("[Content_Types].xml")
        .and_then(|raw| std::str::from_utf8(raw).ok())
        .map(|ct_xml| parse_workbook_content_kind(ct_xml, &wb_part_path))
        .unwrap_or(WorkbookContentKind::Workbook);
    let wb_raw = entries
        .remove(&wb_part_path)
        .ok_or(OoxmlError::MalformedXml("missing workbook.xml"))?;
    let wb_str = std::str::from_utf8(&wb_raw)
        .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 workbook.xml"))?;
    let _ = XmlTokenReader::with_max_depth(wb_str, limits.max_xml_depth)?;

    let date_1904 = parse_workbook_date_1904(wb_str);
    let app_name = entries
        .get("docProps/app.xml")
        .and_then(|raw| std::str::from_utf8(raw).ok())
        .and_then(parse_app_name);
    let date_system = DateSystem::from_metadata(date_1904, app_name.as_deref());
    let meta_xml_opt = entries
        .get("xl/metadata.xml")
        .and_then(|r| std::str::from_utf8(r).ok())
        .map(|s| s.to_owned());
    let rv_xml_opt = entries
        .get("xl/richData/rdrichvalue.xml")
        .or_else(|| entries.get("xl/richData/rdRichValue.xml"))
        .and_then(|r| std::str::from_utf8(r).ok())
        .map(|s| s.to_owned());
    let vm_errors = parse_vm_rich_errors(meta_xml_opt.as_deref(), rv_xml_opt.as_deref());
    let _ = (parse_workbook_sheets, parse_scoped_defined_names);
    let calc_pr = views_xml::parse_calc_pr_xml(wb_str);
    let workbook_view = views_xml::parse_workbook_view_xml(wb_str);
    let sheet_meta_full = views_xml::parse_workbook_sheets_with_state(wb_str);
    let defined_name_records = defined_names_xml::parse_defined_name_records(wb_str);
    let scoped_defined_names: Vec<(String, Option<u16>, String)> = defined_name_records
        .iter()
        .map(|r| (r.name.clone(), r.local_sheet_id, r.formula.clone()))
        .collect();
    let defined_names: Vec<(String, String)> = defined_name_records
        .iter()
        .map(|r| (r.name.clone(), r.formula.clone()))
        .collect();
    let has_dynamic_arrays = meta_xml_opt
        .as_deref()
        .map(metadata_xml::has_dynamic_array_metadata)
        .unwrap_or(false);

    if sheet_meta_full.len() > limits.max_sheets {
        return Err(OoxmlError::SecurityLimitExceeded(
            "workbook sheet count exceeds maximum allowed",
        ));
    }

    let wb_fname = wb_part_path.rsplit('/').next().unwrap_or("workbook.xml");
    let wb_rels_path = format!("{}_rels/{}.rels", wb_base_dir, wb_fname);
    let (rel_targets, rel_types, rel_by_type) = match entries.get(&wb_rels_path) {
        Some(raw) => {
            let s = std::str::from_utf8(raw)
                .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 workbook.xml.rels"))?;
            (
                parse_rels_targets(s),
                parse_rels_types(s),
                parse_rels_by_type_with_base(s, &wb_base_dir),
            )
        }
        None => (BTreeMap::new(), BTreeMap::new(), BTreeMap::new()),
    };

    let theme_key = rel_by_type
        .get("theme")
        .cloned()
        .unwrap_or_else(|| format!("{}theme/theme1.xml", wb_base_dir));
    let theme = match entries.get(&theme_key) {
        Some(raw) => {
            let s = std::str::from_utf8(raw)
                .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 theme1.xml"))?;
            parse_theme_xml(s)
        }
        None => ThemePalette::default(),
    };

    let styles_key = rel_by_type
        .get("styles")
        .cloned()
        .unwrap_or_else(|| format!("{}styles.xml", wb_base_dir));
    let styles = match entries.remove(&styles_key) {
        Some(raw) => {
            let s = std::str::from_utf8(&raw)
                .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 styles.xml"))?;
            parse_styles_xml(s, theme)
        }
        None => StyleRegistry::default(),
    };

    let sst_key = rel_by_type
        .get("sharedStrings")
        .cloned()
        .unwrap_or_else(|| format!("{}sharedStrings.xml", wb_base_dir));
    let sst_raw_opt = entries.remove(&sst_key);
    let sst_entries = match sst_raw_opt.as_deref() {
        Some(raw) => parse_sst_xml_with_phonetics(
            std::str::from_utf8(raw).map_err(|_| OoxmlError::MalformedXml("invalid UTF8 sst"))?,
            limits,
        )?,
        None => Vec::new(),
    };

    // Keep [Content_Types].xml, _rels/.rels, and workbook.xml.rels in preserved_parts for lossless merge on export
    let mut total_cells_decoded = 0usize;
    let mut sheets = Vec::with_capacity(sheet_meta_full.len());
    let mut sheet_formula_modes = Vec::with_capacity(sheet_meta_full.len());
    let mut tables = Vec::new();
    for (idx, (name, rid_opt, sheet_vis)) in sheet_meta_full.into_iter().enumerate() {
        let rel_type_opt = rid_opt
            .as_deref()
            .and_then(|rid| rel_types.get(rid))
            .map(|s| s.as_str());
        let resolved_key_opt = rid_opt
            .as_deref()
            .and_then(|rid| rel_targets.get(rid))
            .map(|target| resolve_rel_target_with_base(&wb_base_dir, target));

        let sheet_kind = rel_type_opt
            .map(SheetKind::from_rel_type)
            .unwrap_or_else(|| {
                resolved_key_opt
                    .as_deref()
                    .map(SheetKind::from_part_path)
                    .unwrap_or(SheetKind::Worksheet)
            });

        if sheet_kind != SheetKind::Worksheet {
            let actual_key = resolved_key_opt
                .filter(|k| entries.contains_key(k))
                .ok_or(OoxmlError::MalformedXml("missing non-worksheet sheet xml"))?;
            let raw_bytes = entries
                .get(&actual_key)
                .ok_or(OoxmlError::MalformedXml("missing non-worksheet sheet xml"))?
                .clone();
            let raw_str = std::str::from_utf8(&raw_bytes)
                .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 non-worksheet sheet"))?;
            let _ = XmlTokenReader::with_max_depth(raw_str, limits.max_xml_depth)?;

            let (mut parsed_sheet, f_modes) =
                if sheet_kind == SheetKind::Macrosheet && raw_str.contains("<sheetData") {
                    parse_worksheet_xml_with_modes_and_limits(
                        &name,
                        raw_str,
                        &sst_entries,
                        &vm_errors,
                        limits,
                        &mut total_cells_decoded,
                    )?
                } else {
                    (SparseSheet::new_with_kind(&name, sheet_kind), Vec::new())
                };
            parsed_sheet.kind = sheet_kind;
            parsed_sheet.visibility = sheet_vis;
            parsed_sheet.ooxml_part_path = Some(actual_key);
            sheets.push(parsed_sheet);
            sheet_formula_modes.push(f_modes);
            continue;
        }

        let key = resolved_key_opt
            .unwrap_or_else(|| format!("{}worksheets/sheet{}.xml", wb_base_dir, idx + 1));

        let actual_key = if entries.contains_key(&key) {
            key
        } else {
            format!("{}worksheets/sheet{}.xml", wb_base_dir, idx + 1)
        };
        let ws_raw = entries
            .remove(&actual_key)
            .ok_or(OoxmlError::MalformedXml("missing worksheet xml"))?;
        let ws_str = std::str::from_utf8(&ws_raw)
            .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 worksheet"))?;
        let (mut parsed_sheet, f_modes) = parse_worksheet_xml_with_modes_and_limits(
            &name,
            ws_str,
            &sst_entries,
            &vm_errors,
            limits,
            &mut total_cells_decoded,
        )?;
        parsed_sheet.kind = SheetKind::Worksheet;
        parsed_sheet.visibility = sheet_vis;
        parsed_sheet.ooxml_part_path = Some(actual_key.clone());
        parse_active_autofilters_into(ws_str, &mut parsed_sheet.active_filter_rects);
        parsed_sheet.sync_hidden_bitboards_from_row_props();

        let (ws_dir, ws_fname) = match actual_key.rfind('/') {
            Some(pos) => (&actual_key[..=pos], &actual_key[pos + 1..]),
            None => ("", actual_key.as_str()),
        };
        let ws_rels_key = format!("{}_rels/{}.rels", ws_dir, ws_fname);
        let wrels_opt = entries
            .get(&ws_rels_key)
            .and_then(|r| std::str::from_utf8(r).ok());
        parsed_sheet.hyperlinks = hyperlinks_xml::parse_worksheet_hyperlinks(ws_str, wrels_opt);
        if let Some(wrels_raw) = entries.get(&ws_rels_key) {
            if let Ok(wrels_str) = std::str::from_utf8(wrels_raw) {
                for tag in styles_xml::extract_self_or_open_tags(wrels_str, "<Relationship") {
                    if let (Some(ty), Some(target)) =
                        (extract_attr(tag, "Type"), extract_attr(tag, "Target"))
                    {
                        if ty.ends_with("/table") {
                            let tbl_key = normalize_xl_target(target);
                            if let Some(tbl_raw) = entries.get(&tbl_key) {
                                if let Ok(tbl_str) = std::str::from_utf8(tbl_raw) {
                                    if let Some((spec, af_opt)) =
                                        parse_table_xml(tbl_str, SheetId(idx as u16))
                                    {
                                        if let Some(af) = af_opt {
                                            if !parsed_sheet.active_filter_rects.contains(&af) {
                                                parsed_sheet.active_filter_rects.push(af);
                                            }
                                            parsed_sheet.sync_hidden_bitboards_from_row_props();
                                        }
                                        tables.push(spec);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        sheets.push(parsed_sheet);
        sheet_formula_modes.push(f_modes);
    }

    let has_macrosheet = sheets.iter().any(|s| s.kind == SheetKind::Macrosheet);
    if has_macrosheet {
        if let Some(sst_raw) = sst_raw_opt {
            entries.insert("xl/sharedStrings.xml".to_owned(), sst_raw);
        }
    }

    let pinned_now_serial = detect_pinned_now_serial(&sheets);
    let any_dyn = has_dynamic_arrays
        || sheet_formula_modes.iter().any(|v| {
            v.iter()
                .any(|(_, k)| matches!(k, OoxmlFormulaKind::DynamicArray))
        });
    Ok(OoxmlPackage {
        sheets,
        styles,
        date_1904,
        date_system,
        workbook_content_kind,
        calc_pr,
        workbook_view,
        defined_name_records,
        pinned_now_serial,
        defined_names,
        scoped_defined_names,
        tables,
        sheet_formula_modes,
        has_dynamic_arrays: any_dyn,
        preserved_parts: entries,
    })
}

pub(crate) fn parse_active_autofilters_into(xml: &str, out: &mut Vec<CellRect>) {
    for body in extract_tag_bodies(xml, "<autoFilter", "</autoFilter>") {
        if body.contains("<filterColumn") {
            for tag in styles_xml::extract_self_or_open_tags(xml, "<autoFilter") {
                if let Some(r_str) = extract_attr(tag, "ref") {
                    if let Ok(rect) = CellRect::from_a1_range(r_str) {
                        if !out.contains(&rect) {
                            out.push(rect);
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn parse_table_xml(
    xml: &str,
    sheet_id: SheetId,
) -> Option<(TableSpec, Option<CellRect>)> {
    let tbl_tag = styles_xml::extract_self_or_open_tags(xml, "<table")
        .into_iter()
        .next()?;
    let ref_str = extract_attr(tbl_tag, "ref")?;
    let rect = CellRect::from_a1_range(ref_str).ok()?;
    let id = extract_attr(tbl_tag, "id")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    let name = extract_attr(tbl_tag, "name")
        .map(xml_unescape)
        .unwrap_or_else(|| format!("Table{}", id));
    let display_name = extract_attr(tbl_tag, "displayName")
        .map(xml_unescape)
        .unwrap_or_else(|| name.clone());
    let header_rows = extract_attr(tbl_tag, "headerRowCount")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    let totals_shown = extract_attr(tbl_tag, "totalsRowShown")
        .map(|v| !(v == "0" || v.eq_ignore_ascii_case("false")))
        .unwrap_or(true);
    let raw_totals = extract_attr(tbl_tag, "totalsRowCount")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let totals_rows = if totals_shown { raw_totals } else { 0 };

    let mut columns = Vec::new();
    for col_tag in styles_xml::extract_self_or_open_tags(xml, "<tableColumn") {
        if let Some(col_name) = extract_attr(col_tag, "name") {
            columns.push(xml_unescape_xstring(col_name));
        }
    }

    let mut active_filter = None;
    let mut tmp = Vec::new();
    parse_active_autofilters_into(xml, &mut tmp);
    if let Some(fr) = tmp.into_iter().next() {
        active_filter = Some(fr);
    }

    Some((
        TableSpec {
            id,
            name,
            display_name,
            sheet_id,
            rect,
            header_rows,
            totals_rows,
            columns,
        },
        active_filter,
    ))
}

pub(crate) fn normalize_xl_target(target: &str) -> String {
    let clean = target.replace('\\', "/");
    let clean = clean.trim_start_matches('/');
    let clean = clean.strip_prefix("../").unwrap_or(clean);
    if clean.starts_with("xl/") {
        clean.to_owned()
    } else {
        format!("xl/{}", clean)
    }
}

pub(crate) fn extract_tag_bodies<'a>(
    xml: &'a str,
    open_prefix: &str,
    _close_tag: &str,
) -> Vec<&'a str> {
    let target_local = strip_xml_prefix(open_prefix.trim_start_matches('<'));
    let mut out = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rel = match xml[i..].find('<') {
            Some(p) => p,
            None => break,
        };
        let start = i + rel;
        let next_b = bytes.get(start + 1).copied().unwrap_or(0);
        if next_b == b'/' || next_b == b'!' || next_b == b'?' {
            i = start + 2;
            continue;
        }
        let mut gt_opt = None;
        let mut quote_ch: u8 = 0;
        let mut j = start + 1;
        while j < bytes.len() {
            let b = bytes[j];
            if quote_ch != 0 {
                if b == quote_ch {
                    quote_ch = 0;
                }
            } else if b == b'"' || b == b'\'' {
                quote_ch = b;
            } else if b == b'>' {
                gt_opt = Some(j);
                break;
            }
            j += 1;
        }
        let gt = match gt_opt {
            Some(g) => g,
            None => break,
        };
        let inside = &xml[start + 1..gt];
        let self_closed = inside.trim_end().ends_with('/');
        let trimmed = inside.trim_end_matches('/').trim_end();
        let name_end = trimmed
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(trimmed.len());
        let raw_name = &trimmed[..name_end];
        if strip_xml_prefix(raw_name) != target_local {
            i = gt + 1;
            continue;
        }
        if self_closed {
            i = gt + 1;
            continue;
        }
        let exact_close = format!("</{}>", raw_name);
        let body_start = gt + 1;
        match xml[body_start..].find(&exact_close) {
            Some(end_rel) => {
                out.push(&xml[body_start..body_start + end_rel]);
                i = body_start + end_rel + exact_close.len();
            }
            None => break,
        }
    }
    out
}

pub(crate) fn extract_attr<'a>(tag_header: &'a str, attr_name: &str) -> Option<&'a str> {
    let trimmed = tag_header
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim_end_matches('/')
        .trim();
    let idx = trimmed.find(|c: char| c.is_ascii_whitespace())?;
    let attrs_raw = trimmed[idx..].trim();
    let local_target = strip_xml_prefix(attr_name);
    get_attr_exact_or_local(attrs_raw, attr_name, local_target)
}

pub(crate) fn strip_tag_blocks(xml: &str, open_prefix: &str, close_tag: &str) -> String {
    if !xml.contains(open_prefix) {
        return xml.to_owned();
    }
    let mut out = String::with_capacity(xml.len());
    let mut cursor = xml;
    while let Some(pos) = cursor.find(open_prefix) {
        let next_ch = cursor.as_bytes().get(pos + open_prefix.len()).copied();
        if !matches!(
            next_ch,
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            out.push_str(&cursor[..pos + open_prefix.len()]);
            cursor = &cursor[pos + open_prefix.len()..];
            continue;
        }
        out.push_str(&cursor[..pos]);
        let rest = &cursor[pos..];
        match rest.find(close_tag) {
            Some(end) => cursor = &rest[end + close_tag.len()..],
            None => return out,
        }
    }
    out.push_str(cursor);
    out
}

#[cfg(test)]
pub(crate) fn parse_sst_xml(xml: &str) -> Vec<String> {
    parse_sst_xml_with_phonetics(xml, &OoxmlSecurityLimits::default())
        .unwrap_or_default()
        .into_iter()
        .map(|(s, _)| s)
        .collect()
}

pub(crate) fn parse_sst_xml_with_phonetics(
    xml: &str,
    limits: &OoxmlSecurityLimits,
) -> Result<Vec<(String, Option<String>)>, OoxmlError> {
    let _ = strip_tag_blocks;
    let mut reader = XmlTokenReader::with_max_depth(xml, limits.max_xml_depth)?;
    let mut list = Vec::new();
    let mut total_bytes = 0usize;
    let mut in_si = false;
    let mut in_rph = false;
    let mut in_t = false;
    let mut cur_text = String::new();
    let mut cur_phon = String::new();

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                self_closing,
                ..
            } => match local_name {
                "si" if !self_closing => {
                    in_si = true;
                    in_rph = false;
                    in_t = false;
                    cur_text.clear();
                    cur_phon.clear();
                }
                "si" if self_closing => {
                    if list.len() >= limits.max_sst_entries {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "SST entry count exceeds limit",
                        ));
                    }
                    list.push((String::new(), None));
                }
                "rPh" if in_si && !self_closing => {
                    in_rph = true;
                }
                "t" if in_si && !self_closing => {
                    in_t = true;
                }
                _ => {}
            },
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "t" if in_si => {
                    in_t = false;
                }
                "rPh" if in_si => {
                    in_rph = false;
                }
                "si" if in_si => {
                    in_si = false;
                    if list.len() >= limits.max_sst_entries {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "SST entry count exceeds limit",
                        ));
                    }
                    total_bytes = total_bytes
                        .saturating_add(cur_text.len())
                        .saturating_add(cur_phon.len());
                    if total_bytes > limits.max_sst_total_bytes {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "SST cumulative byte size exceeds limit",
                        ));
                    }
                    let ph = if cur_phon.is_empty() {
                        None
                    } else {
                        Some(std::mem::take(&mut cur_phon))
                    };
                    list.push((std::mem::take(&mut cur_text), ph));
                }
                _ => {}
            },
            XmlEvent::Text(raw) if in_si && in_t => {
                let decoded = xml_unescape_xstring(raw);
                if in_rph {
                    cur_phon.push_str(&decoded);
                } else {
                    cur_text.push_str(&decoded);
                }
            }
            XmlEvent::CData(raw) if in_si && in_t => {
                if in_rph {
                    cur_phon.push_str(raw);
                } else {
                    cur_text.push_str(raw);
                }
            }
            _ => {}
        }
    }
    Ok(list)
}

pub(crate) fn parse_workbook_date_1904(xml: &str) -> bool {
    styles_xml::extract_self_or_open_tags(xml, "<workbookPr")
        .into_iter()
        .next()
        .and_then(|t| extract_attr(t, "date1904"))
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

pub(crate) fn parse_workbook_sheets(xml: &str) -> Vec<(String, Option<String>)> {
    let mut list = Vec::new();
    for tag in styles_xml::extract_self_or_open_tags(xml, "<sheet") {
        if let Some(raw_name) = extract_attr(tag, "name") {
            let rid = extract_attr(tag, "r:id")
                .or_else(|| extract_attr(tag, "id"))
                .map(|s| s.to_owned());
            list.push((xml_unescape(raw_name), rid));
        }
    }
    list
}

pub(crate) fn parse_scoped_defined_names(xml: &str) -> Vec<(String, Option<u16>, String)> {
    let mut out = Vec::new();
    let mut cursor = xml;
    while let Some(pos) = cursor.find("<definedName") {
        let next_ch = cursor.as_bytes().get(pos + 12).copied();
        if !matches!(
            next_ch,
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            cursor = &cursor[pos + 12..];
            continue;
        }
        let rest = &cursor[pos..];
        let gt = match rest.find('>') {
            Some(g) => g,
            None => break,
        };
        let header = &rest[..gt];
        if header.ends_with('/') {
            cursor = &rest[gt + 1..];
            continue;
        }
        let after = &rest[gt + 1..];
        let end = match after.find("</definedName>") {
            Some(e) => e,
            None => break,
        };
        if let Some(name) = extract_attr(header, "name") {
            let local_sid =
                extract_attr(header, "localSheetId").and_then(|s| s.parse::<u16>().ok());
            out.push((
                xml_unescape(name),
                local_sid,
                xml_unescape(after[..end].trim()),
            ));
        }
        cursor = &after[end + 14..];
    }
    out
}

pub(crate) fn parse_workbook_content_kind(ct_xml: &str, wb_part_path: &str) -> WorkbookContentKind {
    let target_pn = format!("/{}", wb_part_path.trim_start_matches('/'));
    if let Ok(mut reader) = XmlTokenReader::new(ct_xml) {
        while let Ok(ev) = reader.next_event() {
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name: "Override",
                    attrs_raw,
                    ..
                } => {
                    if let (Some(pn), Some(ct)) = (
                        get_attr_local(attrs_raw, "PartName"),
                        get_attr_local(attrs_raw, "ContentType"),
                    ) {
                        let pn_u = xml_unescape(pn);
                        if pn_u.eq_ignore_ascii_case(&target_pn) {
                            return WorkbookContentKind::from_content_type(&xml_unescape(ct));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    WorkbookContentKind::Workbook
}

pub(crate) fn parse_rels_targets(xml: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Ok(mut reader) = XmlTokenReader::new(xml) {
        while let Ok(ev) = reader.next_event() {
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name: "Relationship",
                    attrs_raw,
                    ..
                } => {
                    if let (Some(id), Some(target)) = (
                        get_attr_local(attrs_raw, "Id"),
                        get_attr_local(attrs_raw, "Target"),
                    ) {
                        map.insert(xml_unescape(id), xml_unescape(target));
                    }
                }
                _ => {}
            }
        }
    }
    map
}

pub(crate) fn parse_rels_types(xml: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Ok(mut reader) = XmlTokenReader::new(xml) {
        while let Ok(ev) = reader.next_event() {
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name: "Relationship",
                    attrs_raw,
                    ..
                } => {
                    if let (Some(id), Some(ty)) = (
                        get_attr_local(attrs_raw, "Id"),
                        get_attr_local(attrs_raw, "Type"),
                    ) {
                        map.insert(xml_unescape(id), xml_unescape(ty));
                    }
                }
                _ => {}
            }
        }
    }
    map
}

pub(crate) fn parse_rels_by_type_with_base(xml: &str, base_dir: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Ok(mut reader) = XmlTokenReader::new(xml) {
        while let Ok(ev) = reader.next_event() {
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name: "Relationship",
                    attrs_raw,
                    ..
                } => {
                    if let (Some(ty), Some(target)) = (
                        get_attr_local(attrs_raw, "Type"),
                        get_attr_local(attrs_raw, "Target"),
                    ) {
                        let norm = resolve_rel_target_with_base(base_dir, &xml_unescape(target));
                        if ty.ends_with("/styles") {
                            map.insert("styles".to_owned(), norm);
                        } else if ty.ends_with("/sharedStrings") {
                            map.insert("sharedStrings".to_owned(), norm);
                        } else if ty.ends_with("/theme") {
                            map.insert("theme".to_owned(), norm);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    map
}

/// Shifts unlocked A1 cell, column, and row references by `(d_row, d_col)` to rehydrate `<f t="shared" si="..."/>`
/// slave cells during OOXML decoding while leaving string literals, quoted sheet names, and function identifiers intact.
pub fn shift_a1_formula(formula: &str, d_row: i64, d_col: i64) -> String {
    if d_row == 0 && d_col == 0 {
        return formula.to_owned();
    }
    let bytes = formula.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 16);
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        if b == b'"' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'"' {
                    i += 1;
                    if i < len && bytes[i] == b'"' {
                        i += 1;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            out.push_str(&formula[start..i]);
            continue;
        }
        if b == b'\'' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\'' {
                    i += 1;
                    if i < len && bytes[i] == b'\'' {
                        i += 1;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            out.push_str(&formula[start..i]);
            continue;
        }
        if b == b'#' {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'/'
                    || bytes[i] == b'!'
                    || bytes[i] == b'?')
            {
                i += 1;
            }
            out.push_str(&formula[start..i]);
            continue;
        }
        if b.is_ascii_alphanumeric() || b == b'$' || b == b'_' || b == b'.' {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'$'
                    || bytes[i] == b'_'
                    || bytes[i] == b'.')
            {
                i += 1;
            }
            if (bytes[start].is_ascii_digit() || bytes[start] == b'.')
                && (bytes[i - 1] == b'e' || bytes[i - 1] == b'E')
                && i < len
                && (bytes[i] == b'+' || bytes[i] == b'-')
            {
                i += 1;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                out.push_str(&formula[start..i]);
                continue;
            }
            let tok = &formula[start..i];
            let next_ch = bytes.get(i).copied();
            let prev_ch = if start > 0 {
                Some(bytes[start - 1])
            } else {
                None
            };

            if next_ch == Some(b'(') || next_ch == Some(b'!') {
                out.push_str(tok);
                continue;
            }
            if !tok.eq_ignore_ascii_case("TRUE")
                && !tok.eq_ignore_ascii_case("FALSE")
                && !tok.contains('.')
                && !tok.contains('_')
            {
                if let Some(shifted) = try_shift_a1_token(tok, prev_ch, next_ch, d_row, d_col) {
                    out.push_str(&shifted);
                    continue;
                }
            }
            out.push_str(tok);
            continue;
        }
        let ch = match formula[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn try_shift_a1_token(
    tok: &str,
    prev_ch: Option<u8>,
    next_ch: Option<u8>,
    d_row: i64,
    d_col: i64,
) -> Option<String> {
    if let Ok(a) = AnchorAddr::from_a1(tok) {
        let nr = if a.lock_row {
            a.addr.row as i64
        } else {
            (a.addr.row as i64) + d_row
        };
        let nc = if a.lock_col {
            a.addr.col as i64
        } else {
            (a.addr.col as i64) + d_col
        };
        if nr < 1 || nr > EXCEL_MAX_ROWS as i64 || nc < 1 || nc > EXCEL_MAX_COLS as i64 {
            return Some("#REF!".to_owned());
        }
        let c_prefix = if a.lock_col { "$" } else { "" };
        let r_prefix = if a.lock_row { "$" } else { "" };
        return Some(format!(
            "{}{}{}{}",
            c_prefix,
            col_to_letters(nc as u16),
            r_prefix,
            nr
        ));
    }
    if prev_ch == Some(b':') || next_ch == Some(b':') {
        let lock = tok.starts_with('$');
        let clean = tok.strip_prefix('$').unwrap_or(tok);
        if !clean.is_empty() && clean.bytes().all(|c| c.is_ascii_alphabetic()) {
            if let Ok(col) = letters_to_col(clean) {
                let nc = if lock {
                    col as i64
                } else {
                    (col as i64) + d_col
                };
                if nc < 1 || nc > EXCEL_MAX_COLS as i64 {
                    return Some("#REF!".to_owned());
                }
                let p = if lock { "$" } else { "" };
                return Some(format!("{}{}", p, col_to_letters(nc as u16)));
            }
        }
        if !clean.is_empty() && clean.bytes().all(|c| c.is_ascii_digit()) {
            if let Ok(row) = clean.parse::<u32>() {
                let nr = if lock {
                    row as i64
                } else {
                    (row as i64) + d_row
                };
                if nr < 1 || nr > EXCEL_MAX_ROWS as i64 {
                    return Some("#REF!".to_owned());
                }
                let p = if lock { "$" } else { "" };
                return Some(format!("{}{}", p, nr));
            }
        }
    }
    None
}
