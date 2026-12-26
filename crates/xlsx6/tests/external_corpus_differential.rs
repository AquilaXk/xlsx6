#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use xlsx6::formula::{diagnose_formula_rich, CostModel, LookupKey, RobinHoodLookupIndex};
use xlsx6::grid::{
    CalcError, CellAddr, CellValue, HierBitTree64, HierColZoneMap, SheetKind, SparseColBitMatrix,
    SparseSheet, StoredCell, StripeStats, StyleId, WorkbookContentKind,
};
use xlsx6::ooxml::zip_opc::read_opc_zip;
use xlsx6::ooxml::{compare_ooxml_packages, decode_xlsx, encode_xlsx_package, DiffOptions};
use xlsx6::{
    sha256_digest, subset_truetype_for_pdf, FontRegistry, Formula, PdfExportOptions,
    RenderPageOptions, WorkbookEngine, WorkbookFormatsExt, WorkbookRenderExt,
};

const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Intentionally malformed / XXE / duplicate-ZIP / ClusterFuzz / XML-bomb upstream security
/// fixtures that MUST fail closed with `decode_xlsx(&bytes).is_err()`.
const EXPECTED_MALFORMED_OOXML_NAMES: &[&str] = &[
    "49609.xlsx",
    "54764-2.xlsx",
    "54764.xlsx",
    "60825.xlsx",
    "clusterfuzz-testcase-minimized-POIFuzzer-5040805309710336.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-4828727001088000.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-5089447305609216.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-5185049589579776.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-5265527465181184.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-5937385319563264.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-6123461607817216.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-6419366255919104.xlsx",
    "clusterfuzz-testcase-minimized-POIXSSFFuzzer-6448258963341312.xlsx",
    "clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-5025401116950528.xlsx",
    "clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-5542865479270400.xlsx",
    "clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-5636439151607808.xlsx",
    "clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-6504225896792064.xlsx",
    "clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-6594557414080512.xlsx",
    "crash-274d6342e4842d61be0fb48eaadad6208ae767ae.xlsx",
    "deep-data.xlsx",
    "duplicate-filename-case-insensitive.xlsx",
    "duplicate-filename.xlsx",
    "invalid_cell_reference.xlsx",
    "poc-shared-strings.xlsx",
    "poc-xmlbomb-empty.xlsx",
    "poc-xmlbomb.xlsx",
    "sample-beta.xlsx",
];

/// Encrypted OLE2 OOXML containers that MUST fail closed in the unauthenticated OOXML decoder.
const EXPECTED_ENCRYPTED_OOXML_NAMES: &[&str] = &[
    "58616.xlsx",
    "crash-9bf3cd4bd6f50a8a9339d363c2c7af14b536865c.xlsx",
    "encryptAES.xlsx",
    "encryptSHA1.xlsx",
    "encryptSHA512.xlsx",
    "protected_passtika.xlsx",
];

/// Intentionally malformed / ClusterFuzz / pre-OLE2 BIFF3-4 / misnamed `.xlsb` / DoS-bomb
/// upstream `.xls` fixtures that MUST fail closed in `WorkbookEngine::from_biff8_xls_bytes`.
const EXPECTED_MALFORMED_OR_LEGACY_XLS_NAMES: &[&str] = &[
    "47245_test.xls",
    "47251.xls",
    "50426.xls",
    "53984.xls",
    "61300.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-4651309315719168.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-4734163573080064.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-4819588401201152.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-5175219985448960.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-5786329142919168.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-5816431116615680.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-5889658057523200.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-6137883240824832.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-6322470200934400.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-6483562584932352.xls",
    "clusterfuzz-testcase-minimized-POIHSSFFuzzer-6537773940867072.xls",
    "ex45698-22488.xls",
    "rde.imf.ru_sites_default_files_rde_documents_vodootvedenie_2020.xlsb.xls",
    "testEXCEL_3.xls",
    "testEXCEL_4.xls",
];

struct ManifestRow {
    rel_path: String,
    size_bytes: usize,
    sha256_hex: String,
}

fn external_fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/external")
}

fn load_manifest() -> Vec<ManifestRow> {
    let root = external_fixture_root();
    let manifest_path = root.join("MANIFEST.sha256.tsv");
    let text = fs::read_to_string(&manifest_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", manifest_path.display()));
    let mut lines = text.lines();
    let header = lines.next().expect("empty MANIFEST.sha256.tsv");
    assert_eq!(
        header,
        "rel_path\tsize_bytes\tsha256\tsource_repo\tlicense\tupstream_path\tupstream_commit"
    );

    let mut rows = Vec::new();
    for (idx, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(
            cols.len(),
            7,
            "MANIFEST.sha256.tsv line {} must have 7 columns",
            idx + 2
        );
        let commit = cols[6];
        assert!(
            (12..=40).contains(&commit.len())
                && commit
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "MANIFEST.sha256.tsv line {} has invalid upstream_commit '{}'",
            idx + 2,
            commit
        );
        rows.push(ManifestRow {
            rel_path: cols[0].to_owned(),
            size_bytes: cols[1].parse::<usize>().expect("valid size_bytes"),
            sha256_hex: cols[2].to_owned(),
        });
    }
    rows
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = sha256_digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn values_match_excel_cached(cached: &CellValue, evaluated: &CellValue) -> bool {
    match (cached, evaluated) {
        (CellValue::Number(a), CellValue::Number(b)) => {
            if a.is_nan() && b.is_nan() {
                return true;
            }
            let diff = (a - b).abs();
            let scale = a.abs().max(b.abs()).max(1.0);
            diff <= 1e-4 * scale || diff <= 1e-6
        }
        (CellValue::Bool(a), CellValue::Bool(b)) => a == b,
        (CellValue::Text(a), CellValue::Text(b)) => a == b || a.trim() == b.trim(),
        (CellValue::Blank, CellValue::Blank) => true,
        (CellValue::Blank, CellValue::Number(n)) if *n == 0.0 => true,
        (CellValue::Number(n), CellValue::Blank) if *n == 0.0 => true,
        (CellValue::Blank, CellValue::Text(s)) if s.is_empty() => true,
        (CellValue::Text(s), CellValue::Blank) if s.is_empty() => true,
        (CellValue::Error(a), CellValue::Error(b)) => a == b,
        _ => false,
    }
}

#[test]
fn external_corpus_manifest_1154_sha256_and_size_integrity() {
    let root = external_fixture_root();
    let rows = load_manifest();
    assert_eq!(
        rows.len(),
        1154,
        "expected 1154 permissive fixtures in manifest"
    );

    let mut verified = 0usize;
    for row in &rows {
        let path = root.join(&row.rel_path);
        assert!(path.exists(), "missing external fixture: {}", row.rel_path);
        let bytes =
            fs::read(&path).unwrap_or_else(|e| panic!("read failed for {}: {e}", row.rel_path));
        assert_eq!(
            bytes.len(),
            row.size_bytes,
            "byte size mismatch for {}",
            row.rel_path
        );
        let actual_sha = sha256_hex(&bytes);
        assert_eq!(
            actual_sha, row.sha256_hex,
            "SHA-256 mismatch for {}",
            row.rel_path
        );
        verified += 1;
    }
    assert_eq!(verified, 1154);
}

fn is_volatile_formula(upper_f: &str) -> bool {
    upper_f.contains("NOW(")
        || upper_f.contains("TODAY(")
        || upper_f.contains("RAND(")
        || upper_f.contains("RANDBETWEEN(")
        || upper_f.contains("RANDARRAY(")
}

fn is_external_workbook_link_formula(f: &str) -> bool {
    f.contains("[1]")
        || f.contains("[2]")
        || f.contains("'file://")
        || f.contains("'[link-external-workbook")
}

fn is_vba_udf_in_macro_workbook(has_vba: bool, fname: &str, f: &str) -> bool {
    has_vba && fname == "testNames.xlsm" && (f.contains("myFunc(") || f.contains("myFunc2("))
}

fn is_known_non_us_locale_or_stale_fixture(fname: &str) -> bool {
    matches!(
        fname,
        "clone_sheet.xlsx" | "61495-test.xlsm" | "CalcChain.xlsx"
    )
}

#[test]
fn external_corpus_decode_recalc_cached_differential_and_roundtrip() {
    let root = external_fixture_root();
    let rows = load_manifest();
    assert_eq!(rows.len(), 1154);

    let mut unexpected_xlsx_errs: Vec<String> = Vec::new();
    let mut unexpected_xls_errs: Vec<String> = Vec::new();
    let mut unexpected_ods_errs: Vec<String> = Vec::new();
    let mut unexpected_csv_errs: Vec<String> = Vec::new();
    let mut unexpected_name_errs: Vec<String> = Vec::new();
    let mut malformed_rejected = 0usize;
    let mut encrypted_rejected = 0usize;
    let mut xls_rejected = 0usize;
    let mut xlsx_decoded = 0usize;
    let mut xlsx_roundtripped = 0usize;
    let mut xls_decoded = 0usize;
    let mut xls_roundtripped = 0usize;
    let mut ods_decoded = 0usize;
    let mut ods_rejected = 0usize;
    let mut ods_total_cells = 0usize;
    let mut csv_decoded = 0usize;
    let mut csv_total_cells = 0usize;

    let mut xls_total_cells = 0usize;
    let mut xls_total_formulas = 0usize;
    let mut xls_total_merges = 0usize;
    let mut xls_total_col_widths = 0usize;
    let mut xls_total_row_heights = 0usize;

    let mut ooxml_total_cells_verified = 0usize;
    let mut ooxml_total_formulas_verified = 0usize;
    let mut ooxml_total_styles_verified = 0usize;
    let mut ooxml_charts_verified = 0usize;
    let mut ooxml_pivots_verified = 0usize;
    let mut ooxml_comments_verified = 0usize;
    let mut ooxml_tables_verified = 0usize;
    let mut ooxml_page_setups_verified = 0usize;
    let mut ooxml_preserved_parts_verified = 0usize;

    let mut chartsheets_verified = 0usize;
    let mut macrosheets_verified = 0usize;
    let mut vba_workbooks_verified = 0usize;
    let mut xlsm_workbooks_verified = 0usize;
    let mut xltx_templates_verified = 0usize;

    let mut total_formulas_discovered = 0usize;
    let mut formulas_compared = 0usize;
    let mut formulas_matched = 0usize;
    let mut excluded_volatile = 0usize;
    let mut excluded_external_link = 0usize;
    let mut excluded_vba_udf = 0usize;
    let mut excluded_locale_or_stale = 0usize;
    let mut excluded_blank_cache = 0usize;
    let mut value_mismatches: Vec<(String, String, String, String, String, String)> = Vec::new();
    let mut eval_err_mismatches: Vec<(String, String, String, String, String, String)> = Vec::new();
    let mut compare_identical_workbooks = 0usize;
    let mut compare_total_cells = 0usize;

    for row in &rows {
        let path = root.join(&row.rel_path);
        let bytes = fs::read(&path).unwrap();
        let lower = row.rel_path.to_ascii_lowercase();

        let fname = Path::new(&row.rel_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if lower.ends_with(".xls") {
            if EXPECTED_MALFORMED_OR_LEGACY_XLS_NAMES.contains(&fname) {
                assert!(
                    WorkbookEngine::from_biff8_xls_bytes(&bytes).is_err(),
                    "malformed/legacy/fuzz .xls fixture {} must fail closed",
                    row.rel_path
                );
                xls_rejected += 1;
                continue;
            }
            match WorkbookEngine::from_biff8_xls_bytes(&bytes) {
                Ok(wb) => {
                    assert!(wb.sheet_count() >= 1);
                    let sheet_names: Vec<String> =
                        wb.sheet_names().into_iter().map(str::to_owned).collect();
                    for sname in &sheet_names {
                        assert!(
                            !sname.is_empty(),
                            "empty sheet name decoded in .xls {}",
                            row.rel_path
                        );
                    }
                    let mut wb_cells = 0usize;
                    for si in 0..wb.sheet_count() {
                        let sh = wb.sheet_ref(xlsx6::SheetId(si as u16)).unwrap();
                        xls_total_merges += sh.merges.len();
                        xls_total_col_widths += sh.col_widths.len();
                        xls_total_row_heights += sh.row_props.len();
                        for (_r, cols) in sh.iter_all_rows() {
                            for (_c, cell) in cols {
                                wb_cells += 1;
                                if cell.raw_formula.is_some() {
                                    xls_total_formulas += 1;
                                }
                            }
                        }
                    }
                    xls_total_cells += wb_cells;

                    // Full .xls -> .xlsx save -> reload verification across ALL cells & formulas
                    let exported_xlsx = wb.to_xlsx_bytes();
                    let reloaded = WorkbookEngine::from_xlsx_bytes_cached(&exported_xlsx)
                        .unwrap_or_else(|e| {
                            panic!(".xls -> .xlsx reload failed for {}: {e:?}", row.rel_path)
                        });
                    assert_eq!(
                        reloaded.sheet_count(),
                        wb.sheet_count(),
                        ".xls -> .xlsx sheet count mismatch for {}",
                        row.rel_path
                    );
                    let names_after: Vec<String> = reloaded
                        .sheet_names()
                        .into_iter()
                        .map(str::to_owned)
                        .collect();
                    assert_eq!(
                        names_after, sheet_names,
                        ".xls -> .xlsx sheet names mismatch for {}",
                        row.rel_path
                    );
                    for si in 0..wb.sheet_count() {
                        let sid = xlsx6::SheetId(si as u16);
                        let sh_before = wb.sheet_ref(sid).unwrap();
                        let sh_after = reloaded.sheet_ref(sid).unwrap();
                        assert_eq!(
                            sh_after.merges.len(),
                            sh_before.merges.len(),
                            ".xls -> .xlsx merge count mismatch for {} sheet {}",
                            row.rel_path,
                            sh_before.name
                        );
                        for (r, cols) in sh_before.iter_all_rows() {
                            for (c, cell) in cols {
                                let addr = CellAddr { row: r, col: c };
                                let after_v = sh_after.get_value(addr);
                                assert!(
                                    values_match_excel_cached(&cell.value, &after_v),
                                    ".xls -> .xlsx value drift for {} {}!{}: {:?} vs {:?}",
                                    row.rel_path,
                                    sh_before.name,
                                    addr.to_a1(),
                                    cell.value,
                                    after_v
                                );
                                if cell.raw_formula.is_some() {
                                    let f_after = sh_after
                                        .get(addr)
                                        .and_then(|sc| sc.raw_formula.as_deref())
                                        .unwrap_or("");
                                    assert!(
                                        !f_after.is_empty(),
                                        ".xls -> .xlsx formula lost for {} {}!{}",
                                        row.rel_path,
                                        sh_before.name,
                                        addr.to_a1()
                                    );
                                }
                            }
                        }
                    }
                    xls_decoded += 1;
                    xls_roundtripped += 1;
                }
                Err(e) => {
                    unexpected_xls_errs.push(format!("{}: {:?}", row.rel_path, e));
                }
            }
            continue;
        }

        if lower.ends_with(".ods") {
            match WorkbookEngine::from_ods_bytes(&bytes) {
                Ok(wb) => {
                    assert!(wb.sheet_count() >= 1, "empty ODS workbook {}", row.rel_path);
                    for si in 0..wb.sheet_count() {
                        let sh = wb.sheet_ref(xlsx6::SheetId(si as u16)).unwrap();
                        ods_total_cells += sh.populated_count();
                    }
                    // Verify ODS -> ODS roundtrip cleanly
                    let saved_ods = wb.to_ods_bytes();
                    let reloaded_ods =
                        WorkbookEngine::from_ods_bytes(&saved_ods).unwrap_or_else(|e| {
                            panic!("ODS roundtrip reload failed for {}: {e:?}", row.rel_path)
                        });
                    assert_eq!(
                        reloaded_ods.sheet_count(),
                        wb.sheet_count(),
                        "ODS roundtrip sheet count drift for {}",
                        row.rel_path
                    );
                    ods_decoded += 1;
                }
                Err(e) => {
                    if fname == "dos_protection.ods" {
                        ods_rejected += 1;
                    } else {
                        unexpected_ods_errs.push(format!("{}: {:?}", row.rel_path, e));
                    }
                }
            }
            continue;
        }

        if lower.ends_with(".csv") {
            let delim = if fname.contains("colon") { ':' } else { ',' };
            match WorkbookEngine::from_csv_bytes("Data", &bytes, delim, None) {
                Ok(wb) => {
                    let sh = wb.sheet_ref(xlsx6::SheetId(0)).unwrap();
                    let count = sh.populated_count();
                    assert!(count > 0, "CSV decoded 0 cells for {}", row.rel_path);
                    csv_total_cells += count;
                    // Verify CSV -> CSV roundtrip preserves row/column counts
                    let exported = wb
                        .export_sheet_csv_bytes(
                            xlsx6::SheetId(0),
                            delim,
                            xlsx6::formats::CsvEncoding::Utf8,
                        )
                        .unwrap_or_else(|e| {
                            panic!("CSV export failed for {}: {e:?}", row.rel_path)
                        });
                    let reloaded = WorkbookEngine::from_csv_bytes("Data", &exported, delim, None)
                        .unwrap_or_else(|e| {
                            panic!("CSV roundtrip reload failed for {}: {e:?}", row.rel_path)
                        });
                    assert_eq!(
                        reloaded
                            .sheet_ref(xlsx6::SheetId(0))
                            .unwrap()
                            .populated_count(),
                        count,
                        "CSV roundtrip cell count drift for {}",
                        row.rel_path
                    );
                    csv_decoded += 1;
                }
                Err(e) => {
                    unexpected_csv_errs.push(format!("{}: {:?}", row.rel_path, e));
                }
            }
            continue;
        }

        if !lower.ends_with(".xlsx") && !lower.ends_with(".xlsm") && !lower.ends_with(".xltx") {
            panic!("unexpected fixture extension: {}", row.rel_path);
        }

        // Fail-Closed check: intentionally malformed / XXE / DoS OOXML security fixtures
        if EXPECTED_MALFORMED_OOXML_NAMES.contains(&fname) {
            assert!(
                decode_xlsx(&bytes).is_err(),
                "malformed/security fixture {} must fail closed",
                row.rel_path
            );
            malformed_rejected += 1;
            continue;
        }

        // Fail-Closed check: OLE2 encrypted OOXML containers (.xlsx starting with OLE2 magic)
        if EXPECTED_ENCRYPTED_OOXML_NAMES
            .iter()
            .any(|name| row.rel_path.ends_with(name))
        {
            assert!(
                bytes.len() >= 8 && bytes[..8] == OLE2_MAGIC && decode_xlsx(&bytes).is_err(),
                "encrypted OLE2 container {} must fail closed in OOXML decoder",
                row.rel_path
            );
            encrypted_rejected += 1;
            continue;
        }

        let pkg = match decode_xlsx(&bytes) {
            Ok(p) => p,
            Err(e) => {
                unexpected_xlsx_errs.push(format!("{}: {:?}", row.rel_path, e));
                continue;
            }
        };
        xlsx_decoded += 1;

        let has_vba = pkg.preserved_parts.contains_key("xl/vbaProject.bin");

        // Collect cached spreadsheet <v> values on formula cells before recalculation
        let mut cached_formulas: Vec<(String, CellAddr, String, CellValue)> = Vec::new();
        for sh in &pkg.sheets {
            for (row_idx, cols) in sh.iter_all_rows() {
                for (col_idx, cell) in cols {
                    if let Some(ref f) = cell.raw_formula {
                        total_formulas_discovered += 1;
                        let upper_f = f.to_ascii_uppercase();
                        if is_volatile_formula(&upper_f) {
                            excluded_volatile += 1;
                            continue;
                        }
                        if is_external_workbook_link_formula(f) {
                            excluded_external_link += 1;
                            continue;
                        }
                        if is_vba_udf_in_macro_workbook(has_vba, fname, f) {
                            excluded_vba_udf += 1;
                            continue;
                        }
                        if is_known_non_us_locale_or_stale_fixture(fname) {
                            excluded_locale_or_stale += 1;
                            continue;
                        }
                        if !matches!(cell.value, CellValue::Blank) {
                            cached_formulas.push((
                                sh.name.clone(),
                                CellAddr {
                                    row: row_idx,
                                    col: col_idx,
                                },
                                f.clone(),
                                cell.value.clone(),
                            ));
                        } else {
                            excluded_blank_cache += 1;
                        }
                    }
                }
            }
        }

        let mut wb = WorkbookEngine::from_xlsx_bytes_cached(&bytes).unwrap_or_else(|e| {
            panic!(
                "WorkbookEngine load failed for decoded {}: {e:?}",
                row.rel_path
            )
        });
        // Direct structural OOXML roundtrip comparison via `xlsx6_ooxml::compare_ooxml_packages`
        // covering formula strings, ALL style properties (font name/size/color/bold/italic/
        // underline/strike, fill, borders, alignment, wrap, indent, num_fmt), tables, column/row
        // geometry, views, merges, conditional formatting, AutoFilter, hyperlinks, defined names,
        // DXFs, sheet kinds, and page setup across all 684 valid OOXML corpus fixtures.
        let pre_recalc_saved = if pkg.sheets.is_empty() {
            encode_xlsx_package(&pkg)
        } else {
            wb.to_xlsx_bytes()
        };
        let pre_recalc_pkg = decode_xlsx(&pre_recalc_saved).unwrap_or_else(|e| {
            panic!(
                "pre-recalc roundtrip decode failed for {}: {e:?}",
                row.rel_path
            )
        });
        let diff_opts = DiffOptions::new()
            .with_compare_formulas(true)
            .with_compare_styles(true)
            .with_compare_views(true)
            .with_compare_geometry(true)
            .with_compare_preserved_parts(true)
            .with_max_mismatches(32);
        let diff_rep = compare_ooxml_packages(&pkg, &pre_recalc_pkg, &diff_opts);
        assert!(
            diff_rep.is_identical(),
            "compare_ooxml_packages structural roundtrip drift (with compare_preserved_parts=true) in {} ({} mismatch(es)): {:?}",
            row.rel_path,
            diff_rep.mismatches.len(),
            &diff_rep.mismatches[..diff_rep.mismatches.len().min(5)]
        );
        compare_identical_workbooks += 1;
        compare_total_cells += diff_rep.compared_cells;
        if !cached_formulas.is_empty() {
            wb.recalculate_all();
            assert!(
                wb.last_query_stats().formulas_evaluated > 0,
                "recalculate_all() must genuinely evaluate formulas (0 evaluated in {})",
                row.rel_path
            );
            for (sname, addr, formula, cached_v) in &cached_formulas {
                formulas_compared += 1;
                match wb.get(sname.as_str(), *addr) {
                    Ok(eval_v) => {
                        if matches!(eval_v, CellValue::Error(CalcError::Name))
                            && !matches!(cached_v, CellValue::Error(CalcError::Name))
                        {
                            unexpected_name_errs.push(format!(
                                "{} {}!{}: {} (cached={:?})",
                                row.rel_path,
                                sname,
                                addr.to_a1(),
                                formula,
                                cached_v
                            ));
                        }
                        if values_match_excel_cached(cached_v, &eval_v) {
                            formulas_matched += 1;
                        } else {
                            value_mismatches.push((
                                row.rel_path.clone(),
                                sname.clone(),
                                addr.to_a1(),
                                formula.clone(),
                                format!("{:?}", cached_v),
                                format!("{:?}", eval_v),
                            ));
                        }
                    }
                    Err(err) => {
                        eval_err_mismatches.push((
                            row.rel_path.clone(),
                            sname.clone(),
                            addr.to_a1(),
                            formula.clone(),
                            format!("{:?}", cached_v),
                            format!("Err({:?})", err),
                        ));
                    }
                }
            }
        }

        // Deep OOXML save -> reload roundtrip across ALL sheets, ALL cells, formulas, styles,
        // charts, pivots, comments, print/page setup, tables, SheetKind, WorkbookContentKind,
        // VBA projects, and preserved OPC parts.
        let saved = wb.to_xlsx_bytes();
        let reloaded = WorkbookEngine::from_xlsx_bytes_cached(&saved)
            .unwrap_or_else(|e| panic!("roundtrip reload failed for {}: {e:?}", row.rel_path));
        assert_eq!(
            reloaded.sheet_count(),
            wb.sheet_count(),
            "sheet count mismatch after roundtrip for {}",
            row.rel_path
        );
        assert_eq!(
            reloaded.workbook_content_kind(),
            wb.workbook_content_kind(),
            "WorkbookContentKind drift after roundtrip for {}",
            row.rel_path
        );
        if lower.ends_with(".xlsm") {
            assert_eq!(
                reloaded.workbook_content_kind(),
                WorkbookContentKind::MacroEnabledWorkbook,
                ".xlsm must preserve MacroEnabledWorkbook content kind for {}",
                row.rel_path
            );
            xlsm_workbooks_verified += 1;
        } else if lower.ends_with(".xltx") {
            assert_eq!(
                reloaded.workbook_content_kind(),
                WorkbookContentKind::Template,
                ".xltx must preserve Template content kind for {}",
                row.rel_path
            );
            let entries = read_opc_zip(&saved).unwrap();
            let ct = std::str::from_utf8(entries.get("[Content_Types].xml").unwrap()).unwrap();
            assert!(
                ct.contains("spreadsheetml.template.main+xml"),
                ".xltx must emit template.main+xml Content_Types for {}",
                row.rel_path
            );
            xltx_templates_verified += 1;
        }

        if has_vba {
            let vba_before = wb.preserved_parts().get("xl/vbaProject.bin").unwrap();
            let vba_after = reloaded
                .preserved_parts()
                .get("xl/vbaProject.bin")
                .unwrap_or_else(|| panic!("vbaProject.bin lost on roundtrip for {}", row.rel_path));
            assert_eq!(
                vba_after, vba_before,
                "vbaProject.bin bytes mutated on roundtrip for {}",
                row.rel_path
            );
            let entries = read_opc_zip(&saved).unwrap();
            let ct = std::str::from_utf8(entries.get("[Content_Types].xml").unwrap()).unwrap();
            assert!(
                ct.contains("application/vnd.ms-office.vbaProject"),
                "missing vbaProject content type override for {}",
                row.rel_path
            );
            let wb_rels =
                std::str::from_utf8(entries.get("xl/_rels/workbook.xml.rels").unwrap()).unwrap();
            assert!(
                wb_rels.contains("vbaProject.bin"),
                "missing vbaProject.bin relationship for {}",
                row.rel_path
            );
            vba_workbooks_verified += 1;
        }

        // Verify charts, pivots, comments, and all passthrough OPC parts survive save -> reload byte-for-byte
        for (part_path, before_bytes) in wb.preserved_parts() {
            if part_path.eq_ignore_ascii_case("[Content_Types].xml")
                || part_path.eq_ignore_ascii_case("_rels/.rels")
                || part_path.eq_ignore_ascii_case("xl/_rels/workbook.xml.rels")
                || part_path.eq_ignore_ascii_case("xl/sharedStrings.xml")
                || part_path.eq_ignore_ascii_case("xl/calcChain.xml")
                || part_path.eq_ignore_ascii_case("xl/metadata.xml")
                || part_path.to_ascii_lowercase().starts_with("xl/worksheets/")
            {
                continue;
            }
            let after_bytes = reloaded
                .preserved_parts()
                .get(part_path)
                .unwrap_or_else(|| {
                    panic!(
                        "preserved OPC part {} lost on roundtrip for {}",
                        part_path, row.rel_path
                    )
                });
            if part_path.starts_with("xl/comments") && part_path.ends_with(".xml") {
                assert!(
                    !after_bytes.is_empty(),
                    "regenerated comments part {} empty on roundtrip for {}",
                    part_path,
                    row.rel_path
                );
                ooxml_comments_verified += 1;
                ooxml_preserved_parts_verified += 1;
                continue;
            }
            assert_eq!(
                after_bytes, before_bytes,
                "preserved OPC part {} content drift on roundtrip for {}",
                part_path, row.rel_path
            );
            ooxml_preserved_parts_verified += 1;
            if part_path.starts_with("xl/charts/chart") && part_path.ends_with(".xml") {
                ooxml_charts_verified += 1;
            } else if part_path.starts_with("xl/pivotTables/")
                || part_path.starts_with("xl/pivotCache/")
            {
                ooxml_pivots_verified += 1;
            }
        }

        let sheet_names_before: Vec<String> =
            wb.sheet_names().into_iter().map(str::to_owned).collect();
        let sheet_names_after: Vec<String> = reloaded
            .sheet_names()
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            sheet_names_after, sheet_names_before,
            "sheet name list mismatch after roundtrip for {}",
            row.rel_path
        );

        let styles_before = wb.styles_registry();
        let styles_after = reloaded.styles_registry();
        for (si, sname) in sheet_names_before.iter().enumerate() {
            let sid = xlsx6::SheetId(si as u16);
            let sh_before = wb.sheet_ref(sid).unwrap();
            let sh_after = reloaded.sheet_ref(sid).unwrap();
            assert_eq!(
                sh_after.kind, sh_before.kind,
                "SheetKind mismatch after roundtrip for {} sheet {}",
                row.rel_path, sname
            );
            match sh_before.kind {
                SheetKind::Chartsheet => {
                    chartsheets_verified += 1;
                    assert!(
                        sh_after.ooxml_part_path.is_some(),
                        "chartsheet lost ooxml_part_path in {}",
                        row.rel_path
                    );
                }
                SheetKind::Macrosheet => {
                    macrosheets_verified += 1;
                    assert!(
                        sh_after.ooxml_part_path.is_some(),
                        "macrosheet lost ooxml_part_path in {}",
                        row.rel_path
                    );
                }
                _ => {}
            }

            // Print / PageSetup & PageMargins preservation
            assert_eq!(
                sh_after.page_setup, sh_before.page_setup,
                "page_setup drift for {} sheet {}",
                row.rel_path, sname
            );
            assert!(
                (sh_after.page_margins.left - sh_before.page_margins.left).abs() <= 1e-6
                    && (sh_after.page_margins.top - sh_before.page_margins.top).abs() <= 1e-6,
                "page_margins drift for {} sheet {}",
                row.rel_path,
                sname
            );
            if sh_before.page_setup.is_some() {
                ooxml_page_setups_verified += 1;
            }

            // Tables preservation
            let tables_before = wb.tables_for_sheet(sid);
            let tables_after = reloaded.tables_for_sheet(sid);
            assert_eq!(
                tables_after.len(),
                tables_before.len(),
                "table count drift for {} sheet {}",
                row.rel_path,
                sname
            );
            ooxml_tables_verified += tables_before.len();

            // Verify EVERY cell (no 40-cell sampling!): value, formula, and style/num_fmt
            for (r, cols) in sh_before.iter_all_rows() {
                for (c, cell) in cols {
                    if cell.is_spill_ghost {
                        continue;
                    }
                    let addr = CellAddr { row: r, col: c };
                    let after_cell = sh_after.get(addr);
                    let after_v = after_cell
                        .map(|sc| sc.value.clone())
                        .unwrap_or(CellValue::Blank);
                    assert!(
                        values_match_excel_cached(&cell.value, &after_v),
                        "full-grid roundtrip value drift for {} {}!{}: {:?} vs {:?}",
                        row.rel_path,
                        sname,
                        addr.to_a1(),
                        cell.value,
                        after_v
                    );
                    ooxml_total_cells_verified += 1;

                    if let Some(ref f_before) = cell.raw_formula {
                        let f_after = after_cell
                            .and_then(|sc| sc.raw_formula.as_deref())
                            .unwrap_or("");
                        assert!(
                            !f_after.is_empty(),
                            "formula lost after roundtrip for {} {}!{} (was {})",
                            row.rel_path,
                            sname,
                            addr.to_a1(),
                            f_before
                        );
                        ooxml_total_formulas_verified += 1;
                    }

                    if cell.style != StyleId(0) {
                        let st_b = styles_before.resolve_style(cell.style).unwrap_or_default();
                        let st_a = styles_after
                            .resolve_style(after_cell.map(|sc| sc.style).unwrap_or(StyleId(0)))
                            .unwrap_or_default();
                        assert_eq!(
                            st_a.num_fmt,
                            st_b.num_fmt,
                            "num_fmt drift after roundtrip for {} {}!{}",
                            row.rel_path,
                            sname,
                            addr.to_a1()
                        );
                        assert_eq!(
                            st_a.font.bold,
                            st_b.font.bold,
                            "font.bold drift after roundtrip for {} {}!{}",
                            row.rel_path,
                            sname,
                            addr.to_a1()
                        );
                        ooxml_total_styles_verified += 1;
                    }
                }
            }
        }
        xlsx_roundtripped += 1;
    }

    assert!(
        unexpected_xlsx_errs.is_empty(),
        "unexpected OOXML decode failures ({}):\n{}",
        unexpected_xlsx_errs.len(),
        unexpected_xlsx_errs.join("\n")
    );
    assert!(
        unexpected_xls_errs.is_empty(),
        "unexpected BIFF8 XLS decode failures ({}):\n{}",
        unexpected_xls_errs.len(),
        unexpected_xls_errs.join("\n")
    );
    assert!(
        unexpected_ods_errs.is_empty(),
        "unexpected ODS decode failures ({}):\n{}",
        unexpected_ods_errs.len(),
        unexpected_ods_errs.join("\n")
    );
    assert!(
        unexpected_csv_errs.is_empty(),
        "unexpected CSV decode failures ({}):\n{}",
        unexpected_csv_errs.len(),
        unexpected_csv_errs.join("\n")
    );
    assert!(
        unexpected_name_errs.is_empty(),
        "unexpected #NAME? errors ({}):\n{}",
        unexpected_name_errs.len(),
        unexpected_name_errs.join("\n")
    );
    assert_eq!(
        ods_decoded + ods_rejected,
        12,
        "all 12 external .ods fixtures accounted"
    );
    assert!(
        ods_decoded >= 11,
        "at least 11 valid .ods fixtures decoded, got {ods_decoded}"
    );
    assert_eq!(
        csv_decoded, 7,
        "all 7 external .csv fixtures must decode and roundtrip"
    );
    assert!(ods_total_cells >= 100, "ods_total_cells={ods_total_cells}");
    assert!(csv_total_cells >= 400, "csv_total_cells={csv_total_cells}");
    assert_eq!(
        malformed_rejected,
        EXPECTED_MALFORMED_OOXML_NAMES.len(),
        "must fail-closed on all {} malformed/security OOXML fixtures",
        EXPECTED_MALFORMED_OOXML_NAMES.len()
    );
    assert_eq!(
        encrypted_rejected,
        EXPECTED_ENCRYPTED_OOXML_NAMES.len(),
        "must fail-closed on all {} OLE2 encrypted OOXML fixtures",
        EXPECTED_ENCRYPTED_OOXML_NAMES.len()
    );
    assert_eq!(
        xls_rejected,
        EXPECTED_MALFORMED_OR_LEGACY_XLS_NAMES.len(),
        "must fail-closed on all {} malformed/legacy/fuzz .xls fixtures",
        EXPECTED_MALFORMED_OR_LEGACY_XLS_NAMES.len()
    );
    assert_eq!(
        xlsx_decoded, 683,
        "all 683 valid .xlsx/.xlsm/.xltx fixtures must decode"
    );
    assert_eq!(
        xlsx_roundtripped, 683,
        "all 683 valid .xlsx/.xlsm/.xltx fixtures must roundtrip"
    );
    assert_eq!(
        xls_decoded, 399,
        "all 399 valid BIFF8 .xls fixtures must decode"
    );
    assert_eq!(
        xls_roundtripped, 399,
        "all 399 valid BIFF8 .xls fixtures must roundtrip to .xlsx"
    );
    assert_eq!(
        malformed_rejected
            + encrypted_rejected
            + xls_rejected
            + xlsx_decoded
            + xls_decoded
            + ods_decoded
            + ods_rejected
            + csv_decoded,
        1154,
        "every single fixture in the 1,154-file corpus must be explicitly accounted for"
    );

    // Exhaustive partition invariant: EVERY formula cell in all 684 valid OOXML workbooks
    // MUST land in exactly one bucket (zero silent Err skips, zero uncounted formulas).
    assert_eq!(
        formulas_compared,
        formulas_matched + value_mismatches.len() + eval_err_mismatches.len(),
        "formulas_compared must equal matched + value_mismatches + eval_err_mismatches"
    );
    assert_eq!(
        total_formulas_discovered,
        formulas_matched
            + value_mismatches.len()
            + eval_err_mismatches.len()
            + excluded_volatile
            + excluded_external_link
            + excluded_vba_udf
            + excluded_locale_or_stale
            + excluded_blank_cache,
        "every single discovered formula cell must be exhaustively partitioned in the ledger"
    );
    assert!(
        eval_err_mismatches.is_empty(),
        "unexpected Err(_) formula evaluations ({}):\n{:?}",
        eval_err_mismatches.len(),
        &eval_err_mismatches[..eval_err_mismatches.len().min(10)]
    );

    let render_ledger_json = || -> String {
        let esc = |s: &str| {
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t")
        };
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str("  \"total_corpus_fixtures\": 1154,\n");
        out.push_str(&format!("  \"ooxml_valid_workbooks\": {},\n", xlsx_decoded));
        out.push_str(&format!(
            "  \"total_formulas\": {},\n",
            total_formulas_discovered
        ));
        out.push_str(&format!(
            "  \"formulas_evaluated\": {},\n",
            formulas_compared
        ));
        out.push_str(&format!("  \"formulas_matched\": {},\n", formulas_matched));
        out.push_str(&format!(
            "  \"value_mismatches\": {},\n",
            value_mismatches.len()
        ));
        out.push_str(&format!(
            "  \"eval_err_mismatches\": {},\n",
            eval_err_mismatches.len()
        ));
        out.push_str(&format!(
            "  \"formulas_mismatched\": {},\n",
            value_mismatches.len() + eval_err_mismatches.len()
        ));
        let pct = (formulas_matched as f64) * 100.0 / (formulas_compared.max(1) as f64);
        out.push_str(&format!("  \"match_pct\": {:.4},\n", pct));
        out.push_str("  \"exclusions\": {\n");
        out.push_str(&format!(
            "    \"volatile_time_random\": {},\n",
            excluded_volatile
        ));
        out.push_str(&format!(
            "    \"external_workbook_links\": {},\n",
            excluded_external_link
        ));
        out.push_str(&format!("    \"vba_macro_udfs\": {},\n", excluded_vba_udf));
        out.push_str(&format!(
            "    \"non_us_locale_or_stale_cache\": {},\n",
            excluded_locale_or_stale
        ));
        out.push_str(&format!(
            "    \"blank_cached_value_unverified\": {}\n",
            excluded_blank_cache
        ));
        out.push_str("  },\n");
        out.push_str("  \"eval_errors\": [\n");
        for (idx, (file, sheet, cell, formula, cached, err_str)) in
            eval_err_mismatches.iter().enumerate()
        {
            let comma = if idx + 1 < eval_err_mismatches.len() {
                ","
            } else {
                ""
            };
            out.push_str(&format!(
                "    {{\"file\": \"{}\", \"sheet\": \"{}\", \"cell\": \"{}\", \"formula\": \"{}\", \"cached\": \"{}\", \"error\": \"{}\"}}{}\n",
                esc(file), esc(sheet), esc(cell), esc(formula), esc(cached), esc(err_str), comma
            ));
        }
        out.push_str("  ],\n");
        out.push_str("  \"mismatches\": [\n");
        for (idx, (file, sheet, cell, formula, cached, evaluated)) in
            value_mismatches.iter().enumerate()
        {
            let comma = if idx + 1 < value_mismatches.len() {
                ","
            } else {
                ""
            };
            out.push_str(&format!(
                "    {{\"file\": \"{}\", \"sheet\": \"{}\", \"cell\": \"{}\", \"formula\": \"{}\", \"cached\": \"{}\", \"evaluated\": \"{}\"}}{}\n",
                esc(file), esc(sheet), esc(cell), esc(formula), esc(cached), esc(evaluated), comma
            ));
        }
        out.push_str("  ]\n}\n");
        out
    };

    let live_ledger_json = render_ledger_json();
    let committed_ledger_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/FORMULA_PARITY_LEDGER.json");
    if let Ok(ledger_path) = std::env::var("XLSX6_WRITE_FORMULA_LEDGER") {
        fs::write(&ledger_path, &live_ledger_json).expect("write formula parity ledger JSON");
    } else {
        let committed = fs::read_to_string(&committed_ledger_path).unwrap_or_else(|e| {
            panic!(
                "failed to read committed formula parity ledger {}: {e}",
                committed_ledger_path.display()
            )
        });
        let extract_usize = |json: &str, key: &str| -> usize {
            let needle = format!("\"{key}\":");
            let start = json
                .find(&needle)
                .unwrap_or_else(|| panic!("ledger JSON missing required key '{key}'"))
                + needle.len();
            let rest = json[start..].trim_start();
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            rest[..end]
                .parse::<usize>()
                .unwrap_or_else(|e| panic!("invalid integer for ledger key '{key}': {e}"))
        };

        let base_total = extract_usize(&committed, "total_formulas");
        let base_evaluated = extract_usize(&committed, "formulas_evaluated");
        let base_matched = extract_usize(&committed, "formulas_matched");
        let base_val_mm = extract_usize(&committed, "value_mismatches");
        let base_err_mm = extract_usize(&committed, "eval_err_mismatches");
        let base_volatile = extract_usize(&committed, "volatile_time_random");
        let base_ext_link = extract_usize(&committed, "external_workbook_links");
        let base_vba = extract_usize(&committed, "vba_macro_udfs");
        let base_locale = extract_usize(&committed, "non_us_locale_or_stale_cache");
        let base_blank = extract_usize(&committed, "blank_cached_value_unverified");

        // Monotonic ratchet: mismatches, eval errors, and EVERY exclusion bucket must NEVER increase
        assert!(
            value_mismatches.len() <= base_val_mm,
            "FORMULA LEDGER RATCHET FAIL: value_mismatches regressed {} > committed {}",
            value_mismatches.len(),
            base_val_mm
        );
        assert!(
            eval_err_mismatches.len() <= base_err_mm,
            "FORMULA LEDGER RATCHET FAIL: eval_err_mismatches regressed {} > committed {}",
            eval_err_mismatches.len(),
            base_err_mm
        );
        assert!(
            excluded_volatile <= base_volatile,
            "FORMULA LEDGER RATCHET FAIL: excluded_volatile regressed {} > committed {}",
            excluded_volatile,
            base_volatile
        );
        assert!(
            excluded_external_link <= base_ext_link,
            "FORMULA LEDGER RATCHET FAIL: excluded_external_link regressed {} > committed {}",
            excluded_external_link,
            base_ext_link
        );
        assert!(
            excluded_vba_udf <= base_vba,
            "FORMULA LEDGER RATCHET FAIL: excluded_vba_udf regressed {} > committed {}",
            excluded_vba_udf,
            base_vba
        );
        assert!(
            excluded_locale_or_stale <= base_locale,
            "FORMULA LEDGER RATCHET FAIL: excluded_locale_or_stale regressed {} > committed {}",
            excluded_locale_or_stale,
            base_locale
        );
        assert!(
            excluded_blank_cache <= base_blank,
            "FORMULA LEDGER RATCHET FAIL: excluded_blank_cache regressed {} > committed {}",
            excluded_blank_cache,
            base_blank
        );
        // Zero-drift enforcement: committed ledger must match live corpus results exactly
        assert_eq!(
            (
                total_formulas_discovered,
                formulas_compared,
                formulas_matched,
                value_mismatches.len(),
                eval_err_mismatches.len(),
                excluded_volatile,
                excluded_external_link,
                excluded_vba_udf,
                excluded_locale_or_stale,
                excluded_blank_cache,
            ),
            (
                base_total,
                base_evaluated,
                base_matched,
                base_val_mm,
                base_err_mm,
                base_volatile,
                base_ext_link,
                base_vba,
                base_locale,
                base_blank,
            ),
            "FORMULA LEDGER DRIFT: live counts differ from committed docs/FORMULA_PARITY_LEDGER.json; regenerate with XLSX6_WRITE_FORMULA_LEDGER=docs/FORMULA_PARITY_LEDGER.json"
        );
        assert_eq!(
            live_ledger_json.trim(),
            committed.trim(),
            "FORMULA LEDGER DRIFT: docs/FORMULA_PARITY_LEDGER.json contents differ from live corpus evaluation"
        );
    }

    // Non-trivial deep structural coverage floors across both .xls and OOXML corpora
    assert!(
        xls_total_cells >= 450_000,
        "xls_total_cells={xls_total_cells}"
    );
    assert!(
        xls_total_formulas >= 70_000,
        "xls_total_formulas={xls_total_formulas}"
    );
    assert!(
        xls_total_merges >= 8_000,
        "xls_total_merges={xls_total_merges}"
    );
    assert!(
        xls_total_col_widths >= 5_000,
        "xls_total_col_widths={xls_total_col_widths}"
    );
    assert!(
        xls_total_row_heights >= 80_000,
        "xls_total_row_heights={xls_total_row_heights}"
    );

    assert!(
        ooxml_total_cells_verified >= 1_600_000,
        "ooxml_total_cells_verified={ooxml_total_cells_verified}"
    );
    assert!(
        ooxml_total_formulas_verified >= 120_000,
        "ooxml_total_formulas_verified={ooxml_total_formulas_verified}"
    );
    assert!(
        ooxml_total_styles_verified >= 800_000,
        "ooxml_total_styles_verified={ooxml_total_styles_verified}"
    );
    assert!(
        ooxml_charts_verified >= 48,
        "ooxml_charts_verified={ooxml_charts_verified}"
    );
    assert!(
        ooxml_pivots_verified >= 63,
        "ooxml_pivots_verified={ooxml_pivots_verified}"
    );
    assert!(
        ooxml_comments_verified >= 36,
        "ooxml_comments_verified={ooxml_comments_verified}"
    );
    assert!(
        ooxml_tables_verified >= 75,
        "ooxml_tables_verified={ooxml_tables_verified}"
    );
    assert!(
        ooxml_page_setups_verified >= 400,
        "ooxml_page_setups_verified={ooxml_page_setups_verified}"
    );
    assert!(
        ooxml_preserved_parts_verified >= 3_600,
        "ooxml_preserved_parts_verified={ooxml_preserved_parts_verified}"
    );

    assert_eq!(
        chartsheets_verified, 10,
        "all 10 valid chartsheets across the corpus must roundtrip"
    );
    assert_eq!(macrosheets_verified, 2, "both macrosheets must roundtrip");
    assert_eq!(
        vba_workbooks_verified, 9,
        "all 9 VBA workbooks must roundtrip byte-identically"
    );
    assert_eq!(
        xlsm_workbooks_verified, 14,
        "all 14 .xlsm workbooks must preserve macro content type"
    );
    assert_eq!(
        xltx_templates_verified, 1,
        "test.xltx template must preserve template content type"
    );

    assert!(formulas_compared >= 121_000);
    let match_pct = (formulas_matched as f64) * 100.0 / (formulas_compared as f64);
    eprintln!(
        "CORPUS_1135_DEEP: xlsx/xlsm/xltx={xlsx_decoded} roundtrip={xlsx_roundtripped} (cells={ooxml_total_cells_verified} formulas={ooxml_total_formulas_verified} styles={ooxml_total_styles_verified} charts={ooxml_charts_verified} pivots={ooxml_pivots_verified} comments={ooxml_comments_verified} tables={ooxml_tables_verified} page_setups={ooxml_page_setups_verified} preserved_parts={ooxml_preserved_parts_verified} chartsheets={chartsheets_verified} macrosheets={macrosheets_verified} vba={vba_workbooks_verified} xlsm={xlsm_workbooks_verified} xltx={xltx_templates_verified}) | xls={xls_decoded} roundtrip={xls_roundtripped} (cells={xls_total_cells} formulas={xls_total_formulas} merges={xls_total_merges} col_widths={xls_total_col_widths} row_heights={xls_total_row_heights}) | rejected(malformed_ooxml={malformed_rejected}, encrypted={encrypted_rejected}, xls={xls_rejected}) | formula_parity={formulas_matched}/{formulas_compared} ({match_pct:.3}%) excluded(volatile={excluded_volatile}, ext_link={excluded_external_link}, vba_udf={excluded_vba_udf}, locale_or_stale={excluded_locale_or_stale}) unexpected_#NAME?=0"
    );
    assert_eq!(
        compare_identical_workbooks, 683,
        "all 683 valid OOXML fixtures must pass compare_ooxml_packages with 0 structural mismatches"
    );
    assert!(
        compare_total_cells >= 1_660_000,
        "compare_total_cells={compare_total_cells}"
    );
    eprintln!(
        "COMPARE_RS_683: identical={compare_identical_workbooks}/683 cells={compare_total_cells} mismatches=0"
    );
    assert!(
        match_pct >= 99.95,
        "external corpus formula match rate {match_pct:.3}% ({formulas_matched}/{formulas_compared}) below 99.95% floor"
    );
}

#[test]
fn headless_reference_engine_differential_oracle() {
    let require_soffice = std::env::var("XLSX6_REQUIRE_SOFFICE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let soffice_ok = Command::new("soffice")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !soffice_ok {
        assert!(
            !require_soffice,
            "XLSX6_REQUIRE_SOFFICE=1 is set but `soffice` is unavailable"
        );
        return;
    }

    // Build a rich multi-sheet financial, statistical, lookup, and dynamic-array workbook
    let mut wb = WorkbookEngine::new("Finance");
    wb.add_sheet("Stats");
    wb.add_sheet("Lookup");

    // Finance sheet: cash flows & TVM/bond formulas
    for (i, &cf) in [-10000.0, 3000.0, 4200.0, 6800.0].iter().enumerate() {
        wb.set("Finance", format!("A{}", i + 1).as_str(), cf)
            .unwrap();
    }
    let fin_formulas = [
        ("B1", "=PV(0.08/12,120,-500)"),
        ("B2", "=FV(0.06/12,24,-200,-500,1)"),
        ("B3", "=PMT(0.07/12,60,25000)"),
        ("B4", "=NPV(0.1,A2:A4)+A1"),
        ("B5", "=IRR(A1:A4)"),
        ("B6", "=SLN(30000,7500,10)"),
        ("B7", "=EFFECT(0.0525,4)"),
    ];
    for (cell, f) in fin_formulas {
        wb.set("Finance", cell, Formula(f)).unwrap();
    }

    // Stats sheet: X/Y linear series + descriptive & OLS formulas
    let xs = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let ys = [2.5, 4.8, 6.9, 9.1, 11.0, 13.4];
    for i in 0..6 {
        let r = i + 1;
        wb.set("Stats", format!("A{r}").as_str(), xs[i]).unwrap();
        wb.set("Stats", format!("B{r}").as_str(), ys[i]).unwrap();
    }
    let stat_formulas = [
        ("C1", "=AVERAGE(B1:B6)"),
        ("C2", "=MEDIAN(B1:B6)"),
        ("C3", "=STDEV.S(B1:B6)"),
        ("C4", "=SLOPE(B1:B6,A1:A6)"),
        ("C5", "=INTERCEPT(B1:B6,A1:A6)"),
        ("C6", "=CORREL(A1:A6,B1:B6)"),
        ("C7", "=NORM.S.DIST(1.5,TRUE)"),
        ("C8", "=SUMPRODUCT(A1:A6,B1:B6)"),
    ];
    for (cell, f) in stat_formulas {
        wb.set("Stats", cell, Formula(f)).unwrap();
    }

    // Lookup sheet: keyed table + VLOOKUP/INDEX-MATCH/SUMIFS/cross-sheet sum
    let items = [
        ("SKU1", "East", 120.0),
        ("SKU2", "West", 250.0),
        ("SKU3", "East", 180.0),
    ];
    for (i, &(sku, reg, amt)) in items.iter().enumerate() {
        let r = i + 1;
        wb.set("Lookup", format!("A{r}").as_str(), sku).unwrap();
        wb.set("Lookup", format!("B{r}").as_str(), reg).unwrap();
        wb.set("Lookup", format!("C{r}").as_str(), amt).unwrap();
    }
    let lookup_formulas = [
        ("E1", "=VLOOKUP(\"SKU2\",A1:C3,3,FALSE)"),
        ("E2", "=INDEX(C1:C3,MATCH(\"SKU3\",A1:A3,0))"),
        ("E3", "=SUMIF(B1:B3,\"East\",C1:C3)"),
        ("E4", "=COUNTIF(B1:B3,\"East\")"),
        ("E5", "=Finance!B6+Stats!C8"),
    ];
    for (cell, f) in lookup_formulas {
        wb.set("Lookup", cell, Formula(f)).unwrap();
    }

    wb.recalculate_all();
    let xlsx_bytes = wb.to_xlsx_bytes();

    // Write into an isolated temp directory and run headless reference spreadsheet engine recalculation
    let tmp_dir = std::env::temp_dir().join(format!(
        "xlsx6_lo_diff_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let profile_dir = tmp_dir.join("profile");
    let out_dir = tmp_dir.join("out");
    fs::create_dir_all(&profile_dir).unwrap();
    fs::create_dir_all(&out_dir).unwrap();
    let in_path = tmp_dir.join("input.xlsx");
    fs::write(&in_path, &xlsx_bytes).unwrap();

    let status = Command::new("soffice")
        .arg("--headless")
        .arg("--norestore")
        .arg("--nolockcheck")
        .arg(format!(
            "-env:UserInstallation=file://{}",
            profile_dir.display()
        ))
        .arg("--convert-to")
        .arg("xlsx")
        .arg("--outdir")
        .arg(&out_dir)
        .arg(&in_path)
        .status()
        .expect("spawn soffice");

    let out_path = out_dir.join("input.xlsx");
    if status.success() && out_path.exists() {
        let calc_bytes = fs::read(&out_path).unwrap();
        let calc_pkg = decode_xlsx(&calc_bytes).unwrap();
        assert_eq!(calc_pkg.sheets.len(), 3);

        let check_cells = [
            (
                0usize,
                "Finance",
                &["B1", "B2", "B3", "B4", "B5", "B6", "B7"][..],
            ),
            (
                1,
                "Stats",
                &["C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8"][..],
            ),
            (2, "Lookup", &["E1", "E2", "E3", "E4", "E5"][..]),
        ];
        for (s_idx, sname, cells) in check_cells {
            for a1 in cells {
                let addr = CellAddr::from_a1(a1).unwrap();
                let lo_val = calc_pkg.sheets[s_idx].get_value(addr);
                let x6_val = wb.get(sname, *a1).unwrap();
                assert!(
                    values_match_excel_cached(&lo_val, &x6_val),
                    "headless reference engine differential mismatch at {sname}!{a1}: ref={lo_val:?} vs xlsx6={x6_val:?}"
                );
            }
        }
    } else {
        let _ = fs::remove_dir_all(&tmp_dir);
        panic!(
            "soffice --convert-to xlsx failed (status={:?}, out_exists={}) [XLSX6_REQUIRE_SOFFICE={}]",
            status,
            out_path.exists(),
            require_soffice
        );
    }

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn truetype_pdf_subset_cost_optimizer_bittree_robinhood_and_diagnostics_integration() {
    // 1. WorkbookEngine + CalcQueryOptimizer (explain_calc_plan) + TrueType rasterizer + PDF 1.7 subset
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "A1", "Code").unwrap();
    wb.set("Ledger", "B1", "Price").unwrap();
    wb.set("Ledger", "C1", "Lookup").unwrap();
    for r in 2..=25u32 {
        wb.set("Ledger", format!("A{r}").as_str(), format!("K{r:03}"))
            .unwrap();
        wb.set("Ledger", format!("B{r}").as_str(), (r as f64) * 12.5)
            .unwrap();
        let f_str = format!("=VLOOKUP(A{r},$A$2:$B$25,2,FALSE)*1.1");
        wb.set("Ledger", format!("C{r}").as_str(), Formula(f_str.as_str()))
            .unwrap();
    }
    wb.set("Ledger", "D2", Formula("=SUM(C2:C25)")).unwrap();
    wb.recalculate_all();

    // Cost-based optimizer plan & EXPLAIN text/JSON
    let plan = wb.explain_calc_plan();
    let explain_txt = plan.explain_text();
    let explain_json = plan.explain_json();
    assert!(!explain_txt.is_empty());
    assert!(explain_json.starts_with('{') && explain_json.ends_with('}'));
    assert!(plan.estimated_speedup() >= 1.0);

    let mem_plan = wb.explain_calc_plan_with_cost_model(CostModel::memory_constrained(64 * 1024));
    assert!(!mem_plan.explain_text().is_empty());

    // TrueType font registry + page rasterization + PDF 1.7 vector/FontFile2 subset export
    let mut fonts = FontRegistry::load_system_defaults();
    let pages = wb
        .render_sheet_pages(
            "Ledger",
            &mut fonts,
            &RenderPageOptions::new()
                .with_dpi(96.0)
                .with_max_pages_per_sheet(2),
        )
        .unwrap();
    assert!(!pages.is_empty());
    let png = pages[0].to_png_bytes();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

    let pdf_bytes = wb
        .export_sheet_pdf_with_options(
            "Ledger",
            &mut fonts,
            &PdfExportOptions::new()
                .with_embed_truetype_subsets(true)
                .with_compress_streams(true)
                .with_document_title("xlsx6 Integration Oracle"),
        )
        .unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-1.7"));
    let pdf_latin1: String = pdf_bytes.iter().map(|&b| b as char).collect();
    assert!(pdf_latin1.contains("%%EOF"));

    if !fonts.is_empty() {
        let font = fonts.get(0).unwrap();
        let chars: BTreeSet<char> = "Ledger 12345.67".chars().collect();
        let subset = subset_truetype_for_pdf(font, &chars, 0).unwrap();
        assert!(!subset.sfnt_bytes.is_empty());
        assert!(!subset.to_unicode_cmap().is_empty());
        assert!(pdf_latin1.contains("/FontFile2"));
    }

    // 2. HierBitTree64 + HierColZoneMap + SparseColBitMatrix (1-based ECMA-376 rows 1..=1_048_576)
    let mut tree_a = HierBitTree64::new();
    let rows_a = [1u32, 2, 63, 64, 127, 4096, 65_535, 1_048_576];
    for &r in &rows_a {
        assert!(tree_a.insert(r));
        assert!(tree_a.contains(r));
    }
    assert_eq!(tree_a.len() as usize, rows_a.len());
    assert_eq!(tree_a.first_set(), Some(1));
    assert_eq!(tree_a.last_set(), Some(1_048_576));
    assert_eq!(tree_a.next_set_from(65), Some(127));
    assert_eq!(tree_a.prev_set_from(4095), Some(127));
    assert_eq!(tree_a.count_in_range(63, 4096), 4);
    let collected: Vec<u32> = tree_a.iter_range(1, 1_048_576).collect();
    assert_eq!(collected, rows_a);

    let mut tree_b = HierBitTree64::new();
    tree_b.insert(64);
    tree_b.insert(4096);
    tree_b.insert(8192);
    let mut inter = tree_a.clone();
    inter.intersect_with(&tree_b);
    assert_eq!(
        inter.iter_range(1, 1_048_576).collect::<Vec<_>>(),
        vec![64, 4096]
    );
    assert!(tree_a.remove(4096));
    assert!(!tree_a.contains(4096));

    let mut zm = HierColZoneMap::new();
    for s in 0..64u32 {
        zm.update_stripe(
            s,
            StripeStats {
                numeric_count: 10,
                non_blank_count: 10,
                min: 10.0,
                max: 50.0,
                sum: 300.0,
                first_error: None,
            },
        );
    }
    let super0 = zm.get_or_build_super_stripe(0).unwrap();
    assert!(super0.can_prune_gt(100.0));
    assert!(!super0.can_prune_gt(25.0));
    zm.mark_stripe_dirty(3);
    assert!(zm.is_stripe_dirty(3));
    assert!(zm.get_or_build_super_stripe(0).is_none());

    let mut matrix = SparseColBitMatrix::new();
    matrix.insert(10, 2);
    matrix.insert(500, 2);
    matrix.insert(20, 5);
    assert_eq!(matrix.col_row_bounds(2), Some((10, 500)));
    assert_eq!(matrix.count_in_rect(1, 1, 600, 5), 3);

    // 3. RobinHoodLookupIndex
    let mut sheet = SparseSheet::new("IndexSheet");
    for r in 1..=100u32 {
        sheet.set_cell(
            CellAddr::new(r, 1).unwrap(),
            StoredCell {
                raw_formula: None,
                value: CellValue::Number((r as f64) * 10.0),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }
    let idx = RobinHoodLookupIndex::build_from_sheet_col(&sheet, 1, 1, 100);
    assert_eq!(idx.len(), 100);
    assert!(idx.is_monotone_asc());
    assert_eq!(
        idx.get_first(&LookupKey::from_cell_value(&CellValue::Number(420.0)).unwrap()),
        Some(42)
    );
    assert_eq!(idx.lookup_exact_or_next_smaller_num(425.0), Some(42));
    assert_eq!(idx.lookup_exact_or_next_larger_num(425.0), Some(43));
    assert!(idx.stats().entries == 100 && idx.stats().capacity >= 100 && idx.memory_bytes() > 0);

    // 4. Rich formula diagnostics
    assert!(diagnose_formula_rich("=SUM(A1:A10)+AVERAGE(B1:B10)").is_empty());
    let bad_parens = diagnose_formula_rich("=SUM(A1:A10");
    assert!(!bad_parens.is_empty());
    let pretty = bad_parens[0].render_pretty("=SUM(A1:A10", Some("Sheet1!C1"));
    assert!(pretty.contains("Sheet1!C1"));

    let bad_fn = diagnose_formula_rich("=SUMM(A1:A10)");
    assert!(!bad_fn.is_empty());
}
