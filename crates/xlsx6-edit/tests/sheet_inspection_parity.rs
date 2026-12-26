#![forbid(unsafe_code)]

use xlsx6_edit::{
    CellInput, ErrorCheckRuleKind, Formula, IgnoredErrorEntry, WatchWindowEntry, WorkbookBuilder,
    WorkbookEngine,
};
use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, SheetId, Sqref};
use xlsx6_ooxml::{
    parse_chart_space_xml, write_chart_space_xml, OoxmlChartSpace, OoxmlPivotChartSource,
};

#[test]
fn error_checking_11_errors_3_non_errors_and_ignored_errors_roundtrip() {
    let mut wb = WorkbookBuilder::new("Audit")
        // 11 error kinds
        .cell("A1", Formula("=1/0"))
        .expect("div0")
        .cell("A2", Formula("=NA()"))
        .expect("na")
        .cell("A3", Formula("=NO_SUCH_FN_XYZ()"))
        .expect("name")
        .cell("A4", Formula("=A1 B1"))
        .expect("null")
        .cell("A5", Formula("=SQRT(-1)"))
        .expect("num")
        .cell("A6", Formula("=#REF!"))
        .expect("ref")
        .cell("A7", Formula("=\"abc\"+1"))
        .expect("val")
        .cell("A8", CellInput::Value(CellValue::Error(CalcError::Spill)))
        .expect("spill")
        .cell("A9", CellInput::Value(CellValue::Error(CalcError::Calc)))
        .expect("calc")
        .cell(
            "A10",
            CellInput::Value(CellValue::Error(CalcError::Blocked)),
        )
        .expect("blocked")
        .cell(
            "A11",
            CellInput::Value(CellValue::Error(CalcError::Connect)),
        )
        .expect("connect")
        // Non-error 1: Number stored as text
        .cell("C1", "42.5")
        .expect("num_as_text")
        // Non-error 2: Inconsistent formula (D1=E1*2, D2=E2+99, D3=E3*2)
        .cell("E1", 1.0)
        .expect("e1")
        .cell("E2", 2.0)
        .expect("e2")
        .cell("E3", 3.0)
        .expect("e3")
        .cell("D1", Formula("=E1*2"))
        .expect("d1")
        .cell("D2", Formula("=E2+99"))
        .expect("d2")
        .cell("D3", Formula("=E3*2"))
        .expect("d3")
        // Non-error 3: Formula omits adjacent numeric cell (F1:F3 numbers, F4=SUM(F1:F2))
        .cell("F1", 10.0)
        .expect("f1")
        .cell("F2", 20.0)
        .expect("f2")
        .cell("F3", 30.0)
        .expect("f3")
        .cell("F4", Formula("=SUM(F1:F2)"))
        .expect("f4")
        .build();
    wb.recalculate_all();
    let s0 = SheetId(0);

    let findings = wb.inspect_sheet_errors(s0).expect("inspect");
    let rules: Vec<ErrorCheckRuleKind> = findings.iter().map(|f| f.rule).collect();
    for expected in [
        ErrorCheckRuleKind::DivZero,
        ErrorCheckRuleKind::NotAvailable,
        ErrorCheckRuleKind::Name,
        ErrorCheckRuleKind::Null,
        ErrorCheckRuleKind::Num,
        ErrorCheckRuleKind::Ref,
        ErrorCheckRuleKind::Value,
        ErrorCheckRuleKind::Spill,
        ErrorCheckRuleKind::Calc,
        ErrorCheckRuleKind::Blocked,
        ErrorCheckRuleKind::Connect,
        ErrorCheckRuleKind::NumberStoredAsText,
        ErrorCheckRuleKind::InconsistentFormula,
        ErrorCheckRuleKind::FormulaOmitsAdjacentCells,
    ] {
        assert!(
            rules.contains(&expected),
            "missing rule {expected:?} in {rules:?}"
        );
    }

    // Ignore A1 eval_error and C1 number_stored_as_text and round-trip through OOXML
    let mut ig1 = IgnoredErrorEntry::new(Sqref::single(CellRect::single(
        CellAddr::from_a1("A1").expect("a1"),
    )));
    ig1.eval_error = true;
    wb.add_ignored_error(s0, ig1).expect("ig1");

    let mut ig2 = IgnoredErrorEntry::new(Sqref::single(CellRect::single(
        CellAddr::from_a1("C1").expect("c1"),
    )));
    ig2.number_stored_as_text = true;
    wb.add_ignored_error(s0, ig2).expect("ig2");

    let bytes = wb.to_xlsx_bytes();
    let reopened = WorkbookEngine::from_xlsx_bytes(&bytes).expect("reopen");
    let after = reopened.inspect_sheet_errors(s0).expect("inspect after");
    assert!(!after
        .iter()
        .any(|f| f.addr == CellAddr::from_a1("A1").expect("a1")));
    assert!(!after
        .iter()
        .any(|f| f.addr == CellAddr::from_a1("C1").expect("c1")));
}

#[test]
fn watch_window_extlst_roundtrip_and_live_evaluation() {
    let mut wb = WorkbookBuilder::new("Model")
        .cell("A1", 10.0)
        .expect("a1")
        .cell("A2", Formula("=A1*3"))
        .expect("a2")
        .build();
    wb.recalculate_all();
    wb.add_watch_entry(WatchWindowEntry {
        sheet_name: "Model".to_owned(),
        addr: CellAddr::from_a1("A2").expect("a2"),
    });

    let bytes = wb.to_xlsx_bytes();
    let mut reopened = WorkbookEngine::from_xlsx_bytes(&bytes).expect("reopen");
    reopened.recalculate_all();
    let watched = reopened.evaluate_watch_entries();
    assert_eq!(watched.len(), 1);
    assert_eq!(watched[0].sheet_name, "Model");
    assert_eq!(watched[0].addr, CellAddr::from_a1("A2").expect("a2"));
    assert_eq!(watched[0].formula.as_deref(), Some("=A1*3"));
    assert_eq!(watched[0].value, CellValue::Number(30.0));
}

#[test]
fn step_by_step_formula_evaluation_trace_with_drill_down_and_caps() {
    let mut wb = WorkbookBuilder::new("Calc")
        .cell("A1", 4.0)
        .expect("a1")
        .cell("A2", Formula("=A1+6"))
        .expect("a2")
        .cell("A3", Formula("=(A2*2)+5"))
        .expect("a3")
        .build();
    wb.recalculate_all();
    let s0 = SheetId(0);

    let trace = wb.trace_formula_evaluation(s0, "A3", 4).expect("trace a3");
    assert_eq!(trace.final_value, CellValue::Number(25.0));
    assert!(!trace.truncated);
    assert!(trace.steps.len() >= 3);
    // Drill-down on A2 must include its inner A1+6 step
    assert!(trace.steps.iter().any(|s| s.drill_down.is_some()));

    // Adversarial oversized formula (> 8192 chars) fails closed
    let huge = format!("={}", "1+".repeat(5000) + "1");
    wb.put_cell(
        s0,
        CellAddr::from_a1("B1").expect("b1"),
        CellInput::Formula(huge),
        None,
    );
    assert!(wb.trace_formula_evaluation(s0, "B1", 2).is_err());
}

#[test]
fn pivot_chart_source_and_omml_a14_m_roundtrip() {
    // 1. Pivot chart <c:pivotSource> round-trip
    let cs = OoxmlChartSpace {
        title: Some("Pivot Revenue".to_owned()),
        legend_pos: Some("r".to_owned()),
        plots: Vec::new(),
        axes: Vec::new(),
        plot_vis_only: true,
        disp_blanks_as: "gap".to_owned(),
        pivot_source: Some(OoxmlPivotChartSource {
            name: "[Sales.xlsx]Summary!PivotTable1".to_owned(),
            fmt_id: 262144,
        }),
    };
    let xml = write_chart_space_xml(&cs);
    assert!(xml.contains("<c:pivotSource>"));
    let parsed = parse_chart_space_xml(&xml).expect("parse pivotSource");
    assert_eq!(parsed.pivot_source, cs.pivot_source);

    // 2. OMML <a14:m> preservation across OOXML save & reload
    let mut wb = WorkbookBuilder::new("Math")
        .cell("A1", "Quadratic")
        .expect("a1")
        .build();
    let drawing_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
          xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
          xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"
          xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
  <xdr:twoCellAnchor>
    <xdr:sp><xdr:txBody><a:bodyPr/><a:p>
      <a14:m><m:oMathPara><m:oMath><m:r><m:t>x^2+y^2=z^2</m:t></m:r></m:oMath></m:oMathPara></a14:m>
    </a:p></xdr:txBody></xdr:sp>
  </xdr:twoCellAnchor>
</xdr:wsDr>"#;
    wb.set_preserved_ooxml_part("xl/drawings/drawing1.xml", drawing_xml.as_bytes().to_vec());

    let bytes = wb.to_xlsx_bytes();
    let reopened = WorkbookEngine::from_xlsx_bytes(&bytes).expect("reopen omml");
    let eqs = reopened.omml_equations();
    assert_eq!(eqs.len(), 1);
    assert_eq!(eqs[0].part_path, "xl/drawings/drawing1.xml");
    assert!(eqs[0].raw_xml.contains("<a14:m>"));
    assert!(eqs[0].raw_xml.contains("x^2+y^2=z^2"));
}
