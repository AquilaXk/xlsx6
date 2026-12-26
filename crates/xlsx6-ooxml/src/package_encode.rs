use crate::package_decode::normalize_xl_target;
use crate::worksheet_encode::build_worksheet_xml;
use crate::*;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use xlsx6_grid::{
    CalcPrSpec, CellAddr, DefinedNameRecord, SheetKind, SheetVisibility, SparseSheet, StringPool,
    StyleRegistry, TableSpec, WorkbookContentKind, WorkbookViewSpec,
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
    encode_xlsx_with_schema_and_kind(
        &pkg.sheets,
        &pkg.styles,
        pkg.date_1904,
        &pkg.calc_pr,
        &pkg.workbook_view,
        &pkg.defined_name_records,
        &pkg.tables,
        &pkg.sheet_formula_modes,
        pkg.has_dynamic_arrays,
        Some(pkg.workbook_content_kind),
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
    encode_xlsx_with_schema_and_kind(
        sheets,
        styles,
        date_1904,
        calc_pr,
        workbook_view,
        defined_name_records,
        tables,
        sheet_formula_modes,
        force_dynamic_metadata,
        None,
        preserved,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn encode_xlsx_with_schema_and_kind(
    sheets: &[SparseSheet],
    styles: &StyleRegistry,
    date_1904: bool,
    calc_pr: &CalcPrSpec,
    workbook_view: &WorkbookViewSpec,
    defined_name_records: &[DefinedNameRecord],
    tables: &[TableSpec],
    sheet_formula_modes: &[Vec<(CellAddr, OoxmlFormulaKind)>],
    force_dynamic_metadata: bool,
    workbook_content_kind: Option<WorkbookContentKind>,
    preserved: &BTreeMap<String, Vec<u8>>,
) -> Vec<u8> {
    let mut entries = preserved.clone();
    let mut sst = StringPool::default();
    let mut total_sst_refs = 0usize;
    let mut sst_phonetics: HashMap<u32, String> = HashMap::new();

    // When preserved non-worksheet XML parts (e.g. XLM macrosheets) reference existing SST indices,
    // seed the string pool with the original SST entries in exact index order first so all
    // preserved `t="s"` indices remain valid after re-serialization.
    if sheets.iter().any(|s| s.kind == SheetKind::Macrosheet) {
        if let Some(raw_sst) = entries.get("xl/sharedStrings.xml").cloned() {
            if let Ok(sst_str) = std::str::from_utf8(&raw_sst) {
                if let Ok(orig_entries) = crate::package_decode::parse_sst_xml_with_phonetics(
                    sst_str,
                    &OoxmlSecurityLimits::default(),
                ) {
                    for (txt, ph_opt) in orig_entries {
                        let sid = sst.intern(&txt);
                        if let Some(ph) = ph_opt {
                            sst_phonetics.entry(sid.0).or_insert(ph);
                        }
                    }
                }
            }
        }
    }

    let mut existing_table_id_to_part: HashMap<u32, String> = HashMap::new();
    for (k, raw) in &entries {
        if k.starts_with("xl/tables/") && k.ends_with(".xml") {
            if let Ok(s) = std::str::from_utf8(raw) {
                if let Some(tag) = styles_xml::extract_self_or_open_tags(s, "<table")
                    .into_iter()
                    .next()
                {
                    if let Some(tid) = extract_attr(tag, "id").and_then(|v| v.parse::<u32>().ok()) {
                        existing_table_id_to_part.insert(tid, k.clone());
                    }
                }
            }
        }
    }

    for t in tables {
        existing_table_id_to_part.entry(t.id).or_insert_with(|| {
            let part_key = format!("xl/tables/table{}.xml", t.id);
            entries
                .entry(part_key.clone())
                .or_insert_with(|| build_table_xml(t).into_bytes());
            part_key
        });
    }

    // Snapshot original worksheet rels so worksheet renumbering around chartsheets/macrosheets
    // preserves each worksheet's exact relationships without collisions.
    let mut orig_ws_rels: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let ws_rel_keys: Vec<String> = entries
        .keys()
        .filter(|k| k.starts_with("xl/worksheets/_rels/") && k.ends_with(".rels"))
        .cloned()
        .collect();
    for k in ws_rel_keys {
        if let Some(v) = entries.remove(&k) {
            orig_ws_rels.insert(k, v);
        }
    }

    let mut worksheet_xmls: Vec<(String, String)> = Vec::new();
    let mut sheet_targets: Vec<(SheetKind, String)> = Vec::with_capacity(sheets.len());
    let mut ws_num = 0usize;
    let mut cs_num = 0usize;
    let mut ms_num = 0usize;
    let mut ds_num = 0usize;

    for (idx, sheet) in sheets.iter().enumerate() {
        if sheet.kind != SheetKind::Worksheet {
            let preserved_path = sheet
                .ooxml_part_path
                .as_ref()
                .filter(|p| entries.contains_key(*p))
                .cloned();
            let part_path = if let Some(orig) = preserved_path {
                orig
            } else {
                let n = match sheet.kind {
                    SheetKind::Chartsheet => {
                        cs_num += 1;
                        cs_num
                    }
                    SheetKind::Macrosheet => {
                        ms_num += 1;
                        ms_num
                    }
                    SheetKind::Dialogsheet => {
                        ds_num += 1;
                        ds_num
                    }
                    _ => unreachable!(),
                };
                let p = format!("xl/{}/sheet{}.xml", sheet.kind.ooxml_part_dir(), n);
                entries
                    .entry(p.clone())
                    .or_insert_with(|| build_minimal_non_worksheet_xml(sheet.kind).into_bytes());
                p
            };
            let rel_target = part_path
                .strip_prefix("xl/")
                .unwrap_or(&part_path)
                .to_owned();
            sheet_targets.push((sheet.kind, rel_target));
            continue;
        }

        ws_num += 1;
        let ws_part_path = format!("xl/worksheets/sheet{}.xml", ws_num);
        let ws_rel_target = format!("worksheets/sheet{}.xml", ws_num);
        let ws_rels_key = format!("xl/worksheets/_rels/sheet{}.xml.rels", ws_num);

        // Restore original rels for this worksheet using its original part path first
        let orig_rels_lookup = sheet
            .ooxml_part_path
            .as_deref()
            .and_then(|p| p.rsplit('/').next())
            .map(|fname| format!("xl/worksheets/_rels/{}.rels", fname));
        if let Some(raw_rels) = orig_rels_lookup
            .as_ref()
            .and_then(|k| orig_ws_rels.get(k))
            .or_else(|| orig_ws_rels.get(&ws_rels_key))
            .cloned()
        {
            entries.insert(ws_rels_key.clone(), raw_rels);
        }

        let sheet_tables: Vec<&TableSpec> = tables
            .iter()
            .filter(|t| t.sheet_id.0 as usize == idx)
            .collect();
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
                        let expected_part = existing_table_id_to_part
                            .get(&t.id)
                            .cloned()
                            .unwrap_or_else(|| format!("xl/tables/table{}.xml", t.id));
                        if !existing_targets.iter().any(|x| x == &expected_part) {
                            let new_rid = format!("rIdTbl{}", t.id);
                            let rel_target = expected_part
                                .strip_prefix("xl/")
                                .map(|rest| format!("../{}", rest))
                                .unwrap_or_else(|| format!("../tables/table{}.xml", t.id));
                            let rel_tag = format!(
                                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/table\" Target=\"{}\"/>",
                                new_rid, rel_target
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
        worksheet_xmls.push((
            ws_part_path,
            build_worksheet_xml(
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
            ),
        ));
        sheet_targets.push((SheetKind::Worksheet, ws_rel_target));
    }

    let table_parts: Vec<String> = entries
        .keys()
        .filter(|k| k.starts_with("xl/tables/") && k.ends_with(".xml"))
        .cloned()
        .collect();

    fn insert_part_ci(entries: &mut BTreeMap<String, Vec<u8>>, path: String, data: Vec<u8>) {
        entries.retain(|k, _| !k.eq_ignore_ascii_case(&path));
        entries.insert(path, data);
    }

    if !entries
        .keys()
        .any(|k| k.eq_ignore_ascii_case("docProps/app.xml"))
    {
        entries.insert(
            "docProps/app.xml".to_owned(),
            build_doc_props_app_xml().into_bytes(),
        );
    }
    if !entries
        .keys()
        .any(|k| k.eq_ignore_ascii_case("docProps/core.xml"))
    {
        entries.insert(
            "docProps/core.xml".to_owned(),
            build_doc_props_core_xml().into_bytes(),
        );
    }
    let any_dyn_formula = force_dynamic_metadata
        || sheet_formula_modes.iter().any(|v| {
            v.iter()
                .any(|(_, k)| matches!(k, OoxmlFormulaKind::DynamicArray))
        });
    if any_dyn_formula
        && !entries
            .keys()
            .any(|k| k.eq_ignore_ascii_case("xl/metadata.xml"))
    {
        entries.insert(
            "xl/metadata.xml".to_owned(),
            metadata_xml::build_dynamic_array_metadata_xml().into_bytes(),
        );
    }
    let has_meta_part = entries
        .keys()
        .any(|k| k.eq_ignore_ascii_case("xl/metadata.xml"));
    let has_theme_part = entries
        .keys()
        .any(|k| k.eq_ignore_ascii_case("xl/theme/theme1.xml"));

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

    if !sheets.is_empty() {
        entries.retain(|k, _| {
            let kl = k.to_ascii_lowercase();
            !kl.starts_with("xl/worksheets/sheet") || !kl.ends_with(".xml")
        });
    }
    entries.retain(|k, _| !k.eq_ignore_ascii_case("xl/calcChain.xml"));
    for (part_path, xml) in worksheet_xmls {
        insert_part_ci(&mut entries, part_path, xml.into_bytes());
    }
    insert_part_ci(
        &mut entries,
        "xl/styles.xml".to_owned(),
        build_styles_xml(styles).into_bytes(),
    );
    insert_part_ci(
        &mut entries,
        "xl/sharedStrings.xml".to_owned(),
        build_shared_strings_xml_with_phonetics(&sst, &sst_phonetics, total_sst_refs).into_bytes(),
    );
    let (wb_rels_xml, sheet_rids) = build_merged_workbook_rels_xml(
        &sheet_targets,
        has_meta_part,
        has_theme_part,
        prev_wb_rels.as_deref(),
        &entries,
    );
    insert_part_ci(
        &mut entries,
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
    insert_part_ci(
        &mut entries,
        "xl/_rels/workbook.xml.rels".to_owned(),
        wb_rels_xml.into_bytes(),
    );
    let root_rels_bytes =
        build_merged_root_rels_xml(prev_root_rels.as_deref(), &entries).into_bytes();
    insert_part_ci(&mut entries, "_rels/.rels".to_owned(), root_rels_bytes);
    let ct_bytes = build_merged_content_types_xml(
        &sheet_targets,
        &table_parts,
        has_meta_part,
        has_theme_part,
        workbook_content_kind,
        prev_ct.as_deref(),
        &entries,
    )
    .into_bytes();
    insert_part_ci(&mut entries, "[Content_Types].xml".to_owned(), ct_bytes);

    write_opc_zip(&entries)
}

fn build_minimal_non_worksheet_xml(kind: SheetKind) -> String {
    match kind {
        SheetKind::Chartsheet => String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<chartsheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheetViews><sheetView workbookViewId=\"0\"/></sheetViews>\
</chartsheet>",
        ),
        SheetKind::Macrosheet => String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<xm:macrosheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheetViews><sheetView workbookViewId=\"0\"/></sheetViews><sheetData/>\
</xm:macrosheet>",
        ),
        SheetKind::Dialogsheet => String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<dialogsheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheetViews><sheetView workbookViewId=\"0\"/></sheetViews>\
</dialogsheet>",
        ),
        _ => String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData/></worksheet>",
        ),
    }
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
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut drawings = Vec::new();
    let mut legacy_vml = Vec::new();
    let mut pictures = Vec::new();
    let xml = match rels_xml {
        Some(x) => x,
        None => return (drawings, legacy_vml, pictures),
    };
    let mut reader = match XmlTokenReader::new(xml) {
        Ok(r) => r,
        Err(_) => return (drawings, legacy_vml, pictures),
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
                    } else if ty.ends_with("/image") {
                        pictures.push(xml_unescape(rid));
                    }
                }
            }
            _ => {}
        }
    }
    (drawings, legacy_vml, pictures)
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
    sheet_targets: &[(SheetKind, String)],
    has_meta: bool,
    has_theme: bool,
    prev_xml: Option<&str>,
    entries: &BTreeMap<String, Vec<u8>>,
) -> (String, Vec<String>) {
    let mut preserved_rels: Vec<(String, String, String, Option<String>)> = Vec::new();
    let mut used_ids = std::collections::HashSet::new();
    let mut has_vba_rel = false;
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
                            let ty_lower = ty.to_ascii_lowercase();
                            let is_managed = ty_lower.ends_with("/worksheet")
                                || ty_lower.ends_with("/chartsheet")
                                || ty_lower.ends_with("/xlmacrosheet")
                                || ty_lower.ends_with("/macrosheet")
                                || ty_lower.ends_with("/dialogsheet")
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
                                    if ty_lower.ends_with("/vbaproject") {
                                        has_vba_rel = true;
                                    }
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
    let mut sheet_rids = Vec::with_capacity(sheet_targets.len());
    for (kind, target) in sheet_targets {
        let rid = alloc_id();
        let _ = write!(
            xml,
            "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>",
            rid,
            kind.ooxml_rel_type(),
            xml_escape(target)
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
    if entries.contains_key("xl/vbaProject.bin") && !has_vba_rel {
        let rid_vba = alloc_id();
        let _ = write!(
            xml,
            "<Relationship Id=\"{}\" Type=\"http://schemas.microsoft.com/office/2006/relationships/vbaProject\" Target=\"vbaProject.bin\"/>",
            rid_vba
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
    sheet_targets: &[(SheetKind, String)],
    table_parts: &[String],
    has_meta: bool,
    has_theme: bool,
    workbook_content_kind: Option<WorkbookContentKind>,
    prev_xml: Option<&str>,
    entries: &BTreeMap<String, Vec<u8>>,
) -> String {
    let mut defaults: BTreeMap<String, String> = BTreeMap::new();
    defaults.insert(
        "rels".to_owned(),
        "application/vnd.openxmlformats-package.relationships+xml".to_owned(),
    );
    defaults.insert("xml".to_owned(), "application/xml".to_owned());

    let sheet_part_set: std::collections::HashSet<String> = sheet_targets
        .iter()
        .map(|(_, t)| format!("xl/{}", t.trim_start_matches("xl/")))
        .collect();

    let mut prev_wb_ct: Option<String> = None;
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
                            if key.eq_ignore_ascii_case("xl/workbook.xml") {
                                prev_wb_ct = Some(xml_unescape(ct));
                                continue;
                            }
                            let is_managed = key == "xl/styles.xml"
                                || key == "xl/sharedStrings.xml"
                                || key == "docProps/core.xml"
                                || key == "docProps/app.xml"
                                || key == "xl/theme/theme1.xml"
                                || key == "xl/metadata.xml"
                                || key == "xl/calcChain.xml"
                                || sheet_part_set.contains(&key)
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

    if entries.contains_key("xl/vbaProject.bin") {
        preserved_overrides.insert(
            "/xl/vbaProject.bin".to_owned(),
            "application/vnd.ms-office.vbaProject".to_owned(),
        );
    }

    let mut effective_wb_kind = match (workbook_content_kind, prev_wb_ct.as_deref()) {
        (Some(explicit), Some(prev)) => {
            if explicit == WorkbookContentKind::Workbook {
                WorkbookContentKind::from_content_type(prev)
            } else {
                explicit
            }
        }
        (Some(explicit), None) => explicit,
        (None, Some(prev)) => WorkbookContentKind::from_content_type(prev),
        (None, None) => WorkbookContentKind::Workbook,
    };
    if entries.contains_key("xl/vbaProject.bin")
        || sheet_targets
            .iter()
            .any(|(kind, _)| *kind == SheetKind::Macrosheet)
    {
        effective_wb_kind = effective_wb_kind.with_macros_enabled();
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
    let _ = write!(
        xml,
        "<Override PartName=\"/xl/workbook.xml\" ContentType=\"{}\"/>",
        effective_wb_kind.as_content_type()
    );
    xml.push_str("<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>");
    xml.push_str("<Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>");
    xml.push_str("<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>");
    xml.push_str("<Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>");
    for (kind, target) in sheet_targets {
        let part_name = format!("/xl/{}", target.trim_start_matches("xl/"));
        let _ = write!(
            xml,
            "<Override PartName=\"{}\" ContentType=\"{}\"/>",
            xml_escape(&part_name),
            kind.ooxml_content_type()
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
