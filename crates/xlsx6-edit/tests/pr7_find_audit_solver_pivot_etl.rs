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

use std::collections::BTreeSet;
use xlsx6_edit::find_replace::{damerau_levenshtein_distance, CompiledPattern};
use xlsx6_edit::goal_seek_stats::{compute_exponential_smoothing, compute_moving_average};
use xlsx6_edit::protection_audit::{
    ecma376_agile_sha256_password_digest, ecma376_legacy_password_hash, sha256_digest,
};
use xlsx6_edit::{
    CalculatedPivotField, CellInput, CellNote, CellProtectionFlags, ColumnParseFormat,
    ComputedColExpr, ConstraintRelation, DataColumnType, DataValidationRule, EtlStep,
    FillNullDirection, FindQuery, Formula, GoToSpecialKind, GoalSeekOptions, PivotAxisField,
    PivotBaseItem, PivotSlicerSpec, PivotSource, PivotSummaryFn, PivotTableSpec, PivotValueField,
    ProtectedEditRange, QueryDataFrame, RowFilterPredicate, ScenarioCellEntry, ScenarioSpec,
    SearchScope, SheetProtectionSpec, ShowValuesAs, SolverConstraintSpec, SolverObjectiveKind,
    SolverStatus, SolverVariableSpec, SpreadsheetSolverModel, TextCaseTransform, TextSplitMode,
    TextToColumnsSpec, ValueTypeMask, VariableDomain, WorkbookAuditIssueKind, WorkbookEngine,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellIsOperator, CellRect, CellValue, CfRule, CfRuleKind,
    ConditionalFormattingBlock, DxfSpec, Sqref, Style,
};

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

fn default_sheet_protection() -> SheetProtectionSpec {
    SheetProtectionSpec {
        enabled: true,
        legacy_password_hash: None,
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
        sort: false,
        auto_filter: false,
        pivot_tables: false,
        objects: true,
        scenarios: true,
        allow_edit_ranges: Vec::new(),
    }
}

#[test]
fn regex_nfa_capture_groups_wildcards_fuzzy_levenshtein_and_replace_all() {
    let pat = CompiledPattern::compile(r"^INV-(\d+)-([A-Z]+)$", true).unwrap();
    let m = pat.find_first("INV-2026-KR").unwrap();
    assert_eq!((m.start, m.end), (0, 11));
    assert!(m.captures.len() >= 2);
    assert_eq!(damerau_levenshtein_distance("Revenue", "Revnue", true), 1);
    assert_eq!(damerau_levenshtein_distance("recieve", "receive", false), 1);

    let mut wb = WorkbookEngine::new("Search");
    wb.set("Search", "A1", "INV-101-US").unwrap();
    wb.set("Search", "A2", "INV-202-KR").unwrap();
    wb.set("Search", "A3", " Cost*Item? ").unwrap();
    wb.set("Search", "B1", Formula("=SUM(C1:C5)")).unwrap();
    wb.set_cell_note("Search", "B1", CellNote::plain("QA", "Check ledger_v1"))
        .unwrap();

    let q_wild = FindQuery::new("*Cost~*Item~?*", SearchScope::Workbook).wildcard();
    let hits_w = wb.find_all(&q_wild).unwrap();
    assert_eq!(hits_w.len(), 1);
    assert_eq!(hits_w[0].addr, addr("A3"));

    let q_note = FindQuery::new("ledger_v1", SearchScope::Workbook).in_notes();
    assert_eq!(wb.find_all(&q_note).unwrap().len(), 1);

    let q_re = FindQuery::new(r"INV-(\d+)-([A-Z]+)", SearchScope::Workbook).regex();
    let rep = wb.replace_all(&q_re, "$2#$1", true).unwrap();
    assert_eq!(rep.cells_modified, 2);
    assert_eq!(
        wb.get("Search", "A1").unwrap(),
        CellValue::Text("US#101".to_owned())
    );
    assert_eq!(
        wb.get("Search", "A2").unwrap(),
        CellValue::Text("KR#202".to_owned())
    );

    let q_form = FindQuery::new("SUM", SearchScope::Workbook).in_formulas();
    let first = wb.find_next(&q_form, None).unwrap().unwrap();
    assert_eq!(first.addr, addr("B1"));
    assert!(wb
        .find_previous(&q_form, Some((first.sheet, addr("B2"))))
        .unwrap()
        .is_some());

    let fuzzy = wb.fuzzy_find_cells(SearchScope::Workbook, "US#109", 1, false);
    assert!(!fuzzy.is_empty());
    assert_eq!(fuzzy[0].addr, addr("A1"));
}

#[test]
fn go_to_special_all_twelve_selectors_identify_exact_coordinates() {
    let mut wb = WorkbookEngine::new("Special");
    let sid = wb.sheet_id("Special").unwrap();
    wb.set("Special", "A1", 10.0).unwrap();
    wb.set("Special", "B1", 10.0).unwrap();
    wb.set("Special", "C1", 99.0).unwrap();
    wb.set("Special", "A2", "Label").unwrap();
    wb.set("Special", "C2", Formula("=A1*2")).unwrap();
    wb.set("Special", "D2", Formula("=1/0")).unwrap();
    wb.set_cell_note("Special", "A2", CellNote::plain("Dev", "Tag"))
        .unwrap();
    wb.add_data_validation(
        "Special",
        DataValidationRule::list(Sqref::from_sqref_str("B3:B3").unwrap(), "Yes,No"),
    )
    .unwrap();
    let dxf = wb.register_dxf(DxfSpec::new().with_bold(true));
    wb.add_conditional_formatting(
        "Special",
        ConditionalFormattingBlock::new(
            Sqref::from_sqref_str("A1:A1").unwrap(),
            vec![CfRule::new(
                1,
                CfRuleKind::CellIs {
                    operator: CellIsOperator::GreaterThan,
                    formulas: vec!["5".to_owned()],
                },
                Some(dxf),
            )],
        ),
    )
    .unwrap();
    wb.merge_and_style_rect(
        sid,
        rect("E1:F1"),
        CellInput::Value(CellValue::Text("M".to_owned())),
        &Style::default(),
    )
    .unwrap();
    wb.set("Special", "A5", 1.0).unwrap();
    wb.set("Special", "A6", 2.0).unwrap();
    wb.set("Special", "G5", Formula("=A5:A6*10")).unwrap();
    wb.set_row_hidden("Special", 4, true).unwrap();

    let scope = Some(rect("A1:G6"));
    let all_mask = ValueTypeMask {
        numbers: true,
        text: true,
        logicals: true,
        errors: true,
    };
    let err_mask = ValueTypeMask {
        numbers: false,
        text: false,
        logicals: false,
        errors: true,
    };

    assert!(wb
        .go_to_special("Special", Some(rect("A1:B2")), GoToSpecialKind::Blanks)
        .unwrap()
        .contains(&addr("B2")));
    assert!(wb
        .go_to_special("Special", scope, GoToSpecialKind::Constants(all_mask))
        .unwrap()
        .contains(&addr("A1")));
    assert_eq!(
        wb.go_to_special("Special", scope, GoToSpecialKind::Formulas(err_mask))
            .unwrap(),
        vec![addr("D2")]
    );
    assert_eq!(
        wb.go_to_special("Special", scope, GoToSpecialKind::Notes)
            .unwrap(),
        vec![addr("A2")]
    );
    assert_eq!(
        wb.go_to_special("Special", scope, GoToSpecialKind::ConditionalFormats)
            .unwrap(),
        vec![addr("A1")]
    );
    assert_eq!(
        wb.go_to_special("Special", scope, GoToSpecialKind::DataValidations)
            .unwrap(),
        vec![addr("B3")]
    );
    let vis = wb
        .go_to_special(
            "Special",
            Some(rect("A3:A5")),
            GoToSpecialKind::VisibleCellsOnly,
        )
        .unwrap();
    assert!(!vis.contains(&addr("A4")));
    assert_eq!(
        wb.go_to_special(
            "Special",
            Some(rect("A1:C1")),
            GoToSpecialKind::RowDifferences { comparison_col: 1 }
        )
        .unwrap(),
        vec![addr("C1")]
    );
    assert!(!wb
        .go_to_special(
            "Special",
            Some(rect("A1:A2")),
            GoToSpecialKind::ColumnDifferences { comparison_row: 1 }
        )
        .unwrap()
        .is_empty());
    assert!(!wb
        .go_to_special("Special", None, GoToSpecialKind::LastCell)
        .unwrap()
        .is_empty());
    assert!(wb
        .go_to_special("Special", scope, GoToSpecialKind::MergedCells)
        .unwrap()
        .contains(&addr("E1")));
    assert!(wb
        .go_to_special("Special", scope, GoToSpecialKind::SpillRanges)
        .unwrap()
        .contains(&addr("G5")));
}

#[test]
fn protection_sha256_fips180_xor16_sheet_lock_ranges_and_workbook_structure() {
    let abc = sha256_digest(b"abc");
    let hex: String = abc.iter().map(|b| format!("{:02x}", b)).collect();
    assert_eq!(
        hex,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let h1 = ecma376_legacy_password_hash("SpreadsheetEngine!");
    assert_ne!(h1, 0);
    assert_eq!(h1, ecma376_legacy_password_hash("SpreadsheetEngine!"));
    let d1 = ecma376_agile_sha256_password_digest("Pass123", b"salt_bytes_16___", 1000);
    let d2 = ecma376_agile_sha256_password_digest("Pass123", b"salt_bytes_16___", 1000);
    assert_eq!(d1, d2);

    let mut wb = WorkbookEngine::new("VaultSheet");
    let sid = wb.sheet_id("VaultSheet").unwrap();
    wb.set_range_protection_flags(
        "VaultSheet",
        rect("B2:B4"),
        CellProtectionFlags {
            locked: false,
            formula_hidden: false,
        },
    )
    .unwrap();
    let mut spec = default_sheet_protection();
    spec.allow_edit_ranges.push(ProtectedEditRange {
        title: "OpenZone".to_owned(),
        rect: rect("D1:D3"),
        password_hash_xor16: None,
    });
    wb.protect_sheet("VaultSheet", spec, Some("TopSecret"))
        .unwrap();
    assert!(wb.is_sheet_protected("VaultSheet").unwrap());
    assert!(wb.verify_sheet_cell_write_allowed(sid, addr("A1")).is_err());
    assert!(wb.verify_sheet_cell_write_allowed(sid, addr("B3")).is_ok());
    assert!(wb.verify_sheet_cell_write_allowed(sid, addr("D2")).is_ok());

    assert!(wb.unprotect_sheet("VaultSheet", Some("WrongPass")).is_err());
    wb.unprotect_sheet("VaultSheet", Some("TopSecret")).unwrap();
    assert!(!wb.is_sheet_protected("VaultSheet").unwrap());

    wb.protect_workbook_structure(true, false, Some("StructKey"))
        .unwrap();
    assert!(wb.is_workbook_structure_protected());
    assert!(wb.unprotect_workbook_structure(Some("BadKey")).is_err());
    wb.unprotect_workbook_structure(Some("StructKey")).unwrap();
    assert!(!wb.is_workbook_structure_protected());
}

#[test]
fn formula_auditing_precedents_dependents_tarjan_cycles_step_tree_and_health() {
    let mut wb = WorkbookEngine::new("Audit");
    wb.set("Audit", "A1", 10.0).unwrap();
    wb.set("Audit", "A2", 20.0).unwrap();
    wb.set("Audit", "B1", Formula("=A1+A2")).unwrap();
    wb.set("Audit", "C1", Formula("=B1*3")).unwrap();
    wb.set("Audit", "D1", "456.78").unwrap();
    wb.set("Audit", "E1", Formula("=1/0")).unwrap();

    assert_eq!(wb.trace_direct_precedents("Audit", "B1").unwrap().len(), 2);
    assert_eq!(wb.trace_all_precedents("Audit", "C1").unwrap().len(), 3);
    assert_eq!(wb.trace_direct_dependents("Audit", "A1").unwrap().len(), 1);
    assert_eq!(wb.trace_all_dependents("Audit", "A1").unwrap().len(), 2);

    let tree = wb
        .evaluate_formula_step_tree("Audit", "C1")
        .unwrap()
        .unwrap();
    assert_eq!(tree.evaluated, CellValue::Number(90.0));
    assert!(!tree.children.is_empty());

    let health = wb.audit_workbook_health();
    assert!(health.total_error_cells >= 1);
    assert!(health.issues.iter().any(|i| matches!(
        i.kind,
        WorkbookAuditIssueKind::ErrorCell(CalcError::DivZero)
    )));

    wb.set("Audit", "G1", Formula("=G2+1")).unwrap();
    wb.set("Audit", "G2", Formula("=G1+1")).unwrap();
    let cycles = wb.detect_circular_reference_cycles();
    assert!(!cycles.is_empty());
}

#[test]
fn data_cleanup_dedup_trim_case_text_to_columns_and_flash_fill() {
    let mut wb = WorkbookEngine::new("Clean");
    wb.set("Clean", "A1", "Email").unwrap();
    wb.set("Clean", "A2", "a@x.io").unwrap();
    wb.set("Clean", "A3", "b@x.io").unwrap();
    wb.set("Clean", "A4", "a@x.io").unwrap();
    let dedup = wb
        .remove_duplicates_in_range("Clean", rect("A1:A4"), true, &[1])
        .unwrap();
    assert_eq!(dedup.duplicate_rows_removed, 1);
    assert_eq!(dedup.unique_rows_remaining, 2);

    wb.set("Clean", "C1", "   hello   world \u{0007} ").unwrap();
    assert_eq!(wb.trim_and_clean_range("Clean", rect("C1:C1")).unwrap(), 1);
    assert_eq!(
        wb.get("Clean", "C1").unwrap(),
        CellValue::Text("hello world".to_owned())
    );

    wb.change_text_case_range("Clean", rect("C1:C1"), TextCaseTransform::ProperTitle)
        .unwrap();
    assert_eq!(
        wb.get("Clean", "C1").unwrap(),
        CellValue::Text("Hello World".to_owned())
    );
    wb.change_text_case_range("Clean", rect("C1:C1"), TextCaseTransform::Upper)
        .unwrap();
    assert_eq!(
        wb.get("Clean", "C1").unwrap(),
        CellValue::Text("HELLO WORLD".to_owned())
    );

    wb.set("Clean", "E1", "2026-05-14|Seoul|1500").unwrap();
    wb.set("Clean", "E2", "2026-06-20|Busan|2300").unwrap();
    let split_rect = wb
        .text_to_columns(
            "Clean",
            rect("E1:E2"),
            Some(addr("G1")),
            &TextToColumnsSpec {
                mode: TextSplitMode::Delimited {
                    delimiters: vec!['|'],
                    treat_consecutive_as_one: false,
                    text_qualifier: Some('"'),
                },
                column_formats: vec![
                    ColumnParseFormat::DateYmd,
                    ColumnParseFormat::Text,
                    ColumnParseFormat::General,
                ],
            },
        )
        .unwrap();
    assert_eq!(split_rect, rect("G1:I2"));
    assert_eq!(
        wb.get("Clean", "H2").unwrap(),
        CellValue::Text("Busan".to_owned())
    );
    assert_num(&wb, "Clean", "I2", 2300.0, 1e-9);

    wb.set("Clean", "K1", "ada lovelace").unwrap();
    wb.set("Clean", "L1", "ADA").unwrap();
    wb.set("Clean", "K2", "grace hopper").unwrap();
    wb.set("Clean", "L2", "GRACE").unwrap();
    wb.set("Clean", "K3", "alan turing").unwrap();
    wb.set("Clean", "K4", "ken thompson").unwrap();
    let filled = wb.flash_fill_column("Clean", 11, 12, 1, 4).unwrap();
    assert_eq!(filled, 2);
    assert_eq!(
        wb.get("Clean", "L3").unwrap(),
        CellValue::Text("ALAN".to_owned())
    );
    assert_eq!(
        wb.get("Clean", "L4").unwrap(),
        CellValue::Text("KEN".to_owned())
    );
}

#[test]
fn goal_seek_data_tables_1d_2d_and_scenarios_summary_sheet() {
    let mut wb = WorkbookEngine::new("WhatIf");
    let sid = wb.sheet_id("WhatIf").unwrap();
    wb.set("WhatIf", "B1", 5.0).unwrap();
    wb.set("WhatIf", "B2", Formula("=B1^3 + 2*B1")).unwrap();
    let rep = wb
        .goal_seek(
            "WhatIf",
            "B2",
            135.0,
            "WhatIf",
            "B1",
            GoalSeekOptions {
                max_iterations: 80,
                tolerance: 1e-8,
                initial_step: 0.5,
                lower_bound: Some(0.0),
                upper_bound: Some(20.0),
                commit_solution: true,
            },
        )
        .unwrap();
    assert!(rep.converged);
    assert_num(&wb, "WhatIf", "B2", 135.0, 1e-5);

    wb.set("WhatIf", "D1", 10.0).unwrap();
    wb.set("WhatIf", "D2", 3.0).unwrap();
    wb.set("WhatIf", "D3", Formula("=D1*D2")).unwrap();
    let dt1 = wb
        .evaluate_data_table_1d("WhatIf", "D1", &[2.0, 4.0, 6.0], &[(sid, addr("D3"))])
        .unwrap();
    assert_eq!(dt1.formula_outputs[0][0], CellValue::Number(6.0));
    assert_eq!(dt1.formula_outputs[2][0], CellValue::Number(18.0));

    wb.set("WhatIf", "F5", Formula("=D1+D2")).unwrap();
    wb.set("WhatIf", "G5", 100.0).unwrap();
    wb.set("WhatIf", "H5", 200.0).unwrap();
    wb.set("WhatIf", "F6", 1.0).unwrap();
    wb.set("WhatIf", "F7", 2.0).unwrap();
    wb.materialize_data_table_2d("WhatIf", rect("F5:H7"), "D1", "D2")
        .unwrap();
    assert_num(&wb, "WhatIf", "G6", 101.0, 1e-9);
    assert_num(&wb, "WhatIf", "H7", 202.0, 1e-9);

    wb.upsert_scenario(ScenarioSpec {
        name: "Bull".to_owned(),
        author: "CFO".to_owned(),
        comment: "Upside".to_owned(),
        locked: false,
        hidden: false,
        changing_cells: vec![
            ScenarioCellEntry {
                sheet: sid,
                addr: addr("D1"),
                value: CellValue::Number(50.0),
            },
            ScenarioCellEntry {
                sheet: sid,
                addr: addr("D2"),
                value: CellValue::Number(4.0),
            },
        ],
    })
    .unwrap();
    wb.upsert_scenario(ScenarioSpec {
        name: "Bear".to_owned(),
        author: "CFO".to_owned(),
        comment: "Downside".to_owned(),
        locked: false,
        hidden: false,
        changing_cells: vec![
            ScenarioCellEntry {
                sheet: sid,
                addr: addr("D1"),
                value: CellValue::Number(20.0),
            },
            ScenarioCellEntry {
                sheet: sid,
                addr: addr("D2"),
                value: CellValue::Number(2.0),
            },
        ],
    })
    .unwrap();
    wb.apply_scenario("Bull").unwrap();
    assert_num(&wb, "WhatIf", "D3", 200.0, 1e-9);
    let sum_sid = wb
        .generate_scenario_summary_sheet("Scenario Summary", &[(sid, addr("D3"))])
        .unwrap();
    assert!(sum_sid.0 >= 1);
    assert!(wb.delete_scenario("Bear").unwrap());
}

#[test]
fn simplex_linear_programming_nelder_mead_and_stats_pack() {
    let mut wb = WorkbookEngine::new("Opt");
    let sid = wb.sheet_id("Opt").unwrap();
    wb.set("Opt", "A1", 1.0).unwrap();
    wb.set("Opt", "A2", 1.0).unwrap();
    wb.set("Opt", "B1", Formula("=3*A1 + 5*A2")).unwrap();
    wb.set("Opt", "C1", Formula("=A1")).unwrap();
    wb.set("Opt", "C2", Formula("=2*A2")).unwrap();
    wb.set("Opt", "C3", Formula("=3*A1 + 2*A2")).unwrap();

    let lp_model = SpreadsheetSolverModel {
        objective_sheet: sid,
        objective_addr: addr("B1"),
        objective_kind: SolverObjectiveKind::Maximize,
        variables: vec![
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A1"),
                domain: VariableDomain::NonNegative,
                lower_bound: Some(0.0),
                upper_bound: None,
            },
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A2"),
                domain: VariableDomain::NonNegative,
                lower_bound: Some(0.0),
                upper_bound: None,
            },
        ],
        constraints: vec![
            SolverConstraintSpec {
                lhs_sheet: sid,
                lhs_addr: addr("C1"),
                relation: ConstraintRelation::LessEqual,
                rhs_constant: Some(4.0),
                rhs_cell: None,
            },
            SolverConstraintSpec {
                lhs_sheet: sid,
                lhs_addr: addr("C2"),
                relation: ConstraintRelation::LessEqual,
                rhs_constant: Some(12.0),
                rhs_cell: None,
            },
            SolverConstraintSpec {
                lhs_sheet: sid,
                lhs_addr: addr("C3"),
                relation: ConstraintRelation::LessEqual,
                rhs_constant: Some(18.0),
                rhs_cell: None,
            },
        ],
        max_iterations: 200,
        tolerance: 1e-8,
        commit_solution: true,
    };
    let lp_sol = wb.solve_spreadsheet_linear_model(&lp_model).unwrap();
    assert_eq!(lp_sol.status, SolverStatus::Optimal);
    assert!((lp_sol.objective_value - 36.0).abs() < 1e-5);
    assert_num(&wb, "Opt", "A1", 2.0, 1e-5);
    assert_num(&wb, "Opt", "A2", 6.0, 1e-5);

    wb.set("Opt", "E1", 0.0).unwrap();
    wb.set("Opt", "E2", 0.0).unwrap();
    wb.set("Opt", "F1", Formula("=(E1-3)^2 + (E2+2)^2 + 10"))
        .unwrap();
    let nm_model = SpreadsheetSolverModel {
        objective_sheet: sid,
        objective_addr: addr("F1"),
        objective_kind: SolverObjectiveKind::Minimize,
        variables: vec![
            SolverVariableSpec {
                sheet: sid,
                addr: addr("E1"),
                domain: VariableDomain::Continuous,
                lower_bound: Some(-10.0),
                upper_bound: Some(10.0),
            },
            SolverVariableSpec {
                sheet: sid,
                addr: addr("E2"),
                domain: VariableDomain::Continuous,
                lower_bound: Some(-10.0),
                upper_bound: Some(10.0),
            },
        ],
        constraints: Vec::new(),
        max_iterations: 500,
        tolerance: 1e-7,
        commit_solution: true,
    };
    let nm_sol = wb.solve_spreadsheet_nelder_mead(&nm_model).unwrap();
    assert!((nm_sol.objective_value - 10.0).abs() < 1e-3);

    wb.add_sheet("Stats");
    for (i, (x1, x2)) in [
        (1.0, 2.0),
        (2.0, 1.0),
        (3.0, 4.0),
        (4.0, 3.0),
        (5.0, 5.0),
        (6.0, 7.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        let y = 5.0 + 2.0 * x1 + 3.0 * x2;
        wb.set("Stats", (r, 1u16), *x1).unwrap();
        wb.set("Stats", (r, 2u16), *x2).unwrap();
        wb.set("Stats", (r, 3u16), y).unwrap();
    }
    wb.set("Stats", "A1", "X1").unwrap();
    wb.set("Stats", "B1", "X2").unwrap();
    wb.set("Stats", "C1", "Y").unwrap();

    let qs = wb
        .compute_selection_quick_stats("Stats", rect("A2:A7"), false)
        .unwrap();
    assert_eq!(qs.numeric_count, 6);
    assert!((qs.sum - 21.0).abs() < 1e-9);

    let desc = wb
        .compute_descriptive_statistics("Stats", rect("A2:A7"))
        .unwrap();
    assert!((desc.mean - 3.5).abs() < 1e-9);
    assert!((desc.median - 3.5).abs() < 1e-9);

    let (_, corr) = wb
        .compute_correlation_matrix("Stats", rect("A1:C7"), true)
        .unwrap();
    assert!((corr[0][0] - 1.0).abs() < 1e-9);
    let (_, cov) = wb
        .compute_covariance_matrix("Stats", rect("A1:C7"), true, true)
        .unwrap();
    assert!(cov[0][0] > 0.0);

    let ols = wb
        .compute_ols_multiple_regression("Stats", rect("C2:C7"), rect("A2:B7"), true)
        .unwrap();
    assert!((ols.r_squared - 1.0).abs() < 1e-9);
    assert!((ols.coefficients[0] - 5.0).abs() < 1e-7);
    assert!((ols.coefficients[1] - 2.0).abs() < 1e-7);
    assert!((ols.coefficients[2] - 3.0).abs() < 1e-7);

    let anova = wb
        .compute_anova_single_factor("Stats", rect("A1:C7"), true, true)
        .unwrap();
    assert_eq!(anova.groups_count, 3);
    assert!(anova.f_statistic > 1.0);

    let ma = compute_moving_average(&[10.0, 20.0, 30.0, 40.0], 2);
    assert_eq!(ma[0], None);
    assert_eq!(ma[1], Some(15.0));
    let es = compute_exponential_smoothing(&[10.0, 20.0, 30.0], 0.5);
    assert_eq!(es.len(), 3);
}

#[test]
fn olap_pivot_table_cube_calculated_fields_slicers_show_values_as_and_drill_down() {
    let mut wb = WorkbookEngine::new("Fact");
    let out_sid = wb.add_sheet("PivotOut");
    let fact_sid = wb.sheet_id("Fact").unwrap();

    wb.set("Fact", "A1", "Region").unwrap();
    wb.set("Fact", "B1", "Product").unwrap();
    wb.set("Fact", "C1", "Revenue").unwrap();
    wb.set("Fact", "D1", "Cost").unwrap();

    let records = [
        ("APAC", "Core", 500.0, 200.0),
        ("APAC", "Pro", 700.0, 250.0),
        ("EMEA", "Core", 400.0, 180.0),
        ("EMEA", "Pro", 600.0, 220.0),
        ("AMER", "Core", 900.0, 350.0),
        ("AMER", "Pro", 1100.0, 400.0),
    ];
    for (i, (reg, prod, rev, cost)) in records.iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Fact", (r, 1u16), *reg).unwrap();
        wb.set("Fact", (r, 2u16), *prod).unwrap();
        wb.set("Fact", (r, 3u16), *rev).unwrap();
        wb.set("Fact", (r, 4u16), *cost).unwrap();
    }

    let mut spec = PivotTableSpec::new(
        "SalesPivot",
        PivotSource::Range {
            sheet: fact_sid,
            rect: rect("A1:D7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Region"));
    spec.col_fields.push(PivotAxisField::new("Product"));
    spec.value_fields
        .push(PivotValueField::new("Revenue", PivotSummaryFn::Sum));
    let mut pct_vf = PivotValueField::new("Revenue", PivotSummaryFn::Sum);
    pct_vf.caption = Some("SharePct".to_owned());
    pct_vf.show_values_as = ShowValuesAs::PercentOfGrandTotal;
    spec.value_fields.push(pct_vf);
    spec.calculated_fields.push(CalculatedPivotField {
        name: "Profit".to_owned(),
        formula: "Revenue - Cost".to_owned(),
        num_fmt: None,
    });

    let (mat_rect, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(mat_rect.max_row >= 4);
    assert_eq!(cube.source_row_count, 6);
    assert!((cube.grand_total_values[0].unwrap() - 1800.0).abs() < 1e-9);
    assert!(
        (wb.query_pivot_data("SalesPivot", "Revenue", &[])
            .unwrap()
            .unwrap()
            - 4200.0)
            .abs()
            < 1e-9
    );

    let apac_core = wb
        .query_pivot_data(
            "SalesPivot",
            "Revenue",
            &[("Region", "APAC"), ("Product", "Core")],
        )
        .unwrap()
        .unwrap();
    assert!((apac_core - 500.0).abs() < 1e-9);

    let (_, drilled_rows) = wb
        .drill_down_pivot_to_sheet("SalesPivot", "DrillAPAC", &[("Region", "APAC")])
        .unwrap();
    assert_eq!(drilled_rows, 2);

    let mut active = BTreeSet::new();
    active.insert("APAC".to_owned());
    active.insert("AMER".to_owned());
    wb.upsert_pivot_slicer(PivotSlicerSpec {
        name: "RegSlicer".to_owned(),
        field_name: "Region".to_owned(),
        active_items: Some(active),
        linked_pivots: vec!["SalesPivot".to_owned()],
    })
    .unwrap();
    let _ = PivotBaseItem::Previous;
}

#[test]
fn power_query_etl_relational_pipeline_filter_fill_split_merge_unpivot_and_materialize() {
    let mut wb = WorkbookEngine::new("RawETL");
    wb.add_sheet("CleanETL");
    let csv = "Dept,Owner_Role,Q1,Q2\nEng,Alice-Lead,120,150\n,Bob-Staff,80,95\nSales,Cara-VP,210,240\nSales,Cara-VP,210,240";
    let frame = QueryDataFrame::from_delimited_csv(csv, ',', wb.locale(), wb.date_system());
    assert_eq!(frame.rows.len(), 4);

    let steps = vec![
        EtlStep::FillBlankCells {
            columns: vec!["Dept".to_owned()],
            direction: FillNullDirection::Down,
        },
        EtlStep::DistinctByColumns(vec!["Dept".to_owned(), "Owner_Role".to_owned()]),
        EtlStep::SplitColumnByDelimiter {
            column: "Owner_Role".to_owned(),
            delimiter: "-".to_owned(),
            new_names: vec!["Owner".to_owned(), "Role".to_owned()],
        },
        EtlStep::ChangeColumnTypes(vec![
            ("Q1".to_owned(), DataColumnType::Number),
            ("Q2".to_owned(), DataColumnType::Number),
        ]),
        EtlStep::FilterRows(RowFilterPredicate::GreaterOrEqual {
            col: "Q1".to_owned(),
            bound: 80.0,
        }),
        EtlStep::UnpivotColumns {
            id_columns: vec!["Dept".to_owned(), "Owner".to_owned(), "Role".to_owned()],
            attribute_col_name: "Quarter".to_owned(),
            value_col_name: "Amount".to_owned(),
        },
        EtlStep::MergeColumns {
            columns: vec!["Dept".to_owned(), "Quarter".to_owned()],
            separator: ":".to_owned(),
            output_name: "DeptQuarter".to_owned(),
        },
        EtlStep::SortRows(vec![("Amount".to_owned(), false)]),
    ];

    let (out_rect, out_df) = wb
        .execute_etl_pipeline_to_sheet(frame, &steps, "CleanETL", addr("A1"), Some("EtlResultTbl"))
        .unwrap();
    assert_eq!(out_df.rows.len(), 6);
    assert_eq!(out_rect.min_row, 1);
    assert_eq!(out_rect.max_row, 7);
    let _ = ComputedColExpr::Const(CellValue::Number(1.0));
}

#[test]
fn goal_seek_converges_on_poly_monotone_quadratic() {
    let mut wb = WorkbookEngine::new("GS");
    wb.set("GS", "B1", 2.0).unwrap();
    wb.set("GS", "B2", Formula("=B1^2 + 3*B1")).unwrap();
    let rep = wb
        .goal_seek(
            "GS",
            "B2",
            40.0,
            "GS",
            "B1",
            GoalSeekOptions {
                max_iterations: 100,
                tolerance: 1e-7,
                initial_step: 0.05,
                lower_bound: Some(0.01),
                upper_bound: Some(100.0),
                commit_solution: true,
            },
        )
        .unwrap();
    assert!(rep.converged, "goal seek failed: {:?}", rep);
    assert!(
        (rep.solution_input - 5.0).abs() < 1e-4,
        "got {}",
        rep.solution_input
    );
    assert_num(&wb, "GS", "B2", 40.0, 1e-4);
}

#[test]
fn goal_seek_converges_on_exp_compound_growth() {
    let mut wb = WorkbookEngine::new("GS");
    wb.set("GS", "B1", 0.05).unwrap();
    wb.set("GS", "B2", Formula("=100*(1+B1)^5")).unwrap();
    let rep = wb
        .goal_seek(
            "GS",
            "B2",
            161.051,
            "GS",
            "B1",
            GoalSeekOptions {
                max_iterations: 100,
                tolerance: 1e-7,
                initial_step: 0.05,
                lower_bound: Some(0.01),
                upper_bound: Some(100.0),
                commit_solution: true,
            },
        )
        .unwrap();
    assert!(rep.converged, "goal seek failed: {:?}", rep);
    assert!(
        (rep.solution_input - 0.10).abs() < 1e-4,
        "got {}",
        rep.solution_input
    );
    assert_num(&wb, "GS", "B2", 161.051, 1e-4);
}

#[test]
fn goal_seek_converges_on_log_natural_scale() {
    let mut wb = WorkbookEngine::new("GS");
    wb.set("GS", "B1", 2.0).unwrap();
    wb.set("GS", "B2", Formula("=50*LN(B1)")).unwrap();
    let rep = wb
        .goal_seek(
            "GS",
            "B2",
            115.12925465,
            "GS",
            "B1",
            GoalSeekOptions {
                max_iterations: 100,
                tolerance: 1e-7,
                initial_step: 0.05,
                lower_bound: Some(0.01),
                upper_bound: Some(100.0),
                commit_solution: true,
            },
        )
        .unwrap();
    assert!(rep.converged, "goal seek failed: {:?}", rep);
    assert!(
        (rep.solution_input - 10.0).abs() < 1e-4,
        "got {}",
        rep.solution_input
    );
    assert_num(&wb, "GS", "B2", 115.12925465, 1e-4);
}

#[test]
fn goal_seek_converges_on_rational_discount_curve() {
    let mut wb = WorkbookEngine::new("GS");
    wb.set("GS", "B1", 0.10).unwrap();
    wb.set("GS", "B2", Formula("=1000/(1+B1)")).unwrap();
    let rep = wb
        .goal_seek(
            "GS",
            "B2",
            800.0,
            "GS",
            "B1",
            GoalSeekOptions {
                max_iterations: 100,
                tolerance: 1e-7,
                initial_step: 0.05,
                lower_bound: Some(0.01),
                upper_bound: Some(100.0),
                commit_solution: true,
            },
        )
        .unwrap();
    assert!(rep.converged, "goal seek failed: {:?}", rep);
    assert!(
        (rep.solution_input - 0.25).abs() < 1e-4,
        "got {}",
        rep.solution_input
    );
    assert_num(&wb, "GS", "B2", 800.0, 1e-4);
}

#[test]
fn goal_seek_converges_on_sqrt_power_curve() {
    let mut wb = WorkbookEngine::new("GS");
    wb.set("GS", "B1", 9.0).unwrap();
    wb.set("GS", "B2", Formula("=SQRT(B1)*10")).unwrap();
    let rep = wb
        .goal_seek(
            "GS",
            "B2",
            50.0,
            "GS",
            "B1",
            GoalSeekOptions {
                max_iterations: 100,
                tolerance: 1e-7,
                initial_step: 0.05,
                lower_bound: Some(0.01),
                upper_bound: Some(100.0),
                commit_solution: true,
            },
        )
        .unwrap();
    assert!(rep.converged, "goal seek failed: {:?}", rep);
    assert!(
        (rep.solution_input - 25.0).abs() < 1e-4,
        "got {}",
        rep.solution_input
    );
    assert_num(&wb, "GS", "B2", 50.0, 1e-4);
}

#[test]
fn solver_branch_and_bound_mip_integer_cut_knapsack_1() {
    let mut wb = WorkbookEngine::new("MIP");
    let sid = wb.sheet_id("MIP").unwrap();
    wb.set("MIP", "A1", 0.0).unwrap();
    wb.set("MIP", "A2", 0.0).unwrap();
    wb.set("MIP", "B1", Formula("=7.0*A1 + 9.0*A2")).unwrap();
    wb.set("MIP", "C1", Formula("=4.0*A1 + 5.0*A2")).unwrap();

    let model = SpreadsheetSolverModel {
        objective_sheet: sid,
        objective_addr: addr("B1"),
        objective_kind: SolverObjectiveKind::Maximize,
        variables: vec![
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A1"),
                domain: VariableDomain::Integer,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A2"),
                domain: VariableDomain::Integer,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
        ],
        constraints: vec![SolverConstraintSpec {
            lhs_sheet: sid,
            lhs_addr: addr("C1"),
            relation: ConstraintRelation::LessEqual,
            rhs_constant: Some(21.0),
            rhs_cell: None,
        }],
        max_iterations: 400,
        tolerance: 1e-7,
        commit_solution: true,
    };
    let sol = wb.solve_spreadsheet_linear_model(&model).unwrap();
    assert_eq!(sol.status, SolverStatus::Optimal);
    assert!(
        (sol.objective_value - 37.0).abs() < 1e-5,
        "got {}",
        sol.objective_value
    );
    for &v in &sol.variable_values {
        assert!((v - v.round()).abs() < 1e-6);
    }
}

#[test]
fn solver_branch_and_bound_mip_integer_cut_knapsack_2() {
    let mut wb = WorkbookEngine::new("MIP");
    let sid = wb.sheet_id("MIP").unwrap();
    wb.set("MIP", "A1", 0.0).unwrap();
    wb.set("MIP", "A2", 0.0).unwrap();
    wb.set("MIP", "B1", Formula("=10.0*A1 + 6.0*A2")).unwrap();
    wb.set("MIP", "C1", Formula("=3.0*A1 + 2.0*A2")).unwrap();

    let model = SpreadsheetSolverModel {
        objective_sheet: sid,
        objective_addr: addr("B1"),
        objective_kind: SolverObjectiveKind::Maximize,
        variables: vec![
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A1"),
                domain: VariableDomain::Integer,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A2"),
                domain: VariableDomain::Integer,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
        ],
        constraints: vec![SolverConstraintSpec {
            lhs_sheet: sid,
            lhs_addr: addr("C1"),
            relation: ConstraintRelation::LessEqual,
            rhs_constant: Some(11.0),
            rhs_cell: None,
        }],
        max_iterations: 400,
        tolerance: 1e-7,
        commit_solution: true,
    };
    let sol = wb.solve_spreadsheet_linear_model(&model).unwrap();
    assert_eq!(sol.status, SolverStatus::Optimal);
    assert!(
        (sol.objective_value - 36.0).abs() < 1e-5,
        "got {}",
        sol.objective_value
    );
    for &v in &sol.variable_values {
        assert!((v - v.round()).abs() < 1e-6);
    }
}

#[test]
fn solver_branch_and_bound_mip_binary_selection_budget_1() {
    let mut wb = WorkbookEngine::new("MIP");
    let sid = wb.sheet_id("MIP").unwrap();
    wb.set("MIP", "A1", 0.0).unwrap();
    wb.set("MIP", "A2", 0.0).unwrap();
    wb.set("MIP", "B1", Formula("=15.0*A1 + 25.0*A2")).unwrap();
    wb.set("MIP", "C1", Formula("=4.0*A1 + 6.0*A2")).unwrap();

    let model = SpreadsheetSolverModel {
        objective_sheet: sid,
        objective_addr: addr("B1"),
        objective_kind: SolverObjectiveKind::Maximize,
        variables: vec![
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A1"),
                domain: VariableDomain::Binary,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A2"),
                domain: VariableDomain::Binary,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
        ],
        constraints: vec![SolverConstraintSpec {
            lhs_sheet: sid,
            lhs_addr: addr("C1"),
            relation: ConstraintRelation::LessEqual,
            rhs_constant: Some(7.0),
            rhs_cell: None,
        }],
        max_iterations: 400,
        tolerance: 1e-7,
        commit_solution: true,
    };
    let sol = wb.solve_spreadsheet_linear_model(&model).unwrap();
    assert_eq!(sol.status, SolverStatus::Optimal);
    assert!(
        (sol.objective_value - 25.0).abs() < 1e-5,
        "got {}",
        sol.objective_value
    );
    for &v in &sol.variable_values {
        assert!((v - v.round()).abs() < 1e-6);
    }
}

#[test]
fn solver_branch_and_bound_mip_binary_selection_budget_2() {
    let mut wb = WorkbookEngine::new("MIP");
    let sid = wb.sheet_id("MIP").unwrap();
    wb.set("MIP", "A1", 0.0).unwrap();
    wb.set("MIP", "A2", 0.0).unwrap();
    wb.set("MIP", "B1", Formula("=15.0*A1 + 25.0*A2")).unwrap();
    wb.set("MIP", "C1", Formula("=4.0*A1 + 6.0*A2")).unwrap();

    let model = SpreadsheetSolverModel {
        objective_sheet: sid,
        objective_addr: addr("B1"),
        objective_kind: SolverObjectiveKind::Maximize,
        variables: vec![
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A1"),
                domain: VariableDomain::Binary,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
            SolverVariableSpec {
                sheet: sid,
                addr: addr("A2"),
                domain: VariableDomain::Binary,
                lower_bound: Some(0.0),
                upper_bound: Some(10.0),
            },
        ],
        constraints: vec![SolverConstraintSpec {
            lhs_sheet: sid,
            lhs_addr: addr("C1"),
            relation: ConstraintRelation::LessEqual,
            rhs_constant: Some(10.0),
            rhs_cell: None,
        }],
        max_iterations: 400,
        tolerance: 1e-7,
        commit_solution: true,
    };
    let sol = wb.solve_spreadsheet_linear_model(&model).unwrap();
    assert_eq!(sol.status, SolverStatus::Optimal);
    assert!(
        (sol.objective_value - 40.0).abs() < 1e-5,
        "got {}",
        sol.objective_value
    );
    for &v in &sol.variable_values {
        assert!((v - v.round()).abs() < 1e-6);
    }
}

#[test]
fn pivot_aggregator_sum_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_sum",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::Sum));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 100.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_count_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_count",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::Count));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 4.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_average_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_average",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::Average));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 25.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_max_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_max",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::Max));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 40.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_min_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_min",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::Min));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 10.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_product_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_product",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::Product));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 240000.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_count_nums_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_count_nums",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::CountNums));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 4.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_stddev_sample_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_stddev_sample",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::StdDev));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 12.909944487358056).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_stddev_pop_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_stddev_pop",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::StdDevP));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 11.180339887498949).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_var_sample_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_var_sample",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::Var));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 166.66666666666666).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_aggregator_var_pop_matches_exact_statistical_definition() {
    let mut wb = WorkbookEngine::new("Src");
    let out_sid = wb.add_sheet("Out");
    let src_sid = wb.sheet_id("Src").unwrap();
    wb.set("Src", "A1", "Group").unwrap();
    wb.set("Src", "B1", "Val").unwrap();
    for (i, v) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
        let r = (i as u32) + 2;
        wb.set("Src", (r, 1u16), "G1").unwrap();
        wb.set("Src", (r, 2u16), *v).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "P_var_pop",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:B5"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Group"));
    spec.value_fields
        .push(PivotValueField::new("Val", PivotSummaryFn::VarP));
    let cube = wb.evaluate_pivot_cube(&spec).unwrap();
    let got = cube.rows[0].values[0].unwrap();
    assert!((got - 125.0).abs() < 1e-6, "got {}", got);
}

#[test]
fn pivot_show_values_as_normal_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_normal",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::Normal;
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_pct_grand_total_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_pct_grand_total",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::PercentOfGrandTotal;
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_pct_col_total_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_pct_col_total",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::PercentOfColumnTotal;
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_pct_row_total_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_pct_row_total",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::PercentOfRowTotal;
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_pct_parent_row_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_pct_parent_row",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::PercentOfParentRow;
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_running_total_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_running_total",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::RunningTotalIn {
        base_field: "Period".to_owned(),
    };
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_diff_from_prev_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_diff_from_prev",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::DifferenceFrom {
        base_field: "Period".to_owned(),
        base_item: PivotBaseItem::Previous,
    };
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_pct_diff_from_prev_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_pct_diff_from_prev",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::PercentDifferenceFrom {
        base_field: "Period".to_owned(),
        base_item: PivotBaseItem::Previous,
    };
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn pivot_show_values_as_index_relative_weight_evaluates_and_materializes_cleanly() {
    let mut wb = WorkbookEngine::new("CubeSrc");
    let out_sid = wb.add_sheet("CubeOut");
    let src_sid = wb.sheet_id("CubeSrc").unwrap();
    wb.set("CubeSrc", "A1", "Period").unwrap();
    wb.set("CubeSrc", "B1", "Line").unwrap();
    wb.set("CubeSrc", "C1", "Sales").unwrap();
    for (i, (p, l, s)) in [
        ("P1", "HW", 100.0),
        ("P1", "SW", 300.0),
        ("P2", "HW", 150.0),
        ("P2", "SW", 450.0),
        ("P3", "HW", 250.0),
        ("P3", "SW", 750.0),
    ]
    .iter()
    .enumerate()
    {
        let r = (i as u32) + 2;
        wb.set("CubeSrc", (r, 1u16), *p).unwrap();
        wb.set("CubeSrc", (r, 2u16), *l).unwrap();
        wb.set("CubeSrc", (r, 3u16), *s).unwrap();
    }
    let mut spec = PivotTableSpec::new(
        "Show_index_relative_weight",
        PivotSource::Range {
            sheet: src_sid,
            rect: rect("A1:C7"),
        },
        out_sid,
        addr("A1"),
    );
    spec.row_fields.push(PivotAxisField::new("Period"));
    spec.col_fields.push(PivotAxisField::new("Line"));
    let mut vf = PivotValueField::new("Sales", PivotSummaryFn::Sum);
    vf.show_values_as = ShowValuesAs::Index;
    spec.value_fields.push(vf);
    let (r_out, cube) = wb.materialize_pivot_to_sheet(spec).unwrap();
    assert!(r_out.max_row >= 4);
    assert_eq!(cube.rows.len(), 3);
}

#[test]
fn end_to_end_audit_replace_protect_and_ols_verification_24_cases() {
    for case_idx in 1u32..=24 {
        let sheet = format!("Case{case_idx}");
        let intercept = (case_idx * 7) as f64;
        let mut wb = WorkbookEngine::new(&sheet);
        wb.set(sheet.as_str(), "A1", "X").unwrap();
        wb.set(sheet.as_str(), "B1", "Y").unwrap();
        for r in 2u32..=9 {
            let x = (r - 1) as f64;
            let y = intercept + 4.5 * x;
            wb.set(sheet.as_str(), (r, 1u16), x).unwrap();
            wb.set(
                sheet.as_str(),
                (r, 2u16),
                Formula(&format!("={intercept} + 4.5*A{r}")),
            )
            .unwrap();
            assert_num(&wb, &sheet, &format!("B{r}"), y, 1e-9);
        }
        let ols = wb
            .compute_ols_multiple_regression(sheet.as_str(), rect("B2:B9"), rect("A2:A9"), true)
            .unwrap();
        assert!((ols.r_squared - 1.0).abs() < 1e-9);
        assert!((ols.coefficients[0] - intercept).abs() < 1e-7);
        assert!((ols.coefficients[1] - 4.5).abs() < 1e-7);

        let q = FindQuery::new("4.5*A", SearchScope::Workbook).in_formulas();
        let matches = wb.find_all(&q).unwrap();
        assert_eq!(matches.len(), 8);
        let rep = wb.replace_all(&q, "9.0*A", true).unwrap();
        assert_eq!(rep.cells_modified, 8);
        assert_num(&wb, &sheet, "B2", intercept + 9.0, 1e-9);

        let health = wb.audit_workbook_health();
        assert_eq!(health.total_error_cells, 0);
        assert!(health.circular_cycles.is_empty());
    }
}
