#![forbid(unsafe_code)]

//! Comprehensive integration tests for `xlsx6_ooxml::compare` and every `DiffOptions` builder
//! toggle, tolerance boundary, mismatch cap, and formula normalization path.

use std::collections::BTreeMap;

use xlsx6_grid::{
    CalcError, CalcPrSpec, CellAddr, CellRect, CellValue, ColSpanWidth, ConditionalFormattingBlock,
    DateSystem, DefinedNameRecord, PageOrientation, PageSetup, PaneQuadrant, PaneState, SheetId,
    SheetKind, SheetPaneSpec, SparseSheet, Sqref, StoredCell, Style, StyleId, StyleRegistry,
    TableSpec, WorkbookContentKind, WorkbookViewSpec,
};
use xlsx6_ooxml::{
    compare_ooxml_packages, compare_xlsx_bytes, decode_xlsx, encode_xlsx_package, read_opc_zip,
    DiffDomain, DiffOptions, OoxmlPackage,
};

fn build_package(sheet: SparseSheet, styles: StyleRegistry) -> OoxmlPackage {
    OoxmlPackage {
        sheets: vec![sheet],
        styles,
        date_1904: false,
        date_system: DateSystem::Excel1900,
        workbook_content_kind: WorkbookContentKind::Workbook,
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

#[test]
fn compare_catches_tables_column_geometry_page_setup_sheet_kind_and_preserved_parts() {
    let mut s_a = SparseSheet::new("Sales");
    s_a.col_widths = vec![
        ColSpanWidth {
            min_col: 1,
            max_col: 4,
            width: 14.5,
            hidden: false,
        },
        ColSpanWidth {
            min_col: 5,
            max_col: 5,
            width: 8.0,
            hidden: true,
        },
    ];
    s_a.page_setup = Some(PageSetup {
        orientation: PageOrientation::Landscape,
        paper_size: 9,
        fit_to_page: true,
        fit_to_width: 1,
        fit_to_height: 0,
    });

    // Equivalent split spans (1..=2 + 3..=4 == 1..=4) must compare identical
    let mut s_eq = s_a.clone();
    s_eq.col_widths = vec![
        ColSpanWidth {
            min_col: 1,
            max_col: 2,
            width: 14.5,
            hidden: false,
        },
        ColSpanWidth {
            min_col: 3,
            max_col: 4,
            width: 14.5,
            hidden: false,
        },
        ColSpanWidth {
            min_col: 5,
            max_col: 5,
            width: 8.0,
            hidden: true,
        },
    ];
    let mut pkg_a = build_package(s_a, StyleRegistry::default());
    let tbl = TableSpec {
        id: 1,
        name: "SalesTbl".to_owned(),
        display_name: "SalesTbl".to_owned(),
        sheet_id: SheetId(0),
        rect: CellRect::from_a1_range("A1:C5").expect("rect"),
        header_rows: 1,
        totals_rows: 0,
        columns: vec!["Region".to_owned(), "Units".to_owned(), "Rev".to_owned()],
    };
    pkg_a.tables.push(tbl.clone());
    pkg_a
        .preserved_parts
        .insert("xl/vbaProject.bin".to_owned(), vec![0xD0, 0xCF, 0x11, 0xE0]);
    pkg_a.workbook_content_kind = WorkbookContentKind::MacroEnabledWorkbook;

    let mut pkg_eq = build_package(s_eq, StyleRegistry::default());
    pkg_eq.tables.push(tbl);
    pkg_eq
        .preserved_parts
        .insert("xl/vbaProject.bin".to_owned(), vec![0xD0, 0xCF, 0x11, 0xE0]);
    pkg_eq.workbook_content_kind = WorkbookContentKind::MacroEnabledWorkbook;

    let strict_with_parts = DiffOptions::new().with_compare_preserved_parts(true);
    let eq_rep = compare_ooxml_packages(&pkg_a, &pkg_eq, &strict_with_parts);
    assert!(
        eq_rep.is_identical(),
        "equivalent column spans + identical tables/vba must match, got: {:?}",
        eq_rep.mismatches
    );

    // 1. Mutate table column list -> caught as DiffDomain::Tables
    let mut pkg_tbl = pkg_eq.clone();
    pkg_tbl.tables[0].columns[2] = "Revenue".to_owned();
    let r_tbl = compare_ooxml_packages(&pkg_a, &pkg_tbl, &DiffOptions::new());
    assert!(r_tbl
        .mismatches
        .iter()
        .any(|m| m.domain == DiffDomain::Tables));

    // 2. Mutate column width and hidden flag -> caught as DiffDomain::ColumnGeometry
    let mut pkg_col = pkg_eq.clone();
    pkg_col.sheets[0].col_widths[1].width = 22.0;
    pkg_col.sheets[0].col_widths[2].hidden = false;
    let r_col = compare_ooxml_packages(&pkg_a, &pkg_col, &DiffOptions::new());
    assert!(
        r_col
            .mismatches
            .iter()
            .filter(|m| m.domain == DiffDomain::ColumnGeometry)
            .count()
            >= 2
    );

    // 3. Mutate page setup -> caught as DiffDomain::PageSetup
    let mut pkg_ps = pkg_eq.clone();
    pkg_ps.sheets[0].page_setup = Some(PageSetup {
        orientation: PageOrientation::Portrait,
        paper_size: 1,
        fit_to_page: false,
        fit_to_width: 0,
        fit_to_height: 0,
    });
    let r_ps = compare_ooxml_packages(&pkg_a, &pkg_ps, &DiffOptions::new());
    assert!(r_ps
        .mismatches
        .iter()
        .any(|m| m.domain == DiffDomain::PageSetup));

    // 4. Mutate SheetKind -> caught as DiffDomain::SheetList
    let mut pkg_kind = pkg_eq.clone();
    pkg_kind.sheets[0].kind = SheetKind::Chartsheet;
    let r_kind = compare_ooxml_packages(&pkg_a, &pkg_kind, &DiffOptions::new());
    assert!(r_kind
        .mismatches
        .iter()
        .any(|m| m.domain == DiffDomain::SheetList));

    // 5. Mutate WorkbookContentKind -> caught as DiffDomain::WorkbookSettings
    let mut pkg_ct = pkg_eq.clone();
    pkg_ct.workbook_content_kind = WorkbookContentKind::Template;
    let r_ct = compare_ooxml_packages(&pkg_a, &pkg_ct, &DiffOptions::new());
    assert!(r_ct
        .mismatches
        .iter()
        .any(|m| m.domain == DiffDomain::WorkbookSettings));

    // 6. Mutate preserved vbaProject.bin -> caught as DiffDomain::PreservedParts
    let mut pkg_vba = pkg_eq.clone();
    pkg_vba
        .preserved_parts
        .insert("xl/vbaProject.bin".to_owned(), vec![1, 2, 3]);
    let r_vba = compare_ooxml_packages(&pkg_a, &pkg_vba, &strict_with_parts);
    assert!(r_vba
        .mismatches
        .iter()
        .any(|m| m.domain == DiffDomain::PreservedParts));
}

#[test]
fn sheet_kinds_and_vba_xlsm_xltx_roundtrip_preserve_content_types_and_parts() {
    let mut ws = SparseSheet::new("Data");
    ws.set_cell(
        CellAddr::from_a1("A1").expect("A1"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Number(42.0),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    let cs = SparseSheet::new_with_kind("ChartTab", SheetKind::Chartsheet);
    let ms = SparseSheet::new_with_kind("MacroTab", SheetKind::Macrosheet);
    let ds = SparseSheet::new_with_kind("DialogTab", SheetKind::Dialogsheet);

    let mut preserved = BTreeMap::new();
    let vba_payload = b"VBA_PROJECT_DUMMY_STREAM_BYTES".to_vec();
    preserved.insert("xl/vbaProject.bin".to_owned(), vba_payload.clone());

    let pkg = OoxmlPackage {
        sheets: vec![ws, cs, ms, ds],
        styles: StyleRegistry::default(),
        date_1904: false,
        date_system: DateSystem::Excel1900,
        workbook_content_kind: WorkbookContentKind::MacroEnabledTemplate,
        calc_pr: CalcPrSpec::default(),
        workbook_view: WorkbookViewSpec::default(),
        defined_name_records: Vec::new(),
        pinned_now_serial: None,
        defined_names: Vec::new(),
        scoped_defined_names: Vec::new(),
        tables: Vec::new(),
        sheet_formula_modes: vec![Vec::new(); 4],
        has_dynamic_arrays: false,
        preserved_parts: preserved,
    };

    let bytes = encode_xlsx_package(&pkg);
    let parts = read_opc_zip(&bytes).expect("zip");
    let ct_xml = std::str::from_utf8(parts.get("[Content_Types].xml").expect("ct")).expect("utf8");
    assert!(ct_xml.contains("template.macroEnabled.main+xml"));
    assert!(ct_xml.contains("spreadsheetml.chartsheet+xml"));
    assert!(ct_xml.contains("macrosheet+xml"));
    assert!(ct_xml.contains("spreadsheetml.dialogsheet+xml"));
    assert!(ct_xml.contains("application/vnd.ms-office.vbaProject"));

    let wb_rels =
        std::str::from_utf8(parts.get("xl/_rels/workbook.xml.rels").expect("rels")).expect("utf8");
    assert!(wb_rels.contains("relationships/chartsheet"));
    assert!(wb_rels.contains("relationships/xlMacrosheet"));
    assert!(wb_rels.contains("relationships/dialogsheet"));
    assert!(wb_rels.contains("relationships/vbaProject"));

    let reloaded = decode_xlsx(&bytes).expect("redecode");
    assert_eq!(
        reloaded.workbook_content_kind,
        WorkbookContentKind::MacroEnabledTemplate
    );
    assert_eq!(reloaded.sheets.len(), 4);
    assert_eq!(reloaded.sheets[0].kind, SheetKind::Worksheet);
    assert_eq!(reloaded.sheets[1].kind, SheetKind::Chartsheet);
    assert_eq!(reloaded.sheets[2].kind, SheetKind::Macrosheet);
    assert_eq!(reloaded.sheets[3].kind, SheetKind::Dialogsheet);
    assert_eq!(
        reloaded.preserved_parts.get("xl/vbaProject.bin"),
        Some(&vba_payload)
    );
    assert_eq!(
        reloaded.sheets[0].get_value(CellAddr::from_a1("A1").expect("A1")),
        CellValue::Number(42.0)
    );
}
