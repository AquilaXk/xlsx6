#![forbid(unsafe_code)]

//! Zero-3P deterministic property-based testing with automatic minimal counterexample shrinking
//! AND structured mutation fuzzing across formulas, OOXML/ZIP64, BIFF8/OLE2, ODS, and CSV codecs.

use xlsx6::edit::WorkbookEngine;
use xlsx6::formula::{parse_formula, stringify_formula_a1};
use xlsx6::ooxml::decode_xlsx;
use xlsx6::{CellAddr, CellValue, CsvEncoding, Formula, SheetId, WorkbookFormatsExt};

/// Deterministic SplitMix64 PRNG for reproducible property generation & mutation fuzzing.
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        if upper == 0 {
            return 0;
        }
        (self.next_u64() as usize) % upper
    }
}

/// Minimal zero-3P property shrinker: given a failing input and a `shrink` candidate generator,
/// greedily reduces the counterexample to a minimal failing witness.
fn shrink_counterexample<T: Clone>(
    initial: T,
    mut prop: impl FnMut(&T) -> bool,
    mut candidates: impl FnMut(&T) -> Vec<T>,
) -> T {
    let mut best = initial;
    for _round in 0..64 {
        let mut improved = false;
        for cand in candidates(&best) {
            if !prop(&cand) {
                best = cand;
                improved = true;
                break;
            }
        }
        if !improved {
            break;
        }
    }
    best
}

fn check_property<T: Clone + std::fmt::Debug>(
    name: &str,
    cases: usize,
    seed: u64,
    mut gen: impl FnMut(&mut SplitMix64) -> T,
    mut prop: impl FnMut(&T) -> bool,
    mut shrink: impl FnMut(&T) -> Vec<T>,
) {
    let mut rng = SplitMix64::new(seed);
    for case_idx in 0..cases {
        let input = gen(&mut rng);
        if !prop(&input) {
            let minimal = shrink_counterexample(input, &mut prop, &mut shrink);
            panic!(
                "property '{}' failed at case {} (seed={:#x}); minimal shrunk counterexample: {:?}",
                name, case_idx, seed, minimal
            );
        }
    }
}

#[test]
fn shrinker_actually_minimizes_counterexamples() {
    let witness = shrink_counterexample(
        vec![10i32, 20, 30, 42, 50, 60],
        |xs| !xs.contains(&42),
        |xs| {
            let mut out = Vec::new();
            for i in 0..xs.len() {
                let mut c = xs.clone();
                c.remove(i);
                out.push(c);
            }
            out
        },
    );
    assert_eq!(witness, vec![42]);
}

#[test]
fn prop_formula_ast_parse_stringify_idempotent_with_shrinking() {
    let ops = ["+", "-", "*", "/"];
    let fns = ["SUM", "AVERAGE", "MIN", "MAX", "ABS", "ROUND"];

    check_property(
        "formula_parse_stringify_idempotent",
        400,
        0xCAFE_BABE_0001,
        |rng| {
            let depth = 1 + rng.gen_range(3);
            let mut expr = format!("{}", (rng.gen_range(99) + 1));
            for _ in 0..depth {
                match rng.gen_range(3) {
                    0 => {
                        let op = ops[rng.gen_range(ops.len())];
                        let rhs = format!("A{}", 1 + rng.gen_range(20));
                        expr = format!("({expr}{op}{rhs})");
                    }
                    1 => {
                        let f = fns[rng.gen_range(fns.len())];
                        if f == "ROUND" {
                            expr = format!("ROUND({expr},2)");
                        } else if f == "ABS" {
                            expr = format!("ABS({expr})");
                        } else {
                            let r2 = 2 + rng.gen_range(15);
                            expr = format!("{f}(A1:B{r2})+{expr}");
                        }
                    }
                    _ => {
                        expr = format!("IF(A1>0,{expr},0)");
                    }
                }
            }
            format!("={expr}")
        },
        |formula| {
            let Ok(ast1) = parse_formula(formula) else {
                return false;
            };
            let s1 = stringify_formula_a1(&ast1);
            let Ok(ast2) = parse_formula(&s1) else {
                return false;
            };
            let s2 = stringify_formula_a1(&ast2);
            s1 == s2
        },
        |formula| shrink_formula_syntax_aware(formula),
    );
}

/// Syntax- and AST-aware formula shrinker that produces strictly simpler, syntactically valid
/// sub-expressions (stripping outer wrappers, projecting binary operands, reducing function calls
/// to individual arguments, and collapsing constants/ranges) instead of naive byte-slicing.
fn shrink_formula_syntax_aware(formula: &str) -> Vec<String> {
    use xlsx6::formula::Expr;
    let Ok(ast) = parse_formula(formula) else {
        return Vec::new();
    };
    let mut sub_exprs: Vec<String> = Vec::new();
    let mut push_expr = |e: &Expr| {
        let s = stringify_formula_a1(e);
        if s.len() < formula.len() && parse_formula(&s).is_ok() && !sub_exprs.contains(&s) {
            sub_exprs.push(s);
        }
    };
    match &ast {
        Expr::Binary(_, left, right) => {
            push_expr(left);
            push_expr(right);
        }
        Expr::UnaryNeg(expr)
        | Expr::UnaryPlus(expr)
        | Expr::Percent(expr)
        | Expr::Paren(expr)
        | Expr::ImplicitIntersect(expr) => {
            push_expr(expr);
        }
        Expr::Call(_, args) => {
            for arg in args {
                push_expr(arg);
            }
        }
        Expr::Invoke(callee, args) => {
            push_expr(callee);
            for arg in args {
                push_expr(arg);
            }
        }
        _ => {}
    }
    // Also offer token-balanced parenthesized sub-slices as fallback shrink candidates
    let body = formula.strip_prefix('=').unwrap_or(formula);
    let bytes = body.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'(' {
            let mut depth = 0i32;
            for (j, &b2) in bytes.iter().enumerate().skip(i) {
                if b2 == b'(' {
                    depth += 1;
                } else if b2 == b')' {
                    depth -= 1;
                    if depth == 0 {
                        let inner = &body[i + 1..j];
                        if !inner.is_empty() {
                            let cand = format!("={inner}");
                            if cand.len() < formula.len()
                                && parse_formula(&cand).is_ok()
                                && !sub_exprs.contains(&cand)
                            {
                                sub_exprs.push(cand);
                            }
                        }
                        break;
                    }
                }
            }
        }
    }
    sub_exprs
}

#[test]
fn formula_shrinker_produces_strictly_valid_sub_asts() {
    let complex = "=IF(A1>0,ROUND((SUM(A1:B10)+42)*3,2),0)";
    let cands = shrink_formula_syntax_aware(complex);
    assert!(
        cands.len() >= 3,
        "syntax-aware shrinker must yield multiple valid sub-expression candidates"
    );
    for c in &cands {
        assert!(
            c.starts_with('='),
            "shrunk formula must start with '=': {c}"
        );
        assert!(
            c.len() < complex.len(),
            "shrunk formula must be strictly shorter: {c}"
        );
        assert!(
            parse_formula(c).is_ok(),
            "shrunk formula must remain syntactically valid: {c}"
        );
    }
}

#[test]
fn prop_undo_redo_exact_state_invertibility_with_shrinking() {
    check_property(
        "undo_redo_invertibility",
        150,
        0xDEAD_BEEF_0002,
        |rng| {
            let n = 2 + rng.gen_range(12);
            let mut ops = Vec::with_capacity(n);
            for _ in 0..n {
                let row = (1 + rng.gen_range(8)) as u32;
                let col = (1 + rng.gen_range(6)) as u16;
                let val = (rng.gen_range(500) as f64) - 100.0;
                ops.push((row, col, val));
            }
            ops
        },
        |ops| {
            let mut wb = WorkbookEngine::new("Prop");
            let mut snapshots = Vec::with_capacity(ops.len() + 1);
            snapshots.push(wb.to_xlsx_bytes());
            for &(r, c, v) in ops {
                if wb.set(SheetId(0), CellAddr { row: r, col: c }, v).is_err() {
                    return false;
                }
                snapshots.push(wb.to_xlsx_bytes());
            }
            for _ in 0..ops.len() {
                if !wb.undo() {
                    return false;
                }
            }
            // After undoing all edits, every cell in 1..=8 x 1..=6 must be blank
            for r in 1..=8u32 {
                for c in 1..=6u16 {
                    if !matches!(
                        wb.get(SheetId(0), CellAddr { row: r, col: c }),
                        Ok(CellValue::Blank)
                    ) {
                        return false;
                    }
                }
            }
            for _ in 0..ops.len() {
                if !wb.redo() {
                    return false;
                }
            }
            // Final cells match a fresh replay of ops
            let mut replay = WorkbookEngine::new("Prop");
            for &(r, c, v) in ops {
                let _ = replay.set(SheetId(0), CellAddr { row: r, col: c }, v);
            }
            for r in 1..=8u32 {
                for c in 1..=6u16 {
                    let a = CellAddr { row: r, col: c };
                    if wb.get(SheetId(0), a).ok() != replay.get(SheetId(0), a).ok() {
                        return false;
                    }
                }
            }
            true
        },
        |ops| {
            let mut out = Vec::new();
            for i in 0..ops.len() {
                let mut c = ops.clone();
                c.remove(i);
                out.push(c);
            }
            out
        },
    );
}

#[test]
fn structured_mutation_fuzzer_never_panics_on_corrupted_xlsx_xls_ods_csv_and_formulas() {
    let mut base = WorkbookEngine::new("FuzzSeed");
    base.set("FuzzSeed", "A1", 42.0).unwrap();
    base.set("FuzzSeed", "B1", Formula("=A1*2+SUM(A1:A5)"))
        .unwrap();
    base.recalculate_all();

    let seed_xlsx = base.to_xlsx_bytes();
    let seed_xls = base.to_biff8_xls_bytes();
    let seed_ods = base.to_ods_bytes();
    let seed_csv = base
        .export_sheet_csv_bytes(SheetId(0), ',', CsvEncoding::Utf8)
        .unwrap();

    let mut rng = SplitMix64::new(0xF022_0000_2026);

    let mutate_bytes = |rng: &mut SplitMix64, seed: &[u8]| -> Vec<u8> {
        let mut buf = seed.to_vec();
        if buf.is_empty() {
            return buf;
        }
        let mutations = 1 + rng.gen_range(8);
        for _ in 0..mutations {
            if buf.is_empty() {
                break;
            }
            match rng.gen_range(4) {
                0 => {
                    let idx = rng.gen_range(buf.len());
                    buf[idx] ^= 1u8 << rng.gen_range(8);
                }
                1 => {
                    let idx = rng.gen_range(buf.len());
                    buf[idx] = (rng.next_u64() & 0xFF) as u8;
                }
                2 => {
                    let new_len = rng.gen_range(buf.len());
                    buf.truncate(new_len);
                }
                _ => {
                    let idx = rng.gen_range(buf.len());
                    let b = (rng.next_u64() & 0xFF) as u8;
                    buf.insert(idx, b);
                }
            }
        }
        buf
    };

    // 1. Mutate OOXML ZIP64 / XML packages (250 structured mutations)
    for _ in 0..250 {
        let mutated = mutate_bytes(&mut rng, &seed_xlsx);
        let _ = decode_xlsx(&mutated);
        let _ = WorkbookEngine::from_xlsx_bytes(&mutated);
    }

    // 2. Mutate BIFF8 / OLE2 containers (200 structured mutations)
    for _ in 0..200 {
        let mutated = mutate_bytes(&mut rng, &seed_xls);
        let _ = WorkbookEngine::from_biff8_xls_bytes(&mutated);
    }

    // 3. Mutate ODS archives (150 structured mutations)
    for _ in 0..150 {
        let mutated = mutate_bytes(&mut rng, &seed_ods);
        let _ = WorkbookEngine::from_ods_bytes(&mutated);
    }

    // 4. Mutate CSV bytes (UTF-8 & CP949, 200 mutations)
    for _ in 0..200 {
        let mutated = mutate_bytes(&mut rng, &seed_csv);
        let _ = WorkbookEngine::from_csv_bytes("F", &mutated, ',', Some(CsvEncoding::Utf8));
        let _ = WorkbookEngine::from_csv_bytes("F", &mutated, ',', Some(CsvEncoding::Cp949));
    }

    // 5. Formula parser / evaluator adversarial token soup (400 mutations)
    let alphabet = b"=+-*/^&(),:;!\"'$@#0123456789ABCDEFXYZ{}[]<> \t\n";
    for _ in 0..400 {
        let len = 1 + rng.gen_range(96);
        let mut s = String::with_capacity(len + 1);
        s.push('=');
        for _ in 0..len {
            let ch = alphabet[rng.gen_range(alphabet.len())] as char;
            s.push(ch);
        }
        let _ = parse_formula(&s);
        let _ = xlsx6::diagnose_formula_rich(&s);
    }
}
