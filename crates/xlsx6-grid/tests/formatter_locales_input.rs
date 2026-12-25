#![forbid(unsafe_code)]

use xlsx6_grid::{
    format_cell_value, lookup_builtin_num_fmt_code_localized, lookup_windows_lcid,
    parse_formatted_input, CalcError, CellValue, DateSystem, GridLocaleId, ParsedInputKind,
    WINDOWS_LCID_CATALOG,
};

const ALL_GRID_LOCALES: [GridLocaleId; 15] = [
    GridLocaleId::EnUs,
    GridLocaleId::EnGb,
    GridLocaleId::EnAu,
    GridLocaleId::EnCa,
    GridLocaleId::KoKr,
    GridLocaleId::JaJp,
    GridLocaleId::DeDe,
    GridLocaleId::DeAt,
    GridLocaleId::DeCh,
    GridLocaleId::FrFr,
    GridLocaleId::FrCa,
    GridLocaleId::FrCh,
    GridLocaleId::EsEs,
    GridLocaleId::EsMx,
    GridLocaleId::EsAr,
];

#[test]
fn all_15_locale_profiles_builtins_and_number_roundtrips() {
    let builtin_ids = [
        0u16, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 18, 20, 22, 37, 41, 44, 45, 46,
        47, 48, 49,
    ];
    let sample_vals = [
        0.0,
        1.0,
        -1.0,
        12.5,
        -987.654,
        1234.567,
        1_234_567.89,
        0.005,
        -0.125,
        999_999_999.125,
    ];

    for loc in ALL_GRID_LOCALES {
        let bt = format_cell_value(&CellValue::Bool(true), None, loc, DateSystem::Excel1900);
        let bf = format_cell_value(&CellValue::Bool(false), None, loc, DateSystem::Excel1900);
        assert!(!bt.text.is_empty() && !bf.text.is_empty() && bt.text != bf.text);

        for bid in builtin_ids {
            let code = lookup_builtin_num_fmt_code_localized(bid, loc)
                .unwrap_or_else(|| panic!("missing builtin {bid} for {loc:?}"));
            let out = format_cell_value(
                &CellValue::Number(1234.56),
                Some(code),
                loc,
                DateSystem::Excel1900,
            );
            assert!(
                !out.text.is_empty(),
                "empty output for builtin {bid} in {loc:?}"
            );
        }

        for &val in &sample_vals {
            let fc = format_cell_value(
                &CellValue::Number(val),
                Some("#,##0.000"),
                loc,
                DateSystem::Excel1900,
            );
            let parsed = parse_formatted_input(&fc.text, loc, DateSystem::Excel1900);
            match parsed.value {
                CellValue::Number(n) => assert!(
                    (n - val).abs() < 1e-6,
                    "roundtrip mismatch in {loc:?}: {val} -> '{}' -> {n}",
                    fc.text
                ),
                other => panic!(
                    "expected Number for '{}' in {loc:?}, got {other:?}",
                    fc.text
                ),
            }
        }
    }

    // Locale-specific formatting verification
    assert_eq!(
        format_cell_value(
            &CellValue::Number(1234567.89),
            Some("#,##0.00"),
            GridLocaleId::EnUs,
            DateSystem::Excel1900
        )
        .text,
        "1,234,567.89"
    );
    assert_eq!(
        format_cell_value(
            &CellValue::Number(1234567.89),
            Some("#,##0.00"),
            GridLocaleId::DeDe,
            DateSystem::Excel1900
        )
        .text,
        "1.234.567,89"
    );
}

#[test]
fn windows_lcid_catalog_complete_lookup_and_bcp47_mapping() {
    assert!(!WINDOWS_LCID_CATALOG.is_empty());
    for entry in WINDOWS_LCID_CATALOG {
        let looked = lookup_windows_lcid(entry.lcid)
            .unwrap_or_else(|| panic!("LCID 0x{:04X} not found", entry.lcid));
        assert_eq!(looked, entry);
        assert_eq!(
            GridLocaleId::from_lcid(entry.lcid),
            Some(entry.grid_locale),
            "from_lcid mismatch for 0x{:04X}",
            entry.lcid
        );
    }

    let bcp47_cases = [
        ("en-US", GridLocaleId::EnUs),
        ("en-GB", GridLocaleId::EnGb),
        ("ko-KR", GridLocaleId::KoKr),
        ("ja-JP", GridLocaleId::JaJp),
        ("de-DE", GridLocaleId::DeDe),
        ("fr-FR", GridLocaleId::FrFr),
        ("es-ES", GridLocaleId::EsEs),
    ];
    for (tag, expected) in bcp47_cases {
        assert_eq!(GridLocaleId::from_bcp47(tag), Some(expected));
    }
}

#[test]
fn parse_formatted_user_input_covers_blank_bool_error_percent_currency_date_and_text() {
    let cases = [
        (
            "",
            GridLocaleId::EnUs,
            ParsedInputKind::Blank,
            CellValue::Blank,
        ),
        (
            "TRUE",
            GridLocaleId::EnUs,
            ParsedInputKind::Boolean,
            CellValue::Bool(true),
        ),
        (
            "false",
            GridLocaleId::EnUs,
            ParsedInputKind::Boolean,
            CellValue::Bool(false),
        ),
        (
            "#DIV/0!",
            GridLocaleId::EnUs,
            ParsedInputKind::Error,
            CellValue::Error(CalcError::DivZero),
        ),
        (
            "#N/A",
            GridLocaleId::EnUs,
            ParsedInputKind::Error,
            CellValue::Error(CalcError::NotAvailable),
        ),
        (
            "42.5%",
            GridLocaleId::EnUs,
            ParsedInputKind::Percentage,
            CellValue::Number(0.425),
        ),
        (
            "$1,234.50",
            GridLocaleId::EnUs,
            ParsedInputKind::Currency,
            CellValue::Number(1234.50),
        ),
        (
            "($500.25)",
            GridLocaleId::EnUs,
            ParsedInputKind::Currency,
            CellValue::Number(-500.25),
        ),
        (
            "1.234,56",
            GridLocaleId::DeDe,
            ParsedInputKind::GroupedNumber,
            CellValue::Number(1234.56),
        ),
        (
            "1.5e3",
            GridLocaleId::EnUs,
            ParsedInputKind::Scientific,
            CellValue::Number(1500.0),
        ),
        (
            "2024-03-15",
            GridLocaleId::EnUs,
            ParsedInputKind::Date,
            CellValue::Number(45366.0),
        ),
        (
            "12:30:00",
            GridLocaleId::EnUs,
            ParsedInputKind::Time,
            CellValue::Number(12.5 / 24.0),
        ),
        (
            "hello world",
            GridLocaleId::EnUs,
            ParsedInputKind::PlainText,
            CellValue::Text("hello world".to_owned()),
        ),
    ];

    for (raw, loc, exp_kind, exp_val) in cases {
        let p = parse_formatted_input(raw, loc, DateSystem::Excel1900);
        assert_eq!(p.kind, exp_kind, "kind mismatch for '{raw}' in {loc:?}");
        match (&p.value, &exp_val) {
            (CellValue::Number(a), CellValue::Number(b)) => {
                assert!(
                    (a - b).abs() < 1e-9,
                    "value mismatch for '{raw}': {a} != {b}"
                )
            }
            (a, b) => assert_eq!(a, b, "value mismatch for '{raw}'"),
        }
    }
}
