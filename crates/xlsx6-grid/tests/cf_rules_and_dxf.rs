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

use xlsx6_grid::{
    all_icon_set_kinds, apply_dxf_cascade, compute_percentile_inc, displace_cf_blocks,
    icon_descriptor, icon_set_arity, interpolate_argb_linear, interpolate_color_scale_2,
    interpolate_color_scale_3, resolve_color_scale_cell, resolve_data_bar_cell,
    resolve_icon_set_cell, BorderKind, CellAddr, Cfvo, ColorScaleStopResolved, ColorSpec,
    ConditionalFormattingBlock, CustomCfIcon, DataBarAxisPosition, DataBarRangeBounds, DataBarSpec,
    DxfAlignOverride, DxfBorderOverride, DxfEdgeOverride, DxfSpec, FillSpec, GridRectAction,
    HAlign, IconSetKind, IconSetSpec, Sqref, Style, ThemePalette, VAlign,
};

#[test]
fn sqref_multi_range_unique_coords_and_anchor_top_left() {
    let sq = Sqref::from_sqref_str("F1 E1:E12 E10:F12").unwrap();
    assert_eq!(sq.bounding_top_left(), Some(CellAddr { row: 1, col: 5 }));
    let coords = sq.unique_coords();
    assert_eq!(coords.len(), 12 + 1 + 3);
    assert!(sq.contains(CellAddr::from_a1("F1").unwrap()));
    assert!(sq.contains(CellAddr::from_a1("E12").unwrap()));
    assert!(sq.contains(CellAddr::from_a1("F11").unwrap()));
    assert!(!sq.contains(CellAddr::from_a1("F2").unwrap()));
}

#[test]
fn dxf_priority_cascade_locks_higher_precedence_attributes() {
    let theme = ThemePalette::default();
    let base = Style::new()
        .font("Liberation Sans", 10.0)
        .color("#000000")
        .align_h(HAlign::Left);

    let mut hi = DxfSpec::new()
        .with_bold(true)
        .with_font_color(ColorSpec::Argb(0xFFAA_0000));
    hi.alignment = Some(DxfAlignOverride {
        h_align: Some(HAlign::Center),
        v_align: None,
        wrap_text: Some(true),
        indent: None,
    });

    let mut lo = DxfSpec::new()
        .with_bold(false)
        .with_italic(true)
        .with_font_color(ColorSpec::Argb(0xFF00_BB00))
        .with_fill_bg(ColorSpec::Argb(0xFFEE_FFEE))
        .with_num_fmt(170, "0.00%");
    lo.alignment = Some(DxfAlignOverride {
        h_align: Some(HAlign::Right),
        v_align: Some(VAlign::Center),
        wrap_text: Some(false),
        indent: Some(2),
    });
    lo.border = Some(DxfBorderOverride {
        top: Some(DxfEdgeOverride {
            kind: Some(BorderKind::Thin),
            color: Some(ColorSpec::Argb(0xFF22_2222)),
        }),
        ..Default::default()
    });

    let resolved = apply_dxf_cascade(&base, &[&hi, &lo], &theme);
    assert!(resolved.font.bold);
    assert!(resolved.font.italic);
    assert_eq!(resolved.font.color, ColorSpec::Argb(0xFFAA_0000));
    assert_eq!(resolved.fill, FillSpec::Solid(ColorSpec::Argb(0xFFEE_FFEE)));
    assert_eq!(resolved.num_fmt.as_deref(), Some("0.00%"));
    assert_eq!(resolved.h_align, HAlign::Center);
    assert_eq!(resolved.v_align, VAlign::Center);
    assert!(resolved.wrap_text);
    assert_eq!(resolved.indent, 2);
    assert_eq!(resolved.border.top.kind, Some(BorderKind::Thin));
}

#[test]
fn color_scale_2_and_3_stop_interpolation_and_non_monotonic_clamping() {
    assert_eq!(
        interpolate_argb_linear(0xFF00_0000, 0xFFFF_FF00, 0.5),
        0xFF80_8000
    );
    assert_eq!(
        compute_percentile_inc(&[1.0, 2.0, 3.0, 4.0, 6.0, 7.0], 50.0),
        Some(3.5)
    );

    let s0 = ColorScaleStopResolved {
        threshold: 0.0,
        argb: 0xFFFF_0000,
    };
    let s1 = ColorScaleStopResolved {
        threshold: 50.0,
        argb: 0xFFFF_FF00,
    };
    let s2 = ColorScaleStopResolved {
        threshold: 100.0,
        argb: 0xFF00_FF00,
    };

    assert_eq!(interpolate_color_scale_2(-10.0, s0, s2), 0xFFFF_0000);
    assert_eq!(interpolate_color_scale_2(120.0, s0, s2), 0xFF00_FF00);
    assert_eq!(
        resolve_color_scale_cell(25.0, &[s0, s1, s2]),
        Some(0xFFFF_8000)
    );
    assert_eq!(
        resolve_color_scale_cell(75.0, &[s0, s1, s2]),
        Some(0xFF80_FF00)
    );

    // MS-OI29500 out-of-order midpoint (mid=20 > max=0) clamps mid to [min, max] = [-1, 0]
    let nm_min = ColorScaleStopResolved {
        threshold: -1.0,
        argb: 0xFFFF_7128,
    };
    let nm_mid = ColorScaleStopResolved {
        threshold: 20.0,
        argb: 0xFFFF_EB84,
    };
    let nm_max = ColorScaleStopResolved {
        threshold: 0.0,
        argb: 0xFFFF_C000,
    };
    assert_eq!(
        interpolate_color_scale_3(-1.0, nm_min, nm_mid, nm_max),
        0xFFFF_7128
    );
    assert_eq!(
        interpolate_color_scale_3(3.0, nm_min, nm_mid, nm_max),
        0xFFFF_C000
    );
}

#[test]
fn data_bar_positive_negative_axis_and_midpoint_modes() {
    let theme = ThemePalette::default();
    let mut spec = DataBarSpec::new(
        Cfvo::num("-5"),
        Cfvo::num("10"),
        ColorSpec::Argb(0xFF63_8EC6),
    );
    spec.min_length_pct = 0;
    spec.max_length_pct = 100;
    spec.gradient = false;
    spec.border = true;
    spec.negative_border_same_as_positive = false;
    spec.negative_fill_color = Some(ColorSpec::Argb(0xFFFF_0000));
    spec.negative_border_color = Some(ColorSpec::Argb(0xFF88_0000));

    let neg = resolve_data_bar_cell(
        -2.5,
        &spec,
        DataBarRangeBounds {
            effective_min: -5.0,
            effective_max: 10.0,
        },
        &theme,
    )
    .unwrap();
    assert!(neg.is_negative);
    assert!((neg.axis_ratio - (1.0 / 3.0)).abs() < 1e-9);
    assert!((neg.bar_length_ratio - (1.0 / 6.0)).abs() < 1e-9);
    assert_eq!(neg.fill_argb, 0xFFFF_0000);
    assert_eq!(neg.border_argb, Some(0xFF88_0000));

    spec.axis_position = DataBarAxisPosition::Midpoint;
    let pos_mid = resolve_data_bar_cell(
        5.0,
        &spec,
        DataBarRangeBounds {
            effective_min: -5.0,
            effective_max: 10.0,
        },
        &theme,
    )
    .unwrap();
    assert!(!pos_mid.is_negative);
    assert!((pos_mid.axis_ratio - 0.5).abs() < 1e-9);
    assert!((pos_mid.bar_length_ratio - 0.25).abs() < 1e-9);
}

#[test]
fn icon_set_all_20_catalogs_reverse_strict_gt_and_custom_icons() {
    assert_eq!(all_icon_set_kinds().len(), 20);
    for &set in all_icon_set_kinds() {
        let arity = icon_set_arity(set);
        let mut spec = IconSetSpec::default_for(set);
        let thresholds: Vec<(f64, bool)> = (0..arity).map(|i| ((i as f64) * 25.0, true)).collect();
        for b in 0..arity {
            let v = (b as f64) * 25.0;
            let resolved = resolve_icon_set_cell(v, &spec, &thresholds).unwrap();
            assert_eq!(resolved.bucket_index, b);
            assert_eq!(resolved.icon_id, b);
        }
        spec.reverse = true;
        let rev0 = resolve_icon_set_cell(0.0, &spec, &thresholds).unwrap();
        assert_eq!(rev0.icon_id, arity - 1);
    }

    // Strict `>` (`gte = false`) on cutoff 50.0 keeps value 50.0 in bucket 0!
    let strict_spec = IconSetSpec::default_for(IconSetKind::TrafficLights3Unrimmed);
    let strict_th = vec![(0.0, true), (50.0, false), (80.0, true)];
    assert_eq!(
        resolve_icon_set_cell(50.0, &strict_spec, &strict_th)
            .unwrap()
            .bucket_index,
        0
    );
    assert_eq!(
        resolve_icon_set_cell(50.0001, &strict_spec, &strict_th)
            .unwrap()
            .bucket_index,
        1
    );

    // Custom x14:cfIcon including NoIcons suppression on middle bucket
    let mut custom_spec = IconSetSpec::default_for(IconSetKind::Arrows3);
    custom_spec.custom_icons = vec![
        CustomCfIcon {
            icon_set: IconSetKind::Stars3,
            icon_id: Some(0),
        },
        CustomCfIcon {
            icon_set: IconSetKind::NoIcons,
            icon_id: None,
        },
        CustomCfIcon {
            icon_set: IconSetKind::Boxes5,
            icon_id: Some(4),
        },
    ];
    let th3 = vec![(0.0, true), (33.0, true), (67.0, true)];
    assert_eq!(
        resolve_icon_set_cell(10.0, &custom_spec, &th3)
            .unwrap()
            .icon_set,
        IconSetKind::Stars3
    );
    assert!(resolve_icon_set_cell(50.0, &custom_spec, &th3).is_none());
    assert_eq!(
        resolve_icon_set_cell(90.0, &custom_spec, &th3)
            .unwrap()
            .icon_set,
        IconSetKind::Boxes5
    );
    assert!(icon_descriptor(IconSetKind::NoIcons, 0).is_none());
}

#[test]
fn displace_cf_blocks_handles_partial_and_complete_deletions() {
    let block =
        ConditionalFormattingBlock::new(Sqref::from_sqref_str("B2:D6 F2:G3").unwrap(), Vec::new());
    let after_col_ins = displace_cf_blocks(
        &[block],
        GridRectAction::InsertCols {
            at_col: 3,
            count: 2,
        },
    );
    assert_eq!(after_col_ins[0].sqref.to_sqref_string(), "B2:F6 H2:I3");

    let after_row_del = displace_cf_blocks(
        &after_col_ins,
        GridRectAction::DeleteRows {
            at_row: 2,
            count: 2,
        },
    );
    // H2:I3 is completely inside deleted rows 2..=3, leaving B2:F4!
    assert_eq!(after_row_del[0].sqref.to_sqref_string(), "B2:F4");
}
