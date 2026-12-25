#![forbid(unsafe_code)]

use xlsx6_formula::{
    audit_expr, diagnose_formula_syntax, fold_constant_arithmetic,
    formula_directly_references_cell, lint_formula_expr, lookup_modern_replacement,
    modernize_legacy_functions, parse_formula, parse_or_preserve_raw_formula, stringify_formula_a1,
    FormulaLintCode, FormulaParseStatus, FormulaSyntaxErrorKind, LEGACY_TO_MODERN_FN_MAP,
};
use xlsx6_grid::{CellAddr, SheetId};

#[test]
fn invalid_formula_diagnostics_preserve_verbatim_source() {
    let cases = [
        ("=", FormulaSyntaxErrorKind::EmptyFormula),
        ("=   ", FormulaSyntaxErrorKind::EmptyFormula),
        (
            "=\"unterminated",
            FormulaSyntaxErrorKind::UnclosedStringLiteral,
        ),
        ("='Sheet 1!A1", FormulaSyntaxErrorKind::UnclosedSheetQuote),
        ("=SUM(A1:A5", FormulaSyntaxErrorKind::UnmatchedOpenParen),
        ("=SUM(A1:A5))", FormulaSyntaxErrorKind::UnmatchedCloseParen),
        ("=1,2}", FormulaSyntaxErrorKind::UnmatchedCloseBrace),
        (
            "=Table1[[Sales]",
            FormulaSyntaxErrorKind::UnmatchedOpenBracket,
        ),
        (
            "=Table1[Sales]]",
            FormulaSyntaxErrorKind::UnmatchedCloseBracket,
        ),
        ("=A1+B1+", FormulaSyntaxErrorKind::TrailingBinaryOperator),
        ("=A1*B1/", FormulaSyntaxErrorKind::TrailingBinaryOperator),
    ];

    for (raw, expected_kind) in cases {
        let diag = diagnose_formula_syntax(raw)
            .unwrap_or_else(|| panic!("expected syntax diagnostic for '{raw}'"));
        assert_eq!(diag.kind, expected_kind, "raw='{raw}'");

        match parse_or_preserve_raw_formula(raw) {
            FormulaParseStatus::InvalidRaw {
                raw_source,
                diagnostic,
            } => {
                assert_eq!(raw_source, raw);
                assert_eq!(diagnostic.kind, expected_kind);
            }
            other => panic!("expected InvalidRaw for '{raw}', got {other:?}"),
        }
    }
}

#[test]
fn legacy_compatibility_linter_and_modernizer_covers_full_table() {
    assert!(!LEGACY_TO_MODERN_FN_MAP.is_empty());
    let auto_modernized = [
        "CONCATENATE",
        "MODE",
        "STDEV",
        "STDEVP",
        "VAR",
        "VARP",
        "COVAR",
        "CHITEST",
        "FTEST",
        "TTEST",
        "ZTEST",
        "PERCENTILE",
        "QUARTILE",
        "RANK",
        "CRITBINOM",
        "NORMSINV",
        "NORMINV",
        "GAMMAINV",
        "LOGINV",
        "CONFIDENCE",
    ];
    for &(legacy, modern) in LEGACY_TO_MODERN_FN_MAP {
        assert_eq!(lookup_modern_replacement(legacy), Some(modern));
        let src = format!("={legacy}(A1,A2)");
        let ast = parse_formula(&src).unwrap();
        let lints = lint_formula_expr(&ast);
        let expected_lint = if legacy == "CONCATENATE" {
            FormulaLintCode::ConcatenatePreferConcat
        } else {
            FormulaLintCode::DeprecatedCompatibilityFunction
        };
        assert!(
            lints.iter().any(|l| l.code == expected_lint),
            "expected {expected_lint:?} lint for {legacy}"
        );
        let modernized = modernize_legacy_functions(&ast);
        if auto_modernized.contains(&legacy) {
            assert_eq!(
                stringify_formula_a1(&modernized),
                format!("={modern}(A1,A2)")
            );
        } else {
            assert_eq!(stringify_formula_a1(&modernized), src);
        }
    }
}

#[test]
fn algebraic_constant_folder_and_static_audit_lint_rules() {
    let fold_cases = [
        ("=1+2*3", "=7"),
        ("=2^10", "=1024"),
        ("=\"Hello, \"&\"xlsx6\"", "=\"Hello, xlsx6\""),
        ("=50%*200", "=100"),
        ("=10/0", "=#DIV/0!"),
        ("=A1+(4*5)", "=A1+20"),
    ];
    for (src, expected) in fold_cases {
        let ast = parse_formula(src).unwrap();
        let folded = fold_constant_arithmetic(&ast);
        assert_eq!(stringify_formula_a1(&folded), expected, "fold '{src}'");
    }

    let resolve = |n: &str| {
        if n.eq_ignore_ascii_case("Data") {
            Some(SheetId(1))
        } else {
            None
        }
    };
    let ast = parse_formula("=LET(unused,10,x,5,LET(x,20,IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,VLOOKUP(A1,Data!B2:D20,2)+VLOOKUP(A1,B:D,2,FALSE)+RAND()+(A1+B1=0.3)+(10/0)+(--A1)+((B1))+SUM(1,,3)+#REF!+B5#,0),0),0),0),0),0)+x))").unwrap();
    let rep = audit_expr(&ast, SheetId(0), &resolve);
    assert!(rep.is_volatile);
    assert!(rep.uses_dynamic_array_fns);
    assert!(rep.contains_ref_error_literal);
    assert!(rep.referenced_sheets.contains("Data"));
    assert!(formula_directly_references_cell(
        &ast,
        SheetId(0),
        SheetId(1),
        CellAddr::from_a1("C10").unwrap(),
        &resolve
    ));

    let lints = lint_formula_expr(&ast);
    for expected_code in [
        FormulaLintCode::UnusedLetBinding,
        FormulaLintCode::ShadowedLetOrLambdaBinding,
        FormulaLintCode::DeepNestedConditional,
        FormulaLintCode::ApproximateLookupDefaultOmitted,
        FormulaLintCode::UnanchoredLookupTableRange,
        FormulaLintCode::FullColumnExactLookup,
        FormulaLintCode::VolatileFunctionInExpression,
        FormulaLintCode::FloatingPointDirectEquality,
        FormulaLintCode::DivisionByLiteralZero,
        FormulaLintCode::RedundantDoubleNegation,
        FormulaLintCode::RedundantParentheses,
        FormulaLintCode::EmptyFunctionArgument,
        FormulaLintCode::BrokenReferenceErrorLiteral,
    ] {
        assert!(
            lints.iter().any(|l| l.code == expected_code),
            "missing lint {expected_code:?}"
        );
    }
}
