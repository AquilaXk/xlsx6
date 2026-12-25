use super::a1::{
    binop_precedence, binop_symbol, escape_excel_string_lit, format_number_lit, format_sheet_qual,
};
use crate::ast::{BinOp, Expr};
use crate::rewrite::{quote_sheet_name, unquote_sheet_name};
use xlsx6_grid::{AnchorAddr, CellAddr};

pub fn format_anchor_r1c1(a: AnchorAddr, base: CellAddr) -> String {
    let r_part = if a.lock_row {
        format!("R{}", a.addr.row)
    } else if a.addr.row == base.row {
        "R".to_owned()
    } else {
        format!("R[{}]", (a.addr.row as i64) - (base.row as i64))
    };

    let c_part = if a.lock_col {
        format!("C{}", a.addr.col)
    } else if a.addr.col == base.col {
        "C".to_owned()
    } else {
        format!("C[{}]", (a.addr.col as i64) - (base.col as i64))
    };

    format!("{}{}", r_part, c_part)
}

pub fn stringify_expr_r1c1(expr: &Expr, base: CellAddr) -> String {
    stringify_r1c1_prec(expr, base, 0, false)
}

pub fn stringify_formula_r1c1(expr: &Expr, base: CellAddr) -> String {
    format!("={}", stringify_expr_r1c1(expr, base))
}

fn stringify_r1c1_prec(
    expr: &Expr,
    base: CellAddr,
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
                let cols: Vec<String> = r.iter().map(|e| stringify_expr_r1c1(e, base)).collect();
                row_strs.push(cols.join(","));
            }
            format!("{{{}}}", row_strs.join(";"))
        }
        Expr::Cell(q, a) => format!("{}{}", format_sheet_qual(q), format_anchor_r1c1(*a, base)),
        Expr::SpillRef(q, a) => {
            format!("{}{}#", format_sheet_qual(q), format_anchor_r1c1(*a, base))
        }
        Expr::Range(q, a1, a2) => format!(
            "{}{}:{}",
            format_sheet_qual(q),
            format_anchor_r1c1(*a1, base),
            format_anchor_r1c1(*a2, base)
        ),
        Expr::FullColRange(q, c1, c2) => {
            let fmt_c = |c: u16| -> String {
                if c == base.col {
                    "C".to_owned()
                } else {
                    format!("C[{}]", (c as i64) - (base.col as i64))
                }
            };
            if c1 == c2 {
                format!("{}{}", format_sheet_qual(q), fmt_c(*c1))
            } else {
                format!("{}{}:{}", format_sheet_qual(q), fmt_c(*c1), fmt_c(*c2))
            }
        }
        Expr::FullRowRange(q, r1, r2) => {
            let fmt_r = |r: u32| -> String {
                if r == base.row {
                    "R".to_owned()
                } else {
                    format!("R[{}]", (r as i64) - (base.row as i64))
                }
            };
            if r1 == r2 {
                format!("{}{}", format_sheet_qual(q), fmt_r(*r1))
            } else {
                format!("{}{}:{}", format_sheet_qual(q), fmt_r(*r1), fmt_r(*r2))
            }
        }
        Expr::NamedRef(name) => {
            if let Some((sh, nm)) = name.split_once('!') {
                let clean = unquote_sheet_name(sh);
                format!("{}!{}", quote_sheet_name(&clean), nm)
            } else {
                name.clone()
            }
        }
        Expr::TableRef { table, spec } => match table {
            Some(t) => format!("{}[{}]", t, spec),
            None => format!("[{}]", spec),
        },
        Expr::RefUnion(items) => {
            let parts: Vec<String> = items.iter().map(|e| stringify_expr_r1c1(e, base)).collect();
            format!("({})", parts.join(","))
        }
        Expr::RefIntersect(a, b) => {
            let core = format!(
                "{} {}",
                stringify_r1c1_prec(a, base, 75, false),
                stringify_r1c1_prec(b, base, 75, true)
            );
            if parent_prec > 75 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::DynamicRange(a, b) => format!(
            "{}:{}",
            stringify_r1c1_prec(a, base, 80, false),
            stringify_r1c1_prec(b, base, 80, true)
        ),
        Expr::Paren(inner) => format!("({})", stringify_expr_r1c1(inner, base)),
        Expr::ImplicitIntersect(inner) => {
            let core = format!("@{}", stringify_r1c1_prec(inner, base, 78, false));
            if parent_prec > 78 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::UnaryNeg(inner) => {
            let core = format!("-{}", stringify_r1c1_prec(inner, base, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::UnaryPlus(inner) => {
            let core = format!("+{}", stringify_r1c1_prec(inner, base, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Percent(inner) => {
            let core = format!("{}%", stringify_r1c1_prec(inner, base, 70, false));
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
            let ls = stringify_r1c1_prec(lhs, base, prec, false);
            let rs = stringify_r1c1_prec(rhs, base, prec, non_assoc_rhs);
            let core = format!("{}{}{}", ls, binop_symbol(op), rs);
            if prec < parent_prec || (prec == parent_prec && right_non_assoc) {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Call(name, args) => {
            let rendered: Vec<String> = args.iter().map(|e| stringify_expr_r1c1(e, base)).collect();
            format!("{}({})", name, rendered.join(","))
        }
        Expr::Invoke(head, args) => {
            let rendered: Vec<String> = args.iter().map(|e| stringify_expr_r1c1(e, base)).collect();
            let h_str = match head.as_ref() {
                Expr::Call(_, _) | Expr::NamedRef(_) | Expr::Paren(_) => {
                    stringify_expr_r1c1(head, base)
                }
                _ => format!("({})", stringify_expr_r1c1(head, base)),
            };
            format!("{}({})", h_str, rendered.join(","))
        }
    }
}
