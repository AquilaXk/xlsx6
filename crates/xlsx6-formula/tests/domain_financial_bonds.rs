#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use xlsx6_formula::fn_registry::{list_functions_in_domain, FnDomain};
use xlsx6_formula::{evaluate_cell_in_workbook, parse_formula, QueryPlanContext, WorkbookView};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, SheetId, SparseSheet, StoredCell,
    StyleId, TableSpec,
};

struct FinBook {
    sheets: Vec<SparseSheet>,
}

impl FinBook {
    fn new() -> Self {
        let mut s = SparseSheet::new("Fin");
        // Cash flows A1:A5 for IRR / MIRR / XIRR / XNPV
        let cfs = [-10000.0, 2750.0, 4250.0, 3250.0, 2750.0];
        let dates = [39448.0, 39508.0, 39751.0, 39859.0, 39904.0]; // 2008-01-01..2009-04-01
        for (i, (&cf, &dt)) in cfs.iter().zip(dates.iter()).enumerate() {
            let r = (i + 1) as u32;
            s.set_cell(
                CellAddr { row: r, col: 1 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(cf),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
            s.set_cell(
                CellAddr { row: r, col: 2 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(dt),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        // Schedule rates C1:C3 for FVSCHEDULE
        for (i, &rate) in [0.09, 0.11, 0.10].iter().enumerate() {
            s.set_cell(
                CellAddr {
                    row: (i + 1) as u32,
                    col: 3,
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(rate),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        Self { sheets: vec![s] }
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

impl WorkbookView for FinBook {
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
        false
    }
    fn date_system(&self) -> DateSystem {
        DateSystem::Excel1900
    }
    fn now_serial(&self) -> Option<f64> {
        Some(46000.0)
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
fn financial_all_56_functions_exact_and_analytical_oracle() {
    let b = FinBook::new();
    let mut exercised = BTreeSet::new();

    let cases: &[(&str, &str, f64, f64)] = &[
        // TVM & annuities
        ("PV", "=PV(0.08/12,240,-500)", 59777.14585, 1e-5),
        ("FV", "=FV(0.06/12,10,-200,-500,1)", 2581.403374, 1e-5),
        ("PMT", "=PMT(0.08/12,10,10000)", -1037.032089, 1e-5),
        ("IPMT", "=IPMT(0.1/12,1,36,8000)", -66.66666667, 1e-5),
        ("PPMT", "=PPMT(0.1/12,1,36,8000)", -191.470827, 1e-5),
        ("NPER", "=NPER(0.12/12,-100,-1000,10000,1)", 59.67386567, 1e-5),
        ("RATE", "=RATE(48,-200,8000)", 0.0077014725, 1e-5),
        ("CUMIPMT", "=CUMIPMT(0.09/12,360,125000,13,24,0)", -11135.23213, 1e-4),
        ("CUMPRINC", "=CUMPRINC(0.09/12,360,125000,13,24,0)", -934.107123, 1e-4),
        ("ISPMT", "=ISPMT(0.1/12,1,36,8000000)", -64814.814815, 1e-4),
        ("PDURATION", "=PDURATION(0.025,2000,2200)", 3.8598661626, 1e-6),
        ("RRI", "=RRI(96,10000,11000)", 0.0009933539, 1e-6),
        ("FVSCHEDULE", "=FVSCHEDULE(1,C1:C3)", 1.33089, 1e-6),
        ("EFFECT", "=EFFECT(0.0525,4)", 0.0535426674, 1e-6),
        ("NOMINAL", "=NOMINAL(0.0535426674,4)", 0.0525, 1e-6),
        // Cash flow valuation
        ("NPV", "=NPV(0.1,-10000,3000,4200,6800)", 1188.443412, 1e-5),
        ("IRR", "=IRR(A1:A5)", 0.1154127831, 1e-6),
        ("MIRR", "=MIRR(A1:A5,0.1,0.12)", 0.1173133141, 1e-6),
        ("XNPV", "=XNPV(0.09,A1:A5,B1:B5)", 2086.647602, 1e-4),
        ("XIRR", "=XIRR(A1:A5,B1:B5)", 0.373362535, 1e-4),
        // Depreciation
        ("SLN", "=SLN(30000,7500,10)", 2250.0, 1e-9),
        ("SYD", "=SYD(30000,7500,10,1)", 4090.909091, 1e-5),
        ("DB", "=DB(1000000,100000,6,1,7)", 186083.3333, 1e-4),
        ("DDB", "=DDB(2400,300,10,2)", 384.0, 1e-6),
        ("VDB", "=VDB(2400,300,10,0,1)", 480.0, 1e-6),
        ("AMORLINC", "=AMORLINC(2400,DATE(2008,8,19),DATE(2008,12,31),300,1,0.15,1)", 360.0, 1e-4),
        ("AMORDEGRC", "=AMORDEGRC(2400,DATE(2008,8,19),DATE(2008,12,31),300,1,0.15,1)", 776.0, 1.0),
        // Fractional dollar conversions & Euro triangulation
        ("DOLLARDE", "=DOLLARDE(1.02,16)", 1.125, 1e-12),
        ("DOLLARFR", "=DOLLARFR(1.125,16)", 1.02, 1e-12),
        ("EUROCONVERT", "=EUROCONVERT(1.2,\"DEM\",\"EUR\",TRUE)", 1.2 / 1.95583, 1e-6),
        // Accrued interest & coupon dates
        ("ACCRINT", "=ACCRINT(DATE(2008,3,1),DATE(2008,8,31),DATE(2008,5,1),0.1,1000,2,0)", 16.66666667, 1e-4),
        ("ACCRINTM", "=ACCRINTM(DATE(2008,4,1),DATE(2008,6,15),0.1,1000,3)", 20.54794521, 1e-5),
        ("COUPDAYBS", "=COUPDAYBS(DATE(2007,1,25),DATE(2008,11,15),2,1)", 71.0, 1e-9),
        ("COUPDAYS", "=COUPDAYS(DATE(2007,1,25),DATE(2008,11,15),2,1)", 181.0, 1e-9),
        ("COUPDAYSNC", "=COUPDAYSNC(DATE(2007,1,25),DATE(2008,11,15),2,1)", 110.0, 1e-9),
        ("COUPNCD", "=COUPNCD(DATE(2007,1,25),DATE(2008,11,15),2,1)", 39217.0, 1e-9), // 2007-05-15
        ("COUPNUM", "=COUPNUM(DATE(2007,1,25),DATE(2008,11,15),2,1)", 4.0, 1e-9),
        ("COUPPCD", "=COUPPCD(DATE(2007,1,25),DATE(2008,11,15),2,1)", 39036.0, 1e-9), // 2006-11-15
        // Bonds, yields, durations, discounted/maturity securities
        ("PRICE", "=PRICE(DATE(2008,2,15),DATE(2017,11,15),0.0575,0.065,100,2,0)", 94.63436162, 1e-4),
        ("YIELD", "=YIELD(DATE(2008,2,15),DATE(2016,11,15),0.0575,95.04287,100,2,0)", 0.065, 1e-4),
        ("DURATION", "=DURATION(DATE(2018,7,1),DATE(2048,1,1),0.08,0.09,2,1)", 10.91914528, 1e-4),
        ("MDURATION", "=MDURATION(DATE(2008,1,1),DATE(2016,1,1),0.08,0.09,2,1)", 5.73566981, 1e-4),
        ("DISC", "=DISC(DATE(2007,1,25),DATE(2007,6,15),97.975,100,2)", 0.0517021277, 1e-6),
        ("INTRATE", "=INTRATE(DATE(2008,2,15),DATE(2008,5,15),1000000,1014420,2)", 0.05768, 1e-4),
        ("PRICEDISC", "=PRICEDISC(DATE(2008,2,16),DATE(2008,3,1),0.0525,100,2)", 99.79583333, 1e-4),
        ("PRICEMAT", "=PRICEMAT(DATE(2008,2,15),DATE(2008,4,13),DATE(2007,11,11),0.061,0.061,0)", 99.98449888, 1e-4),
        ("RECEIVED", "=RECEIVED(DATE(2008,2,15),DATE(2008,5,15),1000000,0.0575,2)", 1014584.6544, 1e-4),
        ("YIELDDISC", "=YIELDDISC(DATE(2008,2,16),DATE(2008,3,1),99.795,100,2)", 0.0528225719, 1e-4),
        ("YIELDMAT", "=YIELDMAT(DATE(2008,3,15),DATE(2008,11,3),DATE(2007,11,8),0.0625,100.0123,0)", 0.060954328, 1e-4),
        // Odd first/last coupon bonds
        ("ODDFPRICE", "=ODDFPRICE(DATE(2008,11,11),DATE(2021,3,1),DATE(2008,10,15),DATE(2009,3,1),0.0785,0.0625,100,2,1)", 113.5977175, 1e-3),
        ("ODDFYIELD", "=ODDFYIELD(DATE(2008,11,11),DATE(2021,3,1),DATE(2008,10,15),DATE(2009,3,1),0.0785,113.5977175,100,2,1)", 0.0625, 1e-3),
        ("ODDLPRICE", "=ODDLPRICE(DATE(2008,2,7),DATE(2008,6,15),DATE(2007,10,15),0.0375,0.0405,100,2,0)", 99.87828601, 1e-4),
        ("ODDLYIELD", "=ODDLYIELD(DATE(2008,4,20),DATE(2008,6,15),DATE(2007,12,24),0.0375,99.875,100,2,0)", 0.0451922356, 1e-4),
        // Treasury bills
        ("TBILLEQ", "=TBILLEQ(DATE(2008,3,31),DATE(2008,6,1),0.0914)", 0.0941514936, 1e-4),
        ("TBILLPRICE", "=TBILLPRICE(DATE(2008,3,31),DATE(2008,6,1),0.09)", 98.45, 1e-6),
        ("TBILLYIELD", "=TBILLYIELD(DATE(2008,3,31),DATE(2008,6,1),98.45)", 0.0914169629, 1e-4),
    ];

    for &(fn_name, formula, expected, tol) in cases {
        exercised.insert(fn_name);
        assert_num(b.eval(formula), expected, tol, formula);
    }

    let missing: Vec<&str> = list_functions_in_domain(FnDomain::Financial)
        .into_iter()
        .map(|m| m.canonical)
        .filter(|name| !exercised.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "unexercised Financial catalog functions: {missing:?}"
    );
}

#[test]
fn financial_inverse_identities_and_error_propagation() {
    let b = FinBook::new();
    // PRICE / YIELD exact roundtrip across frequencies 1, 2, 4
    for freq in [1, 2, 4] {
        let p_f = format!("=PRICE(DATE(2024,2,15),DATE(2030,8,15),0.05,0.06,100,{freq},0)");
        let CellValue::Number(price) = b.eval(&p_f) else {
            panic!("expected numeric price for {p_f}");
        };
        let y_f = format!("=YIELD(DATE(2024,2,15),DATE(2030,8,15),0.05,{price:.10},100,{freq},0)");
        assert_num(b.eval(&y_f), 0.06, 1e-5, &y_f);
    }

    // Domain & error propagation checks
    let err_cases = [
        ("=SLN(1000,100,0)", CalcError::DivZero),
        ("=EFFECT(-0.1,4)", CalcError::Num),
        ("=NOMINAL(0.05,0)", CalcError::Num),
        ("=DOLLARDE(1.02,0)", CalcError::DivZero),
        (
            "=TBILLPRICE(DATE(2024,6,1),DATE(2024,3,1),0.05)",
            CalcError::Num,
        ),
        (
            "=PRICE(DATE(2024,1,1),DATE(2025,1,1),0.05,0.06,100,3,0)",
            CalcError::Num,
        ),
        ("=PV(#DIV/0!,10,-100)", CalcError::DivZero),
    ];
    for (formula, expected) in err_cases {
        assert_eq!(
            b.eval(formula),
            CellValue::Error(expected),
            "expected {expected:?} for {formula}"
        );
    }
}
