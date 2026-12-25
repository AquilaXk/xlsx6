#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::nonminimal_bool,
    clippy::field_reassign_with_default,
    clippy::needless_range_loop,
    clippy::manual_clamp,
    clippy::absurd_extreme_comparisons
)]

use xlsx6::edit::actions::{
    decode_action_batch_wire, decode_action_wire, encode_action_batch_wire, encode_action_wire,
};
use xlsx6::edit::collab_diff::{
    apply_workbook_patch, diff_workbooks_to_patch, three_way_merge_workbooks, transform_op_pair,
};
use xlsx6::edit::ooxml_extended_io::{
    parse_data_validations_xml, parse_json_array_of_records, parse_legacy_comments_xml,
    parse_sheet_protection_xml, parse_workbook_protection_xml, serialize_data_validations_xml,
    serialize_legacy_comments_xml, serialize_sheet_protection_xml,
    serialize_workbook_protection_xml,
};
use xlsx6::edit::sparklines_charts::{
    compute_nice_axis_ticks, fit_series_trendline, render_chart_svg, render_sparkline_svg,
    serialize_sparkline_groups_ooxml,
};
use xlsx6::edit::{
    ActionDispatchOutput, AxisScaleKind, CellNote, ChartAxisSpec, ChartKind, ChartSeriesSpec,
    ChartSpec, CollabOp, CollabReplicaSession, ColumnSchemaRule, ConflictResolutionPolicy,
    ConsolidateFunction, ConsolidateOptions, DataValidationRule, DcfValuationParams,
    DepreciationScheduleParams, EditorAction, Formula, InferredColumnKind, LegendPlacement,
    LoanAmortizationParams, MacroRecording, OutlierMethod, PasteMathOp, PasteMode,
    PasteSpecialOptions, RedactionStrategy, SheetProtectionSpec, SparklineGroupSpec,
    SparklineItemSpec, SubtotalSpec, TableSchemaContract, TrendlineKind, TrendlineSpec,
    VectorClock, WorkbookEngine, WorkbookProtectionSpec, WorkbookSanitizerPolicy,
};
use xlsx6::formats::array_matrix_ops::{
    cholesky_lower_decompose, householder_qr_decompose, jacobi_symmetric_eigen,
    lu_solve_linear_system, radix2_cooley_tukey_fft,
};
use xlsx6::formats::forecast_simulation::{
    acklam_normal_quantile, compute_ets_forecast, detect_acf_seasonality, Pcg64Rng,
};
use xlsx6::formats::{
    Complex64, EtsForecastOptions, MissingCellInterpolationMode, MonteCarloConfig,
    MonteCarloInputVar, RandomDistribution, SamplingMethod, SeasonalModelKind, WorkbookFormatsExt,
};
use xlsx6::render::headless_renderer::{render_scene_to_svg, HeadlessRenderConfig};
use xlsx6::WorkbookRenderExt;
use xlsx6_grid::{CellAddr, CellRect, CellValue, ColorSpec, SheetId, Sqref, Style};

fn addr(a1: &str) -> CellAddr {
    CellAddr::from_a1(a1).unwrap()
}

fn rect(spec: &str) -> CellRect {
    CellRect::from_a1_range(spec).unwrap()
}

fn assert_num(wb: &WorkbookEngine, sheet: &str, a1: &str, expected: f64, tol: f64) {
    match wb.get(sheet, a1).unwrap() {
        CellValue::Number(v) => assert!(
            (v - expected).abs() <= tol,
            "at {}!{}: expected {} (+/-{}), got {}",
            sheet,
            a1,
            expected,
            tol,
            v
        ),
        other => panic!(
            "at {}!{}: expected Number({}), got {:?}",
            sheet, a1, expected, other
        ),
    }
}

#[test]
fn collab_ot_tp1_convergence_vector_clocks_patch_invert_and_three_way_merge() {
    let mut vc1 = VectorClock::new();
    let mut vc2 = VectorClock::new();
    vc1.tick(1);
    vc2.tick(2);
    assert!(vc1.is_concurrent_with(&vc2));
    vc1.merge(&vc2);
    assert!(vc1.dominates_or_equal(&vc2));

    let mut base = WorkbookEngine::new("Shared");
    for r in 1u32..=6 {
        base.set("Shared", (r, 1u16), (r * 10) as f64).unwrap();
    }
    base.set("Shared", "B1", Formula("=SUM(A1:A6)")).unwrap();

    let mut rep_a = CollabReplicaSession::new(
        1,
        WorkbookEngine::from_xlsx_bytes(&base.to_xlsx_bytes()).unwrap(),
    );
    let mut rep_b = CollabReplicaSession::new(
        2,
        WorkbookEngine::from_xlsx_bytes(&base.to_xlsx_bytes()).unwrap(),
    );

    let env_a = rep_a
        .submit_local_op(CollabOp::InsertRows {
            sheet: SheetId(0),
            at_row: 2,
            count: 2,
        })
        .unwrap();
    let env_b = rep_b
        .submit_local_op(CollabOp::SetCellValue {
            sheet: SheetId(0),
            addr: addr("A5"),
            value: CellValue::Number(555.0),
        })
        .unwrap();

    rep_a.receive_server_broadcast(1, &env_a).unwrap();
    rep_b.receive_server_broadcast(1, &env_a).unwrap();

    let (b_prime, _) = transform_op_pair(&env_b.op, &env_a.op);
    let mut server_env_b = env_b;
    server_env_b.op = b_prime;
    rep_a.receive_server_broadcast(2, &server_env_b).unwrap();
    rep_b.receive_server_broadcast(2, &server_env_b).unwrap();

    assert_eq!(rep_a.state_digest(), rep_b.state_digest());
    assert_num(&rep_a.engine, "Shared", "A7", 555.0, 1e-9);

    let patch = diff_workbooks_to_patch(&base, &rep_a.engine);
    assert!(!patch.is_empty());
    let mut clone_base = WorkbookEngine::from_xlsx_bytes(&base.to_xlsx_bytes()).unwrap();
    apply_workbook_patch(&mut clone_base, &patch).unwrap();
    assert_num(&clone_base, "Shared", "A7", 555.0, 1e-9);
    let inv = patch.invert();
    apply_workbook_patch(&mut clone_base, &inv).unwrap();
    assert_num(&clone_base, "Shared", "A5", 50.0, 1e-9);

    let mut ours = WorkbookEngine::from_xlsx_bytes(&base.to_xlsx_bytes()).unwrap();
    let mut theirs = WorkbookEngine::from_xlsx_bytes(&base.to_xlsx_bytes()).unwrap();
    ours.set("Shared", "C1", "OursOnly").unwrap();
    ours.set("Shared", "D1", 111.0).unwrap();
    theirs.set("Shared", "C2", "TheirsOnly").unwrap();
    theirs.set("Shared", "D1", 222.0).unwrap();

    let (merged, report) = three_way_merge_workbooks(
        &base,
        &ours,
        &theirs,
        ConflictResolutionPolicy::PreferTheirs,
    )
    .unwrap();
    assert_eq!(report.conflicts.len(), 1);
    assert_eq!(
        merged.get("Shared", "C1").unwrap(),
        CellValue::Text("OursOnly".to_owned())
    );
    assert_eq!(
        merged.get("Shared", "C2").unwrap(),
        CellValue::Text("TheirsOnly".to_owned())
    );
    assert_num(&merged, "Shared", "D1", 222.0, 1e-9);
}

#[test]
fn ooxml_extended_xml_codecs_and_html_markdown_json_table_interchange() {
    let rules = vec![DataValidationRule::list(
        Sqref::from_sqref_str("A1:A5").unwrap(),
        "One,Two,Three",
    )];
    let dv_xml = serialize_data_validations_xml(&rules);
    let dv_rt = parse_data_validations_xml(&dv_xml);
    assert_eq!(dv_rt.len(), 1);
    assert_eq!(dv_rt[0].formula1.as_deref(), Some("One,Two,Three"));

    let sp = SheetProtectionSpec {
        enabled: true,
        legacy_password_hash: Some(0xCAFE),
        agile_sha256_salt: None,
        agile_sha256_spin_count: 0,
        agile_sha256_digest: None,
        select_locked_cells: true,
        select_unlocked_cells: true,
        format_cells: false,
        format_columns: false,
        format_rows: false,
        insert_columns: false,
        insert_rows: false,
        insert_hyperlinks: false,
        delete_columns: false,
        delete_rows: false,
        sort: true,
        auto_filter: true,
        pivot_tables: false,
        objects: true,
        scenarios: true,
        allow_edit_ranges: Vec::new(),
    };
    let sp_xml = serialize_sheet_protection_xml(&sp);
    let sp_rt = parse_sheet_protection_xml(&sp_xml).unwrap();
    assert_eq!(sp_rt.legacy_password_hash, Some(0xCAFE));
    assert!(sp_rt.sort);

    let wp = WorkbookProtectionSpec {
        lock_structure: true,
        lock_windows: false,
        legacy_password_hash: Some(0x1234),
    };
    let wp_rt = parse_workbook_protection_xml(&serialize_workbook_protection_xml(&wp)).unwrap();
    assert!(wp_rt.lock_structure);
    assert_eq!(wp_rt.legacy_password_hash, Some(0x1234));

    let n = CellNote::plain("Reviewer", "Audit passed & verified");
    let c_xml = serialize_legacy_comments_xml(&[(addr("B3"), &n)]);
    let c_rt = parse_legacy_comments_xml(&c_xml);
    assert_eq!(c_rt.len(), 1);
    assert_eq!(c_rt[0].0, addr("B3"));

    let mut wb = WorkbookEngine::new("Interchange");
    let md_in = "| Name | Score | Active |\n| --- | --- | --- |\n| Alpha | 95.5 | true |\n| Beta | 82 | false |";
    let r_md = wb
        .import_markdown_table_into_sheet("Interchange", addr("A1"), md_in)
        .unwrap();
    assert_eq!(r_md, rect("A1:C3"));
    assert_num(&wb, "Interchange", "B2", 95.5, 1e-9);
    let md_out = wb
        .export_range_to_markdown_table("Interchange", rect("A1:C3"))
        .unwrap();
    assert!(md_out.contains("Alpha") && md_out.contains("95.5"));

    let html = wb
        .export_range_to_styled_html("Interchange", rect("A1:C3"))
        .unwrap();
    assert!(html.contains("<table") && html.contains("Alpha"));

    let json_out = wb
        .export_range_to_json_records("Interchange", rect("A1:C3"))
        .unwrap();
    assert_eq!(parse_json_array_of_records(&json_out).unwrap().len(), 2);
    wb.add_sheet("FromJson");
    let r_js = wb
        .import_json_records_into_sheet("FromJson", addr("B2"), &json_out)
        .unwrap();
    assert_eq!(r_js, rect("B2:D4"));
    assert_num(&wb, "FromJson", "C3", 95.5, 1e-9);
}

#[test]
fn sparklines_charts_trendlines_svg_drawingml_and_headless_8layer_renderer() {
    let mut wb = WorkbookEngine::new("Viz");
    let sid = wb.sheet_id("Viz").unwrap();
    for (i, v) in [12.0, -5.0, 18.0, 24.0, 31.0, 40.0].iter().enumerate() {
        let c = (i as u16) + 1;
        wb.set("Viz", (1u32, c), format!("M{}", i + 1)).unwrap();
        wb.set("Viz", (2u32, c), *v).unwrap();
    }

    let grp = SparklineGroupSpec::new_line(
        "spk-1",
        vec![SparklineItemSpec {
            data_sheet: None,
            data_rect: rect("A2:F2"),
            location: addr("G2"),
        }],
    );
    let spk_xml = serialize_sparkline_groups_ooxml(std::slice::from_ref(&grp));
    assert!(spk_xml.contains("sparklineGroups"));
    wb.add_sparkline_group("Viz", grp.clone()).unwrap();
    let evals = wb.evaluate_sparkline_group("Viz", &grp).unwrap();
    assert_eq!(evals.len(), 1);
    assert!(evals[0].points.iter().any(|p| p.is_negative));
    assert!(evals[0].points.iter().any(|p| p.is_high));
    let spk_svg = render_sparkline_svg(&evals[0], 120.0, 24.0);
    assert!(spk_svg.contains("<svg") && spk_svg.contains("</svg>"));

    let axis = ChartAxisSpec {
        title: Some("Revenue".to_owned()),
        scale: AxisScaleKind::Linear,
        min_override: None,
        max_override: None,
        major_unit_override: None,
        show_major_gridlines: true,
        num_fmt: None,
    };
    let ticks = compute_nice_axis_ticks(-5.0, 40.0, &axis, 6);
    assert!(ticks.min <= -5.0 && ticks.max >= 40.0 && ticks.step > 0.0);

    let tl = fit_series_trendline(
        &[(1.0, 3.0), (2.0, 5.0), (3.0, 7.0), (4.0, 9.0)],
        &TrendlineSpec {
            kind: TrendlineKind::Linear,
            forward_periods: 1.0,
            backward_periods: 0.0,
            display_equation: true,
            display_r_squared: true,
            stroke_argb: 0xFF11_2233,
        },
    )
    .unwrap();
    assert!((tl.r_squared.unwrap() - 1.0).abs() < 1e-9);

    for (idx, kind) in [
        ChartKind::ColumnClustered,
        ChartKind::ColumnStacked,
        ChartKind::BarClustered,
        ChartKind::LineMarkers,
        ChartKind::Area,
        ChartKind::Scatter,
        ChartKind::Pie,
        ChartKind::Doughnut,
        ChartKind::Radar,
        ChartKind::Waterfall,
        ChartKind::Histogram,
        ChartKind::BoxWhisker,
    ]
    .iter()
    .enumerate()
    {
        let cspec = ChartSpec {
            id: format!("chart-{}", idx),
            title: Some(format!("Chart {}", idx)),
            kind: *kind,
            anchor_sheet: sid,
            anchor_rect: rect("A4:F18"),
            width_px: 480.0,
            height_px: 300.0,
            x_axis: axis.clone(),
            y_axis: axis.clone(),
            legend: LegendPlacement::Bottom,
            series: vec![ChartSeriesSpec {
                name: "Rev".to_owned(),
                categories_range: Some((sid, rect("A1:F1"))),
                values_range: (sid, rect("A2:F2")),
                x_values_range: None,
                color: Some(ColorSpec::Argb(0xFF44_72C4)),
                show_data_labels: true,
                trendline: None,
            }],
        };
        wb.upsert_chart(cspec.clone()).unwrap();
        let scene = wb.build_chart_scene(&cspec);
        assert!(!scene.primitives.is_empty());
        let svg = render_chart_svg(&scene);
        assert!(svg.contains("<svg"));
        let ooxml = wb.serialize_chart_ooxml(&cspec);
        assert!(ooxml.contains("<c:chartSpace"));
    }

    wb.set(
        "Viz",
        "A3",
        "Long text overflowing across adjacent empty cells",
    )
    .unwrap();
    let (l_col, r_col) = wb
        .compute_horizontal_text_overflow_span("Viz", addr("A3"), 10)
        .unwrap();
    assert_eq!(l_col, 1);
    assert!(r_col >= 2);

    let cfg = HeadlessRenderConfig {
        dpi_scale: 1.0,
        show_headers: true,
        show_gridlines_override: Some(true),
        show_formulas: false,
        show_notes_indicators: true,
        header_width_px: 40.0,
        header_height_px: 22.0,
        default_table_style: "TableStyleMedium2",
    };
    let scene = wb.render_sheet_scene("Viz", rect("A1:G3"), cfg).unwrap();
    let sheet_svg = render_scene_to_svg(&scene);
    assert!(sheet_svg.contains("<svg") && sheet_svg.contains("M1"));
    let pages = wb.render_print_pages_to_svg_bundle("Viz", cfg).unwrap();
    assert!(!pages.is_empty());
}

#[test]
fn schema_profiler_outliers_contract_validator_and_pii_luhn_sanitizer() {
    let mut wb = WorkbookEngine::new("Users");
    wb.add_sheet("SecretHidden");
    wb.set_sheet_visibility("SecretHidden", xlsx6_grid::SheetVisibility::Hidden)
        .unwrap();

    wb.set("Users", "A1", "UserId").unwrap();
    wb.set("Users", "B1", "Spend").unwrap();
    wb.set("Users", "C1", "Contact").unwrap();

    let rows = [
        ("U-100", 50.0, "alice@corp.io"),
        ("U-101", 52.0, "4532-0151-1283-0366"),
        ("U-102", 49.0, "+82-10-1234-5678"),
        ("U-103", 51.0, "bob@corp.io"),
        ("U-100", 9500.0, "dup@corp.io"),
    ];
    for (i, (uid, sp, ct)) in rows.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Users", (r, 1u16), *uid).unwrap();
        wb.set("Users", (r, 2u16), *sp).unwrap();
        wb.set("Users", (r, 3u16), *ct).unwrap();
    }
    wb.set_cell_note("Users", "A2", CellNote::plain("Sec", "Internal PII"))
        .unwrap();

    let profiles = wb
        .profile_range_columns("Users", rect("A1:C6"), true)
        .unwrap();
    assert_eq!(profiles.len(), 3);
    assert_eq!(profiles[1].header_name, "Spend");

    let outliers = wb
        .detect_column_outliers("Users", rect("B1:B6"), true, OutlierMethod::TukeyIqr15)
        .unwrap();
    assert_eq!(outliers.len(), 1);
    assert_eq!(outliers[0].0, addr("B6"));

    let mut id_rule = ColumnSchemaRule::required("UserId", InferredColumnKind::Text);
    id_rule.unique = true;
    id_rule.regex_pattern = Some(r"^U-\d+$".to_owned());
    let mut spend_rule = ColumnSchemaRule::required("Spend", InferredColumnKind::Float);
    spend_rule.max_value = Some(1000.0);

    let contract = TableSchemaContract {
        contract_name: "UsersV1".to_owned(),
        columns: vec![id_rule, spend_rule],
        composite_primary_key: vec!["UserId".to_owned()],
        reject_unknown_extra_columns: false,
    };
    let violations = wb
        .validate_range_against_schema_contract("Users", rect("A1:C6"), &contract)
        .unwrap();
    assert!(violations.len() >= 2);

    let san = wb
        .sanitize_workbook_sensitive_data(WorkbookSanitizerPolicy {
            redact_emails: true,
            redact_credit_cards_luhn: true,
            redact_phone_numbers: true,
            purge_hidden_sheets: true,
            purge_cell_notes: true,
            strategy: RedactionStrategy::FixedMask,
        })
        .unwrap();
    assert!(san.emails_redacted >= 2);
    assert!(san.credit_cards_redacted >= 1);
    assert!(san.phones_redacted >= 1);
    assert_eq!(san.hidden_sheets_purged, 1);
    assert_eq!(san.notes_purged, 1);
}

#[test]
fn financial_model_builders_consolidate_subtotals_amortization_depreciation_and_dcf() {
    let mut wb = WorkbookEngine::new("Q1");
    let q2 = wb.add_sheet("Q2");
    wb.add_sheet("Consol");
    let q1 = wb.sheet_id("Q1").unwrap();

    wb.set("Q1", "A1", "Item").unwrap();
    wb.set("Q1", "B1", "Rev").unwrap();
    wb.set("Q1", "A2", "Cloud").unwrap();
    wb.set("Q1", "B2", 400.0).unwrap();
    wb.set("Q1", "A3", "Core").unwrap();
    wb.set("Q1", "B3", 300.0).unwrap();

    wb.set("Q2", "A1", "Item").unwrap();
    wb.set("Q2", "B1", "Rev").unwrap();
    wb.set("Q2", "A2", "Core").unwrap();
    wb.set("Q2", "B2", 350.0).unwrap();
    wb.set("Q2", "A3", "Cloud").unwrap();
    wb.set("Q2", "B3", 600.0).unwrap();

    let c_rect = wb
        .consolidate_ranges_to_sheet(
            &[(q1, rect("A1:B3")), (q2, rect("A1:B3"))],
            "Consol",
            addr("A1"),
            ConsolidateOptions {
                function: ConsolidateFunction::Sum,
                use_top_row_labels: true,
                use_left_column_labels: true,
            },
        )
        .unwrap();
    assert!(c_rect.max_row >= 2 && c_rect.max_col >= 2);

    wb.add_sheet("SubSheet");
    wb.set("SubSheet", "A1", "Dept").unwrap();
    wb.set("SubSheet", "B1", "Cost").unwrap();
    wb.set("SubSheet", "A2", "Eng").unwrap();
    wb.set("SubSheet", "B2", 100.0).unwrap();
    wb.set("SubSheet", "A3", "Eng").unwrap();
    wb.set("SubSheet", "B3", 150.0).unwrap();
    wb.set("SubSheet", "A4", "Ops").unwrap();
    wb.set("SubSheet", "B4", 80.0).unwrap();
    let sub_rect = wb
        .insert_automatic_subtotals(
            "SubSheet",
            rect("A1:B4"),
            true,
            &SubtotalSpec {
                group_by_col_offset: 0,
                function: ConsolidateFunction::Sum,
                target_col_offsets: vec![1],
                ignore_hidden_rows: false,
                summary_below_data: true,
                include_grand_total: true,
            },
        )
        .unwrap();
    assert!(sub_rect.max_row >= 6);
    assert_num(
        &wb,
        "SubSheet",
        &format!("B{}", sub_rect.max_row),
        330.0,
        1e-9,
    );

    let (_, loan_rect) = wb
        .build_loan_amortization_schedule_sheet(
            "Loan",
            LoanAmortizationParams {
                principal: 120_000.0,
                annual_interest_rate: 0.06,
                payments_per_year: 12,
                term_years: 2,
                extra_payment_per_period: 0.0,
            },
        )
        .unwrap();
    assert!(loan_rect.max_row >= 25);

    let (_, dep_rect) = wb
        .build_depreciation_schedule_sheet(
            "Deprec",
            DepreciationScheduleParams {
                asset_cost: 50_000.0,
                salvage_value: 5_000.0,
                useful_life_years: 5,
                ddb_factor: 2.0,
            },
        )
        .unwrap();
    assert!(dep_rect.max_row >= 5);

    let (_, dcf_rect) = wb
        .build_dcf_valuation_sensitivity_sheet(
            "DCF",
            &DcfValuationParams {
                projected_fcfs: vec![100.0, 120.0, 145.0, 170.0, 200.0],
                base_wacc: 0.10,
                base_terminal_growth: 0.025,
                net_debt: 300.0,
                diluted_shares: 100.0,
                wacc_grid: vec![0.08, 0.09, 0.10, 0.11, 0.12],
                terminal_growth_grid: vec![0.015, 0.020, 0.025, 0.030],
            },
        )
        .unwrap();
    assert!(dcf_rect.max_row >= 8);
}

#[test]
fn ets_holt_winters_seasonal_forecast_and_latin_hypercube_monte_carlo() {
    assert!(acklam_normal_quantile(0.5).abs() < 1e-12);
    assert!((acklam_normal_quantile(0.975) - 1.95996398).abs() < 1e-5);

    let mut rng1 = Pcg64Rng::from_seed(42);
    let mut rng2 = Pcg64Rng::from_seed(42);
    assert_eq!(rng1.next_u64(), rng2.next_u64());

    let mut series = Vec::new();
    let mut timeline = Vec::new();
    let seasonal = [10.0, 25.0, -5.0, -30.0];
    for t in 0..16 {
        timeline.push((t + 1) as f64);
        series.push(200.0 + 5.0 * (t as f64) + seasonal[t % 4]);
    }
    assert_eq!(detect_acf_seasonality(&series, 8), 4);

    let ets = compute_ets_forecast(
        &timeline,
        &series,
        EtsForecastOptions {
            horizon_periods: 4,
            seasonal_length_override: Some(4),
            seasonal_model: SeasonalModelKind::Additive,
            confidence_level: 0.95,
            alpha_override: Some(0.4),
            beta_override: Some(0.2),
            gamma_override: Some(0.4),
        },
    )
    .unwrap();
    assert_eq!(ets.forecasts.len(), 4);
    for pt in &ets.forecasts {
        assert!(pt.lower_bound <= pt.point_forecast && pt.point_forecast <= pt.upper_bound);
    }

    let mut wb = WorkbookEngine::new("MC");
    let sid = wb.sheet_id("MC").unwrap();
    for (i, (&x, &y)) in timeline.iter().zip(series.iter()).enumerate() {
        let r = (i as u32) + 1;
        wb.set("MC", (r, 1u16), x).unwrap();
        wb.set("MC", (r, 2u16), y).unwrap();
    }
    let (_, sheet_rep) = wb
        .build_forecast_sheet(
            "MC",
            rect("A1:A16"),
            rect("B1:B16"),
            "ForecastOut",
            EtsForecastOptions {
                horizon_periods: 4,
                seasonal_length_override: Some(4),
                seasonal_model: SeasonalModelKind::Additive,
                confidence_level: 0.95,
                alpha_override: None,
                beta_override: None,
                gamma_override: None,
            },
        )
        .unwrap();
    assert_eq!(sheet_rep.forecasts.len(), 4);

    wb.set("MC", "D1", 100.0).unwrap();
    wb.set("MC", "D2", 50.0).unwrap();
    wb.set("MC", "D3", Formula("=2*D1 - D2")).unwrap();

    let mc = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 400,
            seed: 20261222,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![
                MonteCarloInputVar {
                    name: "Revenue".to_owned(),
                    sheet: sid,
                    addr: addr("D1"),
                    distribution: RandomDistribution::Normal {
                        mean: 100.0,
                        std_dev: 10.0,
                    },
                },
                MonteCarloInputVar {
                    name: "Cost".to_owned(),
                    sheet: sid,
                    addr: addr("D2"),
                    distribution: RandomDistribution::Uniform {
                        min: 40.0,
                        max: 60.0,
                    },
                },
            ],
            output_sheet: sid,
            output_addr: addr("D3"),
            histogram_bins: 10,
        })
        .unwrap();
    assert_eq!(mc.valid_trials, 400);
    assert!((mc.mean - 150.0).abs() < 4.0);
    assert!(mc.p05 < mc.median_p50 && mc.median_p50 < mc.p95);
    assert_eq!(mc.histogram.iter().map(|b| b.count).sum::<usize>(), 400);
    assert_num(&wb, "MC", "D1", 100.0, 1e-9);
}

#[test]
fn linear_algebra_qr_cholesky_jacobi_eigen_lu_radix2_fft_and_interpolation() {
    let a = vec![
        vec![4.0, 12.0, -16.0],
        vec![12.0, 37.0, -43.0],
        vec![-16.0, -43.0, 98.0],
    ];
    let l = cholesky_lower_decompose(&a).unwrap();
    assert!((l[0][0] - 2.0).abs() < 1e-9);
    assert!((l[1][1] - 1.0).abs() < 1e-9);
    assert!((l[2][2] - 3.0).abs() < 1e-9);

    let qr = householder_qr_decompose(&a).unwrap();
    for i in 0..3 {
        for j in 0..3 {
            let mut acc = 0.0;
            for k in 0..3 {
                acc += qr.q[i][k] * qr.r[k][j];
            }
            assert!((acc - a[i][j]).abs() < 1e-7);
        }
    }

    let eig = jacobi_symmetric_eigen(&a, 100, 1e-11).unwrap();
    let trace_a = a[0][0] + a[1][1] + a[2][2];
    let sum_eig: f64 = eig.eigenvalues.iter().sum();
    assert!((trace_a - sum_eig).abs() < 1e-7);

    let x = lu_solve_linear_system(&a, &[vec![1.0], vec![2.0], vec![3.0]]).unwrap();
    for i in 0..3 {
        let lhs = a[i][0] * x[0][0] + a[i][1] * x[1][0] + a[i][2] * x[2][0];
        assert!((lhs - ((i + 1) as f64)).abs() < 1e-7);
    }

    let sig: Vec<Complex64> = (0..8)
        .map(|k| Complex64::new((k as f64).sin(), 0.0))
        .collect();
    let freq = radix2_cooley_tukey_fft(&sig, false).unwrap();
    let back = radix2_cooley_tukey_fft(&freq, true).unwrap();
    for (s, b) in sig.iter().zip(back.iter()) {
        assert!((s.re - b.re).abs() < 1e-9 && (s.im - b.im).abs() < 1e-9);
    }

    let mut wb = WorkbookEngine::new("Mat");
    wb.set("Mat", "A1", 10.0).unwrap();
    wb.set("Mat", "A4", 40.0).unwrap();
    let filled = wb
        .interpolate_missing_cells_in_range(
            "Mat",
            rect("A1:A4"),
            MissingCellInterpolationMode::LinearColWise,
        )
        .unwrap();
    assert_eq!(filled, 2);
    assert_num(&wb, "Mat", "A2", 20.0, 1e-9);
    assert_num(&wb, "Mat", "A3", 30.0, 1e-9);
}

#[test]
fn editor_action_command_bus_transactional_batch_macro_replay_and_wire_codec() {
    let mut wb = WorkbookEngine::new("Bus");
    let s0 = SheetId(0);

    let wire_samples = vec![
        EditorAction::SetUserInput {
            sheet: s0,
            addr: addr("A1"),
            raw_input: "125.5".to_owned(),
        },
        EditorAction::SetCellValue {
            sheet: s0,
            addr: addr("A2"),
            value: CellValue::Number(74.5),
        },
        EditorAction::SetCellFormulaA1 {
            sheet: s0,
            addr: addr("A3"),
            formula: "=A1+A2".to_owned(),
        },
        EditorAction::SetCellFormulaR1C1 {
            sheet: s0,
            addr: addr("B3"),
            r1c1_formula: "=RC[-1]*2".to_owned(),
        },
        EditorAction::InsertRows {
            sheet: s0,
            at_row: 2,
            count: 1,
        },
        EditorAction::DeleteRows {
            sheet: s0,
            at_row: 2,
            count: 1,
        },
        EditorAction::InsertCols {
            sheet: s0,
            at_col: 3,
            count: 2,
        },
        EditorAction::DeleteCols {
            sheet: s0,
            at_col: 3,
            count: 2,
        },
        EditorAction::ToggleBold {
            sheet: s0,
            rect: rect("A1:B3"),
        },
        EditorAction::ToggleItalic {
            sheet: s0,
            rect: rect("A1:B3"),
        },
        EditorAction::AdjustDecimalPlaces {
            sheet: s0,
            rect: rect("A1:A3"),
            delta: 2,
        },
        EditorAction::AdjustIndent {
            sheet: s0,
            rect: rect("A1:A3"),
            delta: 1,
        },
        EditorAction::ApplyNamedCellStyle {
            sheet: s0,
            rect: rect("A3:B3"),
            style_name: "Total".to_owned(),
        },
        EditorAction::FillDown {
            sheet: s0,
            rect: rect("A1:A2"),
        },
        EditorAction::RecalculateAll,
    ];

    for act in &wire_samples {
        let line = encode_action_wire(act).unwrap();
        let decoded = decode_action_wire(&line).unwrap();
        assert_eq!(&decoded, act);
    }
    let batch_wire = encode_action_batch_wire(&wire_samples).unwrap();
    let decoded_batch = decode_action_batch_wire(&batch_wire).unwrap();
    assert_eq!(decoded_batch, wire_samples);

    wb.dispatch_action_batch(&wire_samples[0..4]).unwrap();
    assert_num(&wb, "Bus", "A3", 200.0, 1e-9);
    assert_num(&wb, "Bus", "B3", 400.0, 1e-9);

    let snap = wb.workbook_canonical_digest_fnv1a();
    let failing_batch = vec![
        EditorAction::SetCellValue {
            sheet: s0,
            addr: addr("C1"),
            value: CellValue::Number(999.0),
        },
        EditorAction::DeleteSheet { sheet: SheetId(99) },
    ];
    assert!(wb.dispatch_action_batch(&failing_batch).is_err());
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), snap);

    let mut macro_rec = MacroRecording::new("FormatBlock", Some((s0, addr("D2"))));
    macro_rec.push(EditorAction::SetCellValue {
        sheet: s0,
        addr: addr("D2"),
        value: CellValue::Number(50.0),
    });
    macro_rec.push(EditorAction::SetCellValue {
        sheet: s0,
        addr: addr("D3"),
        value: CellValue::Number(70.0),
    });
    macro_rec.push(EditorAction::SetCellFormulaR1C1 {
        sheet: s0,
        addr: addr("D4"),
        r1c1_formula: "=SUM(R[-2]C:R[-1]C)".to_owned(),
    });
    macro_rec.push(EditorAction::ToggleBold {
        sheet: s0,
        rect: rect("D2:D4"),
    });

    wb.replay_macro(&macro_rec, Some((s0, addr("D2")))).unwrap();
    wb.replay_macro(&macro_rec, Some((s0, addr("F5")))).unwrap();
    assert_num(&wb, "Bus", "D4", 120.0, 1e-9);
    assert_num(&wb, "Bus", "F7", 120.0, 1e-9);
    assert!(wb.cell_style("Bus", "F7").unwrap().font.bold);

    let out = wb
        .dispatch_action(&EditorAction::AuditWorkbookHealth)
        .unwrap();
    assert!(matches!(out, ActionDispatchOutput::Health(_)));
    let _ = (
        PasteSpecialOptions {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        },
        Style::default(),
    );
}

#[test]
fn ot_tp1_diamond_convergence_ins_rows_vs_ins_rows() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::InsertRows {
        sheet: s0,
        at_row: 2,
        count: 2,
    };
    let op_b = CollabOp::InsertRows {
        sheet: s0,
        at_row: 5,
        count: 3,
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_ins_rows_vs_del_rows_below() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::InsertRows {
        sheet: s0,
        at_row: 2,
        count: 2,
    };
    let op_b = CollabOp::DeleteRows {
        sheet: s0,
        at_row: 6,
        count: 1,
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_del_rows_vs_set_cell_below() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::DeleteRows {
        sheet: s0,
        at_row: 2,
        count: 2,
    };
    let op_b = CollabOp::SetCellValue {
        sheet: s0,
        addr: addr("B6"),
        value: CellValue::Number(777.0),
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_ins_cols_vs_set_cell_right() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::InsertCols {
        sheet: s0,
        at_col: 2,
        count: 3,
    };
    let op_b = CollabOp::SetCellValue {
        sheet: s0,
        addr: addr("D3"),
        value: CellValue::Number(888.0),
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_del_cols_vs_set_cell_right() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::DeleteCols {
        sheet: s0,
        at_col: 1,
        count: 1,
    };
    let op_b = CollabOp::SetCellValue {
        sheet: s0,
        addr: addr("D3"),
        value: CellValue::Number(444.0),
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_ins_rows_vs_set_formula() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::InsertRows {
        sheet: s0,
        at_row: 1,
        count: 2,
    };
    let op_b = CollabOp::SetCellFormula {
        sheet: s0,
        addr: addr("C4"),
        formula: "=B2*10".to_owned(),
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_set_cell_conflict_same_coord() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::SetCellValue {
        sheet: s0,
        addr: addr("B2"),
        value: CellValue::Number(111.0),
    };
    let op_b = CollabOp::SetCellValue {
        sheet: s0,
        addr: addr("B2"),
        value: CellValue::Number(222.0),
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_ins_cols_vs_ins_cols() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::InsertCols {
        sheet: s0,
        at_col: 2,
        count: 1,
    };
    let op_b = CollabOp::InsertCols {
        sheet: s0,
        at_col: 4,
        count: 2,
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_row_height_vs_ins_rows() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::InsertRows {
        sheet: s0,
        at_row: 2,
        count: 3,
    };
    let op_b = CollabOp::SetRowHeight {
        sheet: s0,
        row: 5,
        height_pt: 32.0,
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn ot_tp1_diamond_convergence_note_vs_ins_rows() {
    let mut seed = WorkbookEngine::new("OT");
    for r in 1u32..=8 {
        for c in 1u16..=6 {
            seed.set("OT", (r, c), (r * 10 + c as u32) as f64).unwrap();
        }
    }
    let raw = seed.to_xlsx_bytes();
    let mut w1 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let mut w2 = WorkbookEngine::from_xlsx_bytes(&raw).unwrap();
    let s0 = SheetId(0);
    let op_a = CollabOp::InsertRows {
        sheet: s0,
        at_row: 3,
        count: 2,
    };
    let op_b = CollabOp::SetCellNoteText {
        sheet: s0,
        addr: addr("B5"),
        author: "Peer".to_owned(),
        text: Some("MovedNote".to_owned()),
    };
    let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

    w1.apply_collab_op(&op_a).unwrap();
    w1.apply_collab_op(&b_prime).unwrap();

    w2.apply_collab_op(&op_b).unwrap();
    w2.apply_collab_op(&a_prime).unwrap();

    assert_eq!(
        w1.workbook_canonical_digest_fnv1a(),
        w2.workbook_canonical_digest_fnv1a()
    );
}

#[test]
fn trendline_fitter_exponential_exact_produces_accurate_curve() {
    let pts = [(1.0, 2.0), (2.0, 4.0), (3.0, 8.0), (4.0, 16.0)];
    let fitted = fit_series_trendline(
        &pts,
        &TrendlineSpec {
            kind: TrendlineKind::Exponential,
            forward_periods: 1.0,
            backward_periods: 0.0,
            display_equation: true,
            display_r_squared: true,
            stroke_argb: 0xFF33_6699,
        },
    )
    .unwrap();
    assert!(!fitted.sampled_curve.is_empty());
    if true {
        assert!(
            (fitted.r_squared.unwrap() - 1.0).abs() < 1e-6,
            "R2={:?}",
            fitted.r_squared
        );
    }
}

#[test]
fn trendline_fitter_logarithmic_exact_produces_accurate_curve() {
    let pts = [
        (1.0, 5.0),
        (2.718281828459, 8.0),
        (7.389056098931, 11.0),
        (20.085536923188, 14.0),
    ];
    let fitted = fit_series_trendline(
        &pts,
        &TrendlineSpec {
            kind: TrendlineKind::Logarithmic,
            forward_periods: 1.0,
            backward_periods: 0.0,
            display_equation: true,
            display_r_squared: true,
            stroke_argb: 0xFF33_6699,
        },
    )
    .unwrap();
    assert!(!fitted.sampled_curve.is_empty());
    if true {
        assert!(
            (fitted.r_squared.unwrap() - 1.0).abs() < 1e-6,
            "R2={:?}",
            fitted.r_squared
        );
    }
}

#[test]
fn trendline_fitter_power_exact_produces_accurate_curve() {
    let pts = [(1.0, 3.0), (2.0, 12.0), (3.0, 27.0), (4.0, 48.0)];
    let fitted = fit_series_trendline(
        &pts,
        &TrendlineSpec {
            kind: TrendlineKind::Power,
            forward_periods: 1.0,
            backward_periods: 0.0,
            display_equation: true,
            display_r_squared: true,
            stroke_argb: 0xFF33_6699,
        },
    )
    .unwrap();
    assert!(!fitted.sampled_curve.is_empty());
    if true {
        assert!(
            (fitted.r_squared.unwrap() - 1.0).abs() < 1e-6,
            "R2={:?}",
            fitted.r_squared
        );
    }
}

#[test]
fn trendline_fitter_polynomial_deg2_exact_produces_accurate_curve() {
    let pts = [
        (0.0, 1.0),
        (1.0, 6.0),
        (2.0, 15.0),
        (3.0, 28.0),
        (4.0, 45.0),
    ];
    let fitted = fit_series_trendline(
        &pts,
        &TrendlineSpec {
            kind: TrendlineKind::Polynomial { degree: 2 },
            forward_periods: 1.0,
            backward_periods: 0.0,
            display_equation: true,
            display_r_squared: true,
            stroke_argb: 0xFF33_6699,
        },
    )
    .unwrap();
    assert!(!fitted.sampled_curve.is_empty());
    if true {
        assert!(
            (fitted.r_squared.unwrap() - 1.0).abs() < 1e-6,
            "R2={:?}",
            fitted.r_squared
        );
    }
}

#[test]
fn trendline_fitter_polynomial_deg3_exact_produces_accurate_curve() {
    let pts = [
        (0.0, 2.0),
        (1.0, 4.0),
        (2.0, 14.0),
        (3.0, 38.0),
        (4.0, 82.0),
    ];
    let fitted = fit_series_trendline(
        &pts,
        &TrendlineSpec {
            kind: TrendlineKind::Polynomial { degree: 3 },
            forward_periods: 1.0,
            backward_periods: 0.0,
            display_equation: true,
            display_r_squared: true,
            stroke_argb: 0xFF33_6699,
        },
    )
    .unwrap();
    assert!(!fitted.sampled_curve.is_empty());
    if true {
        assert!(
            (fitted.r_squared.unwrap() - 1.0).abs() < 1e-6,
            "R2={:?}",
            fitted.r_squared
        );
    }
}

#[test]
fn trendline_fitter_moving_average_period2_produces_accurate_curve() {
    let pts = [(1.0, 10.0), (2.0, 20.0), (3.0, 30.0), (4.0, 40.0)];
    let fitted = fit_series_trendline(
        &pts,
        &TrendlineSpec {
            kind: TrendlineKind::MovingAverage { period: 2 },
            forward_periods: 1.0,
            backward_periods: 0.0,
            display_equation: true,
            display_r_squared: true,
            stroke_argb: 0xFF33_6699,
        },
    )
    .unwrap();
    assert!(!fitted.sampled_curve.is_empty());
    if false {
        assert!(
            (fitted.r_squared.unwrap() - 1.0).abs() < 1e-6,
            "R2={:?}",
            fitted.r_squared
        );
    }
}

#[test]
fn monte_carlo_distribution_uniform_10_to_30_matches_theoretical_expectation() {
    let mut wb = WorkbookEngine::new("Dist");
    let sid = wb.sheet_id("Dist").unwrap();
    wb.set("Dist", "A1", 1.0).unwrap();
    wb.set("Dist", "A2", Formula("=A1")).unwrap();
    let rep = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 500,
            seed: 133742,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![MonteCarloInputVar {
                name: "X".to_owned(),
                sheet: sid,
                addr: addr("A1"),
                distribution: RandomDistribution::Uniform {
                    min: 10.0,
                    max: 30.0,
                },
            }],
            output_sheet: sid,
            output_addr: addr("A2"),
            histogram_bins: 12,
        })
        .unwrap();
    assert_eq!(rep.valid_trials, 500);
    assert!((rep.mean - 20.0).abs() <= 1.5, "got {}", rep.mean);
}

#[test]
fn monte_carlo_distribution_normal_50_sd5_matches_theoretical_expectation() {
    let mut wb = WorkbookEngine::new("Dist");
    let sid = wb.sheet_id("Dist").unwrap();
    wb.set("Dist", "A1", 1.0).unwrap();
    wb.set("Dist", "A2", Formula("=A1")).unwrap();
    let rep = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 500,
            seed: 133742,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![MonteCarloInputVar {
                name: "X".to_owned(),
                sheet: sid,
                addr: addr("A1"),
                distribution: RandomDistribution::Normal {
                    mean: 50.0,
                    std_dev: 5.0,
                },
            }],
            output_sheet: sid,
            output_addr: addr("A2"),
            histogram_bins: 12,
        })
        .unwrap();
    assert_eq!(rep.valid_trials, 500);
    assert!((rep.mean - 50.0).abs() <= 1.5, "got {}", rep.mean);
}

#[test]
fn monte_carlo_distribution_triangular_0_30_60_matches_theoretical_expectation() {
    let mut wb = WorkbookEngine::new("Dist");
    let sid = wb.sheet_id("Dist").unwrap();
    wb.set("Dist", "A1", 1.0).unwrap();
    wb.set("Dist", "A2", Formula("=A1")).unwrap();
    let rep = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 500,
            seed: 133742,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![MonteCarloInputVar {
                name: "X".to_owned(),
                sheet: sid,
                addr: addr("A1"),
                distribution: RandomDistribution::Triangular {
                    min: 0.0,
                    mode: 30.0,
                    max: 60.0,
                },
            }],
            output_sheet: sid,
            output_addr: addr("A2"),
            histogram_bins: 12,
        })
        .unwrap();
    assert_eq!(rep.valid_trials, 500);
    assert!((rep.mean - 30.0).abs() <= 2.0, "got {}", rep.mean);
}

#[test]
fn monte_carlo_distribution_pert_10_20_50_matches_theoretical_expectation() {
    let mut wb = WorkbookEngine::new("Dist");
    let sid = wb.sheet_id("Dist").unwrap();
    wb.set("Dist", "A1", 1.0).unwrap();
    wb.set("Dist", "A2", Formula("=A1")).unwrap();
    let rep = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 500,
            seed: 133742,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![MonteCarloInputVar {
                name: "X".to_owned(),
                sheet: sid,
                addr: addr("A1"),
                distribution: RandomDistribution::Pert {
                    min: 10.0,
                    most_likely: 20.0,
                    max: 50.0,
                },
            }],
            output_sheet: sid,
            output_addr: addr("A2"),
            histogram_bins: 12,
        })
        .unwrap();
    assert_eq!(rep.valid_trials, 500);
    assert!((rep.mean - 23.333).abs() <= 2.5, "got {}", rep.mean);
}

#[test]
fn monte_carlo_distribution_exponential_rate_half_matches_theoretical_expectation() {
    let mut wb = WorkbookEngine::new("Dist");
    let sid = wb.sheet_id("Dist").unwrap();
    wb.set("Dist", "A1", 1.0).unwrap();
    wb.set("Dist", "A2", Formula("=A1")).unwrap();
    let rep = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 500,
            seed: 133742,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![MonteCarloInputVar {
                name: "X".to_owned(),
                sheet: sid,
                addr: addr("A1"),
                distribution: RandomDistribution::Exponential { rate: 0.5 },
            }],
            output_sheet: sid,
            output_addr: addr("A2"),
            histogram_bins: 12,
        })
        .unwrap();
    assert_eq!(rep.valid_trials, 500);
    assert!((rep.mean - 2.0).abs() <= 0.35, "got {}", rep.mean);
}

#[test]
fn monte_carlo_distribution_lognormal_zero_small_sigma_matches_theoretical_expectation() {
    let mut wb = WorkbookEngine::new("Dist");
    let sid = wb.sheet_id("Dist").unwrap();
    wb.set("Dist", "A1", 1.0).unwrap();
    wb.set("Dist", "A2", Formula("=A1")).unwrap();
    let rep = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 500,
            seed: 133742,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![MonteCarloInputVar {
                name: "X".to_owned(),
                sheet: sid,
                addr: addr("A1"),
                distribution: RandomDistribution::LogNormal {
                    mu: 2.0,
                    sigma: 0.1,
                },
            }],
            output_sheet: sid,
            output_addr: addr("A2"),
            histogram_bins: 12,
        })
        .unwrap();
    assert_eq!(rep.valid_trials, 500);
    assert!((rep.mean - 7.426).abs() <= 0.25, "got {}", rep.mean);
}

#[test]
fn monte_carlo_distribution_discrete_weighted_outcomes_matches_theoretical_expectation() {
    let mut wb = WorkbookEngine::new("Dist");
    let sid = wb.sheet_id("Dist").unwrap();
    wb.set("Dist", "A1", 1.0).unwrap();
    wb.set("Dist", "A2", Formula("=A1")).unwrap();
    let rep = wb
        .run_monte_carlo_simulation(&MonteCarloConfig {
            trials: 500,
            seed: 133742,
            method: SamplingMethod::LatinHypercube,
            inputs: vec![MonteCarloInputVar {
                name: "X".to_owned(),
                sheet: sid,
                addr: addr("A1"),
                distribution: RandomDistribution::DiscreteWeighted(vec![
                    (10.0, 0.25),
                    (20.0, 0.50),
                    (30.0, 0.25),
                ]),
            }],
            output_sheet: sid,
            output_addr: addr("A2"),
            histogram_bins: 12,
        })
        .unwrap();
    assert_eq!(rep.valid_trials, 500);
    assert!((rep.mean - 20.0).abs() <= 1.5, "got {}", rep.mean);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_01() {
    let mut wb = WorkbookEngine::new("Alg1");
    wb.add_sheet("AlgOut1");
    wb.set("Alg1", "A1", 6.0).unwrap();
    wb.set("Alg1", "B1", 1.0).unwrap();
    wb.set("Alg1", "A2", 1.0).unwrap();
    wb.set("Alg1", "B2", 9.0).unwrap();

    wb.set("Alg1", "D1", 5.0).unwrap();
    wb.set("Alg1", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg1",
            rect("A1:B2"),
            "Alg1",
            rect("D1:D2"),
            "AlgOut1",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut1", "A1", 40.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg1",
            rect("A1:B2"),
            "AlgOut1",
            rect("A1:A2"),
            "AlgOut1",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut1", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut1", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg1", rect("A1:B2"), "AlgOut1", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg1", rect("A1:B2"), "AlgOut1", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg1", rect("A1:B2"), "AlgOut1", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg1", (r, 6u16), (r as f64) * 3.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg1", rect("F1:F4"), "AlgOut1", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_02() {
    let mut wb = WorkbookEngine::new("Alg2");
    wb.add_sheet("AlgOut2");
    wb.set("Alg2", "A1", 8.0).unwrap();
    wb.set("Alg2", "B1", 1.0).unwrap();
    wb.set("Alg2", "A2", 1.0).unwrap();
    wb.set("Alg2", "B2", 12.0).unwrap();

    wb.set("Alg2", "D1", 5.0).unwrap();
    wb.set("Alg2", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg2",
            rect("A1:B2"),
            "Alg2",
            rect("D1:D2"),
            "AlgOut2",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut2", "A1", 50.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg2",
            rect("A1:B2"),
            "AlgOut2",
            rect("A1:A2"),
            "AlgOut2",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut2", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut2", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg2", rect("A1:B2"), "AlgOut2", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg2", rect("A1:B2"), "AlgOut2", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg2", rect("A1:B2"), "AlgOut2", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg2", (r, 6u16), (r as f64) * 4.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg2", rect("F1:F4"), "AlgOut2", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_03() {
    let mut wb = WorkbookEngine::new("Alg3");
    wb.add_sheet("AlgOut3");
    wb.set("Alg3", "A1", 10.0).unwrap();
    wb.set("Alg3", "B1", 1.0).unwrap();
    wb.set("Alg3", "A2", 1.0).unwrap();
    wb.set("Alg3", "B2", 15.0).unwrap();

    wb.set("Alg3", "D1", 5.0).unwrap();
    wb.set("Alg3", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg3",
            rect("A1:B2"),
            "Alg3",
            rect("D1:D2"),
            "AlgOut3",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut3", "A1", 60.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg3",
            rect("A1:B2"),
            "AlgOut3",
            rect("A1:A2"),
            "AlgOut3",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut3", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut3", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg3", rect("A1:B2"), "AlgOut3", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg3", rect("A1:B2"), "AlgOut3", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg3", rect("A1:B2"), "AlgOut3", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg3", (r, 6u16), (r as f64) * 5.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg3", rect("F1:F4"), "AlgOut3", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_04() {
    let mut wb = WorkbookEngine::new("Alg4");
    wb.add_sheet("AlgOut4");
    wb.set("Alg4", "A1", 12.0).unwrap();
    wb.set("Alg4", "B1", 1.0).unwrap();
    wb.set("Alg4", "A2", 1.0).unwrap();
    wb.set("Alg4", "B2", 18.0).unwrap();

    wb.set("Alg4", "D1", 5.0).unwrap();
    wb.set("Alg4", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg4",
            rect("A1:B2"),
            "Alg4",
            rect("D1:D2"),
            "AlgOut4",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut4", "A1", 70.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg4",
            rect("A1:B2"),
            "AlgOut4",
            rect("A1:A2"),
            "AlgOut4",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut4", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut4", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg4", rect("A1:B2"), "AlgOut4", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg4", rect("A1:B2"), "AlgOut4", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg4", rect("A1:B2"), "AlgOut4", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg4", (r, 6u16), (r as f64) * 6.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg4", rect("F1:F4"), "AlgOut4", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_05() {
    let mut wb = WorkbookEngine::new("Alg5");
    wb.add_sheet("AlgOut5");
    wb.set("Alg5", "A1", 14.0).unwrap();
    wb.set("Alg5", "B1", 1.0).unwrap();
    wb.set("Alg5", "A2", 1.0).unwrap();
    wb.set("Alg5", "B2", 21.0).unwrap();

    wb.set("Alg5", "D1", 5.0).unwrap();
    wb.set("Alg5", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg5",
            rect("A1:B2"),
            "Alg5",
            rect("D1:D2"),
            "AlgOut5",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut5", "A1", 80.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg5",
            rect("A1:B2"),
            "AlgOut5",
            rect("A1:A2"),
            "AlgOut5",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut5", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut5", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg5", rect("A1:B2"), "AlgOut5", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg5", rect("A1:B2"), "AlgOut5", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg5", rect("A1:B2"), "AlgOut5", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg5", (r, 6u16), (r as f64) * 7.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg5", rect("F1:F4"), "AlgOut5", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_06() {
    let mut wb = WorkbookEngine::new("Alg6");
    wb.add_sheet("AlgOut6");
    wb.set("Alg6", "A1", 16.0).unwrap();
    wb.set("Alg6", "B1", 1.0).unwrap();
    wb.set("Alg6", "A2", 1.0).unwrap();
    wb.set("Alg6", "B2", 24.0).unwrap();

    wb.set("Alg6", "D1", 5.0).unwrap();
    wb.set("Alg6", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg6",
            rect("A1:B2"),
            "Alg6",
            rect("D1:D2"),
            "AlgOut6",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut6", "A1", 90.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg6",
            rect("A1:B2"),
            "AlgOut6",
            rect("A1:A2"),
            "AlgOut6",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut6", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut6", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg6", rect("A1:B2"), "AlgOut6", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg6", rect("A1:B2"), "AlgOut6", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg6", rect("A1:B2"), "AlgOut6", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg6", (r, 6u16), (r as f64) * 8.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg6", rect("F1:F4"), "AlgOut6", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_07() {
    let mut wb = WorkbookEngine::new("Alg7");
    wb.add_sheet("AlgOut7");
    wb.set("Alg7", "A1", 18.0).unwrap();
    wb.set("Alg7", "B1", 1.0).unwrap();
    wb.set("Alg7", "A2", 1.0).unwrap();
    wb.set("Alg7", "B2", 27.0).unwrap();

    wb.set("Alg7", "D1", 5.0).unwrap();
    wb.set("Alg7", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg7",
            rect("A1:B2"),
            "Alg7",
            rect("D1:D2"),
            "AlgOut7",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut7", "A1", 100.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg7",
            rect("A1:B2"),
            "AlgOut7",
            rect("A1:A2"),
            "AlgOut7",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut7", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut7", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg7", rect("A1:B2"), "AlgOut7", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg7", rect("A1:B2"), "AlgOut7", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg7", rect("A1:B2"), "AlgOut7", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg7", (r, 6u16), (r as f64) * 9.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg7", rect("F1:F4"), "AlgOut7", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_08() {
    let mut wb = WorkbookEngine::new("Alg8");
    wb.add_sheet("AlgOut8");
    wb.set("Alg8", "A1", 20.0).unwrap();
    wb.set("Alg8", "B1", 1.0).unwrap();
    wb.set("Alg8", "A2", 1.0).unwrap();
    wb.set("Alg8", "B2", 30.0).unwrap();

    wb.set("Alg8", "D1", 5.0).unwrap();
    wb.set("Alg8", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg8",
            rect("A1:B2"),
            "Alg8",
            rect("D1:D2"),
            "AlgOut8",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut8", "A1", 110.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg8",
            rect("A1:B2"),
            "AlgOut8",
            rect("A1:A2"),
            "AlgOut8",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut8", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut8", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg8", rect("A1:B2"), "AlgOut8", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg8", rect("A1:B2"), "AlgOut8", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg8", rect("A1:B2"), "AlgOut8", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg8", (r, 6u16), (r as f64) * 10.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg8", rect("F1:F4"), "AlgOut8", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_09() {
    let mut wb = WorkbookEngine::new("Alg9");
    wb.add_sheet("AlgOut9");
    wb.set("Alg9", "A1", 22.0).unwrap();
    wb.set("Alg9", "B1", 1.0).unwrap();
    wb.set("Alg9", "A2", 1.0).unwrap();
    wb.set("Alg9", "B2", 33.0).unwrap();

    wb.set("Alg9", "D1", 5.0).unwrap();
    wb.set("Alg9", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg9",
            rect("A1:B2"),
            "Alg9",
            rect("D1:D2"),
            "AlgOut9",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut9", "A1", 120.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg9",
            rect("A1:B2"),
            "AlgOut9",
            rect("A1:A2"),
            "AlgOut9",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut9", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut9", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg9", rect("A1:B2"), "AlgOut9", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg9", rect("A1:B2"), "AlgOut9", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg9", rect("A1:B2"), "AlgOut9", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg9", (r, 6u16), (r as f64) * 11.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg9", rect("F1:F4"), "AlgOut9", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_10() {
    let mut wb = WorkbookEngine::new("Alg10");
    wb.add_sheet("AlgOut10");
    wb.set("Alg10", "A1", 24.0).unwrap();
    wb.set("Alg10", "B1", 1.0).unwrap();
    wb.set("Alg10", "A2", 1.0).unwrap();
    wb.set("Alg10", "B2", 36.0).unwrap();

    wb.set("Alg10", "D1", 5.0).unwrap();
    wb.set("Alg10", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg10",
            rect("A1:B2"),
            "Alg10",
            rect("D1:D2"),
            "AlgOut10",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut10", "A1", 130.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg10",
            rect("A1:B2"),
            "AlgOut10",
            rect("A1:A2"),
            "AlgOut10",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut10", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut10", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg10", rect("A1:B2"), "AlgOut10", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg10", rect("A1:B2"), "AlgOut10", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg10", rect("A1:B2"), "AlgOut10", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg10", (r, 6u16), (r as f64) * 12.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg10", rect("F1:F4"), "AlgOut10", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_11() {
    let mut wb = WorkbookEngine::new("Alg11");
    wb.add_sheet("AlgOut11");
    wb.set("Alg11", "A1", 26.0).unwrap();
    wb.set("Alg11", "B1", 1.0).unwrap();
    wb.set("Alg11", "A2", 1.0).unwrap();
    wb.set("Alg11", "B2", 39.0).unwrap();

    wb.set("Alg11", "D1", 5.0).unwrap();
    wb.set("Alg11", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg11",
            rect("A1:B2"),
            "Alg11",
            rect("D1:D2"),
            "AlgOut11",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut11", "A1", 140.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg11",
            rect("A1:B2"),
            "AlgOut11",
            rect("A1:A2"),
            "AlgOut11",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut11", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut11", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg11", rect("A1:B2"), "AlgOut11", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg11", rect("A1:B2"), "AlgOut11", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg11", rect("A1:B2"), "AlgOut11", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg11", (r, 6u16), (r as f64) * 13.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg11", rect("F1:F4"), "AlgOut11", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_12() {
    let mut wb = WorkbookEngine::new("Alg12");
    wb.add_sheet("AlgOut12");
    wb.set("Alg12", "A1", 28.0).unwrap();
    wb.set("Alg12", "B1", 1.0).unwrap();
    wb.set("Alg12", "A2", 1.0).unwrap();
    wb.set("Alg12", "B2", 42.0).unwrap();

    wb.set("Alg12", "D1", 5.0).unwrap();
    wb.set("Alg12", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg12",
            rect("A1:B2"),
            "Alg12",
            rect("D1:D2"),
            "AlgOut12",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut12", "A1", 150.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg12",
            rect("A1:B2"),
            "AlgOut12",
            rect("A1:A2"),
            "AlgOut12",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut12", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut12", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg12", rect("A1:B2"), "AlgOut12", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg12", rect("A1:B2"), "AlgOut12", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg12", rect("A1:B2"), "AlgOut12", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg12", (r, 6u16), (r as f64) * 14.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg12", rect("F1:F4"), "AlgOut12", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_13() {
    let mut wb = WorkbookEngine::new("Alg13");
    wb.add_sheet("AlgOut13");
    wb.set("Alg13", "A1", 30.0).unwrap();
    wb.set("Alg13", "B1", 1.0).unwrap();
    wb.set("Alg13", "A2", 1.0).unwrap();
    wb.set("Alg13", "B2", 45.0).unwrap();

    wb.set("Alg13", "D1", 5.0).unwrap();
    wb.set("Alg13", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg13",
            rect("A1:B2"),
            "Alg13",
            rect("D1:D2"),
            "AlgOut13",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut13", "A1", 160.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg13",
            rect("A1:B2"),
            "AlgOut13",
            rect("A1:A2"),
            "AlgOut13",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut13", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut13", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg13", rect("A1:B2"), "AlgOut13", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg13", rect("A1:B2"), "AlgOut13", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg13", rect("A1:B2"), "AlgOut13", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg13", (r, 6u16), (r as f64) * 15.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg13", rect("F1:F4"), "AlgOut13", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_14() {
    let mut wb = WorkbookEngine::new("Alg14");
    wb.add_sheet("AlgOut14");
    wb.set("Alg14", "A1", 32.0).unwrap();
    wb.set("Alg14", "B1", 1.0).unwrap();
    wb.set("Alg14", "A2", 1.0).unwrap();
    wb.set("Alg14", "B2", 48.0).unwrap();

    wb.set("Alg14", "D1", 5.0).unwrap();
    wb.set("Alg14", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg14",
            rect("A1:B2"),
            "Alg14",
            rect("D1:D2"),
            "AlgOut14",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut14", "A1", 170.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg14",
            rect("A1:B2"),
            "AlgOut14",
            rect("A1:A2"),
            "AlgOut14",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut14", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut14", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg14", rect("A1:B2"), "AlgOut14", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg14", rect("A1:B2"), "AlgOut14", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg14", rect("A1:B2"), "AlgOut14", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg14", (r, 6u16), (r as f64) * 16.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg14", rect("F1:F4"), "AlgOut14", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_15() {
    let mut wb = WorkbookEngine::new("Alg15");
    wb.add_sheet("AlgOut15");
    wb.set("Alg15", "A1", 34.0).unwrap();
    wb.set("Alg15", "B1", 1.0).unwrap();
    wb.set("Alg15", "A2", 1.0).unwrap();
    wb.set("Alg15", "B2", 51.0).unwrap();

    wb.set("Alg15", "D1", 5.0).unwrap();
    wb.set("Alg15", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg15",
            rect("A1:B2"),
            "Alg15",
            rect("D1:D2"),
            "AlgOut15",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut15", "A1", 180.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg15",
            rect("A1:B2"),
            "AlgOut15",
            rect("A1:A2"),
            "AlgOut15",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut15", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut15", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg15", rect("A1:B2"), "AlgOut15", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg15", rect("A1:B2"), "AlgOut15", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg15", rect("A1:B2"), "AlgOut15", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg15", (r, 6u16), (r as f64) * 17.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg15", rect("F1:F4"), "AlgOut15", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_16() {
    let mut wb = WorkbookEngine::new("Alg16");
    wb.add_sheet("AlgOut16");
    wb.set("Alg16", "A1", 36.0).unwrap();
    wb.set("Alg16", "B1", 1.0).unwrap();
    wb.set("Alg16", "A2", 1.0).unwrap();
    wb.set("Alg16", "B2", 54.0).unwrap();

    wb.set("Alg16", "D1", 5.0).unwrap();
    wb.set("Alg16", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg16",
            rect("A1:B2"),
            "Alg16",
            rect("D1:D2"),
            "AlgOut16",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut16", "A1", 190.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg16",
            rect("A1:B2"),
            "AlgOut16",
            rect("A1:A2"),
            "AlgOut16",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut16", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut16", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg16", rect("A1:B2"), "AlgOut16", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg16", rect("A1:B2"), "AlgOut16", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg16", rect("A1:B2"), "AlgOut16", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg16", (r, 6u16), (r as f64) * 18.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg16", rect("F1:F4"), "AlgOut16", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_17() {
    let mut wb = WorkbookEngine::new("Alg17");
    wb.add_sheet("AlgOut17");
    wb.set("Alg17", "A1", 38.0).unwrap();
    wb.set("Alg17", "B1", 1.0).unwrap();
    wb.set("Alg17", "A2", 1.0).unwrap();
    wb.set("Alg17", "B2", 57.0).unwrap();

    wb.set("Alg17", "D1", 5.0).unwrap();
    wb.set("Alg17", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg17",
            rect("A1:B2"),
            "Alg17",
            rect("D1:D2"),
            "AlgOut17",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut17", "A1", 200.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg17",
            rect("A1:B2"),
            "AlgOut17",
            rect("A1:A2"),
            "AlgOut17",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut17", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut17", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg17", rect("A1:B2"), "AlgOut17", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg17", rect("A1:B2"), "AlgOut17", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg17", rect("A1:B2"), "AlgOut17", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg17", (r, 6u16), (r as f64) * 19.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg17", rect("F1:F4"), "AlgOut17", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_18() {
    let mut wb = WorkbookEngine::new("Alg18");
    wb.add_sheet("AlgOut18");
    wb.set("Alg18", "A1", 40.0).unwrap();
    wb.set("Alg18", "B1", 1.0).unwrap();
    wb.set("Alg18", "A2", 1.0).unwrap();
    wb.set("Alg18", "B2", 60.0).unwrap();

    wb.set("Alg18", "D1", 5.0).unwrap();
    wb.set("Alg18", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg18",
            rect("A1:B2"),
            "Alg18",
            rect("D1:D2"),
            "AlgOut18",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut18", "A1", 210.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg18",
            rect("A1:B2"),
            "AlgOut18",
            rect("A1:A2"),
            "AlgOut18",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut18", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut18", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg18", rect("A1:B2"), "AlgOut18", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg18", rect("A1:B2"), "AlgOut18", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg18", rect("A1:B2"), "AlgOut18", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg18", (r, 6u16), (r as f64) * 20.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg18", rect("F1:F4"), "AlgOut18", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_19() {
    let mut wb = WorkbookEngine::new("Alg19");
    wb.add_sheet("AlgOut19");
    wb.set("Alg19", "A1", 42.0).unwrap();
    wb.set("Alg19", "B1", 1.0).unwrap();
    wb.set("Alg19", "A2", 1.0).unwrap();
    wb.set("Alg19", "B2", 63.0).unwrap();

    wb.set("Alg19", "D1", 5.0).unwrap();
    wb.set("Alg19", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg19",
            rect("A1:B2"),
            "Alg19",
            rect("D1:D2"),
            "AlgOut19",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut19", "A1", 220.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg19",
            rect("A1:B2"),
            "AlgOut19",
            rect("A1:A2"),
            "AlgOut19",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut19", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut19", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg19", rect("A1:B2"), "AlgOut19", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg19", rect("A1:B2"), "AlgOut19", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg19", rect("A1:B2"), "AlgOut19", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg19", (r, 6u16), (r as f64) * 21.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg19", rect("F1:F4"), "AlgOut19", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}

#[test]
fn sheet_matrix_ops_and_wire_macro_pipeline_case_20() {
    let mut wb = WorkbookEngine::new("Alg20");
    wb.add_sheet("AlgOut20");
    wb.set("Alg20", "A1", 44.0).unwrap();
    wb.set("Alg20", "B1", 1.0).unwrap();
    wb.set("Alg20", "A2", 1.0).unwrap();
    wb.set("Alg20", "B2", 66.0).unwrap();

    wb.set("Alg20", "D1", 5.0).unwrap();
    wb.set("Alg20", "D2", 10.0).unwrap();

    let prod_r = wb
        .matrix_multiply_ranges_to_sheet(
            "Alg20",
            rect("A1:B2"),
            "Alg20",
            rect("D1:D2"),
            "AlgOut20",
            addr("A1"),
        )
        .unwrap();
    assert_eq!(prod_r, rect("A1:A2"));
    assert_num(&wb, "AlgOut20", "A1", 230.0, 1e-8);

    let lu_r = wb
        .matrix_lu_solve_to_sheet(
            "Alg20",
            rect("A1:B2"),
            "AlgOut20",
            rect("A1:A2"),
            "AlgOut20",
            addr("C1"),
        )
        .unwrap();
    assert_eq!(lu_r, rect("C1:C2"));
    assert_num(&wb, "AlgOut20", "C1", 5.0, 1e-7);
    assert_num(&wb, "AlgOut20", "C2", 10.0, 1e-7);

    let (q_r, r_r) = wb
        .matrix_qr_decompose_to_sheet("Alg20", rect("A1:B2"), "AlgOut20", addr("E1"), addr("H1"))
        .unwrap();
    assert_eq!(q_r, rect("E1:F2"));
    assert_eq!(r_r, rect("H1:I2"));

    let chol_r = wb
        .matrix_cholesky_to_sheet("Alg20", rect("A1:B2"), "AlgOut20", addr("E4"))
        .unwrap();
    assert_eq!(chol_r, rect("E4:F5"));

    let (_, eig) = wb
        .matrix_symmetric_eigen_to_sheet("Alg20", rect("A1:B2"), "AlgOut20", addr("H4"))
        .unwrap();
    assert_eq!(eig.eigenvalues.len(), 2);

    for r in 1u32..=4 {
        wb.set("Alg20", (r, 6u16), (r as f64) * 22.0).unwrap();
    }
    let (fft_r, spec) = wb
        .radix2_fft_column_to_sheet("Alg20", rect("F1:F4"), "AlgOut20", addr("A6"), false)
        .unwrap();
    assert_eq!(fft_r.min_row, 6);
    assert_eq!(spec.len(), 4);
}
