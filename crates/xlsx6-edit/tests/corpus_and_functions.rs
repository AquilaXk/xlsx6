#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::nonminimal_bool,
    clippy::field_reassign_with_default,
    clippy::needless_range_loop,
    clippy::manual_clamp,
    clippy::absurd_extreme_comparisons
)]

use xlsx6_edit::{CellInput, Formula, WorkbookEngine};
use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, PackedCoord, SheetId, Style};
use xlsx6_ooxml::{decode_xlsx, deflate_compress, deflate_decompress, OoxmlError};

fn assert_num_close(actual: CellValue, expected: f64, tol: f64, ctx: &str) {
    match actual {
        CellValue::Number(n) => {
            assert!(
                (n - expected).abs() <= tol,
                "{}: expected {} (+-{}), got {}",
                ctx,
                expected,
                tol,
                n
            );
        }
        other => panic!("{}: expected Number({}), got {:?}", ctx, expected, other),
    }
}

#[test]
fn cleanroom_synthetic_xlsx_corpus_decode_roundtrip_and_encrypted_ole2_fail_closed() {
    // 1. OLE2 encrypted magic header must fail closed with EncryptedOle2Container
    let mut ole2_hdr = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    ole2_hdr.extend_from_slice(&[0u8; 504]);
    assert!(matches!(
        decode_xlsx(&ole2_hdr),
        Err(OoxmlError::EncryptedOle2Container)
    ));

    // 2. Programmatic multi-domain clean-room .xlsx corpus roundtrip & cached-<v> 100% parity
    for seed in 1..=16u32 {
        let mut wb = WorkbookEngine::new("Model");
        wb.add_sheet("Lookup");
        for i in 1..=10u32 {
            wb.set("Lookup", format!("A{}", i).as_str(), format!("K{}", i))
                .unwrap();
            wb.set("Lookup", format!("B{}", i).as_str(), (i * seed) as f64)
                .unwrap();
        }
        wb.set("Model", "A1", (seed * 10) as f64).unwrap();
        wb.set("Model", "A2", "=SUM(Lookup!B1:B10)").unwrap();
        wb.set(
            "Model",
            "A3",
            r#"=XLOOKUP("K7", Lookup!A1:A10, Lookup!B1:B10)"#,
        )
        .unwrap();
        wb.set("Model", "A4", "=ROUND(PMT(0.05/12, 36, -10000), 4)")
            .unwrap();
        wb.set("Model", "A5", "=ROMAN(2026, 0)").unwrap();

        let bytes = wb.to_xlsx_bytes();
        let pkg = decode_xlsx(&bytes).unwrap();
        let reloaded = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
        for r in 2..=5u32 {
            let cached = pkg.sheets[0].get_value(CellAddr { row: r, col: 1 });
            let evaled = reloaded.get("Model", format!("A{}", r).as_str()).unwrap();
            assert_eq!(
                cached, evaled,
                "seed {} row {} cached vs eval mismatch",
                seed, r
            );
        }
    }
}

#[test]
fn exhaustive_math_trig_and_roman_arabic_domain() {
    let mut wb = WorkbookEngine::new("Math");
    let cases: &[(&str, f64, f64)] = &[
        ("=0.1+0.2", 0.3, 1e-15),
        ("=0.1+0.2-0.3", 0.0, 0.0),
        ("=ROUND(2.675, 2)", 2.68, 1e-12),
        ("=ROUNDUP(-3.141, 2)", -3.15, 1e-12),
        ("=ROUNDDOWN(-3.149, 2)", -3.14, 1e-12),
        ("=MROUND(10, 3)", 9.0, 1e-12),
        ("=MROUND(-10, -3)", -9.0, 1e-12),
        ("=FLOOR(3.7, 2)", 2.0, 1e-12),
        ("=FLOOR.MATH(-5.5, 2)", -6.0, 1e-12),
        ("=FLOOR.MATH(-5.5, 2, 1)", -4.0, 1e-12),
        ("=FLOOR.PRECISE(-4.3, 2)", -6.0, 1e-12),
        ("=CEILING(4.1, 2)", 6.0, 1e-12),
        ("=CEILING.MATH(-5.5, 2)", -4.0, 1e-12),
        ("=CEILING.MATH(-5.5, 2, 1)", -6.0, 1e-12),
        ("=CEILING.PRECISE(-4.3, -2)", -4.0, 1e-12),
        ("=ISO.CEILING(-4.3, 2)", -4.0, 1e-12),
        ("=QUOTIENT(5, 2)", 2.0, 1e-12),
        ("=QUOTIENT(-10, 3)", -3.0, 1e-12),
        ("=MOD(-3, 2)", 1.0, 1e-12),
        ("=EVEN(1.5)", 2.0, 1e-12),
        ("=EVEN(-1.5)", -2.0, 1e-12),
        ("=ODD(2)", 3.0, 1e-12),
        ("=ODD(-2)", -3.0, 1e-12),
        ("=TRUNC(-8.9)", -8.0, 1e-12),
        ("=INT(-8.9)", -9.0, 1e-12),
        ("=GCD(24, 36, 60)", 12.0, 1e-12),
        ("=LCM(4, 6, 8)", 24.0, 1e-12),
        ("=FACT(6)", 720.0, 1e-12),
        ("=COMBIN(8, 3)", 56.0, 1e-12),
        ("=COMBINA(4, 3)", 20.0, 1e-12),
        ("=SQRTPI(2)", (2.0 * std::f64::consts::PI).sqrt(), 1e-11),
        ("=DEGREES(PI())", 180.0, 1e-11),
        ("=SIN(RADIANS(30))", 0.5, 1e-12),
        ("=COS(RADIANS(60))", 0.5, 1e-12),
        ("=TAN(RADIANS(45))", 1.0, 1e-12),
        ("=COT(RADIANS(45))", 1.0, 1e-12),
        ("=SEC(RADIANS(60))", 2.0, 1e-12),
        ("=CSC(RADIANS(30))", 2.0, 1e-12),
        ("=ATAN2(1, 1)", std::f64::consts::FRAC_PI_4, 1e-12),
        ("=SINH(0)", 0.0, 1e-12),
        ("=COSH(0)", 1.0, 1e-12),
        ("=TANH(0)", 0.0, 1e-12),
        ("=LOG(8, 2)", 3.0, 1e-12),
        ("=LOG10(10000)", 4.0, 1e-12),
        ("=LN(EXP(3.5))", 3.5, 1e-12),
        ("=ARABIC(\"MCMXCIX\")", 1999.0, 1e-12),
        ("=ARABIC(\" -VL \")", -45.0, 1e-12),
        ("=ARABIC(\"IM\")", 999.0, 1e-12),
        ("=ARABIC(\"\")", 0.0, 1e-12),
    ];

    for (idx, &(formula, expected, tol)) in cases.iter().enumerate() {
        let r = (idx as u32) + 1;
        wb.set("Math", (r, 1), Formula(formula)).unwrap();
        assert_num_close(wb.get("Math", (r, 1)).unwrap(), expected, tol, formula);
    }

    let roman_forms = [
        ("=ROMAN(499, 0)", "CDXCIX"),
        ("=ROMAN(499, 1)", "LDVLIV"),
        ("=ROMAN(499, 2)", "XDIX"),
        ("=ROMAN(499, 3)", "VDIV"),
        ("=ROMAN(499, 4)", "ID"),
    ];
    for (i, &(f, exp)) in roman_forms.iter().enumerate() {
        let r = (i as u32) + 100;
        wb.set("Math", (r, 1), f).unwrap();
        assert_eq!(
            wb.get("Math", (r, 1)).unwrap(),
            CellValue::Text(exp.to_owned())
        );
        wb.set("Math", (r, 2), format!("=ARABIC(A{})", r)).unwrap();
        assert_eq!(wb.get("Math", (r, 2)).unwrap(), CellValue::Number(499.0));
    }
}

#[test]
fn exhaustive_datetime_1900_leap_bug_1904_epoch_and_7bit_weekend_popcnt() {
    let mut wb = WorkbookEngine::new("Calendar");
    wb.set("Calendar", "A1", "=DATE(1900, 1, 1)").unwrap();
    wb.set("Calendar", "A2", "=DATE(1900, 2, 28)").unwrap();
    wb.set("Calendar", "A3", "=DATE(1900, 2, 29)").unwrap();
    wb.set("Calendar", "A4", "=DATE(1900, 3, 1)").unwrap();
    wb.set("Calendar", "A5", "=DATE(2026, 12, 22)").unwrap();

    assert_eq!(wb.get("Calendar", "A1").unwrap(), CellValue::Number(1.0));
    assert_eq!(wb.get("Calendar", "A2").unwrap(), CellValue::Number(59.0));
    assert_eq!(wb.get("Calendar", "A3").unwrap(), CellValue::Number(60.0));
    assert_eq!(wb.get("Calendar", "A4").unwrap(), CellValue::Number(61.0));
    assert_eq!(
        wb.get("Calendar", "A5").unwrap(),
        CellValue::Number(46_378.0)
    );

    wb.set("Calendar", "B1", "=DATEVALUE(\"2024-02-29\")")
        .unwrap();
    wb.set("Calendar", "B2", "=EDATE(DATE(2024, 1, 31), 1)")
        .unwrap();
    wb.set("Calendar", "B3", "=EOMONTH(DATE(2024, 1, 15), 1)")
        .unwrap();
    wb.set(
        "Calendar",
        "B4",
        "=DAYS(DATE(2026, 12, 31), DATE(2026, 1, 1))",
    )
    .unwrap();
    wb.set(
        "Calendar",
        "B5",
        "=DAYS360(DATE(2026, 1, 1), DATE(2026, 12, 31), FALSE)",
    )
    .unwrap();
    wb.set("Calendar", "B6", "=ISOWEEKNUM(DATE(2026, 1, 1))")
        .unwrap();
    wb.set(
        "Calendar",
        "B7",
        "=DATEDIF(DATE(2020, 3, 15), DATE(2026, 6, 20), \"Y\")",
    )
    .unwrap();
    wb.set("Calendar", "B8", "=HOUR(TIME(16, 60, 24))").unwrap();
    wb.set("Calendar", "B9", "=MINUTE(TIME(16, 60, 24))")
        .unwrap();
    wb.set("Calendar", "B10", "=SECOND(TIME(16, 60, 24))")
        .unwrap();

    assert_eq!(
        wb.get("Calendar", "B1").unwrap(),
        CellValue::Number(45_351.0)
    );
    assert_eq!(
        wb.get("Calendar", "B2").unwrap(),
        CellValue::Number(45_351.0)
    );
    assert_eq!(
        wb.get("Calendar", "B3").unwrap(),
        CellValue::Number(45_351.0)
    );
    assert_eq!(wb.get("Calendar", "B4").unwrap(), CellValue::Number(364.0));
    assert_eq!(wb.get("Calendar", "B5").unwrap(), CellValue::Number(360.0));
    assert_eq!(wb.get("Calendar", "B6").unwrap(), CellValue::Number(1.0));
    assert_eq!(wb.get("Calendar", "B7").unwrap(), CellValue::Number(6.0));
    assert_eq!(wb.get("Calendar", "B8").unwrap(), CellValue::Number(17.0));
    assert_eq!(wb.get("Calendar", "B9").unwrap(), CellValue::Number(0.0));
    assert_eq!(wb.get("Calendar", "B10").unwrap(), CellValue::Number(24.0));

    wb.set("Calendar", "H1", "=DATE(2026, 12, 25)").unwrap();
    wb.set(
        "Calendar",
        "C1",
        "=NETWORKDAYS(DATE(2026, 12, 21), DATE(2026, 12, 27), H1:H1)",
    )
    .unwrap();
    wb.set(
        "Calendar",
        "C2",
        "=NETWORKDAYS.INTL(DATE(2026, 12, 21), DATE(2026, 12, 27), \"0000111\")",
    )
    .unwrap();
    wb.set("Calendar", "C3", "=WORKDAY(DATE(2026, 12, 24), 2, H1:H1)")
        .unwrap();
    wb.set("Calendar", "C4", "=WORKDAY(DATE(2026, 1, 1), 1000000)")
        .unwrap();
    wb.set("Calendar", "C5", "=WORKDAY(DATE(2026, 1, 1), 9000000)")
        .unwrap();

    assert_eq!(wb.get("Calendar", "C1").unwrap(), CellValue::Number(4.0));
    assert_eq!(wb.get("Calendar", "C2").unwrap(), CellValue::Number(4.0));
    assert_eq!(
        wb.get("Calendar", "C3").unwrap(),
        CellValue::Number(46_385.0)
    );
    assert_eq!(
        wb.get("Calendar", "C4").unwrap(),
        CellValue::Number(1_446_023.0)
    );
    assert_eq!(
        wb.get("Calendar", "C5").unwrap(),
        CellValue::Error(CalcError::Num)
    );

    wb.set_date_1904(true);
    assert!(wb.is_date_1904());
    assert_eq!(
        wb.get("Calendar", "A5").unwrap(),
        CellValue::Number(46_378.0 - 1462.0)
    );
}

#[test]
fn exhaustive_financial_bitwise_48bit_and_complex_engineering_domain() {
    let mut wb = WorkbookEngine::new("Quant");
    wb.set("Quant", "A1", -100_000).unwrap();
    wb.set("Quant", "A2", 35_000).unwrap();
    wb.set("Quant", "A3", 42_000).unwrap();
    wb.set("Quant", "A4", 48_000).unwrap();

    wb.set("Quant", "B1", "=PMT(0.06/12, 360, 400000)").unwrap();
    wb.set("Quant", "B2", "=FV(0.05/12, 120, -500, -10000, 0)")
        .unwrap();
    wb.set("Quant", "B3", "=PV(0.08, 10, -15000, 0, 0)")
        .unwrap();
    wb.set("Quant", "B4", "=NPER(0.06/12, -2398.2021, 400000)")
        .unwrap();
    wb.set("Quant", "B5", "=RATE(60, -212.4704, 10000)*12")
        .unwrap();
    wb.set("Quant", "B6", "=NPV(0.08, A2:A4)+A1").unwrap();
    wb.set("Quant", "B7", "=IRR(A1:A4)").unwrap();
    wb.set("Quant", "B8", "=MIRR(A1:A4, 0.06, 0.09)").unwrap();
    wb.set("Quant", "B9", "=EFFECT(0.12, 12)").unwrap();
    wb.set("Quant", "B10", "=NOMINAL(B9, 12)").unwrap();
    wb.set("Quant", "B11", "=SLN(30000, 7500, 10)").unwrap();
    wb.set("Quant", "B12", "=SYD(30000, 7500, 10, 1)").unwrap();
    wb.set("Quant", "B13", "=DOLLARDE(1.02, 16)").unwrap();
    wb.set("Quant", "B14", "=DOLLARFR(1.125, 16)").unwrap();

    assert_num_close(wb.get("Quant", "B1").unwrap(), -2398.2021, 1e-3, "PMT");
    assert_num_close(wb.get("Quant", "B2").unwrap(), 94_111.234_7, 1e-3, "FV");
    assert_num_close(wb.get("Quant", "B3").unwrap(), 100_651.221, 1e-2, "PV");
    assert_num_close(wb.get("Quant", "B4").unwrap(), 360.0, 1e-2, "NPER");
    assert_num_close(wb.get("Quant", "B5").unwrap(), 0.10, 1e-4, "RATE");
    assert_num_close(wb.get("Quant", "B6").unwrap(), 6_519.585_4, 1e-3, "NPV");
    assert_num_close(wb.get("Quant", "B7").unwrap(), 0.113_904_5, 1e-5, "IRR");
    assert_num_close(wb.get("Quant", "B8").unwrap(), 0.106_199_9, 1e-5, "MIRR");
    assert_num_close(
        wb.get("Quant", "B10").unwrap(),
        0.12,
        1e-9,
        "NOMINAL(EFFECT)",
    );
    assert_num_close(wb.get("Quant", "B11").unwrap(), 2250.0, 1e-9, "SLN");
    assert_num_close(wb.get("Quant", "B12").unwrap(), 4090.90909, 1e-4, "SYD");
    assert_num_close(wb.get("Quant", "B13").unwrap(), 1.125, 1e-9, "DOLLARDE");
    assert_num_close(wb.get("Quant", "B14").unwrap(), 1.02, 1e-9, "DOLLARFR");

    wb.set("Quant", "D1", "=BITAND(13, 25)").unwrap();
    wb.set("Quant", "D2", "=BITOR(23, 10)").unwrap();
    wb.set("Quant", "D3", "=BITXOR(5, 3)").unwrap();
    wb.set("Quant", "D4", "=BITLSHIFT(1, 47)").unwrap();
    wb.set("Quant", "D5", "=BITLSHIFT(1, 48)").unwrap();
    wb.set("Quant", "D6", "=DEC2HEX(-16)").unwrap();
    wb.set("Quant", "D7", "=HEX2DEC(\"FFFFFFFFF0\")").unwrap();
    wb.set("Quant", "D8", "=BASE(255, 16, 4)").unwrap();
    wb.set("Quant", "D9", "=DECIMAL(\"00FF\", 16)").unwrap();
    wb.set("Quant", "D10", "=IMABS(IMPRODUCT(\"3+4i\", \"1-2i\"))")
        .unwrap();
    wb.set("Quant", "D11", "=IMREAL(IMCOS(\"1+2i\"))").unwrap();
    wb.set("Quant", "D12", "=CONVERT(100, \"C\", \"F\")")
        .unwrap();
    wb.set("Quant", "D13", "=CONVERT(1, \"km\", \"m\")")
        .unwrap();

    assert_eq!(wb.get("Quant", "D1").unwrap(), CellValue::Number(9.0));
    assert_eq!(wb.get("Quant", "D2").unwrap(), CellValue::Number(31.0));
    assert_eq!(wb.get("Quant", "D3").unwrap(), CellValue::Number(6.0));
    assert_eq!(
        wb.get("Quant", "D4").unwrap(),
        CellValue::Number((1u64 << 47) as f64)
    );
    assert_eq!(
        wb.get("Quant", "D5").unwrap(),
        CellValue::Error(CalcError::Num)
    );
    assert_eq!(
        wb.get("Quant", "D6").unwrap(),
        CellValue::Text("FFFFFFFFF0".to_owned())
    );
    assert_eq!(wb.get("Quant", "D7").unwrap(), CellValue::Number(-16.0));
    assert_eq!(
        wb.get("Quant", "D8").unwrap(),
        CellValue::Text("00FF".to_owned())
    );
    assert_eq!(wb.get("Quant", "D9").unwrap(), CellValue::Number(255.0));
    assert_num_close(
        wb.get("Quant", "D10").unwrap(),
        5.0 * 5.0f64.sqrt(),
        1e-9,
        "IMABS(IMPRODUCT)",
    );
    assert_num_close(
        wb.get("Quant", "D11").unwrap(),
        1.0f64.cos() * 2.0f64.cosh(),
        1e-9,
        "IMREAL(IMCOS)",
    );
    assert_num_close(wb.get("Quant", "D12").unwrap(), 212.0, 1e-9, "CONVERT C->F");
    assert_num_close(
        wb.get("Quant", "D13").unwrap(),
        1000.0,
        1e-9,
        "CONVERT km->m",
    );
}

#[test]
fn exhaustive_statistical_lookup_database_dynamic_arrays_and_lambda_hofs() {
    let mut wb = WorkbookEngine::new("Analytics");
    wb.add_sheet("Q1");
    wb.add_sheet("Q2");
    wb.add_sheet("Q3");

    for (idx, sh) in ["Q1", "Q2", "Q3"].iter().enumerate() {
        wb.set(*sh, "B2", ((idx + 1) * 100) as i64).unwrap();
    }
    wb.set("Analytics", "Z1", "=SUM(Q1:Q3!B2)").unwrap();
    assert_eq!(wb.get("Analytics", "Z1").unwrap(), CellValue::Number(600.0));

    let sample = [12.0, 15.0, 15.0, 22.0, 30.0, 41.0];
    for (i, &v) in sample.iter().enumerate() {
        let r = (i as u32) + 1;
        wb.set("Analytics", (r, 1), v).unwrap();
        wb.set("Analytics", (r, 2), v * 2.0 + 5.0).unwrap();
    }

    wb.set("Analytics", "C1", "=MEDIAN(A1:A6)").unwrap();
    wb.set("Analytics", "C2", "=MODE.SNGL(A1:A6)").unwrap();
    wb.set("Analytics", "C3", "=PERCENTILE.INC(A1:A6, 0.5)")
        .unwrap();
    wb.set("Analytics", "C4", "=QUARTILE.INC(A1:A6, 2)")
        .unwrap();
    wb.set("Analytics", "C5", "=CORREL(A1:A6, B1:B6)").unwrap();
    wb.set("Analytics", "C6", "=SLOPE(B1:B6, A1:A6)").unwrap();
    wb.set("Analytics", "C7", "=INTERCEPT(B1:B6, A1:A6)")
        .unwrap();
    wb.set("Analytics", "C8", "=RSQ(B1:B6, A1:A6)").unwrap();

    assert_num_close(wb.get("Analytics", "C1").unwrap(), 18.5, 1e-9, "MEDIAN");
    assert_num_close(wb.get("Analytics", "C2").unwrap(), 15.0, 1e-9, "MODE.SNGL");
    assert_num_close(
        wb.get("Analytics", "C3").unwrap(),
        18.5,
        1e-9,
        "PERCENTILE.INC",
    );
    assert_num_close(
        wb.get("Analytics", "C4").unwrap(),
        18.5,
        1e-9,
        "QUARTILE.INC",
    );
    assert_num_close(wb.get("Analytics", "C5").unwrap(), 1.0, 1e-9, "CORREL");
    assert_num_close(wb.get("Analytics", "C6").unwrap(), 2.0, 1e-9, "SLOPE");
    assert_num_close(wb.get("Analytics", "C7").unwrap(), 5.0, 1e-9, "INTERCEPT");
    assert_num_close(wb.get("Analytics", "C8").unwrap(), 1.0, 1e-9, "RSQ");

    wb.set("Analytics", "E1", "Dept").unwrap();
    wb.set("Analytics", "F1", "Budget").unwrap();
    wb.set("Analytics", "E2", "Core Engine").unwrap();
    wb.set("Analytics", "F2", 80_000).unwrap();
    wb.set("Analytics", "E3", "Core Optimizer").unwrap();
    wb.set("Analytics", "F3", 95_000).unwrap();
    wb.set("Analytics", "E4", "UI Layer").unwrap();
    wb.set("Analytics", "F4", 40_000).unwrap();

    wb.set("Analytics", "H1", "Dept").unwrap();
    wb.set("Analytics", "H2", "Core*").unwrap();

    wb.set("Analytics", "G1", "=DSUM(E1:F4, \"Budget\", H1:H2)")
        .unwrap();
    wb.set("Analytics", "G2", "=DAVERAGE(E1:F4, \"Budget\", H1:H2)")
        .unwrap();
    wb.set("Analytics", "G3", "=COUNTIF(E2:E4, \"Core*\")")
        .unwrap();
    wb.set(
        "Analytics",
        "G4",
        "=XLOOKUP(\"Core*\", E2:E4, F2:F4, 0, 2, -1)",
    )
    .unwrap();
    wb.set("Analytics", "G5", "=INDIRECT(\"R3C6\", FALSE)")
        .unwrap();
    wb.set("Analytics", "G6", "=SUM(OFFSET(F1, 1, 0, 2, 1))")
        .unwrap();

    assert_eq!(
        wb.get("Analytics", "G1").unwrap(),
        CellValue::Number(175_000.0)
    );
    assert_eq!(
        wb.get("Analytics", "G2").unwrap(),
        CellValue::Number(87_500.0)
    );
    assert_eq!(wb.get("Analytics", "G3").unwrap(), CellValue::Number(2.0));
    assert_eq!(
        wb.get("Analytics", "G4").unwrap(),
        CellValue::Number(95_000.0)
    );
    assert_eq!(
        wb.get("Analytics", "G5").unwrap(),
        CellValue::Number(95_000.0)
    );
    assert_eq!(
        wb.get("Analytics", "G6").unwrap(),
        CellValue::Number(175_000.0)
    );

    wb.define_formula("GROSS_UP", "=LAMBDA(base, tax, ROUND(base * (1 + tax), 2))");
    wb.set("Analytics", "J1", "=GROSS_UP(1000, 0.125)").unwrap();
    wb.set(
        "Analytics",
        "J2",
        "=REDUCE(0, FILTER(F2:F4, F2:F4>=80000), LAMBDA(acc, v, acc + v))",
    )
    .unwrap();
    wb.set(
        "Analytics",
        "K1",
        "=BYROW(MAKEARRAY(3, 2, LAMBDA(r, c, r*10 + c)), LAMBDA(row, SUM(row)))",
    )
    .unwrap();

    assert_eq!(
        wb.get("Analytics", "J1").unwrap(),
        CellValue::Number(1125.0)
    );
    assert_eq!(
        wb.get("Analytics", "J2").unwrap(),
        CellValue::Number(175_000.0)
    );
    assert_eq!(wb.get("Analytics", "K1").unwrap(), CellValue::Number(23.0));
    assert_eq!(wb.get("Analytics", "K2").unwrap(), CellValue::Number(43.0));
    assert_eq!(wb.get("Analytics", "K3").unwrap(), CellValue::Number(63.0));
    assert_eq!(
        wb.spill_rect("Analytics", "K1").unwrap(),
        Some(CellRect::from_a1_range("K1:K3").unwrap())
    );
}

#[test]
fn query_optimizer_telemetry_and_bit_level_invariants() {
    let mut wb = WorkbookEngine::new("Perf");
    let sid = SheetId(0);
    for r in 1..=300u32 {
        wb.set(sid, (r, 1), format!("KEY_{:04}", r)).unwrap();
        wb.set(sid, (r, 2), (r * 10) as i64).unwrap();
    }
    for r in 1..=40u32 {
        wb.set(
            sid,
            (r, 3),
            format!(
                "=B{}/SUM($B$1:$B$300) + VLOOKUP(\"KEY_0250\", $A$1:$B$300, 2, FALSE) + SUMIF($B$1:$B$300, \">2500\")",
                r
            ),
        )
        .unwrap();
    }

    wb.set(sid, (1, 2), 999).unwrap();
    let stats = wb.last_query_stats();
    assert!(
        stats.cse_hits >= 39,
        "expected AST CSE cache hits >= 39, got {:?}",
        stats
    );
    assert!(
        stats.zone_stripes_fast >= 3,
        "expected 64-row ColZoneMap fast stripes >= 3, got {:?}",
        stats
    );
    assert!(
        stats.zone_stripes_pruned >= 3,
        "expected predicate-pushdown pruned stripes >= 3, got {:?}",
        stats
    );
    assert!(
        stats.hash_index_probes >= 1,
        "expected O(1) HashIndex VLOOKUP probe, got {:?}",
        stats
    );

    let p1 = PackedCoord::pack(SheetId(0), 10, 5, false, false).unwrap();
    let p2 = PackedCoord::pack(SheetId(0), 10, 6, true, true).unwrap();
    let p3 = PackedCoord::pack(SheetId(1), 1, 1, false, false).unwrap();
    assert!(p1 < p2 && p2 < p3);

    let st = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .fill("#1F497D");
    wb.set_styled("Perf", "E1", "StyledA", &st).unwrap();
    wb.set_styled("Perf", "E2", "StyledB", &st).unwrap();

    let raw_bytes =
        b"<sheetData><row r=\"1\"><c r=\"A1\"><v>42</v></c></row></sheetData>".repeat(32);
    let deflated = deflate_compress(&raw_bytes);
    assert!(deflated.len() * 4 < raw_bytes.len());
    assert_eq!(deflate_decompress(&deflated).unwrap(), raw_bytes);
}

#[test]
fn phase4_structured_tables_bond_bessel_and_inverse_distributions() {
    let mut wb = WorkbookEngine::new("Ledger");
    wb.set("Ledger", "A1", "Desk").unwrap();
    wb.set("Ledger", "B1", "Gross ($)").unwrap();
    wb.set("Ledger", "C1", "Fee'Rate").unwrap();
    wb.set("Ledger", "D1", "Net").unwrap();

    let rows: &[(&str, f64, f64)] = &[
        ("Rates", 1000.0, 0.10),
        ("Credit", 2000.0, 0.05),
        ("FX", 1500.0, 0.08),
    ];
    for (idx, &(desk, gross, rate)) in rows.iter().enumerate() {
        let r = (idx as u32) + 2;
        wb.set("Ledger", (r, 1), desk).unwrap();
        wb.set("Ledger", (r, 2), gross).unwrap();
        wb.set("Ledger", (r, 3), rate).unwrap();
        wb.set(
            "Ledger",
            (r, 4),
            "=Sales[[#This Row],[Gross ($)]]*(1-[@[Fee''Rate]])",
        )
        .unwrap();
    }
    wb.set("Ledger", "A5", "Total").unwrap();
    wb.set("Ledger", "B5", "=SUM(Sales[Gross ($)])").unwrap();
    wb.set("Ledger", "C5", "=AVERAGE(Sales[Fee''Rate])")
        .unwrap();
    wb.set("Ledger", "D5", "=SUBTOTAL(109, Sales[Net])")
        .unwrap();

    wb.define_table(
        "Ledger",
        "Sales",
        "A1:D5",
        &["Desk", "Gross ($)", "Fee'Rate", "Net"],
        true,
        true,
    )
    .unwrap();

    wb.set("Ledger", "F1", "=Sales[[#Headers],[Gross ($)]]")
        .unwrap();
    wb.set("Ledger", "F2", "=Sales[[#Totals],[Net]]").unwrap();
    wb.set("Ledger", "F3", "=COUNTA(Sales[#All])").unwrap();
    wb.set("Ledger", "F4", "=COUNTA(Sales[#Data])").unwrap();
    wb.set("Ledger", "F5", "=SUM(Sales[[Gross ($)]:[Net]])")
        .unwrap();

    assert_num_close(wb.get("Ledger", "D2").unwrap(), 900.0, 1e-9, "Row1 Net");
    assert_num_close(wb.get("Ledger", "D3").unwrap(), 1900.0, 1e-9, "Row2 Net");
    assert_num_close(wb.get("Ledger", "D4").unwrap(), 1380.0, 1e-9, "Row3 Net");
    assert_num_close(
        wb.get("Ledger", "B5").unwrap(),
        4500.0,
        1e-9,
        "Totals Gross",
    );
    assert_num_close(wb.get("Ledger", "D5").unwrap(), 4180.0, 1e-9, "Totals Net");
    assert_eq!(
        wb.get("Ledger", "F1").unwrap(),
        CellValue::Text("Gross ($)".to_owned())
    );
    assert_num_close(wb.get("Ledger", "F2").unwrap(), 4180.0, 1e-9, "#Totals Net");
    assert_eq!(wb.get("Ledger", "F3").unwrap(), CellValue::Number(20.0));
    assert_eq!(wb.get("Ledger", "F4").unwrap(), CellValue::Number(12.0));
    assert_num_close(
        wb.get("Ledger", "F5").unwrap(),
        4500.0 + 0.23 + 4180.0,
        1e-9,
        "Column span sum",
    );

    let encoded = wb.to_xlsx_bytes();
    let mut reloaded = WorkbookEngine::from_xlsx_bytes(&encoded).expect("reload table workbook");
    assert_num_close(
        reloaded.get("Ledger", "F2").unwrap(),
        4180.0,
        1e-9,
        "Reloaded #Totals Net",
    );
    reloaded.set("Ledger", "B2", 3000.0).unwrap();
    assert_num_close(
        reloaded.get("Ledger", "D2").unwrap(),
        2700.0,
        1e-9,
        "Recalculated Table #This Row after OOXML round-trip",
    );
    assert_num_close(
        reloaded.get("Ledger", "F2").unwrap(),
        5980.0,
        1e-9,
        "Recalculated Table #Totals after OOXML round-trip",
    );

    wb.add_sheet("SciBond");
    wb.set(
        "SciBond",
        "A1",
        "=ACCRINT(DATE(2025,7,1), DATE(2026,7,1), DATE(2026,4,1), 0.08, 10000, 2, 0, TRUE)",
    )
    .unwrap();
    wb.set(
        "SciBond",
        "A2",
        "=ACCRINT(DATE(2025,7,1), DATE(2026,7,1), DATE(2026,4,1), 0.08, 10000, 2, 0, FALSE)",
    )
    .unwrap();
    wb.set(
        "SciBond",
        "A3",
        "=ACCRINTM(DATE(2026,4,1), DATE(2026,6,15), 0.1, 1000, 3)",
    )
    .unwrap();
    wb.set(
        "SciBond",
        "A4",
        "=PRICE(DATE(2026,2,15), DATE(2035,11,15), 0.0575, 0.065, 100, 2, 0)",
    )
    .unwrap();
    wb.set(
        "SciBond",
        "A5",
        "=YIELD(DATE(2026,2,15), DATE(2035,11,15), 0.0575, A4, 100, 2, 0)",
    )
    .unwrap();

    assert_num_close(
        wb.get("SciBond", "A1").unwrap(),
        600.0,
        1e-9,
        "ACCRINT TRUE",
    );
    assert_num_close(
        wb.get("SciBond", "A2").unwrap(),
        200.0,
        1e-9,
        "ACCRINT FALSE",
    );
    assert_num_close(
        wb.get("SciBond", "A3").unwrap(),
        1000.0 * 0.1 * (75.0 / 365.0),
        1e-9,
        "ACCRINTM Act/365",
    );
    assert_num_close(
        wb.get("SciBond", "A5").unwrap(),
        0.065,
        1e-6,
        "PRICE->YIELD inverse",
    );

    wb.set("SciBond", "B1", "=BESSELI(1.5, 1)").unwrap();
    wb.set("SciBond", "B2", "=BESSELJ(1.5, 1)").unwrap();
    wb.set("SciBond", "B3", "=BESSELK(1.5, 1)").unwrap();
    wb.set("SciBond", "B4", "=BESSELY(2.5, 1)").unwrap();
    wb.set("SciBond", "B5", "=BESSELK(3.5, 0)").unwrap();
    wb.set("SciBond", "B6", "=BESSELK(10, 1)").unwrap();

    assert_num_close(
        wb.get("SciBond", "B1").unwrap(),
        0.981_666_428,
        1e-7,
        "BESSELI",
    );
    assert_num_close(
        wb.get("SciBond", "B2").unwrap(),
        0.557_936_508,
        1e-7,
        "BESSELJ",
    );
    assert_num_close(
        wb.get("SciBond", "B3").unwrap(),
        0.277_387_800,
        1e-7,
        "BESSELK small",
    );
    assert_num_close(
        wb.get("SciBond", "B4").unwrap(),
        0.145_918_138,
        1e-7,
        "BESSELY",
    );
    assert_num_close(
        wb.get("SciBond", "B5").unwrap(),
        0.019_598_897,
        1e-8,
        "BESSELK large K0",
    );
    assert_num_close(
        wb.get("SciBond", "B6").unwrap(),
        1.864_877_345e-5,
        1e-11,
        "BESSELK large K1",
    );

    wb.set(
        "SciBond",
        "C1",
        "=NORM.S.INV(NORM.S.DIST(1.64485362695147, TRUE))",
    )
    .unwrap();
    wb.set("SciBond", "C2", "=T.INV.2T(0.05, 10)").unwrap();
    wb.set("SciBond", "C3", "=T.INV(0, 1)").unwrap();
    wb.set(
        "SciBond",
        "C4",
        "=BETA.INV(BETA.DIST(0.42, 2.5, 4.0, TRUE), 2.5, 4.0)",
    )
    .unwrap();
    wb.set(
        "SciBond",
        "C5",
        "=GAMMA.INV(GAMMA.DIST(7.5, 3.0, 2.0, TRUE), 3.0, 2.0)",
    )
    .unwrap();
    wb.set("SciBond", "C6", "=F.INV.RT(F.DIST.RT(3.25, 5, 12), 5, 12)")
        .unwrap();
    wb.set(
        "SciBond",
        "C7",
        "=CHISQ.INV.RT(CHISQ.DIST.RT(9.487729, 4), 4)",
    )
    .unwrap();

    assert_num_close(
        wb.get("SciBond", "C1").unwrap(),
        1.644_853_627,
        1e-7,
        "NORM.S.INV",
    );
    assert_num_close(
        wb.get("SciBond", "C2").unwrap(),
        2.228_138_852,
        1e-7,
        "T.INV.2T",
    );
    assert_eq!(
        wb.get("SciBond", "C3").unwrap(),
        CellValue::Error(CalcError::DivZero)
    );
    assert_num_close(wb.get("SciBond", "C4").unwrap(), 0.42, 1e-7, "BETA.INV");
    assert_num_close(wb.get("SciBond", "C5").unwrap(), 7.5, 1e-7, "GAMMA.INV");
    assert_num_close(wb.get("SciBond", "C6").unwrap(), 3.25, 1e-7, "F.INV.RT");
    assert_num_close(
        wb.get("SciBond", "C7").unwrap(),
        9.487_729,
        1e-6,
        "CHISQ.INV.RT",
    );

    wb.set(
        "SciBond",
        "D1",
        r#"=REGEXTEST("INV-2026-0042", "^INV-\d{4}-\d{4}$")"#,
    )
    .unwrap();
    wb.set(
        "SciBond",
        "D2",
        r#"=REGEXEXTRACT("Bond_8.25pct", "[0-9]+\.[0-9]+")"#,
    )
    .unwrap();
    wb.set(
        "SciBond",
        "D3",
        r#"=REGEXREPLACE("A-100 B-200", "(\w)-(\d+)", "$2:$1")"#,
    )
    .unwrap();

    assert_eq!(wb.get("SciBond", "D1").unwrap(), CellValue::Bool(true));
    assert_eq!(
        wb.get("SciBond", "D2").unwrap(),
        CellValue::Text("8.25".to_owned())
    );
    assert_eq!(
        wb.get("SciBond", "D3").unwrap(),
        CellValue::Text("100:A 200:B".to_owned())
    );
}

#[test]
fn phase5_database_multi_criteria_lu_matrix_and_array_wrapping() {
    let mut wb = WorkbookEngine::new("Phase5");

    wb.set("Phase5", "A1", "Tree").unwrap();
    wb.set("Phase5", "B1", "Height").unwrap();
    wb.set("Phase5", "C1", "Age").unwrap();
    wb.set("Phase5", "D1", "Yield").unwrap();

    let db_rows: &[(&str, f64, f64, f64)] = &[
        ("Apple", 18.0, 20.0, 14.0),
        ("Pear", 12.0, 12.0, 10.0),
        ("Cherry", 13.0, 14.0, 9.0),
        ("Apple", 14.0, 15.0, 10.0),
        ("Pear", 9.0, 8.0, 8.0),
        ("Apple", 8.0, 9.0, 6.0),
    ];
    for (i, &(tree, h, age, y)) in db_rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Phase5", (r, 1), tree).unwrap();
        wb.set("Phase5", (r, 2), h).unwrap();
        wb.set("Phase5", (r, 3), age).unwrap();
        wb.set("Phase5", (r, 4), y).unwrap();
    }

    wb.set("Phase5", "F1", "Tree").unwrap();
    wb.set("Phase5", "G1", "Height").unwrap();
    wb.set("Phase5", "H1", "Height").unwrap();
    wb.set(
        "Phase5",
        "F2",
        CellInput::Value(CellValue::Text("=Apple".to_owned())),
    )
    .unwrap();
    wb.set("Phase5", "G2", ">10").unwrap();
    wb.set("Phase5", "H2", "<16").unwrap();
    wb.set("Phase5", "F3", "Pear").unwrap();
    wb.set("Phase5", "G3", ">=12").unwrap();

    wb.set("Phase5", "J1", "=DCOUNT(A1:D7, \"Age\", F1:H3)")
        .unwrap();
    wb.set("Phase5", "J2", "=DSUM(A1:D7, \"Yield\", F1:H3)")
        .unwrap();
    wb.set("Phase5", "J3", "=DGET(A1:D7, \"Yield\", F1:H2)")
        .unwrap();
    wb.set("Phase5", "J4", "=DGET(A1:D7, \"Yield\", F1:H3)")
        .unwrap();
    wb.set("Phase5", "J5", "=DSTDEV(A1:D7, 4, F1:F2)").unwrap();
    wb.set("Phase5", "J6", "=DSUM(A1:D7, 5, F1:H3)").unwrap();

    assert_eq!(wb.get("Phase5", "J1").unwrap(), CellValue::Number(2.0));
    assert_eq!(wb.get("Phase5", "J2").unwrap(), CellValue::Number(20.0));
    assert_eq!(wb.get("Phase5", "J3").unwrap(), CellValue::Number(10.0));
    assert_eq!(
        wb.get("Phase5", "J4").unwrap(),
        CellValue::Error(CalcError::Num)
    );
    assert_num_close(wb.get("Phase5", "J5").unwrap(), 4.0, 1e-12, "DSTDEV Apple");
    assert_eq!(
        wb.get("Phase5", "J6").unwrap(),
        CellValue::Error(CalcError::Value)
    );

    wb.set("Phase5", "F5", "").unwrap();
    wb.set("Phase5", "F6", "=D2>AVERAGE($D$2:$D$7)").unwrap();
    wb.set("Phase5", "J7", "=DSUM(A1:D7, \"Yield\", F5:F6)")
        .unwrap();
    assert_eq!(wb.get("Phase5", "J7").unwrap(), CellValue::Number(34.0));

    wb.add_sheet("MatrixWrap");
    let mat = [[4.0, 2.0, 1.0], [2.0, 5.0, 2.0], [1.0, 2.0, 4.0]];
    for r in 0..3 {
        for c in 0..3 {
            wb.set("MatrixWrap", ((r as u32) + 1, (c as u16) + 1), mat[r][c])
                .unwrap();
        }
    }
    wb.set("MatrixWrap", "E1", "=MDETERM(A1:C3)").unwrap();
    wb.set("MatrixWrap", "A5", "=MINVERSE(A1:C3)").unwrap();
    wb.set("MatrixWrap", "E5", "=MMULT(A1:C3, _xlfn.ANCHORARRAY(A5))")
        .unwrap();
    wb.set("MatrixWrap", "I5", "=MUNIT(3)").unwrap();

    assert_num_close(
        wb.get("MatrixWrap", "E1").unwrap(),
        51.0,
        1e-11,
        "MDETERM 3x3",
    );
    for r in 0..3u32 {
        for c in 0..3u16 {
            let prod = wb.get("MatrixWrap", (5 + r, 5 + c)).unwrap();
            let ident = wb.get("MatrixWrap", (5 + r, 9 + c)).unwrap();
            let exp = if r as u16 == c { 1.0 } else { 0.0 };
            assert_num_close(prod, exp, 1e-12, "MMULT(A, A^-1)");
            assert_num_close(ident, exp, 1e-12, "MUNIT(3)");
        }
    }

    wb.set("MatrixWrap", "A10", "=SEQUENCE(1, 7, 10, 10)")
        .unwrap();
    wb.set("MatrixWrap", "A12", "=WRAPROWS(A10#, 3, 0)")
        .unwrap();
    wb.set("MatrixWrap", "E12", "=WRAPCOLS(A10#, 3)").unwrap();
    wb.set("MatrixWrap", "J12", "=CHOOSECOLS(A12#, -1, 1)")
        .unwrap();
    wb.set("MatrixWrap", "M12", "=A1:C3 B1:B3").unwrap();

    assert_eq!(
        wb.get("MatrixWrap", "A12").unwrap(),
        CellValue::Number(10.0)
    );
    assert_eq!(
        wb.get("MatrixWrap", "C12").unwrap(),
        CellValue::Number(30.0)
    );
    assert_eq!(
        wb.get("MatrixWrap", "A14").unwrap(),
        CellValue::Number(70.0)
    );
    assert_eq!(wb.get("MatrixWrap", "B14").unwrap(), CellValue::Number(0.0));
    assert_eq!(wb.get("MatrixWrap", "C14").unwrap(), CellValue::Number(0.0));

    assert_eq!(
        wb.get("MatrixWrap", "E12").unwrap(),
        CellValue::Number(10.0)
    );
    assert_eq!(
        wb.get("MatrixWrap", "E14").unwrap(),
        CellValue::Number(30.0)
    );
    assert_eq!(
        wb.get("MatrixWrap", "G12").unwrap(),
        CellValue::Number(70.0)
    );
    assert_eq!(
        wb.get("MatrixWrap", "G13").unwrap(),
        CellValue::Error(CalcError::NotAvailable)
    );

    assert_eq!(
        wb.get("MatrixWrap", "J12").unwrap(),
        CellValue::Number(30.0)
    );
    assert_eq!(
        wb.get("MatrixWrap", "K12").unwrap(),
        CellValue::Number(10.0)
    );
    assert_eq!(wb.get("MatrixWrap", "M12").unwrap(), CellValue::Number(2.0));
    assert_eq!(wb.get("MatrixWrap", "M13").unwrap(), CellValue::Number(5.0));
    assert_eq!(wb.get("MatrixWrap", "M14").unwrap(), CellValue::Number(2.0));
}
