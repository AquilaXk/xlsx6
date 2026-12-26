#![forbid(unsafe_code)]

//! Spec-compliant ECMA-376 OOXML SpreadsheetML reader and writer with Fail-Closed pure-Rust
//! ZIP64/OPC, bounded DEFLATE, 64-bit SWAR XML/CSV lexing, streaming SAX I/O, MS-OFFCRYPTO
//! Agile Encryption, structural workbook diffing, and unknown-part passthrough.
//!
//! # Quick start
//!
//! ```rust
//! use std::collections::BTreeMap;
//! use xlsx6_grid::{CellAddr, CellValue, SparseSheet, StoredCell, StyleId};
//! use xlsx6_ooxml::{decode_xlsx, encode_xlsx};
//!
//! let mut sheet = SparseSheet::new("Report");
//! let addr = CellAddr::from_a1("A1").expect("valid A1");
//! sheet.set_cell(
//!     addr,
//!     StoredCell {
//!         raw_formula: None,
//!         value: CellValue::Text("Hello OOXML".to_owned()),
//!         style: StyleId(0),
//!         is_spill_ghost: false,
//!     },
//! );
//! let bytes = encode_xlsx(&[sheet], &BTreeMap::new());
//! let pkg = decode_xlsx(&bytes).expect("valid OOXML package");
//! assert_eq!(pkg.sheets.len(), 1);
//! assert_eq!(
//!     pkg.sheets[0].get_value(addr),
//!     CellValue::Text("Hello OOXML".to_owned())
//! );
//! ```

use std::fmt::Write;

pub(crate) mod autofilter_xml;
pub(crate) mod cf_xml;
pub(crate) mod chart_ooxml;
pub(crate) mod color_transform;
#[doc(hidden)]
pub mod compare;
#[doc(hidden)]
pub mod crypto_agile;
pub(crate) mod defined_names_xml;
pub(crate) mod deflate;
#[doc(hidden)]
pub mod hyperlinks_xml;
pub(crate) mod metadata_xml;
pub(crate) mod pivot_ooxml;
pub(crate) mod streaming_sax;
pub(crate) mod styles_xml;
#[doc(hidden)]
pub mod swar_lexer;
pub(crate) mod views_xml;
pub(crate) mod xml_reader;
#[doc(hidden)]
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
    OoxmlPivotChartSource,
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
    build_agile_encryption_info_xml, ct_eq, decrypt_agile_ooxml_bytes,
    decrypt_agile_package_stream, decrypt_agile_streams, derive_agile_block_key,
    derive_agile_spun_hash, encrypt_agile_ooxml_bytes, encrypt_agile_package_stream,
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

/// Fail-Closed workbook-level security limits enforced by [`decode_xlsx_with_limits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct OoxmlSecurityLimits {
    pub zip: ZipSecurityLimits,
    pub max_sheets: usize,
    pub max_sst_entries: usize,
    pub max_sst_total_bytes: usize,
    pub max_cells_per_workbook: usize,
    pub max_xml_depth: usize,
}

impl OoxmlSecurityLimits {
    /// Returns the default Fail-Closed OOXML security limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns stricter Fail-Closed OOXML security limits using [`ZipSecurityLimits::strict`].
    pub fn strict() -> Self {
        Self {
            zip: ZipSecurityLimits::strict(),
            ..Self::default()
        }
    }

    /// Replaces the nested ZIP/OPC security limits.
    pub fn with_zip_limits(mut self, zip: ZipSecurityLimits) -> Self {
        self.zip = zip;
        self
    }

    /// Sets the maximum number of worksheets allowed in a workbook.
    pub fn with_max_sheets(mut self, max_sheets: usize) -> Self {
        self.max_sheets = max_sheets;
        self
    }

    /// Sets the maximum shared string table entry count.
    pub fn with_max_sst_entries(mut self, max_sst_entries: usize) -> Self {
        self.max_sst_entries = max_sst_entries;
        self
    }

    /// Sets the maximum cumulative byte length of shared strings.
    pub fn with_max_sst_total_bytes(mut self, max_sst_total_bytes: usize) -> Self {
        self.max_sst_total_bytes = max_sst_total_bytes;
        self
    }

    /// Sets the maximum total decoded cell count across the workbook.
    pub fn with_max_cells_per_workbook(mut self, max_cells_per_workbook: usize) -> Self {
        self.max_cells_per_workbook = max_cells_per_workbook;
        self
    }

    /// Sets the maximum allowed XML nesting depth.
    pub fn with_max_xml_depth(mut self, max_xml_depth: usize) -> Self {
        self.max_xml_depth = max_xml_depth;
        self
    }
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

use std::collections::BTreeMap;
use xlsx6_grid::{
    CalcPrSpec, CellAddr, CellRect, DateSystem, DefinedNameRecord, SparseSheet, StyleRegistry,
    TableSpec, WorkbookContentKind, WorkbookViewSpec,
};
#[cfg(test)]
use xlsx6_grid::{CellValue, PageSetup, StoredCell, StyleId};

/// Formula storage mode recorded on an OOXML `<f>` element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OoxmlFormulaKind {
    LegacyScalar,
    DynamicArray,
    FixedCseArray(CellRect),
    /// Standard ECMA-376 What-If data table (`<f t="dataTable" .../>`).
    DataTable {
        ref_range: CellRect,
        dt2d: bool,
        dtr: bool,
        r1: Option<CellAddr>,
        r2: Option<CellAddr>,
    },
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
    pub workbook_content_kind: WorkbookContentKind,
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

mod package_decode;
mod package_encode;
mod worksheet_decode;
mod worksheet_encode;

pub use package_decode::{decode_xlsx, decode_xlsx_with_limits, shift_a1_formula};
pub(crate) use package_decode::{extract_attr, extract_tag_bodies};
pub use package_encode::{
    encode_xlsx, encode_xlsx_full, encode_xlsx_package, encode_xlsx_styled,
    encode_xlsx_with_schema, encode_xlsx_with_schema_and_kind, encode_xlsx_with_tables,
};
pub use worksheet_encode::qualify_ooxml_xlfn;

#[cfg(test)]
use package_decode::parse_sst_xml;
#[cfg(test)]
use worksheet_decode::parse_worksheet_xml;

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
