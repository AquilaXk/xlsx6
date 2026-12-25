use super::a1::{
    binop_precedence, binop_symbol, escape_excel_string_lit, format_anchor_a1, format_number_lit,
    format_sheet_qual,
};
use crate::ast::{BinOp, Expr};
use crate::fn_registry::qualify_ooxml_fn_name;
use crate::rewrite::{quote_sheet_name, unquote_sheet_name};
use std::collections::HashSet;
use xlsx6_grid::col_to_letters;

pub fn stringify_expr_ooxml_xlfn(expr: &Expr) -> String {
    let bound = HashSet::new();
    stringify_xlfn_rec(expr, &bound, 0, false)
}

fn extract_ident_name(e: &Expr) -> Option<String> {
    match e {
        Expr::NamedRef(s) if !s.contains('!') => Some(s.to_ascii_uppercase()),
        Expr::Cell(crate::ast::SheetQual::Local, a) if !a.lock_col && !a.lock_row => {
            Some(a.to_a1().to_ascii_uppercase())
        }
        _ => None,
    }
}

fn stringify_xlfn_rec(
    expr: &Expr,
    bound_params: &HashSet<String>,
    parent_prec: u8,
    right_non_assoc: bool,
) -> String {
    match expr {
        Expr::Omitted => String::new(),
        Expr::Number(n) => format_number_lit(*n, '.'),
        Expr::Text(s) => escape_excel_string_lit(s),
        Expr::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Expr::ErrorLit(e) => e.as_excel_str().to_owned(),
        Expr::ArrayLit(rows) => {
            let mut row_strs = Vec::with_capacity(rows.len());
            for r in rows {
                let cols: Vec<String> = r
                    .iter()
                    .map(|e| stringify_xlfn_rec(e, bound_params, 0, false))
                    .collect();
                row_strs.push(cols.join(","));
            }
            format!("{{{}}}", row_strs.join(";"))
        }
        Expr::Cell(q, a) => {
            if matches!(q, crate::ast::SheetQual::Local) && !a.lock_col && !a.lock_row {
                let cand = a.to_a1();
                if bound_params.contains(&cand.to_ascii_uppercase()) {
                    return format!("_xlpm.{}", cand);
                }
            }
            format!("{}{}", format_sheet_qual(q), format_anchor_a1(*a))
        }
        Expr::SpillRef(q, a) => {
            format!(
                "_xlfn.ANCHORARRAY({}{})",
                format_sheet_qual(q),
                format_anchor_a1(*a)
            )
        }
        Expr::Range(q, a1, a2) => format!(
            "{}{}:{}",
            format_sheet_qual(q),
            format_anchor_a1(*a1),
            format_anchor_a1(*a2)
        ),
        Expr::FullColRange(q, c1, c2) => format!(
            "{}{}:{}",
            format_sheet_qual(q),
            col_to_letters(*c1),
            col_to_letters(*c2)
        ),
        Expr::FullRowRange(q, r1, r2) => format!("{}{}:{}", format_sheet_qual(q), r1, r2),
        Expr::NamedRef(name) => {
            if let Some((sh, nm)) = name.split_once('!') {
                let clean = unquote_sheet_name(sh);
                format!("{}!{}", quote_sheet_name(&clean), nm)
            } else if bound_params.contains(&name.to_ascii_uppercase()) {
                if name.starts_with("_xlpm.") || name.starts_with("_XLPM.") {
                    name.clone()
                } else {
                    format!("_xlpm.{}", name)
                }
            } else {
                name.clone()
            }
        }
        Expr::TableRef { table, spec } => match table {
            Some(t) => format!("{}[{}]", t, spec),
            None => format!("[{}]", spec),
        },
        Expr::RefUnion(items) => {
            let parts: Vec<String> = items
                .iter()
                .map(|e| stringify_xlfn_rec(e, bound_params, 0, false))
                .collect();
            format!("({})", parts.join(","))
        }
        Expr::RefIntersect(a, b) => {
            let core = format!(
                "{} {}",
                stringify_xlfn_rec(a, bound_params, 75, false),
                stringify_xlfn_rec(b, bound_params, 75, true)
            );
            if parent_prec > 75 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::DynamicRange(a, b) => format!(
            "{}:{}",
            stringify_xlfn_rec(a, bound_params, 80, false),
            stringify_xlfn_rec(b, bound_params, 80, true)
        ),
        Expr::Paren(inner) => format!("({})", stringify_xlfn_rec(inner, bound_params, 0, false)),
        Expr::ImplicitIntersect(inner) => {
            format!(
                "_xlfn.SINGLE({})",
                stringify_xlfn_rec(inner, bound_params, 0, false)
            )
        }
        Expr::UnaryNeg(inner) => {
            let core = format!("-{}", stringify_xlfn_rec(inner, bound_params, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::UnaryPlus(inner) => {
            let core = format!("+{}", stringify_xlfn_rec(inner, bound_params, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Percent(inner) => {
            let core = format!("{}%", stringify_xlfn_rec(inner, bound_params, 70, false));
            if parent_prec > 70 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Binary(op, lhs, rhs) => {
            let prec = binop_precedence(op);
            let non_assoc_rhs = matches!(
                op,
                BinOp::Sub
                    | BinOp::Div
                    | BinOp::Pow
                    | BinOp::Eq
                    | BinOp::Ne
                    | BinOp::Lt
                    | BinOp::Le
                    | BinOp::Gt
                    | BinOp::Ge
            );
            let ls = stringify_xlfn_rec(lhs, bound_params, prec, false);
            let rs = stringify_xlfn_rec(rhs, bound_params, prec, non_assoc_rhs);
            let core = format!("{}{}{}", ls, binop_symbol(op), rs);
            if prec < parent_prec || (prec == parent_prec && right_non_assoc) {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Call(name, args) => {
            let upper = name.to_ascii_uppercase();
            let qual_fn = qualify_ooxml_fn_name(&upper);
            if upper == "LAMBDA" && !args.is_empty() {
                let mut next_bound = bound_params.clone();
                let mut rendered = Vec::with_capacity(args.len());
                for p in &args[..args.len() - 1] {
                    if let Some(id) = extract_ident_name(p) {
                        next_bound.insert(id);
                    }
                    let raw_p = super::a1::stringify_expr_a1(p);
                    if raw_p.starts_with("_xlpm.") {
                        rendered.push(raw_p);
                    } else {
                        rendered.push(format!("_xlpm.{}", raw_p));
                    }
                }
                if let Some(last_arg) = args.last() {
                    rendered.push(stringify_xlfn_rec(last_arg, &next_bound, 0, false));
                }
                return format!("{}({})", qual_fn, rendered.join(","));
            }
            if upper == "LET" && args.len() >= 3 {
                let mut next_bound = bound_params.clone();
                let mut rendered = Vec::with_capacity(args.len());
                let pair_end = args.len() - 1;
                let mut idx = 0usize;
                while idx + 1 < pair_end {
                    let name_expr = &args[idx];
                    let val_expr = &args[idx + 1];
                    let val_s = stringify_xlfn_rec(val_expr, &next_bound, 0, false);
                    let raw_n = super::a1::stringify_expr_a1(name_expr);
                    let pm_n = if raw_n.starts_with("_xlpm.") {
                        raw_n
                    } else {
                        format!("_xlpm.{}", raw_n)
                    };
                    if let Some(id) = extract_ident_name(name_expr) {
                        next_bound.insert(id);
                    }
                    rendered.push(pm_n);
                    rendered.push(val_s);
                    idx += 2;
                }
                while idx < args.len() {
                    rendered.push(stringify_xlfn_rec(&args[idx], &next_bound, 0, false));
                    idx += 1;
                }
                return format!("{}({})", qual_fn, rendered.join(","));
            }

            if bound_params.contains(&upper) {
                let rendered: Vec<String> = args
                    .iter()
                    .map(|e| stringify_xlfn_rec(e, bound_params, 0, false))
                    .collect();
                return format!("_xlpm.{}({})", name, rendered.join(","));
            }

            let rendered: Vec<String> = args
                .iter()
                .map(|e| stringify_xlfn_rec(e, bound_params, 0, false))
                .collect();
            format!("{}({})", qual_fn, rendered.join(","))
        }
        Expr::Invoke(head, args) => {
            let rendered: Vec<String> = args
                .iter()
                .map(|e| stringify_xlfn_rec(e, bound_params, 0, false))
                .collect();
            let h_str = match head.as_ref() {
                Expr::Call(_, _) | Expr::NamedRef(_) | Expr::Paren(_) => {
                    stringify_xlfn_rec(head, bound_params, 0, false)
                }
                _ => format!("({})", stringify_xlfn_rec(head, bound_params, 0, false)),
            };
            format!("{}({})", h_str, rendered.join(","))
        }
    }
}
