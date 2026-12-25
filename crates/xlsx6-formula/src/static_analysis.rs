use crate::ast::{parse_formula, Expr, SheetQual};
use crate::fn_registry::{lookup_fn_meta, validate_fn_arity, FnDomain};
use std::collections::{BTreeMap, BTreeSet};
use xlsx6_grid::{CalcError, CellAddr, CellRect, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaSyntaxErrorKind {
    EmptyFormula,
    UnclosedStringLiteral,
    UnclosedSheetQuote,
    UnmatchedOpenParen,
    UnmatchedCloseParen,
    UnmatchedOpenBrace,
    UnmatchedCloseBrace,
    UnmatchedOpenBracket,
    UnmatchedCloseBracket,
    TrailingBinaryOperator,
    ConsecutiveBinaryOperators,
    InvalidReferenceBounds,
    MalformedExpression,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaSyntaxDiagnostic {
    pub kind: FormulaSyntaxErrorKind,
    pub byte_offset: usize,
    pub fallback_error: CalcError,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormulaParseStatus {
    Valid(Expr),
    InvalidRaw {
        raw_source: String,
        diagnostic: FormulaSyntaxDiagnostic,
    },
}

pub fn diagnose_formula_syntax(raw: &str) -> Option<FormulaSyntaxDiagnostic> {
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix('=').unwrap_or(trimmed);
    if body.trim().is_empty() {
        return Some(FormulaSyntaxDiagnostic {
            kind: FormulaSyntaxErrorKind::EmptyFormula,
            byte_offset: 0,
            fallback_error: CalcError::Value,
        });
    }

    let bytes = body.as_bytes();
    let mut i = 0usize;
    let mut paren_stack: Vec<usize> = Vec::new();
    let mut brace_stack: Vec<usize> = Vec::new();
    let mut bracket_stack: Vec<usize> = Vec::new();
    let mut last_sig_op: Option<(usize, u8)> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let open_at = i;
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'"' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                        i += 2;
                        continue;
                    }
                    closed = true;
                    i += 1;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Some(FormulaSyntaxDiagnostic {
                    kind: FormulaSyntaxErrorKind::UnclosedStringLiteral,
                    byte_offset: open_at,
                    fallback_error: CalcError::Value,
                });
            }
            last_sig_op = None;
            continue;
        }

        if b == b'\'' {
            let open_at = i;
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    closed = true;
                    i += 1;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Some(FormulaSyntaxDiagnostic {
                    kind: FormulaSyntaxErrorKind::UnclosedSheetQuote,
                    byte_offset: open_at,
                    fallback_error: CalcError::Name,
                });
            }
            last_sig_op = None;
            continue;
        }

        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        match b {
            b'(' => {
                paren_stack.push(i);
                last_sig_op = None;
            }
            b')' => {
                if paren_stack.pop().is_none() {
                    return Some(FormulaSyntaxDiagnostic {
                        kind: FormulaSyntaxErrorKind::UnmatchedCloseParen,
                        byte_offset: i,
                        fallback_error: CalcError::Value,
                    });
                }
                last_sig_op = None;
            }
            b'{' => {
                brace_stack.push(i);
                last_sig_op = None;
            }
            b'}' => {
                if brace_stack.pop().is_none() {
                    return Some(FormulaSyntaxDiagnostic {
                        kind: FormulaSyntaxErrorKind::UnmatchedCloseBrace,
                        byte_offset: i,
                        fallback_error: CalcError::Value,
                    });
                }
                last_sig_op = None;
            }
            b'[' => {
                bracket_stack.push(i);
                last_sig_op = None;
            }
            b']' => {
                if bracket_stack.pop().is_none() {
                    return Some(FormulaSyntaxDiagnostic {
                        kind: FormulaSyntaxErrorKind::UnmatchedCloseBracket,
                        byte_offset: i,
                        fallback_error: CalcError::Value,
                    });
                }
                last_sig_op = None;
            }
            b'*' | b'/' | b'^' | b'&' => {
                if last_sig_op.is_some() {
                    return Some(FormulaSyntaxDiagnostic {
                        kind: FormulaSyntaxErrorKind::ConsecutiveBinaryOperators,
                        byte_offset: i,
                        fallback_error: CalcError::Value,
                    });
                }
                last_sig_op = Some((i, b));
            }
            b'+' | b'-' => {
                last_sig_op = Some((i, b));
            }
            _ => {
                last_sig_op = None;
            }
        }
        i += 1;
    }

    if let Some(open_at) = paren_stack.pop() {
        return Some(FormulaSyntaxDiagnostic {
            kind: FormulaSyntaxErrorKind::UnmatchedOpenParen,
            byte_offset: open_at,
            fallback_error: CalcError::Value,
        });
    }
    if let Some(open_at) = brace_stack.pop() {
        return Some(FormulaSyntaxDiagnostic {
            kind: FormulaSyntaxErrorKind::UnmatchedOpenBrace,
            byte_offset: open_at,
            fallback_error: CalcError::Value,
        });
    }
    if let Some(open_at) = bracket_stack.pop() {
        return Some(FormulaSyntaxDiagnostic {
            kind: FormulaSyntaxErrorKind::UnmatchedOpenBracket,
            byte_offset: open_at,
            fallback_error: CalcError::Value,
        });
    }
    if let Some((op_at, _)) = last_sig_op {
        return Some(FormulaSyntaxDiagnostic {
            kind: FormulaSyntaxErrorKind::TrailingBinaryOperator,
            byte_offset: op_at,
            fallback_error: CalcError::Value,
        });
    }

    None
}

pub fn parse_or_preserve_raw_formula(raw: &str) -> FormulaParseStatus {
    if let Some(diag) = diagnose_formula_syntax(raw) {
        return FormulaParseStatus::InvalidRaw {
            raw_source: raw.to_owned(),
            diagnostic: diag,
        };
    }
    match parse_formula(raw) {
        Ok(expr) => FormulaParseStatus::Valid(expr),
        Err(err) => {
            let kind = if err == CalcError::Ref {
                FormulaSyntaxErrorKind::InvalidReferenceBounds
            } else {
                FormulaSyntaxErrorKind::MalformedExpression
            };
            FormulaParseStatus::InvalidRaw {
                raw_source: raw.to_owned(),
                diagnostic: FormulaSyntaxDiagnostic {
                    kind,
                    byte_offset: 0,
                    fallback_error: err,
                },
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrecedentRegion {
    pub sheet: Option<SheetId>,
    pub sheet_name: Option<String>,
    pub rect: CellRect,
    pub is_spill_anchor: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FormulaAuditReport {
    pub node_count: usize,
    pub max_depth: usize,
    pub precedents: Vec<PrecedentRegion>,
    pub referenced_sheets: BTreeSet<String>,
    pub defined_names: BTreeSet<String>,
    pub table_references: Vec<(Option<String>, String)>,
    pub called_functions: BTreeSet<String>,
    pub unknown_functions: BTreeSet<String>,
    pub arity_violations: Vec<(String, usize)>,
    pub domain_counts: BTreeMap<String, usize>,
    pub is_volatile: bool,
    pub uses_dynamic_array_fns: bool,
    pub contains_ref_error_literal: bool,
}

pub fn audit_expr(
    expr: &Expr,
    default_sheet: SheetId,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
) -> FormulaAuditReport {
    let mut report = FormulaAuditReport::default();
    walk_audit(expr, default_sheet, resolve_sheet, 1, &mut report);
    report
}

fn resolve_qual_pair(
    q: &SheetQual,
    default_sheet: SheetId,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
    report: &mut FormulaAuditReport,
) -> (Option<SheetId>, Option<String>) {
    match q {
        SheetQual::Local => (Some(default_sheet), None),
        SheetQual::Named(sh) => {
            report.referenced_sheets.insert(sh.clone());
            (resolve_sheet(sh), Some(sh.clone()))
        }
    }
}

fn walk_audit(
    expr: &Expr,
    default_sheet: SheetId,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
    depth: usize,
    report: &mut FormulaAuditReport,
) {
    report.node_count += 1;
    if depth > report.max_depth {
        report.max_depth = depth;
    }

    match expr {
        Expr::ErrorLit(CalcError::Ref) => {
            report.contains_ref_error_literal = true;
        }
        Expr::Cell(q, a) => {
            let (sid, sname) = resolve_qual_pair(q, default_sheet, resolve_sheet, report);
            report.precedents.push(PrecedentRegion {
                sheet: sid,
                sheet_name: sname,
                rect: CellRect::single(a.addr),
                is_spill_anchor: false,
            });
        }
        Expr::SpillRef(q, a) => {
            let (sid, sname) = resolve_qual_pair(q, default_sheet, resolve_sheet, report);
            report.uses_dynamic_array_fns = true;
            report.precedents.push(PrecedentRegion {
                sheet: sid,
                sheet_name: sname,
                rect: CellRect::single(a.addr),
                is_spill_anchor: true,
            });
        }
        Expr::Range(q, a1, a2) => {
            let (sid, sname) = resolve_qual_pair(q, default_sheet, resolve_sheet, report);
            report.precedents.push(PrecedentRegion {
                sheet: sid,
                sheet_name: sname,
                rect: CellRect::from_addrs(a1.addr, a2.addr),
                is_spill_anchor: false,
            });
        }
        Expr::FullColRange(q, c1, c2) => {
            let (sid, sname) = resolve_qual_pair(q, default_sheet, resolve_sheet, report);
            let min_c = (*c1).min(*c2);
            let max_c = (*c1).max(*c2);
            report.precedents.push(PrecedentRegion {
                sheet: sid,
                sheet_name: sname,
                rect: CellRect::from_addrs(
                    CellAddr { row: 1, col: min_c },
                    CellAddr {
                        row: EXCEL_MAX_ROWS,
                        col: max_c,
                    },
                ),
                is_spill_anchor: false,
            });
        }
        Expr::FullRowRange(q, r1, r2) => {
            let (sid, sname) = resolve_qual_pair(q, default_sheet, resolve_sheet, report);
            let min_r = (*r1).min(*r2);
            let max_r = (*r1).max(*r2);
            report.precedents.push(PrecedentRegion {
                sheet: sid,
                sheet_name: sname,
                rect: CellRect::from_addrs(
                    CellAddr { row: min_r, col: 1 },
                    CellAddr {
                        row: max_r,
                        col: EXCEL_MAX_COLS,
                    },
                ),
                is_spill_anchor: false,
            });
        }
        Expr::NamedRef(name) => {
            if let Some((sh, _)) = name.split_once('!') {
                report
                    .referenced_sheets
                    .insert(crate::rewrite::unquote_sheet_name(sh));
            }
            report.defined_names.insert(name.clone());
        }
        Expr::TableRef { table, spec } => {
            report.table_references.push((table.clone(), spec.clone()));
        }
        Expr::ArrayLit(rows) => {
            for r in rows {
                for item in r {
                    walk_audit(item, default_sheet, resolve_sheet, depth + 1, report);
                }
            }
        }
        Expr::RefUnion(items) => {
            for item in items {
                walk_audit(item, default_sheet, resolve_sheet, depth + 1, report);
            }
        }
        Expr::RefIntersect(a, b) | Expr::DynamicRange(a, b) | Expr::Binary(_, a, b) => {
            walk_audit(a, default_sheet, resolve_sheet, depth + 1, report);
            walk_audit(b, default_sheet, resolve_sheet, depth + 1, report);
        }
        Expr::Paren(a)
        | Expr::ImplicitIntersect(a)
        | Expr::UnaryNeg(a)
        | Expr::UnaryPlus(a)
        | Expr::Percent(a) => {
            walk_audit(a, default_sheet, resolve_sheet, depth + 1, report);
        }
        Expr::Call(name, args) => {
            let up = name.to_ascii_uppercase();
            report.called_functions.insert(up.clone());
            if let Some(meta) = lookup_fn_meta(&up) {
                if meta.is_volatile {
                    report.is_volatile = true;
                }
                if meta.domain == FnDomain::DynamicArray || meta.returns_array {
                    report.uses_dynamic_array_fns = true;
                }
                let dom_key = format!("{:?}", meta.domain);
                *report.domain_counts.entry(dom_key).or_insert(0) += 1;
                if validate_fn_arity(&up, args.len()) == Some(false) {
                    report.arity_violations.push((up, args.len()));
                }
            } else {
                report.unknown_functions.insert(up);
            }
            for arg in args {
                walk_audit(arg, default_sheet, resolve_sheet, depth + 1, report);
            }
        }
        Expr::Invoke(head, args) => {
            walk_audit(head, default_sheet, resolve_sheet, depth + 1, report);
            for arg in args {
                walk_audit(arg, default_sheet, resolve_sheet, depth + 1, report);
            }
        }
        _ => {}
    }
}

pub fn formula_directly_references_cell(
    expr: &Expr,
    formula_sheet: SheetId,
    target_sheet: SheetId,
    target_addr: CellAddr,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
) -> bool {
    let report = audit_expr(expr, formula_sheet, resolve_sheet);
    report
        .precedents
        .iter()
        .any(|p| p.sheet == Some(target_sheet) && p.rect.contains(target_addr))
}
