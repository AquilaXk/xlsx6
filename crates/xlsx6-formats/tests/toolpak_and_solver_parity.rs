#![forbid(unsafe_code)]

use xlsx6_edit::{
    CellInput, ConstraintRelation, DataTableFormulaSpec, Formula, ScenarioCellEntry, ScenarioSpec,
    SolverConstraintSpec, SolverObjectiveKind, SolverStatus, SolverVariableSpec,
    SpreadsheetSolverModel, VariableDomain, WorkbookBuilder, WorkbookEngine,
};
use xlsx6_formats::{
    build_solver_reports, materialize_analysis_table, run_analysis_tool,
    solve_spreadsheet_evolutionary, solve_spreadsheet_grg_bnb, AnalysisCellValue, AnalysisToolKind,
    AnalysisToolRequest, EvolutionarySolverOptions, GrgBnbOptions, SamplingMode, ToolPakRandomDist,
};
use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId};

fn first_num(rows: &[Vec<AnalysisCellValue>], label: &str) -> f64 {
    for row in rows {
        if let Some(AnalysisCellValue::Text(s)) = row.first() {
            if s == label {
                if let Some(AnalysisCellValue::Number(v)) = row.get(1) {
                    return *v;
                }
            }
        }
    }
    panic!("numeric row '{label}' not found");
}

#[test]
fn all_19_analysis_toolpak_tools_and_fail_closed_caps() {
    let mut wb = WorkbookBuilder::new("Data")
        // Col A: [10, 12, 14, 16, 18, 20, 22, 24]
        // Col B: [11, 13, 19, 15, 21, 23, 27, 29]
        .cell("A1", 10.0)
        .expect("a1")
        .cell("B1", 11.0)
        .expect("b1")
        .cell("A2", 12.0)
        .expect("a2")
        .cell("B2", 13.0)
        .expect("b2")
        .cell("A3", 14.0)
        .expect("a3")
        .cell("B3", 19.0)
        .expect("b3")
        .cell("A4", 16.0)
        .expect("a4")
        .cell("B4", 15.0)
        .expect("b4")
        .cell("A5", 18.0)
        .expect("a5")
        .cell("B5", 21.0)
        .expect("b5")
        .cell("A6", 20.0)
        .expect("a6")
        .cell("B6", 23.0)
        .expect("b6")
        .cell("A7", 22.0)
        .expect("a7")
        .cell("B7", 27.0)
        .expect("b7")
        .cell("A8", 24.0)
        .expect("a8")
        .cell("B8", 29.0)
        .expect("b8")
        // Two-factor with replication (D1:F5): header row + 2 groups * 2 reps
        .cell("D1", "")
        .expect("d1")
        .cell("E1", "C1")
        .expect("e1")
        .cell("F1", "C2")
        .expect("f1")
        .cell("D2", "G1")
        .expect("d2")
        .cell("E2", 10.0)
        .expect("e2")
        .cell("F2", 20.0)
        .expect("f2")
        .cell("D3", "")
        .expect("d3")
        .cell("E3", 12.0)
        .expect("e3")
        .cell("F3", 22.0)
        .expect("f3")
        .cell("D4", "G2")
        .expect("d4")
        .cell("E4", 30.0)
        .expect("e4")
        .cell("F4", 40.0)
        .expect("f4")
        .cell("D5", "")
        .expect("d5")
        .cell("E5", 32.0)
        .expect("e5")
        .cell("F5", 42.0)
        .expect("f5")
        .build();
    let s0 = SheetId(0);
    let col_a = CellRect::from_a1_range("A1:A8").expect("col_a");
    let col_b = CellRect::from_a1_range("B1:B8").expect("col_b");
    let cols_ab = CellRect::from_a1_range("A1:B8").expect("cols_ab");
    let rep_rect = CellRect::from_a1_range("D1:F5").expect("rep_rect");

    // 1. Descriptive
    let desc = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::Descriptive, s0, cols_ab),
    )
    .expect("desc");
    assert!((first_num(&desc.rows, "Mean") - 17.0).abs() < 1e-12);
    assert!((first_num(&desc.rows, "Count") - 8.0).abs() < 1e-12);

    // 2. ANOVA Single
    let an1 = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::AnovaSingle, s0, cols_ab),
    )
    .expect("an1");
    assert!(first_num(&an1.rows, "Between Groups") > 0.0);

    // 3. ANOVA Two-Factor With Replication
    let mut req_r = AnalysisToolRequest::new(AnalysisToolKind::AnovaTwoReplication, s0, rep_rect);
    req_r.rows_per_sample = 2;
    let an2r = run_analysis_tool(&wb, &req_r).expect("an2r");
    assert!((first_num(&an2r.rows, "Sample") - 800.0).abs() < 1e-9);
    assert!((first_num(&an2r.rows, "Columns") - 200.0).abs() < 1e-9);
    assert!(first_num(&an2r.rows, "Interaction").abs() < 1e-9);

    // 4. ANOVA Two-Factor Without Replication
    let an2w = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::AnovaTwoWithoutReplication, s0, cols_ab),
    )
    .expect("an2w");
    assert!(first_num(&an2w.rows, "Rows") > 0.0);

    // 5 & 6. Correlation & Covariance
    let corr = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::Correlation, s0, cols_ab),
    )
    .expect("corr");
    assert_eq!(corr.rows.len(), 3);
    let cov = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::Covariance, s0, cols_ab),
    )
    .expect("cov");
    assert_eq!(cov.rows.len(), 3);

    // 7. Regression
    let mut req_reg = AnalysisToolRequest::new(AnalysisToolKind::Regression, s0, col_b);
    req_reg.input_range_2 = Some((s0, col_a));
    let reg = run_analysis_tool(&wb, &req_reg).expect("reg");
    assert!(first_num(&reg.rows, "R Square") > 0.85);

    // 8. Histogram
    let hist = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::Histogram, s0, col_a),
    )
    .expect("hist");
    assert!(hist.rows.len() >= 3);

    // 9. Moving Average & 10. Exponential Smoothing
    let ma = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::MovingAverage, s0, col_a),
    )
    .expect("ma");
    assert_eq!(ma.rows.len(), 9);
    let es = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::ExponentialSmoothing, s0, col_a),
    )
    .expect("es");
    assert_eq!(es.rows.len(), 9);

    // 11. Fourier (forward + inverse)
    let fft_fwd = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::Fourier, s0, col_a),
    )
    .expect("fft");
    assert_eq!(fft_fwd.rows.len(), 9);
    let mut req_inv = AnalysisToolRequest::new(AnalysisToolKind::Fourier, s0, col_a);
    req_inv.inverse_fft = true;
    let fft_inv = run_analysis_tool(&wb, &req_inv).expect("ifft");
    assert_eq!(fft_inv.rows.len(), 9);

    // 12. Random Number Generation (all 7 distributions, deterministic by seed)
    let dists = [
        ToolPakRandomDist::Uniform {
            low: 1.0,
            high: 5.0,
        },
        ToolPakRandomDist::Normal {
            mean: 10.0,
            std_dev: 2.0,
        },
        ToolPakRandomDist::Bernoulli { p: 0.4 },
        ToolPakRandomDist::Binomial { trials: 10, p: 0.5 },
        ToolPakRandomDist::Poisson { lambda: 3.5 },
        ToolPakRandomDist::Patterned {
            start: 1.0,
            end: 3.0,
            step: 1.0,
            repeat_num: 2,
            repeat_seq: 1,
        },
        ToolPakRandomDist::Discrete {
            values_and_probs: vec![(10.0, 0.3), (20.0, 0.7)],
        },
    ];
    for d in dists {
        let mut r1 = AnalysisToolRequest::new(AnalysisToolKind::RandomNumber, s0, col_a);
        r1.rand_variables = 2;
        r1.rand_points = 6;
        r1.rand_dist = d.clone();
        r1.seed = 42;
        let t1 = run_analysis_tool(&wb, &r1).expect("rng1");
        let t2 = run_analysis_tool(&wb, &r1).expect("rng2");
        assert_eq!(t1.rows, t2.rows, "RNG must be deterministic for same seed");
    }

    // 13. Rank & Percentile
    let rp = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::RankPercentile, s0, col_a),
    )
    .expect("rp");
    assert_eq!(rp.rows.len(), 9);

    // 14. Sampling (periodic & random)
    let sp = run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::Sampling, s0, col_a),
    )
    .expect("sp");
    assert_eq!(sp.rows.len(), 5);
    let mut req_sr = AnalysisToolRequest::new(AnalysisToolKind::Sampling, s0, col_a);
    req_sr.sampling_mode = SamplingMode::Random { count: 4 };
    let sr = run_analysis_tool(&wb, &req_sr).expect("sr");
    assert_eq!(sr.rows.len(), 5);

    // 15, 16, 17. T-Tests (Equal, Unequal, Paired)
    for kind in [
        AnalysisToolKind::TTestEqual,
        AnalysisToolKind::TTestUnequal,
        AnalysisToolKind::TTestPaired,
    ] {
        let mut r = AnalysisToolRequest::new(kind, s0, col_a);
        r.input_range_2 = Some((s0, col_b));
        let out = run_analysis_tool(&wb, &r).expect("t-test");
        assert!(first_num(&out.rows, "t Stat").is_finite());
    }

    // 18. F-Test & 19. Z-Test
    let mut rf = AnalysisToolRequest::new(AnalysisToolKind::FTest, s0, col_a);
    rf.input_range_2 = Some((s0, col_b));
    let fout = run_analysis_tool(&wb, &rf).expect("f-test");
    assert!(first_num(&fout.rows, "F") > 0.0);

    let mut rz = AnalysisToolRequest::new(AnalysisToolKind::ZTest, s0, col_a);
    rz.input_range_2 = Some((s0, col_b));
    rz.variance1 = 24.0;
    rz.variance2 = 40.0;
    let zout = run_analysis_tool(&wb, &rz).expect("z-test");
    assert!(first_num(&zout.rows, "z").is_finite());

    // Materialize table into sheet
    materialize_analysis_table(&mut wb, s0, CellAddr::from_a1("H1").expect("h1"), &desc)
        .expect("materialize");
    assert_eq!(
        wb.get("Data", "H1").expect("h1"),
        CellValue::Text("Descriptive Statistics".to_owned())
    );

    // Adversarial Fail-Closed cap test (oversized input > 50,000 cells)
    let huge = CellRect {
        min_row: 1,
        max_row: 1000,
        min_col: 1,
        max_col: 100,
    };
    assert!(run_analysis_tool(
        &wb,
        &AnalysisToolRequest::new(AnalysisToolKind::Descriptive, s0, huge)
    )
    .is_err());
}

#[test]
fn grg_bnb_evolutionary_solver_and_reports() {
    // Minimize (x - 2.4)^2 + (y - 3.6)^2 subject to x + y <= 5, x, y integer >= 0
    // Optimal integer solution: (2, 3) with objective (0.4^2 + 0.6^2) = 0.52
    let mut wb = WorkbookBuilder::new("Opt")
        .cell("A1", 0.0)
        .expect("x")
        .cell("A2", 0.0)
        .expect("y")
        .cell("B1", Formula("=(A1-2.4)^2+(A2-3.6)^2"))
        .expect("obj")
        .cell("B2", Formula("=A1+A2"))
        .expect("con")
        .build();
    wb.recalculate_all();
    let s0 = SheetId(0);
    let model = SpreadsheetSolverModel {
        objective_sheet: s0,
        objective_addr: CellAddr::from_a1("B1").expect("b1"),
        objective_kind: SolverObjectiveKind::Minimize,
        variables: vec![
            SolverVariableSpec {
                sheet: s0,
                addr: CellAddr::from_a1("A1").expect("a1"),
                domain: VariableDomain::Integer,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
            SolverVariableSpec {
                sheet: s0,
                addr: CellAddr::from_a1("A2").expect("a2"),
                domain: VariableDomain::Integer,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
        ],
        constraints: vec![SolverConstraintSpec {
            lhs_sheet: s0,
            lhs_addr: CellAddr::from_a1("B2").expect("b2"),
            relation: ConstraintRelation::LessEqual,
            rhs_constant: Some(5.0),
            rhs_cell: None,
        }],
        max_iterations: 100,
        tolerance: 1e-5,
        commit_solution: true,
    };

    let grg = solve_spreadsheet_grg_bnb(&mut wb, &model, &GrgBnbOptions::default()).expect("grg");
    assert_eq!(grg.status, SolverStatus::Optimal);
    assert!((grg.final_variables[0] - 2.0).abs() < 1e-6);
    assert!((grg.final_variables[1] - 3.0).abs() < 1e-6);
    assert!((grg.final_objective - 0.52).abs() < 1e-4);

    let report = build_solver_reports(&mut wb, &model, &grg);
    assert_eq!(report.variables.len(), 2);
    assert_eq!(report.constraints.len(), 1);
    assert!(report.constraints[0].binding);
    assert!(report.variables[0].lower_limit.is_some());
    assert!(report.variables[0].upper_limit.is_some());

    // Reset and run deterministic Evolutionary solver twice -> bit-identical results
    wb.put_cell(
        s0,
        CellAddr::from_a1("A1").expect("a1"),
        CellInput::Value(CellValue::Number(0.0)),
        None,
    );
    wb.put_cell(
        s0,
        CellAddr::from_a1("A2").expect("a2"),
        CellInput::Value(CellValue::Number(0.0)),
        None,
    );
    wb.recalculate_all();
    let evo_opts = EvolutionarySolverOptions {
        seed: 12345,
        default_half_span: 10.0,
        ..EvolutionarySolverOptions::default()
    };
    let mut wb2 = WorkbookBuilder::new("Opt")
        .cell("A1", 0.0)
        .expect("x")
        .cell("A2", 0.0)
        .expect("y")
        .cell("B1", Formula("=(A1-2.4)^2+(A2-3.6)^2"))
        .expect("obj")
        .cell("B2", Formula("=A1+A2"))
        .expect("con")
        .build();
    wb2.recalculate_all();
    let e1 = solve_spreadsheet_evolutionary(&mut wb, &model, &evo_opts).expect("evo1");
    let e2 = solve_spreadsheet_evolutionary(&mut wb2, &model, &evo_opts).expect("evo2");
    assert_eq!(e1.final_variables, e2.final_variables);
    assert_eq!(e1.status, SolverStatus::Optimal);
    assert!((e1.final_objective - 0.52).abs() < 1e-4);
}

#[test]
fn data_table_1d_2d_and_scenarios_ooxml_roundtrip() {
    let mut wb = WorkbookBuilder::new("WhatIf")
        .cell("B1", 10.0)
        .expect("b1")
        .cell("B2", 5.0)
        .expect("b2")
        .cell("B3", Formula("=B1*B2"))
        .expect("b3")
        .build();
    wb.recalculate_all();
    let s0 = SheetId(0);

    let dt1 = wb
        .evaluate_data_table_1d(
            s0,
            CellAddr::from_a1("B1").expect("b1"),
            &[2.0, 4.0, 6.0],
            &[(s0, CellAddr::from_a1("B3").expect("b3"))],
        )
        .expect("dt1");
    assert_eq!(
        dt1.formula_outputs,
        vec![
            vec![CellValue::Number(10.0)],
            vec![CellValue::Number(20.0)],
            vec![CellValue::Number(30.0)],
        ]
    );

    let dt2 = wb
        .evaluate_data_table_2d(
            (s0, CellAddr::from_a1("B1").expect("b1")),
            &[2.0, 3.0],
            (s0, CellAddr::from_a1("B2").expect("b2")),
            &[10.0, 20.0],
            (s0, CellAddr::from_a1("B3").expect("b3")),
        )
        .expect("dt2");
    assert_eq!(
        dt2.grid[0],
        vec![CellValue::Number(20.0), CellValue::Number(40.0)]
    );
    assert_eq!(
        dt2.grid[1],
        vec![CellValue::Number(30.0), CellValue::Number(60.0)]
    );

    let d4 = CellAddr::from_a1("D4").expect("d4");
    wb.put_cell(s0, d4, CellInput::Formula("=TABLE(B1,B2)".to_owned()), None);
    wb.register_data_table_formula(
        s0,
        d4,
        DataTableFormulaSpec {
            ref_range: CellRect::from_a1_range("D4:E5").expect("d4e5"),
            dt2d: true,
            dtr: false,
            r1: Some(CellAddr::from_a1("B1").expect("b1")),
            r2: Some(CellAddr::from_a1("B2").expect("b2")),
        },
    )
    .expect("register dt");
    wb.upsert_scenario(ScenarioSpec {
        name: "Upside".to_owned(),
        author: "Analyst".to_owned(),
        comment: "High volume".to_owned(),
        locked: false,
        hidden: false,
        changing_cells: vec![ScenarioCellEntry {
            sheet: s0,
            addr: CellAddr::from_a1("B1").expect("b1"),
            value: CellValue::Number(25.0),
        }],
    })
    .expect("scenario");

    let bytes = wb.to_xlsx_bytes();
    let reopened = WorkbookEngine::from_xlsx_bytes(&bytes).expect("reopen");
    assert_eq!(reopened.scenarios().len(), 1);
    assert_eq!(reopened.scenarios()[0].name, "Upside");
    assert_eq!(reopened.data_table_formulas().len(), 1);
    assert!(reopened.data_table_formulas()[&(s0, d4)].dt2d);
}
