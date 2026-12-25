#![forbid(unsafe_code)]

//! Interchange a workbook across OpenDocument `.ods`, CSV (UTF-8 BOM + CP949), and BIFF8 `.xls`.
//!
//! Run with:
//! `cargo run -p xlsx6 --example formats_ods_csv_xls`

use std::error::Error;

use xlsx6::{CellValue, CsvEncoding, Formula, WorkbookBuilder, WorkbookEngine, WorkbookFormatsExt};

fn main() -> Result<(), Box<dyn Error>> {
    let mut wb = WorkbookBuilder::new("Sales")
        .cell("A1", "지역")?
        .cell("B1", "매출")?
        .cell("A2", "서울")?
        .cell("B2", 12_400.5)?
        .cell("A3", "부산")?
        .cell("B3", 8_350.0)?
        .cell("A4", "합계")?
        .cell("B4", Formula("=SUM(B2:B3)"))?
        .build();
    wb.recalculate_all();

    let ods = wb.to_ods_bytes();
    let mut from_ods = WorkbookEngine::from_ods_bytes(&ods)?;
    from_ods.recalculate_all();
    assert_eq!(from_ods.get("Sales", "A2")?, CellValue::Text("서울".into()));

    let csv_cp949 = wb.export_sheet_csv_bytes("Sales", ',', CsvEncoding::Cp949)?;
    let from_csv = WorkbookEngine::from_csv_bytes("Sales", &csv_cp949, ',', None)?;
    assert_eq!(from_csv.get("Sales", "A3")?, CellValue::Text("부산".into()));

    let xls = wb.to_biff8_xls_bytes();
    let mut from_xls = WorkbookEngine::from_biff8_xls_bytes(&xls)?;
    from_xls.recalculate_all();
    assert_eq!(from_xls.get("Sales", "B4")?, CellValue::Number(20_750.5));

    println!(
        "Multi-format roundtrip OK: ODS={}B, CSV(CP949)={}B, BIFF8 XLS={}B",
        ods.len(),
        csv_cp949.len(),
        xls.len()
    );
    Ok(())
}
