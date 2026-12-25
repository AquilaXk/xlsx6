#[cfg(test)]
use super::*;
use crate::ast::parse_formula;

fn cell(a1: &str) -> CellRefKey {
    CellRefKey::from_a1(a1).unwrap()
}

fn central_fd(expr: &Expr, var: &CellRefKey, pt: &BTreeMap<CellRefKey, f64>, h: f64) -> f64 {
    let mut p_hi = pt.clone();
    let mut p_lo = pt.clone();
    let x0 = pt[var];
    p_hi.insert(var.clone(), x0 + h);
    p_lo.insert(var.clone(), x0 - h);
    let f_hi = eval_numeric_expr(expr, &p_hi).unwrap();
    let f_lo = eval_numeric_expr(expr, &p_lo).unwrap();
    (f_hi - f_lo) / (2.0 * h)
}

#[test]
fn symbolic_differentiation_matches_finite_differences_across_all_supported_functions() {
    let x = cell("A1");
    let y = cell("B1");
    let mut pt = BTreeMap::new();
    pt.insert(x.clone(), 0.45);
    pt.insert(y.clone(), 1.35);

    let formulas = [
        "=A1^3 - 4*A1^2 + 7*A1 - 9",
        "=(A1 * B1 + 2) / (A1^2 + B1)",
        "=EXP(A1 * B1) + LN(A1 + 2)",
        "=LOG(A1 + 2, 3) + LOG10(A1 + 5)",
        "=LOG(A1 + 2, B1 + 1)",
        "=SQRT(A1^2 + B1^2)",
        "=SIN(A1) * COS(B1) + TAN(A1)",
        "=ASIN(A1) + ACOS(A1) + ATAN(A1 * B1)",
        "=ATAN2(A1 + 1, B1)",
        "=SINH(A1) + COSH(A1) + TANH(A1 * B1)",
        "=ABS(A1 - 1) + POWER(A1 + 1, B1)",
        "=A1 ^ (B1 + 1) + 2 ^ A1",
        "=SUM(A1:B1, A1^2)",
        "=AVERAGE(A1:B1, 3*A1)",
        "=PRODUCT(A1, B1, A1 + 1)",
    ];

    for raw in formulas {
        let expr = parse_formula(raw).unwrap();
        let d_dx = differentiate_expr(&expr, &x).unwrap();
        let sym_val = eval_numeric_expr(&d_dx, &pt).unwrap();
        let num_val = central_fd(&expr, &x, &pt, 1e-6);
        assert!(
            (sym_val - num_val).abs() < 1e-5,
            "mismatch for {}: sym={} vs fd={}",
            raw,
            sym_val,
            num_val
        );
    }
}

#[test]
fn simplifier_canonicalizes_identities_zero_absorption_powers_and_like_terms() {
    let e1 = parse_formula("=2*A1 + 3*A1 - A1 + 0 + (B1 - B1)").unwrap();
    let s1 = simplify_expr(&e1);
    let mut pt = BTreeMap::new();
    pt.insert(cell("A1"), 7.0);
    pt.insert(cell("B1"), 99.0);
    assert!((eval_numeric_expr(&s1, &pt).unwrap() - 28.0).abs() < 1e-12);
    assert!(!expr_depends_on_cell(&s1, &cell("B1")));

    // Zero absorption and power folding
    let e2 = parse_formula("=(A1^2)^3 * A1^4 / A1^8 + 0 * SIN(B1)").unwrap();
    let s2 = simplify_expr(&e2);
    // Should collapse to A1^2
    assert!((eval_numeric_expr(&s2, &pt).unwrap() - 49.0).abs() < 1e-12);
    assert!(ast_expr_size(&s2) <= 4);

    // Commutative equivalence: (B1 + A1) * 1 == A1 + B1
    let a = simplify_expr(&parse_formula("=(B1 + A1) * 1 + 0").unwrap());
    let b = simplify_expr(&parse_formula("=A1 + B1").unwrap());
    assert!(expr_structurally_equal(&a, &b));

    // Transcendental reductions: LN(EXP(A1)) + EXP(LN(B1)) -> A1 + B1
    let t = simplify_expr(&parse_formula("=LN(EXP(A1)) + EXP(LN(B1))").unwrap());
    assert!(expr_structurally_equal(&t, &b));

    // Polynomial expansion
    let exp_p = expand_expr(&parse_formula("=(A1 + 2)^2 - (A1^2 + 4*A1)").unwrap());
    assert!(expr_structurally_equal(&exp_p, &Expr::Number(4.0)));
}

#[test]
fn symbolic_jacobian_hessian_taylor_and_newton_raphson_solver_converge() {
    let x = cell("A1");
    let y = cell("B1");
    // Nonlinear system: x^2 + y^2 - 25 = 0, x - y - 1 = 0 -> positive root (4, 3)
    let f1 = parse_formula("=A1^2 + B1^2 - 25").unwrap();
    let f2 = parse_formula("=A1 - B1 - 1").unwrap();

    let jac = build_symbolic_jacobian(&[f1.clone(), f2.clone()], &[x.clone(), y.clone()]).unwrap();
    let mut pt = BTreeMap::new();
    pt.insert(x.clone(), 4.0);
    pt.insert(y.clone(), 3.0);
    let j_val = jac.evaluate(&pt).unwrap();
    assert!((j_val.get(0, 0) - 8.0).abs() < 1e-12);
    assert!((j_val.get(0, 1) - 6.0).abs() < 1e-12);
    assert!((j_val.get(1, 0) - 1.0).abs() < 1e-12);
    assert!((j_val.get(1, 1) + 1.0).abs() < 1e-12);

    let sol = newton_raphson_solve_system(
        &[f1, f2],
        &[x.clone(), y.clone()],
        &[2.0, 1.0],
        &BTreeMap::new(),
        30,
        1e-12,
    )
    .unwrap();
    assert!(sol.converged);
    assert!((sol.values[&x] - 4.0).abs() < 1e-10);
    assert!((sol.values[&y] - 3.0).abs() < 1e-10);

    // Hessian of x^3 + 2*x*y + y^2 at (2, 3): [[12, 2], [2, 2]]
    let obj = parse_formula("=A1^3 + 2*A1*B1 + B1^2").unwrap();
    let hess = build_symbolic_hessian(&obj, &[x.clone(), y.clone()]).unwrap();
    let mut pt2 = BTreeMap::new();
    pt2.insert(x.clone(), 2.0);
    pt2.insert(y.clone(), 3.0);
    let h_val = hess.evaluate(&pt2).unwrap();
    assert!((h_val.get(0, 0) - 12.0).abs() < 1e-10);
    assert!((h_val.get(0, 1) - 2.0).abs() < 1e-10);
    assert!((h_val.get(1, 0) - 2.0).abs() < 1e-10);
    assert!((h_val.get(1, 1) - 2.0).abs() < 1e-10);

    // Taylor expansion of EXP(A1) around 0 to degree 4 evaluated at 0.2
    let exp_e = parse_formula("=EXP(A1)").unwrap();
    let tay = taylor_expand_1d(&exp_e, &x, 0.0, 4).unwrap();
    let mut pt3 = BTreeMap::new();
    pt3.insert(x, 0.2);
    let approx = eval_numeric_expr(&tay, &pt3).unwrap();
    assert!((approx - 0.2f64.exp()).abs() < 1e-5);
}

#[test]
fn interval_arithmetic_encloses_true_values_and_catches_domain_and_div_zero_risks() {
    // Soundness check for sin/cos extrema and arithmetic
    let iv_angle = IntervalF64::new(0.0, 2.0).unwrap();
    let s = iv_angle.sin();
    assert!(s.lo <= 0.0 && s.hi >= 1.0); // Contains pi/2 -> max is 1.0
    let c = iv_angle.cos();
    assert!(c.lo <= 2.0f64.cos() && c.hi >= 1.0); // Contains 0 -> max is 1.0

    // Static analyzer catches possible division by zero
    let mut bounds = BTreeMap::new();
    bounds.insert(cell("A1"), IntervalF64::new(1.0, 5.0).unwrap());
    bounds.insert(cell("B1"), IntervalF64::new(-1.0, 2.0).unwrap());

    let div_expr = parse_formula("=A1 / B1").unwrap();
    let rep_div = evaluate_expr_interval(&div_expr, &bounds);
    assert!(rep_div.has_div_by_zero_risk());

    // Static analyzer catches definite negative SQRT and possible non-positive LN
    let bad_sqrt = parse_formula("=SQRT(-2 - A1)").unwrap();
    let rep_sqrt = evaluate_expr_interval(&bad_sqrt, &bounds);
    assert_eq!(rep_sqrt.definite_error, Some(CalcError::Num));
    assert!(rep_sqrt
        .warnings
        .iter()
        .any(|w| w.kind == DomainIssueKind::DefiniteNegativeSqrt));

    let risk_ln = parse_formula("=LN(B1)").unwrap();
    let rep_ln = evaluate_expr_interval(&risk_ln, &bounds);
    assert!(rep_ln
        .warnings
        .iter()
        .any(|w| w.kind == DomainIssueKind::PossibleNonPositiveLog));

    // Subdivision refinement tightens dependency-problem formula A1 * (1 - A1) on [0, 1]
    // Exact range is [0, 0.25]; naive interval eval yields [0, 1]
    let dep_expr = parse_formula("=A1 * (1 - A1)").unwrap();
    let mut unit_bounds = BTreeMap::new();
    unit_bounds.insert(cell("A1"), IntervalF64::new(0.0, 1.0).unwrap());
    let naive = evaluate_expr_interval(&dep_expr, &unit_bounds);
    let refined = refine_interval_subdivision(&dep_expr, &unit_bounds, 32);
    assert!(refined.is_guaranteed_safe());
    assert!(refined.bounds.width() < naive.bounds.width() * 0.4);
    // Verify sound enclosure for sample points in [0, 1]
    for k in 0..=20 {
        let v = (k as f64) / 20.0;
        let exact = v * (1.0 - v);
        assert!(refined.bounds.contains(exact));
    }
}

#[test]
fn dimensional_unit_checker_validates_physics_formulas_and_detects_mismatches() {
    let mut units = BTreeMap::new();
    units.insert(cell("A1"), UnitDim::KILOGRAM); // mass
    units.insert(cell("B1"), UnitDim::VELOCITY); // velocity m/s
    units.insert(cell("C1"), UnitDim::METER); // length m
    units.insert(cell("D1"), UnitDim::SECOND); // time s
    units.insert(cell("E1"), UnitDim::AREA); // area m^2

    // Kinetic energy: 0.5 * m * v^2 -> Joules
    let ke = parse_formula("=0.5 * A1 * B1^2").unwrap();
    let rep_ke = infer_expr_unit(&ke, &units);
    assert!(rep_ke.is_consistent);
    assert_eq!(rep_ke.inferred, Some(UnitDim::JOULE));

    // SQRT(Area) -> Length (meter)
    let side = parse_formula("=SQRT(E1)").unwrap();
    let rep_side = infer_expr_unit(&side, &units);
    assert!(rep_side.is_consistent);
    assert_eq!(rep_side.inferred, Some(UnitDim::METER));

    // Invalid: adding length + time -> AdditionMismatch
    let bad_add = parse_formula("=C1 + D1").unwrap();
    let rep_add = infer_expr_unit(&bad_add, &units);
    assert!(!rep_add.is_consistent);
    assert!(rep_add
        .diagnostics
        .iter()
        .any(|d| d.kind == UnitConflictKind::AdditionMismatch));

    // Invalid: SIN(length) -> NonDimensionlessTranscendentalArg
    let bad_sin = parse_formula("=SIN(C1)").unwrap();
    let rep_sin = infer_expr_unit(&bad_sin, &units);
    assert!(!rep_sin.is_consistent);
    assert!(rep_sin
        .diagnostics
        .iter()
        .any(|d| d.kind == UnitConflictKind::NonDimensionlessTranscendentalArg));

    // Invalid: SQRT(meter) -> FractionalUnitRoot
    let bad_root = parse_formula("=SQRT(C1)").unwrap();
    let rep_root = infer_expr_unit(&bad_root, &units);
    assert!(!rep_root.is_consistent);
    assert!(rep_root
        .diagnostics
        .iter()
        .any(|d| d.kind == UnitConflictKind::FractionalUnitRoot));

    // Compound unit parser & conversion: 36 km/h == 10 m/s
    let mps = convert_value_between_units(36.0, "km/h", "m/s").unwrap();
    assert!((mps - 10.0).abs() < 1e-12);
    assert_eq!(UnitDim::from_symbol("kg*m^2/s^2").unwrap(), UnitDim::JOULE);
    // Incompatible conversion rejected
    assert!(convert_value_between_units(10.0, "m/s", "kg").is_err());
}
