#![forbid(unsafe_code)]

use xlsx6_grid::{
    apply_dxf_cascade, compute_percentile_inc, displace_cf_blocks, icon_descriptor, icon_set_arity,
    interpolate_argb_linear, interpolate_color_scale_2, interpolate_color_scale_3,
    resolve_color_scale_cell, resolve_data_bar_cell, resolve_icon_set_cell, BorderKind, CfRule,
    CfRuleKind, Cfvo, ColorScaleStopResolved, ColorSpec, ConditionalFormattingBlock,
    DataBarAxisPosition, DataBarDirection, DataBarRangeBounds, DataBarSpec, DxfBorderOverride,
    DxfEdgeOverride, DxfSpec, FillSpec, GridRectAction, IconSetKind, IconSetSpec, Sqref, Style,
    ThemePalette,
};

#[test]
fn all_20_icon_sets_forward_reverse_strict_and_ooxml_roundtrip() {
    let sets: &[(IconSetKind, &str, u8, bool)] = &[
        (IconSetKind::Arrows3, "3Arrows", 3, false),
        (IconSetKind::Arrows3Gray, "3ArrowsGray", 3, false),
        (IconSetKind::Flags3, "3Flags", 3, false),
        (
            IconSetKind::TrafficLights3Unrimmed,
            "3TrafficLights1",
            3,
            false,
        ),
        (
            IconSetKind::TrafficLights3Rimmed,
            "3TrafficLights2",
            3,
            false,
        ),
        (IconSetKind::Signs3, "3Signs", 3, false),
        (IconSetKind::Symbols3Circled, "3Symbols", 3, false),
        (IconSetKind::Symbols3Uncircled, "3Symbols2", 3, false),
        (IconSetKind::Stars3, "3Stars", 3, true),
        (IconSetKind::Triangles3, "3Triangles", 3, true),
        (IconSetKind::Arrows4, "4Arrows", 4, false),
        (IconSetKind::Arrows4Gray, "4ArrowsGray", 4, false),
        (IconSetKind::RedToBlack4, "4RedToBlack", 4, false),
        (IconSetKind::Rating4, "4Rating", 4, false),
        (IconSetKind::TrafficLights4, "4TrafficLights", 4, false),
        (IconSetKind::Arrows5, "5Arrows", 5, false),
        (IconSetKind::Arrows5Gray, "5ArrowsGray", 5, false),
        (IconSetKind::Rating5, "5Rating", 5, false),
        (IconSetKind::Quarters5, "5Quarters", 5, false),
        (IconSetKind::Boxes5, "5Boxes", 5, true),
    ];

    for &(kind, ooxml, arity, is_x14) in sets {
        assert_eq!(kind.as_ooxml_str(), ooxml);
        assert_eq!(IconSetKind::from_ooxml_str(ooxml), Some(kind));
        assert_eq!(kind.is_x14_extension_set(), is_x14);
        assert_eq!(icon_set_arity(kind), arity);
        assert!(icon_descriptor(kind, arity).is_none());
        for i in 0..arity {
            assert!(icon_descriptor(kind, i).is_some());
        }

        let mut spec = IconSetSpec::default_for(kind);
        let th_gte: Vec<(f64, bool)> = (0..arity).map(|i| ((i as f64) * 20.0, true)).collect();
        let th_gt: Vec<(f64, bool)> = (0..arity).map(|i| ((i as f64) * 20.0, i == 0)).collect();

        for i in 0..arity {
            let v = (i as f64) * 20.0;
            let res = resolve_icon_set_cell(v, &spec, &th_gte).unwrap();
            assert_eq!(res.bucket_index, i);
            assert_eq!(res.icon_id, i);
            assert!(res.show_value);

            if i > 0 {
                // Strict '>' places exact boundary value in previous bucket
                let strict = resolve_icon_set_cell(v, &spec, &th_gt).unwrap();
                assert_eq!(strict.bucket_index, i - 1);
            }
        }

        // Reverse icon mapping
        spec.reverse = true;
        let rev_low = resolve_icon_set_cell(0.0, &spec, &th_gte).unwrap();
        assert_eq!(rev_low.icon_id, arity - 1);
        let rev_high = resolve_icon_set_cell((arity as f64) * 20.0, &spec, &th_gte).unwrap();
        assert_eq!(rev_high.icon_id, 0);
    }
}

#[test]
fn color_scales_2_and_3_stop_interpolation_and_percentiles() {
    // 2-stop linear interpolation & clamping
    let lo = ColorScaleStopResolved {
        threshold: 0.0,
        argb: 0xFF00_0000,
    };
    let hi = ColorScaleStopResolved {
        threshold: 100.0,
        argb: 0xFFFF_FFFF,
    };
    assert_eq!(interpolate_color_scale_2(-50.0, lo, hi), 0xFF00_0000);
    assert_eq!(interpolate_color_scale_2(0.0, lo, hi), 0xFF00_0000);
    assert_eq!(interpolate_color_scale_2(100.0, lo, hi), 0xFFFF_FFFF);
    assert_eq!(interpolate_color_scale_2(250.0, lo, hi), 0xFFFF_FFFF);
    let mid = interpolate_color_scale_2(50.0, lo, hi);
    assert_eq!(mid, interpolate_argb_linear(lo.argb, hi.argb, 0.5));

    // 3-stop gradients across 5 classic palettes and 11 sample steps
    let palettes = [
        (0xFFF8_696B, 0xFFFF_EB84, 0xFF63_BE7B), // Red-Yellow-Green
        (0xFF63_BE7B, 0xFFFF_EB84, 0xFFF8_696B), // Green-Yellow-Red
        (0xFF5A_8AC6, 0xFFFF_FFFF, 0xFFF8_696B), // Blue-White-Red
        (0xFFFF_8000, 0xFFFF_F2CC, 0xFFFF_D966), // Orange-Cream-Gold
        (0xFF22_2222, 0xFF88_8888, 0xFFEE_EEEE), // Mono Slate
    ];
    for (c0, c1, c2) in palettes {
        let stops = [
            ColorScaleStopResolved {
                threshold: -100.0,
                argb: c0,
            },
            ColorScaleStopResolved {
                threshold: 0.0,
                argb: c1,
            },
            ColorScaleStopResolved {
                threshold: 100.0,
                argb: c2,
            },
        ];
        assert_eq!(
            interpolate_color_scale_3(-100.0, stops[0], stops[1], stops[2]),
            c0
        );
        assert_eq!(
            interpolate_color_scale_3(0.0, stops[0], stops[1], stops[2]),
            c1
        );
        assert_eq!(
            interpolate_color_scale_3(100.0, stops[0], stops[1], stops[2]),
            c2
        );
        for step in 0..=10 {
            let v = -100.0 + (step as f64) * 20.0;
            let got = resolve_color_scale_cell(v, &stops).unwrap();
            assert_eq!(
                got,
                interpolate_color_scale_3(v, stops[0], stops[1], stops[2])
            );
            assert_eq!(got >> 24, 0xFF);
        }
    }

    // Inclusive percentile matrix across sample sizes and quantiles
    for n in [1usize, 2, 5, 10, 25] {
        let data: Vec<f64> = (1..=n).map(|i| i as f64).collect();
        for &p in &[0.0, 25.0, 50.0, 75.0, 100.0] {
            let expected = 1.0 + (p / 100.0) * ((n - 1) as f64);
            let got = compute_percentile_inc(&data, p).unwrap();
            assert!(
                (got - expected).abs() < 1e-8,
                "percentile_inc n={n} p={p}: got {got}, expected {expected}"
            );
        }
    }
    assert!(compute_percentile_inc(&[], 50.0).is_none());
}

#[test]
fn data_bars_dxf_cascade_and_cf_block_displacement() {
    let theme = ThemePalette::default();
    let mut spec = DataBarSpec::new(
        Cfvo::num("0.0"),
        Cfvo::num("100.0"),
        ColorSpec::Argb(0xFF44_72C4),
    );
    spec.min_length_pct = 10;
    spec.max_length_pct = 90;
    spec.axis_position = DataBarAxisPosition::Automatic;
    spec.direction = DataBarDirection::Context;
    spec.border = true;
    spec.negative_border_same_as_positive = false;
    spec.negative_fill_color = Some(ColorSpec::Argb(0xFFCC_1122));
    spec.negative_border_color = Some(ColorSpec::Argb(0xFF77_0011));

    // Positive-only range
    let pos = resolve_data_bar_cell(
        50.0,
        &spec,
        DataBarRangeBounds {
            effective_min: 0.0,
            effective_max: 100.0,
        },
        &theme,
    )
    .unwrap();
    assert!(!pos.is_negative);
    assert!((pos.axis_ratio - 0.0).abs() < 1e-6);
    assert!(pos.bar_length_ratio > 0.4 && pos.bar_length_ratio < 0.6);

    // Mixed negative/positive range with automatic zero axis
    let neg = resolve_data_bar_cell(
        -50.0,
        &spec,
        DataBarRangeBounds {
            effective_min: -100.0,
            effective_max: 100.0,
        },
        &theme,
    )
    .unwrap();
    assert!(neg.is_negative);
    assert!((neg.axis_ratio - 0.5).abs() < 1e-6);
    assert_eq!(neg.fill_argb, 0xFFCC_1122);

    // DXF cascade overrides font/fill/border without clobbering unspecified fields
    let base = Style::new().font("Liberation Sans", 11.0);
    let mut dxf = DxfSpec::new()
        .with_bold(true)
        .with_fill_bg(ColorSpec::Argb(0xFFC6_EFCE));
    dxf.border = Some(DxfBorderOverride {
        top: Some(DxfEdgeOverride {
            kind: Some(BorderKind::Thin),
            color: Some(ColorSpec::Argb(0xFF00_6100)),
        }),
        ..DxfBorderOverride::default()
    });
    let merged = apply_dxf_cascade(&base, &[&dxf], &theme);
    assert!(merged.font.bold);
    assert_eq!(merged.font.name, "Liberation Sans");
    assert_eq!(merged.fill, FillSpec::Solid(ColorSpec::Argb(0xFFC6_EFCE)));
    assert!(merged.border.top.kind.is_some());

    // CF block sqref structural displacement
    let blocks = vec![ConditionalFormattingBlock::new(
        Sqref::from_sqref_str("B3:D8").unwrap(),
        vec![CfRule::new(1, CfRuleKind::DataBar(spec), None)],
    )];
    let displaced = displace_cf_blocks(
        &blocks,
        GridRectAction::InsertRows {
            at_row: 5,
            count: 2,
        },
    );
    assert_eq!(displaced[0].sqref.to_sqref_string(), "B3:D10");
}
