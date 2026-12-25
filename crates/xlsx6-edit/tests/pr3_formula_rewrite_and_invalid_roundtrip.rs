#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::nonminimal_bool,
    clippy::field_reassign_with_default,
    clippy::needless_range_loop,
    clippy::manual_clamp,
    clippy::absurd_extreme_comparisons
)]

use xlsx6_edit::{Formula, WorkbookEngine};
use xlsx6_formula::FormulaParseStatus;
use xlsx6_grid::{CalcError, CellValue, GridLocaleId};

#[test]
fn workbook_preserves_invalid_raw_formulas_across_undo_redo_and_xlsx_roundtrip() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "A1", 100.0).unwrap();
    wb.set("Ledger", "A2", Formula("=SUM(A1:A5")).unwrap();
    wb.set("Ledger", "A3", Formula("=A1+*2")).unwrap();

    assert_eq!(
        wb.raw_formula("Ledger", "A2").unwrap().as_deref(),
        Some("=SUM(A1:A5")
    );
    assert_eq!(
        wb.raw_formula("Ledger", "A3").unwrap().as_deref(),
        Some("=A1+*2")
    );
    assert!(matches!(
        wb.get("Ledger", "A2").unwrap(),
        CellValue::Error(_)
    ));
    assert!(matches!(
        wb.formula_parse_status("Ledger", "A2").unwrap(),
        Some(FormulaParseStatus::InvalidRaw { .. })
    ));

    let bytes = wb.to_xlsx_bytes();
    let wb2 = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_eq!(
        wb2.raw_formula("Ledger", "A2").unwrap().as_deref(),
        Some("=SUM(A1:A5")
    );
    assert_eq!(
        wb2.raw_formula("Ledger", "A3").unwrap().as_deref(),
        Some("=A1+*2")
    );

    assert!(wb.undo());
    assert_eq!(wb.get("Ledger", "A3").unwrap(), CellValue::Blank);
    assert!(wb.redo());
    assert_eq!(
        wb.raw_formula("Ledger", "A3").unwrap().as_deref(),
        Some("=A1+*2")
    );
}

#[test]
fn workbook_localized_and_r1c1_formula_entry_and_projection() {
    let mut wb = WorkbookEngine::new("Calc");
    wb.set("Calc", "A1", 10.5).unwrap();
    wb.set("Calc", "A2", 20.25).unwrap();
    wb.set_localized_formula("Calc", "B2", "=SUMME(A1:A2;4,25)", GridLocaleId::DeDe)
        .unwrap();

    assert_eq!(wb.get("Calc", "B2").unwrap(), CellValue::Number(35.0));
    assert_eq!(
        wb.formula_text_canonical_a1("Calc", "B2")
            .unwrap()
            .as_deref(),
        Some("=SUM(A1:A2,4.25)")
    );
    assert_eq!(
        wb.formula_text_localized("Calc", "B2", GridLocaleId::FrFr)
            .unwrap()
            .as_deref(),
        Some("=SOMME(A1:A2;4,25)")
    );
    assert_eq!(
        wb.formula_text_r1c1("Calc", "B2").unwrap().as_deref(),
        Some("=SUM(R[-1]C[-1]:RC[-1],4.25)")
    );

    wb.set_r1c1_formula("Calc", "C2", "=RC[-1]*2").unwrap();
    assert_eq!(wb.get("Calc", "C2").unwrap(), CellValue::Number(70.0));
    assert_eq!(
        wb.formula_text_canonical_a1("Calc", "C2")
            .unwrap()
            .as_deref(),
        Some("=B2*2")
    );
    let _ = CalcError::Value;
}
