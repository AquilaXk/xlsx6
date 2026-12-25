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

use xlsx6_edit::borders::{border_weight_rank, resolve_shared_border_edge, BorderPreset, CellSide};
use xlsx6_edit::{CellInput, CellNote, DataValidationRule, Formula, StylePatch, WorkbookEngine};
use xlsx6_grid::{
    all_builtin_named_cell_styles, AutoFilterSpec, BorderEdge, BorderKind, CalcError, CellAddr,
    CellIsOperator, CellRect, CellValue, CfRule, CfRuleKind, ColorSpec, ConditionalFormattingBlock,
    DiscreteFilters, DxfSpec, FillSpec, FilterColumnPredicate, FilterColumnSpec, HAlign,
    HyperlinkSpec, SheetId, SheetVisibility, Sqref, Style, VAlign,
};

fn addr(a1: &str) -> CellAddr {
    CellAddr::from_a1(a1).unwrap()
}

fn rect(spec: &str) -> CellRect {
    CellRect::from_a1_range(spec).unwrap()
}

fn assert_num(wb: &WorkbookEngine, sheet: &str, a1: &str, expected: f64) {
    match wb.get(sheet, a1).unwrap() {
        CellValue::Number(v) => {
            assert!(
                (v - expected).abs() < 1e-9,
                "at {}!{}: expected {}, got {}",
                sheet,
                a1,
                expected,
                v
            );
        }
        other => panic!(
            "at {}!{}: expected Number({}), got {:?}",
            sheet, a1, expected, other
        ),
    }
}

#[test]
fn insert_rows_above_sum_range_shifts_entire_window() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "B2", 10.0).unwrap();
    wb.set("Ledger", "B3", 20.0).unwrap();
    wb.set("Ledger", "B4", 30.0).unwrap();
    wb.set("Ledger", "B5", 40.0).unwrap();
    wb.set("Ledger", "B6", Formula("=SUM(B2:B5)")).unwrap();
    let digest_before = wb.workbook_canonical_digest_fnv1a();
    assert_num(&wb, "Ledger", "B6", 100.0);

    wb.insert_rows("Ledger", 2, 3).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Ledger", "B9")
            .unwrap()
            .as_deref(),
        Some("=SUM(B5:B8)")
    );
    assert_num(&wb, "Ledger", "B9", 100.0);
    assert_num(&wb, "Ledger", "B5", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest_before);
    assert_num(&wb, "Ledger", "B6", 100.0);
    assert!(wb.redo());
    assert_num(&wb, "Ledger", "B9", 100.0);
}

#[test]
fn insert_rows_at_top_edge_of_sum_range_shifts_start() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "B2", 10.0).unwrap();
    wb.set("Ledger", "B3", 20.0).unwrap();
    wb.set("Ledger", "B4", 30.0).unwrap();
    wb.set("Ledger", "B5", 40.0).unwrap();
    wb.set("Ledger", "B6", Formula("=SUM(B2:B5)")).unwrap();
    let digest_before = wb.workbook_canonical_digest_fnv1a();
    assert_num(&wb, "Ledger", "B6", 100.0);

    wb.insert_rows("Ledger", 2, 1).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Ledger", "B7")
            .unwrap()
            .as_deref(),
        Some("=SUM(B3:B6)")
    );
    assert_num(&wb, "Ledger", "B7", 100.0);
    assert_num(&wb, "Ledger", "B3", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest_before);
    assert_num(&wb, "Ledger", "B6", 100.0);
    assert!(wb.redo());
    assert_num(&wb, "Ledger", "B7", 100.0);
}

#[test]
fn insert_rows_strictly_inside_sum_range_expands_span() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "B2", 10.0).unwrap();
    wb.set("Ledger", "B3", 20.0).unwrap();
    wb.set("Ledger", "B4", 30.0).unwrap();
    wb.set("Ledger", "B5", 40.0).unwrap();
    wb.set("Ledger", "B6", Formula("=SUM(B2:B5)")).unwrap();
    let digest_before = wb.workbook_canonical_digest_fnv1a();
    assert_num(&wb, "Ledger", "B6", 100.0);

    wb.insert_rows("Ledger", 4, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Ledger", "B8")
            .unwrap()
            .as_deref(),
        Some("=SUM(B2:B7)")
    );
    assert_num(&wb, "Ledger", "B8", 100.0);
    assert_num(&wb, "Ledger", "B2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest_before);
    assert_num(&wb, "Ledger", "B6", 100.0);
    assert!(wb.redo());
    assert_num(&wb, "Ledger", "B8", 100.0);
}

#[test]
fn insert_rows_at_bottom_row_of_sum_range_expands_span() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "B2", 10.0).unwrap();
    wb.set("Ledger", "B3", 20.0).unwrap();
    wb.set("Ledger", "B4", 30.0).unwrap();
    wb.set("Ledger", "B5", 40.0).unwrap();
    wb.set("Ledger", "B6", Formula("=SUM(B2:B5)")).unwrap();
    let digest_before = wb.workbook_canonical_digest_fnv1a();
    assert_num(&wb, "Ledger", "B6", 100.0);

    wb.insert_rows("Ledger", 5, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Ledger", "B8")
            .unwrap()
            .as_deref(),
        Some("=SUM(B2:B7)")
    );
    assert_num(&wb, "Ledger", "B8", 100.0);
    assert_num(&wb, "Ledger", "B2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest_before);
    assert_num(&wb, "Ledger", "B6", 100.0);
    assert!(wb.redo());
    assert_num(&wb, "Ledger", "B8", 100.0);
}

#[test]
fn insert_rows_below_sum_range_leaves_formula_unchanged() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "B2", 10.0).unwrap();
    wb.set("Ledger", "B3", 20.0).unwrap();
    wb.set("Ledger", "B4", 30.0).unwrap();
    wb.set("Ledger", "B5", 40.0).unwrap();
    wb.set("Ledger", "B6", Formula("=SUM(B2:B5)")).unwrap();
    let digest_before = wb.workbook_canonical_digest_fnv1a();
    assert_num(&wb, "Ledger", "B6", 100.0);

    wb.insert_rows("Ledger", 6, 4).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Ledger", "B10")
            .unwrap()
            .as_deref(),
        Some("=SUM(B2:B5)")
    );
    assert_num(&wb, "Ledger", "B10", 100.0);
    assert_num(&wb, "Ledger", "B2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest_before);
    assert_num(&wb, "Ledger", "B6", 100.0);
    assert!(wb.redo());
    assert_num(&wb, "Ledger", "B10", 100.0);
}

#[test]
fn insert_rows_at_row_one_shifts_header_and_body_formulas() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "B2", 10.0).unwrap();
    wb.set("Ledger", "B3", 20.0).unwrap();
    wb.set("Ledger", "B4", 30.0).unwrap();
    wb.set("Ledger", "B5", 40.0).unwrap();
    wb.set("Ledger", "B6", Formula("=SUM(B2:B5)")).unwrap();
    let digest_before = wb.workbook_canonical_digest_fnv1a();
    assert_num(&wb, "Ledger", "B6", 100.0);

    wb.insert_rows("Ledger", 1, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Ledger", "B8")
            .unwrap()
            .as_deref(),
        Some("=SUM(B4:B7)")
    );
    assert_num(&wb, "Ledger", "B8", 100.0);
    assert_num(&wb, "Ledger", "B4", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest_before);
    assert_num(&wb, "Ledger", "B6", 100.0);
    assert!(wb.redo());
    assert_num(&wb, "Ledger", "B8", 100.0);
}

#[test]
fn insert_rows_large_block_64_shifts_across_bitboard_stripe() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "B2", 10.0).unwrap();
    wb.set("Ledger", "B3", 20.0).unwrap();
    wb.set("Ledger", "B4", 30.0).unwrap();
    wb.set("Ledger", "B5", 40.0).unwrap();
    wb.set("Ledger", "B6", Formula("=SUM(B2:B5)")).unwrap();
    let digest_before = wb.workbook_canonical_digest_fnv1a();
    assert_num(&wb, "Ledger", "B6", 100.0);

    wb.insert_rows("Ledger", 2, 64).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Ledger", "B70")
            .unwrap()
            .as_deref(),
        Some("=SUM(B66:B69)")
    );
    assert_num(&wb, "Ledger", "B70", 100.0);
    assert_num(&wb, "Ledger", "B66", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest_before);
    assert_num(&wb, "Ledger", "B6", 100.0);
    assert!(wb.redo());
    assert_num(&wb, "Ledger", "B70", 100.0);
}

#[test]
fn insert_rows_rewrites_cross_sheet_relative_mixed_and_absolute_anchors() {
    let mut wb = WorkbookEngine::new("Source");
    wb.add_sheet("Report");
    wb.set("Source", "C3", 125.0).unwrap();
    wb.set("Source", "C4", 275.0).unwrap();
    wb.set("Report", "A1", Formula("=Source!C3")).unwrap();
    wb.set("Report", "A2", Formula("=Source!$C$3")).unwrap();
    wb.set("Report", "A3", Formula("=Source!C$3")).unwrap();
    wb.set("Report", "A4", Formula("=Source!$C3")).unwrap();
    wb.set("Report", "A5", Formula("=SUM(Source!C3:C4)"))
        .unwrap();
    assert_num(&wb, "Report", "A5", 400.0);

    wb.insert_rows("Source", 2, 4).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Report", "A1")
            .unwrap()
            .as_deref(),
        Some("=Source!C7")
    );
    assert_eq!(
        wb.formula_text_canonical_a1("Report", "A2")
            .unwrap()
            .as_deref(),
        Some("=Source!$C$7")
    );
    assert_eq!(
        wb.formula_text_canonical_a1("Report", "A3")
            .unwrap()
            .as_deref(),
        Some("=Source!C$7")
    );
    assert_eq!(
        wb.formula_text_canonical_a1("Report", "A4")
            .unwrap()
            .as_deref(),
        Some("=Source!$C7")
    );
    assert_eq!(
        wb.formula_text_canonical_a1("Report", "A5")
            .unwrap()
            .as_deref(),
        Some("=SUM(Source!C7:C8)")
    );
    for cell in ["A1", "A2", "A3", "A4"] {
        assert_num(&wb, "Report", cell, 125.0);
    }
    assert_num(&wb, "Report", "A5", 400.0);
}

#[test]
fn insert_rows_shifts_64_row_hidden_bitboards_and_row_heights_across_stripes() {
    let mut wb = WorkbookEngine::new("Stripes");
    let sid = wb.sheet_id("Stripes").unwrap();
    for r in [62u32, 64, 65, 127, 128, 129] {
        wb.set("Stripes", (r, 1u16), r as f64).unwrap();
        wb.set_row_hidden("Stripes", r, true).unwrap();
        wb.set_row_height(sid, r, 28.5);
    }
    wb.set("Stripes", "B1", Formula("=SUBTOTAL(109,A60:A140)"))
        .unwrap();
    assert_num(&wb, "Stripes", "B1", 0.0);

    wb.insert_rows("Stripes", 63, 5).unwrap();
    assert!(wb.is_row_hidden("Stripes", 62).unwrap());
    for inserted in 63u32..68 {
        assert!(!wb.is_row_hidden("Stripes", inserted).unwrap());
    }
    for shifted in [69u32, 70, 132, 133, 134] {
        assert!(wb.is_row_hidden("Stripes", shifted).unwrap());
    }
    assert_num(&wb, "Stripes", "B1", 0.0);
    wb.set_row_hidden("Stripes", 69, false).unwrap();
    assert_num(&wb, "Stripes", "B1", 64.0);
}

#[test]
fn insert_rows_displaces_merges_notes_validations_and_hyperlinks() {
    let mut wb = WorkbookEngine::new("Meta");
    let sid = wb.sheet_id("Meta").unwrap();
    let base_style = Style::default();
    wb.merge_and_style_rect(
        sid,
        rect("B4:D6"),
        CellInput::Value(CellValue::Text("Banner".to_owned())),
        &base_style,
    )
    .unwrap();
    wb.set_cell_note("Meta", "C8", CellNote::plain("Reviewer", "Check margin"))
        .unwrap();
    wb.add_data_validation(
        "Meta",
        DataValidationRule::list(Sqref::from_sqref_str("E8:E10").unwrap(), "Low,Med,High"),
    )
    .unwrap();
    wb.set_hyperlink(
        "Meta",
        HyperlinkSpec::external(rect("F8:F8"), "https://example.org/spec"),
        true,
    )
    .unwrap();

    wb.insert_rows("Meta", 5, 2).unwrap();
    assert!(wb.cell_note("Meta", "C8").unwrap().is_none());
    let shifted_note = wb.cell_note("Meta", "C10").unwrap().unwrap();
    assert_eq!(shifted_note.author, "Reviewer");
    assert_eq!(shifted_note.text, "Check margin");

    let items = wb
        .resolve_validation_dropdown_items("Meta", "E11")
        .unwrap()
        .unwrap();
    assert_eq!(items, vec!["Low", "Med", "High"]);
    assert!(wb.hyperlink_at("Meta", "F8").unwrap().is_none());
    assert!(wb.hyperlink_at("Meta", "F10").unwrap().is_some());

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_eq!(
        rt.get("Meta", "B4").unwrap(),
        CellValue::Text("Banner".to_owned())
    );
}

#[test]
fn delete_rows_partial_overlap_shrinks_sum_range_and_recalculates() {
    let mut wb = WorkbookEngine::new("Shrink");
    for r in 2u32..=7 {
        wb.set("Shrink", (r, 2u16), (r * 10) as f64).unwrap();
    }
    wb.set("Shrink", "B9", Formula("=SUM(B2:B7)")).unwrap();
    assert_num(&wb, "Shrink", "B9", 270.0);

    let before = wb.workbook_canonical_digest_fnv1a();
    wb.delete_rows("Shrink", 4, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Shrink", "B7")
            .unwrap()
            .as_deref(),
        Some("=SUM(B2:B5)")
    );
    assert_num(&wb, "Shrink", "B7", 180.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
    assert_num(&wb, "Shrink", "B9", 270.0);
}

#[test]
fn delete_rows_top_and_bottom_boundary_trim_keeps_surviving_slice() {
    let mut wb = WorkbookEngine::new("TrimBounds");
    for r in 3u32..=8 {
        wb.set("TrimBounds", (r, 1u16), (r as f64) * 5.0).unwrap();
    }
    wb.set("TrimBounds", "C1", Formula("=SUM(A3:A8)")).unwrap();
    assert_num(&wb, "TrimBounds", "C1", 165.0);

    wb.delete_rows("TrimBounds", 2, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("TrimBounds", "C1")
            .unwrap()
            .as_deref(),
        Some("=SUM(A2:A6)")
    );
    assert_num(&wb, "TrimBounds", "C1", 150.0);

    wb.delete_rows("TrimBounds", 6, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("TrimBounds", "C1")
            .unwrap()
            .as_deref(),
        Some("=SUM(A2:A5)")
    );
    assert_num(&wb, "TrimBounds", "C1", 110.0);
}

#[test]
fn delete_rows_entire_target_cell_and_full_span_produce_ref_error() {
    let mut wb = WorkbookEngine::new("Collapse");
    wb.set("Collapse", "C4", 88.0).unwrap();
    wb.set("Collapse", "C5", 12.0).unwrap();
    wb.set("Collapse", "A1", Formula("=C4+10")).unwrap();
    wb.set("Collapse", "A2", Formula("=SUM(C4:C5)")).unwrap();
    assert_num(&wb, "Collapse", "A1", 98.0);
    assert_num(&wb, "Collapse", "A2", 100.0);

    wb.delete_rows("Collapse", 4, 2).unwrap();
    assert_eq!(
        wb.get("Collapse", "A1").unwrap(),
        CellValue::Error(CalcError::Ref)
    );
    assert_eq!(
        wb.get("Collapse", "A2").unwrap(),
        CellValue::Error(CalcError::Ref)
    );

    assert!(wb.undo());
    assert_num(&wb, "Collapse", "A1", 98.0);
    assert_num(&wb, "Collapse", "A2", 100.0);
}

#[test]
fn delete_rows_shifts_cross_sheet_formulas_and_64_row_hidden_stripes() {
    let mut wb = WorkbookEngine::new("Raw");
    wb.add_sheet("Dash");
    for r in 1u32..=135 {
        wb.set("Raw", (r, 1u16), r as f64).unwrap();
    }
    wb.set_row_hidden("Raw", 70, true).unwrap();
    wb.set_row_hidden("Raw", 130, true).unwrap();
    wb.set("Dash", "B2", Formula("=Raw!A70 + Raw!A130"))
        .unwrap();
    assert_num(&wb, "Dash", "B2", 200.0);

    wb.delete_rows("Raw", 60, 6).unwrap();
    assert!(wb.is_row_hidden("Raw", 64).unwrap());
    assert!(wb.is_row_hidden("Raw", 124).unwrap());
    assert!(!wb.is_row_hidden("Raw", 70).unwrap());
    assert_eq!(
        wb.formula_text_canonical_a1("Dash", "B2")
            .unwrap()
            .as_deref(),
        Some("=Raw!A64+Raw!A124")
    );
    assert_num(&wb, "Dash", "B2", 200.0);
}

#[test]
fn move_rows_downward_and_upward_preserves_payload_notes_and_undo() {
    let mut wb = WorkbookEngine::new("Tasks");
    wb.set("Tasks", "A1", "Task").unwrap();
    wb.set("Tasks", "B1", "Hours").unwrap();
    wb.set("Tasks", "A2", "Alpha").unwrap();
    wb.set("Tasks", "B2", 5.0).unwrap();
    wb.set("Tasks", "A3", "Beta").unwrap();
    wb.set("Tasks", "B3", 15.0).unwrap();
    wb.set("Tasks", "A4", "Gamma").unwrap();
    wb.set("Tasks", "B4", 25.0).unwrap();
    wb.set("Tasks", "A5", "Delta").unwrap();
    wb.set("Tasks", "B5", 35.0).unwrap();
    wb.set_cell_note("Tasks", "A2", CellNote::plain("PM", "Priority 1"))
        .unwrap();

    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.move_rows("Tasks", 2, 1, 5).unwrap();
    assert_eq!(
        wb.get("Tasks", "A2").unwrap(),
        CellValue::Text("Beta".to_owned())
    );
    assert_eq!(
        wb.get("Tasks", "A3").unwrap(),
        CellValue::Text("Gamma".to_owned())
    );
    assert_eq!(
        wb.get("Tasks", "A4").unwrap(),
        CellValue::Text("Delta".to_owned())
    );
    assert_eq!(
        wb.get("Tasks", "A5").unwrap(),
        CellValue::Text("Alpha".to_owned())
    );
    assert_num(&wb, "Tasks", "B5", 5.0);

    wb.move_rows("Tasks", 4, 2, 2).unwrap();
    assert_eq!(
        wb.get("Tasks", "A2").unwrap(),
        CellValue::Text("Delta".to_owned())
    );
    assert_eq!(
        wb.get("Tasks", "A3").unwrap(),
        CellValue::Text("Alpha".to_owned())
    );

    assert!(wb.undo());
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn insert_cols_left_of_range_shifts_window() {
    let mut wb = WorkbookEngine::new("Grid");
    wb.set("Grid", "B2", 10.0).unwrap();
    wb.set("Grid", "C2", 20.0).unwrap();
    wb.set("Grid", "D2", 30.0).unwrap();
    wb.set("Grid", "E2", 40.0).unwrap();
    wb.set("Grid", "G2", Formula("=SUM(B2:E2)")).unwrap();
    let before = wb.workbook_canonical_digest_fnv1a();

    wb.insert_cols("Grid", 2, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Grid", "I2")
            .unwrap()
            .as_deref(),
        Some("=SUM(D2:G2)")
    );
    assert_num(&wb, "Grid", "I2", 100.0);
    assert_num(&wb, "Grid", "D2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
}

#[test]
fn insert_cols_at_left_edge_shifts_start() {
    let mut wb = WorkbookEngine::new("Grid");
    wb.set("Grid", "B2", 10.0).unwrap();
    wb.set("Grid", "C2", 20.0).unwrap();
    wb.set("Grid", "D2", 30.0).unwrap();
    wb.set("Grid", "E2", 40.0).unwrap();
    wb.set("Grid", "G2", Formula("=SUM(B2:E2)")).unwrap();
    let before = wb.workbook_canonical_digest_fnv1a();

    wb.insert_cols("Grid", 2, 1).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Grid", "H2")
            .unwrap()
            .as_deref(),
        Some("=SUM(C2:F2)")
    );
    assert_num(&wb, "Grid", "H2", 100.0);
    assert_num(&wb, "Grid", "C2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
}

#[test]
fn insert_cols_inside_range_expands_horizontal_span() {
    let mut wb = WorkbookEngine::new("Grid");
    wb.set("Grid", "B2", 10.0).unwrap();
    wb.set("Grid", "C2", 20.0).unwrap();
    wb.set("Grid", "D2", 30.0).unwrap();
    wb.set("Grid", "E2", 40.0).unwrap();
    wb.set("Grid", "G2", Formula("=SUM(B2:E2)")).unwrap();
    let before = wb.workbook_canonical_digest_fnv1a();

    wb.insert_cols("Grid", 4, 3).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Grid", "J2")
            .unwrap()
            .as_deref(),
        Some("=SUM(B2:H2)")
    );
    assert_num(&wb, "Grid", "J2", 100.0);
    assert_num(&wb, "Grid", "B2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
}

#[test]
fn insert_cols_at_right_edge_expands_horizontal_span() {
    let mut wb = WorkbookEngine::new("Grid");
    wb.set("Grid", "B2", 10.0).unwrap();
    wb.set("Grid", "C2", 20.0).unwrap();
    wb.set("Grid", "D2", 30.0).unwrap();
    wb.set("Grid", "E2", 40.0).unwrap();
    wb.set("Grid", "G2", Formula("=SUM(B2:E2)")).unwrap();
    let before = wb.workbook_canonical_digest_fnv1a();

    wb.insert_cols("Grid", 5, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Grid", "I2")
            .unwrap()
            .as_deref(),
        Some("=SUM(B2:G2)")
    );
    assert_num(&wb, "Grid", "I2", 100.0);
    assert_num(&wb, "Grid", "B2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
}

#[test]
fn insert_cols_right_of_range_keeps_formula_intact() {
    let mut wb = WorkbookEngine::new("Grid");
    wb.set("Grid", "B2", 10.0).unwrap();
    wb.set("Grid", "C2", 20.0).unwrap();
    wb.set("Grid", "D2", 30.0).unwrap();
    wb.set("Grid", "E2", 40.0).unwrap();
    wb.set("Grid", "G2", Formula("=SUM(B2:E2)")).unwrap();
    let before = wb.workbook_canonical_digest_fnv1a();

    wb.insert_cols("Grid", 6, 3).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Grid", "J2")
            .unwrap()
            .as_deref(),
        Some("=SUM(B2:E2)")
    );
    assert_num(&wb, "Grid", "J2", 100.0);
    assert_num(&wb, "Grid", "B2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
}

#[test]
fn insert_cols_at_col_one_shifts_all_columns() {
    let mut wb = WorkbookEngine::new("Grid");
    wb.set("Grid", "B2", 10.0).unwrap();
    wb.set("Grid", "C2", 20.0).unwrap();
    wb.set("Grid", "D2", 30.0).unwrap();
    wb.set("Grid", "E2", 40.0).unwrap();
    wb.set("Grid", "G2", Formula("=SUM(B2:E2)")).unwrap();
    let before = wb.workbook_canonical_digest_fnv1a();

    wb.insert_cols("Grid", 1, 2).unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Grid", "I2")
            .unwrap()
            .as_deref(),
        Some("=SUM(D2:G2)")
    );
    assert_num(&wb, "Grid", "I2", 100.0);
    assert_num(&wb, "Grid", "D2", 10.0);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
}

#[test]
fn insert_and_delete_cols_across_64_col_bitrow_segment_boundary() {
    let mut wb = WorkbookEngine::new("Wide");
    for c in 60u16..=70 {
        wb.set("Wide", (3u32, c), (c as f64) * 2.0).unwrap();
    }
    wb.set("Wide", "A1", Formula("=SUM(BH3:BR3)")).unwrap();
    assert_num(&wb, "Wide", "A1", 1430.0);
    wb.set_cols_hidden("Wide", 64, 65, true).unwrap();
    assert!(wb.is_col_hidden("Wide", 64).unwrap());
    assert!(wb.is_col_hidden("Wide", 65).unwrap());
    assert!(!wb.is_col_hidden("Wide", 66).unwrap());

    wb.insert_cols("Wide", 63, 4).unwrap();
    assert!(!wb.is_col_hidden("Wide", 64).unwrap());
    assert!(wb.is_col_hidden("Wide", 68).unwrap());
    assert!(wb.is_col_hidden("Wide", 69).unwrap());
    assert_num(&wb, "Wide", "A1", 1430.0);

    wb.delete_cols("Wide", 63, 4).unwrap();
    assert!(wb.is_col_hidden("Wide", 64).unwrap());
    assert!(wb.is_col_hidden("Wide", 65).unwrap());
    assert_num(&wb, "Wide", "A1", 1430.0);
}

#[test]
fn delete_cols_collapses_single_column_reference_to_ref_error_and_recovers_on_undo() {
    let mut wb = WorkbookEngine::new("ColDel");
    wb.add_sheet("Consumer");
    wb.set("ColDel", "D2", 77.0).unwrap();
    wb.set("ColDel", "E2", 23.0).unwrap();
    wb.set("Consumer", "A1", Formula("=ColDel!D2*2")).unwrap();
    wb.set("Consumer", "A2", Formula("=SUM(ColDel!D2:E2)"))
        .unwrap();
    assert_num(&wb, "Consumer", "A1", 154.0);
    assert_num(&wb, "Consumer", "A2", 100.0);

    wb.delete_cols("ColDel", 4, 1).unwrap();
    assert_eq!(
        wb.get("Consumer", "A1").unwrap(),
        CellValue::Error(CalcError::Ref)
    );
    assert_num(&wb, "Consumer", "A2", 23.0);

    assert!(wb.undo());
    assert_num(&wb, "Consumer", "A1", 154.0);
    assert_num(&wb, "Consumer", "A2", 100.0);
}

#[test]
fn move_cols_reorders_columns_and_supports_clean_undo_redo() {
    let mut wb = WorkbookEngine::new("Cols");
    wb.set("Cols", "A1", "ID").unwrap();
    wb.set("Cols", "B1", "Price").unwrap();
    wb.set("Cols", "C1", "Qty").unwrap();
    wb.set("Cols", "D1", "Region").unwrap();
    wb.set("Cols", "A2", 101.0).unwrap();
    wb.set("Cols", "B2", 19.5).unwrap();
    wb.set("Cols", "C2", 4.0).unwrap();
    wb.set("Cols", "D2", "APAC").unwrap();

    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.move_cols("Cols", 2, 1, 4).unwrap();
    assert_eq!(
        wb.get("Cols", "B1").unwrap(),
        CellValue::Text("Qty".to_owned())
    );
    assert_eq!(
        wb.get("Cols", "C1").unwrap(),
        CellValue::Text("Region".to_owned())
    );
    assert_eq!(
        wb.get("Cols", "D1").unwrap(),
        CellValue::Text("Price".to_owned())
    );
    assert_num(&wb, "Cols", "D2", 19.5);

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
    assert!(wb.redo());
    assert_num(&wb, "Cols", "D2", 19.5);
}

#[test]
fn validate_excel_sheet_name_enforces_ecma376_character_and_length_rules() {
    use xlsx6_edit::sheets::validate_excel_sheet_name;

    assert!(validate_excel_sheet_name("Revenue 2026").is_ok());
    assert!(validate_excel_sheet_name("Q1_Ops-Summary").is_ok());
    assert!(validate_excel_sheet_name(&"A".repeat(31)).is_ok());

    assert!(validate_excel_sheet_name("").is_err());
    assert!(validate_excel_sheet_name("   ").is_err());
    assert!(validate_excel_sheet_name(&"A".repeat(32)).is_err());
    assert!(validate_excel_sheet_name("'LeadingQuote").is_err());
    assert!(validate_excel_sheet_name("TrailingQuote'").is_err());
    assert!(validate_excel_sheet_name("History").is_err());
    for bad in [
        "Bad:Name",
        r"Bad\Name",
        "Bad/Name",
        "Bad?Name",
        "Bad*Name",
        "Bad[Name",
        "Bad]Name",
    ] {
        assert!(
            validate_excel_sheet_name(bad).is_err(),
            "expected '{}' to be rejected",
            bad
        );
    }
}

#[test]
fn insert_sheet_at_front_middle_and_end_preserves_cross_sheet_references() {
    let mut wb = WorkbookEngine::new("Alpha");
    wb.add_sheet("Gamma");
    wb.set("Alpha", "A1", 12.0).unwrap();
    wb.set("Gamma", "B2", Formula("=Alpha!A1*5")).unwrap();
    assert_num(&wb, "Gamma", "B2", 60.0);

    let beta = wb.insert_sheet_at(1, "Beta").unwrap();
    assert_eq!(beta, SheetId(1));
    assert_eq!(wb.sheet_names(), vec!["Alpha", "Beta", "Gamma"]);
    assert_num(&wb, "Gamma", "B2", 60.0);

    let zero = wb.insert_sheet_at(0, "Cover").unwrap();
    assert_eq!(zero, SheetId(0));
    assert_eq!(wb.sheet_names(), vec!["Cover", "Alpha", "Beta", "Gamma"]);
    assert_num(&wb, "Gamma", "B2", 60.0);

    let end_sid = wb.insert_sheet_at(99, "TailSheet").unwrap();
    assert_eq!(end_sid, SheetId(4));
    assert!(wb.insert_sheet_at(1, "alpha").is_err());
}

#[test]
fn rename_sheet_rewrites_formulas_with_spaces_ampersands_and_escaped_apostrophes() {
    let mut wb = WorkbookEngine::new("Q1Data");
    wb.add_sheet("Summary");
    wb.set("Q1Data", "B3", 250.0).unwrap();
    wb.set("Q1Data", "B4", 150.0).unwrap();
    wb.set("Summary", "A1", Formula("=Q1Data!B3+SUM(Q1Data!B3:B4)"))
        .unwrap();
    assert_num(&wb, "Summary", "A1", 650.0);

    wb.rename_sheet("Q1Data", "Q1 Sales & Ops").unwrap();
    let f1 = wb
        .formula_text_canonical_a1("Summary", "A1")
        .unwrap()
        .unwrap();
    assert!(f1.contains("'Q1 Sales & Ops'!B3"), "got {}", f1);
    assert_num(&wb, "Summary", "A1", 650.0);

    wb.rename_sheet("Q1 Sales & Ops", "Bob's Ledger").unwrap();
    let f2 = wb
        .formula_text_canonical_a1("Summary", "A1")
        .unwrap()
        .unwrap();
    assert!(f2.contains("'Bob''s Ledger'!B3"), "got {}", f2);
    assert_num(&wb, "Summary", "A1", 650.0);

    wb.rename_sheet("Bob's Ledger", "CleanName").unwrap();
    let f3 = wb
        .formula_text_canonical_a1("Summary", "A1")
        .unwrap()
        .unwrap();
    assert_eq!(f3, "=CleanName!B3+SUM(CleanName!B3:B4)");
    assert_num(&wb, "Summary", "A1", 650.0);
}

#[test]
fn delete_sheet_blocks_last_sheet_rewrites_dependents_to_ref_and_restores_on_undo() {
    let mut wb = WorkbookEngine::new("OnlySheet");
    assert!(wb.delete_sheet("OnlySheet").is_err());

    wb.add_sheet("Rates");
    wb.add_sheet("Calc");
    wb.set("Rates", "A1", 1.25).unwrap();
    wb.set("Calc", "B1", Formula("=Rates!A1*100")).unwrap();
    assert_num(&wb, "Calc", "B1", 125.0);

    let before = wb.workbook_canonical_digest_fnv1a();
    wb.delete_sheet("Rates").unwrap();
    assert_eq!(wb.sheet_names(), vec!["OnlySheet", "Calc"]);
    assert_eq!(
        wb.get("Calc", "B1").unwrap(),
        CellValue::Error(CalcError::Ref)
    );

    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
    assert_eq!(wb.sheet_names(), vec!["OnlySheet", "Rates", "Calc"]);
    assert_num(&wb, "Calc", "B1", 125.0);
}

#[test]
fn duplicate_sheet_generates_disambiguated_names_and_clones_cells_merges_and_notes() {
    let mut wb = WorkbookEngine::new("Template");
    let sid = wb.sheet_id("Template").unwrap();
    wb.set("Template", "A1", 40.0).unwrap();
    wb.set("Template", "A2", 60.0).unwrap();
    wb.set("Template", "A3", Formula("=SUM(A1:A2)")).unwrap();
    wb.merge_and_style_rect(
        sid,
        rect("C1:D2"),
        CellInput::Value(CellValue::Text("Header".to_owned())),
        &Style::default(),
    )
    .unwrap();
    wb.set_cell_note("Template", "A3", CellNote::plain("Auditor", "Verified"))
        .unwrap();

    let copy1 = wb.duplicate_sheet("Template", None).unwrap();
    let copy1_name = wb.sheet_names()[copy1.0 as usize].to_owned();
    assert!(copy1_name.starts_with("Template"));
    assert_ne!(copy1_name, "Template");
    assert_num(&wb, &copy1_name, "A3", 100.0);

    let copy2 = wb.duplicate_sheet("Template", Some("Q2 Forecast")).unwrap();
    assert_eq!(wb.sheet_names()[copy2.0 as usize], "Q2 Forecast");
    wb.set("Q2 Forecast", "A1", 90.0).unwrap();
    assert_num(&wb, "Q2 Forecast", "A3", 150.0);
    assert_num(&wb, "Template", "A3", 100.0);
    assert_eq!(
        wb.cell_note("Q2 Forecast", "A3").unwrap().unwrap().text,
        "Verified"
    );
}

#[test]
fn reorder_sheet_permutes_tabs_while_keeping_cross_sheet_formulas_exact() {
    let mut wb = WorkbookEngine::new("S0");
    wb.add_sheet("S1");
    wb.add_sheet("S2");
    wb.add_sheet("S3");
    wb.set("S0", "A1", 10.0).unwrap();
    wb.set("S1", "A1", 20.0).unwrap();
    wb.set("S2", "A1", 30.0).unwrap();
    wb.set("S3", "A1", Formula("=S0!A1*100 + S1!A1*10 + S2!A1"))
        .unwrap();
    assert_num(&wb, "S3", "A1", 1230.0);

    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.reorder_sheet("S2", 0).unwrap();
    assert_eq!(wb.sheet_names(), vec!["S2", "S0", "S1", "S3"]);
    assert_num(&wb, "S3", "A1", 1230.0);

    wb.reorder_sheet("S3", 1).unwrap();
    assert_eq!(wb.sheet_names(), vec!["S2", "S3", "S0", "S1"]);
    assert_num(&wb, "S3", "A1", 1230.0);

    assert!(wb.undo());
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn sheet_view_zoom_tab_color_freeze_panes_selection_and_visibility_roundtrip() {
    let mut wb = WorkbookEngine::new("Main");
    wb.add_sheet("Archive");
    wb.add_sheet("Vault");

    wb.set_sheet_tab_color("Main", Some(ColorSpec::Argb(0xFF1F_4E78)))
        .unwrap();
    wb.set_sheet_zoom("Main", 125).unwrap();
    wb.set_sheet_zoom("Main", 10).unwrap();
    wb.set_sheet_zoom("Main", 400).unwrap();

    wb.freeze_rows_and_cols("Main", 2, 1).unwrap();
    wb.set_active_selection("Main", addr("C4"), Sqref::from_sqref_str("C4:E8").unwrap())
        .unwrap();

    wb.set_sheet_visibility("Archive", SheetVisibility::Hidden)
        .unwrap();
    wb.set_sheet_visibility("Vault", SheetVisibility::VeryHidden)
        .unwrap();
    assert_eq!(
        wb.sheet_visibility("Archive").unwrap(),
        SheetVisibility::Hidden
    );
    assert_eq!(
        wb.sheet_visibility("Vault").unwrap(),
        SheetVisibility::VeryHidden
    );

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_eq!(
        rt.sheet_visibility("Archive").unwrap(),
        SheetVisibility::Hidden
    );
    assert_eq!(
        rt.sheet_visibility("Vault").unwrap(),
        SheetVisibility::VeryHidden
    );
}

#[test]
fn border_weight_rank_and_shared_edge_precedence_follow_excel_hierarchy() {
    let ranks = [
        border_weight_rank(None),
        border_weight_rank(Some(BorderKind::None)),
        border_weight_rank(Some(BorderKind::Dotted)),
        border_weight_rank(Some(BorderKind::Dashed)),
        border_weight_rank(Some(BorderKind::Thin)),
        border_weight_rank(Some(BorderKind::Medium)),
        border_weight_rank(Some(BorderKind::Thick)),
        border_weight_rank(Some(BorderKind::Double)),
    ];
    assert_eq!(ranks[0], 0);
    assert_eq!(ranks[1], 0);
    assert!(ranks[2] <= ranks[3]);
    assert!(ranks[3] <= ranks[4]);
    assert!(ranks[4] < ranks[5]);
    assert!(ranks[5] < ranks[6]);
    assert!(ranks[6] <= ranks[7]);

    let thin_gray = BorderEdge {
        kind: Some(BorderKind::Thin),
        color: ColorSpec::Argb(0xFFAA_AAAA),
    };
    let thick_navy = BorderEdge {
        kind: Some(BorderKind::Thick),
        color: ColorSpec::Argb(0xFF00_2060),
    };
    assert_eq!(
        resolve_shared_border_edge(thin_gray, thick_navy),
        thick_navy
    );
    assert_eq!(
        resolve_shared_border_edge(thick_navy, thin_gray),
        thick_navy
    );
}

#[test]
fn border_preset_all_borders_populates_outer_and_inner_edges() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::AllBorders,
        BorderKind::Thin,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Left)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Left)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Right)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
}

#[test]
fn border_preset_outline_leaves_interior_edges_clear() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::Outline,
        BorderKind::Medium,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Left)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Top)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Left)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Right)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
}

#[test]
fn border_preset_thick_box_border_forces_thick_perimeter() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::ThickBoxBorder,
        BorderKind::Thin,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Thick)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Left)
            .unwrap()
            .kind,
        Some(BorderKind::Thick)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Bottom)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Thick)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Right)
            .unwrap()
            .kind,
        Some(BorderKind::Thick)
    );
}

#[test]
fn border_preset_inside_grid_populates_only_internal_dividers() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::InsideGrid,
        BorderKind::Dashed,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Left)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Right)
            .unwrap()
            .kind,
        Some(BorderKind::Dashed)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Dashed)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Right)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_inside_horizontal_populates_only_row_dividers() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::InsideHorizontal,
        BorderKind::Dotted,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Dotted)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Dotted)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Right)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_inside_vertical_populates_only_col_dividers() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::InsideVertical,
        BorderKind::Thin,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Right)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Left)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Bottom)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Right)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_top_edge_marks_only_top_row() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::TopEdge,
        BorderKind::Medium,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Left)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_bottom_edge_marks_only_bottom_row() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::BottomEdge,
        BorderKind::Medium,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Right)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_left_edge_marks_only_left_column() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::LeftEdge,
        BorderKind::Medium,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Left)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B4"), CellSide::Left)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D2"), CellSide::Right)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_right_edge_marks_only_right_column() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::RightEdge,
        BorderKind::Medium,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D2"), CellSide::Right)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Right)
            .unwrap()
            .kind,
        Some(BorderKind::Medium)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Left)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_top_and_bottom_marks_header_band() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::TopAndBottom,
        BorderKind::Thin,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B3"), CellSide::Left)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_top_and_thick_bottom_applies_accounting_subtotal_rule() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::TopAndThickBottom,
        BorderKind::Thin,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Thick)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Bottom)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_top_and_double_bottom_applies_accounting_grand_total_rule() {
    let mut wb = WorkbookEngine::new("Borders");
    let color = ColorSpec::Argb(0xFF22_4466);
    wb.set_range_border_preset(
        "Borders",
        rect("B2:D4"),
        BorderPreset::TopAndDoubleBottom,
        BorderKind::Thin,
        color,
    )
    .unwrap();
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        Some(BorderKind::Thin)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("D4"), CellSide::Bottom)
            .unwrap()
            .kind,
        Some(BorderKind::Double)
    );
    assert_eq!(
        wb.get_effective_cell_border("Borders", addr("C3"), CellSide::Top)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn border_preset_no_borders_clears_shared_neighbor_edges_cleanly() {
    let mut wb = WorkbookEngine::new("ClearBorder");
    let color = ColorSpec::Argb(0xFF11_1111);
    wb.set_range_border_preset(
        "ClearBorder",
        rect("A1:E5"),
        BorderPreset::AllBorders,
        BorderKind::Medium,
        color,
    )
    .unwrap();
    wb.set_range_border_preset(
        "ClearBorder",
        rect("B2:D4"),
        BorderPreset::NoBorders,
        BorderKind::None,
        ColorSpec::Auto,
    )
    .unwrap();

    for side in [
        CellSide::Top,
        CellSide::Bottom,
        CellSide::Left,
        CellSide::Right,
    ] {
        assert_eq!(
            wb.get_effective_cell_border("ClearBorder", addr("C3"), side)
                .unwrap()
                .kind,
            None
        );
    }
    assert_eq!(
        wb.get_effective_cell_border("ClearBorder", addr("B2"), CellSide::Top)
            .unwrap()
            .kind,
        None
    );
    assert_eq!(
        wb.get_effective_cell_border("ClearBorder", addr("A2"), CellSide::Right)
            .unwrap()
            .kind,
        None
    );
}

#[test]
fn merge_across_and_unmerge_range_preserve_top_left_values_per_row() {
    let mut wb = WorkbookEngine::new("Merges");
    wb.set("Merges", "B2", "Row2Left").unwrap();
    wb.set("Merges", "C2", "Discard2").unwrap();
    wb.set("Merges", "B3", "Row3Left").unwrap();
    wb.set("Merges", "D3", "Discard3").unwrap();
    wb.set("Merges", "B4", "Row4Left").unwrap();

    let created = wb.merge_across("Merges", rect("B2:D4")).unwrap();
    assert_eq!(created, 3);
    assert_eq!(
        wb.get("Merges", "B2").unwrap(),
        CellValue::Text("Row2Left".to_owned())
    );
    assert_eq!(wb.get("Merges", "C2").unwrap(), CellValue::Blank);
    assert_eq!(
        wb.get("Merges", "B3").unwrap(),
        CellValue::Text("Row3Left".to_owned())
    );
    assert_eq!(wb.get("Merges", "D3").unwrap(), CellValue::Blank);

    let removed = wb.unmerge_range("Merges", rect("B2:D3")).unwrap();
    assert_eq!(removed, 2);
}

#[test]
fn style_cascade_resolves_workbook_col_row_and_explicit_cell_hierarchy() {
    let mut wb = WorkbookEngine::new("Cascade");
    let mut col_style = Style::default();
    col_style.font.name = "Georgia".to_owned();
    col_style.h_align = HAlign::Right;
    wb.set_col_default_style("Cascade", 3, Some(&col_style))
        .unwrap();

    let mut row_style = Style::default();
    row_style.font.bold = true;
    row_style.fill = FillSpec::Solid(ColorSpec::Argb(0xFFEE_F4FF));
    wb.set_row_default_style("Cascade", 5, Some(&row_style))
        .unwrap();

    let only_col = wb.resolve_cascaded_cell_style("Cascade", "C2").unwrap();
    assert_eq!(only_col.font.name, "Georgia");
    assert_eq!(only_col.h_align, HAlign::Right);
    assert!(!only_col.font.bold);

    let row_wins = wb.resolve_cascaded_cell_style("Cascade", "C5").unwrap();
    assert!(row_wins.font.bold);
    assert_eq!(row_wins.fill, FillSpec::Solid(ColorSpec::Argb(0xFFEE_F4FF)));

    let mut patch = StylePatch::new();
    patch.italic = Some(true);
    patch.font_size_pt = Some(14.0);
    patch.v_align = Some(VAlign::Center);
    wb.apply_style_patch_to_range("Cascade", rect("C5:D6"), &patch)
        .unwrap();

    let patched = wb.resolve_cascaded_cell_style("Cascade", "C5").unwrap();
    assert!(patched.font.bold);
    assert!(patched.font.italic);
    assert_eq!(patched.font.size_half_pt, 28);
    assert_eq!(patched.v_align, VAlign::Center);
}

#[test]
fn toggle_bold_italic_adjust_decimals_and_indent_behave_like_excel_ribbon() {
    let mut wb = WorkbookEngine::new("Ribbon");
    wb.set("Ribbon", "A1", 1234.5).unwrap();
    wb.set("Ribbon", "A2", 0.375).unwrap();

    assert!(wb.toggle_range_bold("Ribbon", rect("A1:A2")).unwrap());
    assert!(wb.cell_style("Ribbon", "A1").unwrap().font.bold);
    assert!(wb.cell_style("Ribbon", "A2").unwrap().font.bold);

    let mut off_patch = StylePatch::new();
    off_patch.bold = Some(false);
    wb.apply_style_patch_to_range("Ribbon", rect("A2:A2"), &off_patch)
        .unwrap();
    assert!(!wb.toggle_range_bold("Ribbon", rect("A1:A2")).unwrap());
    assert!(!wb.cell_style("Ribbon", "A1").unwrap().font.bold);
    assert!(wb.toggle_range_bold("Ribbon", rect("A1:A2")).unwrap());
    assert!(wb.cell_style("Ribbon", "A2").unwrap().font.bold);

    assert!(wb.toggle_range_italic("Ribbon", rect("A1:A2")).unwrap());
    assert!(wb.cell_style("Ribbon", "A1").unwrap().font.italic);
    assert!(!wb.toggle_range_italic("Ribbon", rect("A1:A2")).unwrap());

    wb.adjust_range_decimal_places("Ribbon", rect("A1:A1"), 2)
        .unwrap();
    assert_eq!(
        wb.get_formatted_cell("Ribbon", "A1").unwrap().text,
        "1234.500"
    );
    wb.adjust_range_decimal_places("Ribbon", rect("A1:A1"), 1)
        .unwrap();
    assert_eq!(
        wb.get_formatted_cell("Ribbon", "A1").unwrap().text,
        "1234.5000"
    );
    wb.adjust_range_decimal_places("Ribbon", rect("A1:A1"), -4)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Ribbon", "A1").unwrap().text, "1235");

    wb.adjust_range_indent("Ribbon", rect("A1:A2"), 3).unwrap();
    assert_eq!(wb.cell_style("Ribbon", "A1").unwrap().indent, 3);
    wb.adjust_range_indent("Ribbon", rect("A1:A2"), 25).unwrap();
    assert_eq!(wb.cell_style("Ribbon", "A1").unwrap().indent, 15);
    wb.adjust_range_indent("Ribbon", rect("A1:A2"), -20)
        .unwrap();
    assert_eq!(wb.cell_style("Ribbon", "A1").unwrap().indent, 0);
}

#[test]
fn format_brush_tiles_checkerboard_pattern_across_larger_destination_rect() {
    let mut wb = WorkbookEngine::new("Brush");
    let mut s00 = Style::default();
    s00.font.bold = true;
    s00.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));

    let mut s01 = Style::default();
    s01.font.italic = true;
    s01.num_fmt = Some("0.00".to_owned());

    let mut s10 = Style::default();
    s10.h_align = HAlign::Center;

    let mut s11 = Style::default();
    s11.font.underline = true;

    wb.set_styled("Brush", "A1", 1.0, &s00).unwrap();
    wb.set_styled("Brush", "B1", 2.0, &s01).unwrap();
    wb.set_styled("Brush", "A2", 3.0, &s10).unwrap();
    wb.set_styled("Brush", "B2", 4.0, &s11).unwrap();

    for r in 4u32..=7 {
        for c in 3u16..=6 {
            wb.set("Brush", (r, c), 12.5).unwrap();
        }
    }
    let brush = wb.copy_format_brush("Brush", rect("A1:B2")).unwrap();
    assert_eq!((brush.rows, brush.cols), (2, 2));
    wb.apply_format_brush("Brush", rect("C4:F7"), &brush)
        .unwrap();

    assert!(wb.cell_style("Brush", "C4").unwrap().font.bold);
    assert!(wb.cell_style("Brush", "E6").unwrap().font.bold);
    assert!(wb.cell_style("Brush", "D4").unwrap().font.italic);
    assert_eq!(wb.get_formatted_cell("Brush", "F6").unwrap().text, "12.50");
    assert_eq!(
        wb.cell_style("Brush", "C5").unwrap().h_align,
        HAlign::Center
    );
    assert!(wb.cell_style("Brush", "F7").unwrap().font.underline);
}

#[test]
fn named_cell_styles_builtin_status_and_model_roles_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = [
        "Normal",
        "Bad",
        "Good",
        "Neutral",
        "Calculation",
        "Check Cell",
        "Explanatory...",
        "Input",
        "Linked Cell",
        "Note",
        "Output",
        "Warning Text",
    ];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_headings_titles_and_totals_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = [
        "Heading 1",
        "Heading 2",
        "Heading 3",
        "Heading 4",
        "Title",
        "Total",
    ];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_accent1_family_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = ["Accent1", "20% - Accent1", "40% - Accent1", "60% - Accent1"];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_accent2_family_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = ["Accent2", "20% - Accent2", "40% - Accent2", "60% - Accent2"];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_accent3_family_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = ["Accent3", "20% - Accent3", "40% - Accent3", "60% - Accent3"];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_accent4_family_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = ["Accent4", "20% - Accent4", "40% - Accent4", "60% - Accent4"];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_accent5_family_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = ["Accent5", "20% - Accent5", "40% - Accent5", "60% - Accent5"];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_accent6_family_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = ["Accent6", "20% - Accent6", "40% - Accent6", "60% - Accent6"];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn named_cell_styles_builtin_number_format_builtins_apply_and_roundtrip() {
    let mut wb = WorkbookEngine::new("Styles");
    let names = ["Comma", "Comma [0]", "Currency", "Currency [0]", "Percent"];
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Styles", (r, 2u16), 1250.75).unwrap();
        let resolved = wb
            .resolve_named_cell_style(style_name)
            .expect("builtin named style exists");
        let cell_rect = CellRect::new(r, 2, r, 2).unwrap();
        wb.apply_named_cell_style_to_range("Styles", cell_rect, style_name)
            .unwrap();
        let applied = wb.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(applied.font.bold, resolved.font.bold);
        assert_eq!(applied.font.italic, resolved.font.italic);
        assert_eq!(applied.num_fmt, resolved.num_fmt);
    }
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    for (idx, style_name) in names.iter().enumerate() {
        let r = (idx as u32) + 2;
        let resolved = rt.resolve_named_cell_style(style_name).unwrap();
        let rt_style = rt.cell_style("Styles", (r, 2u16)).unwrap();
        assert_eq!(rt_style.font.bold, resolved.font.bold);
        assert_eq!(rt_style.num_fmt, resolved.num_fmt);
    }
}

#[test]
fn custom_named_cell_style_registration_override_and_catalog_listing() {
    let mut wb = WorkbookEngine::new("Catalog");
    let catalog = all_builtin_named_cell_styles("Liberation Sans");
    assert_eq!(catalog.len(), 47);

    let mut custom = Style::default();
    custom.font.name = "Fira Code".to_owned();
    custom.font.size_half_pt = 26;
    custom.font.bold = true;
    custom.fill = FillSpec::Solid(ColorSpec::Argb(0xFF1E_293B));
    custom.font.color = ColorSpec::Argb(0xFFF8_FAFC);
    custom.num_fmt = Some("#,##0.000".to_owned());

    wb.register_named_cell_style("Exec KPI Highlight", custom)
        .unwrap();
    assert!(wb
        .list_available_named_cell_styles()
        .iter()
        .any(|s| s == "Exec KPI Highlight"));

    wb.set("Catalog", "D4", 9876.5432).unwrap();
    wb.apply_named_cell_style_to_range("Catalog", rect("D4:D4"), "exec kpi highlight")
        .unwrap();
    assert_eq!(
        wb.get_formatted_cell("Catalog", "D4").unwrap().text,
        "9,876.543"
    );
    assert_eq!(
        wb.cell_style("Catalog", "D4").unwrap().font.name,
        "Fira Code"
    );
    assert!(wb
        .apply_named_cell_style_to_range("Catalog", rect("D4:D4"), "NonExistentStyle")
        .is_err());
}

#[test]
fn fluent_sheet_handle_dx_chains_structural_style_border_and_view_mutations() {
    let mut wb = WorkbookEngine::new("FluentDX");
    {
        let mut sh = wb.sheet_mut("FluentDX").unwrap();
        let mut patch = StylePatch::new();
        patch.h_align = Some(HAlign::Center);
        sh.show_grid_lines(true)
            .default_row_height(20.0)
            .row_height(1, 30.0)
            .col_widths(&[("A", 18.0), ("B:D", 14.0)])
            .unwrap()
            .tab_color_hex("#2F5597")
            .unwrap()
            .zoom(115)
            .unwrap()
            .freeze_rows_cols(1, 1)
            .unwrap()
            .put("A1", "Metric")
            .unwrap()
            .put("B1", "Q1")
            .unwrap()
            .put("C1", "Q2")
            .unwrap()
            .put("D1", "Total")
            .unwrap()
            .put("A2", "ARR")
            .unwrap()
            .put("B2", 1200.0)
            .unwrap()
            .put("C2", 1550.0)
            .unwrap()
            .put("D2", Formula("=B2+C2"))
            .unwrap()
            .named_style("A1:D1", "Heading 3")
            .unwrap()
            .named_style("B2:D2", "Currency")
            .unwrap()
            .patch_style("A1:D1", &patch)
            .unwrap()
            .border_preset(
                "A1:D2",
                BorderPreset::AllBorders,
                BorderKind::Thin,
                "#44546A",
            )
            .unwrap()
            .insert_rows(2, 1)
            .unwrap()
            .put("A2", "Seed")
            .unwrap()
            .put("B2", 300.0)
            .unwrap()
            .put("C2", 450.0)
            .unwrap()
            .put("D2", Formula("=B2+C2"))
            .unwrap()
            .select_range("D3", "B2:D3")
            .unwrap();
    }

    assert_num(&wb, "FluentDX", "D2", 750.0);
    assert_num(&wb, "FluentDX", "D3", 2750.0);
    assert_eq!(
        wb.cell_style("FluentDX", "A1").unwrap().h_align,
        HAlign::Center
    );
}

#[test]
fn merge_row_insert_above_shifts_merged_box_down() {
    let mut wb = WorkbookEngine::new("MergeBox");
    let sid = wb.sheet_id("MergeBox").unwrap();
    let mut st = Style::default();
    st.font.bold = true;
    wb.merge_and_style_rect(
        sid,
        rect("B4:D6"),
        CellInput::Value(CellValue::Text("Banner".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.insert_rows("MergeBox", 2, 3).unwrap();
    assert_eq!(
        wb.get("MergeBox", "B7").unwrap(),
        CellValue::Text("Banner".to_owned())
    );
    assert!(wb.cell_style("MergeBox", "B7").unwrap().font.bold);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_row_insert_inside_expands_merged_box_height() {
    let mut wb = WorkbookEngine::new("MergeBox");
    let sid = wb.sheet_id("MergeBox").unwrap();
    let mut st = Style::default();
    st.font.bold = true;
    wb.merge_and_style_rect(
        sid,
        rect("B4:D6"),
        CellInput::Value(CellValue::Text("Banner".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.insert_rows("MergeBox", 5, 2).unwrap();
    assert_eq!(
        wb.get("MergeBox", "B4").unwrap(),
        CellValue::Text("Banner".to_owned())
    );
    assert!(wb.cell_style("MergeBox", "B4").unwrap().font.bold);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_row_insert_below_keeps_merged_box_origin() {
    let mut wb = WorkbookEngine::new("MergeBox");
    let sid = wb.sheet_id("MergeBox").unwrap();
    let mut st = Style::default();
    st.font.bold = true;
    wb.merge_and_style_rect(
        sid,
        rect("B4:D6"),
        CellInput::Value(CellValue::Text("Banner".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.insert_rows("MergeBox", 8, 2).unwrap();
    assert_eq!(
        wb.get("MergeBox", "B4").unwrap(),
        CellValue::Text("Banner".to_owned())
    );
    assert!(wb.cell_style("MergeBox", "B4").unwrap().font.bold);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_row_delete_above_shifts_merged_box_up() {
    let mut wb = WorkbookEngine::new("MergeBox");
    let sid = wb.sheet_id("MergeBox").unwrap();
    let mut st = Style::default();
    st.font.bold = true;
    wb.merge_and_style_rect(
        sid,
        rect("B5:D7"),
        CellInput::Value(CellValue::Text("Banner".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.delete_rows("MergeBox", 2, 2).unwrap();
    assert_eq!(
        wb.get("MergeBox", "B3").unwrap(),
        CellValue::Text("Banner".to_owned())
    );
    assert!(wb.cell_style("MergeBox", "B3").unwrap().font.bold);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_row_delete_interior_contracts_merged_box() {
    let mut wb = WorkbookEngine::new("MergeBox");
    let sid = wb.sheet_id("MergeBox").unwrap();
    let mut st = Style::default();
    st.font.bold = true;
    wb.merge_and_style_rect(
        sid,
        rect("B4:D8"),
        CellInput::Value(CellValue::Text("Banner".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.delete_rows("MergeBox", 5, 2).unwrap();
    assert_eq!(
        wb.get("MergeBox", "B4").unwrap(),
        CellValue::Text("Banner".to_owned())
    );
    assert!(wb.cell_style("MergeBox", "B4").unwrap().font.bold);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_col_insert_left_shifts_merged_box_right() {
    let mut wb = WorkbookEngine::new("MergeCol");
    let sid = wb.sheet_id("MergeCol").unwrap();
    let mut st = Style::default();
    st.h_align = HAlign::Center;
    wb.merge_and_style_rect(
        sid,
        rect("C3:F5"),
        CellInput::Value(CellValue::Text("HeaderSpan".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.insert_cols("MergeCol", 2, 2).unwrap();
    assert_eq!(
        wb.get("MergeCol", "E3").unwrap(),
        CellValue::Text("HeaderSpan".to_owned())
    );
    assert_eq!(
        wb.cell_style("MergeCol", "E3").unwrap().h_align,
        HAlign::Center
    );
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_col_insert_inside_expands_merged_box_width() {
    let mut wb = WorkbookEngine::new("MergeCol");
    let sid = wb.sheet_id("MergeCol").unwrap();
    let mut st = Style::default();
    st.h_align = HAlign::Center;
    wb.merge_and_style_rect(
        sid,
        rect("C3:F5"),
        CellInput::Value(CellValue::Text("HeaderSpan".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.insert_cols("MergeCol", 4, 2).unwrap();
    assert_eq!(
        wb.get("MergeCol", "C3").unwrap(),
        CellValue::Text("HeaderSpan".to_owned())
    );
    assert_eq!(
        wb.cell_style("MergeCol", "C3").unwrap().h_align,
        HAlign::Center
    );
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_col_insert_right_keeps_merged_box_origin() {
    let mut wb = WorkbookEngine::new("MergeCol");
    let sid = wb.sheet_id("MergeCol").unwrap();
    let mut st = Style::default();
    st.h_align = HAlign::Center;
    wb.merge_and_style_rect(
        sid,
        rect("C3:F5"),
        CellInput::Value(CellValue::Text("HeaderSpan".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.insert_cols("MergeCol", 7, 3).unwrap();
    assert_eq!(
        wb.get("MergeCol", "C3").unwrap(),
        CellValue::Text("HeaderSpan".to_owned())
    );
    assert_eq!(
        wb.cell_style("MergeCol", "C3").unwrap().h_align,
        HAlign::Center
    );
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_col_delete_left_shifts_merged_box_left() {
    let mut wb = WorkbookEngine::new("MergeCol");
    let sid = wb.sheet_id("MergeCol").unwrap();
    let mut st = Style::default();
    st.h_align = HAlign::Center;
    wb.merge_and_style_rect(
        sid,
        rect("D3:G5"),
        CellInput::Value(CellValue::Text("HeaderSpan".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.delete_cols("MergeCol", 2, 2).unwrap();
    assert_eq!(
        wb.get("MergeCol", "B3").unwrap(),
        CellValue::Text("HeaderSpan".to_owned())
    );
    assert_eq!(
        wb.cell_style("MergeCol", "B3").unwrap().h_align,
        HAlign::Center
    );
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn merge_col_delete_interior_contracts_merged_box() {
    let mut wb = WorkbookEngine::new("MergeCol");
    let sid = wb.sheet_id("MergeCol").unwrap();
    let mut st = Style::default();
    st.h_align = HAlign::Center;
    wb.merge_and_style_rect(
        sid,
        rect("C3:G5"),
        CellInput::Value(CellValue::Text("HeaderSpan".to_owned())),
        &st,
    )
    .unwrap();
    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.delete_cols("MergeCol", 4, 2).unwrap();
    assert_eq!(
        wb.get("MergeCol", "C3").unwrap(),
        CellValue::Text("HeaderSpan".to_owned())
    );
    assert_eq!(
        wb.cell_style("MergeCol", "C3").unwrap().h_align,
        HAlign::Center
    );
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn sumifs_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set(
        "Ops",
        "F1",
        Formula(r#"=SUMIFS(C2:C6,A2:A6,"North",B2:B6,">=100")"#),
    )
    .unwrap();
    assert_num(&wb, "Ops", "F1", 450.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=SUMIFS(E4:E8,B4:B8,"North",C4:C8,">=100")"#)
    );
    assert_num(&wb, "Ops", "H3", 450.0);
}

#[test]
fn countifs_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set(
        "Ops",
        "F1",
        Formula(r#"=COUNTIFS(A2:A6,"North",B2:B6,">=100")"#),
    )
    .unwrap();
    assert_num(&wb, "Ops", "F1", 2.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=COUNTIFS(B4:B8,"North",C4:C8,">=100")"#)
    );
    assert_num(&wb, "Ops", "H3", 2.0);
}

#[test]
fn averageifs_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=AVERAGEIFS(C2:C6,A2:A6,"North")"#))
        .unwrap();
    assert_num(&wb, "Ops", "F1", 175.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=AVERAGEIFS(E4:E8,B4:B8,"North")"#)
    );
    assert_num(&wb, "Ops", "H3", 175.0);
}

#[test]
fn maxifs_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=MAXIFS(C2:C6,A2:A6,"South")"#))
        .unwrap();
    assert_num(&wb, "Ops", "F1", 320.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=MAXIFS(E4:E8,B4:B8,"South")"#)
    );
    assert_num(&wb, "Ops", "H3", 320.0);
}

#[test]
fn minifs_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=MINIFS(C2:C6,A2:A6,"North")"#))
        .unwrap();
    assert_num(&wb, "Ops", "F1", 75.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=MINIFS(E4:E8,B4:B8,"North")"#)
    );
    assert_num(&wb, "Ops", "H3", 75.0);
}

#[test]
fn index_match_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set(
        "Ops",
        "F1",
        Formula(r#"=INDEX(C2:C6,MATCH("West",A2:A6,0))"#),
    )
    .unwrap();
    assert_num(&wb, "Ops", "F1", 510.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=INDEX(E4:E8,MATCH("West",B4:B8,0))"#)
    );
    assert_num(&wb, "Ops", "H3", 510.0);
}

#[test]
fn xlookup_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=XLOOKUP("West",A2:A6,C2:C6,0)"#))
        .unwrap();
    assert_num(&wb, "Ops", "F1", 510.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=XLOOKUP("West",B4:B8,E4:E8,0)"#)
    );
    assert_num(&wb, "Ops", "H3", 510.0);
}

#[test]
fn sumproduct_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=SUMPRODUCT(B2:B6,C2:C6)"#))
        .unwrap();
    assert_num(&wb, "Ops", "F1", 220100.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=SUMPRODUCT(C4:C8,E4:E8)"#)
    );
    assert_num(&wb, "Ops", "H3", 220100.0);
}

#[test]
fn npv_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=ROUND(NPV(0.1,C2:C6),2)"#))
        .unwrap();
    assert_num(&wb, "Ops", "F1", 990.05);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=ROUND(NPV(0.1,E4:E8),2)"#)
    );
    assert_num(&wb, "Ops", "H3", 990.05);
}

#[test]
fn median_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=MEDIAN(C2:C6)"#)).unwrap();
    assert_num(&wb, "Ops", "F1", 250.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=MEDIAN(E4:E8)"#)
    );
    assert_num(&wb, "Ops", "H3", 250.0);
}

#[test]
fn large_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=LARGE(C2:C6,2)"#)).unwrap();
    assert_num(&wb, "Ops", "F1", 320.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=LARGE(E4:E8,2)"#)
    );
    assert_num(&wb, "Ops", "H3", 320.0);
}

#[test]
fn small_rewrites_and_recalculates_after_row_and_col_insert() {
    let mut wb = WorkbookEngine::new("Ops");
    wb.set("Ops", "A1", "Region").unwrap();
    wb.set("Ops", "B1", "Units").unwrap();
    wb.set("Ops", "C1", "Revenue").unwrap();

    let rows = [
        ("North", 120.0, 200.0),
        ("South", 150.0, 320.0),
        ("North", 80.0, 75.0),
        ("North", 140.0, 250.0),
        ("West", 210.0, 510.0),
    ];
    for (i, (reg, u, rev)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Ops", (r, 1u16), *reg).unwrap();
        wb.set("Ops", (r, 2u16), *u).unwrap();
        wb.set("Ops", (r, 3u16), *rev).unwrap();
    }
    wb.set("Ops", "F1", Formula(r#"=SMALL(C2:C6,2)"#)).unwrap();
    assert_num(&wb, "Ops", "F1", 200.0);

    wb.insert_rows("Ops", 1, 2).unwrap();
    wb.insert_cols("Ops", 1, 1).unwrap();
    wb.insert_cols("Ops", 4, 1).unwrap();

    assert_eq!(
        wb.formula_text_canonical_a1("Ops", "H3")
            .unwrap()
            .as_deref(),
        Some(r#"=SMALL(E4:E8,2)"#)
    );
    assert_num(&wb, "Ops", "H3", 200.0);
}

#[test]
fn dynamic_array_spill_recalculates_and_clears_ghosts_across_structural_edits() {
    let mut wb = WorkbookEngine::new("Spills");
    wb.set("Spills", "A2", 10.0).unwrap();
    wb.set("Spills", "A3", 20.0).unwrap();
    wb.set("Spills", "A4", 30.0).unwrap();
    wb.set("Spills", "C2", Formula("=A2:A4*3")).unwrap();
    assert_num(&wb, "Spills", "C2", 30.0);
    assert_num(&wb, "Spills", "C3", 60.0);
    assert_num(&wb, "Spills", "C4", 90.0);

    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.insert_rows("Spills", 1, 2).unwrap();
    assert_eq!(wb.get("Spills", "C2").unwrap(), CellValue::Blank);
    assert_eq!(wb.get("Spills", "C3").unwrap(), CellValue::Blank);
    assert_num(&wb, "Spills", "C4", 30.0);
    assert_num(&wb, "Spills", "C5", 60.0);
    assert_num(&wb, "Spills", "C6", 90.0);

    wb.insert_cols("Spills", 2, 2).unwrap();
    assert_eq!(wb.get("Spills", "C4").unwrap(), CellValue::Blank);
    assert_num(&wb, "Spills", "E4", 30.0);
    assert_num(&wb, "Spills", "E5", 60.0);
    assert_num(&wb, "Spills", "E6", 90.0);

    assert!(wb.undo());
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn conditional_formatting_and_autofilter_displace_under_row_and_col_insert_delete() {
    let mut wb = WorkbookEngine::new("CfFilter");
    wb.set("CfFilter", "B2", "Score").unwrap();
    wb.set("CfFilter", "B3", 45.0).unwrap();
    wb.set("CfFilter", "B4", 85.0).unwrap();
    wb.set("CfFilter", "B5", 92.0).unwrap();

    let dxf = wb.register_dxf(
        DxfSpec::new()
            .with_bold(true)
            .with_fill_bg(ColorSpec::Argb(0xFFC6_EFCE)),
    );
    wb.add_conditional_formatting(
        "CfFilter",
        ConditionalFormattingBlock::new(
            Sqref::from_sqref_str("B3:B5").unwrap(),
            vec![CfRule::new(
                1,
                CfRuleKind::CellIs {
                    operator: CellIsOperator::GreaterThanOrEqual,
                    formulas: vec!["80".to_owned()],
                },
                Some(dxf),
            )],
        ),
    )
    .unwrap();

    let mut af = AutoFilterSpec::new(rect("B2:B5"));
    af.columns.push(FilterColumnSpec::new(
        0,
        FilterColumnPredicate::Values(DiscreteFilters {
            blank: false,
            values: vec!["85".to_owned(), "92".to_owned()],
            date_groups: Vec::new(),
        }),
    ));
    wb.set_auto_filter("CfFilter", af).unwrap();
    wb.apply_auto_filter("CfFilter").unwrap();
    assert!(wb.is_row_filter_hidden("CfFilter", 3).unwrap());
    assert!(!wb.is_row_filter_hidden("CfFilter", 4).unwrap());

    wb.insert_rows("CfFilter", 1, 2).unwrap();
    wb.insert_cols("CfFilter", 1, 1).unwrap();

    let shifted_af = wb.auto_filter("CfFilter").unwrap().unwrap();
    assert_eq!(shifted_af.range, rect("C4:C7"));
    let ext_low = wb.get_extended_cell_style("CfFilter", "C5").unwrap();
    let ext_high = wb.get_extended_cell_style("CfFilter", "C6").unwrap();
    assert!(!ext_low.effective_style.font.bold);
    assert!(ext_high.effective_style.font.bold);
}

#[test]
fn deep_multi_step_structural_border_style_undo_redo_ladder_restores_every_rung() {
    let mut wb = WorkbookEngine::new("Ladder");
    let mut digests = Vec::new();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.set("Ladder", "A1", 100.0).unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.set("Ladder", "A2", 250.0).unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.set("Ladder", "A3", Formula("=A1+A2")).unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.insert_rows("Ladder", 2, 2).unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.insert_cols("Ladder", 1, 1).unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.apply_named_cell_style_to_range("Ladder", rect("B1:B5"), "Accent1")
        .unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.set_range_border_preset(
        "Ladder",
        rect("B1:C5"),
        BorderPreset::ThickBoxBorder,
        BorderKind::Thick,
        ColorSpec::Argb(0xFF00_0000),
    )
    .unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.duplicate_sheet("Ladder", Some("LadderCopy")).unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    wb.rename_sheet("LadderCopy", "Ladder Final").unwrap();
    digests.push(wb.workbook_canonical_digest_fnv1a());

    for idx in (0..digests.len() - 1).rev() {
        assert!(wb.undo(), "undo failed at rung {}", idx);
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            digests[idx],
            "digest mismatch on undo rung {}",
            idx
        );
    }
    for idx in 1..digests.len() {
        assert!(wb.redo(), "redo failed at rung {}", idx);
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            digests[idx],
            "digest mismatch on redo rung {}",
            idx
        );
    }
}

#[test]
fn adjust_decimal_places_dec_general_plus_2() {
    let mut wb = WorkbookEngine::new("Dec");
    wb.set("Dec", "B2", 42.3).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), 2)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Dec", "B2").unwrap().text, "42.300");
}

#[test]
fn adjust_decimal_places_dec_general_plus_3() {
    let mut wb = WorkbookEngine::new("Dec");
    wb.set("Dec", "B2", 42.3).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), 3)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Dec", "B2").unwrap().text, "42.3000");
}

#[test]
fn adjust_decimal_places_dec_comma_plus_2() {
    let mut wb = WorkbookEngine::new("Dec");
    let mut st = Style::default();
    st.num_fmt = Some("#,##0".to_owned());
    wb.set_styled("Dec", "B2", 12345.678, &st).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), 2)
        .unwrap();
    assert_eq!(
        wb.get_formatted_cell("Dec", "B2").unwrap().text,
        "12,345.68"
    );
}

#[test]
fn adjust_decimal_places_dec_comma_minus_2() {
    let mut wb = WorkbookEngine::new("Dec");
    let mut st = Style::default();
    st.num_fmt = Some("#,##0.00".to_owned());
    wb.set_styled("Dec", "B2", 12345.678, &st).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), -2)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Dec", "B2").unwrap().text, "12,346");
}

#[test]
fn adjust_decimal_places_dec_percent_plus_1() {
    let mut wb = WorkbookEngine::new("Dec");
    let mut st = Style::default();
    st.num_fmt = Some("0%".to_owned());
    wb.set_styled("Dec", "B2", 0.126, &st).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), 1)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Dec", "B2").unwrap().text, "12.6%");
}

#[test]
fn adjust_decimal_places_dec_percent_minus_1() {
    let mut wb = WorkbookEngine::new("Dec");
    let mut st = Style::default();
    st.num_fmt = Some("0.00%".to_owned());
    wb.set_styled("Dec", "B2", 0.126, &st).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), -1)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Dec", "B2").unwrap().text, "12.6%");
}

#[test]
fn adjust_decimal_places_dec_currency_plus_2() {
    let mut wb = WorkbookEngine::new("Dec");
    let mut st = Style::default();
    st.num_fmt = Some("$#,##0".to_owned());
    wb.set_styled("Dec", "B2", 99.5, &st).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), 2)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Dec", "B2").unwrap().text, "$99.50");
}

#[test]
fn adjust_decimal_places_dec_currency_minus_2() {
    let mut wb = WorkbookEngine::new("Dec");
    let mut st = Style::default();
    st.num_fmt = Some("$#,##0.00".to_owned());
    wb.set_styled("Dec", "B2", 99.5, &st).unwrap();
    wb.adjust_range_decimal_places("Dec", rect("B2:B2"), -2)
        .unwrap();
    assert_eq!(wb.get_formatted_cell("Dec", "B2").unwrap().text, "$100");
}

#[test]
fn shared_vertical_edge_dotted_vs_dashed_resolves_to_dashed_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Dotted,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Dashed,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Dashed));
    assert_eq!(eff_right.kind, Some(BorderKind::Dashed));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_dotted_vs_dashed_resolves_to_dashed_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Dotted,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Dashed,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Dashed));
    assert_eq!(eff_bot.kind, Some(BorderKind::Dashed));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn shared_vertical_edge_dashed_vs_thin_resolves_to_thin_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Dashed,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Thin,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Thin));
    assert_eq!(eff_right.kind, Some(BorderKind::Thin));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_dashed_vs_thin_resolves_to_thin_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Dashed,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Thin,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Thin));
    assert_eq!(eff_bot.kind, Some(BorderKind::Thin));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn shared_vertical_edge_thin_vs_medium_resolves_to_medium_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Thin,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Medium,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Medium));
    assert_eq!(eff_right.kind, Some(BorderKind::Medium));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_thin_vs_medium_resolves_to_medium_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Thin,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Medium,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Medium));
    assert_eq!(eff_bot.kind, Some(BorderKind::Medium));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn shared_vertical_edge_medium_vs_thick_resolves_to_thick_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Medium,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Thick,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Thick));
    assert_eq!(eff_right.kind, Some(BorderKind::Thick));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_medium_vs_thick_resolves_to_thick_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Medium,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Thick,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Thick));
    assert_eq!(eff_bot.kind, Some(BorderKind::Thick));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn shared_vertical_edge_dotted_vs_thick_resolves_to_thick_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Dotted,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Thick,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Thick));
    assert_eq!(eff_right.kind, Some(BorderKind::Thick));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_dotted_vs_thick_resolves_to_thick_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Dotted,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Thick,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Thick));
    assert_eq!(eff_bot.kind, Some(BorderKind::Thick));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn shared_vertical_edge_thin_vs_double_resolves_to_double_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Thin,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Double,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Double));
    assert_eq!(eff_right.kind, Some(BorderKind::Double));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_thin_vs_double_resolves_to_double_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Thin,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Double,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Double));
    assert_eq!(eff_bot.kind, Some(BorderKind::Double));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn shared_vertical_edge_medium_vs_double_resolves_to_double_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Medium,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Double,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Double));
    assert_eq!(eff_right.kind, Some(BorderKind::Double));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_medium_vs_double_resolves_to_double_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Medium,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Double,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Double));
    assert_eq!(eff_bot.kind, Some(BorderKind::Double));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn shared_vertical_edge_thick_vs_double_resolves_to_double_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedV");
    let c1 = ColorSpec::Argb(0xFFAA_0000);
    let c2 = ColorSpec::Argb(0xFF00_00AA);
    wb.set_range_border_preset(
        "SharedV",
        rect("B2:B2"),
        BorderPreset::RightEdge,
        BorderKind::Thick,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedV",
        rect("C2:C2"),
        BorderPreset::LeftEdge,
        BorderKind::Double,
        c2,
    )
    .unwrap();

    let eff_left = wb
        .get_effective_cell_border("SharedV", addr("B2"), CellSide::Right)
        .unwrap();
    let eff_right = wb
        .get_effective_cell_border("SharedV", addr("C2"), CellSide::Left)
        .unwrap();
    assert_eq!(eff_left.kind, Some(BorderKind::Double));
    assert_eq!(eff_right.kind, Some(BorderKind::Double));
    assert_eq!(eff_left, eff_right);
}

#[test]
fn shared_horizontal_edge_thick_vs_double_resolves_to_double_on_both_neighbors() {
    let mut wb = WorkbookEngine::new("SharedH");
    let c1 = ColorSpec::Argb(0xFF00_7700);
    let c2 = ColorSpec::Argb(0xFF77_0077);
    wb.set_range_border_preset(
        "SharedH",
        rect("B2:B2"),
        BorderPreset::BottomEdge,
        BorderKind::Thick,
        c1,
    )
    .unwrap();
    wb.set_range_border_preset(
        "SharedH",
        rect("B3:B3"),
        BorderPreset::TopEdge,
        BorderKind::Double,
        c2,
    )
    .unwrap();

    let eff_top = wb
        .get_effective_cell_border("SharedH", addr("B2"), CellSide::Bottom)
        .unwrap();
    let eff_bot = wb
        .get_effective_cell_border("SharedH", addr("B3"), CellSide::Top)
        .unwrap();
    assert_eq!(eff_top.kind, Some(BorderKind::Double));
    assert_eq!(eff_bot.kind, Some(BorderKind::Double));
    assert_eq!(eff_top, eff_bot);
}

#[test]
fn three_sheet_dependency_chain_hop_1_insert_rows_on_origin_maintains_exact_kpi_and_roundtrips() {
    let mut wb = WorkbookEngine::new("S1");
    wb.add_sheet("S2");
    wb.add_sheet("S3");

    wb.set("S1", "B2", 120.0).unwrap();
    wb.set("S1", "B3", 180.0).unwrap();
    wb.set("S1", "B4", 300.0).unwrap();
    wb.set("S2", "C3", Formula("=SUM(S1!B2:B4)*1.5")).unwrap();
    wb.set("S2", "C4", Formula("=AVERAGE(S1!B2:B4)")).unwrap();
    wb.set("S3", "D5", Formula("=S2!C3 + S2!C4")).unwrap();
    assert_num(&wb, "S3", "D5", 1100.0);

    wb.rename_sheet("S1", r#"RawInputs"#).unwrap();
    wb.rename_sheet("S2", r#"StageCalc"#).unwrap();
    wb.rename_sheet("S3", r#"FinalKPI"#).unwrap();
    wb.insert_rows(r#"RawInputs"#, 1, 3).unwrap();
    wb.insert_cols(r#"StageCalc"#, 2, 2).unwrap();
    wb.reorder_sheet(r#"FinalKPI"#, 0).unwrap();

    assert_num(&wb, r#"FinalKPI"#, "D5", 1100.0);
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, r#"FinalKPI"#, "D5", 1100.0);
}

#[test]
fn three_sheet_dependency_chain_hop_2_insert_rows_on_middle_maintains_exact_kpi_and_roundtrips() {
    let mut wb = WorkbookEngine::new("S1");
    wb.add_sheet("S2");
    wb.add_sheet("S3");

    wb.set("S1", "B2", 120.0).unwrap();
    wb.set("S1", "B3", 180.0).unwrap();
    wb.set("S1", "B4", 300.0).unwrap();
    wb.set("S2", "C3", Formula("=SUM(S1!B2:B4)*1.5")).unwrap();
    wb.set("S2", "C4", Formula("=AVERAGE(S1!B2:B4)")).unwrap();
    wb.set("S3", "D5", Formula("=S2!C3 + S2!C4")).unwrap();
    assert_num(&wb, "S3", "D5", 1100.0);

    wb.rename_sheet("S1", r#"Inputs_A"#).unwrap();
    wb.rename_sheet("S2", r#"Mid_Model"#).unwrap();
    wb.rename_sheet("S3", r#"Exec_Out"#).unwrap();
    wb.insert_rows(r#"Inputs_A"#, 2, 2).unwrap();
    wb.insert_cols(r#"Mid_Model"#, 2, 2).unwrap();
    wb.reorder_sheet(r#"Exec_Out"#, 1).unwrap();

    assert_num(&wb, r#"Exec_Out"#, "D5", 1100.0);
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, r#"Exec_Out"#, "D5", 1100.0);
}

#[test]
fn three_sheet_dependency_chain_hop_3_rename_with_spaces_and_reorder_maintains_exact_kpi_and_roundtrips(
) {
    let mut wb = WorkbookEngine::new("S1");
    wb.add_sheet("S2");
    wb.add_sheet("S3");

    wb.set("S1", "B2", 120.0).unwrap();
    wb.set("S1", "B3", 180.0).unwrap();
    wb.set("S1", "B4", 300.0).unwrap();
    wb.set("S2", "C3", Formula("=SUM(S1!B2:B4)*1.5")).unwrap();
    wb.set("S2", "C4", Formula("=AVERAGE(S1!B2:B4)")).unwrap();
    wb.set("S3", "D5", Formula("=S2!C3 + S2!C4")).unwrap();
    assert_num(&wb, "S3", "D5", 1100.0);

    wb.rename_sheet("S1", r#"FY 26 Raw"#).unwrap();
    wb.rename_sheet("S2", r#"FY 26 Bridge"#).unwrap();
    wb.rename_sheet("S3", r#"FY 26 Summary"#).unwrap();
    wb.insert_rows(r#"FY 26 Raw"#, 3, 4).unwrap();
    wb.insert_cols(r#"FY 26 Bridge"#, 2, 2).unwrap();
    wb.reorder_sheet(r#"FY 26 Summary"#, 2).unwrap();

    assert_num(&wb, r#"FY 26 Summary"#, "D5", 1100.0);
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, r#"FY 26 Summary"#, "D5", 1100.0);
}

#[test]
fn three_sheet_dependency_chain_hop_4_apostrophe_sheet_names_and_shifts_maintains_exact_kpi_and_roundtrips(
) {
    let mut wb = WorkbookEngine::new("S1");
    wb.add_sheet("S2");
    wb.add_sheet("S3");

    wb.set("S1", "B2", 120.0).unwrap();
    wb.set("S1", "B3", 180.0).unwrap();
    wb.set("S1", "B4", 300.0).unwrap();
    wb.set("S2", "C3", Formula("=SUM(S1!B2:B4)*1.5")).unwrap();
    wb.set("S2", "C4", Formula("=AVERAGE(S1!B2:B4)")).unwrap();
    wb.set("S3", "D5", Formula("=S2!C3 + S2!C4")).unwrap();
    assert_num(&wb, "S3", "D5", 1100.0);

    wb.rename_sheet("S1", r#"Team's Raw"#).unwrap();
    wb.rename_sheet("S2", r#"Team's Calc"#).unwrap();
    wb.rename_sheet("S3", r#"Team's Board"#).unwrap();
    wb.insert_rows(r#"Team's Raw"#, 1, 5).unwrap();
    wb.insert_cols(r#"Team's Calc"#, 2, 2).unwrap();
    wb.reorder_sheet(r#"Team's Board"#, 0).unwrap();

    assert_num(&wb, r#"Team's Board"#, "D5", 1100.0);
    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, r#"Team's Board"#, "D5", 1100.0);
}
