#![forbid(unsafe_code)]

use xlsx6_grid::{
    apply_auto_filter_to_sheet, compute_auto_filter_row_order, displace_auto_filter,
    excel_wildcard_match_case_insensitive, sort_sheet_rows_in_place, ymd_to_serial_with_system,
    AutoFilterSpec, CellAddr, CellRect, CellValue, CustomFilterClause, CustomFilterOp,
    CustomFiltersSpec, DateSystem, DiscreteFilters, DynamicFilterSpec, DynamicFilterType,
    FilterColumnPredicate, FilterColumnSpec, GridRectAction, SortConditionSpec, SortStateSpec,
    SparseSheet, StoredCell, StyleId, StyleRegistry, Top10FilterSpec,
};

fn put_cell(sheet: &mut SparseSheet, row: u32, col: u16, value: CellValue) {
    sheet.set_cell(
        CellAddr::new(row, col).unwrap(),
        StoredCell {
            raw_formula: None,
            value,
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
}

#[test]
fn excel_wildcard_matching_star_question_tilde_and_case_insensitivity() {
    let cases = [
        ("*berg", "Heidelberg", true),
        ("*berg", "Berlin", false),
        ("eng*", "Engineering", true),
        ("*e*", "Germany", true),
        ("*E*", "sweden", true),
        ("*e*", "Spain", false),
        ("a*b*c", "alpha_beta_charlie_c", true),
        ("???", "abc", true),
        ("???", "abcd", false),
        ("a~*b", "a*b", true),
        ("a~*b", "axxxb", false),
        ("a~?b", "a?b", true),
        ("a~?b", "axb", false),
        ("a~~b", "a~b", true),
    ];
    for (pat, text, expected) in cases {
        assert_eq!(
            excel_wildcard_match_case_insensitive(pat, text),
            expected,
            "wildcard pat='{pat}' text='{text}'"
        );
    }
}

#[test]
fn autofilter_dynamic_all_12_months_and_4_quarters_visibility() {
    let ds = DateSystem::Excel1900;
    let reg = StyleRegistry::default();
    let today = ymd_to_serial_with_system(2026, 5, 20, ds).unwrap() as i64;

    let months = [
        (DynamicFilterType::M1, "M1", 1i32),
        (DynamicFilterType::M2, "M2", 2),
        (DynamicFilterType::M3, "M3", 3),
        (DynamicFilterType::M4, "M4", 4),
        (DynamicFilterType::M5, "M5", 5),
        (DynamicFilterType::M6, "M6", 6),
        (DynamicFilterType::M7, "M7", 7),
        (DynamicFilterType::M8, "M8", 8),
        (DynamicFilterType::M9, "M9", 9),
        (DynamicFilterType::M10, "M10", 10),
        (DynamicFilterType::M11, "M11", 11),
        (DynamicFilterType::M12, "M12", 12),
    ];

    for (kind, tag, month) in months {
        assert_eq!(kind.as_ooxml_str(), tag);
        assert_eq!(DynamicFilterType::from_ooxml_str(tag), Some(kind));

        let hit_s = ymd_to_serial_with_system(2023, month, 10, ds).unwrap();
        let miss_m = if month == 12 { 1 } else { month + 1 };
        let miss_s = ymd_to_serial_with_system(2023, miss_m, 10, ds).unwrap();

        let mut sheet = SparseSheet::new("Dates");
        put_cell(&mut sheet, 1, 1, CellValue::Text("Date".to_owned()));
        put_cell(&mut sheet, 2, 1, CellValue::Number(hit_s));
        put_cell(&mut sheet, 3, 1, CellValue::Number(miss_s));

        let mut af = AutoFilterSpec::new(CellRect::from_a1_range("A1:A3").unwrap());
        af.columns.push(FilterColumnSpec::new(
            0,
            FilterColumnPredicate::Dynamic(DynamicFilterSpec {
                kind,
                val: None,
                max_val: None,
            }),
        ));
        sheet.auto_filter = Some(af);
        apply_auto_filter_to_sheet(&mut sheet, &reg, ds, today);
        assert!(
            !sheet.is_row_filter_hidden(2),
            "{tag} should keep row 2 visible"
        );
        assert!(sheet.is_row_filter_hidden(3), "{tag} should hide row 3");
    }

    let quarters = [
        (DynamicFilterType::Q1, "Q1", 2i32, 5i32),
        (DynamicFilterType::Q2, "Q2", 5, 8),
        (DynamicFilterType::Q3, "Q3", 8, 11),
        (DynamicFilterType::Q4, "Q4", 11, 2),
    ];
    for (kind, tag, hit_m, miss_m) in quarters {
        assert_eq!(kind.as_ooxml_str(), tag);
        assert_eq!(DynamicFilterType::from_ooxml_str(tag), Some(kind));

        let mut sheet = SparseSheet::new("Q");
        put_cell(&mut sheet, 1, 1, CellValue::Text("Date".to_owned()));
        put_cell(
            &mut sheet,
            2,
            1,
            CellValue::Number(ymd_to_serial_with_system(2024, hit_m, 15, ds).unwrap()),
        );
        put_cell(
            &mut sheet,
            3,
            1,
            CellValue::Number(ymd_to_serial_with_system(2024, miss_m, 15, ds).unwrap()),
        );
        let mut af = AutoFilterSpec::new(CellRect::from_a1_range("A1:A3").unwrap());
        af.columns.push(FilterColumnSpec::new(
            0,
            FilterColumnPredicate::Dynamic(DynamicFilterSpec {
                kind,
                val: None,
                max_val: None,
            }),
        ));
        sheet.auto_filter = Some(af);
        apply_auto_filter_to_sheet(&mut sheet, &reg, ds, today);
        assert!(!sheet.is_row_filter_hidden(2), "{tag} should keep row 2");
        assert!(sheet.is_row_filter_hidden(3), "{tag} should hide row 3");
    }
}

#[test]
fn autofilter_top10_custom_discrete_sort_and_displacement() {
    let reg = StyleRegistry::default();
    let ds = DateSystem::Excel1900;

    // Top/Bottom items & percent sweep
    for &(top, percent, val, expected_visible) in &[
        (true, false, 1.0, 1usize),
        (true, false, 3.0, 3),
        (false, false, 2.0, 2),
        (true, true, 20.0, 2),
        (false, true, 30.0, 3),
    ] {
        let mut sheet = SparseSheet::new("Top10");
        put_cell(&mut sheet, 1, 1, CellValue::Text("Val".to_owned()));
        for r in 2..=11u32 {
            put_cell(&mut sheet, r, 1, CellValue::Number(((r - 1) * 10) as f64));
        }
        let mut af = AutoFilterSpec::new(CellRect::from_a1_range("A1:A11").unwrap());
        af.columns.push(FilterColumnSpec::new(
            0,
            FilterColumnPredicate::Top10(Top10FilterSpec {
                top,
                percent,
                val,
                filter_val: None,
            }),
        ));
        sheet.auto_filter = Some(af);
        apply_auto_filter_to_sheet(&mut sheet, &reg, ds, 46159);
        let visible = (2..=11u32)
            .filter(|&r| !sheet.is_row_filter_hidden(r))
            .count();
        assert_eq!(visible, expected_visible);
    }

    // Custom compound AND filter (> 20 AND <= 40) + Discrete filter + Multi-key sort
    let mut sheet = SparseSheet::new("SortFilter");
    put_cell(&mut sheet, 1, 1, CellValue::Text("Group".to_owned()));
    put_cell(&mut sheet, 1, 2, CellValue::Text("Score".to_owned()));
    let rows = [
        ("B", 30.0),
        ("A", 50.0),
        ("A", 20.0),
        ("B", 40.0),
        ("A", 30.0),
    ];
    for (i, &(grp, score)) in rows.iter().enumerate() {
        let r = (i + 2) as u32;
        put_cell(&mut sheet, r, 1, CellValue::Text(grp.to_owned()));
        put_cell(&mut sheet, r, 2, CellValue::Number(score));
    }
    let mut af = AutoFilterSpec::new(CellRect::from_a1_range("A1:B6").unwrap());
    af.columns.push(FilterColumnSpec::new(
        0,
        FilterColumnPredicate::Values(DiscreteFilters {
            values: vec!["A".to_owned()],
            blank: false,
            date_groups: Vec::new(),
        }),
    ));
    af.columns.push(FilterColumnSpec::new(
        1,
        FilterColumnPredicate::Custom(CustomFiltersSpec {
            and_join: true,
            clauses: vec![
                CustomFilterClause {
                    operator: CustomFilterOp::GreaterThan,
                    val: "20".to_owned(),
                },
                CustomFilterClause {
                    operator: CustomFilterOp::LessThanOrEqual,
                    val: "40".to_owned(),
                },
            ],
        }),
    ));
    sheet.auto_filter = Some(af.clone());
    apply_auto_filter_to_sheet(&mut sheet, &reg, ds, 46159);
    // Only row 6 ("A", 30) matches both predicates
    let vis: Vec<u32> = (2..=6)
        .filter(|&r| !sheet.is_row_filter_hidden(r))
        .collect();
    assert_eq!(vis, vec![6]);

    // Multi-key sort: Group ASC, Score DESC
    let sort_state = SortStateSpec {
        range: CellRect::from_a1_range("A2:B6").unwrap(),
        case_sensitive: false,
        column_sort: false,
        conditions: vec![
            SortConditionSpec::by_value(CellRect::from_a1_range("A2:A6").unwrap(), false),
            SortConditionSpec::by_value(CellRect::from_a1_range("B2:B6").unwrap(), true),
        ],
    };
    let order = compute_auto_filter_row_order(&sheet, &sort_state, &reg);
    assert_eq!(order, vec![3, 6, 4, 5, 2]);
    sort_sheet_rows_in_place(&mut sheet, &sort_state, &reg);
    assert_eq!(
        sheet.get_value(CellAddr::new(2, 1).unwrap()),
        CellValue::Text("A".to_owned())
    );
    assert_eq!(
        sheet.get_value(CellAddr::new(2, 2).unwrap()),
        CellValue::Number(50.0)
    );

    // Structural displacement of AutoFilter range
    let displaced = displace_auto_filter(
        &af,
        GridRectAction::InsertRows {
            at_row: 3,
            count: 4,
        },
    )
    .unwrap();
    assert_eq!(displaced.range.to_a1_range(), "A1:B10");
}

#[test]
fn bitboard_hidden_stripe_boundaries_manual_and_filter_independence() {
    let boundary_rows = [
        1u32, 2, 63, 64, 65, 127, 128, 129, 255, 256, 512, 1024, 4096,
    ];
    for row in boundary_rows {
        let mut sheet = SparseSheet::new("Bitboard");
        let stripe = (row - 1) / 64;
        let bit = (row - 1) % 64;
        assert_eq!(sheet.hidden_stripe_masks(stripe), (0, 0));

        sheet.set_row_manual_hidden(row, true);
        assert!(sheet.is_row_manual_hidden(row) && sheet.is_row_hidden(row));
        assert!(!sheet.is_row_filter_hidden(row));
        assert_eq!(sheet.hidden_stripe_masks(stripe), (0, 1u64 << bit));

        sheet.set_row_filter_hidden(row, true);
        assert!(sheet.is_row_filter_hidden(row));
        assert_eq!(
            sheet.hidden_stripe_masks(stripe),
            (1u64 << bit, 1u64 << bit)
        );

        sheet.clear_filter_hidden_rows();
        assert!(!sheet.is_row_filter_hidden(row));
        assert!(sheet.is_row_manual_hidden(row) && sheet.is_row_hidden(row));

        sheet.set_row_manual_hidden(row, false);
        assert!(!sheet.is_row_hidden(row));
        assert_eq!(sheet.hidden_stripe_masks(stripe), (0, 0));
    }
}
