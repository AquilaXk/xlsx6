#![forbid(unsafe_code)]

use xlsx6_edit::WorkbookEngine;
use xlsx6_grid::{
    AutoFilterSpec, CellRect, CellValue, ColorSpec, CustomFilterClause, CustomFilterOp,
    CustomFiltersSpec, DiscreteFilters, DxfSpec, FilterColumnPredicate, FilterColumnSpec,
    SortConditionSpec, SortStateSpec, Style,
};

#[test]
fn cleanroom_four_sheet_filters_visibility_sort_and_roundtrip_oracle() {
    let mut wb = WorkbookEngine::new("Sheet1");
    wb.add_sheet("Sheet2");
    wb.add_sheet("Sheet3");
    wb.add_sheet("Sheet4");

    for s in ["Sheet1", "Sheet2", "Sheet4"] {
        wb.set(s, "A1", "Region").unwrap();
        wb.set(s, "B1", "Amount").unwrap();
        for r in 2..=15u32 {
            let reg = if r % 2 == 0 { "APAC" } else { "EMEA" };
            wb.set(s, format!("A{}", r).as_str(), reg).unwrap();
            wb.set(s, format!("B{}", r).as_str(), (r as f64) * 100.0)
                .unwrap();
        }
    }
    let mut af1 = AutoFilterSpec::new(CellRect::from_a1_range("A1:B15").unwrap());
    af1.columns.push(FilterColumnSpec::new(
        0,
        FilterColumnPredicate::Values(DiscreteFilters {
            blank: false,
            values: vec!["APAC".to_owned()],
            date_groups: Vec::new(),
        }),
    ));
    wb.set_auto_filter("Sheet1", af1).unwrap();

    let mut af2 = AutoFilterSpec::new(CellRect::from_a1_range("A1:B15").unwrap());
    af2.columns.push(FilterColumnSpec::new(
        1,
        FilterColumnPredicate::Custom(CustomFiltersSpec {
            and_join: true,
            clauses: vec![CustomFilterClause::new(CustomFilterOp::GreaterThan, "800")],
        }),
    ));
    wb.set_auto_filter("Sheet2", af2).unwrap();

    let mut af4 = AutoFilterSpec::new(CellRect::from_a1_range("A1:B15").unwrap());
    af4.columns.push(FilterColumnSpec::new(
        1,
        FilterColumnPredicate::Custom(CustomFiltersSpec {
            and_join: true,
            clauses: vec![
                CustomFilterClause::new(CustomFilterOp::GreaterThanOrEqual, "400"),
                CustomFilterClause::new(CustomFilterOp::LessThanOrEqual, "1000"),
            ],
        }),
    ));
    wb.set_auto_filter("Sheet4", af4).unwrap();

    let green = Style::new().fill("#D1E7DD");
    let dxf_green = wb.register_dxf(DxfSpec::new().with_fill_bg(ColorSpec::Argb(0xFFD1_E7DD)));
    wb.set("Sheet3", "A1", "RowKey").unwrap();
    for r in 2..=9u32 {
        let a = format!("A{}", r);
        if r <= 5 {
            wb.sheet_mut("Sheet3")
                .unwrap()
                .put_styled(a.as_str(), format!("G{}", r), &green)
                .unwrap();
        } else {
            wb.sheet_mut("Sheet3")
                .unwrap()
                .put(a.as_str(), format!("P{}", r))
                .unwrap();
        }
    }
    let ss3 = SortStateSpec {
        range: CellRect::from_a1_range("A2:A9").unwrap(),
        case_sensitive: false,
        column_sort: false,
        conditions: vec![SortConditionSpec::by_cell_color(
            CellRect::from_a1_range("A2:A9").unwrap(),
            dxf_green,
            false,
        )],
    };
    let mut af3 = AutoFilterSpec::new(CellRect::from_a1_range("A1:A9").unwrap());
    af3.sort_state = Some(ss3);
    wb.set_auto_filter("Sheet3", af3).unwrap();

    let raw = wb.to_xlsx_bytes();
    let mut wb_loaded = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    for pass in 0..2 {
        if pass == 1 {
            let exported = wb_loaded.to_xlsx_bytes();
            wb_loaded = WorkbookEngine::from_xlsx_bytes(&exported).unwrap();
        }
        for s in ["Sheet1", "Sheet2", "Sheet4"] {
            let saved_hidden: Vec<bool> = (2..=15)
                .map(|r| wb_loaded.is_row_hidden(s, r).unwrap())
                .collect();
            assert!(saved_hidden.iter().any(|&h| h) && saved_hidden.iter().any(|&h| !h));
            wb_loaded.apply_auto_filter(s).unwrap();
            let recomputed: Vec<bool> = (2..=15)
                .map(|r| wb_loaded.is_row_hidden(s, r).unwrap())
                .collect();
            assert_eq!(recomputed, saved_hidden);
        }
        let ss = wb_loaded
            .auto_filter("Sheet3")
            .unwrap()
            .cloned()
            .unwrap()
            .sort_state
            .unwrap();
        let before: Vec<CellValue> = (2..=9)
            .map(|r| wb_loaded.get("Sheet3", format!("A{}", r).as_str()).unwrap())
            .collect();
        wb_loaded.sort_range_in_sheet("Sheet3", &ss).unwrap();
        let after: Vec<CellValue> = (2..=9)
            .map(|r| wb_loaded.get("Sheet3", format!("A{}", r).as_str()).unwrap())
            .collect();
        assert_eq!(after, before);
    }
}

#[test]
fn subtotal_and_aggregate_distinguish_filter_hidden_vs_manual_hidden_across_64_row_stripes() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "A1", "Category").unwrap();
    wb.set("Ledger", "B1", "Amount").unwrap();

    // Populate 140 data rows spanning 3 distinct 64-row bitboard stripes (rows 2..=141)!
    for i in 1..=140u32 {
        let row = i + 1;
        let cat = if i % 2 == 0 { "KEEP" } else { "DROP" };
        wb.set("Ledger", format!("A{}", row).as_str(), cat).unwrap();
        wb.set("Ledger", format!("B{}", row).as_str(), 10.0)
            .unwrap();
    }

    // SUBTOTAL(9, ...) excludes filter-hidden rows, INCLUDES manual-hidden rows!
    // SUBTOTAL(109, ...) excludes BOTH filter-hidden AND manual-hidden rows!
    // AGGREGATE(9, 4, ...) ignores nothing (except filter-hidden? Wait: option 4 ignores nothing -> includes all; option 5 ignores hidden rows!)
    wb.set("Ledger", "D1", "=SUBTOTAL(9, B2:B141)").unwrap();
    wb.set("Ledger", "D2", "=SUBTOTAL(109, B2:B141)").unwrap();
    wb.set("Ledger", "D3", "=AGGREGATE(9, 5, B2:B141)").unwrap();

    assert_eq!(wb.get("Ledger", "D1").unwrap(), CellValue::Number(1400.0));
    assert_eq!(wb.get("Ledger", "D2").unwrap(), CellValue::Number(1400.0));
    assert_eq!(wb.get("Ledger", "D3").unwrap(), CellValue::Number(1400.0));

    // Manually hide 3 "KEEP" rows across stripes 0, 1, 2: rows 3 (i=2), 71 (i=70), 135 (i=134)
    for r in [3u32, 71, 135] {
        wb.set_row_hidden("Ledger", r, true).unwrap();
    }
    assert_eq!(wb.get("Ledger", "D1").unwrap(), CellValue::Number(1400.0));
    assert_eq!(wb.get("Ledger", "D2").unwrap(), CellValue::Number(1370.0));
    assert_eq!(wb.get("Ledger", "D3").unwrap(), CellValue::Number(1370.0));

    // Apply AutoFilter keeping only "KEEP" (70 rows, of which 3 are ALSO manually hidden!)
    let mut af = AutoFilterSpec::new(CellRect::from_a1_range("A1:B141").unwrap());
    af.columns.push(FilterColumnSpec::new(
        0,
        FilterColumnPredicate::Values(DiscreteFilters {
            blank: false,
            values: vec!["KEEP".to_owned()],
            date_groups: Vec::new(),
        }),
    ));
    wb.set_auto_filter("Ledger", af).unwrap();

    // Filter hides all 70 "DROP" rows:
    // SUBTOTAL(9) sees all 70 "KEEP" rows (700.0), including the 3 manually-hidden "KEEP" rows!
    // SUBTOTAL(109) and AGGREGATE(9, 5) exclude BOTH the 70 filter-hidden rows AND the 3 manual-hidden rows -> 67 rows (670.0)!
    assert_eq!(wb.get("Ledger", "D1").unwrap(), CellValue::Number(700.0));
    assert_eq!(wb.get("Ledger", "D2").unwrap(), CellValue::Number(670.0));
    assert_eq!(wb.get("Ledger", "D3").unwrap(), CellValue::Number(670.0));

    // Clearing AutoFilter restores the 70 "DROP" rows while preserving the 3 manually-hidden rows!
    wb.clear_auto_filter("Ledger").unwrap();
    assert_eq!(wb.get("Ledger", "D1").unwrap(), CellValue::Number(1400.0));
    assert_eq!(wb.get("Ledger", "D2").unwrap(), CellValue::Number(1370.0));

    // Color sort + blank-last value sort check
    let mut wb_sort = WorkbookEngine::new("ColorSort");
    let yellow = Style::new().fill("#FFFF00");
    let dxf_yellow =
        wb_sort.register_dxf(DxfSpec::new().with_fill_bg(ColorSpec::Argb(0xFFFF_FF00)));
    wb_sort.set("ColorSort", "A1", "Item").unwrap();
    wb_sort.set("ColorSort", "B1", "Score").unwrap();
    {
        let mut sh = wb_sort.sheet_mut("ColorSort").unwrap();
        sh.put("A2", "PlainHigh").unwrap().put("B2", 90).unwrap();
        sh.put_styled("A3", "YellowLow", &yellow)
            .unwrap()
            .put("B3", 10)
            .unwrap();
        sh.put("A4", "BlankScore").unwrap();
        sh.put_styled("A5", "YellowMid", &yellow)
            .unwrap()
            .put("B5", 50)
            .unwrap();
    }
    let ss = SortStateSpec {
        range: CellRect::from_a1_range("A2:B5").unwrap(),
        case_sensitive: false,
        column_sort: false,
        conditions: vec![
            SortConditionSpec::by_cell_color(
                CellRect::from_a1_range("A2:A5").unwrap(),
                dxf_yellow,
                false,
            ),
            SortConditionSpec::by_value(CellRect::from_a1_range("B2:B5").unwrap(), true),
        ],
    };
    wb_sort.sort_range_in_sheet("ColorSort", &ss).unwrap();
    // Yellow rows come first sorted by Score descending (YellowMid=50, YellowLow=10), then non-yellow non-blank (PlainHigh=90), then BlankScore ALWAYS last!
    assert_eq!(
        wb_sort.get("ColorSort", "A2").unwrap(),
        CellValue::Text("YellowMid".to_owned())
    );
    assert_eq!(
        wb_sort.get("ColorSort", "A3").unwrap(),
        CellValue::Text("YellowLow".to_owned())
    );
    assert_eq!(
        wb_sort.get("ColorSort", "A4").unwrap(),
        CellValue::Text("PlainHigh".to_owned())
    );
    assert_eq!(
        wb_sort.get("ColorSort", "A5").unwrap(),
        CellValue::Text("BlankScore".to_owned())
    );

    let _ = (CustomFiltersSpec {
        and_join: true,
        clauses: vec![CustomFilterClause::new(CustomFilterOp::GreaterThan, "0")],
    },);
}
