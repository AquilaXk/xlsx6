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

use xlsx6_edit::clipboard::{encode_rfc4180_delimited, parse_rfc4180_delimited};
use xlsx6_edit::defined_names::validate_excel_defined_name_identifier;
use xlsx6_edit::geometry::{
    col_width_chars_to_px, px_to_col_width_chars, row_height_pt_to_px, HitTestRegion,
    ViewportConfig,
};
use xlsx6_edit::links::ResolvedInternalLink;
use xlsx6_edit::sequence_detector::{is_date_formatted_code, ols_linear_fit};
use xlsx6_edit::{
    CellInput, CellNote, DataValidationRule, FillAxisDirection, FillSeriesMode, Formula,
    PasteMathOp, PasteMode, PasteSpecialOptions, TableTotalsFn, ThreadedReply, WorkbookEngine,
};
use xlsx6_grid::{
    CellAddr, CellIsOperator, CellRect, CellValue, ColorSpec, DefinedNameRecord, FillSpec,
    HyperlinkSpec, Sqref, Style,
};

fn addr(a1: &str) -> CellAddr {
    CellAddr::from_a1(a1).unwrap()
}

fn rect(spec: &str) -> CellRect {
    CellRect::from_a1_range(spec).unwrap()
}

fn assert_num(wb: &WorkbookEngine, sheet: &str, a1: &str, expected: f64) {
    match wb.get(sheet, a1).unwrap() {
        CellValue::Number(v) => assert!(
            (v - expected).abs() < 1e-8,
            "at {}!{}: expected {}, got {}",
            sheet,
            a1,
            expected,
            v
        ),
        other => panic!(
            "at {}!{}: expected Number({}), got {:?}",
            sheet, a1, expected, other
        ),
    }
}

#[test]
fn rfc4180_delimited_codec_handles_quotes_embedded_commas_newlines_and_tsv() {
    let raw =
        "Name,Note,Amount\r\n\"Kim, Jin\",\"Line1\nLine2\",1250.5\r\n\"Quote \"\"A\"\"\",Plain,0";
    let parsed = parse_rfc4180_delimited(raw, ',');
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[1][0], "Kim, Jin");
    assert_eq!(parsed[1][1], "Line1\nLine2");
    assert_eq!(parsed[2][0], "Quote \"A\"");

    let encoded = encode_rfc4180_delimited(&parsed, ',');
    let reparsed = parse_rfc4180_delimited(&encoded, ',');
    assert_eq!(reparsed, parsed);

    let tsv = encode_rfc4180_delimited(&parsed, '\t');
    assert_eq!(parse_rfc4180_delimited(&tsv, '\t'), parsed);
}

#[test]
fn paste_mode_all_copies_formula_style_and_value() {
    let mut wb = WorkbookEngine::new("Clip");
    let mut st = Style::default();
    st.font.bold = true;
    st.num_fmt = Some("#,##0.00".to_owned());
    st.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));
    wb.set("Clip", "A1", 500.0).unwrap();
    wb.set("Clip", "A2", 1000.0).unwrap();
    wb.set_styled("Clip", "A3", Formula("=A1+A2"), &st).unwrap();
    wb.set("Clip", "D1", 500.0).unwrap();
    wb.set("Clip", "D2", 1000.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Clip", rect("A3:A3")).unwrap();
    wb.paste_clipboard(
        "Clip",
        addr("D3"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();

    assert!(wb.raw_formula("Clip", "D3").unwrap().is_some());
    assert!(wb.cell_style("Clip", "D3").unwrap().font.bold);
    assert_eq!(
        wb.get_formatted_cell("Clip", "D3").unwrap().text,
        "1,500.00"
    );
}

#[test]
fn paste_mode_values_only_strips_formula_and_style() {
    let mut wb = WorkbookEngine::new("Clip");
    let mut st = Style::default();
    st.font.bold = true;
    st.num_fmt = Some("#,##0.00".to_owned());
    st.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));
    wb.set("Clip", "A1", 500.0).unwrap();
    wb.set("Clip", "A2", 1000.0).unwrap();
    wb.set_styled("Clip", "A3", Formula("=A1+A2"), &st).unwrap();
    wb.set("Clip", "D1", 500.0).unwrap();
    wb.set("Clip", "D2", 1000.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Clip", rect("A3:A3")).unwrap();
    wb.paste_clipboard(
        "Clip",
        addr("D3"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::ValuesOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();

    assert!(!(wb.raw_formula("Clip", "D3").unwrap().is_some()));
    assert!(!(wb.cell_style("Clip", "D3").unwrap().font.bold));
    assert_eq!(wb.get_formatted_cell("Clip", "D3").unwrap().text, "1500");
}

#[test]
fn paste_mode_formulas_only_displaces_ast_without_style() {
    let mut wb = WorkbookEngine::new("Clip");
    let mut st = Style::default();
    st.font.bold = true;
    st.num_fmt = Some("#,##0.00".to_owned());
    st.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));
    wb.set("Clip", "A1", 500.0).unwrap();
    wb.set("Clip", "A2", 1000.0).unwrap();
    wb.set_styled("Clip", "A3", Formula("=A1+A2"), &st).unwrap();
    wb.set("Clip", "D1", 500.0).unwrap();
    wb.set("Clip", "D2", 1000.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Clip", rect("A3:A3")).unwrap();
    wb.paste_clipboard(
        "Clip",
        addr("D3"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::FormulasOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();

    assert!(wb.raw_formula("Clip", "D3").unwrap().is_some());
    assert!(!(wb.cell_style("Clip", "D3").unwrap().font.bold));
    assert_eq!(wb.get_formatted_cell("Clip", "D3").unwrap().text, "1500");
}

#[test]
fn paste_mode_formats_only_applies_style_keeping_blank_value() {
    let mut wb = WorkbookEngine::new("Clip");
    let mut st = Style::default();
    st.font.bold = true;
    st.num_fmt = Some("#,##0.00".to_owned());
    st.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));
    wb.set("Clip", "A1", 500.0).unwrap();
    wb.set("Clip", "A2", 1000.0).unwrap();
    wb.set_styled("Clip", "A3", Formula("=A1+A2"), &st).unwrap();
    wb.set("Clip", "D1", 500.0).unwrap();
    wb.set("Clip", "D2", 1000.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Clip", rect("A3:A3")).unwrap();
    wb.paste_clipboard(
        "Clip",
        addr("D3"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::FormatsOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();

    assert!(!(wb.raw_formula("Clip", "D3").unwrap().is_some()));
    assert!(wb.cell_style("Clip", "D3").unwrap().font.bold);
    assert_eq!(wb.get_formatted_cell("Clip", "D3").unwrap().text, "");
}

#[test]
fn paste_mode_all_except_borders_copies_fill_and_formula() {
    let mut wb = WorkbookEngine::new("Clip");
    let mut st = Style::default();
    st.font.bold = true;
    st.num_fmt = Some("#,##0.00".to_owned());
    st.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));
    wb.set("Clip", "A1", 500.0).unwrap();
    wb.set("Clip", "A2", 1000.0).unwrap();
    wb.set_styled("Clip", "A3", Formula("=A1+A2"), &st).unwrap();
    wb.set("Clip", "D1", 500.0).unwrap();
    wb.set("Clip", "D2", 1000.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Clip", rect("A3:A3")).unwrap();
    wb.paste_clipboard(
        "Clip",
        addr("D3"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::AllExceptBorders,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();

    assert!(wb.raw_formula("Clip", "D3").unwrap().is_some());
    assert!(wb.cell_style("Clip", "D3").unwrap().font.bold);
    assert_eq!(
        wb.get_formatted_cell("Clip", "D3").unwrap().text,
        "1,500.00"
    );
}

#[test]
fn paste_mode_values_and_number_formats_keeps_numfmt_only() {
    let mut wb = WorkbookEngine::new("Clip");
    let mut st = Style::default();
    st.font.bold = true;
    st.num_fmt = Some("#,##0.00".to_owned());
    st.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));
    wb.set("Clip", "A1", 500.0).unwrap();
    wb.set("Clip", "A2", 1000.0).unwrap();
    wb.set_styled("Clip", "A3", Formula("=A1+A2"), &st).unwrap();
    wb.set("Clip", "D1", 500.0).unwrap();
    wb.set("Clip", "D2", 1000.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Clip", rect("A3:A3")).unwrap();
    wb.paste_clipboard(
        "Clip",
        addr("D3"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::ValuesAndNumberFormats,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();

    assert!(!(wb.raw_formula("Clip", "D3").unwrap().is_some()));
    assert!(!(wb.cell_style("Clip", "D3").unwrap().font.bold));
    assert_eq!(
        wb.get_formatted_cell("Clip", "D3").unwrap().text,
        "1,500.00"
    );
}

#[test]
fn paste_mode_formulas_and_number_formats_keeps_formula_and_numfmt() {
    let mut wb = WorkbookEngine::new("Clip");
    let mut st = Style::default();
    st.font.bold = true;
    st.num_fmt = Some("#,##0.00".to_owned());
    st.fill = FillSpec::Solid(ColorSpec::Argb(0xFFD9_E1F2));
    wb.set("Clip", "A1", 500.0).unwrap();
    wb.set("Clip", "A2", 1000.0).unwrap();
    wb.set_styled("Clip", "A3", Formula("=A1+A2"), &st).unwrap();
    wb.set("Clip", "D1", 500.0).unwrap();
    wb.set("Clip", "D2", 1000.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Clip", rect("A3:A3")).unwrap();
    wb.paste_clipboard(
        "Clip",
        addr("D3"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::FormulasAndNumberFormats,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();

    assert!(wb.raw_formula("Clip", "D3").unwrap().is_some());
    assert!(!(wb.cell_style("Clip", "D3").unwrap().font.bold));
    assert_eq!(
        wb.get_formatted_cell("Clip", "D3").unwrap().text,
        "1,500.00"
    );
}

#[test]
fn paste_math_add_accumulates_into_destination() {
    let mut wb = WorkbookEngine::new("MathClip");
    wb.set("MathClip", "A1", 25.0).unwrap();
    wb.set("MathClip", "C1", 100.0).unwrap();
    let payload = wb
        .copy_range_to_clipboard("MathClip", rect("A1:A1"))
        .unwrap();
    wb.paste_clipboard(
        "MathClip",
        addr("C1"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::ValuesOnly,
            math_op: PasteMathOp::Add,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_num(&wb, "MathClip", "C1", 125.0);
}

#[test]
fn paste_math_subtract_deducts_from_destination() {
    let mut wb = WorkbookEngine::new("MathClip");
    wb.set("MathClip", "A1", 25.0).unwrap();
    wb.set("MathClip", "C1", 100.0).unwrap();
    let payload = wb
        .copy_range_to_clipboard("MathClip", rect("A1:A1"))
        .unwrap();
    wb.paste_clipboard(
        "MathClip",
        addr("C1"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::ValuesOnly,
            math_op: PasteMathOp::Subtract,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_num(&wb, "MathClip", "C1", 75.0);
}

#[test]
fn paste_math_multiply_scales_destination() {
    let mut wb = WorkbookEngine::new("MathClip");
    wb.set("MathClip", "A1", 1.5).unwrap();
    wb.set("MathClip", "C1", 100.0).unwrap();
    let payload = wb
        .copy_range_to_clipboard("MathClip", rect("A1:A1"))
        .unwrap();
    wb.paste_clipboard(
        "MathClip",
        addr("C1"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::ValuesOnly,
            math_op: PasteMathOp::Multiply,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_num(&wb, "MathClip", "C1", 150.0);
}

#[test]
fn paste_math_divide_ratios_destination() {
    let mut wb = WorkbookEngine::new("MathClip");
    wb.set("MathClip", "A1", 4.0).unwrap();
    wb.set("MathClip", "C1", 100.0).unwrap();
    let payload = wb
        .copy_range_to_clipboard("MathClip", rect("A1:A1"))
        .unwrap();
    wb.paste_clipboard(
        "MathClip",
        addr("C1"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::ValuesOnly,
            math_op: PasteMathOp::Divide,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_num(&wb, "MathClip", "C1", 25.0);
}

#[test]
fn paste_transpose_and_skip_blanks_and_column_widths_preserve_invariants() {
    let mut wb = WorkbookEngine::new("Trans");
    let sid = wb.sheet_id("Trans").unwrap();
    wb.set_col_width(sid, 1, 1, 24.0);
    wb.set_col_width(sid, 2, 2, 18.0);
    wb.set("Trans", "A1", 10.0).unwrap();
    wb.set("Trans", "B1", 20.0).unwrap();
    wb.set("Trans", "A2", 30.0).unwrap();

    let payload = wb.copy_range_to_clipboard("Trans", rect("A1:B2")).unwrap();
    wb.set("Trans", "E6", 999.0).unwrap();
    let out_rect = wb
        .paste_clipboard(
            "Trans",
            addr("D5"),
            &payload,
            PasteSpecialOptions {
                mode: PasteMode::ValuesOnly,
                math_op: PasteMathOp::None,
                skip_blanks: true,
                transpose: true,
            },
        )
        .unwrap();
    assert_eq!(out_rect, rect("D5:E6"));
    assert_num(&wb, "Trans", "D5", 10.0);
    assert_num(&wb, "Trans", "D6", 20.0);
    assert_num(&wb, "Trans", "E5", 30.0);
    assert_num(&wb, "Trans", "E6", 999.0);

    wb.paste_clipboard(
        "Trans",
        addr("G1"),
        &payload,
        PasteSpecialOptions {
            mode: PasteMode::ColumnWidthsOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
}

#[test]
fn export_and_import_delimited_csv_roundtrips_types_and_display_formats() {
    let mut wb = WorkbookEngine::new("CsvIO");
    wb.set("CsvIO", "A1", "SKU").unwrap();
    wb.set("CsvIO", "B1", "Price").unwrap();
    wb.set("CsvIO", "C1", "InStock").unwrap();
    wb.set("CsvIO", "A2", "A-100").unwrap();
    wb.set("CsvIO", "B2", 49.95).unwrap();
    wb.set("CsvIO", "C2", true).unwrap();

    let csv = wb
        .export_range_delimited("CsvIO", rect("A1:C2"), ',', false)
        .unwrap();
    wb.add_sheet("Imported");
    let target = wb
        .import_delimited_into_sheet("Imported", addr("B3"), &csv, ',')
        .unwrap();
    assert_eq!(target, rect("B3:D4"));
    assert_eq!(
        wb.get("Imported", "B4").unwrap(),
        CellValue::Text("A-100".to_owned())
    );
    assert_num(&wb, "Imported", "C4", 49.95);
    assert_eq!(wb.get("Imported", "D4").unwrap(), CellValue::Bool(true));
}

#[test]
fn cut_paste_range_relocates_source_and_rewrites_external_observer_formulas() {
    let mut wb = WorkbookEngine::new("CutSrc");
    wb.add_sheet("CutDst");
    wb.set("CutSrc", "B2", 15.0).unwrap();
    wb.set("CutSrc", "B3", 25.0).unwrap();
    wb.set("CutSrc", "B4", 60.0).unwrap();
    wb.set("CutSrc", "E1", Formula("=SUM(B2:B4)")).unwrap();
    assert_num(&wb, "CutSrc", "E1", 100.0);

    let digest0 = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("CutSrc", rect("B2:B4"), "CutSrc", addr("D6"))
        .unwrap();
    assert_eq!(wb.get("CutSrc", "B2").unwrap(), CellValue::Blank);
    assert_num(&wb, "CutSrc", "D6", 15.0);
    assert_eq!(
        wb.formula_text_canonical_a1("CutSrc", "E1")
            .unwrap()
            .as_deref(),
        Some("=SUM(D6:D8)")
    );
    assert_num(&wb, "CutSrc", "E1", 100.0);

    wb.cut_paste_range("CutSrc", rect("D6:D8"), "CutDst", addr("C3"))
        .unwrap();
    assert_num(&wb, "CutSrc", "E1", 100.0);
    assert_num(&wb, "CutDst", "C5", 60.0);

    assert!(wb.undo());
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), digest0);
}

#[test]
fn autofill_linear_step_5_down() {
    let mut wb = WorkbookEngine::new("Fill");
    wb.set("Fill", "A1", 10.0).unwrap();
    wb.set("Fill", "A2", 15.0).unwrap();
    wb.autofill_range(
        "Fill",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::Auto,
    )
    .unwrap();
    assert_num(&wb, "Fill", "A3", 20.0);
    assert_num(&wb, "Fill", "A4", 25.0);
    assert_num(&wb, "Fill", "A5", 30.0);
    assert_num(&wb, "Fill", "A6", 35.0);
}

#[test]
fn autofill_linear_negative_step_down() {
    let mut wb = WorkbookEngine::new("Fill");
    wb.set("Fill", "A1", 100.0).unwrap();
    wb.set("Fill", "A2", 90.0).unwrap();
    wb.autofill_range(
        "Fill",
        rect("A1:A2"),
        FillAxisDirection::Down,
        3,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    assert_num(&wb, "Fill", "A3", 80.0);
    assert_num(&wb, "Fill", "A4", 70.0);
    assert_num(&wb, "Fill", "A5", 60.0);
}

#[test]
fn autofill_growth_geometric_doubling() {
    let mut wb = WorkbookEngine::new("Fill");
    wb.set("Fill", "A1", 3.0).unwrap();
    wb.set("Fill", "A2", 6.0).unwrap();
    wb.autofill_range(
        "Fill",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::GrowthTrend,
    )
    .unwrap();
    assert_num(&wb, "Fill", "A3", 12.0);
    assert_num(&wb, "Fill", "A4", 24.0);
    assert_num(&wb, "Fill", "A5", 48.0);
    assert_num(&wb, "Fill", "A6", 96.0);
}

#[test]
fn autofill_copy_cells_repeats_seed_pair() {
    let mut wb = WorkbookEngine::new("Fill");
    wb.set("Fill", "A1", 7.0).unwrap();
    wb.set("Fill", "A2", 11.0).unwrap();
    wb.autofill_range(
        "Fill",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::CopyCells,
    )
    .unwrap();
    assert_num(&wb, "Fill", "A3", 7.0);
    assert_num(&wb, "Fill", "A4", 11.0);
    assert_num(&wb, "Fill", "A5", 7.0);
    assert_num(&wb, "Fill", "A6", 11.0);
}

#[test]
fn autofill_ols_three_point_trend() {
    let mut wb = WorkbookEngine::new("Fill");
    wb.set("Fill", "A1", 10.0).unwrap();
    wb.set("Fill", "A2", 20.0).unwrap();
    wb.set("Fill", "A3", 30.0).unwrap();
    wb.autofill_range(
        "Fill",
        rect("A1:A3"),
        FillAxisDirection::Down,
        3,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    assert_num(&wb, "Fill", "A4", 40.0);
    assert_num(&wb, "Fill", "A5", 50.0);
    assert_num(&wb, "Fill", "A6", 60.0);
}

#[test]
fn autofill_text_patterns_quarters_months_weekdays_and_reverse_directions() {
    let mut wb = WorkbookEngine::new("TextFill");
    wb.set("TextFill", "A1", "Q1").unwrap();
    wb.autofill_range(
        "TextFill",
        rect("A1:A1"),
        FillAxisDirection::Down,
        5,
        FillSeriesMode::Auto,
    )
    .unwrap();
    assert_eq!(
        wb.get("TextFill", "A2").unwrap(),
        CellValue::Text("Q2".to_owned())
    );
    assert_eq!(
        wb.get("TextFill", "A4").unwrap(),
        CellValue::Text("Q4".to_owned())
    );
    assert_eq!(
        wb.get("TextFill", "A5").unwrap(),
        CellValue::Text("Q1".to_owned())
    );

    wb.set("TextFill", "B1", "Jan").unwrap();
    wb.autofill_range(
        "TextFill",
        rect("B1:B1"),
        FillAxisDirection::Down,
        3,
        FillSeriesMode::Auto,
    )
    .unwrap();
    assert_eq!(
        wb.get("TextFill", "B2").unwrap(),
        CellValue::Text("Feb".to_owned())
    );
    assert_eq!(
        wb.get("TextFill", "B4").unwrap(),
        CellValue::Text("Apr".to_owned())
    );

    wb.set("TextFill", "C1", "Mon").unwrap();
    wb.autofill_range(
        "TextFill",
        rect("C1:C1"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    assert_eq!(
        wb.get("TextFill", "C2").unwrap(),
        CellValue::Text("Tue".to_owned())
    );
    assert_eq!(
        wb.get("TextFill", "C3").unwrap(),
        CellValue::Text("Wed".to_owned())
    );

    wb.set("TextFill", "D1", "Sprint 10").unwrap();
    wb.autofill_range(
        "TextFill",
        rect("D1:D1"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    assert_eq!(
        wb.get("TextFill", "D2").unwrap(),
        CellValue::Text("Sprint 11".to_owned())
    );
    assert_eq!(
        wb.get("TextFill", "D3").unwrap(),
        CellValue::Text("Sprint 12".to_owned())
    );

    wb.set("TextFill", "F5", 20.0).unwrap();
    wb.set("TextFill", "F6", 30.0).unwrap();
    wb.autofill_range(
        "TextFill",
        rect("F5:F6"),
        FillAxisDirection::Up,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    assert_num(&wb, "TextFill", "F4", 10.0);
    assert_num(&wb, "TextFill", "F3", 0.0);

    wb.set("TextFill", "H2", 100.0).unwrap();
    wb.set("TextFill", "I2", 150.0).unwrap();
    wb.autofill_range(
        "TextFill",
        rect("H2:I2"),
        FillAxisDirection::Left,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    assert_num(&wb, "TextFill", "G2", 50.0);
    assert_num(&wb, "TextFill", "F2", 0.0);
}

#[test]
fn autofill_date_modes_weekday_month_year_and_fill_down_fill_right_formulas() {
    assert!(is_date_formatted_code(Some("yyyy-mm-dd")));
    assert!(!is_date_formatted_code(Some("#,##0.00")));
    let (intercept, slope) = ols_linear_fit(&[(0.0, 5.0), (1.0, 8.0), (2.0, 11.0)]);
    assert!((slope - 3.0).abs() < 1e-12 && (intercept - 5.0).abs() < 1e-12);

    let mut wb = WorkbookEngine::new("Dates");
    let mut date_st = Style::default();
    date_st.num_fmt = Some("yyyy-mm-dd".to_owned());
    let jan_31_2025 =
        xlsx6_grid::ymd_to_serial_with_system(2025, 1, 31, wb.date_system()).unwrap() as f64;
    wb.set_styled("Dates", "A1", jan_31_2025, &date_st).unwrap();
    wb.autofill_range(
        "Dates",
        rect("A1:A1"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::DateMonth,
    )
    .unwrap();
    assert_eq!(
        wb.get_formatted_cell("Dates", "A2").unwrap().text,
        "2025-02-28"
    );
    assert_eq!(
        wb.get_formatted_cell("Dates", "A3").unwrap().text,
        "2025-03-31"
    );

    let fri = xlsx6_grid::ymd_to_serial_with_system(2026, 1, 2, wb.date_system()).unwrap() as f64;
    wb.set_styled("Dates", "B1", fri, &date_st).unwrap();
    wb.autofill_range(
        "Dates",
        rect("B1:B1"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::DateWeekday,
    )
    .unwrap();
    assert_eq!(
        wb.get_formatted_cell("Dates", "B2").unwrap().text,
        "2026-01-05"
    );
    assert_eq!(
        wb.get_formatted_cell("Dates", "B3").unwrap().text,
        "2026-01-06"
    );

    wb.set_styled("Dates", "C1", jan_31_2025, &date_st).unwrap();
    wb.autofill_range(
        "Dates",
        rect("C1:C1"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::DateYear,
    )
    .unwrap();
    assert_eq!(
        wb.get_formatted_cell("Dates", "C2").unwrap().text,
        "2026-01-31"
    );
    assert_eq!(
        wb.get_formatted_cell("Dates", "C3").unwrap().text,
        "2027-01-31"
    );

    wb.set("Dates", "E1", 10.0).unwrap();
    wb.set("Dates", "E2", 20.0).unwrap();
    wb.set("Dates", "E3", 30.0).unwrap();
    wb.set("Dates", "F1", Formula("=E1*4")).unwrap();
    wb.fill_down("Dates", rect("F1:F3")).unwrap();
    assert_num(&wb, "Dates", "F2", 80.0);
    assert_num(&wb, "Dates", "F3", 120.0);

    wb.set("Dates", "G5", 7.0).unwrap();
    wb.set("Dates", "H5", 9.0).unwrap();
    wb.set("Dates", "G6", Formula("=G5+100")).unwrap();
    wb.fill_right("Dates", rect("G6:H6")).unwrap();
    assert_num(&wb, "Dates", "H6", 109.0);
}

#[test]
fn defined_names_validation_upsert_scoped_rename_everywhere_and_delete() {
    assert!(validate_excel_defined_name_identifier("Discount_Rate").is_ok());
    assert!(validate_excel_defined_name_identifier("_FY2026.Base").is_ok());
    assert!(validate_excel_defined_name_identifier("A1").is_err());
    assert!(validate_excel_defined_name_identifier("XFD1048576").is_err());
    assert!(validate_excel_defined_name_identifier("R1C1").is_err());
    assert!(validate_excel_defined_name_identifier("123Bad").is_err());
    assert!(validate_excel_defined_name_identifier("Has Space").is_err());

    let mut wb = WorkbookEngine::new("Pricing");
    wb.upsert_defined_name_record(DefinedNameRecord::new("TaxRate", "0.15"))
        .unwrap();
    wb.set("Pricing", "A1", 200.0).unwrap();
    wb.set("Pricing", "B1", Formula("=A1*(1+TaxRate)")).unwrap();
    assert_num(&wb, "Pricing", "B1", 230.0);

    wb.rename_defined_name_everywhere("TaxRate", "GstRate", None)
        .unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Pricing", "B1")
            .unwrap()
            .as_deref(),
        Some("=A1*(1+GstRate)")
    );
    assert_num(&wb, "Pricing", "B1", 230.0);

    assert!(wb.delete_defined_name_record("GstRate", None).unwrap());
}

#[test]
fn structured_tables_lifecycle_create_totals_rename_resize_and_delete() {
    for (tfn, code) in [
        (TableTotalsFn::None, None),
        (TableTotalsFn::Sum, Some(109)),
        (TableTotalsFn::Average, Some(101)),
        (TableTotalsFn::Count, Some(103)),
        (TableTotalsFn::CountNums, Some(102)),
        (TableTotalsFn::Max, Some(104)),
        (TableTotalsFn::Min, Some(105)),
        (TableTotalsFn::StdDev, Some(107)),
        (TableTotalsFn::Var, Some(110)),
    ] {
        assert_eq!(tfn.subtotal_code(), code);
    }

    let mut wb = WorkbookEngine::new("Orders");
    wb.set("Orders", "A1", "Item").unwrap();
    wb.set("Orders", "B1", "Qty").unwrap();
    wb.set("Orders", "C1", "UnitPrice").unwrap();
    wb.set("Orders", "D1", "LineTotal").unwrap();

    wb.set("Orders", "A2", "SSD").unwrap();
    wb.set("Orders", "B2", 3.0).unwrap();
    wb.set("Orders", "C2", 120.0).unwrap();
    wb.set("Orders", "D2", 360.0).unwrap();
    wb.set("Orders", "A3", "RAM").unwrap();
    wb.set("Orders", "B3", 4.0).unwrap();
    wb.set("Orders", "C3", 80.0).unwrap();
    wb.set("Orders", "D3", 320.0).unwrap();

    let tid = wb
        .create_table_from_range("Orders", "OrderTbl", rect("A1:D3"), true)
        .unwrap();
    assert!(tid >= 1);
    assert!(wb
        .set_table_calculated_column("MissingTbl", 3, "=1")
        .is_err());

    wb.set("Orders", "F1", Formula("=SUM(OrderTbl[LineTotal])"))
        .unwrap();
    assert_num(&wb, "Orders", "F1", 680.0);

    wb.rename_table_everywhere("OrderTbl", "SalesLedger")
        .unwrap();
    let f_after = wb
        .formula_text_canonical_a1("Orders", "F1")
        .unwrap()
        .unwrap();
    assert!(f_after.contains("SalesLedger"), "got {}", f_after);
    assert_num(&wb, "Orders", "F1", 680.0);

    wb.set("Orders", "A4", "NIC").unwrap();
    wb.set("Orders", "B4", 2.0).unwrap();
    wb.set("Orders", "C4", 50.0).unwrap();
    wb.set("Orders", "D4", 100.0).unwrap();
    wb.resize_table("SalesLedger", rect("A1:D4")).unwrap();
    assert_num(&wb, "Orders", "F1", 780.0);

    wb.set_table_totals_row("SalesLedger", true, &[(3, TableTotalsFn::Sum)])
        .unwrap();
    assert_num(&wb, "Orders", "D5", 780.0);

    assert!(wb.delete_table("SalesLedger").unwrap());
    assert!(wb.tables().is_empty());
}

#[test]
fn hyperlinks_external_and_internal_resolution_styling_and_removal() {
    let mut wb = WorkbookEngine::new("Nav");
    wb.add_sheet("Targets");
    wb.upsert_defined_name_record(DefinedNameRecord::new("KpiAnchor", "Targets!$C$5"))
        .unwrap();

    let mut ext = HyperlinkSpec::external(rect("A2:A2"), "https://rust-lang.org");
    ext.display = Some("Rust Home".to_owned());
    ext.tooltip = Some("Open Rust".to_owned());
    wb.set_hyperlink("Nav", ext, true).unwrap();

    assert_eq!(
        wb.get("Nav", "A2").unwrap(),
        CellValue::Text("Rust Home".to_owned())
    );
    assert!(wb.cell_style("Nav", "A2").unwrap().font.underline);
    assert!(wb.hyperlink_at("Nav", "A2").unwrap().is_some());

    let int_link = HyperlinkSpec::internal(rect("A3:A3"), "Targets!B4:D6");
    wb.set_hyperlink("Nav", int_link, false).unwrap();
    let resolved = wb
        .resolve_internal_hyperlink("Nav", "Targets!B4:D6")
        .unwrap()
        .unwrap();
    let target_sid = wb.sheet_id("Targets").unwrap();
    assert_eq!(
        resolved,
        ResolvedInternalLink::CellOrRange {
            sheet: target_sid,
            rect: rect("B4:D6"),
        }
    );

    let removed = wb.remove_hyperlinks_in_range("Nav", rect("A2:A3")).unwrap();
    assert_eq!(removed, 2);
    assert!(wb.hyperlink_at("Nav", "A2").unwrap().is_none());
}

#[test]
fn data_validations_list_range_numeric_and_custom_formula_verdicts() {
    let mut wb = WorkbookEngine::new("Valid");
    wb.set("Valid", "Z1", "Draft").unwrap();
    wb.set("Valid", "Z2", "Review").unwrap();
    wb.set("Valid", "Z3", "Approved").unwrap();

    wb.add_data_validation(
        "Valid",
        DataValidationRule::list(Sqref::from_sqref_str("A2:A5").unwrap(), "=Z1:Z3"),
    )
    .unwrap();
    let items = wb
        .resolve_validation_dropdown_items("Valid", "A3")
        .unwrap()
        .unwrap();
    assert_eq!(items, vec!["Draft", "Review", "Approved"]);
    assert!(wb
        .validate_candidate_input("Valid", "A3", "Approved")
        .unwrap()
        .is_valid());
    assert!(!wb
        .validate_candidate_input("Valid", "A3", "Rejected")
        .unwrap()
        .is_valid());

    wb.add_data_validation(
        "Valid",
        DataValidationRule::numeric_range(
            Sqref::from_sqref_str("B2:B5").unwrap(),
            true,
            CellIsOperator::Between,
            "10",
            Some("100".to_owned()),
        ),
    )
    .unwrap();
    assert!(wb
        .validate_candidate_input("Valid", "B2", "50")
        .unwrap()
        .is_valid());
    assert!(!wb
        .validate_candidate_input("Valid", "B2", "5")
        .unwrap()
        .is_valid());
    assert!(!wb
        .validate_candidate_input("Valid", "B2", "25.5")
        .unwrap()
        .is_valid());

    wb.set("Valid", "C1", 100.0).unwrap();
    wb.add_data_validation(
        "Valid",
        DataValidationRule::custom_formula(Sqref::from_sqref_str("C2:C2").unwrap(), "=C2<=C1"),
    )
    .unwrap();
    assert!(wb
        .validate_candidate_input("Valid", "C2", "80")
        .unwrap()
        .is_valid());
    assert!(!wb
        .validate_candidate_input("Valid", "C2", "150")
        .unwrap()
        .is_valid());

    assert_eq!(
        wb.clear_data_validations_in_range("Valid", rect("A1:C10"))
            .unwrap(),
        3
    );
}

#[test]
fn threaded_cell_notes_reply_resolve_and_remove_lifecycle() {
    let mut wb = WorkbookEngine::new("Notes");
    wb.set_cell_note(
        "Notes",
        "B4",
        CellNote::plain("Alice", "Initial assumption"),
    )
    .unwrap();
    assert!(wb
        .reply_to_cell_note(
            "Notes",
            "B4",
            ThreadedReply {
                author: "Bob".to_owned(),
                text: "Confirmed with finance".to_owned(),
                created_utc_serial: 46000.5,
            },
        )
        .unwrap());
    assert!(wb.set_cell_note_resolved("Notes", "B4", true).unwrap());

    let note = wb.cell_note("Notes", "B4").unwrap().unwrap();
    assert_eq!(note.author, "Alice");
    assert!(note.resolved);
    assert_eq!(note.replies.len(), 1);
    assert_eq!(note.replies[0].author, "Bob");

    assert!(wb.remove_cell_note("Notes", "B4").unwrap());
    assert!(wb.cell_note("Notes", "B4").unwrap().is_none());
}

#[test]
fn row_and_col_outlines_collapse_hiding_print_area_breaks_and_pagination() {
    let mut wb = WorkbookEngine::new("Outline");
    for r in 1u32..=30 {
        for c in 1u16..=8 {
            wb.set("Outline", (r, c), (r as f64) * (c as f64)).unwrap();
        }
    }
    wb.group_rows("Outline", 3, 8).unwrap();
    wb.group_rows("Outline", 4, 6).unwrap();
    assert_eq!(wb.row_outline_level("Outline", 5).unwrap(), 2);
    assert_eq!(wb.row_outline_level("Outline", 7).unwrap(), 1);

    wb.set_row_group_collapsed("Outline", 3, 8, true).unwrap();
    assert!(wb.is_row_hidden("Outline", 5).unwrap());
    wb.set_row_group_collapsed("Outline", 3, 8, false).unwrap();
    assert!(!wb.is_row_hidden("Outline", 5).unwrap());

    wb.ungroup_rows("Outline", 4, 6).unwrap();
    assert_eq!(wb.row_outline_level("Outline", 5).unwrap(), 1);

    wb.group_cols("Outline", 2, 4).unwrap();
    wb.ungroup_cols("Outline", 2, 4).unwrap();

    wb.set_print_area("Outline", Some(rect("A1:H30"))).unwrap();
    wb.insert_manual_page_break("Outline", Some(15), Some(4))
        .unwrap();
    let tiles = wb.compute_print_pagination("Outline").unwrap();
    assert!(
        tiles.len() >= 4,
        "expected >= 4 paginated tiles, got {}",
        tiles.len()
    );
    assert_eq!(tiles[0].page_number, 1);
    assert_eq!(tiles[0].rect.min_row, 1);
}

#[test]
fn sheet_geometry_pixel_conversions_hit_testing_frozen_panes_scroll_and_autofit() {
    let px = col_width_chars_to_px(10.0, 7.0, 1.0);
    let back = px_to_col_width_chars(px, 7.0, 1.0);
    assert!((back - 10.0).abs() < 0.25);
    assert!((row_height_pt_to_px(15.0, 96.0, 1.0) - 20.0).abs() < 1e-6);

    let mut wb = WorkbookEngine::new("Geom");
    let sid = wb.sheet_id("Geom").unwrap();
    wb.set("Geom", "A1", "Very Long Header Title For AutoFit Check")
        .unwrap();
    wb.set("Geom", "B2", "Line 1\nLine 2\nLine 3").unwrap();
    let mut wrap_st = Style::default();
    wrap_st.wrap_text = true;
    wb.apply_style_rect(sid, rect("B2:B2"), &wrap_st);
    wb.merge_and_style_rect(
        sid,
        rect("C3:D4"),
        CellInput::Value(CellValue::Text("MergedBlock".to_owned())),
        &Style::default(),
    )
    .unwrap();
    wb.freeze_rows_and_cols("Geom", 1, 1).unwrap();

    let fitted_cols = wb.autofit_columns("Geom", 1, 2).unwrap();
    assert!(fitted_cols[0].1 > 20.0);
    let fitted_rows = wb.autofit_rows("Geom", 1, 2).unwrap();
    assert!(fitted_rows[1].1 > fitted_rows[0].1);

    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 100,
        row_header_width_px: 40.0,
        col_header_height_px: 22.0,
        resize_grab_tolerance_px: 4.0,
    };
    let geom = wb.build_sheet_geometry("Geom", cfg, 40, 15).unwrap();
    assert_eq!(
        geom.hit_test_viewport(10.0, 10.0, 0.0, 0.0),
        HitTestRegion::CornerSelectAll
    );

    let c3_box = geom.cell_sheet_rect_px(addr("C3"));
    let hit = geom.hit_test_viewport(40.0 + c3_box.x + 5.0, 22.0 + c3_box.y + 5.0, 0.0, 0.0);
    match hit {
        HitTestRegion::GridCell { merged_master, .. } => {
            assert_eq!(merged_master, Some(rect("C3:D4")))
        }
        other => panic!("expected GridCell on merged block, got {:?}", other),
    }

    let win = geom
        .visible_scrollable_cell_window(0.0, 0.0, 640.0, 400.0)
        .unwrap();
    assert!(win.min_row >= 1 && win.max_row >= 5);
    let (sx, sy) = geom.scroll_offset_to_reveal_cell(addr("M35"), 0.0, 0.0, 320.0, 200.0);
    assert!(sx > 0.0 && sy > 0.0);
}

#[test]
fn copy_paste_formula_shift_down_right() {
    let mut wb = WorkbookEngine::new("Quad");
    wb.add_sheet("Rates");
    wb.set("Rates", "A1", 2.5).unwrap();
    wb.set("Quad", "C3", Formula("=A1+B$1+$A2+$B$2")).unwrap();
    let clip = wb.copy_range_to_clipboard("Quad", rect("C3:C3")).unwrap();
    wb.paste_clipboard(
        "Quad",
        addr("E6"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::FormulasOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Quad", "E6")
            .unwrap()
            .as_deref(),
        Some("=C4+D$1+$A5+$B$2")
    );
}

#[test]
fn copy_paste_formula_shift_up_left() {
    let mut wb = WorkbookEngine::new("Quad");
    wb.add_sheet("Rates");
    wb.set("Rates", "A1", 2.5).unwrap();
    wb.set("Quad", "F8", Formula("=D6+E$5+$C7+$A$1")).unwrap();
    let clip = wb.copy_range_to_clipboard("Quad", rect("F8:F8")).unwrap();
    wb.paste_clipboard(
        "Quad",
        addr("D4"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::FormulasOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Quad", "D4")
            .unwrap()
            .as_deref(),
        Some("=B2+C$5+$C3+$A$1")
    );
}

#[test]
fn copy_paste_formula_shift_same_row_right() {
    let mut wb = WorkbookEngine::new("Quad");
    wb.add_sheet("Rates");
    wb.set("Rates", "A1", 2.5).unwrap();
    wb.set("Quad", "B5", Formula("=SUM(A2:A4)*B$1")).unwrap();
    let clip = wb.copy_range_to_clipboard("Quad", rect("B5:B5")).unwrap();
    wb.paste_clipboard(
        "Quad",
        addr("G5"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::FormulasOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Quad", "G5")
            .unwrap()
            .as_deref(),
        Some("=SUM(F2:F4)*G$1")
    );
}

#[test]
fn copy_paste_formula_shift_same_col_down() {
    let mut wb = WorkbookEngine::new("Quad");
    wb.add_sheet("Rates");
    wb.set("Rates", "A1", 2.5).unwrap();
    wb.set("Quad", "D2", Formula("=AVERAGE(B2:C2)+$D$1"))
        .unwrap();
    let clip = wb.copy_range_to_clipboard("Quad", rect("D2:D2")).unwrap();
    wb.paste_clipboard(
        "Quad",
        addr("D9"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::FormulasOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Quad", "D9")
            .unwrap()
            .as_deref(),
        Some("=AVERAGE(B9:C9)+$D$1")
    );
}

#[test]
fn copy_paste_formula_cross_sheet_anchor_preserved() {
    let mut wb = WorkbookEngine::new("Quad");
    wb.add_sheet("Rates");
    wb.set("Rates", "A1", 2.5).unwrap();
    wb.set("Quad", "C4", Formula("=Rates!$A$1*B4")).unwrap();
    let clip = wb.copy_range_to_clipboard("Quad", rect("C4:C4")).unwrap();
    wb.paste_clipboard(
        "Quad",
        addr("F10"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::FormulasOnly,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    assert_eq!(
        wb.formula_text_canonical_a1("Quad", "F10")
            .unwrap()
            .as_deref(),
        Some("=Rates!$A$1*E10")
    );
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_25pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 25,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_50pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 50,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_75pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 75,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_85pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 85,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_90pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 90,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_100pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 100,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_110pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 110,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_125pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 125,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_150pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 150,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_175pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 175,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_200pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 200,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_250pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 250,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_300pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 300,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_350pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 350,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn geometry_viewport_monotonicity_and_hit_test_at_zoom_400pct() {
    let mut wb = WorkbookEngine::new("ZoomSheet");
    for r in 1u32..=12 {
        for c in 1u16..=8 {
            wb.set("ZoomSheet", (r, c), (r * 10 + c as u32) as f64)
                .unwrap();
        }
    }
    let cfg = ViewportConfig {
        dpi: 96.0,
        zoom_pct: 400,
        row_header_width_px: 42.0,
        col_header_height_px: 24.0,
        resize_grab_tolerance_px: 3.0,
    };
    let geom = wb.build_sheet_geometry("ZoomSheet", cfg, 20, 12).unwrap();
    let mut prev_x = 0.0;
    for c in 1u16..=10 {
        let (x0, w) = geom.col_x_span(c);
        assert!((x0 - prev_x).abs() < 1e-6);
        assert!(w > 0.0);
        prev_x = x0 + w;
    }
    let mut prev_y = 0.0;
    for r in 1u32..=15 {
        let (y0, h) = geom.row_y_span(r);
        assert!((y0 - prev_y).abs() < 1e-6);
        assert!(h > 0.0);
        prev_y = y0 + h;
    }
    let target = addr("E7");
    let box_px = geom.cell_sheet_rect_px(target);
    assert!(box_px.contains_point(
        box_px.x + box_px.width * 0.5,
        box_px.y + box_px.height * 0.5
    ));
    let hit = geom.hit_test_viewport(
        42.0 + box_px.x + box_px.width * 0.5,
        24.0 + box_px.y + box_px.height * 0.5,
        0.0,
        0.0,
    );
    match hit {
        HitTestRegion::GridCell { addr: got, .. } => assert_eq!(got, target),
        other => panic!("unexpected hit region: {:?}", other),
    }
}

#[test]
fn table_autofill_validation_notes_hyperlink_and_delimited_export_case_1() {
    let mut wb = WorkbookEngine::new("Work1");
    wb.set("Work1", "A1", "Product").unwrap();
    wb.set("Work1", "B1", "Units").unwrap();
    wb.set("Work1", "A2", "Row 1").unwrap();
    wb.set("Work1", "A3", "Row 2").unwrap();
    wb.set("Work1", "B2", 120.0).unwrap();
    wb.set("Work1", "B3", 140.0).unwrap();
    wb.autofill_range(
        "Work1",
        rect("A2:A3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    wb.autofill_range(
        "Work1",
        rect("B2:B3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.create_table_from_range("Work1", "TblNorth", rect("A1:B5"), true)
        .unwrap();
    wb.add_data_validation(
        "Work1",
        DataValidationRule::list(
            Sqref::from_sqref_str("A2:A5").unwrap(),
            "Row 1,Row 2,Row 3,Row 4",
        ),
    )
    .unwrap();
    wb.set_hyperlink(
        "Work1",
        HyperlinkSpec::external(rect("D1:D1"), "https://example.com/1"),
        true,
    )
    .unwrap();
    wb.set_cell_note(
        "Work1",
        "B5",
        CellNote::plain("Analyst", "Projected endpoint"),
    )
    .unwrap();
    wb.group_rows("Work1", 2, 5).unwrap();
    wb.set_print_area("Work1", Some(rect("A1:D5"))).unwrap();

    assert_eq!(
        wb.get("Work1", "A5").unwrap(),
        CellValue::Text("Row 4".to_owned())
    );
    assert_num(&wb, "Work1", "B4", 160.0);
    assert_num(&wb, "Work1", "B5", 180.0);
    wb.set("Work1", "E1", Formula("=SUM(TblNorth[Units])"))
        .unwrap();
    assert_num(&wb, "Work1", "E1", 600.0);
    let exported = wb
        .export_range_delimited("Work1", rect("A1:B5"), ',', false)
        .unwrap();
    let grid = parse_rfc4180_delimited(&exported, ',');
    assert_eq!(grid.len(), 5);
    assert_eq!(grid[0][1], "Units");
}

#[test]
fn table_autofill_validation_notes_hyperlink_and_delimited_export_case_2() {
    let mut wb = WorkbookEngine::new("Work2");
    wb.set("Work2", "A1", "Channel").unwrap();
    wb.set("Work2", "B1", "Sales").unwrap();
    wb.set("Work2", "A2", "Row 1").unwrap();
    wb.set("Work2", "A3", "Row 2").unwrap();
    wb.set("Work2", "B2", 250.0).unwrap();
    wb.set("Work2", "B3", 500.0).unwrap();
    wb.autofill_range(
        "Work2",
        rect("A2:A3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    wb.autofill_range(
        "Work2",
        rect("B2:B3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.create_table_from_range("Work2", "TblSouth", rect("A1:B5"), true)
        .unwrap();
    wb.add_data_validation(
        "Work2",
        DataValidationRule::list(
            Sqref::from_sqref_str("A2:A5").unwrap(),
            "Row 1,Row 2,Row 3,Row 4",
        ),
    )
    .unwrap();
    wb.set_hyperlink(
        "Work2",
        HyperlinkSpec::external(rect("D1:D1"), "https://example.com/2"),
        true,
    )
    .unwrap();
    wb.set_cell_note(
        "Work2",
        "B5",
        CellNote::plain("Analyst", "Projected endpoint"),
    )
    .unwrap();
    wb.group_rows("Work2", 2, 5).unwrap();
    wb.set_print_area("Work2", Some(rect("A1:D5"))).unwrap();

    assert_eq!(
        wb.get("Work2", "A5").unwrap(),
        CellValue::Text("Row 4".to_owned())
    );
    assert_num(&wb, "Work2", "B4", 750.0);
    assert_num(&wb, "Work2", "B5", 1000.0);
    wb.set("Work2", "E1", Formula("=SUM(TblSouth[Sales])"))
        .unwrap();
    assert_num(&wb, "Work2", "E1", 2500.0);
    let exported = wb
        .export_range_delimited("Work2", rect("A1:B5"), ';', false)
        .unwrap();
    let grid = parse_rfc4180_delimited(&exported, ';');
    assert_eq!(grid.len(), 5);
    assert_eq!(grid[0][1], "Sales");
}

#[test]
fn table_autofill_validation_notes_hyperlink_and_delimited_export_case_3() {
    let mut wb = WorkbookEngine::new("Work3");
    wb.set("Work3", "A1", "Segment").unwrap();
    wb.set("Work3", "B1", "ARR").unwrap();
    wb.set("Work3", "A2", "Row 1").unwrap();
    wb.set("Work3", "A3", "Row 2").unwrap();
    wb.set("Work3", "B2", 15.5).unwrap();
    wb.set("Work3", "B3", 31.0).unwrap();
    wb.autofill_range(
        "Work3",
        rect("A2:A3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    wb.autofill_range(
        "Work3",
        rect("B2:B3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.create_table_from_range("Work3", "TblEast", rect("A1:B5"), true)
        .unwrap();
    wb.add_data_validation(
        "Work3",
        DataValidationRule::list(
            Sqref::from_sqref_str("A2:A5").unwrap(),
            "Row 1,Row 2,Row 3,Row 4",
        ),
    )
    .unwrap();
    wb.set_hyperlink(
        "Work3",
        HyperlinkSpec::external(rect("D1:D1"), "https://example.com/3"),
        true,
    )
    .unwrap();
    wb.set_cell_note(
        "Work3",
        "B5",
        CellNote::plain("Analyst", "Projected endpoint"),
    )
    .unwrap();
    wb.group_rows("Work3", 2, 5).unwrap();
    wb.set_print_area("Work3", Some(rect("A1:D5"))).unwrap();

    assert_eq!(
        wb.get("Work3", "A5").unwrap(),
        CellValue::Text("Row 4".to_owned())
    );
    assert_num(&wb, "Work3", "B4", 46.5);
    assert_num(&wb, "Work3", "B5", 62.0);
    wb.set("Work3", "E1", Formula("=SUM(TblEast[ARR])"))
        .unwrap();
    assert_num(&wb, "Work3", "E1", 155.0);
    let exported = wb
        .export_range_delimited("Work3", rect("A1:B5"), '\t', false)
        .unwrap();
    let grid = parse_rfc4180_delimited(&exported, '\t');
    assert_eq!(grid.len(), 5);
    assert_eq!(grid[0][1], "ARR");
}

#[test]
fn table_autofill_validation_notes_hyperlink_and_delimited_export_case_4() {
    let mut wb = WorkbookEngine::new("Work4");
    wb.set("Work4", "A1", "Cohort").unwrap();
    wb.set("Work4", "B1", "Users").unwrap();
    wb.set("Work4", "A2", "Row 1").unwrap();
    wb.set("Work4", "A3", "Row 2").unwrap();
    wb.set("Work4", "B2", 1000.0).unwrap();
    wb.set("Work4", "B3", 1500.0).unwrap();
    wb.autofill_range(
        "Work4",
        rect("A2:A3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    wb.autofill_range(
        "Work4",
        rect("B2:B3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.create_table_from_range("Work4", "TblWest", rect("A1:B5"), true)
        .unwrap();
    wb.add_data_validation(
        "Work4",
        DataValidationRule::list(
            Sqref::from_sqref_str("A2:A5").unwrap(),
            "Row 1,Row 2,Row 3,Row 4",
        ),
    )
    .unwrap();
    wb.set_hyperlink(
        "Work4",
        HyperlinkSpec::external(rect("D1:D1"), "https://example.com/4"),
        true,
    )
    .unwrap();
    wb.set_cell_note(
        "Work4",
        "B5",
        CellNote::plain("Analyst", "Projected endpoint"),
    )
    .unwrap();
    wb.group_rows("Work4", 2, 5).unwrap();
    wb.set_print_area("Work4", Some(rect("A1:D5"))).unwrap();

    assert_eq!(
        wb.get("Work4", "A5").unwrap(),
        CellValue::Text("Row 4".to_owned())
    );
    assert_num(&wb, "Work4", "B4", 2000.0);
    assert_num(&wb, "Work4", "B5", 2500.0);
    wb.set("Work4", "E1", Formula("=SUM(TblWest[Users])"))
        .unwrap();
    assert_num(&wb, "Work4", "E1", 7000.0);
    let exported = wb
        .export_range_delimited("Work4", rect("A1:B5"), '|', false)
        .unwrap();
    let grid = parse_rfc4180_delimited(&exported, '|');
    assert_eq!(grid.len(), 5);
    assert_eq!(grid[0][1], "Users");
}

#[test]
fn table_autofill_validation_notes_hyperlink_and_delimited_export_case_5() {
    let mut wb = WorkbookEngine::new("Work5");
    wb.set("Work5", "A1", "Region").unwrap();
    wb.set("Work5", "B1", "Margin").unwrap();
    wb.set("Work5", "A2", "Row 1").unwrap();
    wb.set("Work5", "A3", "Row 2").unwrap();
    wb.set("Work5", "B2", 12.0).unwrap();
    wb.set("Work5", "B3", 18.0).unwrap();
    wb.autofill_range(
        "Work5",
        rect("A2:A3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    wb.autofill_range(
        "Work5",
        rect("B2:B3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.create_table_from_range("Work5", "TblCentral", rect("A1:B5"), true)
        .unwrap();
    wb.add_data_validation(
        "Work5",
        DataValidationRule::list(
            Sqref::from_sqref_str("A2:A5").unwrap(),
            "Row 1,Row 2,Row 3,Row 4",
        ),
    )
    .unwrap();
    wb.set_hyperlink(
        "Work5",
        HyperlinkSpec::external(rect("D1:D1"), "https://example.com/5"),
        true,
    )
    .unwrap();
    wb.set_cell_note(
        "Work5",
        "B5",
        CellNote::plain("Analyst", "Projected endpoint"),
    )
    .unwrap();
    wb.group_rows("Work5", 2, 5).unwrap();
    wb.set_print_area("Work5", Some(rect("A1:D5"))).unwrap();

    assert_eq!(
        wb.get("Work5", "A5").unwrap(),
        CellValue::Text("Row 4".to_owned())
    );
    assert_num(&wb, "Work5", "B4", 24.0);
    assert_num(&wb, "Work5", "B5", 30.0);
    wb.set("Work5", "E1", Formula("=SUM(TblCentral[Margin])"))
        .unwrap();
    assert_num(&wb, "Work5", "E1", 84.0);
    let exported = wb
        .export_range_delimited("Work5", rect("A1:B5"), ',', false)
        .unwrap();
    let grid = parse_rfc4180_delimited(&exported, ',');
    assert_eq!(grid.len(), 5);
    assert_eq!(grid[0][1], "Margin");
}

#[test]
fn table_autofill_validation_notes_hyperlink_and_delimited_export_case_6() {
    let mut wb = WorkbookEngine::new("Work6");
    wb.set("Work6", "A1", "Tier").unwrap();
    wb.set("Work6", "B1", "Bookings").unwrap();
    wb.set("Work6", "A2", "Row 1").unwrap();
    wb.set("Work6", "A3", "Row 2").unwrap();
    wb.set("Work6", "B2", 80.0).unwrap();
    wb.set("Work6", "B3", 160.0).unwrap();
    wb.autofill_range(
        "Work6",
        rect("A2:A3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::Auto,
    )
    .unwrap();
    wb.autofill_range(
        "Work6",
        rect("B2:B3"),
        FillAxisDirection::Down,
        2,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.create_table_from_range("Work6", "TblGlobal", rect("A1:B5"), true)
        .unwrap();
    wb.add_data_validation(
        "Work6",
        DataValidationRule::list(
            Sqref::from_sqref_str("A2:A5").unwrap(),
            "Row 1,Row 2,Row 3,Row 4",
        ),
    )
    .unwrap();
    wb.set_hyperlink(
        "Work6",
        HyperlinkSpec::external(rect("D1:D1"), "https://example.com/6"),
        true,
    )
    .unwrap();
    wb.set_cell_note(
        "Work6",
        "B5",
        CellNote::plain("Analyst", "Projected endpoint"),
    )
    .unwrap();
    wb.group_rows("Work6", 2, 5).unwrap();
    wb.set_print_area("Work6", Some(rect("A1:D5"))).unwrap();

    assert_eq!(
        wb.get("Work6", "A5").unwrap(),
        CellValue::Text("Row 4".to_owned())
    );
    assert_num(&wb, "Work6", "B4", 240.0);
    assert_num(&wb, "Work6", "B5", 320.0);
    wb.set("Work6", "E1", Formula("=SUM(TblGlobal[Bookings])"))
        .unwrap();
    assert_num(&wb, "Work6", "E1", 800.0);
    let exported = wb
        .export_range_delimited("Work6", rect("A1:B5"), ';', false)
        .unwrap();
    let grid = parse_rfc4180_delimited(&exported, ';');
    assert_eq!(grid.len(), 5);
    assert_eq!(grid[0][1], "Bookings");
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_01() {
    let mut wb = WorkbookEngine::new("Mat1");
    wb.add_sheet("Mirror1");
    wb.set("Mat1", "A1", 10.0).unwrap();
    wb.set("Mat1", "A2", 18.0).unwrap();
    wb.autofill_range(
        "Mat1",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat1", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat1", rect("B1:B6")).unwrap();
    wb.set("Mat1", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (10.0 + (k as f64) * 8.0) * 2.0).sum();
    assert_num(&wb, "Mat1", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat1", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror1",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror1", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror1", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror1", rect("C3:D8"), "Mirror1", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror1", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror1", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_02() {
    let mut wb = WorkbookEngine::new("Mat2");
    wb.add_sheet("Mirror2");
    wb.set("Mat2", "A1", 20.0).unwrap();
    wb.set("Mat2", "A2", 33.0).unwrap();
    wb.autofill_range(
        "Mat2",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat2", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat2", rect("B1:B6")).unwrap();
    wb.set("Mat2", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (20.0 + (k as f64) * 13.0) * 2.0).sum();
    assert_num(&wb, "Mat2", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat2", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror2",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror2", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror2", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror2", rect("C3:D8"), "Mirror2", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror2", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror2", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_03() {
    let mut wb = WorkbookEngine::new("Mat3");
    wb.add_sheet("Mirror3");
    wb.set("Mat3", "A1", 30.0).unwrap();
    wb.set("Mat3", "A2", 48.0).unwrap();
    wb.autofill_range(
        "Mat3",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat3", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat3", rect("B1:B6")).unwrap();
    wb.set("Mat3", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (30.0 + (k as f64) * 18.0) * 2.0).sum();
    assert_num(&wb, "Mat3", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat3", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror3",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror3", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror3", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror3", rect("C3:D8"), "Mirror3", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror3", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror3", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_04() {
    let mut wb = WorkbookEngine::new("Mat4");
    wb.add_sheet("Mirror4");
    wb.set("Mat4", "A1", 40.0).unwrap();
    wb.set("Mat4", "A2", 63.0).unwrap();
    wb.autofill_range(
        "Mat4",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat4", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat4", rect("B1:B6")).unwrap();
    wb.set("Mat4", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (40.0 + (k as f64) * 23.0) * 2.0).sum();
    assert_num(&wb, "Mat4", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat4", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror4",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror4", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror4", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror4", rect("C3:D8"), "Mirror4", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror4", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror4", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_05() {
    let mut wb = WorkbookEngine::new("Mat5");
    wb.add_sheet("Mirror5");
    wb.set("Mat5", "A1", 50.0).unwrap();
    wb.set("Mat5", "A2", 78.0).unwrap();
    wb.autofill_range(
        "Mat5",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat5", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat5", rect("B1:B6")).unwrap();
    wb.set("Mat5", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (50.0 + (k as f64) * 28.0) * 2.0).sum();
    assert_num(&wb, "Mat5", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat5", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror5",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror5", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror5", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror5", rect("C3:D8"), "Mirror5", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror5", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror5", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_06() {
    let mut wb = WorkbookEngine::new("Mat6");
    wb.add_sheet("Mirror6");
    wb.set("Mat6", "A1", 60.0).unwrap();
    wb.set("Mat6", "A2", 93.0).unwrap();
    wb.autofill_range(
        "Mat6",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat6", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat6", rect("B1:B6")).unwrap();
    wb.set("Mat6", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (60.0 + (k as f64) * 33.0) * 2.0).sum();
    assert_num(&wb, "Mat6", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat6", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror6",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror6", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror6", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror6", rect("C3:D8"), "Mirror6", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror6", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror6", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_07() {
    let mut wb = WorkbookEngine::new("Mat7");
    wb.add_sheet("Mirror7");
    wb.set("Mat7", "A1", 70.0).unwrap();
    wb.set("Mat7", "A2", 108.0).unwrap();
    wb.autofill_range(
        "Mat7",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat7", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat7", rect("B1:B6")).unwrap();
    wb.set("Mat7", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (70.0 + (k as f64) * 38.0) * 2.0).sum();
    assert_num(&wb, "Mat7", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat7", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror7",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror7", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror7", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror7", rect("C3:D8"), "Mirror7", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror7", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror7", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_08() {
    let mut wb = WorkbookEngine::new("Mat8");
    wb.add_sheet("Mirror8");
    wb.set("Mat8", "A1", 80.0).unwrap();
    wb.set("Mat8", "A2", 123.0).unwrap();
    wb.autofill_range(
        "Mat8",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat8", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat8", rect("B1:B6")).unwrap();
    wb.set("Mat8", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (80.0 + (k as f64) * 43.0) * 2.0).sum();
    assert_num(&wb, "Mat8", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat8", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror8",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror8", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror8", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror8", rect("C3:D8"), "Mirror8", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror8", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror8", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_09() {
    let mut wb = WorkbookEngine::new("Mat9");
    wb.add_sheet("Mirror9");
    wb.set("Mat9", "A1", 90.0).unwrap();
    wb.set("Mat9", "A2", 138.0).unwrap();
    wb.autofill_range(
        "Mat9",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat9", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat9", rect("B1:B6")).unwrap();
    wb.set("Mat9", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (90.0 + (k as f64) * 48.0) * 2.0).sum();
    assert_num(&wb, "Mat9", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat9", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror9",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror9", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror9", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror9", rect("C3:D8"), "Mirror9", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror9", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror9", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_10() {
    let mut wb = WorkbookEngine::new("Mat10");
    wb.add_sheet("Mirror10");
    wb.set("Mat10", "A1", 100.0).unwrap();
    wb.set("Mat10", "A2", 153.0).unwrap();
    wb.autofill_range(
        "Mat10",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat10", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat10", rect("B1:B6")).unwrap();
    wb.set("Mat10", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (100.0 + (k as f64) * 53.0) * 2.0).sum();
    assert_num(&wb, "Mat10", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat10", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror10",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror10", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror10", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror10", rect("C3:D8"), "Mirror10", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror10", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror10", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_11() {
    let mut wb = WorkbookEngine::new("Mat11");
    wb.add_sheet("Mirror11");
    wb.set("Mat11", "A1", 110.0).unwrap();
    wb.set("Mat11", "A2", 168.0).unwrap();
    wb.autofill_range(
        "Mat11",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat11", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat11", rect("B1:B6")).unwrap();
    wb.set("Mat11", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (110.0 + (k as f64) * 58.0) * 2.0).sum();
    assert_num(&wb, "Mat11", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat11", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror11",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror11", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror11", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror11", rect("C3:D8"), "Mirror11", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror11", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror11", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_12() {
    let mut wb = WorkbookEngine::new("Mat12");
    wb.add_sheet("Mirror12");
    wb.set("Mat12", "A1", 120.0).unwrap();
    wb.set("Mat12", "A2", 183.0).unwrap();
    wb.autofill_range(
        "Mat12",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat12", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat12", rect("B1:B6")).unwrap();
    wb.set("Mat12", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (120.0 + (k as f64) * 63.0) * 2.0).sum();
    assert_num(&wb, "Mat12", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat12", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror12",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror12", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror12", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror12", rect("C3:D8"), "Mirror12", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror12", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror12", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_13() {
    let mut wb = WorkbookEngine::new("Mat13");
    wb.add_sheet("Mirror13");
    wb.set("Mat13", "A1", 130.0).unwrap();
    wb.set("Mat13", "A2", 198.0).unwrap();
    wb.autofill_range(
        "Mat13",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat13", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat13", rect("B1:B6")).unwrap();
    wb.set("Mat13", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (130.0 + (k as f64) * 68.0) * 2.0).sum();
    assert_num(&wb, "Mat13", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat13", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror13",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror13", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror13", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror13", rect("C3:D8"), "Mirror13", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror13", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror13", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_14() {
    let mut wb = WorkbookEngine::new("Mat14");
    wb.add_sheet("Mirror14");
    wb.set("Mat14", "A1", 140.0).unwrap();
    wb.set("Mat14", "A2", 213.0).unwrap();
    wb.autofill_range(
        "Mat14",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat14", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat14", rect("B1:B6")).unwrap();
    wb.set("Mat14", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (140.0 + (k as f64) * 73.0) * 2.0).sum();
    assert_num(&wb, "Mat14", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat14", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror14",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror14", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror14", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror14", rect("C3:D8"), "Mirror14", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror14", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror14", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_15() {
    let mut wb = WorkbookEngine::new("Mat15");
    wb.add_sheet("Mirror15");
    wb.set("Mat15", "A1", 150.0).unwrap();
    wb.set("Mat15", "A2", 228.0).unwrap();
    wb.autofill_range(
        "Mat15",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat15", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat15", rect("B1:B6")).unwrap();
    wb.set("Mat15", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (150.0 + (k as f64) * 78.0) * 2.0).sum();
    assert_num(&wb, "Mat15", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat15", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror15",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror15", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror15", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror15", rect("C3:D8"), "Mirror15", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror15", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror15", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_16() {
    let mut wb = WorkbookEngine::new("Mat16");
    wb.add_sheet("Mirror16");
    wb.set("Mat16", "A1", 160.0).unwrap();
    wb.set("Mat16", "A2", 243.0).unwrap();
    wb.autofill_range(
        "Mat16",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat16", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat16", rect("B1:B6")).unwrap();
    wb.set("Mat16", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (160.0 + (k as f64) * 83.0) * 2.0).sum();
    assert_num(&wb, "Mat16", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat16", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror16",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror16", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror16", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror16", rect("C3:D8"), "Mirror16", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror16", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror16", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_17() {
    let mut wb = WorkbookEngine::new("Mat17");
    wb.add_sheet("Mirror17");
    wb.set("Mat17", "A1", 170.0).unwrap();
    wb.set("Mat17", "A2", 258.0).unwrap();
    wb.autofill_range(
        "Mat17",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat17", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat17", rect("B1:B6")).unwrap();
    wb.set("Mat17", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (170.0 + (k as f64) * 88.0) * 2.0).sum();
    assert_num(&wb, "Mat17", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat17", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror17",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror17", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror17", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror17", rect("C3:D8"), "Mirror17", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror17", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror17", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_18() {
    let mut wb = WorkbookEngine::new("Mat18");
    wb.add_sheet("Mirror18");
    wb.set("Mat18", "A1", 180.0).unwrap();
    wb.set("Mat18", "A2", 273.0).unwrap();
    wb.autofill_range(
        "Mat18",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat18", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat18", rect("B1:B6")).unwrap();
    wb.set("Mat18", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (180.0 + (k as f64) * 93.0) * 2.0).sum();
    assert_num(&wb, "Mat18", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat18", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror18",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror18", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror18", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror18", rect("C3:D8"), "Mirror18", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror18", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror18", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_19() {
    let mut wb = WorkbookEngine::new("Mat19");
    wb.add_sheet("Mirror19");
    wb.set("Mat19", "A1", 190.0).unwrap();
    wb.set("Mat19", "A2", 288.0).unwrap();
    wb.autofill_range(
        "Mat19",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat19", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat19", rect("B1:B6")).unwrap();
    wb.set("Mat19", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (190.0 + (k as f64) * 98.0) * 2.0).sum();
    assert_num(&wb, "Mat19", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat19", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror19",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror19", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror19", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror19", rect("C3:D8"), "Mirror19", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror19", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror19", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_20() {
    let mut wb = WorkbookEngine::new("Mat20");
    wb.add_sheet("Mirror20");
    wb.set("Mat20", "A1", 200.0).unwrap();
    wb.set("Mat20", "A2", 303.0).unwrap();
    wb.autofill_range(
        "Mat20",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat20", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat20", rect("B1:B6")).unwrap();
    wb.set("Mat20", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (200.0 + (k as f64) * 103.0) * 2.0).sum();
    assert_num(&wb, "Mat20", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat20", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror20",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror20", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror20", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror20", rect("C3:D8"), "Mirror20", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror20", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror20", "F1", expected_total);
}

#[test]
fn clipboard_cut_autofill_undo_redo_ooxml_roundtrip_matrix_21() {
    let mut wb = WorkbookEngine::new("Mat21");
    wb.add_sheet("Mirror21");
    wb.set("Mat21", "A1", 210.0).unwrap();
    wb.set("Mat21", "A2", 318.0).unwrap();
    wb.autofill_range(
        "Mat21",
        rect("A1:A2"),
        FillAxisDirection::Down,
        4,
        FillSeriesMode::LinearTrend,
    )
    .unwrap();
    wb.set("Mat21", "B1", Formula("=A1*2")).unwrap();
    wb.fill_down("Mat21", rect("B1:B6")).unwrap();
    wb.set("Mat21", "D1", Formula("=SUM(B1:B6)")).unwrap();
    let expected_total: f64 = (0..6).map(|k| (210.0 + (k as f64) * 108.0) * 2.0).sum();
    assert_num(&wb, "Mat21", "D1", expected_total);

    let clip = wb.copy_range_to_clipboard("Mat21", rect("A1:B6")).unwrap();
    wb.paste_clipboard(
        "Mirror21",
        addr("C3"),
        &clip,
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
    )
    .unwrap();
    wb.set("Mirror21", "F1", Formula("=SUM(D3:D8)")).unwrap();
    assert_num(&wb, "Mirror21", "F1", expected_total);

    let snap = wb.workbook_canonical_digest_fnv1a();
    wb.cut_paste_range("Mirror21", rect("C3:D8"), "Mirror21", addr("H5"))
        .unwrap();
    assert_num(&wb, "Mirror21", "F1", expected_total);
    assert!(wb.undo());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let bytes = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert_num(&rt, "Mirror21", "F1", expected_total);
}
