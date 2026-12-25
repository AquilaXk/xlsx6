#![forbid(unsafe_code)]

use xlsx6_grid::{
    all_builtin_pivot_styles, all_builtin_table_styles, lookup_builtin_table_or_pivot_style,
    resolve_table_cell_style, CellAddr, CellRect, ColorSpec, FillSpec, SheetId, Style, TableSpec,
    TableStyleCategory, TableStyleElementKind, TableStyleFlags, ThemePalette,
};

fn sample_table(with_totals: bool) -> TableSpec {
    TableSpec {
        id: 1,
        name: "SalesLedger".to_owned(),
        display_name: "SalesLedger".to_owned(),
        sheet_id: SheetId(0),
        rect: CellRect::from_a1_range("B2:F9").unwrap(),
        header_rows: 1,
        totals_rows: if with_totals { 1 } else { 0 },
        columns: vec![
            "Region".to_owned(),
            "Q1".to_owned(),
            "Q2".to_owned(),
            "Q3".to_owned(),
            "Total".to_owned(),
        ],
    }
}

#[test]
fn builtin_catalog_inventories_match_ecma376_counts_and_element_ooxml_roundtrip() {
    let tables = all_builtin_table_styles();
    let pivots = all_builtin_pivot_styles();
    assert_eq!(tables.len(), 60);
    assert_eq!(pivots.len(), 84);

    let all_kinds = [
        TableStyleElementKind::WholeTable,
        TableStyleElementKind::HeaderRow,
        TableStyleElementKind::TotalRow,
        TableStyleElementKind::FirstColumn,
        TableStyleElementKind::LastColumn,
        TableStyleElementKind::FirstRowStripe,
        TableStyleElementKind::SecondRowStripe,
        TableStyleElementKind::FirstColumnStripe,
        TableStyleElementKind::SecondColumnStripe,
        TableStyleElementKind::FirstHeaderCell,
        TableStyleElementKind::LastHeaderCell,
        TableStyleElementKind::FirstTotalCell,
        TableStyleElementKind::LastTotalCell,
        TableStyleElementKind::FirstSubtotalColumn,
        TableStyleElementKind::SecondSubtotalColumn,
        TableStyleElementKind::ThirdSubtotalColumn,
        TableStyleElementKind::FirstSubtotalRow,
        TableStyleElementKind::SecondSubtotalRow,
        TableStyleElementKind::ThirdSubtotalRow,
        TableStyleElementKind::BlankRow,
        TableStyleElementKind::PageFieldLabels,
        TableStyleElementKind::PageFieldValues,
    ];
    for kind in all_kinds {
        let tag = kind.ooxml_type_name();
        assert_eq!(TableStyleElementKind::from_ooxml_type_name(tag), Some(kind));
    }
    assert_eq!(
        TableStyleElementKind::from_ooxml_type_name("unknownElement"),
        None
    );
}

#[test]
fn all_60_builtin_table_styles_and_84_pivot_styles_cascade_and_metadata() {
    let tbl = sample_table(true);
    let base = Style::new().font("Liberation Sans", 11.0);
    let theme = ThemePalette::default();
    let flags = TableStyleFlags {
        show_first_column: true,
        show_last_column: true,
        show_row_stripes: true,
        show_column_stripes: true,
    };

    // All 60 TableStyle{Light1..21, Medium1..28, Dark1..11}
    let table_families = [
        ("TableStyleLight", 1u8..=21, TableStyleCategory::Light),
        ("TableStyleMedium", 1u8..=28, TableStyleCategory::Medium),
        ("TableStyleDark", 1u8..=11, TableStyleCategory::Dark),
    ];
    let mut table_count = 0usize;
    for (prefix, range, expected_cat) in table_families {
        for idx in range {
            let name = format!("{prefix}{idx}");
            let def = lookup_builtin_table_or_pivot_style(&name)
                .unwrap_or_else(|| panic!("missing built-in style {name}"));
            assert!(!def.is_pivot);
            assert_eq!(def.category, expected_cat);
            assert!(!def.elements.is_empty());

            // Resolve across header, first col, striped body, last col, and totals row
            for a1 in ["B2", "C2", "B3", "C3", "C4", "F5", "C9"] {
                let resolved = resolve_table_cell_style(
                    &base,
                    &tbl,
                    &name,
                    flags,
                    CellAddr::from_a1(a1).unwrap(),
                    &theme,
                );
                assert_eq!(resolved.font.name, "Liberation Sans");
            }
            table_count += 1;
        }
    }
    assert_eq!(table_count, 60);

    // All 84 PivotStyle{Light1..28, Medium1..28, Dark1..28}
    let pivot_families = [
        ("PivotStyleLight", 1u8..=28, TableStyleCategory::Light),
        ("PivotStyleMedium", 1u8..=28, TableStyleCategory::Medium),
        ("PivotStyleDark", 1u8..=28, TableStyleCategory::Dark),
    ];
    let mut pivot_count = 0usize;
    for (prefix, range, expected_cat) in pivot_families {
        for idx in range {
            let name = format!("{prefix}{idx}");
            let def = lookup_builtin_table_or_pivot_style(&name)
                .unwrap_or_else(|| panic!("missing built-in pivot style {name}"));
            assert!(def.is_pivot);
            assert_eq!(def.category, expected_cat);
            assert!(!def.elements.is_empty());
            assert!(def
                .elements
                .iter()
                .any(|e| e.kind == TableStyleElementKind::FirstSubtotalRow));
            pivot_count += 1;
        }
    }
    assert_eq!(pivot_count, 84);
}

#[test]
fn table_style_cascade_bounds_stripes_and_custom_theme_accent() {
    let tbl = sample_table(true);
    let base = Style::new().font("Liberation Sans", 11.0);
    let theme = ThemePalette::default();
    let flags = TableStyleFlags {
        show_first_column: true,
        show_last_column: true,
        show_row_stripes: true,
        show_column_stripes: false,
    };

    // Outside table rect returns base unchanged
    let outside = resolve_table_cell_style(
        &base,
        &tbl,
        "TableStyleMedium9",
        flags,
        CellAddr::from_a1("A1").unwrap(),
        &theme,
    );
    assert_eq!(outside, base);

    // Header row bold + solid fill, totals row bold
    let hdr = resolve_table_cell_style(
        &base,
        &tbl,
        "TableStyleMedium9",
        flags,
        CellAddr::from_a1("C2").unwrap(),
        &theme,
    );
    assert!(hdr.font.bold);
    assert!(matches!(hdr.fill, FillSpec::Solid(_)));

    let totals = resolve_table_cell_style(
        &base,
        &tbl,
        "TableStyleMedium9",
        flags,
        CellAddr::from_a1("C9").unwrap(),
        &theme,
    );
    assert!(totals.font.bold);

    // Custom theme palette accent1 propagates directly into TableStyleMedium2 header fill
    let mut custom_theme = ThemePalette::default();
    custom_theme.colors_argb[4] = 0xFF12_AB34;
    let themed_hdr = resolve_table_cell_style(
        &base,
        &tbl,
        "TableStyleMedium2",
        flags,
        CellAddr::from_a1("C2").unwrap(),
        &custom_theme,
    );
    assert_eq!(
        themed_hdr.fill,
        FillSpec::Solid(ColorSpec::Argb(0xFF12_AB34))
    );
}
