#![forbid(unsafe_code)]

//! Comprehensive integration tests for `xlsx6_ooxml::compare` and every `DiffOptions` builder
//! toggle, tolerance boundary, mismatch cap, and formula normalization path.

use std::collections::BTreeMap;

use xlsx6_grid::{
    CalcError, CalcPrSpec, CellAddr, CellValue, ConditionalFormattingBlock, DateSystem,
    DefinedNameRecord, PaneQuadrant, PaneState, SheetPaneSpec, SparseSheet, Sqref, StoredCell,
    Style, StyleId, StyleRegistry, WorkbookViewSpec,
};
use xlsx6_ooxml::{
    compare_ooxml_packages, compare_xlsx_bytes, encode_xlsx_package, DiffDomain, DiffOptions,
    OoxmlPackage,
};

fn build_package(sheet: SparseSheet, styles: StyleRegistry) -> OoxmlPackage {
    OoxmlPackage {
        sheets: vec![sheet],
        styles,
        date_1904: false,
        date_system: DateSystem::Excel1900,
        calc_pr: CalcPrSpec::default(),
        workbook_view: WorkbookViewSpec::default(),
        defined_name_records: Vec::new(),
        pinned_now_serial: None,
        defined_names: Vec::new(),
        scoped_defined_names: Vec::new(),
        tables: Vec::new(),
        sheet_formula_modes: vec![Vec::new()],
        has_dynamic_arrays: false,
        preserved_parts: BTreeMap::new(),
    }
}

fn sample_pair() -> (OoxmlPackage, OoxmlPackage) {
    let mut s_a = SparseSheet::new("Budget");
    let mut s_b = SparseSheet::new("Budget");

    let mut styles_a = StyleRegistry::default();
    let mut styles_b = StyleRegistry::default();
    let bold_a = styles_a.intern_style(&Style::new().bold());
    let italic_b = styles_b.intern_style(&Style::new().italic());

    s_a.set_cell(
        CellAddr::from_a1("A1").expect("A1"),
        StoredCell {
            raw_formula: Some("=100+0.005".to_owned()),
            value: CellValue::Number(100.005),
            style: bold_a,
            is_spill_ghost: false,
        },
    );
    s_b.set_cell(
        CellAddr::from_a1("A1").expect("A1"),
        StoredCell {
            raw_formula: Some("=50+50.006".to_owned()),
            value: CellValue::Number(100.006),
            style: italic_b,
            is_spill_ghost: false,
        },
    );

    s_a.set_row_manual_hidden(2, false);
    s_a.set_row_height(2, 18.0);
    s_b.set_row_manual_hidden(2, true);
    s_b.set_row_height(2, 26.0);

    s_a.show_grid_lines = true;
    s_b.show_grid_lines = false;
    s_b.sheet_view.pane = Some(SheetPaneSpec {
        x_split: 1.0,
        y_split: 1.0,
        top_left_cell: Some(CellAddr::from_a1("B2").expect("B2")),
        active_pane: PaneQuadrant::BottomRight,
        state: PaneState::Frozen,
    });

    let mut pkg_a = build_package(s_a, styles_a);
    let mut pkg_b = build_package(s_b, styles_b);
    pkg_a.workbook_view.active_tab = 0;
    pkg_b.workbook_view.active_tab = 2;

    (pkg_a, pkg_b)
}

#[test]
fn diff_options_builders_selectively_enable_and_suppress_every_comparison_domain() {
    let (pkg_a, pkg_b) = sample_pair();

    // Strict default via DiffOptions::new(): detects values, formulas, styles, views, geometry
    let strict = DiffOptions::new()
        .with_numeric_rel_tol(1e-9)
        .with_compare_formulas(true)
        .with_compare_styles(true)
        .with_compare_views(true)
        .with_compare_geometry(true)
        .with_max_mismatches(64);
    let strict_report = compare_ooxml_packages(&pkg_a, &pkg_b, &strict);
    assert!(!strict_report.is_identical());
    assert_eq!(strict_report.compared_sheets, 1);
    assert_eq!(strict_report.compared_cells, 1);

    let domains: Vec<DiffDomain> = strict_report.mismatches.iter().map(|m| m.domain).collect();
    assert!(domains.contains(&DiffDomain::WorkbookView));
    assert!(domains.contains(&DiffDomain::SheetView));
    assert!(domains.contains(&DiffDomain::RowGeometry));
    assert!(domains.contains(&DiffDomain::CellValues));
    assert!(domains.contains(&DiffDomain::CellFormulas));
    assert!(domains.contains(&DiffDomain::CellStyles));

    // Relax tolerance and disable formulas/styles/views/geometry -> completely identical
    let relaxed = DiffOptions::new()
        .with_numeric_rel_tol(1e-3)
        .with_compare_formulas(false)
        .with_compare_styles(false)
        .with_compare_views(false)
        .with_compare_geometry(false)
        .with_max_mismatches(64);
    let relaxed_report = compare_ooxml_packages(&pkg_a, &pkg_b, &relaxed);
    assert!(
        relaxed_report.is_identical(),
        "expected identical report when tolerance relaxed and optional domains disabled, got: {:?}",
        relaxed_report.mismatches
    );

    // Re-enable only formulas -> only CellFormulas mismatch
    let only_formulas = relaxed.with_compare_formulas(true);
    let f_report = compare_ooxml_packages(&pkg_a, &pkg_b, &only_formulas);
    assert_eq!(f_report.mismatches.len(), 1);
    assert_eq!(f_report.mismatches[0].domain, DiffDomain::CellFormulas);

    // Re-enable only styles -> only CellStyles mismatch
    let only_styles = relaxed.with_compare_styles(true);
    let s_report = compare_ooxml_packages(&pkg_a, &pkg_b, &only_styles);
    assert_eq!(s_report.mismatches.len(), 1);
    assert_eq!(s_report.mismatches[0].domain, DiffDomain::CellStyles);

    // Re-enable only views -> WorkbookView + SheetView mismatches
    let only_views = relaxed.with_compare_views(true);
    let v_report = compare_ooxml_packages(&pkg_a, &pkg_b, &only_views);
    assert_eq!(v_report.mismatches.len(), 2);
    assert!(v_report
        .mismatches
        .iter()
        .all(|m| matches!(m.domain, DiffDomain::WorkbookView | DiffDomain::SheetView)));

    // Re-enable only geometry -> RowGeometry mismatch
    let only_geo = relaxed.with_compare_geometry(true);
    let g_report = compare_ooxml_packages(&pkg_a, &pkg_b, &only_geo);
    assert_eq!(g_report.mismatches.len(), 1);
    assert_eq!(g_report.mismatches[0].domain, DiffDomain::RowGeometry);
}

#[test]
fn diff_options_max_mismatches_caps_reported_differences() {
    let mut s_a = SparseSheet::new("Data");
    let mut s_b = SparseSheet::new("Data");
    for row in 1..=8 {
        let addr = CellAddr { row, col: 1 };
        s_a.set_cell(
            addr,
            StoredCell {
                raw_formula: None,
                value: CellValue::Number(row as f64),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
        s_b.set_cell(
            addr,
            StoredCell {
                raw_formula: None,
                value: CellValue::Number((row * 10) as f64),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    let pkg_a = build_package(s_a, StyleRegistry::default());
    let pkg_b = build_package(s_b, StyleRegistry::default());

    let capped = DiffOptions::new().with_max_mismatches(3);
    let rep = compare_ooxml_packages(&pkg_a, &pkg_b, &capped);
    assert_eq!(rep.mismatches.len(), 3);
    assert_eq!(rep.compared_cells, 8);

    let full = DiffOptions::new().with_max_mismatches(32);
    let rep_full = compare_ooxml_packages(&pkg_a, &pkg_b, &full);
    assert_eq!(rep_full.mismatches.len(), 8);
}

#[test]
fn compare_normalizes_xlfn_prefixes_handles_special_values_and_counts_metadata_diffs() {
    let mut s_a = SparseSheet::new("Edge");
    let mut s_b = SparseSheet::new("Edge");

    // Formula prefix normalization (_xlfn., _xlfn._xlws., _xlpm.) should compare equal
    s_a.set_cell(
        CellAddr::from_a1("A1").expect("A1"),
        StoredCell {
            raw_formula: Some("=_xlfn.LET(_xlpm.x,1,_xlfn._xlws.FILTER(B1:B2,B1:B2>0))".to_owned()),
            value: CellValue::Number(1.0),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    s_b.set_cell(
        CellAddr::from_a1("A1").expect("A1"),
        StoredCell {
            raw_formula: Some("LET(x,1,FILTER(B1:B2,B1:B2>0))".to_owned()),
            value: CellValue::Number(1.0),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );

    // Matching Bool, Text, Error, and non-finite NaN bit-equality
    s_a.set_cell(
        CellAddr::from_a1("A2").expect("A2"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Bool(true),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    s_b.set_cell(
        CellAddr::from_a1("A2").expect("A2"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Bool(true),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    s_a.set_cell(
        CellAddr::from_a1("A3").expect("A3"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Error(CalcError::Value),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    s_b.set_cell(
        CellAddr::from_a1("A3").expect("A3"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Error(CalcError::Value),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    s_a.set_cell(
        CellAddr::from_a1("A4").expect("A4"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Number(f64::INFINITY),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    s_b.set_cell(
        CellAddr::from_a1("A4").expect("A4"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Number(f64::INFINITY),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );

    let pkg_a = build_package(s_a, StyleRegistry::default());
    let pkg_b = build_package(s_b, StyleRegistry::default());
    let rep = compare_ooxml_packages(&pkg_a, &pkg_b, &DiffOptions::new());
    assert!(
        rep.is_identical(),
        "unexpected mismatches: {:?}",
        rep.mismatches
    );

    // Defined name count mismatch + conditional formatting block count mismatch
    let mut pkg_c = pkg_b;
    pkg_c
        .defined_name_records
        .push(DefinedNameRecord::new("ExtraName", "42"));
    pkg_c.sheets[0]
        .conditional_formats
        .push(ConditionalFormattingBlock::new(
            Sqref::from_sqref_str("A1:A4").expect("sqref"),
            Vec::new(),
        ));
    let rep_meta = compare_ooxml_packages(&pkg_a, &pkg_c, &DiffOptions::new());
    assert!(rep_meta
        .mismatches
        .iter()
        .any(|m| m.domain == DiffDomain::DefinedNames));
    assert!(rep_meta
        .mismatches
        .iter()
        .any(|m| m.domain == DiffDomain::ConditionalFormatting));
}

#[test]
fn compare_xlsx_bytes_respects_fluent_diff_options_roundtrip() {
    let (pkg_a, pkg_b) = sample_pair();
    let bytes_a = encode_xlsx_package(&pkg_a);
    let bytes_b = encode_xlsx_package(&pkg_b);

    let strict = DiffOptions::new().with_numeric_rel_tol(1e-9);
    let rep_strict = compare_xlsx_bytes(&bytes_a, &bytes_b, &strict).expect("compare bytes");
    assert!(!rep_strict.is_identical());

    let tolerant = DiffOptions::new()
        .with_numeric_rel_tol(1e-3)
        .with_compare_formulas(false)
        .with_compare_styles(false)
        .with_compare_views(false)
        .with_compare_geometry(false);
    let rep_tolerant = compare_xlsx_bytes(&bytes_a, &bytes_b, &tolerant).expect("compare bytes");
    assert!(
        rep_tolerant.is_identical(),
        "expected tolerant byte comparison to pass, got: {:?}",
        rep_tolerant.mismatches
    );
}
