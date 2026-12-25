use crate::ast::{Expr, SheetQual};
use xlsx6_grid::{letters_to_col, AnchorAddr, CalcError};

pub fn needs_sheet_single_quotes(sheet_name: &str) -> bool {
    if sheet_name.is_empty() {
        return true;
    }
    let first = match sheet_name.chars().next() {
        Some(c) => c,
        None => return true,
    };
    if first.is_ascii_digit() {
        return true;
    }
    if sheet_name.eq_ignore_ascii_case("TRUE") || sheet_name.eq_ignore_ascii_case("FALSE") {
        return true;
    }
    for ch in sheet_name.chars() {
        if !(ch.is_alphanumeric() || ch == '_' || ch == '.') {
            return true;
        }
    }
    if AnchorAddr::from_a1(sheet_name).is_ok() {
        return true;
    }
    let up = sheet_name.to_ascii_uppercase();
    if (up.starts_with('R') || up.starts_with('C'))
        && (up.len() == 1
            || up[1..]
                .chars()
                .all(|c| c.is_ascii_digit() || c == 'C' || c == 'R'))
    {
        return true;
    }
    if up.len() <= 3
        && letters_to_col(&up).is_ok()
        && sheet_name.contains(|c: char| c.is_ascii_digit())
    {
        return true;
    }
    false
}

pub fn quote_sheet_name(sheet_name: &str) -> String {
    if needs_sheet_single_quotes(sheet_name) {
        let escaped = sheet_name.replace('\'', "''");
        format!("'{}'", escaped)
    } else {
        sheet_name.to_owned()
    }
}

pub fn unquote_sheet_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        trimmed[1..trimmed.len() - 1].replace("''", "'")
    } else {
        trimmed.to_owned()
    }
}

fn rename_qual(qual: &SheetQual, old_name: &str, new_name: &str) -> SheetQual {
    match qual {
        SheetQual::Local => SheetQual::Local,
        SheetQual::Named(cur) => {
            if cur.eq_ignore_ascii_case(old_name) {
                SheetQual::Named(new_name.to_owned())
            } else {
                qual.clone()
            }
        }
    }
}

pub fn rename_sheet_in_expr(expr: &Expr, old_name: &str, new_name: &str) -> Expr {
    match expr {
        Expr::Cell(q, a) => Expr::Cell(rename_qual(q, old_name, new_name), *a),
        Expr::SpillRef(q, a) => Expr::SpillRef(rename_qual(q, old_name, new_name), *a),
        Expr::Range(q, a1, a2) => Expr::Range(rename_qual(q, old_name, new_name), *a1, *a2),
        Expr::FullRowRange(q, r1, r2) => {
            Expr::FullRowRange(rename_qual(q, old_name, new_name), *r1, *r2)
        }
        Expr::FullColRange(q, c1, c2) => {
            Expr::FullColRange(rename_qual(q, old_name, new_name), *c1, *c2)
        }
        Expr::NamedRef(s) => {
            if let Some((sh, rest)) = s.split_once('!') {
                let clean_sh = unquote_sheet_name(sh);
                if clean_sh.eq_ignore_ascii_case(old_name) {
                    return Expr::NamedRef(format!("{}!{}", new_name, rest));
                }
            }
            expr.clone()
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| rename_sheet_in_expr(e, old_name, new_name))
                        .collect()
                })
                .collect(),
        ),
        Expr::RefUnion(items) => Expr::RefUnion(
            items
                .iter()
                .map(|e| rename_sheet_in_expr(e, old_name, new_name))
                .collect(),
        ),
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(rename_sheet_in_expr(a, old_name, new_name)),
            Box::new(rename_sheet_in_expr(b, old_name, new_name)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(rename_sheet_in_expr(a, old_name, new_name)),
            Box::new(rename_sheet_in_expr(b, old_name, new_name)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(rename_sheet_in_expr(a, old_name, new_name))),
        Expr::ImplicitIntersect(a) => {
            Expr::ImplicitIntersect(Box::new(rename_sheet_in_expr(a, old_name, new_name)))
        }
        Expr::UnaryNeg(a) => Expr::UnaryNeg(Box::new(rename_sheet_in_expr(a, old_name, new_name))),
        Expr::UnaryPlus(a) => {
            Expr::UnaryPlus(Box::new(rename_sheet_in_expr(a, old_name, new_name)))
        }
        Expr::Percent(a) => Expr::Percent(Box::new(rename_sheet_in_expr(a, old_name, new_name))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(rename_sheet_in_expr(a, old_name, new_name)),
            Box::new(rename_sheet_in_expr(b, old_name, new_name)),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|e| rename_sheet_in_expr(e, old_name, new_name))
                .collect(),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(rename_sheet_in_expr(head, old_name, new_name)),
            args.iter()
                .map(|e| rename_sheet_in_expr(e, old_name, new_name))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn is_deleted_qual(q: &SheetQual, deleted_name: &str) -> bool {
    matches!(q, SheetQual::Named(cur) if cur.eq_ignore_ascii_case(deleted_name))
}

pub fn delete_sheet_in_expr(expr: &Expr, deleted_name: &str) -> Expr {
    match expr {
        Expr::Cell(q, _)
        | Expr::SpillRef(q, _)
        | Expr::Range(q, _, _)
        | Expr::FullRowRange(q, _, _)
        | Expr::FullColRange(q, _, _) => {
            if is_deleted_qual(q, deleted_name) {
                Expr::ErrorLit(CalcError::Ref)
            } else {
                expr.clone()
            }
        }
        Expr::NamedRef(s) => {
            if let Some((sh, _)) = s.split_once('!') {
                if unquote_sheet_name(sh).eq_ignore_ascii_case(deleted_name) {
                    return Expr::ErrorLit(CalcError::Ref);
                }
            }
            expr.clone()
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| delete_sheet_in_expr(e, deleted_name))
                        .collect()
                })
                .collect(),
        ),
        Expr::RefUnion(items) => Expr::RefUnion(
            items
                .iter()
                .map(|e| delete_sheet_in_expr(e, deleted_name))
                .collect(),
        ),
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(delete_sheet_in_expr(a, deleted_name)),
            Box::new(delete_sheet_in_expr(b, deleted_name)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(delete_sheet_in_expr(a, deleted_name)),
            Box::new(delete_sheet_in_expr(b, deleted_name)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(delete_sheet_in_expr(a, deleted_name))),
        Expr::ImplicitIntersect(a) => {
            Expr::ImplicitIntersect(Box::new(delete_sheet_in_expr(a, deleted_name)))
        }
        Expr::UnaryNeg(a) => Expr::UnaryNeg(Box::new(delete_sheet_in_expr(a, deleted_name))),
        Expr::UnaryPlus(a) => Expr::UnaryPlus(Box::new(delete_sheet_in_expr(a, deleted_name))),
        Expr::Percent(a) => Expr::Percent(Box::new(delete_sheet_in_expr(a, deleted_name))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(delete_sheet_in_expr(a, deleted_name)),
            Box::new(delete_sheet_in_expr(b, deleted_name)),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|e| delete_sheet_in_expr(e, deleted_name))
                .collect(),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(delete_sheet_in_expr(head, deleted_name)),
            args.iter()
                .map(|e| delete_sheet_in_expr(e, deleted_name))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub fn rename_defined_name_in_expr(expr: &Expr, old_name: &str, new_name: &str) -> Expr {
    match expr {
        Expr::NamedRef(cur) => {
            if let Some((sh, nm)) = cur.split_once('!') {
                if nm.eq_ignore_ascii_case(old_name) {
                    return Expr::NamedRef(format!("{}!{}", sh, new_name));
                }
            } else if cur.eq_ignore_ascii_case(old_name) {
                return Expr::NamedRef(new_name.to_owned());
            }
            expr.clone()
        }
        Expr::Call(fn_name, args) => {
            let next_head = if fn_name.eq_ignore_ascii_case(old_name) {
                new_name.to_owned()
            } else {
                fn_name.clone()
            };
            Expr::Call(
                next_head,
                args.iter()
                    .map(|e| rename_defined_name_in_expr(e, old_name, new_name))
                    .collect(),
            )
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| rename_defined_name_in_expr(e, old_name, new_name))
                        .collect()
                })
                .collect(),
        ),
        Expr::RefUnion(items) => Expr::RefUnion(
            items
                .iter()
                .map(|e| rename_defined_name_in_expr(e, old_name, new_name))
                .collect(),
        ),
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(rename_defined_name_in_expr(a, old_name, new_name)),
            Box::new(rename_defined_name_in_expr(b, old_name, new_name)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(rename_defined_name_in_expr(a, old_name, new_name)),
            Box::new(rename_defined_name_in_expr(b, old_name, new_name)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(rename_defined_name_in_expr(a, old_name, new_name))),
        Expr::ImplicitIntersect(a) => {
            Expr::ImplicitIntersect(Box::new(rename_defined_name_in_expr(a, old_name, new_name)))
        }
        Expr::UnaryNeg(a) => {
            Expr::UnaryNeg(Box::new(rename_defined_name_in_expr(a, old_name, new_name)))
        }
        Expr::UnaryPlus(a) => {
            Expr::UnaryPlus(Box::new(rename_defined_name_in_expr(a, old_name, new_name)))
        }
        Expr::Percent(a) => {
            Expr::Percent(Box::new(rename_defined_name_in_expr(a, old_name, new_name)))
        }
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(rename_defined_name_in_expr(a, old_name, new_name)),
            Box::new(rename_defined_name_in_expr(b, old_name, new_name)),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(rename_defined_name_in_expr(head, old_name, new_name)),
            args.iter()
                .map(|e| rename_defined_name_in_expr(e, old_name, new_name))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub fn rename_table_in_expr(expr: &Expr, old_table: &str, new_table: &str) -> Expr {
    match expr {
        Expr::TableRef { table, spec } => {
            let next_t = match table {
                Some(cur) if cur.eq_ignore_ascii_case(old_table) => Some(new_table.to_owned()),
                other => other.clone(),
            };
            Expr::TableRef {
                table: next_t,
                spec: spec.clone(),
            }
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|e| rename_table_in_expr(e, old_table, new_table))
                        .collect()
                })
                .collect(),
        ),
        Expr::RefUnion(items) => Expr::RefUnion(
            items
                .iter()
                .map(|e| rename_table_in_expr(e, old_table, new_table))
                .collect(),
        ),
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(rename_table_in_expr(a, old_table, new_table)),
            Box::new(rename_table_in_expr(b, old_table, new_table)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(rename_table_in_expr(a, old_table, new_table)),
            Box::new(rename_table_in_expr(b, old_table, new_table)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(rename_table_in_expr(a, old_table, new_table))),
        Expr::ImplicitIntersect(a) => {
            Expr::ImplicitIntersect(Box::new(rename_table_in_expr(a, old_table, new_table)))
        }
        Expr::UnaryNeg(a) => {
            Expr::UnaryNeg(Box::new(rename_table_in_expr(a, old_table, new_table)))
        }
        Expr::UnaryPlus(a) => {
            Expr::UnaryPlus(Box::new(rename_table_in_expr(a, old_table, new_table)))
        }
        Expr::Percent(a) => Expr::Percent(Box::new(rename_table_in_expr(a, old_table, new_table))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(rename_table_in_expr(a, old_table, new_table)),
            Box::new(rename_table_in_expr(b, old_table, new_table)),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|e| rename_table_in_expr(e, old_table, new_table))
                .collect(),
        ),
        Expr::Invoke(head, args) => Expr::Invoke(
            Box::new(rename_table_in_expr(head, old_table, new_table)),
            args.iter()
                .map(|e| rename_table_in_expr(e, old_table, new_table))
                .collect(),
        ),
        other => other.clone(),
    }
}
