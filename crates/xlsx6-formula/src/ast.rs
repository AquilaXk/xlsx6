pub const MAX_FORMULA_CHARS: usize = 8_192;
pub const MAX_FORMULA_TOKENS: usize = 4_096;
pub const MAX_FORMULA_PARSE_DEPTH: usize = 64;

use xlsx6_grid::{
    col_to_letters, letters_to_col, AnchorAddr, CalcError, CellAddr, SheetId, EXCEL_MAX_COLS,
    EXCEL_MAX_ROWS,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SheetQual {
    Local,
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Omitted,
    Number(f64),
    Text(String),
    Bool(bool),
    ErrorLit(CalcError),
    ArrayLit(Vec<Vec<Expr>>),
    Cell(SheetQual, AnchorAddr),
    SpillRef(SheetQual, AnchorAddr),
    Range(SheetQual, AnchorAddr, AnchorAddr),
    FullColRange(SheetQual, u16, u16),
    FullRowRange(SheetQual, u32, u32),
    NamedRef(String),
    TableRef { table: Option<String>, spec: String },
    RefUnion(Vec<Expr>),
    RefIntersect(Box<Expr>, Box<Expr>),
    DynamicRange(Box<Expr>, Box<Expr>),
    Paren(Box<Expr>),
    ImplicitIntersect(Box<Expr>),
    UnaryNeg(Box<Expr>),
    UnaryPlus(Box<Expr>),
    Percent(Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Invoke(Box<Expr>, Vec<Expr>),
}

fn shift_anchor_row(a: AnchorAddr, dr: i64) -> Option<AnchorAddr> {
    if a.lock_row || dr == 0 {
        return Some(a);
    }
    let nr = (a.addr.row as i64) + dr;
    if nr < 1 || nr > EXCEL_MAX_ROWS as i64 {
        return None;
    }
    Some(AnchorAddr {
        addr: CellAddr {
            row: nr as u32,
            col: a.addr.col,
        },
        lock_col: a.lock_col,
        lock_row: a.lock_row,
    })
}

pub fn shift_expr_rows(expr: &Expr, dr: i64) -> Expr {
    if dr == 0 {
        return expr.clone();
    }
    match expr {
        Expr::Cell(q, a) => match shift_anchor_row(*a, dr) {
            Some(na) => Expr::Cell(q.clone(), na),
            None => Expr::ErrorLit(CalcError::Ref),
        },
        Expr::SpillRef(q, a) => match shift_anchor_row(*a, dr) {
            Some(na) => Expr::SpillRef(q.clone(), na),
            None => Expr::ErrorLit(CalcError::Ref),
        },
        Expr::Range(q, a1, a2) => match (shift_anchor_row(*a1, dr), shift_anchor_row(*a2, dr)) {
            (Some(n1), Some(n2)) => Expr::Range(q.clone(), n1, n2),
            _ => Expr::ErrorLit(CalcError::Ref),
        },
        Expr::ArrayLit(rows) => Expr::ArrayLit(
            rows.iter()
                .map(|r| r.iter().map(|e| shift_expr_rows(e, dr)).collect())
                .collect(),
        ),
        Expr::RefUnion(items) => {
            Expr::RefUnion(items.iter().map(|e| shift_expr_rows(e, dr)).collect())
        }
        Expr::RefIntersect(a, b) => Expr::RefIntersect(
            Box::new(shift_expr_rows(a, dr)),
            Box::new(shift_expr_rows(b, dr)),
        ),
        Expr::DynamicRange(a, b) => Expr::DynamicRange(
            Box::new(shift_expr_rows(a, dr)),
            Box::new(shift_expr_rows(b, dr)),
        ),
        Expr::Paren(a) => Expr::Paren(Box::new(shift_expr_rows(a, dr))),
        Expr::ImplicitIntersect(a) => Expr::ImplicitIntersect(Box::new(shift_expr_rows(a, dr))),
        Expr::UnaryNeg(a) => Expr::UnaryNeg(Box::new(shift_expr_rows(a, dr))),
        Expr::UnaryPlus(a) => Expr::UnaryPlus(Box::new(shift_expr_rows(a, dr))),
        Expr::Percent(a) => Expr::Percent(Box::new(shift_expr_rows(a, dr))),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(shift_expr_rows(a, dr)),
            Box::new(shift_expr_rows(b, dr)),
        ),
        Expr::Call(n, args) => Expr::Call(
            n.clone(),
            args.iter().map(|e| shift_expr_rows(e, dr)).collect(),
        ),
        Expr::Invoke(f, args) => Expr::Invoke(
            Box::new(shift_expr_rows(f, dr)),
            args.iter().map(|e| shift_expr_rows(e, dr)).collect(),
        ),
        other => other.clone(),
    }
}

/// Computes a deterministic 64-bit FNV-1a structural fingerprint for deterministic, volatile-free
/// subexpressions so the Query Optimizer can eliminate duplicate range aggregates (CSE) in O(1).
pub fn fingerprint_pure_expr(
    expr: &Expr,
    default_sheet: SheetId,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
) -> Option<u64> {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    hash_expr_rec(expr, default_sheet, resolve_sheet, &mut h)?;
    Some(h)
}

#[inline]
fn fnv_mix(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0100_0000_01B3);
    }
}

fn resolve_qual(
    q: &SheetQual,
    default_sheet: SheetId,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
) -> Option<SheetId> {
    match q {
        SheetQual::Local => Some(default_sheet),
        SheetQual::Named(name) => resolve_sheet(name),
    }
}

fn hash_expr_rec(
    expr: &Expr,
    default_sheet: SheetId,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
    h: &mut u64,
) -> Option<()> {
    match expr {
        Expr::Omitted => fnv_mix(h, &[0]),
        Expr::Number(n) => {
            fnv_mix(h, &[1]);
            let norm = if *n == 0.0 { 0.0f64 } else { *n };
            fnv_mix(h, &norm.to_bits().to_le_bytes());
        }
        Expr::Text(s) => {
            fnv_mix(h, &[2]);
            fnv_mix(h, &(s.len() as u32).to_le_bytes());
            fnv_mix(h, s.as_bytes());
        }
        Expr::Bool(b) => fnv_mix(h, &[3, if *b { 1 } else { 0 }]),
        Expr::ErrorLit(e) => {
            fnv_mix(h, &[4]);
            fnv_mix(h, e.as_excel_str().as_bytes());
        }
        Expr::Cell(q, a) => {
            let sid = resolve_qual(q, default_sheet, resolve_sheet)?;
            fnv_mix(h, &[5]);
            fnv_mix(h, &sid.0.to_le_bytes());
            fnv_mix(h, &a.addr.row.to_le_bytes());
            fnv_mix(h, &a.addr.col.to_le_bytes());
        }
        Expr::Range(q, a, b) => {
            let sid = resolve_qual(q, default_sheet, resolve_sheet)?;
            let (r1, r2) = (a.addr.row.min(b.addr.row), a.addr.row.max(b.addr.row));
            let (c1, c2) = (a.addr.col.min(b.addr.col), a.addr.col.max(b.addr.col));
            fnv_mix(h, &[6]);
            fnv_mix(h, &sid.0.to_le_bytes());
            fnv_mix(h, &r1.to_le_bytes());
            fnv_mix(h, &c1.to_le_bytes());
            fnv_mix(h, &r2.to_le_bytes());
            fnv_mix(h, &c2.to_le_bytes());
        }
        Expr::FullColRange(q, c1, c2) => {
            let sid = resolve_qual(q, default_sheet, resolve_sheet)?;
            let (lo, hi) = ((*c1).min(*c2), (*c1).max(*c2));
            fnv_mix(h, &[7]);
            fnv_mix(h, &sid.0.to_le_bytes());
            fnv_mix(h, &lo.to_le_bytes());
            fnv_mix(h, &hi.to_le_bytes());
        }
        Expr::FullRowRange(q, r1, r2) => {
            let sid = resolve_qual(q, default_sheet, resolve_sheet)?;
            let (lo, hi) = ((*r1).min(*r2), (*r1).max(*r2));
            fnv_mix(h, &[13]);
            fnv_mix(h, &sid.0.to_le_bytes());
            fnv_mix(h, &lo.to_le_bytes());
            fnv_mix(h, &hi.to_le_bytes());
        }
        Expr::Paren(inner) => {
            fnv_mix(h, &[27]);
            hash_expr_rec(inner, default_sheet, resolve_sheet, h)?;
        }
        Expr::ImplicitIntersect(_) => return None,
        Expr::UnaryNeg(inner) => {
            fnv_mix(h, &[8]);
            hash_expr_rec(inner, default_sheet, resolve_sheet, h)?;
        }
        Expr::UnaryPlus(inner) => {
            fnv_mix(h, &[9]);
            hash_expr_rec(inner, default_sheet, resolve_sheet, h)?;
        }
        Expr::Percent(inner) => {
            fnv_mix(h, &[10]);
            hash_expr_rec(inner, default_sheet, resolve_sheet, h)?;
        }
        Expr::Binary(op, l, r) => {
            fnv_mix(h, &[11, op_tag(op)]);
            hash_expr_rec(l, default_sheet, resolve_sheet, h)?;
            hash_expr_rec(r, default_sheet, resolve_sheet, h)?;
        }
        Expr::Call(name, args) => {
            if is_volatile_or_contextual_func(name) {
                return None;
            }
            fnv_mix(h, &[12]);
            fnv_mix(h, &(name.len() as u16).to_le_bytes());
            fnv_mix(h, name.as_bytes());
            fnv_mix(h, &(args.len() as u16).to_le_bytes());
            for arg in args {
                hash_expr_rec(arg, default_sheet, resolve_sheet, h)?;
            }
        }
        Expr::ArrayLit(_)
        | Expr::NamedRef(_)
        | Expr::TableRef { .. }
        | Expr::RefUnion(_)
        | Expr::RefIntersect(_, _)
        | Expr::DynamicRange(_, _)
        | Expr::SpillRef(_, _)
        | Expr::Invoke(_, _) => {
            return None;
        }
    }
    Some(())
}

fn is_volatile_or_contextual_func(name: &str) -> bool {
    matches!(
        name,
        "RAND"
            | "RANDBETWEEN"
            | "RANDARRAY"
            | "NOW"
            | "TODAY"
            | "INDIRECT"
            | "OFFSET"
            | "ROW"
            | "COLUMN"
            | "CELL"
            | "LET"
            | "LAMBDA"
            | "MAP"
            | "REDUCE"
            | "SCAN"
            | "BYROW"
            | "BYCOL"
            | "MAKEARRAY"
    )
}

fn op_tag(op: &BinOp) -> u8 {
    match op {
        BinOp::Add => 1,
        BinOp::Sub => 2,
        BinOp::Mul => 3,
        BinOp::Div => 4,
        BinOp::Pow => 5,
        BinOp::Concat => 6,
        BinOp::Eq => 7,
        BinOp::Ne => 8,
        BinOp::Lt => 9,
        BinOp::Le => 10,
        BinOp::Gt => 11,
        BinOp::Ge => 12,
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    NumRaw(f64, String),
    Str(String),
    SheetPrefix(String),
    Ident(String),
    TableSpec(Option<String>, String),
    Colon,
    Comma,
    Semicolon,
    LBrace,
    RBrace,
    At,
    Hash,
    Percent,
    LParen,
    RParen,
    Op(BinOp),
}

pub fn parse_formula(raw: &str) -> Result<Expr, CalcError> {
    let mut body = raw.trim();
    if body.starts_with('{') && body.ends_with('}') && body[1..].trim_start().starts_with('=') {
        body = body[1..body.len() - 1].trim();
    }
    let src = body.strip_prefix('=').unwrap_or(body);
    let tokens = tokenize(src)?;
    if tokens.is_empty() {
        return Ok(Expr::Number(0.0));
    }
    let mut parser = Parser { tokens, pos: 0 };
    let first = parser.parse_bp(0, 0)?;
    let expr = if parser.peek() == Some(&Token::Comma) {
        let mut items = vec![first];
        while parser.peek() == Some(&Token::Comma) {
            parser.next();
            items.push(parser.parse_bp(0, 0)?);
        }
        Expr::RefUnion(items)
    } else {
        first
    };
    if parser.pos != parser.tokens.len() {
        return Err(CalcError::Value);
    }
    Ok(expr)
}

/// Shifts unanchored relative A1 references inside a shared master formula (`<f t="shared">`)
/// by `(d_row, d_col)` without touching string literals or sheet prefixes.
pub fn shift_formula_relative(raw: &str, d_row: i64, d_col: i64) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            out.push('"');
            i += 1;
            while i < bytes.len() {
                let ch = match raw[i..].chars().next() {
                    Some(c) => c,
                    None => break,
                };
                out.push(ch);
                i += ch.len_utf8();
                if ch == '"' {
                    if i < bytes.len() && bytes[i] == b'"' {
                        out.push('"');
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            continue;
        }
        if b == b'\'' {
            out.push('\'');
            i += 1;
            while i < bytes.len() {
                let ch = match raw[i..].chars().next() {
                    Some(c) => c,
                    None => break,
                };
                out.push(ch);
                i += ch.len_utf8();
                if ch == '\'' {
                    if i < bytes.len() && bytes[i] == b'\'' {
                        out.push('\'');
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'$' || b == b'_' {
            let prev_is_ident = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'.');
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'$'
                    || bytes[i] == b'_'
                    || bytes[i] == b'.')
            {
                i += 1;
            }
            let token = &raw[start..i];
            let next_b = bytes.get(i).copied();
            if !prev_is_ident && next_b != Some(b'(') && next_b != Some(b'!') {
                if let Ok(mut anchor) = AnchorAddr::from_a1(token) {
                    let nr = if anchor.lock_row {
                        anchor.addr.row as i64
                    } else {
                        (anchor.addr.row as i64) + d_row
                    };
                    let nc = if anchor.lock_col {
                        anchor.addr.col as i64
                    } else {
                        (anchor.addr.col as i64) + d_col
                    };
                    if nr >= 1
                        && nr <= EXCEL_MAX_ROWS as i64
                        && nc >= 1
                        && nc <= EXCEL_MAX_COLS as i64
                    {
                        anchor.addr = CellAddr {
                            row: nr as u32,
                            col: nc as u16,
                        };
                        out.push_str(&anchor.to_a1());
                    } else {
                        out.push_str("#REF!");
                    }
                    continue;
                }
                if next_b == Some(b':') || (start > 0 && bytes[start - 1] == b':') {
                    let lock_c = token.starts_with('$');
                    let clean_c = token.trim_start_matches('$');
                    if let Ok(col) = letters_to_col(clean_c) {
                        let nc = if lock_c {
                            col as i64
                        } else {
                            (col as i64) + d_col
                        };
                        if nc >= 1 && nc <= EXCEL_MAX_COLS as i64 {
                            if lock_c {
                                out.push('$');
                            }
                            out.push_str(&col_to_letters(nc as u16));
                        } else {
                            out.push_str("#REF!");
                        }
                        continue;
                    }
                }
            }
            out.push_str(token);
            continue;
        }
        let ch = match raw[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn classify_external_sheet_target(sheet: &str) -> Option<CalcError> {
    let trimmed = sheet.trim();
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("http://")
        || low.starts_with("https://")
        || low.starts_with("file://")
        || low.starts_with("ftp://")
        || trimmed.starts_with("\\\\")
    {
        return Some(CalcError::Blocked);
    }
    if let (Some(lb), Some(rb)) = (trimmed.find('['), trimmed.find(']')) {
        if lb < rb {
            let inside = &trimmed[lb + 1..rb];
            if lb == 0 && !inside.is_empty() && inside.bytes().all(|b| b.is_ascii_digit()) {
                return Some(CalcError::Ref);
            }
            return Some(CalcError::Blocked);
        }
    }
    None
}

fn tokenize(src: &str) -> Result<Vec<Token>, CalcError> {
    if src.len() > MAX_FORMULA_CHARS * 4 || src.chars().count() > MAX_FORMULA_CHARS {
        return Err(CalcError::Value);
    }
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        if out.len() > MAX_FORMULA_TOKENS {
            return Err(CalcError::Value);
        }
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'@' => {
                out.push(Token::At);
                i += 1;
            }
            b'|' => {
                return Err(CalcError::Blocked);
            }
            b'\'' => {
                i += 1;
                let mut sheet = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b'\'' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                            sheet.push('\'');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        let ch = src[i..].chars().next().ok_or(CalcError::Value)?;
                        sheet.push(ch);
                        i += ch.len_utf8();
                    }
                }
                if !closed || i >= bytes.len() || bytes[i] != b'!' {
                    return Err(CalcError::Ref);
                }
                if let Some(ext_err) = classify_external_sheet_target(&sheet) {
                    return Err(ext_err);
                }
                i += 1;
                out.push(Token::SheetPrefix(sheet));
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b'"' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                            s.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        let ch = src[i..].chars().next().ok_or(CalcError::Value)?;
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                if !closed {
                    return Err(CalcError::Value);
                }
                out.push(Token::Str(s));
            }
            b'[' => {
                let (spec, next_i) = scan_balanced_brackets(src, i)?;
                let rem = &src[next_i..];
                if spec == "0" && rem.starts_with('!') {
                    // Self-workbook global defined name reference (`[0]!Name`)
                    i = next_i + 1;
                    continue;
                }
                if let Some(bang_rel) = rem.find('!') {
                    let between = &rem[..bang_rel];
                    if !between.is_empty()
                        && between
                            .chars()
                            .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '$')
                    {
                        let inner = spec.trim_start_matches('[').trim_end_matches(']');
                        if !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_digit()) {
                            return Err(CalcError::Ref);
                        }
                        return Err(CalcError::Blocked);
                    }
                }
                out.push(Token::TableSpec(None, spec));
                i = next_i;
            }
            b'{' => {
                out.push(Token::LBrace);
                i += 1;
            }
            b'}' => {
                out.push(Token::RBrace);
                i += 1;
            }
            b';' => {
                out.push(Token::Semicolon);
                i += 1;
            }
            b'(' => {
                out.push(Token::LParen);
                i += 1;
            }
            b')' => {
                out.push(Token::RParen);
                i += 1;
            }
            b',' => {
                out.push(Token::Comma);
                i += 1;
            }
            b':' => {
                out.push(Token::Colon);
                i += 1;
            }
            b'%' => {
                out.push(Token::Percent);
                i += 1;
            }
            b'+' => {
                out.push(Token::Op(BinOp::Add));
                i += 1;
            }
            b'-' => {
                out.push(Token::Op(BinOp::Sub));
                i += 1;
            }
            b'*' => {
                out.push(Token::Op(BinOp::Mul));
                i += 1;
            }
            b'/' => {
                out.push(Token::Op(BinOp::Div));
                i += 1;
            }
            b'^' => {
                out.push(Token::Op(BinOp::Pow));
                i += 1;
            }
            b'&' => {
                out.push(Token::Op(BinOp::Concat));
                i += 1;
            }
            b'=' => {
                out.push(Token::Op(BinOp::Eq));
                i += 1;
            }
            b'<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                    out.push(Token::Op(BinOp::Ne));
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token::Op(BinOp::Le));
                    i += 2;
                } else {
                    out.push(Token::Op(BinOp::Lt));
                    i += 1;
                }
            }
            b'>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token::Op(BinOp::Ge));
                    i += 2;
                } else {
                    out.push(Token::Op(BinOp::Gt));
                    i += 1;
                }
            }
            b'#' => {
                let prev_is_ident = matches!(out.last(), Some(Token::Ident(_)));
                let next_is_err = i + 1 < bytes.len() && bytes[i + 1].is_ascii_alphabetic();
                if prev_is_ident && !next_is_err {
                    out.push(Token::Hash);
                    i += 1;
                } else {
                    let start = i;
                    i += 1;
                    while i < bytes.len()
                        && (bytes[i].is_ascii_alphanumeric()
                            || bytes[i] == b'/'
                            || bytes[i] == b'!'
                            || bytes[i] == b'?'
                            || bytes[i] == b'.')
                    {
                        i += 1;
                    }
                    if start + 1 == i {
                        out.push(Token::Hash);
                    } else {
                        out.push(Token::Ident(src[start..i].to_ascii_uppercase()));
                    }
                }
            }
            _ if b.is_ascii_digit()
                || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()) =>
            {
                let start = i;
                let mut pure_digits = b != b'.';
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    if bytes[i] == b'.' {
                        pure_digits = false;
                    }
                    i += 1;
                }
                if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                    pure_digits = false;
                    i += 1;
                    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                        i += 1;
                    }
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let slice = &src[start..i];
                let num: f64 = slice.parse().map_err(|_| CalcError::Value)?;
                if num.is_nan() || num.is_infinite() {
                    return Err(CalcError::Num);
                }
                if pure_digits {
                    out.push(Token::NumRaw(num, slice.to_owned()));
                } else {
                    out.push(Token::Num(num));
                }
            }
            _ if b.is_ascii_alphabetic() || b == b'$' || b == b'_' || b == b'\\' || b >= 0x80 => {
                let start = i;
                while i < bytes.len() {
                    let ch = src[i..].chars().next().ok_or(CalcError::Value)?;
                    if ch.is_alphanumeric() || ch == '$' || ch == '_' || ch == '.' || ch == '\\' {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if i < bytes.len() && bytes[i] == b'!' {
                    let sheet_name = src[start..i].to_owned();
                    i += 1;
                    out.push(Token::SheetPrefix(sheet_name));
                } else if i < bytes.len() && bytes[i] == b':' {
                    let mut j = i + 1;
                    while j < bytes.len() {
                        let ch = src[j..].chars().next().ok_or(CalcError::Value)?;
                        if ch.is_alphanumeric() || ch == '$' || ch == '_' || ch == '.' {
                            j += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if j > i + 1 && j < bytes.len() && bytes[j] == b'!' {
                        let span_name = src[start..j].to_owned();
                        i = j + 1;
                        out.push(Token::SheetPrefix(span_name));
                    } else {
                        out.push(Token::Ident(src[start..i].to_owned()));
                    }
                } else if i < bytes.len() && bytes[i] == b'[' {
                    let tbl_name = src[start..i].to_owned();
                    let (spec, next_i) = scan_balanced_brackets(src, i)?;
                    out.push(Token::TableSpec(Some(tbl_name), spec));
                    i = next_i;
                } else {
                    out.push(Token::Ident(src[start..i].to_owned()));
                }
            }
            _ => return Err(CalcError::Value),
        }
    }
    Ok(out)
}

fn scan_balanced_brackets(src: &str, open_idx: usize) -> Result<(String, usize), CalcError> {
    let bytes = src.as_bytes();
    if open_idx >= bytes.len() || bytes[open_idx] != b'[' {
        return Err(CalcError::Value);
    }
    let mut depth = 0i32;
    let mut i = open_idx;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            i += 1;
            if i < bytes.len() {
                let ch = src[i..].chars().next().ok_or(CalcError::Value)?;
                i += ch.len_utf8();
            }
            continue;
        }
        if bytes[i] == b'[' {
            depth += 1;
            i += 1;
        } else if bytes[i] == b']' {
            depth -= 1;
            i += 1;
            if depth == 0 {
                return Ok((src[open_idx + 1..i - 1].to_owned(), i));
            }
        } else {
            let ch = src[i..].chars().next().ok_or(CalcError::Value)?;
            i += ch.len_utf8();
        }
    }
    Err(CalcError::Value)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let tok = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(tok)
        } else {
            None
        }
    }

    fn parse_call_args(&mut self, depth: usize) -> Result<Vec<Expr>, CalcError> {
        if depth > MAX_FORMULA_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let mut args = Vec::new();
        if self.peek() == Some(&Token::RParen) {
            self.next();
            return Ok(args);
        }
        loop {
            if matches!(self.peek(), Some(Token::Comma) | Some(Token::RParen)) {
                args.push(Expr::Omitted);
            } else {
                args.push(self.parse_bp(0, depth + 1)?);
            }
            match self.peek() {
                Some(Token::Comma) => {
                    self.next();
                }
                Some(Token::RParen) => {
                    self.next();
                    break;
                }
                _ => return Err(CalcError::Value),
            }
        }
        Ok(args)
    }

    fn parse_bp(&mut self, min_bp: u8, depth: usize) -> Result<Expr, CalcError> {
        if depth > MAX_FORMULA_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let mut lhs = self.parse_prefix(depth)?;
        loop {
            if self.peek() == Some(&Token::LParen) {
                if matches!(
                    lhs,
                    Expr::Range(_, _, _)
                        | Expr::FullColRange(_, _, _)
                        | Expr::FullRowRange(_, _, _)
                        | Expr::RefUnion(_)
                        | Expr::RefIntersect(_, _)
                        | Expr::DynamicRange(_, _)
                        | Expr::TableRef { .. }
                ) {
                    if 83 < min_bp {
                        break;
                    }
                    let rhs = self.parse_bp(84, depth + 1)?;
                    lhs = Expr::RefIntersect(Box::new(lhs), Box::new(rhs));
                    continue;
                }
                if 80 < min_bp {
                    break;
                }
                self.next();
                let args = self.parse_call_args(depth + 1)?;
                lhs = Expr::Invoke(Box::new(lhs), args);
                continue;
            }
            if self.peek() == Some(&Token::Percent) {
                if 75 < min_bp {
                    break;
                }
                self.next();
                lhs = Expr::Percent(Box::new(lhs));
                continue;
            }
            if self.peek() == Some(&Token::Colon) {
                if 85 < min_bp {
                    break;
                }
                self.next();
                let rhs = self.parse_bp(86, depth + 1)?;
                lhs = Expr::DynamicRange(Box::new(lhs), Box::new(rhs));
                continue;
            }
            if matches!(
                self.peek(),
                Some(Token::Ident(_))
                    | Some(Token::SheetPrefix(_))
                    | Some(Token::TableSpec(_, _))
                    | Some(Token::NumRaw(_, _))
            ) {
                if 83 < min_bp {
                    break;
                }
                let rhs = self.parse_bp(84, depth + 1)?;
                lhs = Expr::RefIntersect(Box::new(lhs), Box::new(rhs));
                continue;
            }
            let op = match self.peek() {
                Some(Token::Op(op)) => op.clone(),
                _ => break,
            };
            let (l_bp, r_bp) = infix_binding_power(&op);
            if l_bp < min_bp {
                break;
            }
            self.next();
            let rhs = self.parse_bp(r_bp, depth + 1)?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_prefix(&mut self, depth: usize) -> Result<Expr, CalcError> {
        if depth > MAX_FORMULA_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let tok = self.next().ok_or(CalcError::Value)?;
        match tok {
            Token::Num(n) => Ok(Expr::Number(n)),
            Token::NumRaw(n, raw_s) => {
                if self.peek() == Some(&Token::Colon) {
                    self.next();
                    let rhs_row = match self.next() {
                        Some(Token::NumRaw(_, r2)) => {
                            r2.parse::<u32>().map_err(|_| CalcError::Ref)?
                        }
                        Some(Token::Ident(s)) => s
                            .trim_start_matches('$')
                            .parse::<u32>()
                            .map_err(|_| CalcError::Ref)?,
                        _ => return Err(CalcError::Ref),
                    };
                    let r1: u32 = raw_s.parse().map_err(|_| CalcError::Ref)?;
                    if r1 == 0 || r1 > EXCEL_MAX_ROWS || rhs_row == 0 || rhs_row > EXCEL_MAX_ROWS {
                        return Err(CalcError::Ref);
                    }
                    return Ok(Expr::FullRowRange(SheetQual::Local, r1, rhs_row));
                }
                Ok(Expr::Number(n))
            }
            Token::Str(s) => Ok(Expr::Text(s)),
            Token::LBrace => {
                let mut rows = Vec::new();
                let mut cur_row = Vec::new();
                if self.peek() == Some(&Token::RBrace) {
                    return Err(CalcError::Value);
                }
                loop {
                    cur_row.push(self.parse_bp(0, depth + 1)?);
                    match self.peek() {
                        Some(Token::Comma) => {
                            self.next();
                        }
                        Some(Token::Semicolon) => {
                            self.next();
                            rows.push(cur_row);
                            cur_row = Vec::new();
                        }
                        Some(Token::RBrace) => {
                            self.next();
                            rows.push(cur_row);
                            break;
                        }
                        _ => return Err(CalcError::Value),
                    }
                }
                Ok(Expr::ArrayLit(rows))
            }
            Token::At => {
                let rhs = self.parse_bp(82, depth + 1)?;
                Ok(Expr::ImplicitIntersect(Box::new(rhs)))
            }
            Token::Op(BinOp::Sub) => {
                let rhs = self.parse_bp(70, depth + 1)?;
                Ok(Expr::UnaryNeg(Box::new(rhs)))
            }
            Token::Op(BinOp::Add) => {
                let rhs = self.parse_bp(70, depth + 1)?;
                Ok(Expr::UnaryPlus(Box::new(rhs)))
            }
            Token::LParen => {
                let first = self.parse_bp(0, depth + 1)?;
                if self.peek() == Some(&Token::Comma) {
                    let mut items = vec![first];
                    while self.peek() == Some(&Token::Comma) {
                        self.next();
                        items.push(self.parse_bp(0, depth + 1)?);
                    }
                    match self.next() {
                        Some(Token::RParen) => Ok(Expr::RefUnion(items)),
                        _ => Err(CalcError::Value),
                    }
                } else {
                    match self.next() {
                        Some(Token::RParen) => Ok(Expr::Paren(Box::new(first))),
                        _ => Err(CalcError::Value),
                    }
                }
            }
            Token::TableSpec(tbl, spec) => Ok(Expr::TableRef { table: tbl, spec }),
            Token::SheetPrefix(sheet_name) => match self.next() {
                Some(Token::Ident(ident)) => {
                    if let Some(err) = CalcError::from_excel_str(&ident.to_ascii_uppercase()) {
                        return Ok(Expr::ErrorLit(err));
                    }
                    self.parse_ref_tail(SheetQual::Named(sheet_name), &ident)
                }
                Some(Token::NumRaw(_, r1_s)) => {
                    if self.peek() != Some(&Token::Colon) {
                        return Err(CalcError::Ref);
                    }
                    self.next();
                    let r2_u = match self.next() {
                        Some(Token::NumRaw(_, r2_s)) => {
                            r2_s.parse::<u32>().map_err(|_| CalcError::Ref)?
                        }
                        Some(Token::Ident(s)) => s
                            .trim_start_matches('$')
                            .parse::<u32>()
                            .map_err(|_| CalcError::Ref)?,
                        _ => return Err(CalcError::Ref),
                    };
                    let r1_u: u32 = r1_s.parse().map_err(|_| CalcError::Ref)?;
                    Ok(Expr::FullRowRange(SheetQual::Named(sheet_name), r1_u, r2_u))
                }
                _ => Err(CalcError::Ref),
            },
            Token::Ident(name) => {
                let stripped = strip_excel_prefixes(&name);
                let upper = stripped.to_ascii_uppercase();
                if let Some(err) = CalcError::from_excel_str(&upper) {
                    return Ok(Expr::ErrorLit(err));
                }
                if self.peek() == Some(&Token::LParen) {
                    self.next();
                    let mut args = self.parse_call_args(depth + 1)?;
                    if upper == "SINGLE" && args.len() == 1 {
                        if let Some(only) = args.pop() {
                            return Ok(Expr::ImplicitIntersect(Box::new(only)));
                        }
                    }
                    return Ok(Expr::Call(upper, args));
                }
                if upper == "TRUE" {
                    return Ok(Expr::Bool(true));
                }
                if upper == "FALSE" {
                    return Ok(Expr::Bool(false));
                }
                self.parse_ref_tail(SheetQual::Local, stripped)
            }
            _ => Err(CalcError::Value),
        }
    }

    fn parse_ref_tail(&mut self, qual: SheetQual, name: &str) -> Result<Expr, CalcError> {
        if self.peek() == Some(&Token::Hash) {
            self.next();
            let anchor = AnchorAddr::from_a1(name).map_err(|_| CalcError::Ref)?;
            return Ok(Expr::SpillRef(qual, anchor));
        }
        if self.peek() == Some(&Token::Colon)
            && self.tokens.get(self.pos + 2) != Some(&Token::LParen)
            && !matches!(
                self.tokens.get(self.pos + 1),
                Some(Token::SheetPrefix(_)) | Some(Token::LParen)
            )
        {
            self.next();
            let rhs_str = match self.next() {
                Some(Token::Ident(s)) => s,
                Some(Token::NumRaw(_, s)) => s,
                _ => return Err(CalcError::Ref),
            };
            if let (Ok(a1), Ok(a2)) = (AnchorAddr::from_a1(name), AnchorAddr::from_a1(&rhs_str)) {
                return Ok(Expr::Range(qual, a1, a2));
            }
            let c1_clean = name.trim_start_matches('$');
            let c2_clean = rhs_str.trim_start_matches('$');
            if let (Ok(c1), Ok(c2)) = (letters_to_col(c1_clean), letters_to_col(c2_clean)) {
                return Ok(Expr::FullColRange(qual, c1, c2));
            }
            if let (Ok(r1), Ok(r2)) = (c1_clean.parse::<u32>(), c2_clean.parse::<u32>()) {
                if (1..=EXCEL_MAX_ROWS).contains(&r1) && (1..=EXCEL_MAX_ROWS).contains(&r2) {
                    return Ok(Expr::FullRowRange(qual, r1, r2));
                }
            }
            return Err(CalcError::Ref);
        }
        if let Ok(anchor) = AnchorAddr::from_a1(name) {
            return Ok(Expr::Cell(qual, anchor));
        }
        match qual {
            SheetQual::Local => Ok(Expr::NamedRef(name.to_owned())),
            SheetQual::Named(sh) => Ok(Expr::NamedRef(format!("{}!{}", sh, name))),
        }
    }
}

fn strip_excel_prefixes(mut s: &str) -> &str {
    loop {
        if let Some(r) = s
            .strip_prefix("_xlfn.")
            .or_else(|| s.strip_prefix("_XLFN."))
        {
            s = r;
        } else if let Some(r) = s
            .strip_prefix("_xlws.")
            .or_else(|| s.strip_prefix("_XLWS."))
        {
            s = r;
        } else if let Some(r) = s
            .strip_prefix("_xlpm.")
            .or_else(|| s.strip_prefix("_XLPM."))
        {
            s = r;
        } else if let Some(r) = s
            .strip_prefix("_xlop.")
            .or_else(|| s.strip_prefix("_XLOP."))
        {
            s = r;
        } else {
            break;
        }
    }
    s
}

fn infix_binding_power(op: &BinOp) -> (u8, u8) {
    match op {
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => (10, 11),
        BinOp::Concat => (20, 21),
        BinOp::Add | BinOp::Sub => (30, 31),
        BinOp::Mul | BinOp::Div => (40, 41),
        BinOp::Pow => (60, 61),
    }
}
