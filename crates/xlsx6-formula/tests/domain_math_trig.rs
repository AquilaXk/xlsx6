#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use xlsx6_formula::fn_registry::{list_functions_in_domain, FnDomain};
use xlsx6_formula::{
    evaluate_cell_in_workbook, parse_formula, EvalOutput, QueryPlanContext, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, SheetId, SparseSheet, StoredCell,
    StyleId, TableSpec,
};

struct MathBook {
    sheets: Vec<SparseSheet>,
}

impl MathBook {
    fn new() -> Self {
        let mut s = SparseSheet::new("Math");
        // A1:A5 = 10, 20, 30, 40, 50; B1:B5 = "a", "b", "a", "b", "a"; C1:C5 = 1, 2, 3, 4, 5
        for i in 0..5 {
            let r = (i + 1) as u32;
            s.set_cell(
                CellAddr { row: r, col: 1 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number((i + 1) as f64 * 10.0),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
            s.set_cell(
                CellAddr { row: r, col: 2 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(if i % 2 == 0 { "a" } else { "b" }.to_owned()),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
            s.set_cell(
                CellAddr { row: r, col: 3 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number((i + 1) as f64),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        Self { sheets: vec![s] }
    }

    fn eval(&self, f: &str) -> CellValue {
        self.eval_out(f).into_scalar()
    }

    fn eval_out(&self, f: &str) -> EvalOutput {
        let ast = parse_formula(f).unwrap_or_else(|e| panic!("parse failed for {f}: {e:?}"));
        let mut plan = QueryPlanContext::new();
        evaluate_cell_in_workbook(
            &ast,
            SheetId(0),
            CellAddr { row: 1, col: 1 },
            self,
            &mut plan,
        )
    }
}

impl WorkbookView for MathBook {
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
        None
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
fn math_trig_all_78_functions_exact_and_analytical_oracle() {
    let b = MathBook::new();
    let mut exercised = BTreeSet::new();

    let num_cases: &[(&str, &str, f64, f64)] = &[
        ("ABS", "=ABS(-42.5)", 42.5, 1e-12),
        ("ACOS", "=ACOS(0.5)", std::f64::consts::FRAC_PI_3, 1e-10),
        ("ACOSH", "=ACOSH(10)", 2.9932228461, 1e-7),
        ("ACOT", "=ACOT(1)", std::f64::consts::FRAC_PI_4, 1e-10),
        ("ACOTH", "=ACOTH(6)", 0.1682361183, 1e-7),
        ("AGGREGATE", "=AGGREGATE(9,4,A1:A5)", 150.0, 1e-12),
        ("ARABIC", "=ARABIC(\"MCMXCIX\")", 1999.0, 1e-12),
        ("ASIN", "=ASIN(0.5)", std::f64::consts::FRAC_PI_6, 1e-10),
        ("ASINH", "=ASINH(2.5)", 1.6472311464, 1e-7),
        ("ATAN", "=ATAN(1)", std::f64::consts::FRAC_PI_4, 1e-10),
        ("ATAN2", "=ATAN2(1,1)", std::f64::consts::FRAC_PI_4, 1e-10),
        ("ATANH", "=ATANH(0.5)", 0.5493061443, 1e-7),
        ("CEILING.MATH", "=CEILING.MATH(24.3,5)", 25.0, 1e-12),
        ("CEILING.MATH", "=CEILING.MATH(-5.5,2,1)", -6.0, 1e-12),
        ("CEILING.PRECISE", "=CEILING.PRECISE(-4.3,2)", -4.0, 1e-12),
        ("COMBIN", "=COMBIN(8,2)", 28.0, 1e-12),
        ("COMBINA", "=COMBINA(4,3)", 20.0, 1e-12),
        ("COS", "=COS(PI()/3)", 0.5, 1e-10),
        ("COSH", "=COSH(1)", 1.5430806348, 1e-7),
        ("COT", "=COT(PI()/4)", 1.0, 1e-10),
        ("COTH", "=COTH(2)", 1.0373147207, 1e-7),
        ("CSC", "=CSC(PI()/6)", 2.0, 1e-10),
        ("CSCH", "=CSCH(1.5)", 0.4696424406, 1e-7),
        ("DECIMAL", "=DECIMAL(\"FF\",16)", 255.0, 1e-12),
        ("DEGREES", "=DEGREES(PI())", 180.0, 1e-10),
        ("EVEN", "=EVEN(3.1)", 4.0, 1e-12),
        ("EVEN", "=EVEN(-3.1)", -4.0, 1e-12),
        ("EXP", "=EXP(1)", std::f64::consts::E, 1e-10),
        ("FACT", "=FACT(5)", 120.0, 1e-12),
        ("FACTDOUBLE", "=FACTDOUBLE(6)", 48.0, 1e-12),
        ("FACTDOUBLE", "=FACTDOUBLE(7)", 105.0, 1e-12),
        ("FLOOR.MATH", "=FLOOR.MATH(24.3,5)", 20.0, 1e-12),
        ("FLOOR.MATH", "=FLOOR.MATH(-5.5,2,1)", -4.0, 1e-12),
        ("FLOOR.PRECISE", "=FLOOR.PRECISE(-4.3,2)", -6.0, 1e-12),
        ("GCD", "=GCD(24,36,60)", 12.0, 1e-12),
        ("INT", "=INT(-8.9)", -9.0, 1e-12),
        ("ISO.CEILING", "=ISO.CEILING(-4.3,2)", -4.0, 1e-12),
        ("LCM", "=LCM(24,36)", 72.0, 1e-12),
        ("LN", "=LN(EXP(3))", 3.0, 1e-10),
        ("LOG", "=LOG(8,2)", 3.0, 1e-10),
        ("LOG10", "=LOG10(1000)", 3.0, 1e-10),
        (
            "MDETERM",
            "=MDETERM({1,3,8,5;1,3,6,1;1,1,1,0;7,3,10,2})",
            88.0,
            1e-7,
        ),
        ("MOD", "=MOD(-3,2)", 1.0, 1e-12),
        ("MROUND", "=MROUND(10,3)", 9.0, 1e-12),
        ("MULTINOMIAL", "=MULTINOMIAL(2,3,4)", 1260.0, 1e-12),
        ("ODD", "=ODD(2.5)", 3.0, 1e-12),
        ("ODD", "=ODD(-2.5)", -3.0, 1e-12),
        ("PERCENTOF", "=PERCENTOF(A3,A1:A5)", 0.2, 1e-12),
        ("PI", "=PI()", std::f64::consts::PI, 1e-12),
        ("POWER", "=POWER(2,10)", 1024.0, 1e-12),
        ("PRODUCT", "=PRODUCT(2,3,4)", 24.0, 1e-12),
        ("QUOTIENT", "=QUOTIENT(5,2)", 2.0, 1e-12),
        ("QUOTIENT", "=QUOTIENT(-10,3)", -3.0, 1e-12),
        ("RADIANS", "=RADIANS(180)", std::f64::consts::PI, 1e-10),
        ("ROUND", "=ROUND(2.15,1)", 2.2, 1e-12),
        ("ROUNDDOWN", "=ROUNDDOWN(7.65432,3)", 7.654, 1e-12),
        ("ROUNDUP", "=ROUNDUP(7.65432,3)", 7.655, 1e-12),
        ("SEC", "=SEC(PI()/3)", 2.0, 1e-10),
        ("SECH", "=SECH(1)", 0.6480542737, 1e-7),
        ("SERIESSUM", "=SERIESSUM(2,0,1,{1,2,3})", 17.0, 1e-12),
        ("SIGN", "=SIGN(-7)", -1.0, 1e-12),
        ("SIN", "=SIN(PI()/6)", 0.5, 1e-10),
        ("SINH", "=SINH(1)", 1.1752011936, 1e-7),
        ("SQRT", "=SQRT(144)", 12.0, 1e-12),
        (
            "SQRTPI",
            "=SQRTPI(2)",
            (2.0 * std::f64::consts::PI).sqrt(),
            1e-10,
        ),
        ("ROUNDBANK", "=ROUNDBANK(2.5,0)", 2.0, 1e-12),
        ("SUBTOTAL", "=SUBTOTAL(9,A1:A5)", 150.0, 1e-12),
        ("SUM", "=SUM(A1:A5)", 150.0, 1e-12),
        ("SUMIF", "=SUMIF(B1:B5,\"a\",A1:A5)", 90.0, 1e-12),
        (
            "SUMIFS",
            "=SUMIFS(A1:A5,B1:B5,\"a\",C1:C5,\">2\")",
            80.0,
            1e-12,
        ),
        ("SUMPRODUCT", "=SUMPRODUCT(A1:A5,C1:C5)", 550.0, 1e-12),
        ("SUMSQ", "=SUMSQ(3,4)", 25.0, 1e-12),
        ("SUMX2MY2", "=SUMX2MY2({2,3,9},{6,5,11})", -88.0, 1e-12),
        ("SUMX2PY2", "=SUMX2PY2({2,3,9},{6,5,11})", 276.0, 1e-12),
        ("SUMXMY2", "=SUMXMY2({2,3,9},{6,5,11})", 24.0, 1e-12),
        ("TAN", "=TAN(PI()/4)", 1.0, 1e-10),
        ("TANH", "=TANH(1)", 0.7615941560, 1e-7),
        ("TRUNC", "=TRUNC(-8.9)", -8.0, 1e-12),
    ];

    for &(fn_name, formula, expected, tol) in num_cases {
        exercised.insert(fn_name);
        assert_num(b.eval(formula), expected, tol, formula);
    }

    // String-returning MathTrig functions
    exercised.insert("BASE");
    assert_eq!(
        b.eval("=BASE(255,16,4)"),
        CellValue::Text("00FF".to_owned())
    );
    exercised.insert("ROMAN");
    assert_eq!(
        b.eval("=ROMAN(1999)"),
        CellValue::Text("MCMXCIX".to_owned())
    );

    // Random functions bounded range checks
    exercised.insert("RAND");
    if let CellValue::Number(r) = b.eval("=RAND()") {
        assert!((0.0..1.0).contains(&r), "RAND out of [0,1): {r}");
    } else {
        panic!("RAND did not return Number");
    }
    exercised.insert("RANDBETWEEN");
    if let CellValue::Number(rb) = b.eval("=RANDBETWEEN(10,20)") {
        assert!((10.0..=20.0).contains(&rb) && rb.fract() == 0.0);
    } else {
        panic!("RANDBETWEEN did not return Number");
    }

    // Array-returning matrix functions (MINVERSE, MMULT, MUNIT)
    exercised.insert("MUNIT");
    if let EvalOutput::Array(g) = b.eval_out("=MUNIT(3)") {
        assert_eq!((g.rows, g.cols), (3, 3));
        assert_num(g.get(0, 0).clone(), 1.0, 1e-12, "MUNIT(0,0)");
        assert_num(g.get(0, 1).clone(), 0.0, 1e-12, "MUNIT(0,1)");
        assert_num(g.get(2, 2).clone(), 1.0, 1e-12, "MUNIT(2,2)");
    } else {
        panic!("MUNIT(3) must return 3x3 array");
    }
    exercised.insert("MMULT");
    if let EvalOutput::Array(g) = b.eval_out("=MMULT({1,2;3,4},{2,0;1,2})") {
        assert_eq!((g.rows, g.cols), (2, 2));
        assert_num(g.get(0, 0).clone(), 4.0, 1e-12, "MMULT(0,0)");
        assert_num(g.get(0, 1).clone(), 4.0, 1e-12, "MMULT(0,1)");
        assert_num(g.get(1, 0).clone(), 10.0, 1e-12, "MMULT(1,0)");
        assert_num(g.get(1, 1).clone(), 8.0, 1e-12, "MMULT(1,1)");
    } else {
        panic!("MMULT must return 2x2 array");
    }
    exercised.insert("MINVERSE");
    // A * A^-1 == I_2
    assert_num(
        b.eval("=INDEX(MMULT({4,7;2,6},MINVERSE({4,7;2,6})),1,1)"),
        1.0,
        1e-9,
        "A*A^-1 [1,1]",
    );
    assert_num(
        b.eval("=INDEX(MMULT({4,7;2,6},MINVERSE({4,7;2,6})),1,2)"),
        0.0,
        1e-9,
        "A*A^-1 [1,2]",
    );

    let missing: Vec<&str> = list_functions_in_domain(FnDomain::MathTrig)
        .into_iter()
        .map(|m| m.canonical)
        .filter(|name| !exercised.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "unexercised MathTrig catalog functions: {missing:?}"
    );
}

#[test]
fn math_trig_domain_errors_and_propagation() {
    let b = MathBook::new();
    let errs = [
        ("=SQRT(-1)", CalcError::Num),
        ("=LN(0)", CalcError::Num),
        ("=ACOS(1.5)", CalcError::Num),
        ("=FACT(-1)", CalcError::Num),
        ("=MOD(5,0)", CalcError::DivZero),
        ("=QUOTIENT(5,0)", CalcError::DivZero),
        ("=MINVERSE({1,2;2,4})", CalcError::Num),
        ("=MMULT({1,2},{1,2})", CalcError::Value),
        ("=ABS(#N/A)", CalcError::NotAvailable),
        ("=SUM(1,#DIV/0!)", CalcError::DivZero),
    ];
    for (formula, expected) in errs {
        assert_eq!(
            b.eval(formula),
            CellValue::Error(expected),
            "expected {expected:?} for {formula}"
        );
    }
}
