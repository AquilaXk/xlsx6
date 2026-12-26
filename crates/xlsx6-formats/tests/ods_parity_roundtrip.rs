#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use xlsx6_edit::{
    CellInput, DataTableFormulaSpec, ScenarioCellEntry, ScenarioSpec, SparklineGroupSpec,
    SparklineItemSpec, SparklineKind, WorkbookBuilder,
};
use xlsx6_formats::{
    export_ods_with_extras, import_ods_styled_bytes, import_ods_with_extras, OdsShapeSpec,
    OdsWorkbookExtras,
};
use xlsx6_formula::WorkbookView;
use xlsx6_grid::{
    AutoFilterSpec, CellAddr, CellIsOperator, CellRect, CellValue, CfRule, CfRuleKind,
    ConditionalFormattingBlock, DefinedNameRecord, HeaderFooterSpec, PageMargins, PageOrientation,
    PageSetup, SheetId, Sqref,
};
use xlsx6_ooxml::write_opc_zip;

#[test]
fn ods_parity_roundtrips_cf_autofilter_tables_sparklines_shapes_page_setup_scenarios_dt_vertical_and_names(
) {
    let mut wb = WorkbookBuilder::new("Report")
        .cell("A1", "Item")
        .expect("a1")
        .cell("B1", "Amount")
        .expect("b1")
        .cell("A2", "Alpha")
        .expect("a2")
        .cell("B2", 120.0)
        .expect("b2")
        .cell("A3", "Beta")
        .expect("a3")
        .cell("B3", 250.0)
        .expect("b3")
        .cell("C1", "VerticalLabel")
        .expect("c1")
        .cell("D2", 10.0)
        .expect("d2")
        .build();
    let s0 = SheetId(0);
    let tbl_rect = CellRect::from_a1_range("A1:B3").expect("tbl_rect");

    // 1. Conditional formatting
    if let Some(sh) = wb.sheet_mut_by_id(s0) {
        sh.conditional_formats.push(ConditionalFormattingBlock::new(
            Sqref::single(CellRect::from_a1_range("B2:B3").expect("b2b3")),
            vec![CfRule::new(
                1,
                CfRuleKind::CellIs {
                    operator: CellIsOperator::GreaterThan,
                    formulas: vec!["150".to_owned()],
                },
                None,
            )],
        ));
        // 2. AutoFilter
        sh.auto_filter = Some(AutoFilterSpec::new(tbl_rect));
        // 6. Page setup + margins + scale + header/footer
        sh.page_setup = Some(PageSetup {
            orientation: PageOrientation::Landscape,
            paper_size: 9,
            fit_to_page: true,
            fit_to_width: 1,
            fit_to_height: 2,
        });
        sh.page_margins = PageMargins {
            left: 0.5,
            right: 0.5,
            top: 0.75,
            bottom: 0.75,
            header: 0.3,
            footer: 0.3,
        };
        sh.page_scale_pct = Some(85);
        sh.header_footer = Some(HeaderFooterSpec {
            odd_header: Some("Quarterly Report".to_owned()),
            odd_footer: Some("Confidential".to_owned()),
            even_header: None,
            even_footer: None,
            first_header: None,
            first_footer: None,
            different_odd_even: false,
            different_first: false,
        });
    }

    // 3. Table
    wb.create_table_from_range(s0, "SalesTbl", tbl_rect, true)
        .expect("table");

    // 4. Sparkline group
    let mut sg = SparklineGroupSpec::new_line(
        "sg1",
        vec![SparklineItemSpec {
            data_sheet: Some("Report".to_owned()),
            data_rect: CellRect::from_a1_range("B2:B3").expect("b2b3"),
            location: CellAddr::from_a1("C2").expect("c2"),
        }],
    );
    sg.kind = SparklineKind::Column;
    sg.show_markers = true;
    sg.show_high = true;
    wb.add_sparkline_group(s0, sg).expect("sparkline");

    // 7. Scenario & 8. Data table (of:MULTIPLE.OPERATIONS)
    wb.upsert_scenario(ScenarioSpec {
        name: "BaseCase".to_owned(),
        author: String::new(),
        comment: "Baseline assumptions".to_owned(),
        locked: true,
        hidden: false,
        changing_cells: vec![ScenarioCellEntry {
            sheet: s0,
            addr: CellAddr::from_a1("B2").expect("b2"),
            value: CellValue::Number(180.0),
        }],
    })
    .expect("scenario");

    let e3 = CellAddr::from_a1("E3").expect("e3");
    wb.put_cell(s0, e3, CellInput::Formula("=TABLE(D2,)".to_owned()), None);
    wb.register_data_table_formula(
        s0,
        e3,
        DataTableFormulaSpec {
            ref_range: CellRect::single(e3),
            dt2d: false,
            dtr: true,
            r1: Some(CellAddr::from_a1("D2").expect("d2")),
            r2: None,
        },
    )
    .expect("dt");

    // 10. Named range
    wb.upsert_defined_name_record(DefinedNameRecord {
        name: "Amounts".to_owned(),
        formula: "=Report!$B$2:$B$3".to_owned(),
        local_sheet_id: None,
        comment: None,
        hidden: false,
    })
    .expect("defined name");

    // 5. Custom shape + 9. Vertical text cell
    let mut extras = OdsWorkbookExtras::default();
    extras.shapes.push(OdsShapeSpec {
        sheet: s0,
        name: "Callout1".to_owned(),
        shape_type: "round-rectangle".to_owned(),
        text: "Key Finding".to_owned(),
        x_pt: 20.0,
        y_pt: 40.0,
        width_pt: 140.0,
        height_pt: 50.0,
    });
    extras
        .vertical_text_cells
        .insert((s0, CellAddr::from_a1("C1").expect("c1")));

    let bytes = export_ods_with_extras(&wb, &extras).expect("export ods");
    let (reopened, reopened_extras) = import_ods_with_extras(&bytes).expect("import ods");

    let sh = reopened.sheet(s0).expect("sheet0");
    assert_eq!(sh.name, "Report");
    assert_eq!(sh.conditional_formats.len(), 1);
    assert_eq!(sh.conditional_formats[0].rules.len(), 1);
    assert_eq!(sh.auto_filter.as_ref().map(|af| af.range), Some(tbl_rect));
    assert_eq!(reopened.tables().len(), 1);
    assert_eq!(reopened.tables()[0].name, "SalesTbl");
    let sgs = reopened.sparkline_groups(s0).expect("sgs");
    assert_eq!(sgs.len(), 1);
    assert_eq!(sgs[0].kind, SparklineKind::Column);

    let ps = sh.page_setup.expect("page_setup");
    assert_eq!(ps.orientation, PageOrientation::Landscape);
    assert!(ps.fit_to_page);
    assert_eq!(ps.fit_to_height, 2);
    assert!((sh.page_margins.left - 0.5).abs() < 1e-3);
    assert_eq!(sh.page_scale_pct, Some(85));
    let hf = sh.header_footer.as_ref().expect("hf");
    assert_eq!(hf.odd_header.as_deref(), Some("Quarterly Report"));
    assert_eq!(hf.odd_footer.as_deref(), Some("Confidential"));

    assert_eq!(reopened.scenarios().len(), 1);
    assert_eq!(reopened.scenarios()[0].name, "BaseCase");
    assert_eq!(reopened.scenarios()[0].comment, "Baseline assumptions");
    assert!(reopened.data_table_formulas().contains_key(&(s0, e3)));
    assert_eq!(
        reopened.data_table_formulas()[&(s0, e3)].r1,
        Some(CellAddr::from_a1("D2").expect("d2"))
    );
    assert!(reopened
        .defined_name_records()
        .iter()
        .any(|d| d.name == "Amounts"));

    assert_eq!(reopened_extras.shapes.len(), 1);
    assert_eq!(reopened_extras.shapes[0].name, "Callout1");
    assert_eq!(reopened_extras.shapes[0].shape_type, "round-rectangle");
    assert_eq!(reopened_extras.shapes[0].text, "Key Finding");
    assert!(reopened_extras
        .vertical_text_cells
        .contains(&(s0, CellAddr::from_a1("C1").expect("c1"))));
}

#[test]
fn ods_adversarial_dtd_and_deep_nesting_fail_closed() {
    let mut parts = BTreeMap::new();
    parts.insert(
        "content.xml".to_owned(),
        b"<?xml version=\"1.0\"?><!DOCTYPE office:document-content [<!ENTITY x \"boom\">]><office:document-content/>".to_vec(),
    );
    let dtd_zip = write_opc_zip(&parts);
    assert!(import_ods_styled_bytes(&dtd_zip).is_err());

    let mut deep = String::from(
        r#"<?xml version="1.0"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0">"#,
    );
    for _ in 0..80 {
        deep.push_str("<a>");
    }
    for _ in 0..80 {
        deep.push_str("</a>");
    }
    deep.push_str("</office:document-content>");
    let mut deep_parts = BTreeMap::new();
    deep_parts.insert("content.xml".to_owned(), deep.into_bytes());
    let deep_zip = write_opc_zip(&deep_parts);
    assert!(import_ods_styled_bytes(&deep_zip).is_err());
}
