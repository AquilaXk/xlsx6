#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use xlsx6_grid::{
    AutoFilterSpec, CalcMode, CalcPrSpec, CellAddr, CellRect, CellValue, ColSpanWidth, ColorSpec,
    DateSystem, DefinedNameRecord, DxfSpec, HeaderFooterSpec, HyperlinkSpec, HyperlinkTarget,
    PageOrientation, PageSetup, PaneQuadrant, PaneSelectionSpec, PaneState, SheetPaneSpec,
    SheetVisibility, SparseSheet, Sqref, StoredCell, Style, StyleId, StyleRegistry,
    WorkbookContentKind, WorkbookViewSpec,
};
use xlsx6_ooxml::{
    compare_ooxml_packages, compare_xlsx_bytes, decode_xlsx, encode_xlsx_package, DiffDomain,
    DiffOptions, OoxmlPackage,
};

fn base_package(sheet: SparseSheet, styles: StyleRegistry) -> OoxmlPackage {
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

#[test]
fn all_36_sheet_visibility_pane_state_and_quadrant_roundtrip_zero_diff() {
    let visibilities = [
        SheetVisibility::Visible,
        SheetVisibility::Hidden,
        SheetVisibility::VeryHidden,
    ];
    let pane_states = [PaneState::Frozen, PaneState::FrozenSplit, PaneState::Split];
    let quadrants = [
        PaneQuadrant::TopLeft,
        PaneQuadrant::TopRight,
        PaneQuadrant::BottomLeft,
        PaneQuadrant::BottomRight,
    ];

    let mut case_idx = 0u32;
    for &vis in &visibilities {
        for &state in &pane_states {
            for &quad in &quadrants {
                case_idx += 1;
                let mut sheet = SparseSheet::new(format!("ViewTab{case_idx}"));
                sheet.visibility = vis;
                sheet.show_grid_lines = case_idx % 2 == 0;
                sheet.sheet_view.show_grid_lines = sheet.show_grid_lines;
                sheet.sheet_view.show_row_col_headers = true;
                sheet.sheet_view.zoom_scale = Some(90 + (case_idx % 3) as u16 * 10);
                sheet.sheet_view.pane = Some(SheetPaneSpec {
                    x_split: 2.0,
                    y_split: 3.0,
                    top_left_cell: Some(CellAddr::from_a1("D5").unwrap()),
                    active_pane: quad,
                    state,
                });
                sheet.sheet_view.selections.push(PaneSelectionSpec {
                    pane: Some(quad),
                    active_cell: Some(CellAddr::from_a1("E7").unwrap()),
                    sqref: Some(Sqref::from_sqref_str("E7:G10").unwrap()),
                });
                sheet.tab_color = Some(ColorSpec::Argb(0xFF33_6699));
                sheet.header_footer = Some(HeaderFooterSpec {
                    odd_header: Some(format!("&CReport {case_idx}")),
                    odd_footer: Some("&RPage &P of &N".to_owned()),
                    ..Default::default()
                });
                sheet.set_cell(
                    CellAddr::from_a1("A1").unwrap(),
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Number(case_idx as f64),
                        style: StyleId(0),
                        is_spill_ghost: false,
                    },
                );

                let pkg = base_package(sheet, StyleRegistry::default());
                let bytes_1 = encode_xlsx_package(&pkg);
                let decoded_1 = decode_xlsx(&bytes_1).unwrap();
                let bytes_2 = encode_xlsx_package(&decoded_1);

                let report =
                    compare_xlsx_bytes(&bytes_1, &bytes_2, &DiffOptions::default()).unwrap();
                assert!(
                    report.mismatches.is_empty(),
                    "case {case_idx} ({vis:?}/{state:?}/{quad:?}) had mismatches: {:?}",
                    report.mismatches
                );
                assert_eq!(decoded_1.sheets[0].visibility, vis);
                let pane = decoded_1.sheets[0].sheet_view.pane.as_ref().unwrap();
                assert_eq!(pane.state, state);
                assert_eq!(pane.active_pane, quad);
            }
        }
    }
    assert_eq!(case_idx, 36);
}

#[test]
fn hyperlinks_external_and_internal_roundtrip_preserve_targets_and_tooltips() {
    let targets = [
        (
            "B2:B2",
            HyperlinkTarget::ExternalUrl("https://example.org/report?q=1&lang=ko".to_owned()),
            None,
            Some("Open Report"),
            Some("Web Tooltip"),
        ),
        (
            "B3:B3",
            HyperlinkTarget::ExternalUrl(
                "mailto:qa@example.org?subject=Audit&body=Pass".to_owned(),
            ),
            None,
            Some("Email QA"),
            None,
        ),
        (
            "B4:B4",
            HyperlinkTarget::ExternalUrl("file://server/share/data.xlsx".to_owned()),
            None,
            Some("UNC File"),
            None,
        ),
        (
            "B5:B5",
            HyperlinkTarget::ExternalUrl("ftp://files.example.org/archive.zip".to_owned()),
            None,
            Some("Archive"),
            None,
        ),
        (
            "C2:C2",
            HyperlinkTarget::InternalLocation("Links!A1".to_owned()),
            Some("Links!A1"),
            Some("Top"),
            Some("Jump to A1"),
        ),
        (
            "C3:C3",
            HyperlinkTarget::InternalLocation("SummaryRange".to_owned()),
            Some("SummaryRange"),
            Some("Named Ref"),
            None,
        ),
        (
            "C4:D5",
            HyperlinkTarget::InternalLocation("'Links'!B2:D5".to_owned()),
            Some("'Links'!B2:D5"),
            Some("Range Span"),
            None,
        ),
    ];

    let mut sheet = SparseSheet::new("Links");
    for (range, target, loc, display, tooltip) in &targets {
        sheet.hyperlinks.push(HyperlinkSpec {
            range: CellRect::from_a1_range(range).unwrap(),
            target: target.clone(),
            location_fragment: loc.map(str::to_owned),
            display: display.map(str::to_owned),
            tooltip: tooltip.map(str::to_owned),
            uid: None,
        });
    }

    let pkg = base_package(sheet, StyleRegistry::default());
    let bytes = encode_xlsx_package(&pkg);
    let decoded = decode_xlsx(&bytes).unwrap();
    assert_eq!(decoded.sheets[0].hyperlinks.len(), targets.len());
    for (got, (range, target, _, display, tooltip)) in
        decoded.sheets[0].hyperlinks.iter().zip(targets.iter())
    {
        assert_eq!(got.range, CellRect::from_a1_range(range).unwrap());
        assert_eq!(&got.target, target);
        assert_eq!(got.display.as_deref(), *display);
        assert_eq!(got.tooltip.as_deref(), *tooltip);
    }
}

#[test]
fn structural_diff_detects_all_15_schema_mutation_domains() {
    let build_base = || {
        let mut s = SparseSheet::new("Main");
        s.col_widths.push(ColSpanWidth {
            min_col: 1,
            max_col: 2,
            width: 14.0,
            hidden: false,
        });
        s.page_setup = Some(PageSetup {
            orientation: PageOrientation::Landscape,
            paper_size: 1,
            fit_to_page: true,
            fit_to_width: 1,
            fit_to_height: 1,
        });
        let mut styles = StyleRegistry::default();
        let bold_sid = styles.intern_style(&Style::new().bold());
        s.set_cell(
            CellAddr::from_a1("A1").unwrap(),
            StoredCell {
                raw_formula: Some("=10+20".to_owned()),
                value: CellValue::Number(30.0),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
        let mut pkg = base_package(s, styles);
        pkg.defined_name_records
            .push(DefinedNameRecord::new("TaxRate", "0.1"));
        (pkg, bold_sid)
    };

    type Mutation = (
        &'static str,
        DiffDomain,
        Box<dyn Fn(&mut OoxmlPackage, StyleId)>,
    );
    let mutations: Vec<Mutation> = vec![
        (
            "date1904",
            DiffDomain::WorkbookSettings,
            Box::new(|p, _| {
                p.date_1904 = true;
                p.date_system = DateSystem::Excel1904;
            }),
        ),
        (
            "calc_mode",
            DiffDomain::WorkbookSettings,
            Box::new(|p, _| p.calc_pr.calc_mode = CalcMode::Manual),
        ),
        (
            "active_tab",
            DiffDomain::WorkbookView,
            Box::new(|p, _| p.workbook_view.active_tab = 1),
        ),
        (
            "defined_name",
            DiffDomain::DefinedNames,
            Box::new(|p, _| p.defined_name_records[0].formula = "0.2".to_owned()),
        ),
        (
            "dxf_count",
            DiffDomain::Dxfs,
            Box::new(|p, _| {
                p.styles.push_dxf_preserve(DxfSpec::new().with_bold(true));
            }),
        ),
        (
            "sheet_count",
            DiffDomain::SheetList,
            Box::new(|p, _| {
                p.sheets.push(SparseSheet::new("Extra"));
                p.sheet_formula_modes.push(Vec::new());
            }),
        ),
        (
            "sheet_visibility",
            DiffDomain::SheetList,
            Box::new(|p, _| p.sheets[0].visibility = SheetVisibility::Hidden),
        ),
        (
            "gridlines",
            DiffDomain::SheetView,
            Box::new(|p, _| {
                p.sheets[0].show_grid_lines = false;
                p.sheets[0].sheet_view.show_grid_lines = false;
            }),
        ),
        (
            "merged_cells",
            DiffDomain::MergedCells,
            Box::new(|p, _| {
                p.sheets[0]
                    .merges
                    .push(CellRect::from_a1_range("B2:C3").unwrap());
            }),
        ),
        (
            "autofilter",
            DiffDomain::AutoFilter,
            Box::new(|p, _| {
                p.sheets[0].auto_filter = Some(AutoFilterSpec::new(
                    CellRect::from_a1_range("A1:C5").unwrap(),
                ));
            }),
        ),
        (
            "hyperlinks",
            DiffDomain::Hyperlinks,
            Box::new(|p, _| {
                p.sheets[0].hyperlinks.push(HyperlinkSpec {
                    range: CellRect::from_a1_range("A2:A2").unwrap(),
                    target: HyperlinkTarget::ExternalUrl("https://example.org".to_owned()),
                    location_fragment: None,
                    display: None,
                    tooltip: None,
                    uid: None,
                });
            }),
        ),
        (
            "row_hidden",
            DiffDomain::RowGeometry,
            Box::new(|p, _| p.sheets[0].set_row_manual_hidden(3, true)),
        ),
        (
            "cell_value",
            DiffDomain::CellValues,
            Box::new(|p, _| {
                p.sheets[0].set_cell(
                    CellAddr::from_a1("A1").unwrap(),
                    StoredCell {
                        raw_formula: Some("=10+20".to_owned()),
                        value: CellValue::Number(99.0),
                        style: StyleId(0),
                        is_spill_ghost: false,
                    },
                );
            }),
        ),
        (
            "cell_formula",
            DiffDomain::CellFormulas,
            Box::new(|p, _| {
                p.sheets[0].set_cell(
                    CellAddr::from_a1("A1").unwrap(),
                    StoredCell {
                        raw_formula: Some("=15+15".to_owned()),
                        value: CellValue::Number(30.0),
                        style: StyleId(0),
                        is_spill_ghost: false,
                    },
                );
            }),
        ),
        (
            "cell_style",
            DiffDomain::CellStyles,
            Box::new(|p, bold_sid| {
                p.sheets[0].set_cell(
                    CellAddr::from_a1("A1").unwrap(),
                    StoredCell {
                        raw_formula: Some("=10+20".to_owned()),
                        value: CellValue::Number(30.0),
                        style: bold_sid,
                        is_spill_ghost: false,
                    },
                );
            }),
        ),
    ];

    for (label, expected_domain, mutate) in mutations {
        let (base, _) = build_base();
        let (mut mutated, bold_sid) = build_base();
        mutate(&mut mutated, bold_sid);
        let report = compare_ooxml_packages(&base, &mutated, &DiffOptions::default());
        assert!(
            report
                .mismatches
                .iter()
                .any(|m| m.domain == expected_domain),
            "mutation '{label}' did not trigger expected domain {expected_domain:?}; got {:?}",
            report.mismatches
        );
    }
}
