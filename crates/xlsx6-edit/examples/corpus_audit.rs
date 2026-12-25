#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use xlsx6_edit::{parse_ole2_streams, WorkbookEngine};
use xlsx6_grid::{CellAddr, CellValue};
use xlsx6_ooxml::{decode_xlsx, OoxmlError};

fn values_match(expected: &CellValue, actual: &CellValue) -> bool {
    match (expected, actual) {
        (CellValue::Number(a), CellValue::Number(b)) => {
            if a.is_nan() && b.is_nan() {
                return true;
            }
            let diff = (a - b).abs();
            let scale = a.abs().max(b.abs()).max(1.0);
            diff <= 1e-9 * scale || diff <= 1e-11
        }
        (CellValue::Text(a), CellValue::Text(b)) => a == b,
        (CellValue::Bool(a), CellValue::Bool(b)) => a == b,
        (CellValue::Blank, CellValue::Blank) => true,
        (CellValue::Blank, CellValue::Number(n)) | (CellValue::Number(n), CellValue::Blank) => {
            n.abs() <= 1e-12
        }
        (CellValue::Error(a), CellValue::Error(b)) => a == b,
        _ => false,
    }
}

fn main() {
    let manifest_path = PathBuf::from("tests/fixtures/external/MANIFEST.sha256.tsv");
    let content = fs::read_to_string(&manifest_path)
        .expect("run from repo root with tests/fixtures/external/MANIFEST.sha256.tsv");

    let mut total_files = 0usize;
    let mut xlsx_decoded = 0usize;
    let mut ole2_classified = 0usize;
    let mut xls_parsed = 0usize;
    let mut decode_errors: Vec<(String, String)> = Vec::new();
    let mut roundtrip_ok = 0usize;
    let mut roundtrip_fail: Vec<(String, String)> = Vec::new();

    let mut total_formulas = 0usize;
    let mut matched_formulas = 0usize;
    let mut name_errors = 0usize;
    let mut mismatches_by_file: BTreeMap<String, usize> = BTreeMap::new();
    let mut sample_mismatches: Vec<String> = Vec::new();

    for line in content.lines().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 6 {
            continue;
        }
        let rel = cols[0];
        let path = PathBuf::from("tests/fixtures/external").join(rel);
        let bytes = fs::read(&path).expect("fixture file must exist");
        total_files += 1;

        if rel.ends_with(".xls") {
            if parse_ole2_streams(&bytes).is_ok() {
                xls_parsed += 1;
            } else {
                decode_errors.push((rel.to_string(), "OLE2 parse failed".to_string()));
            }
            continue;
        }

        match decode_xlsx(&bytes) {
            Ok(pkg) => {
                xlsx_decoded += 1;
                match WorkbookEngine::from_xlsx_bytes(&bytes) {
                    Ok(mut eng) => {
                        eng.recalculate_all();
                        for (si, sheet) in pkg.sheets.iter().enumerate() {
                            let Some(ext) = sheet.extent() else {
                                continue;
                            };
                            for (addr, cell) in sheet.iter_populated_in_rect(
                                ext.min_row,
                                ext.min_col,
                                ext.max_row,
                                ext.max_col,
                            ) {
                                let (row, col) = (addr.row, addr.col);
                                if cell.raw_formula.is_none() {
                                    continue;
                                }
                                // Skip blank cached values when formula wasn't cached in upstream fixture
                                if matches!(cell.value, CellValue::Blank)
                                    && !cols[5].contains("calc_tests")
                                {
                                    continue;
                                }
                                total_formulas += 1;
                                let actual = eng
                                    .get(si, CellAddr { row, col })
                                    .unwrap_or(CellValue::Blank);
                                if values_match(&cell.value, &actual) {
                                    matched_formulas += 1;
                                } else {
                                    if matches!(
                                        actual,
                                        CellValue::Error(xlsx6_grid::CalcError::Name)
                                    ) {
                                        name_errors += 1;
                                    }
                                    *mismatches_by_file.entry(rel.to_string()).or_insert(0) += 1;
                                    if sample_mismatches.len() < 30 {
                                        sample_mismatches.push(format!(
                                            "{} [{}!R{}C{}] formula={:?} expected={:?} actual={:?}",
                                            rel,
                                            sheet.name,
                                            row,
                                            col,
                                            cell.raw_formula,
                                            cell.value,
                                            actual
                                        ));
                                    }
                                }
                            }
                        }

                        // Roundtrip save & reload
                        let rt_bytes = eng.to_xlsx_bytes();
                        match decode_xlsx(&rt_bytes) {
                            Ok(rt_pkg) if rt_pkg.sheets.len() == pkg.sheets.len() => {
                                roundtrip_ok += 1;
                            }
                            Ok(_) => {
                                roundtrip_fail
                                    .push((rel.to_string(), "sheet count mismatch".to_string()));
                            }
                            Err(e) => {
                                roundtrip_fail.push((rel.to_string(), format!("{:?}", e)));
                            }
                        }
                    }
                    Err(e) => {
                        decode_errors.push((rel.to_string(), format!("engine load: {:?}", e)));
                    }
                }
            }
            Err(OoxmlError::EncryptedOle2Container | OoxmlError::LegacyBiffXlsContainer) => {
                ole2_classified += 1;
            }
            Err(e) => {
                decode_errors.push((rel.to_string(), format!("{:?}", e)));
            }
        }
    }

    let pct = if total_formulas > 0 {
        (matched_formulas as f64 / total_formulas as f64) * 100.0
    } else {
        100.0
    };
    println!("=== EXTERNAL CORPUS AUDIT ===");
    println!("Total external fixtures: {}", total_files);
    println!("  .xlsx/.xlsm decoded:   {}", xlsx_decoded);
    println!("  OLE2 encrypted class.: {}", ole2_classified);
    println!("  .xls OLE2 parsed:      {}", xls_parsed);
    println!("  Decode errors:         {}", decode_errors.len());
    println!("  OOXML roundtrip OK:    {}/{}", roundtrip_ok, xlsx_decoded);
    println!(
        "  Formulas matched:      {}/{} ({:.2}%), #NAME?={}",
        matched_formulas, total_formulas, pct, name_errors
    );
    if !decode_errors.is_empty() {
        println!("Decode error samples:");
        for (f, e) in decode_errors.iter().take(15) {
            println!("  - {}: {}", f, e);
        }
    }
    if !roundtrip_fail.is_empty() {
        println!("Roundtrip failures:");
        for (f, e) in roundtrip_fail.iter().take(10) {
            println!("  - {}: {}", f, e);
        }
    }
    if !mismatches_by_file.is_empty() {
        println!(
            "Files with formula mismatches ({}):",
            mismatches_by_file.len()
        );
        for (f, c) in mismatches_by_file.iter().take(20) {
            println!("  - {}: {}", f, c);
        }
        println!("Sample mismatches:");
        for s in &sample_mismatches {
            println!("  * {}", s);
        }
    }
}
