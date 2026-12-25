#![forbid(unsafe_code)]

use xlsx6_edit::WorkbookEngine;
use xlsx6_grid::{
    AboveAverageSpec, CellIsOperator, CfRule, CfRuleKind, CfTimePeriod, ColorSpec,
    ConditionalFormattingBlock, DxfSpec, FillSpec, Sqref, Top10Spec,
};

#[test]
fn cf_engine_all_cell_is_operators_and_ooxml_roundtrip() {
    // A1=20, A2=50, A3=51, A4=90; B1:B4=30; C1=42
    let cases: &[(CellIsOperator, &[&str], [bool; 4])] = &[
        (
            CellIsOperator::GreaterThan,
            &["50"],
            [false, false, true, true],
        ),
        (
            CellIsOperator::GreaterThanOrEqual,
            &["50"],
            [false, true, true, true],
        ),
        (
            CellIsOperator::LessThan,
            &["50"],
            [true, false, false, false],
        ),
        (
            CellIsOperator::LessThanOrEqual,
            &["50"],
            [true, true, false, false],
        ),
        (CellIsOperator::Equal, &["50"], [false, true, false, false]),
        (CellIsOperator::NotEqual, &["50"], [true, false, true, true]),
        (
            CellIsOperator::Between,
            &["30", "60"],
            [false, true, true, false],
        ),
        (
            CellIsOperator::Between,
            &["60", "30"],
            [false, true, true, false],
        ),
        (
            CellIsOperator::NotBetween,
            &["30", "60"],
            [true, false, false, true],
        ),
        (
            CellIsOperator::GreaterThan,
            &["B1"],
            [false, true, true, true],
        ),
        (
            CellIsOperator::GreaterThan,
            &["$C$1"],
            [false, true, true, true],
        ),
    ];

    for &(op, formulas, expected) in cases {
        let mut wb = WorkbookEngine::new("Data");
        wb.set("Data", "C1", 42).unwrap();
        for (idx, v) in [20, 50, 51, 90].iter().enumerate() {
            let r = idx + 1;
            wb.set("Data", format!("A{r}").as_str(), *v).unwrap();
            wb.set("Data", format!("B{r}").as_str(), 30).unwrap();
        }
        let dxf = wb.register_dxf(
            DxfSpec::new()
                .with_bold(true)
                .with_fill_bg(ColorSpec::Argb(0xFFC6_EFCE)),
        );
        let blk = ConditionalFormattingBlock::new(
            Sqref::from_sqref_str("A1:A4").unwrap(),
            vec![CfRule::new(
                1,
                CfRuleKind::CellIs {
                    operator: op,
                    formulas: formulas.iter().map(|s| (*s).to_owned()).collect(),
                },
                Some(dxf),
            )],
        );
        wb.add_conditional_formatting("Data", blk).unwrap();

        let bytes = wb.to_xlsx_bytes();
        let mut rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
        for (idx, &should_match) in expected.iter().enumerate() {
            let a1 = format!("A{}", idx + 1);
            let st = rt.get_extended_cell_style("Data", a1.as_str()).unwrap();
            assert_eq!(
                st.effective_style.font.bold, should_match,
                "CellIs({op:?}, {formulas:?}) at {a1}"
            );
            assert_eq!(
                st.effective_style.fill == FillSpec::Solid(ColorSpec::Argb(0xFFC6_EFCE)),
                should_match
            );
        }
    }
}

#[test]
fn cf_engine_all_10_time_periods_roundtrip() {
    // Reference clock: 2026-05-20 (Wednesday) = serial 46162
    let clock = 46162.0;
    let periods: &[(CfTimePeriod, f64, f64)] = &[
        (CfTimePeriod::Today, 46162.25, 46161.0),
        (CfTimePeriod::Yesterday, 46161.5, 46162.0),
        (CfTimePeriod::Tomorrow, 46163.0, 46162.0),
        (CfTimePeriod::Last7Days, 46158.0, 46140.0),
        (CfTimePeriod::ThisWeek, 46162.0, 46140.0),
        (CfTimePeriod::LastWeek, 46155.0, 46162.0),
        (CfTimePeriod::NextWeek, 46169.0, 46162.0),
        (CfTimePeriod::ThisMonth, 46150.0, 46120.0),
        (CfTimePeriod::LastMonth, 46125.0, 46162.0),
        (CfTimePeriod::NextMonth, 46185.0, 46162.0),
    ];

    for &(period, hit_serial, miss_serial) in periods {
        let mut wb = WorkbookEngine::new("Schedule");
        wb.set_clock_serial(Some(clock));
        wb.set("Schedule", "A1", hit_serial).unwrap();
        wb.set("Schedule", "A2", miss_serial).unwrap();
        let dxf = wb.register_dxf(DxfSpec::new().with_fill_bg(ColorSpec::Argb(0xFFFF_EB9C)));
        wb.add_conditional_formatting(
            "Schedule",
            ConditionalFormattingBlock::new(
                Sqref::from_sqref_str("A1:A2").unwrap(),
                vec![CfRule::new(
                    1,
                    CfRuleKind::TimePeriod {
                        period,
                        formula: None,
                    },
                    Some(dxf),
                )],
            ),
        )
        .unwrap();

        let bytes = wb.to_xlsx_bytes();
        let mut rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
        rt.set_clock_serial(Some(clock));
        let hit = rt.get_extended_cell_style("Schedule", "A1").unwrap();
        let miss = rt.get_extended_cell_style("Schedule", "A2").unwrap();
        assert!(
            !hit.matched_rule_priorities.is_empty(),
            "TimePeriod::{period:?} should match {hit_serial}"
        );
        assert!(
            miss.matched_rule_priorities.is_empty(),
            "TimePeriod::{period:?} should not match {miss_serial}"
        );
    }
}

#[test]
fn cf_engine_top10_ranking_and_above_below_average_stddev_matrix() {
    // 1. Top/Bottom N items & percent over [10, 20, ..., 100]
    let ranking_cases = [
        (1u32, false, false, 1usize),
        (3, false, false, 3),
        (1, false, true, 1),
        (3, false, true, 3),
        (20, true, false, 2),
        (40, true, false, 4),
        (20, true, true, 2),
        (60, true, true, 6),
        (100, true, false, 10),
    ];

    for (rank, percent, bottom, expected_count) in ranking_cases {
        let mut wb = WorkbookEngine::new("Scores");
        for i in 1..=10u32 {
            wb.set("Scores", format!("A{i}").as_str(), (i * 10) as f64)
                .unwrap();
        }
        let dxf = wb.register_dxf(DxfSpec::new().with_bold(true));
        wb.add_conditional_formatting(
            "Scores",
            ConditionalFormattingBlock::new(
                Sqref::from_sqref_str("A1:A10").unwrap(),
                vec![CfRule::new(
                    1,
                    CfRuleKind::Top10(Top10Spec {
                        rank,
                        percent,
                        bottom,
                    }),
                    Some(dxf),
                )],
            ),
        )
        .unwrap();
        let bytes = wb.to_xlsx_bytes();
        let mut rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
        let matched = (1..=10u32)
            .filter(|r| {
                rt.get_extended_cell_style("Scores", format!("A{r}").as_str())
                    .unwrap()
                    .effective_style
                    .font
                    .bold
            })
            .count();
        assert_eq!(
            matched, expected_count,
            "Top10(rank={rank}, percent={percent}, bottom={bottom})"
        );
    }

    // 2. Above/Below average with equal_average and std_dev offsets on [10, 20, 30, 40, 50]
    // mean = 30, sample stddev ~= 15.811
    let avg_cases: &[(bool, bool, Option<u8>, usize)] = &[
        (true, false, None, 2),     // > 30: {40, 50}
        (true, true, None, 3),      // >= 30: {30, 40, 50}
        (false, false, None, 2),    // < 30: {10, 20}
        (false, true, None, 3),     // <= 30: {10, 20, 30}
        (true, false, Some(1), 1),  // > 45.81: {50}
        (false, false, Some(1), 1), // < 14.19: {10}
        (true, false, Some(2), 0),  // > 61.62: {}
        (false, false, Some(2), 0), // < -1.62: {}
    ];
    for &(above, equal_average, std_dev, expected_count) in avg_cases {
        let mut wb = WorkbookEngine::new("Stats");
        for (i, v) in [10.0, 20.0, 30.0, 40.0, 50.0].iter().enumerate() {
            wb.set("Stats", format!("B{}", i + 1).as_str(), *v).unwrap();
        }
        let dxf = wb.register_dxf(DxfSpec::new().with_fill_bg(ColorSpec::Argb(0xFFDD_EEFF)));
        wb.add_conditional_formatting(
            "Stats",
            ConditionalFormattingBlock::new(
                Sqref::from_sqref_str("B1:B5").unwrap(),
                vec![CfRule::new(
                    1,
                    CfRuleKind::AboveAverage(AboveAverageSpec {
                        above,
                        equal_average,
                        std_dev,
                    }),
                    Some(dxf),
                )],
            ),
        )
        .unwrap();
        let bytes = wb.to_xlsx_bytes();
        let mut rt = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
        let matched = (1..=5u32)
            .filter(|r| {
                !rt.get_extended_cell_style("Stats", format!("B{r}").as_str())
                    .unwrap()
                    .matched_rule_priorities
                    .is_empty()
            })
            .count();
        assert_eq!(
            matched, expected_count,
            "AboveAverage(above={above}, eq={equal_average}, sd={std_dev:?})"
        );
    }
}
