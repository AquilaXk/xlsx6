#![forbid(unsafe_code)]

use xlsx6_grid::{
    adjust_format_decimal_places, argb_to_argb_hex, argb_to_rgb_hex, build_accounting_format_code,
    build_currency_format_code, color_from_1_to_56, format_cell_value,
    format_cell_value_with_width, indexed_palette_argb, inspect_num_fmt, nearest_color_1_to_56,
    parse_color_bracket_token, CalcError, CellValue, DateSystem, GridLocaleId, HAlign,
    NegativeDisplayStyle, ISO_4217_CURRENCIES,
};

#[test]
fn all_56_palette_colors_section_routing_and_ooxml_indices() {
    for idx in 1u8..=56 {
        let fc = color_from_1_to_56(idx).unwrap_or_else(|| panic!("missing Color{idx}"));
        assert_eq!(fc.color_index_1_to_56, idx);
        assert_eq!(fc.ooxml_indexed, idx + 7);
        assert_eq!(indexed_palette_argb(fc.ooxml_indexed), fc.argb);
        assert_eq!(argb_to_rgb_hex(fc.argb).len(), 7);
        assert_eq!(argb_to_argb_hex(fc.argb).len(), 8);

        let en_tok = format!("Color{idx}");
        let ko_tok = format!("색{idx}");
        let ja_tok = format!("色{idx}");
        assert_eq!(parse_color_bracket_token(&en_tok), Some(fc));
        assert_eq!(parse_color_bracket_token(&ko_tok).unwrap().argb, fc.argb);
        assert_eq!(parse_color_bracket_token(&ja_tok).unwrap().argb, fc.argb);
        assert_eq!(
            nearest_color_1_to_56(fc.argb).argb,
            fc.argb,
            "nearest palette lookup for Color{idx}"
        );

        let next = if idx == 56 { 1 } else { idx + 1 };
        let code = format!("[Color{idx}]#,##0.00;[Color{next}](#,##0.00);\"zero\";[Color{idx}]@");
        let pos = format_cell_value(
            &CellValue::Number(1234.5),
            Some(&code),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(pos.text, "1,234.50");
        assert_eq!(pos.color, Some(fc.argb));

        let neg = format_cell_value(
            &CellValue::Number(-42.5),
            Some(&code),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(neg.text, "(42.50)");
        assert_eq!(neg.color, Some(color_from_1_to_56(next).unwrap().argb));

        let zero = format_cell_value(
            &CellValue::Number(0.0),
            Some(&code),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(zero.text, "zero");

        let txt = format_cell_value(
            &CellValue::Text("ok".to_owned()),
            Some(&code),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(txt.text, "ok");
        assert_eq!(txt.color, Some(fc.argb));
    }
    assert!(color_from_1_to_56(0).is_none());
    assert!(color_from_1_to_56(57).is_none());
}

#[test]
fn ecma376_decimal_half_away_rounding_and_numeric_patterns() {
    let cases = [
        (0.0, "0", "0"),
        (0.5, "0", "1"),
        (-0.5, "0", "-1"),
        (2.5, "0", "3"),
        (-2.5, "0", "-3"),
        (1.235, "0.00", "1.24"),
        (-1.235, "0.00", "-1.24"),
        (1234567.891, "#,##0.00", "1,234,567.89"),
        (0.1234, "0.0%", "12.3%"),
        (1500000.0, "0.0,,\"M\"", "1.5M"),
        (42.0, "00000", "00042"),
        (0.0, "0.00E+00", "0.00E+00"),
        (12345.0, "0.00E+00", "1.23E+04"),
        (0.000456, "0.00E+00", "4.56E-04"),
        (1234567.0, "##0.0E+0", "1.2E+6"),
    ];
    for (val, fmt, expected) in cases {
        let got = format_cell_value(
            &CellValue::Number(val),
            Some(fmt),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(got.text, expected, "val={val} fmt={fmt}");
        assert_eq!(got.align_hint, HAlign::Right);
    }

    // Precision sweep: decimal places 0..=4 half-away-from-zero
    for places in 0usize..=4 {
        let fmt = if places == 0 {
            "0".to_owned()
        } else {
            format!("0.{}", "0".repeat(places))
        };
        let step = 10_f64.powi(-(places as i32));
        for k in -10..=10 {
            let v = (k as f64 + if k >= 0 { 0.5 } else { -0.5 }) * step;
            let got = format_cell_value(
                &CellValue::Number(v),
                Some(&fmt),
                GridLocaleId::EnUs,
                DateSystem::Excel1900,
            );
            assert!(!got.text.is_empty());
            assert_eq!(got.align_hint, HAlign::Right);
        }
    }
}

#[test]
fn conditional_section_predicates_and_accounting_star_fill() {
    let cond_fmt = "[>=1000000][Blue]0.0,,\"M\";[>=1000][Green]0.0,\"K\";[Red]0";
    let cond_cases = [
        (2_500_000.0, "2.5M", Some(0xFF00_00FF)),
        (45_000.0, "45.0K", Some(0xFF00_FF00)),
        (250.0, "250", Some(0xFFFF_0000)),
        (-12.0, "-12", Some(0xFFFF_0000)),
    ];
    for (val, exp_txt, exp_color) in cond_cases {
        let got = format_cell_value(
            &CellValue::Number(val),
            Some(cond_fmt),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(got.text, exp_txt);
        assert_eq!(got.color, exp_color);
    }

    let acct_fmt = "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)";
    for width in [14usize, 19, 24, 30] {
        for val in [1234.56, -3294.0, 0.0] {
            let fc = format_cell_value_with_width(
                &CellValue::Number(val),
                Some(acct_fmt),
                GridLocaleId::EnUs,
                DateSystem::Excel1900,
                Some(width),
            );
            assert_eq!(
                fc.text.chars().count(),
                width,
                "accounting star fill width mismatch for val={val} width={width}: '{}'",
                fc.text
            );
            assert!(fc.text.starts_with(" $"));
        }
    }
}

#[test]
fn all_iso_4217_currencies_accounting_and_decimal_adjust() {
    assert!(!ISO_4217_CURRENCIES.is_empty());
    for spec in ISO_4217_CURRENCIES {
        let c_fmt =
            build_currency_format_code(spec.iso_code, None, NegativeDisplayStyle::RedParentheses);
        let desc = inspect_num_fmt(&c_fmt, GridLocaleId::EnUs);
        assert_eq!(desc.decimal_places, spec.minor_digits as usize);
        assert!(desc.use_grouping);
        assert!(desc.has_negative_red);
        assert!(desc.has_negative_parens);

        let pos = format_cell_value(
            &CellValue::Number(12345.678),
            Some(&c_fmt),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert!(
            pos.text.contains(spec.symbol),
            "missing symbol for {}",
            spec.iso_code
        );
        assert_eq!(pos.color, None);

        let neg = format_cell_value(
            &CellValue::Number(-12345.678),
            Some(&c_fmt),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert!(neg.text.contains('(') && neg.text.contains(')'));
        assert_eq!(neg.color, Some(0xFFFF_0000));

        let a_fmt = build_accounting_format_code(spec.iso_code, None);
        let a_pos = format_cell_value(
            &CellValue::Number(987.65),
            Some(&a_fmt),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert!(a_pos.text.contains(spec.symbol));
    }

    // Decimal place adjustment & error passthrough
    let inc = adjust_format_decimal_places(Some("#,##0.00"), None, 1, GridLocaleId::EnUs);
    assert_eq!(inspect_num_fmt(&inc, GridLocaleId::EnUs).decimal_places, 3);
    let dec = adjust_format_decimal_places(Some("#,##0.00"), None, -2, GridLocaleId::EnUs);
    assert_eq!(inspect_num_fmt(&dec, GridLocaleId::EnUs).decimal_places, 0);

    let err = format_cell_value(
        &CellValue::Error(CalcError::DivZero),
        Some("#,##0.00"),
        GridLocaleId::EnUs,
        DateSystem::Excel1900,
    );
    assert_eq!(err.text, "#DIV/0!");
}
