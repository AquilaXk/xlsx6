#![forbid(unsafe_code)]

use std::env;
use std::fs;
use xlsx6_edit::WorkbookEngine;
use xlsx6_grid::{CellAddr, SheetId};

fn main() {
    let out_path = env::args()
        .nth(1)
        .expect("usage: cargo run --example emit_sample -- <output.xlsx>");

    let mut eng = WorkbookEngine::new("Q4_Summary");
    let s0 = SheetId(0);

    let rows = [
        ("A1", "Category"),
        ("B1", "Amount_KRW"),
        ("C1", "Share_Note"),
        ("A2", "Core Engine R&D"),
        ("B2", "4200"),
        ("A3", "Parser & DAG"),
        ("B3", "3150"),
        ("A4", "OOXML Streaming"),
        ("B4", "2850"),
        ("A5", "Oracle QA"),
        ("B5", "1800"),
        ("A7", "Total"),
        ("B7", "=SUM(B2:B5)"),
        ("A8", "Average"),
        ("B8", "=AVERAGE(B2:B5)"),
        ("A9", "Tax_Adjusted"),
        ("B9", "=ROUND(B7*1.1, 2)"),
        ("A10", "Budget_Gate"),
        ("B10", "=IF(B7>=10000, \"APPROVED\", \"REVIEW\")"),
        ("A11", "Peak_Item"),
        ("B11", "=MAX(B2:B5)"),
        ("C2", "=CONCAT(A2, \": \", B2)"),
    ];

    for (coord, val) in rows {
        eng.set_user_input(s0, CellAddr::from_a1(coord).unwrap(), val);
    }

    let bytes = eng.to_xlsx_bytes();
    fs::write(&out_path, bytes).expect("failed to write output xlsx");
    println!("Wrote verified clean-room XLSX to {}", out_path);
}
