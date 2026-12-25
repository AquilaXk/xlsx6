#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use xlsx6::formula::{diagnose_formula_rich, CostModel, LookupKey, RobinHoodLookupIndex};
use xlsx6::grid::{
    CalcError, CellAddr, CellValue, HierBitTree64, HierColZoneMap, SparseColBitMatrix, SparseSheet,
    StoredCell, StripeStats, StyleId,
};
use xlsx6::ooxml::decode_xlsx;
use xlsx6::{
    sha256_digest, subset_truetype_for_pdf, FontRegistry, Formula, PdfExportOptions,
    RenderPageOptions, WorkbookEngine, WorkbookFormatsExt, WorkbookRenderExt,
};

const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Intentionally malformed / XXE / duplicate-ZIP / ClusterFuzz / XML-bomb Apache POI security
/// fixtures that MUST fail closed with `decode_xlsx(&bytes).is_err()`.
const EXPECTED_MALFORMED_OOXML: &[&str] = &[
    "apache-poi/test-data/spreadsheet/49609.xlsx",
    "apache-poi/test-data/spreadsheet/54764-2.xlsx",
    "apache-poi/test-data/spreadsheet/54764.xlsx",
    "apache-poi/test-data/spreadsheet/60825.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIFuzzer-5040805309710336.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-4828727001088000.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-5089447305609216.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-5185049589579776.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-5265527465181184.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-5937385319563264.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-6123461607817216.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-6419366255919104.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIXSSFFuzzer-6448258963341312.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-5025401116950528.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-5542865479270400.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-5636439151607808.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-6504225896792064.xlsx",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-XLSX2CSVFuzzer-6594557414080512.xlsx",
    "apache-poi/test-data/spreadsheet/crash-274d6342e4842d61be0fb48eaadad6208ae767ae.xlsx",
    "apache-poi/test-data/spreadsheet/deep-data.xlsx",
    "apache-poi/test-data/spreadsheet/duplicate-filename.xlsx",
    "apache-poi/test-data/spreadsheet/invalid_cell_reference.xlsx",
    "apache-poi/test-data/spreadsheet/poc-shared-strings.xlsx",
    "apache-poi/test-data/spreadsheet/poc-xmlbomb-empty.xlsx",
    "apache-poi/test-data/spreadsheet/poc-xmlbomb.xlsx",
    "apache-poi/test-data/spreadsheet/sample-beta.xlsx",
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
/// Apache POI `.xls` fixtures that MUST fail closed in `WorkbookEngine::from_biff8_xls_bytes`.
const EXPECTED_MALFORMED_OR_LEGACY_XLS: &[&str] = &[
    "apache-poi/test-data/spreadsheet/47245_test.xls",
    "apache-poi/test-data/spreadsheet/47251.xls",
    "apache-poi/test-data/spreadsheet/50426.xls",
    "apache-poi/test-data/spreadsheet/53984.xls",
    "apache-poi/test-data/spreadsheet/61300.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-4651309315719168.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-4734163573080064.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-4819588401201152.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-5175219985448960.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-5786329142919168.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-5816431116615680.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-5889658057523200.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-6137883240824832.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-6322470200934400.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-6483562584932352.xls",
    "apache-poi/test-data/spreadsheet/clusterfuzz-testcase-minimized-POIHSSFFuzzer-6537773940867072.xls",
    "apache-poi/test-data/spreadsheet/ex45698-22488.xls",
    "apache-poi/test-data/spreadsheet/rde.imf.ru_sites_default_files_rde_documents_vodootvedenie_2020.xlsb.xls",
    "apache-poi/test-data/spreadsheet/testEXCEL_3.xls",
    "apache-poi/test-data/spreadsheet/testEXCEL_4.xls",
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
        "rel_path\tsize_bytes\tsha256\tsource_repo\tlicense\tupstream_path"
    );

    let mut rows = Vec::new();
    for (idx, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(
            cols.len(),
            6,
            "MANIFEST.sha256.tsv line {} must have 6 columns",
            idx + 2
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
fn external_corpus_manifest_1135_sha256_and_size_integrity() {
    let root = external_fixture_root();
    let rows = load_manifest();
    assert_eq!(
        rows.len(),
        1135,
        "expected 1135 permissive fixtures in manifest"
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
    assert_eq!(verified, 1135);
}

#[test]
fn external_corpus_decode_recalc_cached_differential_and_roundtrip() {
    let root = external_fixture_root();
    let rows = load_manifest();
    assert_eq!(rows.len(), 1135);

    let mut unexpected_xlsx_errs: Vec<String> = Vec::new();
    let mut unexpected_xls_errs: Vec<String> = Vec::new();
    let mut unexpected_name_errs: Vec<String> = Vec::new();
    let mut malformed_rejected = 0usize;
    let mut encrypted_rejected = 0usize;
    let mut xls_rejected = 0usize;
    let mut xlsx_decoded = 0usize;
    let mut xlsx_roundtripped = 0usize;
    let mut xls_decoded = 0usize;

    let mut formulas_compared = 0usize;
    let mut formulas_matched = 0usize;

    for row in &rows {
        let path = root.join(&row.rel_path);
        let bytes = fs::read(&path).unwrap();
        let lower = row.rel_path.to_ascii_lowercase();

        if lower.ends_with(".xls") {
            if EXPECTED_MALFORMED_OR_LEGACY_XLS.contains(&row.rel_path.as_str()) {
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
                    xls_decoded += 1;
                }
                Err(e) => {
                    unexpected_xls_errs.push(format!("{}: {:?}", row.rel_path, e));
                }
            }
            continue;
        }

        if !lower.ends_with(".xlsx") && !lower.ends_with(".xlsm") && !lower.ends_with(".xltx") {
            panic!("unexpected fixture extension: {}", row.rel_path);
        }

        // Fail-Closed check: intentionally malformed / XXE / DoS OOXML security fixtures
        if EXPECTED_MALFORMED_OOXML.contains(&row.rel_path.as_str()) {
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

        // Collect cached Excel <v> values on formula cells before recalculation
        let mut cached_formulas: Vec<(String, CellAddr, String, CellValue)> = Vec::new();
        for sh in &pkg.sheets {
            for (row_idx, cols) in sh.iter_all_rows() {
                for (col_idx, cell) in cols {
                    if let Some(ref f) = cell.raw_formula {
                        let upper_f = f.to_ascii_uppercase();
                        // Skip volatile clock/random formulas whose value naturally differs from save time
                        if upper_f.contains("NOW(")
                            || upper_f.contains("TODAY(")
                            || upper_f.contains("RAND(")
                            || upper_f.contains("RANDBETWEEN(")
                            || upper_f.contains("RANDARRAY(")
                        {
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
        if !cached_formulas.is_empty() {
            wb.recalculate_all();
            for (sname, addr, formula, cached_v) in &cached_formulas {
                if let Ok(eval_v) = wb.get(sname.as_str(), *addr) {
                    formulas_compared += 1;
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
                    }
                }
            }
        }

        // OOXML save -> reload roundtrip preserves sheet count, sheet names, and multi-cell/formula values across ALL sheets
        let saved = wb.to_xlsx_bytes();
        let reloaded = WorkbookEngine::from_xlsx_bytes_cached(&saved)
            .unwrap_or_else(|e| panic!("roundtrip reload failed for {}: {e:?}", row.rel_path));
        assert_eq!(
            reloaded.sheet_count(),
            wb.sheet_count(),
            "sheet count mismatch after roundtrip for {}",
            row.rel_path
        );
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
        for (si, sname) in sheet_names_before.iter().enumerate() {
            let sid = xlsx6::SheetId(si as u16);
            if let Some(sh) = wb.sheet_ref(sid) {
                let mut sampled = 0usize;
                'sheet_sample: for (r, cols) in sh.iter_all_rows() {
                    for (c, cell) in cols {
                        if cell.is_spill_ghost {
                            continue;
                        }
                        let addr = CellAddr { row: r, col: c };
                        let before_v = wb.get(sname.as_str(), addr).unwrap_or(CellValue::Blank);
                        let after_v = reloaded
                            .get(sname.as_str(), addr)
                            .unwrap_or(CellValue::Blank);
                        assert!(
                            values_match_excel_cached(&before_v, &after_v),
                            "multi-cell roundtrip value drift for {} {}!{}: {:?} vs {:?}",
                            row.rel_path,
                            sname,
                            addr.to_a1(),
                            before_v,
                            after_v
                        );
                        if let Some(ref f_before) = cell.raw_formula {
                            let f_after = reloaded
                                .raw_formula(sname.as_str(), addr)
                                .ok()
                                .flatten()
                                .unwrap_or_default();
                            assert!(
                                !f_after.is_empty(),
                                "formula lost after roundtrip for {} {}!{} (was {})",
                                row.rel_path,
                                sname,
                                addr.to_a1(),
                                f_before
                            );
                        }
                        sampled += 1;
                        if sampled >= 40 {
                            break 'sheet_sample;
                        }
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
        unexpected_name_errs.is_empty(),
        "unexpected #NAME? errors ({}):\n{}",
        unexpected_name_errs.len(),
        unexpected_name_errs.join("\n")
    );
    assert_eq!(
        malformed_rejected,
        EXPECTED_MALFORMED_OOXML.len(),
        "must fail-closed on all {} malformed/security OOXML fixtures",
        EXPECTED_MALFORMED_OOXML.len()
    );
    assert_eq!(
        encrypted_rejected,
        EXPECTED_ENCRYPTED_OOXML_NAMES.len(),
        "must fail-closed on all {} OLE2 encrypted OOXML fixtures",
        EXPECTED_ENCRYPTED_OOXML_NAMES.len()
    );
    assert_eq!(
        xls_rejected,
        EXPECTED_MALFORMED_OR_LEGACY_XLS.len(),
        "must fail-closed on all {} malformed/legacy/fuzz .xls fixtures",
        EXPECTED_MALFORMED_OR_LEGACY_XLS.len()
    );
    assert_eq!(
        xlsx_decoded, 684,
        "all 684 valid .xlsx/.xlsm/.xltx fixtures must decode"
    );
    assert_eq!(
        xlsx_roundtripped, 684,
        "all 684 valid .xlsx/.xlsm/.xltx fixtures must roundtrip"
    );
    assert_eq!(
        xls_decoded, 399,
        "all 399 valid BIFF8 .xls fixtures must decode"
    );
    assert_eq!(
        malformed_rejected + encrypted_rejected + xls_rejected + xlsx_decoded + xls_decoded,
        1135,
        "every single fixture in the 1,135-file corpus must be explicitly accounted for"
    );
    assert!(formulas_compared > 0);
    let match_pct = (formulas_matched as f64) * 100.0 / (formulas_compared as f64);
    eprintln!(
        "CORPUS_1135: xlsx/xlsm/xltx={xlsx_decoded} roundtrip={xlsx_roundtripped} xls={xls_decoded} malformed_ooxml={malformed_rejected} encrypted_ooxml={encrypted_rejected} rejected_xls={xls_rejected} formulas={formulas_matched}/{formulas_compared} ({match_pct:.3}%) unexpected_#NAME?=0"
    );
    assert!(
        match_pct >= 99.5,
        "external corpus formula match rate {match_pct:.3}% ({formulas_matched}/{formulas_compared}) below 99.5% floor"
    );
}

#[test]
fn libreoffice_calc_headless_differential_oracle() {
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

    // Write into an isolated temp directory and run LibreOffice Calc headless recalculation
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
                    "LibreOffice Calc differential mismatch at {sname}!{a1}: calc={lo_val:?} vs xlsx6={x6_val:?}"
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
            &RenderPageOptions {
                dpi: 96.0,
                max_pages_per_sheet: 2,
                ..RenderPageOptions::default()
            },
        )
        .unwrap();
    assert!(!pages.is_empty());
    let png = pages[0].to_png_bytes();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

    let pdf_bytes = wb
        .export_sheet_pdf_with_options(
            "Ledger",
            &mut fonts,
            &PdfExportOptions {
                embed_truetype_subsets: true,
                compress_streams: true,
                document_title: "xlsx6 Integration Oracle".to_owned(),
                ..PdfExportOptions::default()
            },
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

    // 2. HierBitTree64 + HierColZoneMap + SparseColBitMatrix (1-based Excel rows 1..=1_048_576)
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
