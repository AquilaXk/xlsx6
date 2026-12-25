use crate::package_decode::normalize_xl_target;
use crate::worksheet_encode::build_worksheet_xml;
use crate::*;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use xlsx6_grid::{
    CalcPrSpec, CellAddr, DefinedNameRecord, SheetVisibility, SparseSheet, StringPool,
    StyleRegistry, TableSpec, WorkbookViewSpec,
};

pub fn encode_xlsx(sheets: &[SparseSheet], preserved: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let default_styles = StyleRegistry::default();
    encode_xlsx_styled(sheets, &default_styles, &[], preserved)
}

pub fn encode_xlsx_styled(
    sheets: &[SparseSheet],
    styles: &StyleRegistry,
    defined_names: &[(String, String)],
    preserved: &BTreeMap<String, Vec<u8>>,
) -> Vec<u8> {
    let scoped: Vec<(String, Option<u16>, String)> = defined_names
        .iter()
        .map(|(k, v)| (k.clone(), None, v.clone()))
        .collect();
    encode_xlsx_full(sheets, styles, false, &scoped, preserved)
}

pub fn encode_xlsx_full(
    sheets: &[SparseSheet],
    styles: &StyleRegistry,
    date_1904: bool,
    scoped_defined_names: &[(String, Option<u16>, String)],
    preserved: &BTreeMap<String, Vec<u8>>,
) -> Vec<u8> {
    encode_xlsx_with_tables(
        sheets,
        styles,
        date_1904,
        scoped_defined_names,
        &[],
        preserved,
    )
}

pub fn encode_xlsx_package(pkg: &OoxmlPackage) -> Vec<u8> {
    encode_xlsx_with_schema(
        &pkg.sheets,
        &pkg.styles,
        pkg.date_1904,
        &pkg.calc_pr,
        &pkg.workbook_view,
        &pkg.defined_name_records,
        &pkg.tables,
        &pkg.sheet_formula_modes,
        pkg.has_dynamic_arrays,
        &pkg.preserved_parts,
    )
}

pub fn encode_xlsx_with_tables(
    sheets: &[SparseSheet],
    styles: &StyleRegistry,
    date_1904: bool,
    scoped_defined_names: &[(String, Option<u16>, String)],
    tables: &[TableSpec],
    preserved: &BTreeMap<String, Vec<u8>>,
) -> Vec<u8> {
    let records: Vec<DefinedNameRecord> = scoped_defined_names
        .iter()
        .map(|(name, local_sid, formula)| DefinedNameRecord {
            name: name.clone(),
            local_sheet_id: *local_sid,
            formula: formula.clone(),
            hidden: name == "_xlnm._FilterDatabase",
            comment: None,
        })
        .collect();
    encode_xlsx_with_schema(
        sheets,
        styles,
        date_1904,
        &CalcPrSpec::default(),
        &WorkbookViewSpec::default(),
        &records,
        tables,
        &[],
        false,
        preserved,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn encode_xlsx_with_schema(
    sheets: &[SparseSheet],
    styles: &StyleRegistry,
    date_1904: bool,
    calc_pr: &CalcPrSpec,
    workbook_view: &WorkbookViewSpec,
    defined_name_records: &[DefinedNameRecord],
    tables: &[TableSpec],
    sheet_formula_modes: &[Vec<(CellAddr, OoxmlFormulaKind)>],
    force_dynamic_metadata: bool,
    preserved: &BTreeMap<String, Vec<u8>>,
) -> Vec<u8> {
    let mut entries = preserved.clone();
    let mut sst = StringPool::default();
    let mut total_sst_refs = 0usize;

    for t in tables {
        let part_key = format!("xl/tables/table{}.xml", t.id);
        entries
            .entry(part_key)
            .or_insert_with(|| build_table_xml(t).into_bytes());
    }

    let mut sst_phonetics: HashMap<u32, String> = HashMap::new();
    let mut sheet_xmls = Vec::with_capacity(sheets.len());
    for (idx, sheet) in sheets.iter().enumerate() {
        let sheet_tables: Vec<&TableSpec> = tables
            .iter()
            .filter(|t| t.sheet_id.0 as usize == idx)
            .collect();
        let ws_rels_key = format!("xl/worksheets/_rels/sheet{}.xml.rels", idx + 1);
        let mut table_rids = Vec::new();
        if !sheet_tables.is_empty() {
            if let Some(existing_raw) = entries.get(&ws_rels_key).cloned() {
                if let Ok(existing_str) = std::str::from_utf8(&existing_raw) {
                    let mut updated = existing_str.to_owned();
                    let mut existing_targets = Vec::new();
                    for tag in styles_xml::extract_self_or_open_tags(existing_str, "<Relationship")
                    {
                        if let (Some(rid), Some(ty), Some(tgt)) = (
                            extract_attr(tag, "Id"),
                            extract_attr(tag, "Type"),
                            extract_attr(tag, "Target"),
                        ) {
                            if ty.ends_with("/table") {
                                table_rids.push(rid.to_owned());
                                existing_targets.push(normalize_xl_target(tgt));
                            }
                        }
                    }
                    for t in &sheet_tables {
                        let expected_part = format!("xl/tables/table{}.xml", t.id);
                        if !existing_targets.iter().any(|x| x == &expected_part) {
                            let new_rid = format!("rIdTbl{}", t.id);
                            let rel_tag = format!(
                                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/table\" Target=\"../tables/table{}.xml\"/>",
                                new_rid, t.id
                            );
                            if let Some(close_pos) = updated.rfind("</Relationships>") {
                                updated.insert_str(close_pos, &rel_tag);
                                table_rids.push(new_rid);
                            }
                        }
                    }
                    entries.insert(ws_rels_key.clone(), updated.into_bytes());
                }
            } else {
                let mut rels_xml = String::from(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
                );
                for (k, t) in sheet_tables.iter().enumerate() {
                    let rid = format!("rIdTbl{}", k + 1);
                    let _ = write!(rels_xml,
                        "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/table\" Target=\"../tables/table{}.xml\"/>",
                        rid, t.id
                    );
                    table_rids.push(rid);
                }
                rels_xml.push_str("</Relationships>");
                entries.insert(ws_rels_key.clone(), rels_xml.into_bytes());
            }
        }

        let existing_rels_str = entries
            .get(&ws_rels_key)
            .and_then(|raw| std::str::from_utf8(raw).ok())
            .map(|s| s.to_owned());
        let (hyperlink_rids, updated_rels_opt) = hyperlinks_xml::prepare_worksheet_hyperlink_rids(
            &sheet.hyperlinks,
            existing_rels_str.as_deref(),
        );
        if let Some(new_rels) = updated_rels_opt {
            entries.insert(ws_rels_key.clone(), new_rels.into_bytes());
        }
        let f_modes_slice = sheet_formula_modes
            .get(idx)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        let is_selected = sheet.sheet_view.tab_selected || (idx as u16 == workbook_view.active_tab);
        let preserved_drawing_rids = extract_drawing_rids_from_ws_rels(
            entries
                .get(&ws_rels_key)
                .and_then(|raw| std::str::from_utf8(raw).ok()),
        );
        sheet_xmls.push(build_worksheet_xml(
            sheet,
            is_selected,
            &table_rids,
            &hyperlink_rids,
            &preserved_drawing_rids,
            f_modes_slice,
            &styles.theme,
            &mut sst,
            &mut sst_phonetics,
            &mut total_sst_refs,
        ));
    }

    let table_parts: Vec<String> = entries
        .keys()
        .filter(|k| k.starts_with("xl/tables/") && k.ends_with(".xml"))
        .cloned()
        .collect();

    entries
        .entry("docProps/app.xml".to_owned())
        .or_insert_with(|| build_doc_props_app_xml().into_bytes());
    entries
        .entry("docProps/core.xml".to_owned())
        .or_insert_with(|| build_doc_props_core_xml().into_bytes());
    let any_dyn_formula = force_dynamic_metadata
        || sheet_formula_modes.iter().any(|v| {
            v.iter()
                .any(|(_, k)| matches!(k, OoxmlFormulaKind::DynamicArray))
        });
    if any_dyn_formula && !entries.contains_key("xl/metadata.xml") {
        entries.insert(
            "xl/metadata.xml".to_owned(),
            metadata_xml::build_dynamic_array_metadata_xml().into_bytes(),
        );
    }
    let has_meta_part = entries.contains_key("xl/metadata.xml");
    let has_theme_part = entries.contains_key("xl/theme/theme1.xml");

    let prev_ct = entries
        .get("[Content_Types].xml")
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(|s| s.to_owned());
    let prev_root_rels = entries
        .get("_rels/.rels")
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(|s| s.to_owned());
    let prev_wb_rels = entries
        .get("xl/_rels/workbook.xml.rels")
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(|s| s.to_owned());

    entries.retain(|k, _| !k.starts_with("xl/worksheets/sheet") || !k.ends_with(".xml"));
    entries.remove("xl/calcChain.xml");
    for (idx, xml) in sheet_xmls.into_iter().enumerate() {
        entries.insert(
            format!("xl/worksheets/sheet{}.xml", idx + 1),
            xml.into_bytes(),
        );
    }
    entries.insert(
        "xl/styles.xml".to_owned(),
        build_styles_xml(styles).into_bytes(),
    );
    entries.insert(
        "xl/sharedStrings.xml".to_owned(),
        build_shared_strings_xml_with_phonetics(&sst, &sst_phonetics, total_sst_refs).into_bytes(),
    );
    let (wb_rels_xml, sheet_rids) = build_merged_workbook_rels_xml(
        sheets.len(),
        has_meta_part,
        has_theme_part,
        prev_wb_rels.as_deref(),
        &entries,
    );
    entries.insert(
        "xl/workbook.xml".to_owned(),
        build_workbook_xml_with_rids(
            sheets,
            &sheet_rids,
            date_1904,
            workbook_view,
            calc_pr,
            defined_name_records,
        )
        .into_bytes(),
    );
    entries.insert(
        "xl/_rels/workbook.xml.rels".to_owned(),
        wb_rels_xml.into_bytes(),
    );
    entries.insert(
        "_rels/.rels".to_owned(),
        build_merged_root_rels_xml(prev_root_rels.as_deref(), &entries).into_bytes(),
    );
    entries.insert(
        "[Content_Types].xml".to_owned(),
        build_merged_content_types_xml(
            sheets.len(),
            &table_parts,
            has_meta_part,
            has_theme_part,
            prev_ct.as_deref(),
            &entries,
        )
        .into_bytes(),
    );

    write_opc_zip(&entries)
}

pub(crate) fn build_table_xml(t: &TableSpec) -> String {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<table xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" id=\"{}\" name=\"{}\" displayName=\"{}\" ref=\"{}\" headerRowCount=\"{}\"",
        t.id,
        xml_escape(&t.name),
        xml_escape(&t.display_name),
        t.rect.to_a1_range(),
        t.header_rows
    );
    if t.totals_rows > 0 {
        let _ = write!(
            xml,
            " totalsRowCount=\"{}\" totalsRowShown=\"1\"",
            t.totals_rows
        );
    } else {
        xml.push_str(" totalsRowShown=\"0\"");
    }
    xml.push('>');
    let col_count = (t.rect.max_col - t.rect.min_col + 1) as usize;
    let _ = write!(xml, "<tableColumns count=\"{}\">", col_count);
    for i in 0..col_count {
        let col_name = t
            .columns
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("Column{}", i + 1));
        let _ = write!(
            xml,
            "<tableColumn id=\"{}\" name=\"{}\"/>",
            i + 1,
            xml_escape_xstring(&col_name)
        );
    }
    xml.push_str("</tableColumns>");
    xml.push_str("<tableStyleInfo name=\"TableStyleMedium2\" showFirstColumn=\"0\" showLastColumn=\"0\" showRowStripes=\"1\" showColumnStripes=\"0\"/>");
    xml.push_str("</table>");
    xml
}

pub(crate) fn build_content_types_xml(
    sheet_count: usize,
    table_parts: &[String],
    has_meta: bool,
    has_theme: bool,
) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
<Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>\
<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
<Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>",
    );
    for i in 1..=sheet_count {
        let _ = write!(xml,
            "<Override PartName=\"/xl/worksheets/sheet{}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>",
            i
        );
    }
    if has_theme {
        xml.push_str("<Override PartName=\"/xl/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>");
    }
    if has_meta {
        xml.push_str("<Override PartName=\"/xl/metadata.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml\"/>");
    }
    for tp in table_parts {
        let _ = write!(xml,
            "<Override PartName=\"/{}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml\"/>",
            tp
        );
    }
    xml.push_str("</Types>");
    xml
}

pub(crate) fn build_root_rels_xml() -> String {
    String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
<Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/>\
</Relationships>",
    )
}

pub(crate) fn build_doc_props_app_xml() -> String {
    String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\">\
<Application>xlsx6</Application>\
<AppVersion>0.4.0000</AppVersion>\
</Properties>",
    )
}

pub(crate) fn build_doc_props_core_xml() -> String {
    String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
<dc:creator>xlsx6</dc:creator>\
</cp:coreProperties>",
    )
}

pub(crate) fn build_workbook_xml(
    sheets: &[SparseSheet],
    date_1904: bool,
    workbook_view: &WorkbookViewSpec,
    calc_pr: &CalcPrSpec,
    defined_name_records: &[DefinedNameRecord],
) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
    );
    if date_1904 {
        xml.push_str("<workbookPr date1904=\"1\"/>");
    } else {
        xml.push_str("<workbookPr/>");
    }
    views_xml::write_workbook_view_xml(&mut xml, workbook_view);
    xml.push_str("<sheets>");
    for (idx, sheet) in sheets.iter().enumerate() {
        let state_attr = match sheet.visibility {
            SheetVisibility::Visible => "",
            SheetVisibility::Hidden => " state=\"hidden\"",
            SheetVisibility::VeryHidden => " state=\"veryHidden\"",
        };
        let _ = write!(
            xml,
            "<sheet name=\"{}\" sheetId=\"{}\"{} r:id=\"rId{}\"/>",
            xml_escape(&sheet.name),
            idx + 1,
            state_attr,
            idx + 1
        );
    }
    xml.push_str("</sheets>");
    defined_names_xml::write_defined_name_records(&mut xml, defined_name_records);
    views_xml::write_calc_pr_xml(&mut xml, calc_pr);
    xml.push_str("</workbook>");
    xml
}

pub(crate) fn build_workbook_rels_xml(
    sheet_count: usize,
    has_meta: bool,
    has_theme: bool,
) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for i in 1..=sheet_count {
        let _ = write!(xml,
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{}.xml\"/>",
            i, i
        );
    }
    let mut next_id = sheet_count + 1;
    let _ = write!(xml,
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>",
        next_id
    );
    next_id += 1;
    let _ = write!(xml,
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/>",
        next_id
    );
    next_id += 1;
    if has_theme {
        let _ = write!(xml,
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"theme/theme1.xml\"/>",
            next_id
        );
        next_id += 1;
    }
    if has_meta {
        let _ = write!(xml,
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata\" Target=\"metadata.xml\"/>",
            next_id
        );
    }
    xml.push_str("</Relationships>");
    xml
}

pub(crate) fn build_shared_strings_xml_with_phonetics(
    sst: &StringPool,
    phonetics: &HashMap<u32, String>,
    total_refs: usize,
) -> String {
    let entries = sst.entries();
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"{}\" uniqueCount=\"{}\">",
        total_refs,
        entries.len()
    );
    for (idx, text) in entries.iter().enumerate() {
        let char_len = text.chars().count();
        if let Some(ph) = phonetics.get(&(idx as u32)) {
            let _ = write!(
                xml,
                "<si><t xml:space=\"preserve\">{}</t><rPh sb=\"0\" eb=\"{}\"><t xml:space=\"preserve\">{}</t></rPh></si>",
                xml_escape_xstring(text),
                char_len,
                xml_escape_xstring(ph)
            );
        } else {
            let _ = write!(
                xml,
                "<si><t xml:space=\"preserve\">{}</t></si>",
                xml_escape_xstring(text)
            );
        }
    }
    xml.push_str("</sst>");
    xml
}

pub(crate) fn extract_drawing_rids_from_ws_rels(
    rels_xml: Option<&str>,
) -> (Vec<String>, Vec<String>) {
    let mut drawings = Vec::new();
    let mut legacy_vml = Vec::new();
    let xml = match rels_xml {
        Some(x) => x,
        None => return (drawings, legacy_vml),
    };
    let mut reader = match XmlTokenReader::new(xml) {
        Ok(r) => r,
        Err(_) => return (drawings, legacy_vml),
    };
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "Relationship",
                attrs_raw,
                ..
            } => {
                if let (Some(rid), Some(ty)) = (
                    get_attr_local(attrs_raw, "Id"),
                    get_attr_local(attrs_raw, "Type"),
                ) {
                    if ty.ends_with("/drawing") {
                        drawings.push(xml_unescape(rid));
                    } else if ty.ends_with("/vmlDrawing") {
                        legacy_vml.push(xml_unescape(rid));
                    }
                }
            }
            _ => {}
        }
    }
    (drawings, legacy_vml)
}

pub(crate) fn build_workbook_xml_with_rids(
    sheets: &[SparseSheet],
    sheet_rids: &[String],
    date_1904: bool,
    workbook_view: &WorkbookViewSpec,
    calc_pr: &CalcPrSpec,
    defined_name_records: &[DefinedNameRecord],
) -> String {
    let _ = (
        build_content_types_xml,
        build_root_rels_xml,
        build_workbook_xml,
        build_workbook_rels_xml,
    );
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
    );
    if date_1904 {
        xml.push_str("<workbookPr date1904=\"1\"/>");
    } else {
        xml.push_str("<workbookPr/>");
    }
    views_xml::write_workbook_view_xml(&mut xml, workbook_view);
    xml.push_str("<sheets>");
    for (idx, sheet) in sheets.iter().enumerate() {
        let state_attr = match sheet.visibility {
            SheetVisibility::Visible => "",
            SheetVisibility::Hidden => " state=\"hidden\"",
            SheetVisibility::VeryHidden => " state=\"veryHidden\"",
        };
        let rid = sheet_rids.get(idx).map(|s| s.as_str()).unwrap_or("rId1");
        let _ = write!(
            xml,
            "<sheet name=\"{}\" sheetId=\"{}\"{} r:id=\"{}\"/>",
            xml_escape(&sheet.name),
            idx + 1,
            state_attr,
            xml_escape(rid)
        );
    }
    xml.push_str("</sheets>");
    defined_names_xml::write_defined_name_records(&mut xml, defined_name_records);
    views_xml::write_calc_pr_xml(&mut xml, calc_pr);
    xml.push_str("</workbook>");
    xml
}

pub(crate) fn build_merged_root_rels_xml(
    prev_xml: Option<&str>,
    entries: &BTreeMap<String, Vec<u8>>,
) -> String {
    let mut preserved_rels: Vec<(String, String, String)> = Vec::new();
    let mut used_ids = std::collections::HashSet::new();
    if let Some(xml) = prev_xml {
        if let Ok(mut reader) = XmlTokenReader::new(xml) {
            while let Ok(ev) = reader.next_event() {
                match ev {
                    XmlEvent::Eof => break,
                    XmlEvent::StartElement {
                        local_name: "Relationship",
                        attrs_raw,
                        ..
                    } => {
                        if let (Some(id), Some(ty), Some(tgt)) = (
                            get_attr_local(attrs_raw, "Id"),
                            get_attr_local(attrs_raw, "Type"),
                            get_attr_local(attrs_raw, "Target"),
                        ) {
                            let is_managed = ty.ends_with("/officeDocument")
                                || ty.ends_with("/core-properties")
                                || ty.ends_with("/extended-properties");
                            if !is_managed {
                                let norm = tgt.trim_start_matches('/').replace('\\', "/");
                                if entries.contains_key(&norm) {
                                    let uid = xml_unescape(id);
                                    used_ids.insert(uid.clone());
                                    preserved_rels.push((uid, xml_unescape(ty), xml_unescape(tgt)));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let mut next_num = 1usize;
    let mut alloc_id = || -> String {
        loop {
            let cand = format!("rId{}", next_num);
            next_num += 1;
            if used_ids.insert(cand.clone()) {
                return cand;
            }
        }
    };
    let rid_doc = alloc_id();
    let rid_core = alloc_id();
    let rid_app = alloc_id();
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    let _ = write!(
        xml,
        "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>",
        rid_doc
    );
    let _ = write!(
        xml,
        "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>",
        rid_core
    );
    let _ = write!(
        xml,
        "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/>",
        rid_app
    );
    for (id, ty, tgt) in preserved_rels {
        let _ = write!(
            xml,
            "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>",
            xml_escape(&id),
            xml_escape(&ty),
            xml_escape(&tgt)
        );
    }
    xml.push_str("</Relationships>");
    xml
}

pub(crate) fn build_merged_workbook_rels_xml(
    sheet_count: usize,
    has_meta: bool,
    has_theme: bool,
    prev_xml: Option<&str>,
    entries: &BTreeMap<String, Vec<u8>>,
) -> (String, Vec<String>) {
    let mut preserved_rels: Vec<(String, String, String, Option<String>)> = Vec::new();
    let mut used_ids = std::collections::HashSet::new();
    if let Some(xml) = prev_xml {
        if let Ok(mut reader) = XmlTokenReader::new(xml) {
            while let Ok(ev) = reader.next_event() {
                match ev {
                    XmlEvent::Eof => break,
                    XmlEvent::StartElement {
                        local_name: "Relationship",
                        attrs_raw,
                        ..
                    } => {
                        if let (Some(id), Some(ty), Some(tgt)) = (
                            get_attr_local(attrs_raw, "Id"),
                            get_attr_local(attrs_raw, "Type"),
                            get_attr_local(attrs_raw, "Target"),
                        ) {
                            let mode = get_attr_local(attrs_raw, "TargetMode").map(xml_unescape);
                            let is_managed = ty.ends_with("/worksheet")
                                || ty.ends_with("/styles")
                                || ty.ends_with("/sharedStrings")
                                || ty.ends_with("/theme")
                                || ty.ends_with("/sheetMetadata")
                                || ty.ends_with("/calcChain");
                            if !is_managed {
                                let is_external = mode
                                    .as_deref()
                                    .map(|m| m.eq_ignore_ascii_case("External"))
                                    .unwrap_or(false);
                                let norm = normalize_xl_target(tgt);
                                if is_external || entries.contains_key(&norm) {
                                    let uid = xml_unescape(id);
                                    used_ids.insert(uid.clone());
                                    preserved_rels.push((
                                        uid,
                                        xml_unescape(ty),
                                        xml_unescape(tgt),
                                        mode,
                                    ));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut next_num = 1usize;
    let mut alloc_id = || -> String {
        loop {
            let cand = format!("rId{}", next_num);
            next_num += 1;
            if used_ids.insert(cand.clone()) {
                return cand;
            }
        }
    };

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    let mut sheet_rids = Vec::with_capacity(sheet_count);
    for i in 1..=sheet_count {
        let rid = alloc_id();
        let _ = write!(
            xml,
            "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{}.xml\"/>",
            rid, i
        );
        sheet_rids.push(rid);
    }
    let rid_styles = alloc_id();
    let _ = write!(
        xml,
        "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>",
        rid_styles
    );
    let rid_sst = alloc_id();
    let _ = write!(
        xml,
        "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/>",
        rid_sst
    );
    if has_theme {
        let rid_theme = alloc_id();
        let _ = write!(
            xml,
            "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"theme/theme1.xml\"/>",
            rid_theme
        );
    }
    if has_meta {
        let rid_meta = alloc_id();
        let _ = write!(
            xml,
            "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata\" Target=\"metadata.xml\"/>",
            rid_meta
        );
    }
    for (id, ty, tgt, mode_opt) in preserved_rels {
        if let Some(m) = mode_opt {
            let _ = write!(
                xml,
                "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\" TargetMode=\"{}\"/>",
                xml_escape(&id),
                xml_escape(&ty),
                xml_escape(&tgt),
                xml_escape(&m)
            );
        } else {
            let _ = write!(
                xml,
                "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>",
                xml_escape(&id),
                xml_escape(&ty),
                xml_escape(&tgt)
            );
        }
    }
    xml.push_str("</Relationships>");
    (xml, sheet_rids)
}

pub(crate) fn build_merged_content_types_xml(
    sheet_count: usize,
    table_parts: &[String],
    has_meta: bool,
    has_theme: bool,
    prev_xml: Option<&str>,
    entries: &BTreeMap<String, Vec<u8>>,
) -> String {
    let mut defaults: BTreeMap<String, String> = BTreeMap::new();
    defaults.insert(
        "rels".to_owned(),
        "application/vnd.openxmlformats-package.relationships+xml".to_owned(),
    );
    defaults.insert("xml".to_owned(), "application/xml".to_owned());

    let mut preserved_overrides: BTreeMap<String, String> = BTreeMap::new();
    if let Some(xml) = prev_xml {
        if let Ok(mut reader) = XmlTokenReader::new(xml) {
            while let Ok(ev) = reader.next_event() {
                match ev {
                    XmlEvent::Eof => break,
                    XmlEvent::StartElement {
                        local_name: "Default",
                        attrs_raw,
                        ..
                    } => {
                        if let (Some(ext), Some(ct)) = (
                            get_attr_local(attrs_raw, "Extension"),
                            get_attr_local(attrs_raw, "ContentType"),
                        ) {
                            let ext_l = xml_unescape(ext).to_ascii_lowercase();
                            defaults.entry(ext_l).or_insert_with(|| xml_unescape(ct));
                        }
                    }
                    XmlEvent::StartElement {
                        local_name: "Override",
                        attrs_raw,
                        ..
                    } => {
                        if let (Some(pn), Some(ct)) = (
                            get_attr_local(attrs_raw, "PartName"),
                            get_attr_local(attrs_raw, "ContentType"),
                        ) {
                            let raw_pn = xml_unescape(pn);
                            let key = raw_pn.trim_start_matches('/').to_owned();
                            let is_managed = key == "xl/workbook.xml"
                                || key == "xl/styles.xml"
                                || key == "xl/sharedStrings.xml"
                                || key == "docProps/core.xml"
                                || key == "docProps/app.xml"
                                || key == "xl/theme/theme1.xml"
                                || key == "xl/metadata.xml"
                                || key == "xl/calcChain.xml"
                                || (key.starts_with("xl/worksheets/sheet")
                                    && key.ends_with(".xml"))
                                || (key.starts_with("xl/tables/") && key.ends_with(".xml"));
                            if !is_managed && entries.contains_key(&key) {
                                preserved_overrides.insert(format!("/{}", key), xml_unescape(ct));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // Auto-register defaults for common media/VML extensions if present in entries
    for k in entries.keys() {
        if let Some(ext) = k.rsplit('.').next() {
            let ext_l = ext.to_ascii_lowercase();
            let auto_ct = match ext_l.as_str() {
                "png" => Some("image/png"),
                "jpg" | "jpeg" => Some("image/jpeg"),
                "gif" => Some("image/gif"),
                "svg" => Some("image/svg+xml"),
                "emf" => Some("image/x-emf"),
                "wmf" => Some("image/x-wmf"),
                "vml" => Some("application/vnd.openxmlformats-officedocument.vmlDrawing"),
                "bin" => Some(
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.printerSettings",
                ),
                _ => None,
            };
            if let Some(ct) = auto_ct {
                defaults.entry(ext_l).or_insert_with(|| ct.to_owned());
            }
        }
        if k.starts_with("xl/comments") && k.ends_with(".xml") {
            preserved_overrides
                .entry(format!("/{}", k))
                .or_insert_with(|| {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"
                        .to_owned()
                });
        } else if k.starts_with("xl/drawings/drawing") && k.ends_with(".xml") {
            preserved_overrides
                .entry(format!("/{}", k))
                .or_insert_with(|| {
                    "application/vnd.openxmlformats-officedocument.drawing+xml".to_owned()
                });
        } else if k.starts_with("xl/charts/chart") && k.ends_with(".xml") {
            preserved_overrides
                .entry(format!("/{}", k))
                .or_insert_with(|| {
                    "application/vnd.openxmlformats-officedocument.drawingml.chart+xml".to_owned()
                });
        }
    }

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">",
    );
    for (ext, ct) in &defaults {
        let _ = write!(
            xml,
            "<Default Extension=\"{}\" ContentType=\"{}\"/>",
            xml_escape(ext),
            xml_escape(ct)
        );
    }
    xml.push_str("<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>");
    xml.push_str("<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>");
    xml.push_str("<Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>");
    xml.push_str("<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>");
    xml.push_str("<Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>");
    for i in 1..=sheet_count {
        let _ = write!(
            xml,
            "<Override PartName=\"/xl/worksheets/sheet{}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>",
            i
        );
    }
    if has_theme {
        xml.push_str("<Override PartName=\"/xl/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>");
    }
    if has_meta {
        xml.push_str("<Override PartName=\"/xl/metadata.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml\"/>");
    }
    for tp in table_parts {
        let _ = write!(
            xml,
            "<Override PartName=\"/{}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml\"/>",
            xml_escape(tp)
        );
    }
    for (pn, ct) in preserved_overrides {
        let _ = write!(
            xml,
            "<Override PartName=\"{}\" ContentType=\"{}\"/>",
            xml_escape(&pn),
            xml_escape(&ct)
        );
    }
    xml.push_str("</Types>");
    xml
}
