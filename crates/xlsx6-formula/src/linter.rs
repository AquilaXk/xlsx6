use crate::ast::{BinOp, Expr, SheetQual};
use crate::fn_registry::lookup_fn_meta;
use crate::stringify::stringify_formula_a1;
use std::collections::HashSet;
use xlsx6_grid::CalcError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormulaLintCode {
    DeprecatedCompatibilityFunction,
    UnanchoredLookupTableRange,
    ApproximateLookupDefaultOmitted,
    FullColumnExactLookup,
    VolatileFunctionInExpression,
    DeepNestedConditional,
    FloatingPointDirectEquality,
    DivisionByLiteralZero,
    RedundantDoubleNegation,
    RedundantParentheses,
    UnusedLetBinding,
    ShadowedLetOrLambdaBinding,
    EmptyFunctionArgument,
    BrokenReferenceErrorLiteral,
    ConcatenatePreferConcat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaLintFinding {
    pub code: FormulaLintCode,
    pub function_context: Option<String>,
    pub detail: String,
}

pub static LEGACY_TO_MODERN_FN_MAP: &[(&str, &str)] = &[
    ("BETADIST", "BETA.DIST"),
    ("BETAINV", "BETA.INV"),
    ("BINOMDIST", "BINOM.DIST"),
    ("CHIDIST", "CHISQ.DIST.RT"),
    ("CHIINV", "CHISQ.INV.RT"),
    ("CHITEST", "CHISQ.TEST"),
    ("CONCATENATE", "CONCAT"),
    ("CONFIDENCE", "CONFIDENCE.NORM"),
    ("COVAR", "COVARIANCE.P"),
    ("CRITBINOM", "BINOM.INV"),
    ("EXPONDIST", "EXPON.DIST"),
    ("FDIST", "F.DIST.RT"),
    ("FINV", "F.INV.RT"),
    ("FTEST", "F.TEST"),
    ("GAMMADIST", "GAMMA.DIST"),
    ("GAMMAINV", "GAMMA.INV"),
    ("HYPGEOMDIST", "HYPGEOM.DIST"),
    ("LOGINV", "LOGNORM.INV"),
    ("LOGNORMDIST", "LOGNORM.DIST"),
    ("MODE", "MODE.SNGL"),
    ("NEGBINOMDIST", "NEGBINOM.DIST"),
    ("NORMDIST", "NORM.DIST"),
    ("NORMINV", "NORM.INV"),
    ("NORMSDIST", "NORM.S.DIST"),
    ("NORMSINV", "NORM.S.INV"),
    ("PERCENTILE", "PERCENTILE.INC"),
    ("PERCENTRANK", "PERCENTRANK.INC"),
    ("POISSON", "POISSON.DIST"),
    ("QUARTILE", "QUARTILE.INC"),
    ("RANK", "RANK.EQ"),
    ("STDEV", "STDEV.S"),
    ("STDEVP", "STDEV.P"),
    ("TDIST", "T.DIST.2T"),
    ("TINV", "T.INV.2T"),
    ("TTEST", "T.TEST"),
    ("VAR", "VAR.S"),
    ("VARP", "VAR.P"),
    ("WEIBULL", "WEIBULL.DIST"),
    ("ZTEST", "Z.TEST"),
];

pub fn lookup_modern_replacement(fn_name: &str) -> Option<&'static str> {
    let up = fn_name.trim().to_ascii_uppercase();
    LEGACY_TO_MODERN_FN_MAP
        .iter()
        .find(|&&(old, _)| old == up)
        .map(|&(_, modern)| modern)
}

pub fn modernize_legacy_functions(expr: &Expr) -> Expr {
    match expr {
        Expr::Call(name, args) => {
            let up = name.to_ascii_uppercase();
            let rewritten_args: Vec<Expr> = args.iter().map(modernize_legacy_functions).collect();
            if up == "CONCATENATE"
                || up == "MODE"
                || up == "STDEV"
                || up == "STDEVP"
                || up == "VAR"
                || up == "VARP"
                || up == "COVAR"
                || up == "CHITEST"
                || up == "FTEST"
                || up == "TTEST"
                || up == "ZTEST"
                || up == "PERCENTILE"
                || up == "QUARTILE"
                || up == "RANK"
                || up == "CRITBINOM"
                || up == "NORMSINV"
                || up == "NORMINV"
                || up == "GAMMAINV"
                || up == "LOGINV"
                || up == "CONFIDENCE"
            {
                if let Some(modern) = lookup_modern_replacement(&up) {
                    return Expr::Call(modern.to_owned(), rewritten_args);
                }
            }
            Expr::Call(name.clone(), rewritten_args)
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| r.iter().map(modernize_legacy_functions).collect())
                .collect(),
        ),
        Expr::RefUnion(items) => {
            Expr::RefUnion(items.iter().map(modernize_legacy_functions).collect())
        }
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(modernize_legacy_functions(a)),
            Box::new(modernize_legacy_functions(b)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(modernize_legacy_functions(a)),
            Box::new(modernize_legacy_functions(b)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(modernize_legacy_functions(a))),
        Expr::ImplicitIntersect(a) => {
            Expr::ImplicitIntersect(Box::new(modernize_legacy_functions(a)))
        }
        Expr::UnaryNeg(a) => Expr::UnaryNeg(Box::new(modernize_legacy_functions(a))),
        Expr::UnaryPlus(a) => Expr::UnaryPlus(Box::new(modernize_legacy_functions(a))),
        Expr::Percent(a) => Expr::Percent(Box::new(modernize_legacy_functions(a))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(modernize_legacy_functions(a)),
            Box::new(modernize_legacy_functions(b)),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(modernize_legacy_functions(head)),
            args.iter().map(modernize_legacy_functions).collect(),
        ),
        other => other.clone(),
    }
}

pub fn lint_formula_expr(expr: &Expr) -> Vec<FormulaLintFinding> {
    let mut findings = Vec::new();
    let active_bindings = HashSet::new();
    lint_walk(expr, 0, &active_bindings, &mut findings);
    findings
}

fn expr_references_ident(expr: &Expr, target_upper: &str) -> bool {
    match expr {
        Expr::NamedRef(s) => s.eq_ignore_ascii_case(target_upper),
        Expr::Cell(SheetQual::Local, a) if !a.lock_col && !a.lock_row => {
            a.to_a1().eq_ignore_ascii_case(target_upper)
        }
        Expr::Call(n, args) => {
            n.eq_ignore_ascii_case(target_upper)
                || args.iter().any(|e| expr_references_ident(e, target_upper))
        }
        Expr::Invoke(h, args) => {
            expr_references_ident(h, target_upper)
                || args.iter().any(|e| expr_references_ident(e, target_upper))
        }
        Expr::ArrayLit(rows) => rows
            .iter()
            .any(|r| r.iter().any(|e| expr_references_ident(e, target_upper))),
        Expr::RefUnion(items) => items.iter().any(|e| expr_references_ident(e, target_upper)),
        Expr::RefIntersect(a, b) | Expr::DynamicRange(a, b) | Expr::Binary(_, a, b) => {
            expr_references_ident(a, target_upper) || expr_references_ident(b, target_upper)
        }
        Expr::Paren(a)
        | Expr::ImplicitIntersect(a)
        | Expr::UnaryNeg(a)
        | Expr::UnaryPlus(a)
        | Expr::Percent(a) => expr_references_ident(a, target_upper),
        _ => false,
    }
}

fn extract_param_ident(e: &Expr) -> Option<String> {
    match e {
        Expr::NamedRef(s) if !s.contains('!') => Some(s.to_ascii_uppercase()),
        Expr::Cell(SheetQual::Local, a) if !a.lock_col && !a.lock_row => {
            Some(a.to_a1().to_ascii_uppercase())
        }
        _ => None,
    }
}

fn lint_walk(
    expr: &Expr,
    if_depth: usize,
    bindings: &HashSet<String>,
    out: &mut Vec<FormulaLintFinding>,
) {
    match expr {
        Expr::ErrorLit(CalcError::Ref) => {
            out.push(FormulaLintFinding {
                code: FormulaLintCode::BrokenReferenceErrorLiteral,
                function_context: None,
                detail: "formula contains collapsed #REF! reference".to_owned(),
            });
        }
        Expr::Paren(inner) => {
            if matches!(
                inner.as_ref(),
                Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Cell(_, _) | Expr::Paren(_)
            ) {
                out.push(FormulaLintFinding {
                    code: FormulaLintCode::RedundantParentheses,
                    function_context: None,
                    detail: "parentheses wrap atomic or already-parenthesized subexpression"
                        .to_owned(),
                });
            }
            lint_walk(inner, if_depth, bindings, out);
        }
        Expr::UnaryNeg(inner) => {
            if matches!(inner.as_ref(), Expr::UnaryNeg(_)) {
                out.push(FormulaLintFinding {
                    code: FormulaLintCode::RedundantDoubleNegation,
                    function_context: None,
                    detail: "double unary negation detected".to_owned(),
                });
            }
            lint_walk(inner, if_depth, bindings, out);
        }
        Expr::Binary(op, lhs, rhs) => {
            if matches!(op, BinOp::Div) && matches!(rhs.as_ref(), Expr::Number(v) if *v == 0.0) {
                out.push(FormulaLintFinding {
                    code: FormulaLintCode::DivisionByLiteralZero,
                    function_context: None,
                    detail: "division by literal zero always yields #DIV/0!".to_owned(),
                });
            }
            if matches!(op, BinOp::Eq | BinOp::Ne)
                && (matches!(
                    lhs.as_ref(),
                    Expr::Binary(BinOp::Add | BinOp::Sub | BinOp::Div, _, _)
                ) || matches!(
                    rhs.as_ref(),
                    Expr::Binary(BinOp::Add | BinOp::Sub | BinOp::Div, _, _)
                ))
            {
                out.push(FormulaLintFinding {
                    code: FormulaLintCode::FloatingPointDirectEquality,
                    function_context: None,
                    detail: "direct equality on arithmetic float subexpression".to_owned(),
                });
            }
            lint_walk(lhs, if_depth, bindings, out);
            lint_walk(rhs, if_depth, bindings, out);
        }
        Expr::Call(name, args) => {
            let up = name.to_ascii_uppercase();
            if up == "CONCATENATE" {
                out.push(FormulaLintFinding {
                    code: FormulaLintCode::ConcatenatePreferConcat,
                    function_context: Some(up.clone()),
                    detail: "CONCAT supports ranges and supersedes CONCATENATE".to_owned(),
                });
            } else if lookup_modern_replacement(&up).is_some() {
                out.push(FormulaLintFinding {
                    code: FormulaLintCode::DeprecatedCompatibilityFunction,
                    function_context: Some(up.clone()),
                    detail: format!("legacy compatibility function {}", up),
                });
            }

            if let Some(meta) = lookup_fn_meta(&up) {
                if meta.is_volatile {
                    out.push(FormulaLintFinding {
                        code: FormulaLintCode::VolatileFunctionInExpression,
                        function_context: Some(up.clone()),
                        detail: format!(
                            "volatile function {} invalidates downstream cache on every recalc",
                            up
                        ),
                    });
                }
            }

            for arg in args {
                if matches!(arg, Expr::Omitted) {
                    out.push(FormulaLintFinding {
                        code: FormulaLintCode::EmptyFunctionArgument,
                        function_context: Some(up.clone()),
                        detail: format!("omitted argument passed to {}", up),
                    });
                }
            }

            if (up == "VLOOKUP" || up == "HLOOKUP") && args.len() >= 3 {
                if args.len() == 3 {
                    out.push(FormulaLintFinding {
                        code: FormulaLintCode::ApproximateLookupDefaultOmitted,
                        function_context: Some(up.clone()),
                        detail: "omitting 4th argument defaults to approximate binary-search match"
                            .to_owned(),
                    });
                }
                if let Expr::Range(_, a1, a2) = &args[1] {
                    if !a1.lock_row || !a1.lock_col || !a2.lock_row || !a2.lock_col {
                        out.push(FormulaLintFinding {
                            code: FormulaLintCode::UnanchoredLookupTableRange,
                            function_context: Some(up.clone()),
                            detail: "lookup table range is not fully $ anchored".to_owned(),
                        });
                    }
                }
                if matches!(&args[1], Expr::FullColRange(_, _, _))
                    && args
                        .get(3)
                        .map(|e| {
                            (matches!(e, Expr::Bool(false))
                                || matches!(e, Expr::Number(v) if *v == 0.0))
                        })
                        .unwrap_or(false)
                {
                    out.push(FormulaLintFinding {
                        code: FormulaLintCode::FullColumnExactLookup,
                        function_context: Some(up.clone()),
                        detail: "exact match over full column range".to_owned(),
                    });
                }
            }

            if (up == "MATCH" || up == "XLOOKUP" || up == "XMATCH")
                && args.len() >= 2
                && matches!(&args[1], Expr::FullColRange(_, _, _))
            {
                out.push(FormulaLintFinding {
                    code: FormulaLintCode::FullColumnExactLookup,
                    function_context: Some(up.clone()),
                    detail: "lookup over full column range".to_owned(),
                });
            }

            let next_if_depth = if up == "IF" {
                let d = if_depth + 1;
                if d > 5 {
                    out.push(FormulaLintFinding {
                        code: FormulaLintCode::DeepNestedConditional,
                        function_context: Some("IF".to_owned()),
                        detail: format!("nested IF depth {} exceeds recommended threshold 5", d),
                    });
                }
                d
            } else {
                if_depth
            };

            if up == "LET" && args.len() >= 3 {
                let mut local_bindings = bindings.clone();
                let pair_end = args.len() - 1;
                let mut idx = 0usize;
                while idx + 1 < pair_end {
                    lint_walk(&args[idx + 1], next_if_depth, &local_bindings, out);
                    if let Some(id) = extract_param_ident(&args[idx]) {
                        if local_bindings.contains(&id) {
                            out.push(FormulaLintFinding {
                                code: FormulaLintCode::ShadowedLetOrLambdaBinding,
                                function_context: Some("LET".to_owned()),
                                detail: format!("binding {} shadows outer name", id),
                            });
                        }
                        let used_later = args[idx + 2..]
                            .iter()
                            .any(|later| expr_references_ident(later, &id));
                        if !used_later {
                            out.push(FormulaLintFinding {
                                code: FormulaLintCode::UnusedLetBinding,
                                function_context: Some("LET".to_owned()),
                                detail: format!("LET binding {} is never referenced", id),
                            });
                        }
                        local_bindings.insert(id);
                    }
                    idx += 2;
                }
                if let Some(last_arg) = args.last() {
                    lint_walk(last_arg, next_if_depth, &local_bindings, out);
                }
                return;
            }

            if up == "LAMBDA" && !args.is_empty() {
                let mut local_bindings = bindings.clone();
                for p in &args[..args.len() - 1] {
                    if let Some(id) = extract_param_ident(p) {
                        if !local_bindings.insert(id.clone()) {
                            out.push(FormulaLintFinding {
                                code: FormulaLintCode::ShadowedLetOrLambdaBinding,
                                function_context: Some("LAMBDA".to_owned()),
                                detail: format!("LAMBDA parameter {} shadows outer binding", id),
                            });
                        }
                    }
                }
                if let Some(last_arg) = args.last() {
                    lint_walk(last_arg, next_if_depth, &local_bindings, out);
                }
                return;
            }

            for arg in args {
                lint_walk(arg, next_if_depth, bindings, out);
            }
        }
        Expr::Invoke(head, args) => {
            lint_walk(head, if_depth, bindings, out);
            for arg in args {
                lint_walk(arg, if_depth, bindings, out);
            }
        }
        Expr::ArrayLit(rows) => {
            for r in rows {
                for item in r {
                    lint_walk(item, if_depth, bindings, out);
                }
            }
        }
        Expr::RefUnion(items) => {
            for item in items {
                lint_walk(item, if_depth, bindings, out);
            }
        }
        Expr::RefIntersect(a, b) | Expr::DynamicRange(a, b) => {
            lint_walk(a, if_depth, bindings, out);
            lint_walk(b, if_depth, bindings, out);
        }
        Expr::ImplicitIntersect(a) | Expr::UnaryPlus(a) | Expr::Percent(a) => {
            lint_walk(a, if_depth, bindings, out);
        }
        _ => {}
    }
}

pub fn fold_constant_arithmetic(expr: &Expr) -> Expr {
    match expr {
        Expr::Paren(inner) => {
            let f = fold_constant_arithmetic(inner);
            match f {
                Expr::Number(_) | Expr::Bool(_) | Expr::Text(_) => f,
                other => Expr::Paren(Box::new(other)),
            }
        }
        Expr::ImplicitIntersect(inner) => {
            Expr::ImplicitIntersect(Box::new(fold_constant_arithmetic(inner)))
        }
        Expr::UnaryNeg(inner) => {
            let f = fold_constant_arithmetic(inner);
            if let Expr::Number(n) = f {
                Expr::Number(if n == 0.0 { 0.0 } else { -n })
            } else {
                Expr::UnaryNeg(Box::new(f))
            }
        }
        Expr::UnaryPlus(inner) => {
            let f = fold_constant_arithmetic(inner);
            if let Expr::Number(n) = f {
                Expr::Number(n)
            } else {
                Expr::UnaryPlus(Box::new(f))
            }
        }
        Expr::Percent(inner) => {
            let f = fold_constant_arithmetic(inner);
            if let Expr::Number(n) = f {
                Expr::Number(n / 100.0)
            } else {
                Expr::Percent(Box::new(f))
            }
        }
        Expr::Binary(op, lhs, rhs) => {
            let fl = fold_constant_arithmetic(lhs);
            let fr = fold_constant_arithmetic(rhs);
            match (op, &fl, &fr) {
                (BinOp::Add, Expr::Number(a), Expr::Number(b)) if (a + b).is_finite() => {
                    Expr::Number(a + b)
                }
                (BinOp::Sub, Expr::Number(a), Expr::Number(b)) if (a - b).is_finite() => {
                    Expr::Number(a - b)
                }
                (BinOp::Mul, Expr::Number(a), Expr::Number(b)) if (a * b).is_finite() => {
                    Expr::Number(a * b)
                }
                (BinOp::Div, Expr::Number(_), Expr::Number(b)) if *b == 0.0 => {
                    Expr::ErrorLit(CalcError::DivZero)
                }
                (BinOp::Div, Expr::Number(a), Expr::Number(b)) if (a / b).is_finite() => {
                    Expr::Number(a / b)
                }
                (BinOp::Pow, Expr::Number(a), Expr::Number(b)) if a.powf(*b).is_finite() => {
                    Expr::Number(a.powf(*b))
                }
                (BinOp::Concat, Expr::Text(a), Expr::Text(b)) => Expr::Text(format!("{}{}", a, b)),
                _ => Expr::Binary(op.clone(), Box::new(fl), Box::new(fr)),
            }
        }
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter().map(fold_constant_arithmetic).collect(),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(fold_constant_arithmetic(head)),
            args.iter().map(fold_constant_arithmetic).collect(),
        ),
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| r.iter().map(fold_constant_arithmetic).collect())
                .collect(),
        ),
        other => other.clone(),
    }
}

pub fn ast_canonical_equal(a: &Expr, b: &Expr) -> bool {
    stringify_formula_a1(a) == stringify_formula_a1(b)
}
