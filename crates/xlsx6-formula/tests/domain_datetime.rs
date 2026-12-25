#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use xlsx6_formula::fn_registry::{list_functions_in_domain, FnDomain};
use xlsx6_formula::{evaluate_cell_in_workbook, parse_formula, QueryPlanContext, WorkbookView};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, SheetId, SparseSheet, StoredCell,
    StyleId, TableSpec,
};

struct DateBook {
    sheets: Vec<SparseSheet>,
    sys: DateSystem,
    clock: Option<f64>,
}

impl DateBook {
    fn new(sys: DateSystem) -> Self {
        Self {
            sheets: vec![SparseSheet::new("Sheet1")],
            sys,
            clock: Some(46000.5),
        }
    }

    fn put_num(&mut self, r: u32, c: u16, v: f64) {
        self.sheets[0].set_cell(
            CellAddr { row: r, col: c },
            StoredCell {
                raw_formula: None,
                value: CellValue::Number(v),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    fn eval(&self, f: &str) -> CellValue {
        let ast = parse_formula(f).unwrap_or_else(|e| panic!("parse failed for {f}: {e:?}"));
        let mut plan = QueryPlanContext::new();
        evaluate_cell_in_workbook(
            &ast,
            SheetId(0),
            CellAddr { row: 1, col: 1 },
            self,
            &mut plan,
        )
        .into_scalar()
    }
}

impl WorkbookView for DateBook {
    fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
        self.sheets.get(id.0 as usize)
    }
    fn sheet_id_by_name(&self, name: &str) -> Option<SheetId> {
        self.sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
            .map(|i| SheetId(i as u16))
    }
    fn sheet_count(&self) -> usize {
        self.sheets.len()
    }
    fn date_1904(&self) -> bool {
        matches!(self.sys, DateSystem::Excel1904)
    }
    fn date_system(&self) -> DateSystem {
        self.sys
    }
    fn now_serial(&self) -> Option<f64> {
        self.clock
    }
    fn resolve_defined_name(&self, _name: &str) -> Option<(SheetId, CellRect)> {
        None
    }
    fn resolve_table(
        &self,
        _sheet: SheetId,
        _caller: CellAddr,
        _name: Option<&str>,
    ) -> Option<&TableSpec> {
        None
    }
}

fn assert_num(actual: CellValue, expected: f64, tol: f64, ctx: &str) {
    match actual {
        CellValue::Number(v) => {
            let scale = expected.abs().max(1.0);
            assert!(
                (v - expected).abs() <= tol * scale,
                "{ctx}: expected {expected}, got {v}"
            );
        }
        other => panic!("{ctx}: expected Number({expected}), got {other:?}"),
    }
}

#[test]
fn datetime_all_25_functions_exact_and_analytical_oracle() {
    let mut b = DateBook::new(DateSystem::Excel1900);
    // Holidays in A1:A2 -> 2024-01-01 (45292), 2024-01-03 (45294)
    b.put_num(1, 1, 45292.0);
    b.put_num(2, 1, 45294.0);

    // Table covering all 25 DateTime catalog functions
    let cases: &[(&str, &str, f64, f64)] = &[
        ("DATE", "=DATE(2024,1,1)", 45292.0, 1e-12),
        (
            "DATEDIF",
            "=DATEDIF(DATE(2020,1,15),DATE(2024,4,20),\"Y\")",
            4.0,
            1e-12,
        ),
        (
            "DATEDIF",
            "=DATEDIF(DATE(2020,1,15),DATE(2024,4,20),\"M\")",
            51.0,
            1e-12,
        ),
        (
            "DATEDIF",
            "=DATEDIF(DATE(2020,1,15),DATE(2024,4,20),\"YM\")",
            3.0,
            1e-12,
        ),
        (
            "DATEDIF",
            "=DATEDIF(DATE(2020,1,15),DATE(2024,4,20),\"MD\")",
            5.0,
            1e-12,
        ),
        ("DATEVALUE", "=DATEVALUE(\"2024-03-15\")", 45366.0, 1e-12),
        ("DAY", "=DAY(DATE(2024,2,29))", 29.0, 1e-12),
        (
            "DAYS",
            "=DAYS(DATE(2024,12,31),DATE(2024,1,1))",
            365.0,
            1e-12,
        ),
        (
            "DAYS360",
            "=DAYS360(DATE(2024,1,1),DATE(2024,7,1),FALSE)",
            180.0,
            1e-12,
        ),
        (
            "DAYS360",
            "=DAYS360(DATE(2024,1,31),DATE(2024,2,29),TRUE)",
            29.0,
            1e-12,
        ),
        ("EDATE", "=EDATE(DATE(2024,1,31),1)", 45351.0, 1e-12), // 2024-02-29
        ("EOMONTH", "=EOMONTH(DATE(2023,2,10),0)", 44985.0, 1e-12), // 2023-02-28
        ("EOMONTH", "=EOMONTH(DATE(2024,2,10),0)", 45351.0, 1e-12), // 2024-02-29
        ("HOUR", "=HOUR(TIME(14,35,45))", 14.0, 1e-12),
        ("ISOWEEKNUM", "=ISOWEEKNUM(DATE(2024,1,1))", 1.0, 1e-12),
        ("ISOWEEKNUM", "=ISOWEEKNUM(DATE(2023,1,1))", 52.0, 1e-12),
        ("MINUTE", "=MINUTE(TIME(14,35,45))", 35.0, 1e-12),
        ("MONTH", "=MONTH(DATE(2024,11,5))", 11.0, 1e-12),
        (
            "NETWORKDAYS",
            "=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,5))",
            5.0,
            1e-12,
        ),
        (
            "NETWORKDAYS",
            "=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,5),A1:A2)",
            3.0,
            1e-12,
        ),
        (
            "NETWORKDAYS.INTL",
            "=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),1)",
            5.0,
            1e-12,
        ),
        (
            "NETWORKDAYS.INTL",
            "=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),\"0000011\",A1:A1)",
            4.0,
            1e-12,
        ),
        ("NOW", "=NOW()", 46000.5, 1e-12),
        ("SECOND", "=SECOND(TIME(14,35,45))", 45.0, 1e-12),
        ("TIME", "=TIME(12,0,0)", 0.5, 1e-12),
        ("TIME", "=TIME(6,30,0)", 6.5 / 24.0, 1e-12),
        ("TIMEVALUE", "=TIMEVALUE(\"18:00:00\")", 0.75, 1e-12),
        ("TODAY", "=TODAY()", 46000.0, 1e-12),
        ("WEEKDAY", "=WEEKDAY(DATE(2024,1,1),1)", 2.0, 1e-12), // Monday = 2 (Sun=1)
        ("WEEKDAY", "=WEEKDAY(DATE(2024,1,1),2)", 1.0, 1e-12), // Monday = 1
        ("WEEKNUM", "=WEEKNUM(DATE(2024,1,8),1)", 2.0, 1e-12),
        ("WEEKNUM", "=WEEKNUM(DATE(2024,1,1),21)", 1.0, 1e-12),
        ("WORKDAY", "=WORKDAY(DATE(2024,1,1),5)", 45299.0, 1e-12), // 2024-01-08
        (
            "WORKDAY",
            "=WORKDAY(DATE(2024,1,1),5,A2:A2)",
            45300.0,
            1e-12,
        ), // skips Jan 3 -> Jan 9
        (
            "WORKDAY.INTL",
            "=WORKDAY.INTL(DATE(2024,1,1),4,1)",
            45296.0,
            1e-12,
        ), // 2024-01-05
        (
            "WORKDAY.INTL",
            "=WORKDAY.INTL(DATE(2024,1,1),4,\"0000000\")",
            45296.0,
            1e-12,
        ),
        ("YEAR", "=YEAR(DATE(2024,12,31))", 2024.0, 1e-12),
        (
            "YEARFRAC",
            "=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),0)",
            0.5,
            1e-9,
        ),
        (
            "YEARFRAC",
            "=YEARFRAC(DATE(2024,1,1),DATE(2025,1,1),1)",
            1.0,
            1e-9,
        ),
        (
            "YEARFRAC",
            "=YEARFRAC(DATE(2023,1,1),DATE(2023,7,2),2)",
            182.0 / 360.0,
            1e-9,
        ),
        (
            "YEARFRAC",
            "=YEARFRAC(DATE(2023,1,1),DATE(2023,7,2),3)",
            182.0 / 365.0,
            1e-9,
        ),
        (
            "YEARFRAC",
            "=YEARFRAC(DATE(2024,1,31),DATE(2024,7,31),4)",
            0.5,
            1e-9,
        ),
    ];

    let mut exercised = BTreeSet::new();
    for &(fn_name, formula, expected, tol) in cases {
        exercised.insert(fn_name);
        assert_num(b.eval(formula), expected, tol, formula);
    }

    let missing: Vec<&str> = list_functions_in_domain(FnDomain::DateTime)
        .into_iter()
        .map(|m| m.canonical)
        .filter(|name| !exercised.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "unexercised DateTime catalog functions: {missing:?}"
    );
}

#[test]
fn datetime_1900_leap_bug_1904_epoch_and_error_propagation() {
    let b1900 = DateBook::new(DateSystem::Excel1900);
    // Serial 60 in 1900 date system is the historical phantom 1900-02-29
    assert_num(b1900.eval("=YEAR(60)"), 1900.0, 1e-12, "1900 leap year");
    assert_num(b1900.eval("=MONTH(60)"), 2.0, 1e-12, "1900 leap month");
    assert_num(b1900.eval("=DAY(60)"), 29.0, 1e-12, "1900 leap day");
    assert_num(b1900.eval("=DATE(1900,3,1)"), 61.0, 1e-12, "1900-03-01");

    // 1904 date system shifts serials by 1462 days
    let b1904 = DateBook::new(DateSystem::Excel1904);
    assert_num(b1904.eval("=DATE(1904,1,1)"), 0.0, 1e-12, "1904 epoch");
    assert_num(
        b1904.eval("=DATE(2024,1,1)"),
        45292.0 - 1462.0,
        1e-12,
        "1904 shift",
    );
    assert_num(
        b1904.eval("=YEAR(DATE(2024,6,15))"),
        2024.0,
        1e-12,
        "1904 year",
    );
    assert_num(
        b1904.eval("=MONTH(DATE(2024,6,15))"),
        6.0,
        1e-12,
        "1904 month",
    );
    assert_num(b1904.eval("=DAY(DATE(2024,6,15))"), 15.0, 1e-12, "1904 day");

    // Error propagation & invalid domain inputs
    let error_cases = [
        (
            "=DATEDIF(DATE(2024,5,1),DATE(2024,1,1),\"D\")",
            CalcError::Num,
        ),
        ("=DATEVALUE(\"not-a-date\")", CalcError::Value),
        ("=TIMEVALUE(\"not-a-time\")", CalcError::Value),
        ("=YEAR(-5)", CalcError::Num),
        ("=WEEKDAY(DATE(2024,1,1),99)", CalcError::Num),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,6,1),9)", CalcError::Num),
        (
            "=WORKDAY.INTL(DATE(2024,1,1),1,\"1111111\")",
            CalcError::Value,
        ),
        ("=DAY(#DIV/0!)", CalcError::DivZero),
        ("=EDATE(#N/A,1)", CalcError::NotAvailable),
    ];
    for (formula, expected_err) in error_cases {
        assert_eq!(
            b1900.eval(formula),
            CellValue::Error(expected_err),
            "expected {expected_err:?} for {formula}"
        );
    }
}
