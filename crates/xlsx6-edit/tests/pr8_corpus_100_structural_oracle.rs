#![forbid(unsafe_code)]

use xlsx6_edit::{BorderPreset, Formula, StylePatch, WorkbookEngine};
use xlsx6_formula::{
    parse_formula, parse_localized_formula, parse_r1c1_formula, stringify_expr_ooxml_xlfn,
    stringify_formula_a1, stringify_formula_localized, stringify_formula_r1c1,
};
use xlsx6_grid::{
    AutoFilterSpec, BorderKind, CellAddr, CellIsOperator, CellRect, CellValue, CfRule, CfRuleKind,
    ColorSpec, ConditionalFormattingBlock, DefinedNameRecord, DiscreteFilters, DxfSpec,
    FilterColumnPredicate, FilterColumnSpec, GridLocaleId, HAlign, HyperlinkSpec, HyperlinkTarget,
    SheetVisibility, Sqref,
};
use xlsx6_ooxml::{compare_xlsx_bytes, decode_xlsx, DiffOptions};

#[test]
fn cleanroom_synthetic_workbooks_100_percent_formula_oracle() {
    for idx in 1..=20u32 {
        let mut wb = WorkbookEngine::new("Quant");
        for r in 1..=12u32 {
            wb.set("Quant", format!("A{r}").as_str(), (r * idx) as f64)
                .unwrap();
        }
        wb.set("Quant", "B1", "=SUM(A1:A12)").unwrap();
        wb.set("Quant", "B2", "=AVERAGE(A1:A12)").unwrap();
        wb.set("Quant", "B3", "=MEDIAN(A1:A12)").unwrap();
        wb.set("Quant", "B4", "=MDETERM({4,2;1,3})").unwrap();
        wb.set("Quant", "B5", "=PERCENTOF(A3,A1:A12)").unwrap();
        wb.set("Quant", "B6", "=DOLLAR(1234.567,2)").unwrap();

        let bytes = wb.to_xlsx_bytes();
        let pkg = decode_xlsx(&bytes).unwrap();
        let rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
        for r in 1..=6u32 {
            let cached = pkg.sheets[0].get_value(CellAddr { row: r, col: 2 });
            let actual = rt.get("Quant", format!("B{r}").as_str()).unwrap();
            match (&cached, &actual) {
                (CellValue::Number(a), CellValue::Number(b)) => assert!((*a - *b).abs() <= 1e-9),
                _ => assert_eq!(cached, actual),
            }
        }
    }
}

#[test]
fn full_schema_xlsx_idempotent_roundtrip_zero_structural_diff() {
    let mut wb = WorkbookEngine::new("Overview");
    wb.add_sheet("Details");
    wb.add_sheet("HiddenVault");
    wb.set_sheet_visibility("HiddenVault", SheetVisibility::VeryHidden)
        .unwrap();

    wb.upsert_defined_name_record(DefinedNameRecord::new("GlobalRate", "0.0825"))
        .unwrap();
    wb.set("Overview", "A1", "Category").unwrap();
    wb.set("Overview", "B1", "Base").unwrap();
    wb.set("Overview", "C1", "Taxed").unwrap();
    wb.set("Overview", "A2", "Compute").unwrap();
    wb.set("Overview", "B2", 1200.0).unwrap();
    wb.set("Overview", "C2", Formula("=B2*(1+GlobalRate)"))
        .unwrap();
    wb.set("Overview", "A3", "Storage").unwrap();
    wb.set("Overview", "B3", 450.0).unwrap();
    wb.set("Overview", "C3", Formula("=B3*(1+GlobalRate)"))
        .unwrap();
    wb.set(
        "Overview",
        "D2",
        Formula("=XLOOKUP(\"Storage\",A2:A3,C2:C3)"),
    )
    .unwrap();

    wb.apply_style_patch_to_range(
        "Overview",
        CellRect::from_a1_range("A1:C1").unwrap(),
        &StylePatch {
            bold: Some(true),
            h_align: Some(HAlign::Center),
            ..Default::default()
        },
    )
    .unwrap();
    wb.set_range_border_preset(
        "Overview",
        CellRect::from_a1_range("A1:C3").unwrap(),
        BorderPreset::AllBorders,
        BorderKind::Thin,
        ColorSpec::Argb(0xFF33_4455),
    )
    .unwrap();

    let dxf = wb.register_dxf(DxfSpec::new().with_fill_bg(ColorSpec::Argb(0xFFC6_EFCE)));
    wb.add_conditional_formatting(
        "Overview",
        ConditionalFormattingBlock::new(
            Sqref::from_sqref_str("B2:B3").unwrap(),
            vec![CfRule::new(
                1,
                CfRuleKind::CellIs {
                    operator: CellIsOperator::GreaterThan,
                    formulas: vec!["500".to_owned()],
                },
                Some(dxf),
            )],
        ),
    )
    .unwrap();

    let mut af = AutoFilterSpec::new(CellRect::from_a1_range("A1:C3").unwrap());
    af.columns.push(FilterColumnSpec::new(
        0,
        FilterColumnPredicate::Values(DiscreteFilters {
            values: vec!["Compute".to_owned()],
            blank: false,
            date_groups: Vec::new(),
        }),
    ));
    wb.set_auto_filter("Overview", af).unwrap();
    wb.set_hyperlink(
        "Overview",
        HyperlinkSpec {
            range: CellRect::from_a1_range("A2:A2").unwrap(),
            target: HyperlinkTarget::ExternalUrl("https://example.org/compute".to_owned()),
            location_fragment: None,
            display: Some("Compute".to_owned()),
            tooltip: None,
            uid: None,
        },
        true,
    )
    .unwrap();

    let bytes_1 = wb.to_xlsx_bytes();
    let rt = WorkbookEngine::from_xlsx_bytes(&bytes_1).unwrap();
    let bytes_2 = rt.to_xlsx_bytes();
    let diff = compare_xlsx_bytes(&bytes_1, &bytes_2, &DiffOptions::default()).unwrap();
    assert!(
        diff.mismatches.is_empty(),
        "idempotent full-schema roundtrip diff: {:?}",
        diff.mismatches
    );
    assert_eq!(
        rt.sheet_visibility("HiddenVault").unwrap(),
        SheetVisibility::VeryHidden
    );
}

#[test]
fn seven_locales_localized_r1c1_xlfn_and_xlsx_roundtrip_parity() {
    let locales = [
        GridLocaleId::EnUs,
        GridLocaleId::EnGb,
        GridLocaleId::DeDe,
        GridLocaleId::FrFr,
        GridLocaleId::EsEs,
        GridLocaleId::KoKr,
        GridLocaleId::JaJp,
    ];
    let formulas = [
        "=SUM(A1:A5)+AVERAGE(B1:B5)",
        "=IF(A1>0,XLOOKUP(A1,A1:A5,B1:B5),0)",
        "=LET(k,A1*2,k+10)",
    ];
    let base = CellAddr::new(3, 3).unwrap();

    for loc in locales {
        let mut wb = WorkbookEngine::new("Loc");
        for r in 1..=5u32 {
            wb.set("Loc", format!("A{r}").as_str(), r as f64).unwrap();
            wb.set("Loc", format!("B{r}").as_str(), (r * 10) as f64)
                .unwrap();
        }
        for (i, src) in formulas.iter().enumerate() {
            let ast = parse_formula(src).unwrap();
            let loc_str = stringify_formula_localized(&ast, loc);
            let parsed_loc = parse_localized_formula(&loc_str, loc).unwrap();
            assert_eq!(stringify_formula_a1(&parsed_loc), *src);

            let r1c1 = stringify_formula_r1c1(&ast, base);
            let parsed_r1c1 = parse_r1c1_formula(&r1c1, base).unwrap();
            assert_eq!(stringify_formula_a1(&parsed_r1c1), *src);

            let xlfn = stringify_expr_ooxml_xlfn(&ast);
            if src.contains("XLOOKUP") || src.contains("LET") {
                assert!(xlfn.contains("_xlfn."));
            }

            wb.set("Loc", format!("C{}", i + 1).as_str(), Formula(src))
                .unwrap();
        }

        let b1 = wb.to_xlsx_bytes();
        let rt = WorkbookEngine::from_xlsx_bytes(&b1).unwrap();
        let b2 = rt.to_xlsx_bytes();
        let diff = compare_xlsx_bytes(&b1, &b2, &DiffOptions::default()).unwrap();
        assert!(
            diff.mismatches.is_empty(),
            "locale {loc:?} diff: {:?}",
            diff.mismatches
        );
    }
}

#[test]
fn parameterized_structural_ooxml_roundtrip_blueprints_zero_diff() {
    let presets = [
        BorderPreset::AllBorders,
        BorderPreset::Outline,
        BorderPreset::TopAndBottom,
    ];
    let named_styles = ["Comma", "Currency", "Percent", "Heading 1"];

    for bp in 1..=16u32 {
        let s1 = format!("SheetA_{bp}");
        let s2 = format!("SheetB_{bp}");
        let mut wb = WorkbookEngine::new(&s1);
        wb.add_sheet(&s2);

        for r in 1..=8u32 {
            let f_str = format!("=B{r}*2+{bp}");
            wb.set(
                s1.as_str(),
                format!("A{r}").as_str(),
                format!("Item_{bp}_{r}"),
            )
            .unwrap();
            wb.set(
                s1.as_str(),
                format!("B{r}").as_str(),
                (r * bp) as f64 * 1.25,
            )
            .unwrap();
            wb.set(
                s1.as_str(),
                format!("C{r}").as_str(),
                Formula(f_str.as_str()),
            )
            .unwrap();
        }
        let sum_f = format!("=SUM({s1}!C1:C8)");
        wb.set(s2.as_str(), "A1", Formula(sum_f.as_str())).unwrap();
        wb.set(
            s2.as_str(),
            "A2",
            "  leading and trailing xml:space preserved  ",
        )
        .unwrap();

        wb.apply_named_cell_style_to_range(
            s1.as_str(),
            CellRect::from_a1_range("B1:C8").unwrap(),
            named_styles[(bp as usize) % named_styles.len()],
        )
        .unwrap();
        wb.set_range_border_preset(
            s1.as_str(),
            CellRect::from_a1_range("A1:C8").unwrap(),
            presets[(bp as usize) % presets.len()],
            BorderKind::Thin,
            ColorSpec::Argb(0xFF22_3344),
        )
        .unwrap();

        if bp % 2 == 0 {
            wb.freeze_rows_and_cols(s1.as_str(), 1, 1).unwrap();
        }
        if bp % 3 == 0 {
            wb.merge_across(s2.as_str(), CellRect::from_a1_range("B2:D3").unwrap())
                .unwrap();
        }
        if bp % 4 == 0 {
            wb.set_row_hidden(s1.as_str(), 4, true).unwrap();
        }

        let b1 = wb.to_xlsx_bytes();
        let rt = WorkbookEngine::from_xlsx_bytes(&b1).unwrap();
        let b2 = rt.to_xlsx_bytes();
        let diff = compare_xlsx_bytes(&b1, &b2, &DiffOptions::default()).unwrap();
        assert!(
            diff.mismatches.is_empty(),
            "blueprint {bp} structural diff: {:?}",
            diff.mismatches
        );
        assert_eq!(
            rt.get(s2.as_str(), "A2").unwrap(),
            CellValue::Text("  leading and trailing xml:space preserved  ".to_owned())
        );
    }
}
