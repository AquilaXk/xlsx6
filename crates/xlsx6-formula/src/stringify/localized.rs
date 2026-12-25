use super::a1::{
    binop_precedence, binop_symbol, escape_excel_string_lit, format_anchor_a1, format_number_lit,
    format_sheet_qual,
};
use crate::ast::{BinOp, Expr};
use crate::fn_registry::localize_fn_name;
use crate::rewrite::{grid_to_formula_locale, quote_sheet_name, unquote_sheet_name};
use xlsx6_grid::{col_to_letters, GridLocaleId};

pub fn stringify_expr_localized(expr: &Expr, locale: GridLocaleId) -> String {
    stringify_loc_prec(expr, locale, 0, false)
}

pub fn stringify_formula_localized(expr: &Expr, locale: GridLocaleId) -> String {
    format!("={}", stringify_expr_localized(expr, locale))
}

fn stringify_loc_prec(
    expr: &Expr,
    locale: GridLocaleId,
    parent_prec: u8,
    right_non_assoc: bool,
) -> String {
    let spec = locale.spec();
    let fn_loc = grid_to_formula_locale(locale);

    match expr {
        Expr::Omitted => String::new(),
        Expr::Number(n) => format_number_lit(*n, spec.decimal_sep),
        Expr::Text(s) => escape_excel_string_lit(s),
        Expr::Bool(b) => if *b { spec.bool_true } else { spec.bool_false }.to_owned(),
        Expr::ErrorLit(e) => e.as_excel_str().to_owned(),
        Expr::ArrayLit(rows) => {
            let col_sep = spec.array_col_sep.to_string();
            let row_sep = spec.array_row_sep.to_string();
            let mut row_strs = Vec::with_capacity(rows.len());
            for r in rows {
                let cols: Vec<String> = r
                    .iter()
                    .map(|e| stringify_expr_localized(e, locale))
                    .collect();
                row_strs.push(cols.join(&col_sep));
            }
            format!("{{{}}}", row_strs.join(&row_sep))
        }
        Expr::Cell(q, a) => format!("{}{}", format_sheet_qual(q), format_anchor_a1(*a)),
        Expr::SpillRef(q, a) => format!("{}{}#", format_sheet_qual(q), format_anchor_a1(*a)),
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
            } else {
                name.clone()
            }
        }
        Expr::TableRef { table, spec: tspec } => match table {
            Some(t) => format!("{}[{}]", t, tspec),
            None => format!("[{}]", tspec),
        },
        Expr::RefUnion(items) => {
            let sep = spec.list_sep.to_string();
            let parts: Vec<String> = items
                .iter()
                .map(|e| stringify_expr_localized(e, locale))
                .collect();
            format!("({})", parts.join(&sep))
        }
        Expr::RefIntersect(a, b) => {
            let core = format!(
                "{} {}",
                stringify_loc_prec(a, locale, 75, false),
                stringify_loc_prec(b, locale, 75, true)
            );
            if parent_prec > 75 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::DynamicRange(a, b) => format!(
            "{}:{}",
            stringify_loc_prec(a, locale, 80, false),
            stringify_loc_prec(b, locale, 80, true)
        ),
        Expr::Paren(inner) => format!("({})", stringify_expr_localized(inner, locale)),
        Expr::ImplicitIntersect(inner) => {
            let core = format!("@{}", stringify_loc_prec(inner, locale, 78, false));
            if parent_prec > 78 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::UnaryNeg(inner) => {
            let core = format!("-{}", stringify_loc_prec(inner, locale, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::UnaryPlus(inner) => {
            let core = format!("+{}", stringify_loc_prec(inner, locale, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Percent(inner) => {
            let core = format!("{}%", stringify_loc_prec(inner, locale, 70, false));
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
            let ls = stringify_loc_prec(lhs, locale, prec, false);
            let rs = stringify_loc_prec(rhs, locale, prec, non_assoc_rhs);
            let core = format!("{}{}{}", ls, binop_symbol(op), rs);
            if prec < parent_prec || (prec == parent_prec && right_non_assoc) {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Call(name, args) => {
            let sep = spec.list_sep.to_string();
            let loc_name = localize_fn_name(name, fn_loc);
            let rendered: Vec<String> = args
                .iter()
                .map(|e| stringify_expr_localized(e, locale))
                .collect();
            format!("{}({})", loc_name, rendered.join(&sep))
        }
        Expr::Invoke(head, args) => {
            let sep = spec.list_sep.to_string();
            let rendered: Vec<String> = args
                .iter()
                .map(|e| stringify_expr_localized(e, locale))
                .collect();
            let h_str = match head.as_ref() {
                Expr::Call(_, _) | Expr::NamedRef(_) | Expr::Paren(_) => {
                    stringify_expr_localized(head, locale)
                }
                _ => format!("({})", stringify_expr_localized(head, locale)),
            };
            format!("{}({})", h_str, rendered.join(&sep))
        }
    }
}
