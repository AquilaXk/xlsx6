//! Compiler-grade formula diagnostics with exact byte/char source spans, caret-underlined
//! code snippets, Damerau-Levenshtein "did you mean ...?" suggestions across all 508
//! spreadsheet functions in `EXCEL_FN_CATALOG`, arity checks, volatile/performance advisories,
//! and circular reference chain formatting.

use std::fmt::Write;

use crate::ast::{parse_formula, Expr};
use crate::fn_registry::{FnMeta, EXCEL_FN_CATALOG};
use crate::linter::lookup_modern_replacement;

fn find_fn_meta_en(upper: &str) -> Option<&'static FnMeta> {
    EXCEL_FN_CATALOG
        .iter()
        .find(|m| m.canonical.eq_ignore_ascii_case(upper))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Hint,
}

impl DiagnosticSeverity {
    pub fn label(self) -> &'static str {
        match self {
            DiagnosticSeverity::Error => "error",
            DiagnosticSeverity::Warning => "warning",
            DiagnosticSeverity::Hint => "hint",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticCode {
    E001SyntaxError,
    E002UnknownFunction,
    E003WrongArgCount,
    E004UnbalancedParens,
    E005UnterminatedString,
    E006CircularReference,
    W101VolatileFunction,
    W102FullColumnReference,
    W103LegacyFunctionReplacement,
    W104DivisionByZeroLiteral,
    H201ConstantFoldingOpportunity,
}

impl DiagnosticCode {
    pub fn code_str(self) -> &'static str {
        match self {
            DiagnosticCode::E001SyntaxError => "X6-E001",
            DiagnosticCode::E002UnknownFunction => "X6-E002",
            DiagnosticCode::E003WrongArgCount => "X6-E003",
            DiagnosticCode::E004UnbalancedParens => "X6-E004",
            DiagnosticCode::E005UnterminatedString => "X6-E005",
            DiagnosticCode::E006CircularReference => "X6-E006",
            DiagnosticCode::W101VolatileFunction => "X6-W101",
            DiagnosticCode::W102FullColumnReference => "X6-W102",
            DiagnosticCode::W103LegacyFunctionReplacement => "X6-W103",
            DiagnosticCode::W104DivisionByZeroLiteral => "X6-W104",
            DiagnosticCode::H201ConstantFoldingOpportunity => "X6-H201",
        }
    }
}

/// Inclusive-exclusive character span inside the raw formula string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceSpan {
    pub start_char: usize,
    pub end_char: usize,
}

impl SourceSpan {
    pub fn new(start_char: usize, end_char: usize) -> Self {
        Self {
            start_char,
            end_char: end_char.max(start_char + 1),
        }
    }
}

/// Actionable quick-fix suggestion attached to a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestedFix {
    pub message: String,
    pub replacement: String,
    pub span: SourceSpan,
}

/// Structured formula diagnostic with span, message, and optional suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaDiagnostic {
    pub severity: DiagnosticSeverity,
    pub code: DiagnosticCode,
    pub span: SourceSpan,
    pub message: String,
    pub suggestion: Option<SuggestedFix>,
}

impl FormulaDiagnostic {
    /// Renders a Rust/Clang-style multi-line caret-underlined diagnostic snippet.
    pub fn render_pretty(&self, formula: &str, cell_label: Option<&str>) -> String {
        let mut out = String::new();
        let loc = cell_label.unwrap_or("<formula>");
        let _ = writeln!(
            out,
            "{}[{}]: {}",
            self.severity.label(),
            self.code.code_str(),
            self.message
        );
        let _ = writeln!(out, "  --> {}:1:{}", loc, self.span.start_char + 1);
        let _ = writeln!(out, "   |");
        let _ = writeln!(out, " 1 | {}", formula);
        let pad = " ".repeat(self.span.start_char);
        let width = self
            .span
            .end_char
            .saturating_sub(self.span.start_char)
            .max(1);
        let carets = "^".repeat(width);
        let _ = write!(out, "   | {}{}", pad, carets);
        if let Some(ref fix) = self.suggestion {
            let _ = writeln!(out, " help: {}", fix.message);
        } else {
            out.push('\n');
        }
        out
    }
}

/// Computes optimal string alignment (Damerau-Levenshtein) distance for function name suggestions.
pub fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let m = av.len();
    let n = bv.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for (i, row) in dp.iter_mut().enumerate().take(m + 1) {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate().take(n + 1) {
        *cell = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(av[i - 1] != bv[j - 1]);
            let mut best = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && av[i - 1] == bv[j - 2] && av[i - 2] == bv[j - 1] {
                best = best.min(dp[i - 2][j - 2] + 1);
            }
            dp[i][j] = best;
        }
    }
    dp[m][n]
}

/// Suggests up to `max_results` closest registered spreadsheet function names for a mistyped identifier.
pub fn suggest_closest_functions(unknown_name: &str, max_results: usize) -> Vec<&'static str> {
    let query = unknown_name
        .trim()
        .trim_start_matches("_xlfn.")
        .trim_start_matches("_XLFN.")
        .to_ascii_uppercase();
    if query.is_empty() {
        return Vec::new();
    }
    let max_dist = (query.len() / 2).clamp(1, 3);
    let mut scored: Vec<(usize, &'static str)> = Vec::new();
    for meta in EXCEL_FN_CATALOG.iter() {
        let d = damerau_levenshtein(&query, meta.canonical);
        if d <= max_dist {
            scored.push((d, meta.canonical));
        }
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    scored.truncate(max_results);
    scored.into_iter().map(|(_, n)| n).collect()
}

/// Runs full lexical, syntactic, semantic, arity, and performance diagnostics on a raw formula string.
pub fn diagnose_formula_rich(raw_formula: &str) -> Vec<FormulaDiagnostic> {
    let mut diags = Vec::new();
    let trimmed = raw_formula.trim();
    if trimmed.is_empty() {
        return diags;
    }

    // 1. Pre-scan quotes & parenthesis balance for precise error spans
    check_lexical_balance(raw_formula, &mut diags);

    // 2. Parse AST
    match parse_formula(raw_formula) {
        Err(err) => {
            if diags.is_empty() {
                diags.push(FormulaDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    code: DiagnosticCode::E001SyntaxError,
                    span: SourceSpan::new(0, raw_formula.chars().count().max(1)),
                    message: format!("formula parse error ({})", err.as_excel_str()),
                    suggestion: None,
                });
            }
        }
        Ok(expr) => {
            walk_expr_diagnostics(&expr, raw_formula, &mut diags);
        }
    }
    diags
}

fn check_lexical_balance(src: &str, diags: &mut Vec<FormulaDiagnostic>) {
    let mut in_str = false;
    let mut str_start = 0usize;
    let mut paren_stack: Vec<usize> = Vec::new();

    for (ci, ch) in src.chars().enumerate() {
        if in_str {
            if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_str = true;
                str_start = ci;
            }
            '(' => paren_stack.push(ci),
            ')' if paren_stack.pop().is_none() => {
                diags.push(FormulaDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    code: DiagnosticCode::E004UnbalancedParens,
                    span: SourceSpan::new(ci, ci + 1),
                    message: "unexpected closing parenthesis ')' with no matching '('".to_owned(),
                    suggestion: Some(SuggestedFix {
                        message: "remove the unmatched ')'".to_owned(),
                        replacement: String::new(),
                        span: SourceSpan::new(ci, ci + 1),
                    }),
                });
            }
            _ => {}
        }
    }
    if in_str {
        diags.push(FormulaDiagnostic {
            severity: DiagnosticSeverity::Error,
            code: DiagnosticCode::E005UnterminatedString,
            span: SourceSpan::new(str_start, src.chars().count()),
            message: "unterminated string literal starting with '\"'".to_owned(),
            suggestion: Some(SuggestedFix {
                message: "add a closing '\"' at the end of the string".to_owned(),
                replacement: "\"".to_owned(),
                span: SourceSpan::new(src.chars().count(), src.chars().count() + 1),
            }),
        });
    }
    if let Some(open_idx) = paren_stack.pop() {
        diags.push(FormulaDiagnostic {
            severity: DiagnosticSeverity::Error,
            code: DiagnosticCode::E004UnbalancedParens,
            span: SourceSpan::new(open_idx, open_idx + 1),
            message: "unclosed opening parenthesis '('".to_owned(),
            suggestion: Some(SuggestedFix {
                message: "add a matching ')'".to_owned(),
                replacement: ")".to_owned(),
                span: SourceSpan::new(src.chars().count(), src.chars().count() + 1),
            }),
        });
    }
}

fn find_token_span(src: &str, token: &str) -> SourceSpan {
    let upper_src = src.to_ascii_uppercase();
    let upper_tok = token.to_ascii_uppercase();
    if let Some(byte_idx) = upper_src.find(&upper_tok) {
        let start_char = src[..byte_idx].chars().count();
        let len_chars = token.chars().count().max(1);
        SourceSpan::new(start_char, start_char + len_chars)
    } else {
        SourceSpan::new(0, src.chars().count().max(1))
    }
}

fn walk_expr_diagnostics(expr: &Expr, src: &str, diags: &mut Vec<FormulaDiagnostic>) {
    match expr {
        Expr::Call(name, args) => {
            let clean = name
                .trim_start_matches("_xlfn.")
                .trim_start_matches("_XLFN.")
                .trim_start_matches("_xlws.")
                .trim_start_matches("_XLWS.");
            let upper = clean.to_ascii_uppercase();
            let span = find_token_span(src, name);

            match find_fn_meta_en(&upper) {
                None => {
                    let candidates = suggest_closest_functions(&upper, 3);
                    let suggestion = candidates.first().map(|&best| SuggestedFix {
                        message: format!("did you mean `{}`?", best),
                        replacement: best.to_owned(),
                        span,
                    });
                    let msg = if candidates.is_empty() {
                        format!("unknown spreadsheet function `{}`", name)
                    } else {
                        format!(
                            "unknown spreadsheet function `{}` (similar: {})",
                            name,
                            candidates.join(", ")
                        )
                    };
                    diags.push(FormulaDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        code: DiagnosticCode::E002UnknownFunction,
                        span,
                        message: msg,
                        suggestion,
                    });
                }
                Some(meta) => {
                    let argc = args.len() as u16;
                    if argc < meta.min_args {
                        diags.push(FormulaDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            code: DiagnosticCode::E003WrongArgCount,
                            span,
                            message: format!(
                                "function `{}` expects at least {} argument(s), got {}",
                                meta.canonical, meta.min_args, argc
                            ),
                            suggestion: None,
                        });
                    } else if argc > meta.max_args {
                        diags.push(FormulaDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            code: DiagnosticCode::E003WrongArgCount,
                            span,
                            message: format!(
                                "function `{}` accepts at most {} argument(s), got {}",
                                meta.canonical, meta.max_args, argc
                            ),
                            suggestion: None,
                        });
                    }
                    if meta.is_volatile {
                        diags.push(FormulaDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            code: DiagnosticCode::W101VolatileFunction,
                            span,
                            message: format!(
                                "volatile function `{}` recalculates on every workbook change",
                                meta.canonical
                            ),
                            suggestion: None,
                        });
                    }
                    if let Some(modern) = lookup_modern_replacement(&upper) {
                        diags.push(FormulaDiagnostic {
                            severity: DiagnosticSeverity::Hint,
                            code: DiagnosticCode::W103LegacyFunctionReplacement,
                            span,
                            message: format!(
                                "legacy compatibility function `{}` can be modernized to `{}`",
                                meta.canonical, modern
                            ),
                            suggestion: Some(SuggestedFix {
                                message: format!("replace `{}` with `{}`", meta.canonical, modern),
                                replacement: modern.to_owned(),
                                span,
                            }),
                        });
                    }
                }
            }
            for a in args {
                walk_expr_diagnostics(a, src, diags);
            }
        }
        Expr::FullColRange(_, start_col, end_col) => {
            let tok = format!(
                "{}:{}",
                xlsx6_grid::col_to_letters(*start_col),
                xlsx6_grid::col_to_letters(*end_col)
            );
            let span = find_token_span(src, &tok);
            diags.push(FormulaDiagnostic {
                severity: DiagnosticSeverity::Hint,
                code: DiagnosticCode::W102FullColumnReference,
                span,
                message: format!(
                    "full-column reference `{}` will be extent-pruned by CalcQueryOptimizer; prefer bounded table or range references for portability",
                    tok
                ),
                suggestion: None,
            });
        }
        Expr::Binary(op, lhs, rhs) => {
            if *op == crate::ast::BinOp::Div {
                if let Expr::Number(n) = rhs.as_ref() {
                    if *n == 0.0 {
                        diags.push(FormulaDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            code: DiagnosticCode::W104DivisionByZeroLiteral,
                            span: find_token_span(src, "/0"),
                            message: "literal division by zero will evaluate to #DIV/0!".to_owned(),
                            suggestion: None,
                        });
                    }
                }
            }
            walk_expr_diagnostics(lhs, src, diags);
            walk_expr_diagnostics(rhs, src, diags);
        }
        Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e)
        | Expr::Paren(e)
        | Expr::ImplicitIntersect(e) => {
            walk_expr_diagnostics(e, src, diags);
        }
        Expr::ArrayLit(rows) => {
            for r in rows {
                for cell in r {
                    walk_expr_diagnostics(cell, src, diags);
                }
            }
        }
        _ => {}
    }
}

/// Formats a human-readable circular reference cycle diagnostic (`Sheet1!A1 -> Sheet1!B1 -> Sheet1!A1`).
pub fn format_circular_reference_diagnostic(cycle_labels: &[String]) -> FormulaDiagnostic {
    let chain = if cycle_labels.is_empty() {
        "<unknown cycle>".to_owned()
    } else {
        let mut parts = cycle_labels.to_vec();
        if parts.first() != parts.last() {
            if let Some(first) = parts.first().cloned() {
                parts.push(first);
            }
        }
        parts.join(" -> ")
    };
    FormulaDiagnostic {
        severity: DiagnosticSeverity::Error,
        code: DiagnosticCode::E006CircularReference,
        span: SourceSpan::new(0, 1),
        message: format!("circular reference detected: {}", chain),
        suggestion: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_closest_excel_functions_and_renders_caret_diagnostics() {
        let diags = diagnose_formula_rich("=XLOKUP(A1, B1:B10, C1:C10)");
        assert!(diags
            .iter()
            .any(|d| d.code == DiagnosticCode::E002UnknownFunction));
        let sug = diags[0].suggestion.as_ref().expect("XLOOKUP suggestion");
        assert_eq!(sug.replacement, "XLOOKUP");
        let pretty = diags[0].render_pretty("=XLOKUP(A1, B1:B10, C1:C10)", Some("Sheet1!D1"));
        assert!(pretty.contains("X6-E002"));
        assert!(pretty.contains("^^^^^^"));
        assert!(pretty.contains("XLOOKUP"));

        let arity = diagnose_formula_rich("=ROUND(3.14)");
        assert!(arity
            .iter()
            .any(|d| d.code == DiagnosticCode::E003WrongArgCount));

        let unclosed = diagnose_formula_rich("=SUM(A1:A10");
        assert!(unclosed
            .iter()
            .any(|d| d.code == DiagnosticCode::E004UnbalancedParens));
    }
}
