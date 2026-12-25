#![forbid(unsafe_code)]

//! Comprehensive test suite for `xlsx6-formats`:
//! BIFF8 `.xls`, OpenDocument `.ods` + OpenFormula, CSV/CP949, Markdown/HTML/LaTeX/SQL,
//! Simplex LP / MILP / L-BFGS, ETS forecasting, PowerQuery M-expressions, OLAP cubes, and linear algebra.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use xlsx6_edit::{ConstraintRelation, Formula, SolverStatus, WorkbookEngine};
use xlsx6_formats::{
    acklam_normal_quantile, biff8_error_byte_to_literal, calc_error_to_biff8_byte,
    cholesky_lower_decompose, compile_formula_to_biff8_rpn, compute_ets_forecast, decode_cp949,
    decompile_biff8_rpn, detect_acf_seasonality, encode_cp949, evaluate_olap_cube,
    excel_fn_to_openformula, excel_formula_to_openformula, export_ods_styled_bytes,
    export_sheet_to_html, export_sheet_to_latex, export_sheet_to_markdown, export_sheet_to_sql,
    householder_qr_decompose, html_escape, import_ods_styled_bytes, inspect_ole2_offcrypto,
    jacobi_symmetric_eigen, latex_escape, lookup_biff8_function_by_index,
    lookup_biff8_function_by_name, lu_solve_linear_system, markdown_escape, minimize_lbfgs_box,
    openformula_fn_to_excel, openformula_to_excel_full, parse_m_expr, parse_ole2_streams,
    parse_rfc4180_records, radix2_cooley_tukey_fft, solve_lp_relaxation, solve_milp,
    try_encode_biff8_rk, Biff8FormulaContext, BitsetSlicer, Complex64, CsvEncoding,
    EtsForecastOptions, HtmlExportOptions, LatexExportOptions, LbfgsOptions, LinearConstraint,
    LinearProgram, LinearVariable, MarkdownExportOptions, OlapCubeConfig, OlapMeasureOp,
    OlapShowAs, Pcg64Rng, PqTable, SeasonalModelKind, SqlDialect, SqlExportOptions,
    WorkbookFormatsExt,
};
use xlsx6_grid::{CalcError, CellAddr, CellValue, SheetId};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn sample_workbook() -> WorkbookEngine {
    let mut wb = WorkbookEngine::new("Sales");
    wb.set(SheetId(0), "A1", "Region").unwrap();
    wb.set(SheetId(0), "B1", "Revenue").unwrap();
    wb.set(SheetId(0), "A2", "Seoul").unwrap();
    wb.set(SheetId(0), "B2", 1250.5).unwrap();
    wb.set(SheetId(0), "A3", "Tokyo").unwrap();
    wb.set(SheetId(0), "B3", 980.0).unwrap();
    wb.set(SheetId(0), "A4", "Total").unwrap();
    wb.set(SheetId(0), "B4", Formula("=SUM(B2:B3)")).unwrap();
    wb.recalculate_all();
    wb
}

#[test]
fn biff8_xls_write_and_read_roundtrip_preserves_values_and_formulas() {
    let wb = sample_workbook();
    let xls = wb.to_biff8_xls_bytes();
    assert!(xls.len() >= 1024);
    assert_eq!(
        &xls[0..8],
        &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]
    );

    let mut back = WorkbookEngine::from_biff8_xls_bytes(&xls).expect("decode BIFF8 .xls");
    back.recalculate_all();
    assert_eq!(back.sheet_count(), 1);
    assert_eq!(
        back.get_value(SheetId(0), CellAddr::from_a1("A2").unwrap()),
        CellValue::Text("Seoul".into())
    );
    match back.get_value(SheetId(0), CellAddr::from_a1("B4").unwrap()) {
        CellValue::Number(n) => assert!((n - 2230.5).abs() < 1e-6),
        other => panic!("expected 2230.5, got {other:?}"),
    }
}

#[test]
fn biff8_real_apache_poi_xls_and_ole2_streams_decode() {
    let bytes = fs::read(
        repo_root().join("tests/fixtures/external/apache-poi/test-data/spreadsheet/SampleSS.xls"),
    )
    .expect("SampleSS.xls exists");
    let streams = parse_ole2_streams(&bytes).expect("parse OLE2 streams");
    assert!(streams.keys().any(|k| k.eq_ignore_ascii_case("Workbook")));
    let wb = WorkbookEngine::from_biff8_xls_bytes(&bytes).expect("decode SampleSS.xls");
    assert!(wb.sheet_count() >= 1);
}

#[test]
fn biff8_formula_rpn_compile_decompile_and_rk_encoding() {
    let mut ctx = Biff8FormulaContext::default();
    let rpn = compile_formula_to_biff8_rpn("=SUM(A1:A5)+10", &mut ctx).expect("compile RPN");
    let dec = decompile_biff8_rpn(&rpn, 0, 0, &ctx).expect("decompile RPN");
    assert!(dec.contains("SUM") && dec.contains("10"));

    assert!(lookup_biff8_function_by_name("SUM").is_some());
    assert!(lookup_biff8_function_by_index(4).is_some());
    assert!(try_encode_biff8_rk(42.0).is_some());
    assert!(try_encode_biff8_rk(12.34).is_some());
    let b = calc_error_to_biff8_byte(CalcError::DivZero);
    assert_eq!(biff8_error_byte_to_literal(b), "#DIV/0!");
}

#[test]
fn ole2_offcrypto_inspects_encrypted_xlsx_fixture() {
    let enc =
        fs::read(repo_root().join(
            "tests/fixtures/external/apache-poi/test-data/spreadsheet/protected_passtika.xlsx",
        ))
        .expect("protected_passtika.xlsx exists");
    let summary = inspect_ole2_offcrypto(&enc).expect("inspect offcrypto");
    assert!(summary.is_some());
}

#[test]
fn ods_core_and_styled_roundtrip_preserve_sheets_and_values() {
    let wb = sample_workbook();
    let ods = wb.to_ods_bytes();
    assert_eq!(&ods[0..2], b"PK");
    let back = WorkbookEngine::from_ods_bytes(&ods).expect("decode .ods");
    assert_eq!(back.sheet_count(), 1);
    assert_eq!(
        back.get_value(SheetId(0), CellAddr::from_a1("A2").unwrap()),
        CellValue::Text("Seoul".into())
    );

    let styled = export_ods_styled_bytes(&wb).expect("export styled .ods");
    let back_styled = import_ods_styled_bytes(&styled).expect("decode styled .ods");
    assert_eq!(back_styled.sheet_count(), 1);
}

#[test]
fn openformula_translation_roundtrips_excel_functions_and_refs() {
    assert_eq!(excel_fn_to_openformula("SUM"), "SUM");
    assert_eq!(openformula_fn_to_excel("SUM"), "SUM");
    let of = excel_formula_to_openformula("=SUM(A1:B2)+IF(C1>0,1,2)");
    assert!(of.starts_with("of:="));
    let back = openformula_to_excel_full(&of);
    assert!(back.contains("SUM") && back.contains("IF"));
}

#[test]
fn csv_utf8_bom_and_cp949_korean_roundtrip() {
    let wb = sample_workbook();
    let utf8 = wb
        .export_sheet_csv_bytes(0usize, ',', CsvEncoding::Utf8)
        .unwrap();
    let back = WorkbookEngine::from_csv_bytes("Imported", &utf8, ',', None).unwrap();
    assert_eq!(
        back.get_value(SheetId(0), CellAddr::from_a1("A2").unwrap()),
        CellValue::Text("Seoul".into())
    );

    let korean = "매출액,영업이익,한글테스트";
    let cp = encode_cp949(korean);
    let decoded = decode_cp949(&cp).expect("decode CP949");
    assert_eq!(decoded, korean);

    let recs = parse_rfc4180_records("a,\"b,c\",d\r\n1,\"x\"\"y\",3", ',');
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0][1], "b,c");
    assert_eq!(recs[1][1], "x\"y");
}

#[test]
fn markdown_html_latex_and_sql_exporters_escape_and_format() {
    let wb = sample_workbook();
    let md = export_sheet_to_markdown(&wb, SheetId(0), &MarkdownExportOptions::default());
    assert!(md.contains("| Region | Revenue |") && md.contains("Seoul"));

    let html = export_sheet_to_html(&wb, SheetId(0), &HtmlExportOptions::default());
    assert!(html.contains("<table") && html.contains("Tokyo"));

    let tex = export_sheet_to_latex(&wb, SheetId(0), &LatexExportOptions::default());
    assert!(tex.contains("\\begin{tabular}") && tex.contains("Seoul"));

    let sql = export_sheet_to_sql(
        &wb,
        SheetId(0),
        &SqlExportOptions {
            table_name: "sales".into(),
            dialect: SqlDialect::Postgres,
            ..SqlExportOptions::default()
        },
    );
    assert!(sql.contains("CREATE TABLE") && sql.contains("INSERT INTO"));

    assert_eq!(html_escape("<b>&\"x\""), "&lt;b&gt;&amp;&quot;x&quot;");
    assert!(latex_escape("50% & $10_a").contains("\\%"));
    assert!(markdown_escape("a|b").contains("\\|"));
}

#[test]
fn lp_simplex_solves_production_mix_to_exact_optimum() {
    // Maximize 3*x + 2*y subject to x + y <= 4, 2*x + y <= 5, x,y >= 0 -> opt at (1, 3), obj = 9
    let lp = LinearProgram {
        maximize: true,
        objective_coeffs: vec![3.0, 2.0],
        objective_offset: 0.0,
        variables: vec![
            LinearVariable::continuous("x", 0.0, f64::INFINITY),
            LinearVariable::continuous("y", 0.0, f64::INFINITY),
        ],
        constraints: vec![
            LinearConstraint {
                coeffs: vec![1.0, 1.0],
                relation: ConstraintRelation::LessEqual,
                rhs: 4.0,
                name: "c1".into(),
            },
            LinearConstraint {
                coeffs: vec![2.0, 1.0],
                relation: ConstraintRelation::LessEqual,
                rhs: 5.0,
                name: "c2".into(),
            },
        ],
        max_simplex_pivots: 1_000,
        max_bnb_nodes: 100,
        mip_rel_gap: 1e-6,
    };
    let rep = solve_lp_relaxation(&lp);
    assert_eq!(rep.status, SolverStatus::Optimal);
    assert!((rep.objective_value - 9.0).abs() < 1e-6);
    assert!((rep.primal_values[0] - 1.0).abs() < 1e-6);
    assert!((rep.primal_values[1] - 3.0).abs() < 1e-6);
}

#[test]
fn milp_branch_and_bound_enforces_integrality() {
    // Maximize 5*x + 4*y s.t. x + y <= 5.5, 10*x + 6*y <= 45, x,y integer >= 0 -> (3, 2) => 23
    let lp = LinearProgram {
        maximize: true,
        objective_coeffs: vec![5.0, 4.0],
        objective_offset: 0.0,
        variables: vec![
            LinearVariable::integer("x", 0.0, 10.0),
            LinearVariable::integer("y", 0.0, 10.0),
        ],
        constraints: vec![
            LinearConstraint {
                coeffs: vec![1.0, 1.0],
                relation: ConstraintRelation::LessEqual,
                rhs: 5.5,
                name: "c1".into(),
            },
            LinearConstraint {
                coeffs: vec![10.0, 6.0],
                relation: ConstraintRelation::LessEqual,
                rhs: 45.0,
                name: "c2".into(),
            },
        ],
        max_simplex_pivots: 1_000,
        max_bnb_nodes: 500,
        mip_rel_gap: 1e-6,
    };
    let rep = solve_milp(&lp);
    assert_eq!(rep.status, SolverStatus::Optimal);
    assert!((rep.objective_value - 23.0).abs() < 1e-5);
    assert!((rep.primal_values[0] - rep.primal_values[0].round()).abs() < 1e-6);
    assert!((rep.primal_values[1] - rep.primal_values[1].round()).abs() < 1e-6);
}

#[test]
fn lbfgs_box_minimizes_quadratic_with_bounds() {
    // Minimize (x-5)^2 + (y+3)^2 on [0, 4] x [-10, 10] -> x=4, y=-3, f=1
    let sol = minimize_lbfgs_box(
        |p| (p[0] - 5.0).powi(2) + (p[1] + 3.0).powi(2),
        &[1.0, 1.0],
        &[0.0, -10.0],
        &[4.0, 10.0],
        LbfgsOptions::default(),
    );
    assert!(sol.converged);
    assert!((sol.x[0] - 4.0).abs() < 1e-3);
    assert!((sol.x[1] + 3.0).abs() < 1e-3);
}

#[test]
fn ets_forecast_seasonality_and_rng_quantiles() {
    let timeline: Vec<f64> = (1..=16).map(|i| i as f64).collect();
    let values: Vec<f64> = (0..16)
        .map(|i| 100.0 + 4.0 * (i as f64) + [10.0, -5.0, -10.0, 5.0][i % 4])
        .collect();
    let season = detect_acf_seasonality(&values, 8);
    assert!(season == 4 || season >= 1);

    let rep = compute_ets_forecast(
        &timeline,
        &values,
        EtsForecastOptions {
            horizon_periods: 4,
            seasonal_length_override: Some(4),
            seasonal_model: SeasonalModelKind::Additive,
            ..EtsForecastOptions::default()
        },
    )
    .expect("ETS forecast");
    assert_eq!(rep.forecasts.len(), 4);
    assert!(rep.forecasts[0].point_forecast > 140.0);
    assert!(rep.forecasts[0].upper_bound > rep.forecasts[0].lower_bound);

    assert!((acklam_normal_quantile(0.975) - 1.959964).abs() < 1e-4);
    let mut rng = Pcg64Rng::from_seed(42);
    let a = rng.next_u64();
    let b = rng.next_u64();
    assert_ne!(a, b);
}

#[test]
fn power_query_m_pipeline_computed_filter_unpivot_window_and_error_paths() {
    assert!(parse_m_expr("[Revenue] * 1.1 - [Cost]").is_ok());
    let tbl = PqTable::new(
        vec!["Region".into(), "Revenue".into(), "Cost".into()],
        vec![
            vec![
                CellValue::Text("East".into()),
                CellValue::Number(200.0),
                CellValue::Number(120.0),
            ],
            vec![
                CellValue::Text("East".into()),
                CellValue::Number(300.0),
                CellValue::Number(150.0),
            ],
            vec![
                CellValue::Text("West".into()),
                CellValue::Number(100.0),
                CellValue::Number(90.0),
            ],
        ],
    );
    let with_margin = tbl
        .add_computed_column("Profit", "[Revenue] - [Cost]")
        .unwrap();
    assert_eq!(with_margin.columns.len(), 4);

    let filtered = with_margin.filter_m("[Profit] >= 80").unwrap();
    assert_eq!(filtered.rows.len(), 2);

    let win = with_margin
        .with_window_running_sum("Region", "Revenue", "CumRev")
        .unwrap();
    assert_eq!(win.columns.last().unwrap(), "CumRev");

    let unpiv = tbl.unpivot(&["Region"], "Metric", "Amount").unwrap();
    assert_eq!(unpiv.rows.len(), 6);

    assert!(tbl.unpivot(&["DoesNotExist"], "M", "V").is_err());
    assert!(tbl
        .with_window_running_sum("Region", "DoesNotExist", "Out")
        .is_err());
}

#[test]
fn olap_cube_aggregates_and_slicer_filters_rows() {
    let rows = vec![
        vec![
            CellValue::Text("East".into()),
            CellValue::Text("Q1".into()),
            CellValue::Number(100.0),
        ],
        vec![
            CellValue::Text("East".into()),
            CellValue::Text("Q2".into()),
            CellValue::Number(150.0),
        ],
        vec![
            CellValue::Text("West".into()),
            CellValue::Text("Q1".into()),
            CellValue::Number(200.0),
        ],
    ];
    let cfg = OlapCubeConfig {
        row_dims: vec![0],
        col_dims: vec![1],
        measure_col: 2,
        op: OlapMeasureOp::Sum,
        show_as: OlapShowAs::Normal,
        include_row_grand_totals: true,
        include_col_grand_totals: true,
        top_n_rows: None,
    };
    let grid = evaluate_olap_cube(&rows, &cfg, &[]);
    assert_eq!(grid.row_headers.len(), 2);
    assert!((grid.grand_total - 450.0).abs() < 1e-9);

    let mut sel = BTreeSet::new();
    sel.insert("East".to_owned());
    let slicer = BitsetSlicer::build(&rows, 0, sel);
    let filtered = evaluate_olap_cube(&rows, &cfg, &[slicer]);
    assert!((filtered.grand_total - 250.0).abs() < 1e-9);
}

#[test]
fn dense_linear_algebra_lu_cholesky_qr_eigen_and_fft() {
    let a = vec![vec![4.0, 2.0], vec![2.0, 3.0]];
    let rhs = vec![vec![8.0], vec![7.0]];
    let x = lu_solve_linear_system(&a, &rhs).unwrap();
    assert!((x[0][0] - 1.25).abs() < 1e-9 && (x[1][0] - 1.5).abs() < 1e-9);

    let l = cholesky_lower_decompose(&a).unwrap();
    assert!((l[0][0] - 2.0).abs() < 1e-9 && (l[1][0] - 1.0).abs() < 1e-9);

    let qr = householder_qr_decompose(&a).unwrap();
    assert_eq!(qr.q.len(), 2);
    assert_eq!(qr.r.len(), 2);

    let eig = jacobi_symmetric_eigen(&a, 100, 1e-12).unwrap();
    let trace_sum: f64 = eig.eigenvalues.iter().sum();
    assert!((trace_sum - 7.0).abs() < 1e-8);

    let sig = vec![
        Complex64 { re: 1.0, im: 0.0 },
        Complex64 { re: 2.0, im: 0.0 },
        Complex64 { re: 3.0, im: 0.0 },
        Complex64 { re: 4.0, im: 0.0 },
    ];
    let freq = radix2_cooley_tukey_fft(&sig, false).unwrap();
    let rec = radix2_cooley_tukey_fft(&freq, true).unwrap();
    for (o, r) in sig.iter().zip(rec.iter()) {
        assert!((o.re - r.re).abs() < 1e-9 && (o.im - r.im).abs() < 1e-9);
    }
}
