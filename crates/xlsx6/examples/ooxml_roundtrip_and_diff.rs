#![forbid(unsafe_code)]

//! Serialize a workbook to OOXML `.xlsx`, reload it, and run structural diff verification.
//!
//! Run with:
//! `cargo run -p xlsx6 --example ooxml_roundtrip_and_diff`

use std::error::Error;

use xlsx6::{compare_xlsx_bytes, DiffOptions, Formula, WorkbookBuilder, WorkbookEngine};

fn main() -> Result<(), Box<dyn Error>> {
    let mut wb = WorkbookBuilder::new("Ledger")
        .cell("A1", "Quarter")?
        .cell("B1", "Amount")?
        .cell("A2", "Q1")?
        .cell("B2", 12_500.0)?
        .cell("A3", "Q2")?
        .cell("B3", 18_750.0)?
        .cell("A4", "Total")?
        .cell("B4", Formula("=SUM(B2:B3)"))?
        .build();
    wb.recalculate_all();

    let bytes_a = wb.to_xlsx_bytes();
    let mut reloaded = WorkbookEngine::from_xlsx_bytes(&bytes_a)?;
    reloaded.recalculate_all();
    let bytes_b = reloaded.to_xlsx_bytes();

    let clean_report = compare_xlsx_bytes(&bytes_a, &bytes_b, &DiffOptions::default())?;
    assert!(
        clean_report.mismatches.is_empty(),
        "expected zero roundtrip mismatches"
    );

    reloaded.set("Ledger", "B3", 20_000.0)?;
    reloaded.recalculate_all();
    let bytes_mutated = reloaded.to_xlsx_bytes();
    let diff_report = compare_xlsx_bytes(&bytes_a, &bytes_mutated, &DiffOptions::default())?;
    assert!(
        !diff_report.mismatches.is_empty(),
        "expected structural diff on mutation"
    );

    println!(
        "OOXML roundtrip OK ({} bytes, 0 mismatches); mutation caught {} structural mismatch(es)",
        bytes_a.len(),
        diff_report.mismatches.len()
    );
    Ok(())
}
