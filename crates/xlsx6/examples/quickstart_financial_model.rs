#![forbid(unsafe_code)]

//! Build a styled financial summary workbook, evaluate formulas, and inspect results.
//!
//! Run with:
//! `cargo run -p xlsx6 --example quickstart_financial_model`

use std::error::Error;

use xlsx6::{CellValue, Formula, Style, WorkbookBuilder};

fn main() -> Result<(), Box<dyn Error>> {
    let header = Style::new().bold().fill("#1F4E79").color("#FFFFFF");
    let total_style = Style::new().bold().fill("#E9EDF4").num_fmt("$#,##0.00");
    let currency = Style::new().num_fmt("$#,##0.00");

    let mut wb = WorkbookBuilder::new("Q4_Summary")
        .header_row(
            "A1",
            &["Region", "Units", "Unit Price", "Revenue"],
            Some(&header),
        )?
        .cell("A2", "APAC")?
        .cell("B2", 420.0)?
        .cell("A3", "EMEA")?
        .cell("B3", 310.0)?
        .cell("A4", "Americas")?
        .cell("B4", 515.0)?
        .build();

    wb.set_styled("Q4_Summary", "C2", 85.5, &currency)?;
    wb.set_styled("Q4_Summary", "D2", Formula("=B2*C2"), &currency)?;
    wb.set_styled("Q4_Summary", "C3", 92.0, &currency)?;
    wb.set_styled("Q4_Summary", "D3", Formula("=B3*C3"), &currency)?;
    wb.set_styled("Q4_Summary", "C4", 79.25, &currency)?;
    wb.set_styled("Q4_Summary", "D4", Formula("=B4*C4"), &currency)?;
    wb.set_styled("Q4_Summary", "A5", "Total", &total_style)?;
    wb.set_styled("Q4_Summary", "B5", Formula("=SUM(B2:B4)"), &total_style)?;
    wb.set_styled("Q4_Summary", "C5", Formula("=AVERAGE(C2:C4)"), &total_style)?;
    wb.set_styled("Q4_Summary", "D5", Formula("=SUM(D2:D4)"), &total_style)?;

    wb.recalculate_all();

    let total_units = wb.get("Q4_Summary", "B5")?;
    let total_revenue = wb.get("Q4_Summary", "D5")?;
    assert_eq!(total_units, CellValue::Number(1245.0));
    if let CellValue::Number(rev) = total_revenue {
        assert!((rev - 105_243.75).abs() < 1e-6);
        println!("Q4_Summary evaluated cleanly: units=1245, revenue=${rev:.2}");
    } else {
        return Err("expected numeric total revenue".into());
    }
    Ok(())
}
