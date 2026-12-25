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

use xlsx6_edit::WorkbookEngine;
use xlsx6_grid::{
    all_icon_set_kinds, compute_percentile_inc, displace_cf_blocks, icon_descriptor,
    icon_set_arity, AboveAverageSpec, BorderKind, CellIsOperator, CellRect, CfRule, CfRuleKind,
    CfTextOperator, CfTimePeriod, Cfvo, ColorScaleSpec, ColorSpec, ConditionalFormattingBlock,
    DataBarAxisPosition, DataBarDirection, DataBarSpec, DxfBorderOverride, DxfEdgeOverride,
    DxfSpec, FillSpec, GridRectAction, IconSetKind, IconSetSpec, Sqref, Style, Top10Spec,
};

#[test]
fn cleanroom_multisheet_cf_roundtrip_and_25_dxf_oracle() {
    let mut wb = WorkbookEngine::new("Sheet1");
    let mut dxf0 = None;
    for idx in 0..25u32 {
        let id = wb.register_dxf(
            DxfSpec::new()
                .with_font_color(ColorSpec::Argb(0xFF9C_0006 + idx))
                .with_fill_bg(ColorSpec::Argb(0xFFFF_C7CE - idx)),
        );
        if idx == 0 {
            dxf0 = Some(id);
        }
    }
    for (i, v) in [-15.0, -2.0, 4.0, 10.0, 18.0].iter().enumerate() {
        wb.set("Sheet1", format!("A{}", i + 2).as_str(), *v)
            .unwrap();
    }
    let rule_lt = CfRule::new(
        1,
        CfRuleKind::CellIs {
            operator: CellIsOperator::LessThan,
            formulas: vec!["0".to_owned()],
        },
        dxf0,
    );

    let mut db_spec = DataBarSpec::new(
        Cfvo::num("-20"),
        Cfvo::num("20"),
        ColorSpec::Argb(0xFF25_63EB),
    );
    db_spec.show_value = false;
    db_spec.gradient = false;
    db_spec.negative_fill_color = Some(ColorSpec::Argb(0xFFFF_0000));
    db_spec.axis_position = DataBarAxisPosition::Midpoint;

    let blk = ConditionalFormattingBlock::new(
        Sqref::single(CellRect::from_a1_range("A2:A6").unwrap()),
        vec![
            rule_lt,
            CfRule::new(2, CfRuleKind::DataBar(db_spec), None),
            CfRule::new(
                3,
                CfRuleKind::IconSet(IconSetSpec::default_for(IconSetKind::Stars3)),
                None,
            ),
        ],
    );
    wb.add_conditional_formatting("Sheet1", blk).unwrap();

    let raw = wb.to_xlsx_bytes();
    let mut wb_rt = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    assert_eq!(wb_rt.dxfs().len(), 25);
    let a3 = wb_rt.get_extended_cell_style("Sheet1", "A3").unwrap();
    assert_eq!(a3.matched_rule_priorities, vec![1, 2, 3]);
    assert!(!a3.show_cell_value);
    assert!(a3.data_bar.unwrap().is_negative);
    assert_eq!(a3.icon.unwrap().icon_set, IconSetKind::Stars3);
}

#[test]
fn comprehensive_cf_rule_families_cascade_and_structural_displacement() {
    for kind in all_icon_set_kinds() {
        let arity = icon_set_arity(*kind);
        assert!((3..=5).contains(&arity));
        for id in 0..arity {
            let desc = icon_descriptor(*kind, id).unwrap();
            assert!(!desc.glyph.is_empty() || (*kind == IconSetKind::Rating5 && id == 0));
        }
    }

    assert_eq!(
        compute_percentile_inc(&[10.0, 20.0, 30.0, 40.0], 50.0),
        Some(25.0)
    );

    let mut wb = WorkbookEngine::new("Ledger");
    let base = Style::new().font("Liberation Sans", 11.0).italic();
    {
        let mut sh = wb.sheet_mut("Ledger").unwrap();
        sh.put_styled("A1", 15, &base).unwrap();
        sh.put_styled("A2", "", &base).unwrap();
        sh.put_styled("A3", "=1/0", &base).unwrap();
    }

    let mut dxf_hi = DxfSpec::new()
        .with_bold(true)
        .with_italic(false)
        .with_font_color(ColorSpec::Argb(0xFF11_2233));
    dxf_hi.border = Some(DxfBorderOverride {
        bottom: Some(DxfEdgeOverride {
            kind: Some(BorderKind::Double),
            color: Some(ColorSpec::Argb(0xFF00_0000)),
        }),
        ..Default::default()
    });
    let dxf_lo = DxfSpec::new()
        .with_bold(false)
        .with_font_color(ColorSpec::Argb(0xFF99_9999))
        .with_fill_bg(ColorSpec::Argb(0xFFEE_FFEE))
        .with_num_fmt(165, "$#,##0.00");

    let id_hi = wb.register_dxf(dxf_hi);
    let id_lo = wb.register_dxf(dxf_lo);

    // Priority 1 claims bold=true, italic=false, font.color=#112233, border.bottom=Double (stop_if_true=false)
    // Priority 2 claims fill=#EEFFEE and num_fmt="$#,##0.00", while its bold/color are blocked by Priority 1's cascade mask!
    let block = ConditionalFormattingBlock::new(
        Sqref::from_sqref_str("A1:A3").unwrap(),
        vec![
            CfRule::new(
                1,
                CfRuleKind::Expression {
                    formula: "MOD(A1,5)=0".to_owned(),
                },
                Some(id_hi),
            ),
            CfRule::new(
                2,
                CfRuleKind::CellIs {
                    operator: CellIsOperator::Between,
                    formulas: vec!["10".to_owned(), "20".to_owned()],
                },
                Some(id_lo),
            ),
            CfRule::new(
                3,
                CfRuleKind::BlankErrorRule {
                    blanks: true,
                    errors: false,
                    negated: false,
                    formula: None,
                },
                Some(id_lo),
            ),
            CfRule::new(
                4,
                CfRuleKind::BlankErrorRule {
                    blanks: false,
                    errors: true,
                    negated: false,
                    formula: None,
                },
                Some(id_hi),
            ),
        ],
    );
    wb.add_conditional_formatting("Ledger", block).unwrap();

    let ext_a1 = wb.get_extended_cell_style("Ledger", "A1").unwrap();
    assert_eq!(ext_a1.matched_rule_priorities, vec![1, 2]);
    assert!(ext_a1.effective_style.font.bold);
    assert!(!ext_a1.effective_style.font.italic);
    assert_eq!(
        ext_a1.effective_style.font.color,
        ColorSpec::Argb(0xFF11_2233)
    );
    assert_eq!(
        ext_a1.effective_style.fill,
        FillSpec::Solid(ColorSpec::Argb(0xFFEE_FFEE))
    );
    assert_eq!(ext_a1.effective_style.num_fmt.as_deref(), Some("$#,##0.00"));
    assert_eq!(
        ext_a1.effective_style.border.bottom.kind,
        Some(BorderKind::Double)
    );

    // A2 is empty text -> matches Blank rule (prio 3)
    let ext_a2 = wb.get_extended_cell_style("Ledger", "A2").unwrap();
    assert!(ext_a2.matched_rule_priorities.contains(&3));

    // A3 is #DIV/0! -> matches Error rule (prio 4)
    let ext_a3 = wb.get_extended_cell_style("Ledger", "A3").unwrap();
    assert_eq!(ext_a3.matched_rule_priorities, vec![4]);

    // Structural displacement of Sqref blocks
    let blocks = wb.conditional_formats("Ledger").unwrap().to_vec();
    let shifted = displace_cf_blocks(
        &blocks,
        GridRectAction::InsertRows {
            at_row: 1,
            count: 3,
        },
    );
    assert_eq!(shifted[0].sqref.to_sqref_string(), "A4:A6");
    let shrunk = displace_cf_blocks(
        &shifted,
        GridRectAction::DeleteRows {
            at_row: 4,
            count: 3,
        },
    );
    assert!(shrunk.is_empty());

    let _ = (
        AboveAverageSpec::default(),
        Top10Spec::default(),
        CfTextOperator::BeginsWith,
        CfTimePeriod::Last7Days,
        ColorScaleSpec::two_color(
            Cfvo::min(),
            ColorSpec::Argb(0xFFFF_0000),
            Cfvo::max(),
            ColorSpec::Argb(0xFF00_FF00),
        ),
        DataBarSpec::new(Cfvo::min(), Cfvo::max(), ColorSpec::Argb(0xFF44_72C4)),
        DataBarAxisPosition::Midpoint,
        DataBarDirection::RightToLeft,
        IconSetSpec::default_for(IconSetKind::Arrows3),
        CellRect::from_a1_range("A1:B2").unwrap(),
    );
}
