use super::*;

// ============================================================================
// 2. Algebraic Canonicalizer & Simplifier (`simplify_expr`)
// ============================================================================

#[inline]
pub(super) fn clean_num(n: f64) -> f64 {
    if n.abs() <= 1e-15 {
        0.0
    } else {
        n
    }
}

#[inline]
pub(super) fn num_expr(n: f64) -> Expr {
    Expr::Number(clean_num(n))
}

#[inline]
pub(super) fn is_num(e: &Expr, target: f64) -> bool {
    matches!(e, Expr::Number(n) if (*n - target).abs() <= ZERO_TOL)
}

#[inline]
pub(super) fn as_num(e: &Expr) -> Option<f64> {
    match e {
        Expr::Number(n) if n.is_finite() => Some(*n),
        Expr::UnaryNeg(inner) => as_num(inner).map(|v| -v),
        _ => None,
    }
}

#[inline]
pub(super) fn is_int_f64(x: f64) -> bool {
    x.is_finite() && (x - x.round()).abs() <= 1e-12 && x.abs() <= 1e9
}

#[inline]
pub(super) fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::Binary(op, Box::new(l), Box::new(r))
}

#[inline]
pub(super) fn call1(name: &str, arg: Expr) -> Expr {
    Expr::Call(name.to_owned(), vec![arg])
}

#[inline]
pub(super) fn call2(name: &str, a: Expr, b: Expr) -> Expr {
    Expr::Call(name.to_owned(), vec![a, b])
}

pub(super) fn expr_rank(e: &Expr) -> u8 {
    match e {
        Expr::Number(_) => 0,
        Expr::Bool(_) => 1,
        Expr::Text(_) => 2,
        Expr::Cell(_, _) => 3,
        Expr::NamedRef(_) => 4,
        Expr::Range(_, _, _) => 5,
        Expr::Call(_, _) => 6,
        Expr::Binary(BinOp::Pow, _, _) => 7,
        Expr::Binary(BinOp::Mul, _, _) => 8,
        Expr::Binary(BinOp::Div, _, _) => 9,
        Expr::Binary(BinOp::Add, _, _) => 10,
        Expr::Binary(BinOp::Sub, _, _) => 11,
        Expr::UnaryNeg(_) => 12,
        _ => 13,
    }
}

pub(super) fn cmp_binop(a: &BinOp, b: &BinOp) -> Ordering {
    let tag = |op: &BinOp| -> u8 {
        match op {
            BinOp::Add => 0,
            BinOp::Sub => 1,
            BinOp::Mul => 2,
            BinOp::Div => 3,
            BinOp::Pow => 4,
            BinOp::Concat => 5,
            BinOp::Eq => 6,
            BinOp::Ne => 7,
            BinOp::Lt => 8,
            BinOp::Le => 9,
            BinOp::Gt => 10,
            BinOp::Ge => 11,
        }
    };
    tag(a).cmp(&tag(b))
}

/// Deterministic total structural ordering over `Expr` for canonical sorting of
/// commutative sums and products.
pub fn cmp_expr_canonical(a: &Expr, b: &Expr) -> Ordering {
    let ra = expr_rank(a);
    let rb = expr_rank(b);
    if ra != rb {
        return ra.cmp(&rb);
    }
    match (a, b) {
        (Expr::Number(x), Expr::Number(y)) => x.total_cmp(y),
        (Expr::Bool(x), Expr::Bool(y)) => x.cmp(y),
        (Expr::Text(x), Expr::Text(y)) => x.cmp(y),
        (Expr::NamedRef(x), Expr::NamedRef(y)) => x.cmp(y),
        (Expr::Cell(qa, aa), Expr::Cell(qb, ab)) => {
            cmp_sheet_qual(qa, qb).then_with(|| aa.addr.cmp(&ab.addr))
        }
        (Expr::Range(qa, a1, a2), Expr::Range(qb, b1, b2)) => cmp_sheet_qual(qa, qb)
            .then_with(|| a1.addr.cmp(&b1.addr))
            .then_with(|| a2.addr.cmp(&b2.addr)),
        (Expr::UnaryNeg(x), Expr::UnaryNeg(y))
        | (Expr::UnaryPlus(x), Expr::UnaryPlus(y))
        | (Expr::Paren(x), Expr::Paren(y))
        | (Expr::Percent(x), Expr::Percent(y)) => cmp_expr_canonical(x, y),
        (Expr::Binary(oa, la, ra_e), Expr::Binary(ob, lb, rb_e)) => cmp_binop(oa, ob)
            .then_with(|| cmp_expr_canonical(la, lb))
            .then_with(|| cmp_expr_canonical(ra_e, rb_e)),
        (Expr::Call(na, aa), Expr::Call(nb, ab)) => na
            .to_ascii_uppercase()
            .cmp(&nb.to_ascii_uppercase())
            .then_with(|| aa.len().cmp(&ab.len()))
            .then_with(|| {
                for (x, y) in aa.iter().zip(ab.iter()) {
                    let ord = cmp_expr_canonical(x, y);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                Ordering::Equal
            }),
        _ => Ordering::Equal,
    }
}

/// Checks structural canonical equivalence between two expressions (ignoring `$` locks).
pub fn expr_structurally_equal(a: &Expr, b: &Expr) -> bool {
    match (a, b) {
        (Expr::Number(x), Expr::Number(y)) => (x - y).abs() <= ZERO_TOL,
        (Expr::Bool(x), Expr::Bool(y)) => x == y,
        (Expr::Text(x), Expr::Text(y)) => x == y,
        (Expr::ErrorLit(x), Expr::ErrorLit(y)) => x == y,
        (Expr::Omitted, Expr::Omitted) => true,
        (Expr::NamedRef(x), Expr::NamedRef(y)) => x.eq_ignore_ascii_case(y),
        (Expr::Cell(qa, aa), Expr::Cell(qb, ab)) => sheet_qual_eq_ci(qa, qb) && aa.addr == ab.addr,
        (Expr::Range(qa, a1, a2), Expr::Range(qb, b1, b2)) => {
            sheet_qual_eq_ci(qa, qb)
                && a1.addr.row.min(a2.addr.row) == b1.addr.row.min(b2.addr.row)
                && a1.addr.row.max(a2.addr.row) == b1.addr.row.max(b2.addr.row)
                && a1.addr.col.min(a2.addr.col) == b1.addr.col.min(b2.addr.col)
                && a1.addr.col.max(a2.addr.col) == b1.addr.col.max(b2.addr.col)
        }
        (Expr::UnaryNeg(x), Expr::UnaryNeg(y))
        | (Expr::UnaryPlus(x), Expr::UnaryPlus(y))
        | (Expr::Paren(x), Expr::Paren(y))
        | (Expr::Percent(x), Expr::Percent(y)) => expr_structurally_equal(x, y),
        (Expr::Binary(oa, la, ra), Expr::Binary(ob, lb, rb)) => {
            oa == ob && expr_structurally_equal(la, lb) && expr_structurally_equal(ra, rb)
        }
        (Expr::Call(na, aa), Expr::Call(nb, ab)) => {
            na.eq_ignore_ascii_case(nb)
                && aa.len() == ab.len()
                && aa
                    .iter()
                    .zip(ab.iter())
                    .all(|(x, y)| expr_structurally_equal(x, y))
        }
        _ => a == b,
    }
}

/// Simplifies and canonicalizes an `Expr` to a fixed point (bounded to 12 passes).
/// Performs constant folding, identity/zero laws, power folding, transcendental reductions,
/// and associative/commutative term & factor collection.
pub fn simplify_expr(expr: &Expr) -> Expr {
    simplify_expr_with_limit(expr, 12)
}

/// Simplifies an `Expr` running up to `max_passes` bottom-up canonicalization passes.
pub fn simplify_expr_with_limit(expr: &Expr, max_passes: usize) -> Expr {
    let mut curr = expr.clone();
    for _ in 0..max_passes.max(1) {
        let next = simplify_once(&curr, 0);
        if expr_structurally_equal(&curr, &next) {
            return next;
        }
        curr = next;
    }
    curr
}

pub(super) fn simplify_once(expr: &Expr, depth: usize) -> Expr {
    if depth > MAX_SYMBOLIC_DEPTH {
        return expr.clone();
    }
    match expr {
        Expr::Number(n) => num_expr(*n),
        Expr::Paren(inner) | Expr::UnaryPlus(inner) => simplify_once(inner, depth + 1),
        Expr::Percent(inner) => {
            let s = simplify_once(inner, depth + 1);
            if let Some(v) = as_num(&s) {
                num_expr(v * 0.01)
            } else {
                simplify_mul_div(&bin(BinOp::Mul, num_expr(0.01), s))
            }
        }
        Expr::UnaryNeg(inner) => {
            let s = simplify_once(inner, depth + 1);
            negate_expr(s)
        }
        Expr::Binary(op, l, r) => {
            let sl = simplify_once(l, depth + 1);
            let sr = simplify_once(r, depth + 1);
            match op {
                BinOp::Add | BinOp::Sub => simplify_add_sub(&bin(op.clone(), sl, sr)),
                BinOp::Mul | BinOp::Div => simplify_mul_div(&bin(op.clone(), sl, sr)),
                BinOp::Pow => simplify_pow(sl, sr),
                _ => simplify_other_binary(op, sl, sr),
            }
        }
        Expr::Call(name, args) => {
            let s_args: Vec<Expr> = args.iter().map(|a| simplify_once(a, depth + 1)).collect();
            simplify_call(name, s_args)
        }
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| r.iter().map(|e| simplify_once(e, depth + 1)).collect())
                .collect(),
        ),
        other => other.clone(),
    }
}

pub(super) fn negate_expr(e: Expr) -> Expr {
    match e {
        Expr::Number(n) => num_expr(-n),
        Expr::UnaryNeg(inner) => *inner,
        Expr::Binary(BinOp::Mul, l, r) => {
            if let Some(c) = as_num(&l) {
                simplify_mul_div(&bin(BinOp::Mul, num_expr(-c), *r))
            } else if let Some(c) = as_num(&r) {
                simplify_mul_div(&bin(BinOp::Mul, num_expr(-c), *l))
            } else {
                Expr::UnaryNeg(Box::new(bin(BinOp::Mul, *l, *r)))
            }
        }
        Expr::Binary(BinOp::Sub, l, r) => bin(BinOp::Sub, *r, *l),
        other => Expr::UnaryNeg(Box::new(other)),
    }
}

/// Splits a multiplicative expression into `(numeric_coeff, remaining_term)` for additive
/// like-term collection (e.g. `3 * A1 -> (3.0, A1)`, `-A1 -> (-1.0, A1)`).
pub(super) fn split_coeff_and_base(e: &Expr) -> (f64, Option<Expr>) {
    match e {
        Expr::Number(n) => (*n, None),
        Expr::UnaryNeg(inner) => {
            let (c, base) = split_coeff_and_base(inner);
            (-c, base)
        }
        Expr::Binary(BinOp::Mul, l, r) => {
            if let Some(c) = as_num(l) {
                let (c2, base) = split_coeff_and_base(r);
                (c * c2, base)
            } else if let Some(c) = as_num(r) {
                let (c2, base) = split_coeff_and_base(l);
                (c * c2, base)
            } else {
                (1.0, Some(e.clone()))
            }
        }
        Expr::Binary(BinOp::Div, l, r) => {
            if let Some(d) = as_num(r) {
                if d.abs() > ZERO_TOL {
                    let (c, base) = split_coeff_and_base(l);
                    return (c / d, base);
                }
            }
            (1.0, Some(e.clone()))
        }
        other => (1.0, Some(other.clone())),
    }
}

pub(super) fn flatten_additive(
    e: &Expr,
    sign: f64,
    const_acc: &mut f64,
    terms: &mut Vec<(f64, Expr)>,
) {
    match e {
        Expr::Number(n) => *const_acc += sign * (*n),
        Expr::UnaryNeg(inner) => flatten_additive(inner, -sign, const_acc, terms),
        Expr::UnaryPlus(inner) | Expr::Paren(inner) => {
            flatten_additive(inner, sign, const_acc, terms)
        }
        Expr::Binary(BinOp::Add, l, r) => {
            flatten_additive(l, sign, const_acc, terms);
            flatten_additive(r, sign, const_acc, terms);
        }
        Expr::Binary(BinOp::Sub, l, r) => {
            flatten_additive(l, sign, const_acc, terms);
            flatten_additive(r, -sign, const_acc, terms);
        }
        other => {
            let (c, base_opt) = split_coeff_and_base(other);
            let scaled = sign * c;
            match base_opt {
                None => *const_acc += scaled,
                Some(base) => {
                    if scaled.abs() > ZERO_TOL {
                        terms.push((scaled, base));
                    }
                }
            }
        }
    }
}

/// Flattens nested sums/differences, collects identical symbolic terms, folds numeric
/// constants, sorts canonically, and rebuilds a minimal AST.
pub(super) fn simplify_add_sub(expr: &Expr) -> Expr {
    let mut const_acc = 0.0;
    let mut raw_terms: Vec<(f64, Expr)> = Vec::new();
    flatten_additive(expr, 1.0, &mut const_acc, &mut raw_terms);

    // Combine like bases by structural equality
    let mut merged: Vec<(f64, Expr)> = Vec::new();
    for (c, base) in raw_terms {
        if let Some(slot) = merged
            .iter_mut()
            .find(|(_, existing)| expr_structurally_equal(existing, &base))
        {
            slot.0 += c;
        } else {
            merged.push((c, base));
        }
    }
    merged.retain(|(c, _)| c.abs() > ZERO_TOL);
    merged.sort_by(|a, b| cmp_expr_canonical(&a.1, &b.1));

    const_acc = clean_num(const_acc);

    // Build ordered signed terms (variables first, trailing constant last if non-zero)
    let mut signed_items: Vec<(bool, Expr)> = Vec::with_capacity(merged.len() + 1);
    for (c, base) in merged {
        let is_neg = c < 0.0;
        let abs_c = c.abs();
        let mag_expr = if (abs_c - 1.0).abs() <= ZERO_TOL {
            base
        } else {
            bin(BinOp::Mul, num_expr(abs_c), base)
        };
        signed_items.push((is_neg, mag_expr));
    }
    if const_acc.abs() > ZERO_TOL {
        signed_items.push((const_acc < 0.0, num_expr(const_acc.abs())));
    }

    if signed_items.is_empty() {
        return num_expr(0.0);
    }

    // Prefer a leading positive term if one exists so `B1 - A1` doesn't render as `-A1 + B1`
    if signed_items[0].0 {
        if let Some(pos_idx) = signed_items.iter().position(|(neg, _)| !*neg) {
            let item = signed_items.remove(pos_idx);
            signed_items.insert(0, item);
        }
    }

    let mut iter = signed_items.into_iter();
    let Some((first_neg, first_expr)) = iter.next() else {
        return num_expr(0.0);
    };
    let mut acc = if first_neg {
        negate_expr(first_expr)
    } else {
        first_expr
    };
    for (is_neg, item) in iter {
        if is_neg {
            acc = bin(BinOp::Sub, acc, item);
        } else {
            acc = bin(BinOp::Add, acc, item);
        }
    }
    acc
}

pub(super) fn flatten_multiplicative(
    e: &Expr,
    exp_sign: f64,
    num_coeff: &mut f64,
    zero_hit: &mut bool,
    div_zero_hit: &mut bool,
    factors: &mut Vec<(Expr, Expr)>,
) {
    if *div_zero_hit {
        return;
    }
    match e {
        Expr::Number(n) => {
            if exp_sign > 0.0 {
                if n.abs() <= ZERO_TOL {
                    *zero_hit = true;
                } else {
                    *num_coeff *= *n;
                }
            } else if n.abs() <= ZERO_TOL {
                *div_zero_hit = true;
            } else {
                *num_coeff /= *n;
            }
        }
        Expr::UnaryNeg(inner) => {
            *num_coeff = -*num_coeff;
            flatten_multiplicative(inner, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::UnaryPlus(inner) | Expr::Paren(inner) => {
            flatten_multiplicative(inner, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::Binary(BinOp::Mul, l, r) => {
            flatten_multiplicative(l, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
            flatten_multiplicative(r, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::Binary(BinOp::Div, l, r) => {
            flatten_multiplicative(l, exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
            flatten_multiplicative(r, -exp_sign, num_coeff, zero_hit, div_zero_hit, factors);
        }
        Expr::Binary(BinOp::Pow, base, exp) => {
            let signed_exp = if exp_sign > 0.0 {
                (**exp).clone()
            } else {
                negate_expr((**exp).clone())
            };
            factors.push(((**base).clone(), signed_exp));
        }
        other => {
            factors.push((other.clone(), num_expr(exp_sign)));
        }
    }
}

/// Flattens nested products/quotients/powers, collects powers of identical bases,
/// cancels common numerator/denominator factors, folds constants, and rebuilds minimal AST.
pub(super) fn simplify_mul_div(expr: &Expr) -> Expr {
    let mut num_coeff = 1.0;
    let mut zero_hit = false;
    let mut div_zero_hit = false;
    let mut raw_factors: Vec<(Expr, Expr)> = Vec::new();
    flatten_multiplicative(
        expr,
        1.0,
        &mut num_coeff,
        &mut zero_hit,
        &mut div_zero_hit,
        &mut raw_factors,
    );

    if div_zero_hit {
        return expr.clone();
    }
    if zero_hit || num_coeff.abs() <= ZERO_TOL {
        return num_expr(0.0);
    }

    // Merge identical bases by adding their exponents
    let mut merged: Vec<(Expr, Expr)> = Vec::new();
    for (base, exp) in raw_factors {
        if let Some(slot) = merged
            .iter_mut()
            .find(|(existing_base, _)| expr_structurally_equal(existing_base, &base))
        {
            let combined = simplify_add_sub(&bin(BinOp::Add, slot.1.clone(), exp));
            slot.1 = combined;
        } else {
            merged.push((base, exp));
        }
    }

    // Separate numerator (positive/symbolic exponent) vs denominator (negative constant exponent)
    let mut num_factors: Vec<Expr> = Vec::new();
    let mut den_factors: Vec<Expr> = Vec::new();

    for (base, exp) in merged {
        if is_num(&exp, 0.0) {
            continue;
        }
        if let Some(e_num) = as_num(&exp) {
            if e_num < 0.0 {
                let pos = -e_num;
                let term = if (pos - 1.0).abs() <= ZERO_TOL {
                    base
                } else {
                    simplify_pow(base, num_expr(pos))
                };
                den_factors.push(term);
            } else {
                let term = if (e_num - 1.0).abs() <= ZERO_TOL {
                    base
                } else {
                    simplify_pow(base, num_expr(e_num))
                };
                num_factors.push(term);
            }
        } else {
            num_factors.push(simplify_pow(base, exp));
        }
    }

    num_factors.sort_by(cmp_expr_canonical);
    den_factors.sort_by(cmp_expr_canonical);

    let is_neg = num_coeff < 0.0;
    let abs_c = clean_num(num_coeff.abs());

    // Build numerator product
    let mut num_opt: Option<Expr> = None;
    if (abs_c - 1.0).abs() > ZERO_TOL || num_factors.is_empty() {
        num_opt = Some(num_expr(abs_c));
    }
    for f in num_factors {
        num_opt = Some(match num_opt {
            None => f,
            Some(acc) => bin(BinOp::Mul, acc, f),
        });
    }
    let numerator = num_opt.unwrap_or_else(|| num_expr(1.0));

    let combined = if den_factors.is_empty() {
        numerator
    } else {
        let mut den_iter = den_factors.into_iter();
        let mut den = den_iter.next().unwrap_or_else(|| num_expr(1.0));
        for f in den_iter {
            den = bin(BinOp::Mul, den, f);
        }
        bin(BinOp::Div, numerator, den)
    };

    if is_neg {
        negate_expr(combined)
    } else {
        combined
    }
}

/// Simplifies `base ^ exp` using power identity laws, constant folding, and nested power folding.
pub(super) fn simplify_pow(base: Expr, exp: Expr) -> Expr {
    if is_num(&exp, 0.0) {
        return num_expr(1.0);
    }
    if is_num(&exp, 1.0) {
        return base;
    }
    if is_num(&base, 1.0) {
        return num_expr(1.0);
    }
    if let (Some(b), Some(e)) = (as_num(&base), as_num(&exp)) {
        if !(b == 0.0 && e <= 0.0) {
            let val = b.powf(e);
            if val.is_finite() {
                return num_expr(val);
            }
        }
    }
    if is_num(&base, 0.0) {
        if let Some(e) = as_num(&exp) {
            if e > 0.0 {
                return num_expr(0.0);
            }
        }
    }
    // Fold (a ^ b) ^ c -> a ^ (b * c) when c is an integer (preserves domain/sign semantics)
    if let Expr::Binary(BinOp::Pow, inner_b, inner_e) = &base {
        if let Some(c) = as_num(&exp) {
            if is_int_f64(c) {
                let prod_exp = simplify_mul_div(&bin(BinOp::Mul, (**inner_e).clone(), num_expr(c)));
                return simplify_pow((**inner_b).clone(), prod_exp);
            }
        }
    }
    // SQRT(x) ^ 2 -> x
    if is_num(&exp, 2.0) {
        if let Expr::Call(name, args) = &base {
            if name.eq_ignore_ascii_case("SQRT") && args.len() == 1 {
                return args[0].clone();
            }
        }
    }
    // (-x) ^ (2k) -> x ^ (2k)
    if let Expr::UnaryNeg(inner) = &base {
        if let Some(e) = as_num(&exp) {
            if is_int_f64(e) && (e.round() as i64) % 2 == 0 {
                return simplify_pow((**inner).clone(), exp);
            }
        }
    }
    bin(BinOp::Pow, base, exp)
}

pub(super) fn simplify_other_binary(op: &BinOp, l: Expr, r: Expr) -> Expr {
    if let (Some(a), Some(b)) = (as_num(&l), as_num(&r)) {
        match op {
            BinOp::Eq => return Expr::Bool((a - b).abs() <= ZERO_TOL),
            BinOp::Ne => return Expr::Bool((a - b).abs() > ZERO_TOL),
            BinOp::Lt => return Expr::Bool(a < b),
            BinOp::Le => return Expr::Bool(a <= b),
            BinOp::Gt => return Expr::Bool(a > b),
            BinOp::Ge => return Expr::Bool(a >= b),
            _ => {}
        }
    }
    bin(op.clone(), l, r)
}

pub(super) fn simplify_call(name: &str, args: Vec<Expr>) -> Expr {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "POWER" if args.len() == 2 => simplify_pow(args[0].clone(), args[1].clone()),
        "EXP" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.exp();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::Call(inner_fn, inner_args) = &args[0] {
                if inner_fn.eq_ignore_ascii_case("LN") && inner_args.len() == 1 {
                    return inner_args[0].clone();
                }
            }
            call1("EXP", args[0].clone())
        }
        "LN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x > 0.0 {
                    return num_expr(x.ln());
                }
            }
            if let Expr::Call(inner_fn, inner_args) = &args[0] {
                if inner_fn.eq_ignore_ascii_case("EXP") && inner_args.len() == 1 {
                    return inner_args[0].clone();
                }
            }
            call1("LN", args[0].clone())
        }
        "LOG10" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x > 0.0 {
                    return num_expr(x.log10());
                }
            }
            call1("LOG10", args[0].clone())
        }
        "LOG" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x > 0.0 {
                    return num_expr(x.log10());
                }
            }
            call1("LOG", args[0].clone())
        }
        "LOG" if args.len() == 2 => {
            if let (Some(x), Some(b)) = (as_num(&args[0]), as_num(&args[1])) {
                if x > 0.0 && b > 0.0 && (b - 1.0).abs() > ZERO_TOL {
                    return num_expr(x.ln() / b.ln());
                }
            }
            if is_num(&args[0], 1.0) {
                return num_expr(0.0);
            }
            if expr_structurally_equal(&args[0], &args[1]) {
                return num_expr(1.0);
            }
            call2("LOG", args[0].clone(), args[1].clone())
        }
        "SQRT" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if x >= 0.0 {
                    return num_expr(x.sqrt());
                }
            }
            if let Expr::Binary(BinOp::Pow, b, e) = &args[0] {
                if is_num(e, 2.0) {
                    return call1("ABS", (**b).clone());
                }
            }
            call1("SQRT", args[0].clone())
        }
        "ABS" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.abs());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return call1("ABS", (**inner).clone());
            }
            if let Expr::Call(inner_fn, _) = &args[0] {
                if inner_fn.eq_ignore_ascii_case("ABS") {
                    return args[0].clone();
                }
            }
            call1("ABS", args[0].clone())
        }
        "SIGN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(if x > 0.0 {
                    1.0
                } else if x < 0.0 {
                    -1.0
                } else {
                    0.0
                });
            }
            call1("SIGN", args[0].clone())
        }
        "SIN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.sin());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("SIN", (**inner).clone()));
            }
            call1("SIN", args[0].clone())
        }
        "COS" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.cos());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return call1("COS", (**inner).clone());
            }
            call1("COS", args[0].clone())
        }
        "TAN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.tan();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("TAN", (**inner).clone()));
            }
            call1("TAN", args[0].clone())
        }
        "ASIN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if (-1.0..=1.0).contains(&x) {
                    return num_expr(x.asin());
                }
            }
            call1("ASIN", args[0].clone())
        }
        "ACOS" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                if (-1.0..=1.0).contains(&x) {
                    return num_expr(x.acos());
                }
            }
            call1("ACOS", args[0].clone())
        }
        "ATAN" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.atan());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("ATAN", (**inner).clone()));
            }
            call1("ATAN", args[0].clone())
        }
        "SINH" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.sinh();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("SINH", (**inner).clone()));
            }
            call1("SINH", args[0].clone())
        }
        "COSH" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                let v = x.cosh();
                if v.is_finite() {
                    return num_expr(v);
                }
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return call1("COSH", (**inner).clone());
            }
            call1("COSH", args[0].clone())
        }
        "TANH" if args.len() == 1 => {
            if let Some(x) = as_num(&args[0]) {
                return num_expr(x.tanh());
            }
            if let Expr::UnaryNeg(inner) = &args[0] {
                return negate_expr(call1("TANH", (**inner).clone()));
            }
            call1("TANH", args[0].clone())
        }
        "SUM" => {
            let has_range = args.iter().any(|a| {
                matches!(
                    a,
                    Expr::Range(_, _, _)
                        | Expr::FullColRange(_, _, _)
                        | Expr::FullRowRange(_, _, _)
                )
            });
            if !has_range && !args.is_empty() {
                let mut acc = args[0].clone();
                for a in &args[1..] {
                    acc = bin(BinOp::Add, acc, a.clone());
                }
                return simplify_add_sub(&acc);
            }
            Expr::Call(up, args)
        }
        "AVERAGE" => {
            let has_range = args.iter().any(|a| {
                matches!(
                    a,
                    Expr::Range(_, _, _)
                        | Expr::FullColRange(_, _, _)
                        | Expr::FullRowRange(_, _, _)
                )
            });
            if !has_range && !args.is_empty() {
                let mut acc = args[0].clone();
                for a in &args[1..] {
                    acc = bin(BinOp::Add, acc, a.clone());
                }
                let sum_s = simplify_add_sub(&acc);
                return simplify_mul_div(&bin(BinOp::Div, sum_s, num_expr(args.len() as f64)));
            }
            Expr::Call(up, args)
        }
        _ => Expr::Call(name.to_owned(), args),
    }
}

/// Distributes products and small positive integer powers over sums, then simplifies.
pub fn expand_expr(expr: &Expr) -> Expr {
    let expanded = expand_rec(expr, 0);
    simplify_expr(&expanded)
}

pub(super) fn expand_rec(expr: &Expr, depth: usize) -> Expr {
    if depth > MAX_SYMBOLIC_DEPTH / 2 {
        return expr.clone();
    }
    match expr {
        Expr::Paren(e) | Expr::UnaryPlus(e) => expand_rec(e, depth + 1),
        Expr::UnaryNeg(e) => negate_expr(expand_rec(e, depth + 1)),
        Expr::Binary(BinOp::Add, l, r) => bin(
            BinOp::Add,
            expand_rec(l, depth + 1),
            expand_rec(r, depth + 1),
        ),
        Expr::Binary(BinOp::Sub, l, r) => bin(
            BinOp::Sub,
            expand_rec(l, depth + 1),
            expand_rec(r, depth + 1),
        ),
        Expr::Binary(BinOp::Mul, l, r) => {
            let el = expand_rec(l, depth + 1);
            let er = expand_rec(r, depth + 1);
            distribute_mul(&el, &er, depth + 1)
        }
        Expr::Binary(BinOp::Pow, base, exp) => {
            let eb = expand_rec(base, depth + 1);
            let ee = expand_rec(exp, depth + 1);
            if let Some(n) = as_num(&ee) {
                if is_int_f64(n) && (2.0..=8.0).contains(&n) {
                    let k = n.round() as usize;
                    let mut acc = eb.clone();
                    for _ in 1..k {
                        acc = distribute_mul(&acc, &eb, depth + 1);
                    }
                    return acc;
                }
            }
            bin(BinOp::Pow, eb, ee)
        }
        other => other.clone(),
    }
}

pub(super) fn distribute_mul(l: &Expr, r: &Expr, depth: usize) -> Expr {
    if depth > MAX_SYMBOLIC_DEPTH / 2 {
        return bin(BinOp::Mul, l.clone(), r.clone());
    }
    match (l, r) {
        (Expr::Binary(BinOp::Add, a, b), _) => bin(
            BinOp::Add,
            distribute_mul(a, r, depth + 1),
            distribute_mul(b, r, depth + 1),
        ),
        (Expr::Binary(BinOp::Sub, a, b), _) => bin(
            BinOp::Sub,
            distribute_mul(a, r, depth + 1),
            distribute_mul(b, r, depth + 1),
        ),
        (_, Expr::Binary(BinOp::Add, a, b)) => bin(
            BinOp::Add,
            distribute_mul(l, a, depth + 1),
            distribute_mul(l, b, depth + 1),
        ),
        (_, Expr::Binary(BinOp::Sub, a, b)) => bin(
            BinOp::Sub,
            distribute_mul(l, a, depth + 1),
            distribute_mul(l, b, depth + 1),
        ),
        _ => bin(BinOp::Mul, l.clone(), r.clone()),
    }
}
