use crate::ast::{BinOp, Expr, SheetQual};
use crate::rewrite::quote_sheet_name;
use xlsx6_grid::{col_to_letters, AnchorAddr};

pub fn format_sheet_qual(qual: &SheetQual) -> String {
    match qual {
        SheetQual::Local => String::new(),
        SheetQual::Named(sh) => format!("{}!", quote_sheet_name(sh)),
    }
}

pub fn format_anchor_a1(a: AnchorAddr) -> String {
    format!(
        "{}{}{}{}",
        if a.lock_col { "$" } else { "" },
        col_to_letters(a.addr.col),
        if a.lock_row { "$" } else { "" },
        a.addr.row
    )
}

pub fn binop_precedence(op: &BinOp) -> u8 {
    match op {
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 10,
        BinOp::Concat => 20,
        BinOp::Add | BinOp::Sub => 30,
        BinOp::Mul | BinOp::Div => 40,
        BinOp::Pow => 60,
    }
}

pub fn binop_symbol(op: &BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Pow => "^",
        BinOp::Concat => "&",
        BinOp::Eq => "=",
        BinOp::Ne => "<>",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
    }
}

pub fn escape_excel_string_lit(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

pub fn format_number_lit(n: f64, dec_sep: char) -> String {
    if !n.is_finite() {
        return "#NUM!".to_owned();
    }
    let clean = if n == 0.0 { 0.0 } else { n };
    let s = if clean.fract() == 0.0 && clean.abs() < 1e15 {
        format!("{:.0}", clean)
    } else {
        format!("{}", clean)
    };
    if dec_sep == '.' {
        s
    } else {
        s.replace('.', &dec_sep.to_string())
    }
}

pub fn stringify_expr_a1(expr: &Expr) -> String {
    stringify_a1_prec(expr, 0, false)
}

pub fn stringify_formula_a1(expr: &Expr) -> String {
    format!("={}", stringify_expr_a1(expr))
}

fn stringify_a1_prec(expr: &Expr, parent_prec: u8, right_non_assoc: bool) -> String {
    match expr {
        Expr::Omitted => String::new(),
        Expr::Number(n) => format_number_lit(*n, '.'),
        Expr::Text(s) => escape_excel_string_lit(s),
        Expr::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Expr::ErrorLit(e) => e.as_excel_str().to_owned(),
        Expr::ArrayLit(rows) => {
            let mut row_strs = Vec::with_capacity(rows.len());
            for r in rows {
                let cols: Vec<String> = r.iter().map(stringify_expr_a1).collect();
                row_strs.push(cols.join(","));
            }
            format!("{{{}}}", row_strs.join(";"))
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
                let clean = crate::rewrite::unquote_sheet_name(sh);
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
            let parts: Vec<String> = items.iter().map(stringify_expr_a1).collect();
            format!("({})", parts.join(","))
        }
        Expr::RefIntersect(a, b) => {
            let core = format!(
                "{} {}",
                stringify_a1_prec(a, 75, false),
                stringify_a1_prec(b, 75, true)
            );
            if parent_prec > 75 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::DynamicRange(a, b) => format!(
            "{}:{}",
            stringify_a1_prec(a, 80, false),
            stringify_a1_prec(b, 80, true)
        ),
        Expr::Paren(inner) => format!("({})", stringify_expr_a1(inner)),
        Expr::ImplicitIntersect(inner) => {
            let core = format!("@{}", stringify_a1_prec(inner, 78, false));
            if parent_prec > 78 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::UnaryNeg(inner) => {
            let core = format!("-{}", stringify_a1_prec(inner, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::UnaryPlus(inner) => {
            let core = format!("+{}", stringify_a1_prec(inner, 65, false));
            if parent_prec > 65 {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Percent(inner) => {
            let core = format!("{}%", stringify_a1_prec(inner, 70, false));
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
            let ls = stringify_a1_prec(lhs, prec, false);
            let rs = stringify_a1_prec(rhs, prec, non_assoc_rhs);
            let core = format!("{}{}{}", ls, binop_symbol(op), rs);
            if prec < parent_prec || (prec == parent_prec && right_non_assoc) {
                format!("({})", core)
            } else {
                core
            }
        }
        Expr::Call(name, args) => {
            let rendered: Vec<String> = args.iter().map(stringify_expr_a1).collect();
            format!("{}({})", name, rendered.join(","))
        }
        Expr::Invoke(head, args) => {
            let rendered: Vec<String> = args.iter().map(stringify_expr_a1).collect();
            let h_str = match head.as_ref() {
                Expr::Call(_, _) | Expr::NamedRef(_) | Expr::Paren(_) => stringify_expr_a1(head),
                _ => format!("({})", stringify_expr_a1(head)),
            };
            format!("{}({})", h_str, rendered.join(","))
        }
    }
}
