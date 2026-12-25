#![forbid(unsafe_code)]
use std::fmt::Write;

pub mod autofilter_xml;
pub mod cf_xml;
pub mod chart_ooxml;
pub mod color_transform;
pub mod compare;
pub mod crypto_agile;
pub mod defined_names_xml;
pub mod deflate;
pub mod hyperlinks_xml;
pub mod metadata_xml;
pub mod pivot_ooxml;
pub mod streaming_sax;
pub mod styles_xml;
pub mod swar_lexer;
pub mod views_xml;
pub mod xml_reader;
pub mod zip_opc;

pub use autofilter_xml::{
    parse_worksheet_auto_filter, parse_worksheet_filter_mode, write_worksheet_auto_filter,
};
pub use cf_xml::{
    parse_worksheet_conditional_formatting, write_worksheet_cf_ext_lst,
    write_worksheet_conditional_formatting,
};
pub use chart_ooxml::{
    parse_chart_space_xml, write_chart_space_xml, OoxmlAxisPosition, OoxmlChartAxis,
    OoxmlChartPlot, OoxmlChartPlotKind, OoxmlChartSeries, OoxmlChartSpace, OoxmlChartTrendline,
};
pub use color_transform::{
    apply_color_transforms, lookup_preset_color, parse_drawingml_color_xml,
    resolve_scheme_color_name, ColorTransformOp, DrawingColorBase, DrawingColorSpec, RgbaF64,
};
pub use compare::{
    compare_ooxml_packages, compare_xlsx_bytes, DiffDomain, DiffOptions, StructuralMismatch,
    WorkbookDiffReport,
};
pub use crypto_agile::{
    aes_cbc_decrypt_blocks, aes_cbc_decrypt_pkcs7, aes_cbc_encrypt_blocks, aes_cbc_encrypt_pkcs7,
    base64_decode, base64_encode, build_agile_encryption_info_stream,
    build_agile_encryption_info_xml, ct_eq, decrypt_agile_package_stream, decrypt_agile_streams,
    derive_agile_block_key, derive_agile_spun_hash, encrypt_agile_package_stream,
    encrypt_agile_streams, generate_agile_iv, hmac_compute, parse_agile_encryption_info,
    parse_agile_encryption_info_xml, password_to_utf16le, read_agile_ole2_container,
    truncate_or_pad_0x36, verify_agile_data_integrity, verify_password_and_unwrap_key,
    write_agile_ole2_container, zeroize_bytes, AesKey, AgileChainingMode, AgileCipherAlgorithm,
    AgileCryptoLimits, AgileDataIntegrity, AgileEncryptedStreams, AgileEncryptionInfo,
    AgileEncryptionProfile, AgileEntropy, AgileKeyData, AgilePasswordKeyEncryptor, CryptoError,
    HashAlgorithm, HmacSha256, HmacSha512, Sha1, Sha256, Sha384, Sha512, AGILE_FLAGS,
    AGILE_VERSION_MAJOR, AGILE_VERSION_MINOR, BLOCK_KEY_ENCRYPTED_KEY_VALUE, BLOCK_KEY_HMAC_KEY,
    BLOCK_KEY_HMAC_VALUE, BLOCK_KEY_VERIFIER_HASH_INPUT, BLOCK_KEY_VERIFIER_HASH_VALUE,
    ENCRYPTED_PACKAGE_SEGMENT_SIZE,
};
pub use defined_names_xml::{parse_defined_name_records, write_defined_name_records};
pub use deflate::{deflate_compress, deflate_decompress, deflate_decompress_bounded, DeflateError};
pub use hyperlinks_xml::{
    parse_hyperlink_rels_map, parse_worksheet_hyperlinks, prepare_worksheet_hyperlink_rids,
    write_worksheet_hyperlinks_xml,
};
pub use metadata_xml::{build_dynamic_array_metadata_xml, has_dynamic_array_metadata};
pub use pivot_ooxml::{
    parse_pivot_cache_def_xml, parse_pivot_cache_records_xml, parse_pivot_table_xml,
    write_pivot_cache_def_xml, write_pivot_cache_records_xml, write_pivot_table_xml,
    OoxmlPivotCacheDef, OoxmlPivotCacheField, OoxmlPivotDataField, OoxmlPivotField,
    OoxmlPivotTableDef, PivotAxisKind, PivotCacheItem, PivotSubtotalKind,
};
pub use streaming_sax::{
    read_compact_sst_streaming, shift_formula_a1_refs, unescape_xml_swar, unescape_xstring_swar,
    write_compact_sst_streaming, write_xml_escaped_swar, write_xstring_escaped_swar, CompactSst,
    IncrementalXmlLexer, SaxToken, SharedFormulaTable, StreamCell, StreamFormula,
    StreamFormulaKind, StreamRow, StreamSheetFooter, StreamSheetMetadata, StreamingReadStats,
    StreamingSaxLimits, StreamingSheetReader, StreamingSheetWriter, StreamingStringMode,
    StreamingWriteStats,
};
pub use styles_xml::{build_styles_xml, parse_styles_xml, parse_theme_xml};
pub use swar_lexer::{
    count_byte_swar, find_any_2_swar, find_any_3_swar, find_any_4_swar, find_byte_swar,
    find_xml_lt_swar, find_xml_special_swar, find_xml_tag_end_swar, is_all_ascii_swar,
    parse_csv_records_swar, scan_csv_unquoted_field_swar, scan_xml_for_bang_swar, CsvFieldEnd,
};
pub use views_xml::{
    parse_calc_pr_xml, parse_header_footer_xml, parse_sheet_tab_color, parse_sheet_view_xml,
    parse_workbook_sheets_with_state, parse_workbook_view_xml, write_calc_pr_xml,
    write_header_footer_xml, write_sheet_pr_xml, write_sheet_view_xml, write_workbook_view_xml,
};
pub use xml_reader::{
    get_attr_exact_or_local, get_attr_local, iter_xml_attrs, reject_dtd_and_entities,
    strip_xml_prefix, XmlEvent, XmlTokenReader,
};
pub use zip_opc::{
    crc32_ieee, read_opc_zip, read_opc_zip_with_limits, validate_and_normalize_opc_path,
    write_opc_zip, OoxmlError, ZipSecurityLimits,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OoxmlSecurityLimits {
    pub zip: ZipSecurityLimits,
    pub max_sheets: usize,
    pub max_sst_entries: usize,
    pub max_sst_total_bytes: usize,
    pub max_cells_per_workbook: usize,
    pub max_xml_depth: usize,
}

impl Default for OoxmlSecurityLimits {
    fn default() -> Self {
        Self {
            zip: ZipSecurityLimits::default(),
            max_sheets: 1_024,
            max_sst_entries: 2_000_000,
            max_sst_total_bytes: 128 * 1024 * 1024,
            max_cells_per_workbook: 5_000_000,
            max_xml_depth: 128,
        }
    }
}

use std::collections::{BTreeMap, HashMap};
use xlsx6_grid::{
    col_to_letters, letters_to_col, AnchorAddr, CalcError, CalcPrSpec, CellAddr, CellRect,
    CellValue, ColSpanWidth, DateSystem, DefinedNameRecord, PageMargins, PageOrientation,
    PageSetup, SheetId, SheetVisibility, SparseSheet, StoredCell, StringPool, StyleId,
    StyleRegistry, TableSpec, ThemePalette, WorkbookViewSpec, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OoxmlFormulaKind {
    LegacyScalar,
    DynamicArray,
    FixedCseArray(CellRect),
}

pub fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

pub fn xml_unescape(escaped: &str) -> String {
    if !escaped.contains('&') {
        return escaped.to_owned();
    }
    let mut out = String::with_capacity(escaped.len());
    let mut rest = escaped;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            let decoded = match ent {
                "quot" => Some('"'),
                "apos" => Some('\''),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn xml_unescape_xstring(raw_xml_text: &str) -> String {
    let eol_norm = if raw_xml_text.contains('\r') {
        raw_xml_text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        raw_xml_text.to_owned()
    };
    let unescaped = xml_unescape(&eol_norm);
    if !unescaped.contains("_x") && !unescaped.contains("_X") {
        return unescaped;
    }
    let bytes = unescaped.as_bytes();
    let mut out = String::with_capacity(unescaped.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && bytes[i] == b'_'
            && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
            && bytes[i + 6] == b'_'
            && bytes[i + 2..i + 6].iter().all(|b| b.is_ascii_hexdigit())
        {
            if let Ok(code) = u16::from_str_radix(&unescaped[i + 2..i + 6], 16) {
                if (0xD800..=0xDBFF).contains(&code)
                    && i + 14 <= bytes.len()
                    && bytes[i + 7] == b'_'
                    && (bytes[i + 8] == b'x' || bytes[i + 8] == b'X')
                    && bytes[i + 13] == b'_'
                    && bytes[i + 9..i + 13].iter().all(|b| b.is_ascii_hexdigit())
                {
                    if let Ok(low) = u16::from_str_radix(&unescaped[i + 9..i + 13], 16) {
                        if (0xDC00..=0xDFFF).contains(&low) {
                            let cp =
                                0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                                i += 14;
                                continue;
                            }
                        }
                    }
                }
                if let Some(ch) = char::from_u32(code as u32) {
                    out.push(ch);
                    i += 7;
                    continue;
                }
            }
        }
        let ch = match unescaped[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn xml_escape_xstring(raw: &str) -> String {
    let mut pre = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && bytes[i] == b'_'
            && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
            && bytes[i + 6] == b'_'
            && bytes[i + 2..i + 6].iter().all(|b| b.is_ascii_hexdigit())
        {
            pre.push_str("_x005F_");
            i += 1;
            continue;
        }
        let ch = match raw[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        let code = ch as u32;
        if (code < 0x20 && code != 0x09 && code != 0x0A) || code == 0x0D {
            let _ = write!(pre, "_x{:04X}_", code);
        } else {
            pre.push(ch);
        }
        i += ch.len_utf8();
    }
    xml_escape(&pre)
}

/// Decoded workbook bundle preserving styles, workbook/sheet-scoped defined names, `date1904` epoch,
/// formula evaluation modes, and unrecognized OPC parts (`preserved_parts`).
#[derive(Debug, Clone)]
pub struct OoxmlPackage {
    pub sheets: Vec<SparseSheet>,
    pub styles: StyleRegistry,
    pub date_1904: bool,
    pub date_system: DateSystem,
    pub calc_pr: CalcPrSpec,
    pub workbook_view: WorkbookViewSpec,
    pub defined_name_records: Vec<DefinedNameRecord>,
    pub pinned_now_serial: Option<f64>,
    pub defined_names: Vec<(String, String)>,
    pub scoped_defined_names: Vec<(String, Option<u16>, String)>,
    pub tables: Vec<TableSpec>,
    pub sheet_formula_modes: Vec<Vec<(CellAddr, OoxmlFormulaKind)>>,
    pub has_dynamic_arrays: bool,
    pub preserved_parts: BTreeMap<String, Vec<u8>>,
}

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

fn build_table_xml(t: &TableSpec) -> String {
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

fn build_content_types_xml(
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

fn build_root_rels_xml() -> String {
    String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
<Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/>\
</Relationships>",
    )
}

fn build_doc_props_app_xml() -> String {
    String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\">\
<Application>xlsx6</Application>\
<AppVersion>0.4.0000</AppVersion>\
</Properties>",
    )
}

fn build_doc_props_core_xml() -> String {
    String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
<dc:creator>xlsx6</dc:creator>\
</cp:coreProperties>",
    )
}

fn build_workbook_xml(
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

fn build_workbook_rels_xml(sheet_count: usize, has_meta: bool, has_theme: bool) -> String {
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

fn build_shared_strings_xml_with_phonetics(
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

fn extract_drawing_rids_from_ws_rels(rels_xml: Option<&str>) -> (Vec<String>, Vec<String>) {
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

fn build_workbook_xml_with_rids(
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

fn build_merged_root_rels_xml(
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

fn build_merged_workbook_rels_xml(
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

fn build_merged_content_types_xml(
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

fn needs_ms_xlfn_prefix(upper_fn: &str) -> bool {
    matches!(
        upper_fn,
        "ACOT"
            | "ACOTH"
            | "AGGREGATE"
            | "ANCHORARRAY"
            | "ARABIC"
            | "ARRAYTOTEXT"
            | "BASE"
            | "BETA.DIST"
            | "BETA.INV"
            | "BINOM.DIST"
            | "BINOM.DIST.RANGE"
            | "BINOM.INV"
            | "BITAND"
            | "BITLSHIFT"
            | "BITOR"
            | "BITRSHIFT"
            | "BITXOR"
            | "BYCOL"
            | "BYROW"
            | "CEILING.MATH"
            | "CEILING.PRECISE"
            | "CHISQ.DIST"
            | "CHISQ.DIST.RT"
            | "CHISQ.INV"
            | "CHISQ.INV.RT"
            | "CHISQ.TEST"
            | "CHOOSECOLS"
            | "CHOOSEROWS"
            | "COMBINA"
            | "CONCAT"
            | "CONFIDENCE.NORM"
            | "CONFIDENCE.T"
            | "COT"
            | "COTH"
            | "CSC"
            | "CSCH"
            | "DAYS"
            | "DECIMAL"
            | "DROP"
            | "ENCODEURL"
            | "ERF.PRECISE"
            | "ERFC.PRECISE"
            | "EXPAND"
            | "EXPON.DIST"
            | "F.DIST"
            | "F.DIST.RT"
            | "F.INV"
            | "F.INV.RT"
            | "F.TEST"
            | "FILTER"
            | "FILTERXML"
            | "FLOOR.MATH"
            | "FLOOR.PRECISE"
            | "FORECAST.ETS"
            | "FORECAST.ETS.CONFINT"
            | "FORECAST.ETS.SEASONALITY"
            | "FORECAST.ETS.STAT"
            | "FORECAST.LINEAR"
            | "FORMULATEXT"
            | "GAMMA"
            | "GAMMA.DIST"
            | "GAMMA.INV"
            | "GAMMALN.PRECISE"
            | "GAUSS"
            | "GROUPBY"
            | "HSTACK"
            | "HYPGEOM.DIST"
            | "IFNA"
            | "IFS"
            | "IMCOSH"
            | "IMCOT"
            | "IMCSC"
            | "IMCSCH"
            | "IMSEC"
            | "IMSECH"
            | "IMSINH"
            | "IMTAN"
            | "ISOMITTED"
            | "ISOWEEKNUM"
            | "LAMBDA"
            | "LET"
            | "LOGNORM.DIST"
            | "LOGNORM.INV"
            | "MAKEARRAY"
            | "MAP"
            | "MAXIFS"
            | "MINIFS"
            | "MODE.MULT"
            | "MODE.SNGL"
            | "MUNIT"
            | "NEGBINOM.DIST"
            | "NORM.DIST"
            | "NORM.INV"
            | "NORM.S.DIST"
            | "NORM.S.INV"
            | "NUMBERVALUE"
            | "PDURATION"
            | "PERCENTILE.EXC"
            | "PERCENTILE.INC"
            | "PERCENTOF"
            | "PERCENTRANK.EXC"
            | "PERCENTRANK.INC"
            | "PERMUTATIONA"
            | "PHI"
            | "PIVOTBY"
            | "POISSON.DIST"
            | "QUARTILE.EXC"
            | "QUARTILE.INC"
            | "RANDARRAY"
            | "RANK.AVG"
            | "RANK.EQ"
            | "REDUCE"
            | "REGEXEXTRACT"
            | "REGEXREPLACE"
            | "REGEXTEST"
            | "RRI"
            | "SCAN"
            | "SEC"
            | "SECH"
            | "SEQUENCE"
            | "SINGLE"
            | "SKEW.P"
            | "SORT"
            | "STDEV.P"
            | "STDEV.S"
            | "SWITCH"
            | "T.DIST"
            | "T.DIST.2T"
            | "T.DIST.RT"
            | "T.INV"
            | "T.INV.2T"
            | "T.TEST"
            | "TAKE"
            | "TEXTJOIN"
            | "TEXTSPLIT"
            | "TOCOL"
            | "TOROW"
            | "TRIMRANGE"
            | "UNICHAR"
            | "UNICODE"
            | "UNIQUE"
            | "VALUETOTEXT"
            | "VAR.P"
            | "VAR.S"
            | "VSTACK"
            | "WEIBULL.DIST"
            | "WRAPCOLS"
            | "WRAPROWS"
            | "XLOOKUP"
            | "XMATCH"
            | "XOR"
            | "Z.TEST"
    )
}

pub fn qualify_ooxml_xlfn(formula_body: &str) -> String {
    let bytes = formula_body.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 16);
    let mut i = 0usize;
    while i < len {
        let b = bytes[i];
        if b == b'"' {
            let s = i;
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
            out.push_str(&formula_body[s..i]);
            continue;
        }
        if b == b'\'' {
            let s = i;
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
            out.push_str(&formula_body[s..i]);
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let s = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            let tok = &formula_body[s..i];
            if i < len && bytes[i] == b'(' {
                let up = tok.to_ascii_uppercase();
                if !up.starts_with("_XLFN.") && needs_ms_xlfn_prefix(&up) {
                    if up == "FILTER" || up == "SORT" {
                        out.push_str("_xlfn._xlws.");
                    } else {
                        out.push_str("_xlfn.");
                    }
                }
            }
            out.push_str(tok);
            continue;
        }
        let ch = match formula_body[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_worksheet_xml(
    sheet: &SparseSheet,
    is_first_tab: bool,
    table_rids: &[String],
    hyperlink_rids: &[Option<String>],
    drawing_rids: &(Vec<String>, Vec<String>),
    _formula_modes: &[(CellAddr, OoxmlFormulaKind)],
    theme: &ThemePalette,
    sst: &mut StringPool,
    sst_phonetics: &mut HashMap<u32, String>,
    total_sst_refs: &mut usize,
) -> String {
    let dim = match sheet.extent() {
        Some(ext) => format!(
            "{}:{}",
            CellAddr {
                row: ext.min_row,
                col: ext.min_col
            }
            .to_a1(),
            CellAddr {
                row: ext.max_row,
                col: ext.max_col
            }
            .to_a1()
        ),
        None => "A1".to_owned(),
    };

    let mut xml = String::with_capacity(4096);
    let has_rel_attrs = !table_rids.is_empty()
        || hyperlink_rids.iter().any(|r| r.is_some())
        || !drawing_rids.0.is_empty()
        || !drawing_rids.1.is_empty();
    if !has_rel_attrs {
        xml.push_str(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
        );
    } else {
        xml.push_str(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
        );
    }

    let filter_mode_on = sheet
        .auto_filter
        .as_ref()
        .map(|a| a.filter_mode)
        .unwrap_or(false);
    let fit_to_page_on = sheet.page_setup.map(|ps| ps.fit_to_page).unwrap_or(false);
    views_xml::write_sheet_pr_xml(
        &mut xml,
        filter_mode_on,
        fit_to_page_on,
        sheet.tab_color,
        theme,
    );

    let _ = write!(xml, "<dimension ref=\"{}\"/>", dim);
    views_xml::write_sheet_view_xml(
        &mut xml,
        &sheet.sheet_view,
        sheet.show_grid_lines,
        sheet.freeze_pane,
        is_first_tab,
    );

    // LibreOffice Calc ignores ECMA-376 default baseColWidth=8 unless serialized explicitly.
    let _ = write!(
        xml,
        "<sheetFormatPr baseColWidth=\"{}\"",
        sheet.base_col_width
    );
    if let Some(dcw) = sheet.default_col_width {
        let _ = write!(xml, " defaultColWidth=\"{}\"", dcw);
    }
    let _ = write!(xml, " defaultRowHeight=\"{}\"/>", sheet.default_row_height);

    if !sheet.col_widths.is_empty() {
        xml.push_str("<cols>");
        for cw in &sheet.col_widths {
            let hidden = if cw.hidden { " hidden=\"1\"" } else { "" };
            let _ = write!(
                xml,
                "<col min=\"{}\" max=\"{}\" width=\"{}\" customWidth=\"1\"{}/>",
                cw.min_col, cw.max_col, cw.width, hidden
            );
        }
        xml.push_str("</cols>");
    }

    xml.push_str("<sheetData>");
    for (row_num, cells) in sheet.iter_all_rows() {
        let _ = write!(xml, "<row r=\"{}\"", row_num);
        if let Some(rp) = sheet.row_props.get(&row_num) {
            if let Some(ht) = rp.height {
                let _ = write!(xml, " ht=\"{}\" customHeight=\"1\"", ht);
            }
            if rp.hidden {
                xml.push_str(" hidden=\"1\"");
            }
        }
        if cells.is_empty() {
            xml.push_str("/>");
            continue;
        }
        xml.push('>');
        for (col_num, cell) in cells {
            let coord = CellAddr {
                row: row_num,
                col: col_num,
            }
            .to_a1();
            let style_attr = if cell.style.0 > 0 {
                format!(" s=\"{}\"", cell.style.0)
            } else {
                String::new()
            };
            let formula_xml = match &cell.raw_formula {
                Some(f) => format!(
                    "<f>{}</f>",
                    xml_escape(&qualify_ooxml_xlfn(f.strip_prefix('=').unwrap_or(f)))
                ),
                None => String::new(),
            };

            match &cell.value {
                CellValue::Blank => {
                    if !formula_xml.is_empty() {
                        let _ = write!(xml, "<c r=\"{}\"{}>{}</c>", coord, style_attr, formula_xml);
                    } else if cell.style.0 > 0 {
                        let _ = write!(xml, "<c r=\"{}\"{}/>", coord, style_attr);
                    }
                }
                CellValue::Number(n) => {
                    let _ = write!(
                        xml,
                        "<c r=\"{}\"{}>{}<v>{}</v></c>",
                        coord, style_attr, formula_xml, n
                    );
                }
                CellValue::Bool(b) => {
                    let v = if *b { "1" } else { "0" };
                    let _ = write!(
                        xml,
                        "<c r=\"{}\"{} t=\"b\">{}<v>{}</v></c>",
                        coord, style_attr, formula_xml, v
                    );
                }
                CellValue::Error(e) => {
                    let _ = write!(
                        xml,
                        "<c r=\"{}\"{} t=\"e\">{}<v>{}</v></c>",
                        coord,
                        style_attr,
                        formula_xml,
                        xml_escape(e.as_excel_str())
                    );
                }
                CellValue::Text(s) => {
                    if formula_xml.is_empty() {
                        let id = sst.intern(s);
                        if let Some(ph) = sheet.phonetic_cells.get(&(row_num, col_num)) {
                            sst_phonetics.entry(id.0).or_insert_with(|| ph.clone());
                        }
                        *total_sst_refs += 1;
                        let _ = write!(
                            xml,
                            "<c r=\"{}\"{} t=\"s\"><v>{}</v></c>",
                            coord, style_attr, id.0
                        );
                    } else {
                        let _ = write!(
                            xml,
                            "<c r=\"{}\"{} t=\"str\">{}<v>{}</v></c>",
                            coord,
                            style_attr,
                            formula_xml,
                            xml_escape_xstring(s)
                        );
                    }
                }
            }
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData>");
    if let Some(ref af) = sheet.auto_filter {
        autofilter_xml::write_worksheet_auto_filter(&mut xml, af);
    } else if let Some(first_af) = sheet.active_filter_rects.first() {
        let _ = write!(xml, "<autoFilter ref=\"{}\"/>", first_af.to_a1_range());
    }

    if !sheet.merges.is_empty() {
        let _ = write!(xml, "<mergeCells count=\"{}\">", sheet.merges.len());
        for m in &sheet.merges {
            let _ = write!(xml, "<mergeCell ref=\"{}\"/>", m.to_a1_range());
        }
        xml.push_str("</mergeCells>");
    }

    let default_theme = ThemePalette::default();
    if !sheet.conditional_formats.is_empty() {
        cf_xml::write_worksheet_conditional_formatting(
            &mut xml,
            &sheet.conditional_formats,
            &default_theme,
        );
    }

    hyperlinks_xml::write_worksheet_hyperlinks_xml(&mut xml, &sheet.hyperlinks, hyperlink_rids);

    let pm = sheet.page_margins;
    let _ = write!(xml,
        "<pageMargins left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"{}\" footer=\"{}\"/>",
        pm.left, pm.right, pm.top, pm.bottom, pm.header, pm.footer
    );

    if let Some(ps) = sheet.page_setup {
        let orient = match ps.orientation {
            PageOrientation::Portrait => "portrait",
            PageOrientation::Landscape => "landscape",
        };
        let _ =
            write!(xml,
            "<pageSetup paperSize=\"{}\" orientation=\"{}\" fitToWidth=\"{}\" fitToHeight=\"{}\"/>",
            ps.paper_size, orient, ps.fit_to_width, ps.fit_to_height
        );
    }

    if let Some(ref hf) = sheet.header_footer {
        views_xml::write_header_footer_xml(&mut xml, hf);
    }

    for dr_rid in &drawing_rids.0 {
        let _ = write!(xml, "<drawing r:id=\"{}\"/>", xml_escape(dr_rid));
    }
    for vml_rid in &drawing_rids.1 {
        let _ = write!(xml, "<legacyDrawing r:id=\"{}\"/>", xml_escape(vml_rid));
    }

    if !table_rids.is_empty() {
        let _ = write!(xml, "<tableParts count=\"{}\">", table_rids.len());
        for rid in table_rids {
            let _ = write!(xml, "<tablePart r:id=\"{}\"/>", xml_escape(rid));
        }
        xml.push_str("</tableParts>");
    }

    if !sheet.conditional_formats.is_empty() {
        cf_xml::write_worksheet_cf_ext_lst(&mut xml, &sheet.conditional_formats, &default_theme);
    }

    xml.push_str("</worksheet>");
    xml
}

fn parse_app_name(app_xml: &str) -> Option<String> {
    extract_tag_bodies(app_xml, "<Application", "</Application>")
        .into_iter()
        .next()
        .map(|s| xml_unescape(s).trim().to_owned())
}

fn parse_vm_rich_errors(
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

fn detect_pinned_now_serial(sheets: &[SparseSheet]) -> Option<f64> {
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

fn resolve_office_document_path(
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

fn resolve_rel_target_with_base(base_dir: &str, target: &str) -> String {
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
    let (rel_targets, rel_by_type) = match entries.get(&wb_rels_path) {
        Some(raw) => {
            let s = std::str::from_utf8(raw)
                .map_err(|_| OoxmlError::MalformedXml("invalid UTF8 workbook.xml.rels"))?;
            (
                parse_rels_targets(s),
                parse_rels_by_type_with_base(s, &wb_base_dir),
            )
        }
        None => (BTreeMap::new(), BTreeMap::new()),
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
    let sst_entries = match entries.remove(&sst_key) {
        Some(raw) => parse_sst_xml_with_phonetics(
            std::str::from_utf8(&raw).map_err(|_| OoxmlError::MalformedXml("invalid UTF8 sst"))?,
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
        let key = rid_opt
            .and_then(|rid| rel_targets.get(&rid).cloned())
            .map(|target| resolve_rel_target_with_base(&wb_base_dir, &target))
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
        parsed_sheet.visibility = sheet_vis;
        parse_active_autofilters_into(ws_str, &mut parsed_sheet.active_filter_rects);
        parsed_sheet.sync_hidden_bitboards_from_row_props();

        let ws_fname = actual_key.rsplit('/').next().unwrap_or("");
        let ws_rels_key = format!("xl/worksheets/_rels/{}.rels", ws_fname);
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

fn parse_active_autofilters_into(xml: &str, out: &mut Vec<CellRect>) {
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

fn parse_table_xml(xml: &str, sheet_id: SheetId) -> Option<(TableSpec, Option<CellRect>)> {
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

fn normalize_xl_target(target: &str) -> String {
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

fn strip_tag_blocks(xml: &str, open_prefix: &str, close_tag: &str) -> String {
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
fn parse_sst_xml(xml: &str) -> Vec<String> {
    parse_sst_xml_with_phonetics(xml, &OoxmlSecurityLimits::default())
        .unwrap_or_default()
        .into_iter()
        .map(|(s, _)| s)
        .collect()
}

fn parse_sst_xml_with_phonetics(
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

fn parse_workbook_date_1904(xml: &str) -> bool {
    styles_xml::extract_self_or_open_tags(xml, "<workbookPr")
        .into_iter()
        .next()
        .and_then(|t| extract_attr(t, "date1904"))
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn parse_workbook_sheets(xml: &str) -> Vec<(String, Option<String>)> {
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

fn parse_scoped_defined_names(xml: &str) -> Vec<(String, Option<u16>, String)> {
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

fn parse_rels_targets(xml: &str) -> BTreeMap<String, String> {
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

fn parse_rels_by_type_with_base(xml: &str, base_dir: &str) -> BTreeMap<String, String> {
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

fn try_shift_a1_token(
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

#[allow(dead_code)]
struct ParsedFormulaTag {
    f_type: String,
    aca: bool,
    si: Option<u32>,
    ref_range: Option<String>,
    body: String,
}

fn extract_cell_formula_tag(cell_body: &str) -> Option<ParsedFormulaTag> {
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
fn parse_worksheet_xml(name: &str, xml: &str, sst: &[String]) -> Result<SparseSheet, OoxmlError> {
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
struct ActiveCellState {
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
    f_body: String,
    has_v: bool,
    v_body: String,
    has_is: bool,
    is_text: String,
    is_phon: String,
}

fn parse_worksheet_xml_with_modes_and_limits(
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
                            }
                        }
                        "mergeCell" => {
                            if let Some(r_str) = get_attr_local(attrs_raw, "ref") {
                                if let Ok(rect) = CellRect::from_a1_range(&xml_unescape(r_str)) {
                                    sheet.add_merge(rect);
                                }
                            }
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
                            let paper = get_attr_local(attrs_raw, "paperSize")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(1);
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
                                    "worksheet row index out of Excel 1..=1048576 bounds",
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
                    cell_st.f_body.push_str(&xml_unescape(raw));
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
    use xlsx6_grid::{BorderKind, HAlign, Style, VAlign};

    #[test]
    fn deflate_roundtrips_repetitive_and_binary_streams() {
        let mut payload = Vec::new();
        for i in 0..800 {
            payload.extend_from_slice(
                format!(
                    "<row r=\"{}\"><c r=\"A{}\" s=\"2\"><v>{}</v></c></row>",
                    i,
                    i,
                    i * 17
                )
                .as_bytes(),
            );
        }
        let compressed = deflate_compress(&payload);
        assert!(compressed.len() * 4 < payload.len());
        let restored = deflate_decompress(&compressed).unwrap();
        assert_eq!(restored, payload);
    }

    #[test]
    fn classifies_ole2_encrypted_containers_cleanly() {
        let ole2 = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 1, 2, 3];
        assert_eq!(
            decode_xlsx(&ole2).unwrap_err(),
            OoxmlError::EncryptedOle2Container
        );
    }

    #[test]
    fn rehydrates_shared_formulas_and_strips_sst_phonetic_rph() {
        let sst_xml =
            "<sst><si><t>東京</t><rPh sb=\"0\" eb=\"2\"><t>トウキョウ</t></rPh></si></sst>";
        let sst = parse_sst_xml(sst_xml);
        assert_eq!(sst, vec!["東京".to_owned()]);

        let ws = "<worksheet><sheetData>\
            <row r=\"3\"><c r=\"C3\"><f t=\"shared\" ref=\"C3:D4\" si=\"0\">A3+$B3+C$1+$D$1+LOG10(A3)</f><v>10</v></c>\
            <c r=\"D3\"><f t=\"shared\" si=\"0\"/><v>12</v></c></row>\
            <row r=\"4\"><c r=\"C4\"><f t=\"shared\" si=\"0\"></f><v>14</v></c>\
            <c r=\"D4\"><f t=\"shared\" si=\"0\"/><v>16</v></c></row>\
            </sheetData></worksheet>";
        let parsed = parse_worksheet_xml("Shared", ws, &sst).unwrap();
        assert_eq!(
            parsed
                .get(CellAddr::from_a1("D4").unwrap())
                .and_then(|c| c.raw_formula.as_deref()),
            Some("=B4+$B4+D$1+$D$1+LOG10(B4)")
        );
    }

    #[test]
    fn roundtrips_deflated_styled_merged_xlsx_and_unknown_parts() {
        let mut reg = StyleRegistry::default();
        let hdr_style = Style::new()
            .font("Liberation Sans", 12.0)
            .bold()
            .color("#FFFFFF")
            .fill("#1F497D")
            .align_center()
            .border_all(BorderKind::Thin, "#D9D9D9");
        let num_style = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("$#,##0")
            .align_h(HAlign::Right)
            .align_v(VAlign::Center);

        let sid_hdr = reg.intern_style(&hdr_style);
        let sid_num = reg.intern_style(&num_style);

        let mut sheet = SparseSheet::new("Budget");
        sheet.set_row_height(1, 28.0);
        sheet.set_row_height(3, 18.0);
        sheet.set_col_width(1, 2, 20.0);
        sheet.add_merge(CellRect::from_a1_range("A1:B1").unwrap());
        sheet.page_setup = Some(PageSetup::landscape_fit_one_page());

        sheet.set_cell(
            CellAddr::from_a1("A1").unwrap(),
            StoredCell {
                raw_formula: None,
                value: CellValue::Text("FY2026 Executive Summary".to_owned()),
                style: sid_hdr,
                is_spill_ghost: false,
            },
        );
        sheet.set_cell(
            CellAddr::from_a1("B1").unwrap(),
            StoredCell {
                raw_formula: None,
                value: CellValue::Blank,
                style: sid_hdr,
                is_spill_ghost: false,
            },
        );
        sheet.set_cell(
            CellAddr::from_a1("B2").unwrap(),
            StoredCell {
                raw_formula: Some("=1200*1.1".to_owned()),
                value: CellValue::Number(1320.0),
                style: sid_num,
                is_spill_ghost: false,
            },
        );

        let mut extra = BTreeMap::new();
        extra.insert("xl/drawings/drawing1.xml".to_owned(), b"<wsDr/>".to_vec());

        let bytes = encode_xlsx_styled(
            &[sheet],
            &reg,
            &[("TaxRate".to_owned(), "Budget!$B$2".to_owned())],
            &extra,
        );
        let decoded = decode_xlsx(&bytes).unwrap();
        assert_eq!(decoded.sheets.len(), 1);
        let ds = &decoded.sheets[0];
        assert_eq!(ds.merges, vec![CellRect::from_a1_range("A1:B1").unwrap()]);
        assert_eq!(ds.row_props.get(&1).and_then(|r| r.height), Some(28.0));
        assert_eq!(ds.row_props.get(&3).and_then(|r| r.height), Some(18.0));
        assert_eq!(ds.col_widths[0].width, 20.0);
        assert_eq!(
            decoded
                .styles
                .resolve_style(sid_num)
                .unwrap()
                .num_fmt
                .as_deref(),
            Some("$#,##0")
        );
        assert_eq!(
            ds.get(CellAddr::from_a1("B1").unwrap()).unwrap().style,
            sid_hdr
        );
        assert_eq!(decoded.defined_names.len(), 1);
        assert_eq!(
            decoded
                .preserved_parts
                .get("xl/drawings/drawing1.xml")
                .map(|v| v.as_slice()),
            Some(&b"<wsDr/>"[..])
        );
    }

    #[test]
    fn guards_padded_and_empty_sst_or_numeric_cells() {
        let ws = "<?xml version=\"1.0\"?><worksheet><sheetData>\
            <row r=\"1\">\
                <c r=\"A1\" t=\"s\"><v> 1 </v></c>\
                <c r=\"B1\" t=\"s\"><v/></c>\
                <c r=\"C1\" s=\"2\" t=\"n\"></c>\
            </row></sheetData></worksheet>";
        let sst = vec!["WrongZero".to_owned(), "Mira".to_owned()];
        let parsed = parse_worksheet_xml("Test", ws, &sst).unwrap();
        assert_eq!(
            parsed.get_value(CellAddr::from_a1("A1").unwrap()),
            CellValue::Text("Mira".to_owned())
        );
        assert_eq!(
            parsed.get_value(CellAddr::from_a1("B1").unwrap()),
            CellValue::Blank
        );
        let c1 = parsed.get(CellAddr::from_a1("C1").unwrap()).unwrap();
        assert_eq!(c1.value, CellValue::Blank);
        assert_eq!(c1.style, StyleId(2));

        let bad_ws = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>9</v></c></row></sheetData></worksheet>";
        assert_eq!(
            parse_worksheet_xml("Bad", bad_ws, &sst).unwrap_err(),
            OoxmlError::InvalidSharedStringIndex(9)
        );
    }
}
