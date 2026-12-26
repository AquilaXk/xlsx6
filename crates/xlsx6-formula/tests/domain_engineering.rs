#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use xlsx6_formula::fn_registry::{list_functions_in_domain, FnDomain};
use xlsx6_formula::{evaluate_expr, parse_formula};
use xlsx6_grid::{CalcError, CellValue, SparseSheet};

fn eval(f: &str) -> CellValue {
    let sheet = SparseSheet::new("Eng");
    let ast = parse_formula(f).unwrap_or_else(|e| panic!("parse failed for {f}: {e:?}"));
    evaluate_expr(&ast, &sheet)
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

fn assert_txt(actual: CellValue, expected: &str, ctx: &str) {
    assert_eq!(actual, CellValue::Text(expected.to_owned()), "{ctx}");
}

#[test]
fn engineering_all_54_functions_exact_and_analytical_oracle() {
    let mut exercised = BTreeSet::new();

    // Numeric results (Bessel, Bitwise, Radix-to-Dec, Error functions, Step/Delta, Convert, Complex scalars)
    let num_cases: &[(&str, &str, f64, f64)] = &[
        // Bessel functions (verified against DLMF / Abramowitz & Stegun)
        ("BESSELI", "=BESSELI(1.5,1)", 0.9816664285, 1e-6),
        ("BESSELI", "=BESSELI(0,0)", 1.0, 1e-12),
        ("BESSELJ", "=BESSELJ(1.9,2)", 0.3299257287, 1e-6),
        ("BESSELJ", "=BESSELJ(0,0)", 1.0, 1e-12),
        ("BESSELK", "=BESSELK(1.5,1)", 0.2773878038, 1e-6),
        ("BESSELY", "=BESSELY(2.5,1)", 0.1459181380, 1e-6),
        // Radix -> decimal (including 10-bit two's complement negative numbers)
        ("BIN2DEC", "=BIN2DEC(\"1100100\")", 100.0, 1e-12),
        ("BIN2DEC", "=BIN2DEC(\"1111111111\")", -1.0, 1e-12),
        ("HEX2DEC", "=HEX2DEC(\"A5\")", 165.0, 1e-12),
        ("HEX2DEC", "=HEX2DEC(\"FFFFFFFFFF\")", -1.0, 1e-12),
        ("OCT2DEC", "=OCT2DEC(\"54\")", 44.0, 1e-12),
        ("OCT2DEC", "=OCT2DEC(\"7777777533\")", -165.0, 1e-12),
        // Bitwise ops
        ("BITAND", "=BITAND(13,25)", 9.0, 1e-12),
        ("BITOR", "=BITOR(23,10)", 31.0, 1e-12),
        ("BITXOR", "=BITXOR(5,3)", 6.0, 1e-12),
        ("BITLSHIFT", "=BITLSHIFT(4,2)", 16.0, 1e-12),
        ("BITRSHIFT", "=BITRSHIFT(13,2)", 3.0, 1e-12),
        // Unit conversion across length, mass, temperature, energy, speed, bytes
        ("CONVERT", "=CONVERT(1,\"m\",\"cm\")", 100.0, 1e-9),
        ("CONVERT", "=CONVERT(68,\"F\",\"C\")", 20.0, 1e-9),
        ("CONVERT", "=CONVERT(0,\"C\",\"K\")", 273.15, 1e-9),
        ("CONVERT", "=CONVERT(1,\"lbm\",\"g\")", 453.59237, 1e-5),
        ("CONVERT", "=CONVERT(1,\"mi\",\"km\")", 1.609344, 1e-6),
        // Delta & Heaviside step
        ("DELTA", "=DELTA(5,5)", 1.0, 1e-12),
        ("DELTA", "=DELTA(5,4)", 0.0, 1e-12),
        ("DELTA", "=DELTA(0)", 1.0, 1e-12),
        ("GESTEP", "=GESTEP(5,4)", 1.0, 1e-12),
        ("GESTEP", "=GESTEP(3,4)", 0.0, 1e-12),
        ("GESTEP", "=GESTEP(-1)", 0.0, 1e-12),
        // Gauss error functions
        ("ERF", "=ERF(0.745)", 0.7079289200, 1e-6),
        ("ERF", "=ERF(0,1)", 0.8427007929, 1e-6),
        ("ERF.PRECISE", "=ERF.PRECISE(0.745)", 0.7079289200, 1e-6),
        ("ERFC", "=ERFC(1)", 0.1572992071, 1e-6),
        ("ERFC.PRECISE", "=ERFC.PRECISE(1)", 0.1572992071, 1e-6),
        // Complex scalar extractors
        ("IMREAL", "=IMREAL(\"6-9i\")", 6.0, 1e-12),
        ("IMAGINARY", "=IMAGINARY(\"6-9i\")", -9.0, 1e-12),
        ("IMABS", "=IMABS(\"3+4i\")", 5.0, 1e-12),
        ("IMARGUMENT", "=IMARGUMENT(\"3+4i\")", 0.9272952180, 1e-7),
    ];

    for &(fn_name, formula, expected, tol) in num_cases {
        exercised.insert(fn_name);
        assert_num(eval(formula), expected, tol, formula);
    }

    // String radix conversions & exact complex formatting
    let txt_cases: &[(&str, &str, &str)] = &[
        ("BIN2HEX", "=BIN2HEX(\"11111011\",4)", "00FB"),
        ("BIN2OCT", "=BIN2OCT(\"1001\",3)", "011"),
        ("DEC2BIN", "=DEC2BIN(9,4)", "1001"),
        ("DEC2BIN", "=DEC2BIN(-1)", "1111111111"),
        ("DEC2HEX", "=DEC2HEX(100,4)", "0064"),
        ("DEC2OCT", "=DEC2OCT(58,3)", "072"),
        ("HEX2BIN", "=HEX2BIN(\"F\",8)", "00001111"),
        ("HEX2OCT", "=HEX2OCT(\"F\",3)", "017"),
        ("OCT2BIN", "=OCT2BIN(\"3\",3)", "011"),
        ("OCT2HEX", "=OCT2HEX(\"100\",4)", "0040"),
        ("COMPLEX", "=COMPLEX(3,4)", "3+4i"),
        ("COMPLEX", "=COMPLEX(3,-4,\"j\")", "3-4j"),
        ("IMCONJUGATE", "=IMCONJUGATE(\"3+4i\")", "3-4i"),
    ];
    for &(fn_name, formula, expected) in txt_cases {
        exercised.insert(fn_name);
        assert_txt(eval(formula), expected, formula);
    }

    // Complex arithmetic & transcendental functions verified via IMREAL / IMAGINARY
    let complex_cases: &[(&str, &str, f64, f64, f64)] = &[
        ("IMSUM", "IMSUM(\"3+4i\",\"5-3i\")", 8.0, 1.0, 1e-9),
        ("IMSUB", "IMSUB(\"13+4i\",\"5+3i\")", 8.0, 1.0, 1e-9),
        (
            "IMPRODUCT",
            "IMPRODUCT(\"3+4i\",\"5-3i\")",
            27.0,
            11.0,
            1e-9,
        ),
        ("IMDIV", "IMDIV(\"-238+240i\",\"10+24i\")", 5.0, 12.0, 1e-9),
        ("IMPOWER", "IMPOWER(\"2+3i\",3)", -46.0, 9.0, 1e-7),
        (
            "IMSQRT",
            "IMSQRT(\"1+i\")",
            1.0986841135,
            0.4550898606,
            1e-6,
        ),
        ("IMEXP", "IMEXP(\"1+i\")", 1.4686939399, 2.2873552872, 1e-6),
        ("IMLN", "IMLN(\"3+4i\")", 1.6094379124, 0.9272952180, 1e-6),
        (
            "IMLOG10",
            "IMLOG10(\"3+4i\")",
            0.6989700043,
            0.4027191963,
            1e-6,
        ),
        (
            "IMLOG2",
            "IMLOG2(\"3+4i\")",
            2.3219280949,
            1.3378042125,
            1e-6,
        ),
        (
            "IMSIN",
            "IMSIN(\"4+3i\")",
            -7.6192317203,
            -6.5481200409,
            1e-6,
        ),
        ("IMCOS", "IMCOS(\"1+i\")", 0.8337300251, -0.9888977058, 1e-6),
        ("IMTAN", "IMTAN(\"1+i\")", 0.2717525853, 1.0839233273, 1e-6),
        (
            "IMCOT",
            "IMCOT(\"4+3i\")",
            0.0049011824,
            -0.9992669278,
            1e-6,
        ),
        (
            "IMSEC",
            "IMSEC(\"4+3i\")",
            -0.0652940279,
            -0.0752249603,
            1e-6,
        ),
        (
            "IMCSC",
            "IMCSC(\"4+3i\")",
            -0.0754898329,
            0.0648774714,
            1e-6,
        ),
        (
            "IMSINH",
            "IMSINH(\"4+3i\")",
            -27.0168132580,
            3.8537380379,
            1e-6,
        ),
        (
            "IMCOSH",
            "IMCOSH(\"4+3i\")",
            -27.0349456031,
            3.8511533348,
            1e-6,
        ),
        (
            "IMSECH",
            "IMSECH(\"4+3i\")",
            -0.0362534969,
            -0.0051643446,
            1e-6,
        ),
        (
            "IMCSCH",
            "IMCSCH(\"4+3i\")",
            -0.0362758896,
            -0.0051744732,
            1e-6,
        ),
        (
            "IMTANH",
            "IMTANH(\"1+2i\")",
            1.1667362572,
            -0.2434582012,
            1e-6,
        ),
        (
            "IMCOTH",
            "IMCOTH(\"1+2i\")",
            0.8213297975,
            0.1713836129,
            1e-6,
        ),
        (
            "IMLOG",
            "IMLOG(\"3+4i\", 2)",
            2.3219280949,
            1.3378042125,
            1e-6,
        ),
    ];

    for &(fn_name, expr, exp_re, exp_im, tol) in complex_cases {
        exercised.insert(fn_name);
        let re_f = format!("=IMREAL({expr})");
        let im_f = format!("=IMAGINARY({expr})");
        assert_num(eval(&re_f), exp_re, tol, &re_f);
        assert_num(eval(&im_f), exp_im, tol, &im_f);
    }

    let missing: Vec<&str> = list_functions_in_domain(FnDomain::Engineering)
        .into_iter()
        .map(|m| m.canonical)
        .filter(|name| !exercised.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "unexercised Engineering catalog functions: {missing:?}"
    );
}

#[test]
fn engineering_domain_bounds_and_error_propagation() {
    let err_cases = [
        ("=BIN2DEC(\"102\")", CalcError::Num),
        ("=DEC2BIN(512)", CalcError::Num),
        ("=DEC2BIN(-513)", CalcError::Num),
        ("=BITAND(-1,5)", CalcError::Num),
        ("=BITLSHIFT(1,54)", CalcError::Num),
        ("=CONVERT(1,\"m\",\"g\")", CalcError::NotAvailable),
        ("=IMDIV(\"1+i\",\"0\")", CalcError::Num),
        ("=IMARGUMENT(\"0\")", CalcError::DivZero),
        ("=BESSELK(0,0)", CalcError::Num),
        ("=BESSELY(-1,0)", CalcError::Num),
        ("=COMPLEX(1,2,\"x\")", CalcError::Value),
        ("=ERF(#DIV/0!)", CalcError::DivZero),
    ];
    for (formula, expected) in err_cases {
        assert_eq!(
            eval(formula),
            CellValue::Error(expected),
            "expected {expected:?} for {formula}"
        );
    }
}
