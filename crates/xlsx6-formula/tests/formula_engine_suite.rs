#![forbid(unsafe_code)]

//! Comprehensive unit & integration test suite for `xlsx6-formula`.

use std::collections::{BTreeMap, HashMap};

use xlsx6_formula::array_engine::{eval_groupby_array, eval_pivotby_array, GroupAggOp, Matrix2D};
use xlsx6_formula::array_val::{fn_mdeterm, fn_minverse, fn_wraprows_wrapcols, ArrayGrid};
use xlsx6_formula::bytecode::{
    compile_expr_to_bytecode, execute_bytecode, DirtyBitboardPropagator,
};
use xlsx6_formula::cost_optimizer::{CalcQueryOptimizer, CostModel};
use xlsx6_formula::dag::DepGraph;
use xlsx6_formula::diagnostics::{
    damerau_levenshtein, diagnose_formula_rich, format_circular_reference_diagnostic,
    suggest_closest_functions,
};
use xlsx6_formula::financial_engine::{
    analyze_fixed_coupon_bond, black_scholes_merton, implied_volatility_bsm, solve_bond_ytm,
    year_fraction_exact, DayCountBasis, ZeroYieldCurve,
};
use xlsx6_formula::fn_bond_regex::{
    fn_accrint, fn_accrintm, fn_amordegrc, fn_amorlinc, fn_coupdaybs, fn_coupdays, fn_coupdaysnc,
    fn_coupncd, fn_coupnum, fn_couppcd, fn_duration_mduration, fn_oddfprice, fn_oddfyield,
    fn_oddlprice, fn_oddlyield, fn_price, fn_pricedisc, fn_pricemat, fn_received, fn_tbilleq,
    fn_tbillprice, fn_tbillyield, fn_yield, fn_yielddisc, fn_yieldmat, BondConvention,
    FrenchAmorParams, OddFirstSchedule,
};
use xlsx6_formula::fn_lookup_db::{eval_subtotal_or_aggregate, SubtotalOptions};
use xlsx6_formula::fn_registry::EXCEL_FN_CATALOG;
use xlsx6_formula::linter::{
    ast_canonical_equal, fold_constant_arithmetic, lint_formula_expr, lookup_modern_replacement,
    modernize_legacy_functions,
};
use xlsx6_formula::rewrite::{
    autofill_expr_tile, convert_r1c1_to_a1_string, copy_formula_string_with_offset,
    delete_sheet_in_expr, displace_expr, normalize_localized_formula_to_en,
    parse_localized_formula, parse_r1c1_formula, rename_defined_name_in_expr, rename_sheet_in_expr,
    rename_table_in_expr, rewrite_expr_for_cut_paste, CutPasteSpec, FillAxisDirection,
    StructuralAction,
};
use xlsx6_formula::robin_hood::{hash_lookup_key, RobinHoodLookupIndex};
use xlsx6_formula::static_analysis::{
    audit_expr, diagnose_formula_syntax, formula_directly_references_cell,
    parse_or_preserve_raw_formula, FormulaParseStatus,
};
use xlsx6_formula::statistical_engine::{
    average_ranks, erf_accurate, fit_weighted_ridge_regression, kendall_tau_b, ln_gamma,
    mann_whitney_u_test, nelder_mead_minimize, normal_cdf, pearson_r, regularized_beta_i,
    regularized_gamma_p, spearman_rho,
};
use xlsx6_formula::stringify::{
    stringify_expr_a1, stringify_expr_ooxml_xlfn, stringify_formula_a1,
    stringify_formula_localized, stringify_formula_r1c1,
};
use xlsx6_formula::symbolic_algebra::{
    differentiate_expr, eval_numeric_expr, evaluate_expr_interval, simplify_expr, CellRefKey,
    IntervalF64,
};
use xlsx6_formula::timeseries_engine::{acf, fft, hodrick_prescott_filter, ifft, Complex64};
use xlsx6_formula::{
    evaluate_cell_in_workbook, evaluate_cell_with_mode, fingerprint_pure_expr, parse_formula,
    shift_formula_relative, EvalOutput, FormulaEvalMode, LookupKey, QueryPlanContext, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, GridLocaleId, PackedCoord, SheetId,
    SparseSheet, StoredCell, StyleId, TableSpec,
};

struct MiniWb {
    sheets: Vec<SparseSheet>,
    tables: Vec<TableSpec>,
    names: HashMap<String, (SheetId, CellRect)>,
    formulas: HashMap<String, String>,
    spills: HashMap<(SheetId, CellAddr), CellRect>,
}

impl MiniWb {
    fn new(name: &str) -> Self {
        Self {
            sheets: vec![SparseSheet::new(name)],
            tables: Vec::new(),
            names: HashMap::new(),
            formulas: HashMap::new(),
            spills: HashMap::new(),
        }
    }

    fn add_sheet(&mut self, name: &str) -> SheetId {
        let id = SheetId(self.sheets.len() as u16);
        self.sheets.push(SparseSheet::new(name));
        id
    }

    fn set_val(&mut self, sheet: usize, a1: &str, v: CellValue) {
        let addr = CellAddr::from_a1(a1).unwrap();
        self.sheets[sheet].set_cell(
            addr,
            StoredCell {
                raw_formula: None,
                value: v,
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    fn eval(&self, formula: &str) -> CellValue {
        let ast = parse_formula(formula).unwrap_or_else(|e| panic!("parse {formula}: {e:?}"));
        let mut plan = QueryPlanContext::default();
        match evaluate_cell_in_workbook(
            &ast,
            SheetId(0),
            CellAddr { row: 1, col: 1 },
            self,
            &mut plan,
        ) {
            EvalOutput::Scalar(v) => v,
            EvalOutput::Array(g) => g.get(0, 0).clone(),
            other => other.into_scalar(),
        }
    }

    fn eval_array(&self, formula: &str) -> ArrayGrid {
        let ast = parse_formula(formula).unwrap_or_else(|e| panic!("parse {formula}: {e:?}"));
        let mut plan = QueryPlanContext::default();
        match evaluate_cell_with_mode(
            &ast,
            SheetId(0),
            CellAddr { row: 1, col: 1 },
            self,
            &mut plan,
            FormulaEvalMode::DynamicArray,
        ) {
            EvalOutput::Array(g) => g,
            EvalOutput::Scalar(v) => ArrayGrid::new(1, 1, vec![v]).unwrap(),
            other => ArrayGrid::new(1, 1, vec![other.into_scalar()]).unwrap(),
        }
    }
}

impl WorkbookView for MiniWb {
    fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
        self.sheets.get(id.0 as usize)
    }
    fn sheet_id_by_name(&self, name: &str) -> Option<SheetId> {
        self.sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
            .map(|i| SheetId(i as u16))
    }
    fn sheet_count(&self) -> usize {
        self.sheets.len()
    }
    fn date_1904(&self) -> bool {
        false
    }
    fn date_system(&self) -> DateSystem {
        DateSystem::Excel1900
    }
    fn resolve_defined_name(&self, name: &str) -> Option<(SheetId, CellRect)> {
        self.names.get(&name.to_ascii_uppercase()).copied()
    }
    fn resolve_defined_formula(&self, name: &str) -> Option<&str> {
        self.formulas
            .get(&name.to_ascii_uppercase())
            .map(String::as_str)
    }
    fn spill_rect_of(&self, sheet: SheetId, anchor: CellAddr) -> Option<CellRect> {
        self.spills.get(&(sheet, anchor)).copied()
    }
    fn resolve_table(
        &self,
        sheet: SheetId,
        caller: CellAddr,
        table_name: Option<&str>,
    ) -> Option<&TableSpec> {
        match table_name {
            Some(n) => self.tables.iter().find(|t| t.name.eq_ignore_ascii_case(n)),
            None => self
                .tables
                .iter()
                .find(|t| t.sheet_id == sheet && t.rect.contains(caller)),
        }
    }
}

fn assert_num_close(v: CellValue, expected: f64, tol: f64) {
    match v {
        CellValue::Number(x) => {
            assert!(
                (x - expected).abs() <= tol,
                "expected {expected} +/- {tol}, got {x}"
            );
        }
        other => panic!("expected Number({expected}), got {other:?}"),
    }
}

#[test]
fn parser_precedence_unary_percent_concat_power() {
    let wb = MiniWb::new("S");
    assert_num_close(wb.eval("=2+3*4^2"), 50.0, 1e-12);
    assert_num_close(wb.eval("=-2^2"), 4.0, 1e-12);
    assert_num_close(wb.eval("=50%+25%"), 0.75, 1e-12);
    assert_eq!(wb.eval("=\"A\"&\"B\"&123"), CellValue::Text("AB123".into()));
}

#[test]
fn parser_rejects_malformed_and_evaluates_runtime_errors() {
    let wb = MiniWb::new("S");
    assert_eq!(wb.eval("=1/0"), CellValue::Error(CalcError::DivZero));
    assert_eq!(wb.eval("=1+\"abc\""), CellValue::Error(CalcError::Value));
    assert!(parse_formula("=SUM(A1:B2").is_err());
    assert!(parse_formula("=1+*2").is_err());
    assert!(parse_formula("=\"unterminated").is_err());
}

#[test]
fn canonical_a1_r1c1_and_xlfn_roundtrip() {
    let f = "=XLOOKUP(A2,$B$2:$B$10,$C$2:$C$10,\"N/A\")";
    let ast = parse_formula(f).unwrap();
    assert_eq!(stringify_formula_a1(&ast), f);
    assert!(stringify_expr_ooxml_xlfn(&ast).contains("_xlfn.XLOOKUP"));

    let caller = CellAddr::from_a1("D2").unwrap();
    let r1c1 = stringify_formula_r1c1(&ast, caller);
    assert!(r1c1.contains("RC[-3]") && r1c1.contains("R2C2:R10C2"));
    let back = convert_r1c1_to_a1_string(&r1c1, caller).unwrap();
    assert_eq!(back, f.trim_start_matches('='));

    let r_ast = parse_r1c1_formula(&r1c1, caller).unwrap();
    assert_eq!(stringify_formula_a1(&r_ast), f);
}

#[test]
fn localized_formula_roundtrips_de_fr_es() {
    let sum_ast = parse_formula("=SUM(A1:A5)+IF(B1>0,1.5,0)").unwrap();
    let de = stringify_formula_localized(&sum_ast, GridLocaleId::DeDe);
    assert!(de.contains("SUMME") && de.contains("WENN") && de.contains("1,5"));
    let fr = stringify_formula_localized(&sum_ast, GridLocaleId::FrFr);
    assert!(fr.contains("SOMME") && fr.contains("SI"));
    let es = stringify_formula_localized(&sum_ast, GridLocaleId::EsEs);
    assert!(es.contains("SUMA") && es.contains("SI"));

    let reparsed_de = parse_localized_formula(&de, GridLocaleId::DeDe).unwrap();
    assert_eq!(
        stringify_formula_a1(&reparsed_de),
        stringify_formula_a1(&sum_ast)
    );
    let norm = normalize_localized_formula_to_en(&de, GridLocaleId::DeDe);
    assert!(norm.contains("SUM(") && norm.contains("IF("));
}

#[test]
fn formula_shift_copy_and_rename_rewrites() {
    let expr = parse_formula("=SUM(Sheet1!A1:B5)+SalesTable[Amount]+TaxRate").unwrap();
    let shifted = shift_formula_relative("=A1+$B$1+C$2+$D3", 3, 2);
    assert_eq!(shifted, "=C4+$B$1+E$2+$D6");

    let copied = copy_formula_string_with_offset("=SUM(A1:A5)", 2, 1).unwrap();
    assert_eq!(copied, "=SUM(B3:B7)");

    let renamed_s = rename_sheet_in_expr(&expr, "Sheet1", "Q1 Data");
    assert!(stringify_expr_a1(&renamed_s).contains("'Q1 Data'!A1:B5"));

    let renamed_t = rename_table_in_expr(&expr, "SalesTable", "RevTable");
    assert!(stringify_expr_a1(&renamed_t).contains("RevTable[Amount]"));

    let renamed_n = rename_defined_name_in_expr(&expr, "TaxRate", "VatRate");
    assert!(stringify_expr_a1(&renamed_n).contains("VatRate"));

    let deleted = delete_sheet_in_expr(&expr, "Sheet1");
    assert!(stringify_expr_a1(&deleted).contains("#REF!"));
}

#[test]
fn formula_displace_cut_paste_and_autofill_tile() {
    let disp = displace_expr(
        &parse_formula("=SUM(B2:D5)").unwrap(),
        SheetId(0),
        &StructuralAction::InsertRows {
            sheet: SheetId(0),
            at_row: 3,
            count: 2,
        },
        &|_| Some(SheetId(0)),
    );
    assert_eq!(stringify_formula_a1(&disp), "=SUM(B2:D7)");

    let cut = rewrite_expr_for_cut_paste(
        &parse_formula("=A1+B2").unwrap(),
        SheetId(0),
        false,
        &CutPasteSpec {
            src_sheet: SheetId(0),
            src_rect: CellRect::from_a1_range("A1:A3").unwrap(),
            dst_sheet: SheetId(0),
            dst_top_left: CellAddr::from_a1("E10").unwrap(),
        },
        &|_| Some(SheetId(0)),
        &|_| Some("Sheet1".to_owned()),
    );
    assert_eq!(stringify_formula_a1(&cut), "=E10+B2");

    let src = CellRect::from_a1_range("B1:B1").unwrap();
    let dst = CellRect::from_a1_range("B1:B4").unwrap();
    let src_exprs = vec![vec![Some(parse_formula("=A1*2").unwrap())]];
    let tiles = autofill_expr_tile(src, &src_exprs, dst, FillAxisDirection::Down);
    assert_eq!(tiles.len(), 3);
    assert_eq!(tiles[2].formula_a1, "=A4*2");
}

#[test]
fn diagnostics_levenshtein_suggestions_and_circular_ref() {
    assert_eq!(damerau_levenshtein("VLOOKP", "VLOOKUP"), 1);
    let sugg = suggest_closest_functions("XLOOKP", 3);
    assert!(sugg.contains(&"XLOOKUP"));

    let rich = diagnose_formula_rich("=XLOOKP(A1,B1:B5,C1:C5");
    assert!(!rich.is_empty());

    let circ =
        format_circular_reference_diagnostic(&["Sheet1!A1".to_owned(), "Sheet1!B1".to_owned()]);
    assert!(circ.message.contains("A1") && circ.message.contains("B1"));
}

#[test]
fn linter_constant_folding_and_legacy_modernization() {
    let raw = parse_formula("=1+2*3+A1").unwrap();
    let folded = fold_constant_arithmetic(&raw);
    assert_eq!(stringify_formula_a1(&folded), "=7+A1");

    let e1 = parse_formula("=sum(a1 : a5) + b1").unwrap();
    let e2 = parse_formula("=SUM(A1:A5)+B1").unwrap();
    assert!(ast_canonical_equal(&e1, &e2));

    assert_eq!(lookup_modern_replacement("STDEV"), Some("STDEV.S"));
    let legacy = parse_formula("=STDEV(A1:A10)+VAR(A1:A10)").unwrap();
    let findings = lint_formula_expr(&legacy);
    assert!(!findings.is_empty());
    let modern = modernize_legacy_functions(&legacy);
    let mod_s = stringify_formula_a1(&modern);
    assert!(mod_s.contains("STDEV.S") && mod_s.contains("VAR.S"));
}

#[test]
fn static_analysis_syntax_diagnostics_and_volatility_audit() {
    assert!(diagnose_formula_syntax("=SUM(A1:A5").is_some());
    assert!(matches!(
        parse_or_preserve_raw_formula("=SUM(A1:A5)"),
        FormulaParseStatus::Valid(_)
    ));
    assert!(matches!(
        parse_or_preserve_raw_formula("=SUM(A1:A5"),
        FormulaParseStatus::InvalidRaw { .. }
    ));

    let audit = audit_expr(
        &parse_formula("=NOW()+SUM(A1:B5)").unwrap(),
        SheetId(0),
        &|_| Some(SheetId(0)),
    );
    assert!(audit.is_volatile);
    assert!(formula_directly_references_cell(
        &parse_formula("=SUM(A1:B5)").unwrap(),
        SheetId(0),
        SheetId(0),
        CellAddr::from_a1("B3").unwrap(),
        &|_| Some(SheetId(0))
    ));
    assert!(EXCEL_FN_CATALOG.len() >= 508);
}

#[test]
fn bytecode_vm_compiles_and_executes_range_aggregates() {
    let mut wb = MiniWb::new("VM");
    wb.set_val(0, "A1", CellValue::Number(10.0));
    wb.set_val(0, "A2", CellValue::Number(20.0));
    wb.set_val(0, "A3", CellValue::Number(30.0));

    let expr = parse_formula("=SUM(A1:A3)*2+AVERAGE(A1:A3)").unwrap();
    let chunk = compile_expr_to_bytecode(&expr, SheetId(0), &wb).expect("compile bytecode");
    let mut plan = QueryPlanContext::default();
    let res = execute_bytecode(&chunk, &wb, &mut plan);
    assert_num_close(res, 140.0, 1e-9);
}

#[test]
fn dirty_bitboard_propagates_waves_across_edges() {
    let mut prop = DirtyBitboardPropagator::new();
    let a1 = CellAddr::from_a1("A1").unwrap().pack(SheetId(0));
    let b1 = CellAddr::from_a1("B1").unwrap().pack(SheetId(0));
    let c1 = CellAddr::from_a1("C1").unwrap().pack(SheetId(0));
    prop.add_edge(a1, b1);
    prop.add_edge(b1, c1);
    let dirty_count = prop.propagate_dirty_roots(&[a1]);
    assert!(dirty_count >= 3);
    assert!(prop.is_dirty(a1) && prop.is_dirty(b1) && prop.is_dirty(c1));
    let waves = prop.dirty_waves();
    assert!(!waves.is_empty());
}

#[test]
fn depgraph_topological_order_and_cycle_detection() {
    let mut dag = DepGraph::new();
    let a1 = CellAddr::from_a1("A1").unwrap().pack(SheetId(0));
    let b1 = CellAddr::from_a1("B1").unwrap().pack(SheetId(0));
    let c1 = CellAddr::from_a1("C1").unwrap().pack(SheetId(0));
    let d1 = CellAddr::from_a1("D1").unwrap().pack(SheetId(0));

    dag.bind_expr(
        b1,
        &parse_formula("=A1*2").unwrap(),
        &|_| Some(SheetId(0)),
        &|_| None,
    );
    dag.bind_expr(
        c1,
        &parse_formula("=B1+10").unwrap(),
        &|_| Some(SheetId(0)),
        &|_| None,
    );
    let sched = dag.schedule_from(&[a1]);
    assert!(sched.cyclic.is_empty());
    let pos_b = sched.ordered.iter().position(|&x| x == b1).unwrap();
    let pos_c = sched.ordered.iter().position(|&x| x == c1).unwrap();
    assert!(pos_b < pos_c);

    dag.bind_expr(
        d1,
        &parse_formula("=C1+1").unwrap(),
        &|_| Some(SheetId(0)),
        &|_| None,
    );
    dag.bind_expr(
        c1,
        &parse_formula("=D1+1").unwrap(),
        &|_| Some(SheetId(0)),
        &|_| None,
    );
    let cyc_sched = dag.schedule_from(&[c1]);
    assert!(cyc_sched.cyclic.contains(&c1) && cyc_sched.cyclic.contains(&d1));
}

#[test]
fn robin_hood_lookup_index_exact_and_monotone_probes() {
    let mut idx = RobinHoodLookupIndex::with_capacity(64);
    for i in 0..50u32 {
        let k = LookupKey::from_cell_value(&CellValue::Text(format!("SKU-{i:03}"))).unwrap();
        assert_ne!(hash_lookup_key(&k), 0);
        idx.insert(k, i);
    }
    let q = LookupKey::from_cell_value(&CellValue::Text("sku-027".into())).unwrap();
    assert_eq!(idx.get_first(&q), Some(27));
    assert_eq!(idx.len(), 50);
}

#[test]
fn cost_query_optimizer_builds_plan_and_cse_fingerprints() {
    let mut wb = MiniWb::new("Plan");
    for r in 1..=20u32 {
        wb.set_val(0, &format!("A{r}"), CellValue::Text(format!("K{r}")));
        wb.set_val(0, &format!("B{r}"), CellValue::Number((r as f64) * 10.0));
    }
    let c1 = CellAddr::from_a1("C1").unwrap().pack(SheetId(0));
    let c2 = CellAddr::from_a1("C2").unwrap().pack(SheetId(0));
    let e1 = parse_formula("=VLOOKUP(\"K5\",$A$1:$B$20,2,FALSE)+SUM($B$1:$B$20)").unwrap();
    let e2 = parse_formula("=VLOOKUP(\"K12\",$A$1:$B$20,2,FALSE)+SUM($B$1:$B$20)").unwrap();
    let mut asts: HashMap<PackedCoord, _> = HashMap::new();
    asts.insert(c1, e1.clone());
    asts.insert(c2, e2.clone());

    let mut dag = DepGraph::new();
    dag.bind_expr(c1, &e1, &|_| Some(SheetId(0)), &|_| None);
    dag.bind_expr(c2, &e2, &|_| Some(SheetId(0)), &|_| None);

    let opt = CalcQueryOptimizer::new(CostModel::default());
    let plan = opt.build_plan(&wb, &asts, &dag);
    assert_eq!(plan.nodes.len(), 2);
    assert!(!plan.explain_text().is_empty());
    assert!(plan.explain_json().starts_with('{'));

    let fp1 = fingerprint_pure_expr(
        &parse_formula("=SUM($B$1:$B$20)").unwrap(),
        SheetId(0),
        &|_| Some(SheetId(0)),
    );
    let fp2 = fingerprint_pure_expr(
        &parse_formula("=SUM($B$1:$B$20)").unwrap(),
        SheetId(0),
        &|_| Some(SheetId(0)),
    );
    assert_eq!(fp1, fp2);
}

#[test]
fn financial_engine_year_fraction_bsm_iv_and_zero_curve() {
    let yf = year_fraction_exact(
        46023.0,
        46204.0,
        DayCountBasis::ActualActual,
        DateSystem::Excel1900,
    )
    .unwrap();
    assert!((yf - 0.49589).abs() < 0.01);

    let g = black_scholes_merton(100.0, 100.0, 1.0, 0.05, 0.0, 0.20, true).unwrap();
    assert!((g.price - 10.4506).abs() < 0.02);
    assert!(g.delta > 0.6 && g.delta < 0.66 && g.vega > 30.0);

    let iv = implied_volatility_bsm(g.price, 100.0, 100.0, 1.0, 0.05, 0.0, true).unwrap();
    assert!((iv - 0.20).abs() < 1e-4);

    let bond = analyze_fixed_coupon_bond(0.06, 0.05, 5.0, 2, 100.0).unwrap();
    assert!(bond.dirty_price > 104.0 && bond.macaulay_duration > 4.0 && bond.convexity > 18.0);
    let ytm = solve_bond_ytm(bond.dirty_price, 0.06, 5.0, 2, 100.0).unwrap();
    assert!((ytm - 0.05).abs() < 1e-6);

    let curve =
        ZeroYieldCurve::from_zero_rates(vec![(1.0, 0.03), (5.0, 0.045), (10.0, 0.05)]).unwrap();
    let r3 = curve.zero_rate(3.0);
    assert!(r3 > 0.035 && r3 < 0.042);
    assert!(curve.discount_factor(5.0) < 0.85);
}

#[test]
fn bond_pricing_yield_duration_and_coupons() {
    let conv = BondConvention {
        freq_raw: 2.0,
        basis_raw: 0.0,
        date_1904: false,
    };
    let sett = 39493.0;
    let mat = 43054.0;
    let pr = fn_price(sett, mat, 0.0575, 0.065, 100.0, conv).unwrap();
    assert!((pr - 94.6344).abs() < 0.05);
    let yld = fn_yield(sett, mat, 0.0575, pr, 100.0, conv).unwrap();
    assert!((yld - 0.065).abs() < 1e-5);

    let dur = fn_duration_mduration(sett, mat, 0.0575, 0.065, conv, false).unwrap();
    let mdur = fn_duration_mduration(sett, mat, 0.0575, 0.065, conv, true).unwrap();
    assert!(dur > mdur && mdur > 6.5);

    assert!(fn_coupnum(sett, mat, 2.0, 0.0, false).unwrap() >= 20.0);
    assert!(fn_coupdays(sett, mat, 2.0, 0.0, false).unwrap() > 170.0);
    assert!(fn_coupdaybs(sett, mat, 2.0, 0.0, false).unwrap() >= 0.0);
    assert!(fn_coupdaysnc(sett, mat, 2.0, 0.0, false).unwrap() > 0.0);
    assert!(fn_couppcd(sett, mat, 2.0, 0.0, false).unwrap() < sett);
    assert!(fn_coupncd(sett, mat, 2.0, 0.0, false).unwrap() > sett);
}

#[test]
fn bond_accrint_oddf_oddl_tbill_and_french_depreciation() {
    let conv = BondConvention {
        freq_raw: 2.0,
        basis_raw: 0.0,
        date_1904: false,
    };
    let ai = fn_accrint(39508.0, 39691.0, 39569.0, 0.1, 1000.0, conv, true).unwrap();
    assert!(ai > 15.0 && ai < 18.0);
    let aim = fn_accrintm(39539.0, 39614.0, 0.1, 1000.0, 3.0, false).unwrap();
    assert!(aim > 19.0 && aim < 22.0);

    let oddf_sched = OddFirstSchedule {
        sett: 39763.0,
        mat: 44256.0,
        iss: 39736.0,
        fc: 39873.0,
    };
    let conv1 = BondConvention {
        freq_raw: 2.0,
        basis_raw: 1.0,
        date_1904: false,
    };
    let ofp = fn_oddfprice(oddf_sched, 0.0785, 0.0625, 100.0, conv1).unwrap();
    assert!(ofp > 110.0 && ofp < 120.0);
    let ofy = fn_oddfyield(oddf_sched, 0.0785, ofp, 100.0, conv1).unwrap();
    assert!((ofy - 0.0625).abs() < 1e-4);

    let olp = fn_oddlprice(39485.0, 39614.0, 39370.0, 0.0375, 0.0405, 100.0, conv).unwrap();
    assert!(olp > 99.0 && olp < 100.5);
    let oly = fn_oddlyield(39485.0, 39614.0, 39370.0, 0.0375, olp, 100.0, conv).unwrap();
    assert!((oly - 0.0405).abs() < 1e-4);

    let tbp = fn_tbillprice(39538.0, 39600.0, 0.09).unwrap();
    assert!((tbp - 98.45).abs() < 0.1);
    assert!(fn_tbillyield(39538.0, 39600.0, tbp).unwrap() > 0.08);
    assert!(fn_tbilleq(39538.0, 39600.0, 0.09).unwrap() > 0.09);

    let pdisc = fn_pricedisc(39493.0, 39508.0, 0.0525, 100.0, 2.0, false).unwrap();
    assert!(pdisc > 99.5 && pdisc < 100.0);
    assert!(fn_yielddisc(39493.0, 39508.0, pdisc, 100.0, 2.0, false).unwrap() > 0.05);
    let pmat = fn_pricemat(39493.0, 39552.0, 39401.0, 0.061, 0.061, 0.0, false).unwrap();
    assert!(pmat > 99.0 && pmat < 101.0);
    assert!(
        (fn_yieldmat(39493.0, 39552.0, 39401.0, 0.061, pmat, 0.0, false).unwrap() - 0.061).abs()
            < 1e-4
    );
    assert!(fn_received(39493.0, 39583.0, 1_000_000.0, 0.0575, 2.0, false).unwrap() > 1_010_000.0);

    let amor = FrenchAmorParams {
        cost: 2400.0,
        purchased: 39679.0,
        first_period: 39813.0,
        salvage: 300.0,
        period_raw: 1.0,
        rate: 0.15,
        basis_raw: 1.0,
        date_1904: false,
    };
    assert!((fn_amorlinc(amor).unwrap() - 360.0).abs() < 1.0);
    assert!(fn_amordegrc(amor).unwrap() > 500.0);
}

#[test]
fn statistical_engine_special_functions_and_correlations() {
    assert!((erf_accurate(1.0) - 0.84270079).abs() < 1e-6);
    assert!((normal_cdf(1.959964) - 0.975).abs() < 1e-5);
    assert!((ln_gamma(5.0) - 24.0_f64.ln()).abs() < 1e-9);
    assert!((regularized_beta_i(0.5, 2.0, 2.0) - 0.5).abs() < 1e-6);
    assert!((regularized_gamma_p(1.0, 1.0) - (1.0 - (-1.0_f64).exp())).abs() < 1e-6);

    let xs = [1.0, 2.0, 3.0, 4.0, 5.0];
    let ys = [2.0, 4.0, 6.0, 8.0, 10.0];
    assert!((pearson_r(&xs, &ys).unwrap() - 1.0).abs() < 1e-12);
    assert!((spearman_rho(&xs, &ys).unwrap() - 1.0).abs() < 1e-12);
    assert!((kendall_tau_b(&xs, &ys).unwrap() - 1.0).abs() < 1e-12);
    assert_eq!(
        average_ranks(&[10.0, 20.0, 20.0, 30.0]),
        vec![1.0, 2.5, 2.5, 4.0]
    );
}

#[test]
fn statistical_engine_mann_whitney_ridge_and_nelder_mead() {
    let mw = mann_whitney_u_test(&[1.0, 2.0, 3.0, 4.0], &[10.0, 11.0, 12.0, 13.0]).unwrap();
    assert!(mw.p_value_two_tailed < 0.05);

    let xs = [1.0, 2.0, 3.0, 4.0, 5.0];
    let ys = [2.0, 4.0, 6.0, 8.0, 10.0];
    let mut design = Matrix2D::zeros(5, 1);
    for (i, &x) in xs.iter().enumerate() {
        design.set(i, 0, x);
    }
    let fit = fit_weighted_ridge_regression(&design, &ys, None, 0.0, true).unwrap();
    assert!(fit.r_squared > 0.9999);
    assert!((fit.coefficients[1] - 2.0).abs() < 1e-6);

    let (best, val) = nelder_mead_minimize(&[0.0, 0.0], 1.0, 400, 1e-10, |p| {
        (p[0] - 3.0).powi(2) + (p[1] + 2.0).powi(2)
    });
    assert!(val < 1e-8 && (best[0] - 3.0).abs() < 1e-3 && (best[1] + 2.0).abs() < 1e-3);
}

#[test]
fn matrix_determinant_inverse_and_jacobi_svd() {
    let grid = ArrayGrid::new(
        2,
        2,
        vec![
            CellValue::Number(4.0),
            CellValue::Number(7.0),
            CellValue::Number(2.0),
            CellValue::Number(6.0),
        ],
    )
    .unwrap();
    assert!((fn_mdeterm(&grid).unwrap() - 10.0).abs() < 1e-12);
    let inv = fn_minverse(&grid).unwrap();
    assert_num_close(inv.get(0, 0).clone(), 0.6, 1e-12);
    assert_num_close(inv.get(0, 1).clone(), -0.7, 1e-12);

    let mut m = Matrix2D::zeros(3, 2);
    m.set(0, 0, 3.0);
    m.set(1, 1, 4.0);
    let svd = m.svd_jacobi(20).unwrap();
    assert!((svd.singular_values[0] - 4.0).abs() < 1e-6);
    assert!((svd.singular_values[1] - 3.0).abs() < 1e-6);
    assert_eq!(svd.rank(1e-9), 2);
}

#[test]
fn wraprows_groupby_and_pivotby_array_ops() {
    let wrapped = fn_wraprows_wrapcols(
        &ArrayGrid::new(1, 5, (1..=5).map(|i| CellValue::Number(i as f64)).collect()).unwrap(),
        2.0,
        CellValue::Number(0.0),
        false,
    )
    .unwrap();
    assert_eq!((wrapped.rows, wrapped.cols), (3, 2));
    assert_num_close(wrapped.get(2, 1).clone(), 0.0, 1e-12);

    let keys = ArrayGrid::new(
        4,
        1,
        vec![
            CellValue::Text("East".into()),
            CellValue::Text("West".into()),
            CellValue::Text("East".into()),
            CellValue::Text("West".into()),
        ],
    )
    .unwrap();
    let cols = ArrayGrid::new(
        4,
        1,
        vec![
            CellValue::Text("Q1".into()),
            CellValue::Text("Q1".into()),
            CellValue::Text("Q2".into()),
            CellValue::Text("Q2".into()),
        ],
    )
    .unwrap();
    let vals = ArrayGrid::new(
        4,
        1,
        vec![
            CellValue::Number(10.0),
            CellValue::Number(20.0),
            CellValue::Number(30.0),
            CellValue::Number(40.0),
        ],
    )
    .unwrap();
    let gb = eval_groupby_array(&keys, &vals, GroupAggOp::Sum, false).unwrap();
    assert_eq!(gb.rows, 2);
    let pb = eval_pivotby_array(&keys, &cols, &vals, GroupAggOp::Sum, false).unwrap();
    assert!(pb.rows >= 2 && pb.cols >= 2);
}

#[test]
fn xlookup_xmatch_let_lambda_and_reduce_evaluation() {
    let mut wb = MiniWb::new("Dyn");
    wb.set_val(0, "A1", CellValue::Text("SKU1".into()));
    wb.set_val(0, "A2", CellValue::Text("SKU2".into()));
    wb.set_val(0, "A3", CellValue::Text("SKU3".into()));
    wb.set_val(0, "B1", CellValue::Number(100.0));
    wb.set_val(0, "B2", CellValue::Number(250.0));
    wb.set_val(0, "B3", CellValue::Number(180.0));

    assert_num_close(wb.eval("=XLOOKUP(\"SKU2\",A1:A3,B1:B3,0)"), 250.0, 1e-12);
    assert_num_close(wb.eval("=XMATCH(\"SKU3\",A1:A3,0)"), 3.0, 1e-12);
    assert_num_close(wb.eval("=LET(x,10,y,x*3,x+y)"), 40.0, 1e-12);
    assert_num_close(wb.eval("=LAMBDA(a,b,a*a+b)(3,4)"), 13.0, 1e-12);
    assert_num_close(
        wb.eval("=REDUCE(0,B1:B3,LAMBDA(acc,v,acc+v))"),
        530.0,
        1e-12,
    );
}

#[test]
fn dynamic_array_sequence_filter_sort_take_drop_vstack() {
    let mut wb = MiniWb::new("Arr");
    wb.set_val(0, "A1", CellValue::Text("SKU1".into()));
    wb.set_val(0, "A2", CellValue::Text("SKU2".into()));
    wb.set_val(0, "A3", CellValue::Text("SKU3".into()));
    wb.set_val(0, "B1", CellValue::Number(100.0));
    wb.set_val(0, "B2", CellValue::Number(250.0));
    wb.set_val(0, "B3", CellValue::Number(180.0));

    let seq = wb.eval_array("=SEQUENCE(3,2,10,5)");
    assert_eq!((seq.rows, seq.cols), (3, 2));
    assert_num_close(seq.get(2, 1).clone(), 35.0, 1e-12);

    let filt = wb.eval_array("=FILTER(A1:A3,B1:B3>=180)");
    assert_eq!(filt.rows, 2);
    let sorted = wb.eval_array("=SORT(B1:B3,1,-1)");
    assert_num_close(sorted.get(0, 0).clone(), 250.0, 1e-12);
    let taken = wb.eval_array("=TAKE(B1:B3,2)");
    assert_eq!(taken.rows, 2);
    let dropped = wb.eval_array("=DROP(B1:B3,1)");
    assert_eq!(dropped.rows, 2);
    let stacked = wb.eval_array("=VSTACK(B1:B2,B3)");
    assert_eq!(stacked.rows, 3);
}

#[test]
fn regex_and_modern_text_functions() {
    let mut wb = MiniWb::new("Txt");
    wb.set_val(0, "A1", CellValue::Text("SKU1".into()));
    wb.set_val(0, "A2", CellValue::Text("SKU2".into()));
    wb.set_val(0, "A3", CellValue::Text("SKU3".into()));

    assert_eq!(
        wb.eval("=REGEXTEST(\"Order-2026\",\"^Order-[0-9]{4}$\")"),
        CellValue::Bool(true)
    );
    assert_eq!(
        wb.eval("=REGEXEXTRACT(\"SKU-9421-X\",\"[0-9]+\")"),
        CellValue::Text("9421".into())
    );
    assert_eq!(
        wb.eval("=REGEXREPLACE(\"a-1-b-2\",\"[0-9]\",\"#\")"),
        CellValue::Text("a-#-b-#".into())
    );
    assert_eq!(
        wb.eval("=TEXTBEFORE(\"alpha-beta-gamma\",\"-\")"),
        CellValue::Text("alpha".into())
    );
    assert_eq!(
        wb.eval("=TEXTAFTER(\"alpha-beta-gamma\",\"-\")"),
        CellValue::Text("beta-gamma".into())
    );
    assert_eq!(
        wb.eval("=TEXTJOIN(\",\",TRUE,A1:A3)"),
        CellValue::Text("SKU1,SKU2,SKU3".into())
    );
}

#[test]
fn engineering_base_conversion_convert_erf_and_bessel() {
    let wb = MiniWb::new("Eng");
    assert_eq!(wb.eval("=DEC2HEX(255)"), CellValue::Text("FF".into()));
    assert_eq!(wb.eval("=HEX2DEC(\"1A\")"), CellValue::Number(26.0));
    assert_eq!(wb.eval("=DEC2BIN(13)"), CellValue::Text("1101".into()));
    assert_num_close(wb.eval("=CONVERT(1,\"m\",\"cm\")"), 100.0, 1e-9);
    assert_num_close(wb.eval("=ERF(1)"), 0.84270079, 1e-5);
    assert_num_close(wb.eval("=BESSELJ(0,0)"), 1.0, 1e-6);
}

#[test]
fn subtotal_respects_filter_hidden_rows() {
    let mut wb = MiniWb::new("Sub");
    wb.set_val(0, "B1", CellValue::Number(100.0));
    wb.set_val(0, "B2", CellValue::Number(250.0));
    wb.set_val(0, "B3", CellValue::Number(180.0));
    wb.sheets[0].set_row_filter_hidden(2, true);

    let sum_visible = eval_subtotal_or_aggregate(
        109,
        SubtotalOptions {
            ignore_nested: true,
            ignore_hidden: true,
            ignore_filter_hidden: true,
            ignore_errors: false,
        },
        &[(&wb.sheets[0], CellRect::from_a1_range("B1:B3").unwrap())],
        &[],
        None,
    );
    assert_num_close(sum_visible, 280.0, 1e-12);
}

#[test]
fn cross_sheet_3d_sum_and_excel_probability_distributions() {
    let mut wb = MiniWb::new("Q1");
    let q2 = wb.add_sheet("Q2");
    let q3 = wb.add_sheet("Q3");
    wb.set_val(0, "A1", CellValue::Number(10.0));
    wb.set_val(q2.0 as usize, "A1", CellValue::Number(25.0));
    wb.set_val(q3.0 as usize, "A1", CellValue::Number(40.0));
    assert_num_close(wb.eval("=SUM(Q1:Q3!A1)"), 75.0, 1e-12);

    assert_num_close(wb.eval("=NORM.S.DIST(0,TRUE)"), 0.5, 1e-9);
    assert_num_close(wb.eval("=NORM.S.INV(0.5)"), 0.0, 1e-9);
    assert_num_close(wb.eval("=BINOM.DIST(3,10,0.5,FALSE)"), 0.1171875, 1e-6);
    assert_num_close(wb.eval("=POISSON.DIST(2,3,FALSE)"), 0.2240418, 1e-5);
    assert_num_close(wb.eval("=CHISQ.DIST(0,4,TRUE)"), 0.0, 1e-9);
    assert_num_close(wb.eval("=T.DIST.2T(2.22813885,10)"), 0.05, 1e-4);
    assert_num_close(wb.eval("=F.DIST(1,5,5,TRUE)"), 0.5, 1e-6);
    assert_num_close(
        wb.eval("=GAMMA.DIST(2,2,1,FALSE)"),
        2.0 * (-2.0_f64).exp(),
        1e-6,
    );
    assert_num_close(
        wb.eval("=WEIBULL.DIST(1,1,1,TRUE)"),
        1.0 - (-1.0_f64).exp(),
        1e-6,
    );
    assert_num_close(wb.eval("=BETA.DIST(0.5,2,2,TRUE)"), 0.5, 1e-6);
}

#[test]
fn symbolic_differentiation_simplification_and_interval_bounds() {
    let expr = parse_formula("=A1^3+2*A1").unwrap();
    let var = CellRefKey::local(1, 1).unwrap();
    let d1 = simplify_expr(&differentiate_expr(&expr, &var).unwrap());
    let mut env = BTreeMap::new();
    env.insert(var.clone(), 4.0);
    // d/dx(x^3 + 2x) at x=4 is 3*16 + 2 = 50
    let slope = eval_numeric_expr(&d1, &env).unwrap();
    assert!((slope - 50.0).abs() < 1e-9);

    let mut iv_env = BTreeMap::new();
    iv_env.insert(var, IntervalF64::new(1.0, 3.0).unwrap());
    let report = evaluate_expr_interval(&expr, &iv_env);
    assert!(report.bounds.lo <= 3.0 + 1e-9 && report.bounds.hi >= 33.0 - 1e-9);
}

#[test]
fn timeseries_fft_roundtrip_acf_and_hodrick_prescott_filter() {
    let sig: Vec<Complex64> = (0..16)
        .map(|k| Complex64::new((k as f64 * 0.5).sin(), 0.0))
        .collect();
    let spec = fft(&sig);
    let rec = ifft(&spec);
    for (a, b) in sig.iter().zip(rec.iter()) {
        assert!((a.re - b.re).abs() < 1e-9 && (a.im - b.im).abs() < 1e-9);
    }

    let series: Vec<f64> = (0..40)
        .map(|t| 100.0 + 2.0 * (t as f64) + (t as f64 * 0.6).sin() * 3.0)
        .collect();
    let ac = acf(&series, 5).unwrap();
    assert_eq!(ac.acf.len(), 6);
    assert!((ac.acf[0] - 1.0).abs() < 1e-9);

    let hp = hodrick_prescott_filter(&series, 1600.0).unwrap();
    assert_eq!(hp.trend.len(), series.len());
    assert_eq!(hp.cycle.len(), series.len());
    for (i, &s) in series.iter().enumerate() {
        assert!((hp.trend[i] + hp.cycle[i] - s).abs() < 1e-8);
    }
}

#[test]
fn datetime_and_business_day_excel_functions() {
    let wb = MiniWb::new("DT");
    assert_num_close(wb.eval("=DATE(2026,7,4)"), 46207.0, 1e-9);
    assert_num_close(wb.eval("=YEAR(DATE(2026,7,4))"), 2026.0, 1e-9);
    assert_num_close(wb.eval("=MONTH(DATE(2026,7,4))"), 7.0, 1e-9);
    assert_num_close(wb.eval("=DAY(DATE(2026,7,4))"), 4.0, 1e-9);
    assert_num_close(
        wb.eval("=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9))"),
        5.0,
        1e-9,
    );
    assert_num_close(wb.eval("=EOMONTH(DATE(2026,2,10),0)"), 46081.0, 1e-9);
}

#[test]
fn sumifs_countifs_averageifs_and_wildcards() {
    let mut wb = MiniWb::new("Ifs");
    wb.set_val(0, "A1", CellValue::Text("Apple".into()));
    wb.set_val(0, "A2", CellValue::Text("Apricot".into()));
    wb.set_val(0, "A3", CellValue::Text("Banana".into()));
    wb.set_val(0, "B1", CellValue::Number(10.0));
    wb.set_val(0, "B2", CellValue::Number(20.0));
    wb.set_val(0, "B3", CellValue::Number(30.0));

    assert_num_close(wb.eval("=SUMIFS(B1:B3,A1:A3,\"Ap*\")"), 30.0, 1e-12);
    assert_num_close(
        wb.eval("=COUNTIFS(A1:A3,\"Ap*\",B1:B3,\">10\")"),
        1.0,
        1e-12,
    );
    assert_num_close(wb.eval("=AVERAGEIFS(B1:B3,A1:A3,\"Ap*\")"), 15.0, 1e-12);
}

#[test]
fn financial_tvm_npv_irr_pmt_fv_pv() {
    let wb = MiniWb::new("TVM");
    assert_num_close(wb.eval("=PMT(0.05/12,12,1000)"), -85.60748, 1e-4);
    assert_num_close(wb.eval("=FV(0.05,10,0,-1000)"), 1628.8946, 1e-3);
    assert_num_close(wb.eval("=PV(0.05,10,0,1628.8946)"), -1000.0, 1e-2);
    assert_num_close(wb.eval("=NPV(0.1,100,200,300)"), 481.5928, 1e-3);
}

#[test]
fn logical_iferror_ifna_ifs_switch_and_xor() {
    let wb = MiniWb::new("Log");
    assert_num_close(wb.eval("=IFERROR(1/0,42)"), 42.0, 1e-12);
    assert_num_close(wb.eval("=IFNA(NA(),99)"), 99.0, 1e-12);
    assert_eq!(
        wb.eval("=IFS(1>2,\"A\",2>1,\"B\",TRUE,\"C\")"),
        CellValue::Text("B".into())
    );
    assert_eq!(
        wb.eval("=SWITCH(2,1,\"one\",2,\"two\",\"other\")"),
        CellValue::Text("two".into())
    );
    assert_eq!(wb.eval("=XOR(TRUE,FALSE,FALSE)"), CellValue::Bool(true));
    assert_eq!(wb.eval("=XOR(TRUE,TRUE)"), CellValue::Bool(false));
}

#[test]
fn lookup_vlookup_hlookup_index_match_and_choose() {
    let mut wb = MiniWb::new("Lkp");
    wb.set_val(0, "A1", CellValue::Text("A".into()));
    wb.set_val(0, "B1", CellValue::Number(10.0));
    wb.set_val(0, "A2", CellValue::Text("B".into()));
    wb.set_val(0, "B2", CellValue::Number(20.0));
    wb.set_val(0, "A3", CellValue::Text("C".into()));
    wb.set_val(0, "B3", CellValue::Number(30.0));

    assert_num_close(wb.eval("=VLOOKUP(\"B\",A1:B3,2,FALSE)"), 20.0, 1e-12);
    assert_num_close(wb.eval("=INDEX(B1:B3,MATCH(\"C\",A1:A3,0))"), 30.0, 1e-12);
    assert_eq!(
        wb.eval("=CHOOSE(2,\"first\",\"second\",\"third\")"),
        CellValue::Text("second".into())
    );
}

#[test]
fn math_rounding_ceil_floor_mround_and_sumproduct() {
    let mut wb = MiniWb::new("Math");
    wb.set_val(0, "A1", CellValue::Number(2.0));
    wb.set_val(0, "A2", CellValue::Number(3.0));
    wb.set_val(0, "B1", CellValue::Number(10.0));
    wb.set_val(0, "B2", CellValue::Number(20.0));

    assert_num_close(wb.eval("=ROUND(2.71828,2)"), 2.72, 1e-12);
    assert_num_close(wb.eval("=ROUNDUP(3.11,1)"), 3.2, 1e-12);
    assert_num_close(wb.eval("=ROUNDDOWN(3.19,1)"), 3.1, 1e-12);
    assert_num_close(wb.eval("=MROUND(10,3)"), 9.0, 1e-12);
    assert_num_close(wb.eval("=CEILING(4.2,0.5)"), 4.5, 1e-12);
    assert_num_close(wb.eval("=FLOOR(4.8,0.5)"), 4.5, 1e-12);
    assert_num_close(wb.eval("=SUMPRODUCT(A1:A2,B1:B2)"), 80.0, 1e-12);
}

#[test]
fn trig_hyperbolic_and_logarithmic_functions() {
    let wb = MiniWb::new("Trig");
    assert_num_close(wb.eval("=SIN(PI()/2)"), 1.0, 1e-12);
    assert_num_close(wb.eval("=COS(0)"), 1.0, 1e-12);
    assert_num_close(wb.eval("=ATAN2(1,1)"), std::f64::consts::FRAC_PI_4, 1e-12);
    assert_num_close(wb.eval("=LN(EXP(3))"), 3.0, 1e-12);
    assert_num_close(wb.eval("=LOG10(1000)"), 3.0, 1e-12);
    assert_num_close(wb.eval("=LOG(64,2)"), 6.0, 1e-12);
}

#[test]
fn text_manipulation_left_mid_right_substitute_trim_proper() {
    let wb = MiniWb::new("Text");
    assert_eq!(
        wb.eval("=LEFT(\"Spreadsheet\",6)"),
        CellValue::Text("Spread".into())
    );
    assert_eq!(
        wb.eval("=RIGHT(\"Spreadsheet\",5)"),
        CellValue::Text("sheet".into())
    );
    assert_eq!(
        wb.eval("=MID(\"Spreadsheet\",7,5)"),
        CellValue::Text("sheet".into())
    );
    assert_eq!(
        wb.eval("=SUBSTITUTE(\"a-b-c\",\"-\",\":\")"),
        CellValue::Text("a:b:c".into())
    );
    assert_eq!(
        wb.eval("=TRIM(\"  hello   world  \")"),
        CellValue::Text("hello world".into())
    );
    assert_eq!(
        wb.eval("=PROPER(\"hello world\")"),
        CellValue::Text("Hello World".into())
    );
    assert_num_close(wb.eval("=FIND(\"sheet\",\"Spreadsheet\")"), 7.0, 1e-12);
}

#[test]
fn info_functions_isnumber_istext_iserror_isblank_type_and_n() {
    let wb = MiniWb::new("Info");
    assert_eq!(wb.eval("=ISNUMBER(42)"), CellValue::Bool(true));
    assert_eq!(wb.eval("=ISTEXT(\"abc\")"), CellValue::Bool(true));
    assert_eq!(wb.eval("=ISERROR(1/0)"), CellValue::Bool(true));
    assert_eq!(wb.eval("=ISBLANK(Z99)"), CellValue::Bool(true));
    assert_num_close(wb.eval("=TYPE(123)"), 1.0, 1e-12);
    assert_num_close(wb.eval("=TYPE(\"hi\")"), 2.0, 1e-12);
    assert_num_close(wb.eval("=N(TRUE)"), 1.0, 1e-12);
}

#[test]
fn complex_number_engineering_arithmetic() {
    let wb = MiniWb::new("Cplx");
    assert_eq!(wb.eval("=COMPLEX(3,4)"), CellValue::Text("3+4i".into()));
    assert_num_close(wb.eval("=IMABS(\"3+4i\")"), 5.0, 1e-12);
    assert_eq!(
        wb.eval("=IMSUM(\"1+2i\",\"3+4i\")"),
        CellValue::Text("4+6i".into())
    );
    assert_num_close(wb.eval("=IMREAL(\"3+4i\")"), 3.0, 1e-12);
    assert_num_close(wb.eval("=IMAGINARY(\"3+4i\")"), 4.0, 1e-12);
}

#[test]
fn descriptive_stats_median_percentile_quartile_rank_and_geomean() {
    let mut wb = MiniWb::new("Stats");
    for (r, v) in [10.0, 20.0, 30.0, 40.0, 50.0].iter().enumerate() {
        wb.set_val(0, &format!("A{}", r + 1), CellValue::Number(*v));
    }
    assert_num_close(wb.eval("=MEDIAN(A1:A5)"), 30.0, 1e-12);
    assert_num_close(wb.eval("=PERCENTILE.INC(A1:A5,0.5)"), 30.0, 1e-12);
    assert_num_close(wb.eval("=QUARTILE.INC(A1:A5,1)"), 20.0, 1e-12);
    assert_num_close(wb.eval("=RANK.EQ(40,A1:A5)"), 2.0, 1e-12);
    assert_num_close(wb.eval("=GEOMEAN(4,16)"), 8.0, 1e-12);
}

#[test]
fn database_functions_dsum_daverage_dcount_dmax_dmin() {
    let mut wb = MiniWb::new("DB");
    wb.set_val(0, "A1", CellValue::Text("Dept".into()));
    wb.set_val(0, "B1", CellValue::Text("Salary".into()));
    wb.set_val(0, "A2", CellValue::Text("Eng".into()));
    wb.set_val(0, "B2", CellValue::Number(100.0));
    wb.set_val(0, "A3", CellValue::Text("Eng".into()));
    wb.set_val(0, "B3", CellValue::Number(140.0));
    wb.set_val(0, "A4", CellValue::Text("Sales".into()));
    wb.set_val(0, "B4", CellValue::Number(90.0));
    // Criteria block D1:D2
    wb.set_val(0, "D1", CellValue::Text("Dept".into()));
    wb.set_val(0, "D2", CellValue::Text("Eng".into()));

    assert_num_close(wb.eval("=DSUM(A1:B4,\"Salary\",D1:D2)"), 240.0, 1e-12);
    assert_num_close(wb.eval("=DAVERAGE(A1:B4,\"Salary\",D1:D2)"), 120.0, 1e-12);
    assert_num_close(wb.eval("=DCOUNT(A1:B4,\"Salary\",D1:D2)"), 2.0, 1e-12);
    assert_num_close(wb.eval("=DMAX(A1:B4,\"Salary\",D1:D2)"), 140.0, 1e-12);
    assert_num_close(wb.eval("=DMIN(A1:B4,\"Salary\",D1:D2)"), 100.0, 1e-12);
}

#[test]
fn hof_map_scan_makearray_byrow_and_bycol() {
    let mut wb = MiniWb::new("HOF");
    wb.set_val(0, "A1", CellValue::Number(1.0));
    wb.set_val(0, "B1", CellValue::Number(2.0));
    wb.set_val(0, "A2", CellValue::Number(3.0));
    wb.set_val(0, "B2", CellValue::Number(4.0));

    let mapped = wb.eval_array("=MAP(A1:B2,LAMBDA(x,x*10))");
    assert_num_close(mapped.get(1, 1).clone(), 40.0, 1e-12);

    let scanned = wb.eval_array("=SCAN(0,A1:B2,LAMBDA(a,v,a+v))");
    assert_num_close(scanned.get(1, 1).clone(), 10.0, 1e-12);

    let made = wb.eval_array("=MAKEARRAY(2,3,LAMBDA(r,c,r*10+c))");
    assert_eq!((made.rows, made.cols), (2, 3));
    assert_num_close(made.get(1, 2).clone(), 23.0, 1e-12);

    let byr = wb.eval_array("=BYROW(A1:B2,LAMBDA(r,SUM(r)))");
    assert_num_close(byr.get(0, 0).clone(), 3.0, 1e-12);
    assert_num_close(byr.get(1, 0).clone(), 7.0, 1e-12);

    let byc = wb.eval_array("=BYCOL(A1:B2,LAMBDA(c,SUM(c)))");
    assert_num_close(byc.get(0, 0).clone(), 4.0, 1e-12);
    assert_num_close(byc.get(0, 1).clone(), 6.0, 1e-12);
}

#[test]
fn date_edate_workday_datedif_and_weeknum() {
    let wb = MiniWb::new("Dates2");
    assert_num_close(wb.eval("=EDATE(DATE(2026,1,15),2)"), 46096.0, 1e-9);
    assert_num_close(wb.eval("=WORKDAY(DATE(2026,1,2),1)"), 46027.0, 1e-9);
    assert_num_close(
        wb.eval("=DATEDIF(DATE(2020,1,1),DATE(2026,1,1),\"Y\")"),
        6.0,
        1e-9,
    );
    assert_num_close(wb.eval("=WEEKNUM(DATE(2026,1,1))"), 1.0, 1e-9);
}

#[test]
fn combinatorics_fact_combin_permut_gcd_lcm() {
    let wb = MiniWb::new("Comb");
    assert_num_close(wb.eval("=FACT(5)"), 120.0, 1e-12);
    assert_num_close(wb.eval("=COMBIN(10,3)"), 120.0, 1e-12);
    assert_num_close(wb.eval("=PERMUT(5,2)"), 20.0, 1e-12);
    assert_num_close(wb.eval("=GCD(24,36)"), 12.0, 1e-12);
    assert_num_close(wb.eval("=LCM(12,18)"), 36.0, 1e-12);
}

#[test]
fn textsplit_tocol_torow_hstack_and_choosecols() {
    let mut wb = MiniWb::new("Shape");
    wb.set_val(0, "A1", CellValue::Number(1.0));
    wb.set_val(0, "B1", CellValue::Number(2.0));
    wb.set_val(0, "A2", CellValue::Number(3.0));
    wb.set_val(0, "B2", CellValue::Number(4.0));

    let split = wb.eval_array("=TEXTSPLIT(\"a,b,c\",\",\")");
    assert_eq!(split.cols, 3);
    assert_eq!(split.get(0, 1), &CellValue::Text("b".into()));

    let tc = wb.eval_array("=TOCOL(A1:B2)");
    assert_eq!((tc.rows, tc.cols), (4, 1));
    let tr = wb.eval_array("=TOROW(A1:B2)");
    assert_eq!((tr.rows, tr.cols), (1, 4));
    let hs = wb.eval_array("=HSTACK(A1:A2,B1:B2)");
    assert_eq!((hs.rows, hs.cols), (2, 2));
    let cc = wb.eval_array("=CHOOSECOLS(A1:B2,2)");
    assert_num_close(cc.get(1, 0).clone(), 4.0, 1e-12);
}

#[test]
fn bitops_bitand_bitor_bitxor_bitlshift_bitrshift() {
    let wb = MiniWb::new("Bits");
    assert_num_close(wb.eval("=BITAND(13,11)"), 9.0, 1e-12);
    assert_num_close(wb.eval("=BITOR(12,5)"), 13.0, 1e-12);
    assert_num_close(wb.eval("=BITXOR(12,5)"), 9.0, 1e-12);
    assert_num_close(wb.eval("=BITLSHIFT(3,2)"), 12.0, 1e-12);
    assert_num_close(wb.eval("=BITRSHIFT(12,2)"), 3.0, 1e-12);
}

#[test]
fn defined_name_and_structured_table_reference_evaluation() {
    let mut wb = MiniWb::new("Refs");
    wb.set_val(0, "A1", CellValue::Number(10.0));
    wb.set_val(0, "A2", CellValue::Number(25.0));
    wb.names.insert(
        "MYDATA".to_owned(),
        (SheetId(0), CellRect::from_a1_range("A1:A2").unwrap()),
    );
    wb.formulas.insert("TAXRATE".to_owned(), "=0.15".to_owned());

    assert_num_close(wb.eval("=SUM(MyData)*(1+TaxRate)"), 40.25, 1e-12);
}
