#![forbid(unsafe_code)]

use xlsx6_formula::fn_registry::{lookup_fn_meta, EXCEL_FN_CATALOG};
use xlsx6_formula::{evaluate_cell_in_workbook, parse_formula, QueryPlanContext, WorkbookView};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, SheetId, SparseSheet, StoredCell,
    StyleId, TableSpec,
};

struct TestBook {
    sheets: Vec<SparseSheet>,
}

impl TestBook {
    fn from_sheets(sheets: Vec<SparseSheet>) -> Self {
        Self { sheets }
    }

    fn eval(&self, f: &str) -> CellValue {
        let ast = parse_formula(f).unwrap_or_else(|e| panic!("parse failed for {f}: {e:?}"));
        let mut plan = QueryPlanContext::new();
        evaluate_cell_in_workbook(
            &ast,
            SheetId(0),
            CellAddr { row: 1, col: 1 },
            self,
            &mut plan,
        )
        .into_scalar()
    }
}

impl WorkbookView for TestBook {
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
    fn now_serial(&self) -> Option<f64> {
        Some(46000.0)
    }
    fn resolve_defined_name(&self, _name: &str) -> Option<(SheetId, CellRect)> {
        None
    }
    fn resolve_table(
        &self,
        _sheet: SheetId,
        _caller: CellAddr,
        _name: Option<&str>,
    ) -> Option<&TableSpec> {
        None
    }
    fn spill_rect_of(&self, _sheet: SheetId, _anchor: CellAddr) -> Option<CellRect> {
        None
    }
}

fn set_num(sheet: &mut SparseSheet, a1: &str, v: f64) {
    sheet.set_cell(
        CellAddr::from_a1(a1).expect("a1"),
        StoredCell {
            raw_formula: None,
            value: CellValue::Number(v),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
}

fn eval_num(wb: &TestBook, formula: &str) -> f64 {
    match wb.eval(formula) {
        CellValue::Number(n) => n,
        other => panic!("expected number for {formula}, got {other:?}"),
    }
}

fn eval_text(wb: &TestBook, formula: &str) -> String {
    match wb.eval(formula) {
        CellValue::Text(s) => s,
        other => panic!("expected text for {formula}, got {other:?}"),
    }
}

fn eval_err(wb: &TestBook, formula: &str) -> CalcError {
    match wb.eval(formula) {
        CellValue::Error(e) => e,
        other => panic!("expected error for {formula}, got {other:?}"),
    }
}

#[test]
fn new_six_functions_are_registered_in_sorted_catalog() {
    assert_eq!(EXCEL_FN_CATALOG.len(), 514);
    for w in EXCEL_FN_CATALOG.windows(2) {
        assert!(
            w[0].canonical < w[1].canonical,
            "catalog out of order: {} vs {}",
            w[0].canonical,
            w[1].canonical
        );
    }
    for name in [
        "AVERAGE.WEIGHTED",
        "IMCOTH",
        "IMLOG",
        "IMTANH",
        "MARGINOFERROR",
        "ROUNDBANK",
    ] {
        assert!(lookup_fn_meta(name).is_some(), "missing {name}");
    }
}

#[test]
fn average_weighted_margin_of_error_and_roundbank_match_spec() {
    let mut sh = SparseSheet::new("Sheet1");
    set_num(&mut sh, "A1", 10.0);
    set_num(&mut sh, "A2", 20.0);
    set_num(&mut sh, "A3", 30.0);
    set_num(&mut sh, "B1", 1.0);
    set_num(&mut sh, "B2", 2.0);
    set_num(&mut sh, "B3", 3.0);
    set_num(&mut sh, "C1", -1.0);
    let wb = TestBook::from_sheets(vec![sh]);

    let aw = eval_num(&wb, "=AVERAGE.WEIGHTED(A1:A3, B1:B3)");
    assert!((aw - (140.0 / 6.0)).abs() < 1e-12);
    let aw_multi = eval_num(&wb, "=AVERAGE.WEIGHTED(A1:A3, B1:B3, 40, 4)");
    assert!((aw_multi - 30.0).abs() < 1e-12);
    assert_eq!(
        eval_err(&wb, "=AVERAGE.WEIGHTED(A1:A3, B1:B2)"),
        CalcError::Value
    );
    assert_eq!(
        eval_err(&wb, "=AVERAGE.WEIGHTED(A1:A3, B1:B3, 10)"),
        CalcError::NotAvailable
    );
    assert_eq!(eval_err(&wb, "=AVERAGE.WEIGHTED(A1, C1)"), CalcError::Value);
    assert_eq!(
        eval_err(&wb, "=AVERAGE.WEIGHTED(10, 0)"),
        CalcError::DivZero
    );

    let moe = eval_num(&wb, "=MARGINOFERROR(A1:A3, 0.95)");
    let expected_moe = 4.302652729911275 * 10.0 / 3.0_f64.sqrt();
    assert!((moe - expected_moe).abs() < 1e-6, "moe={moe}");
    assert_eq!(eval_err(&wb, "=MARGINOFERROR(A1:A3, 1.0)"), CalcError::Num);
    assert_eq!(
        eval_err(&wb, "=MARGINOFERROR(A1, 0.95)"),
        CalcError::DivZero
    );

    assert_eq!(eval_num(&wb, "=ROUNDBANK(2.5, 0)"), 2.0);
    assert_eq!(eval_num(&wb, "=ROUNDBANK(3.5, 0)"), 4.0);
    assert_eq!(eval_num(&wb, "=ROUNDBANK(-2.5, 0)"), -2.0);
    assert_eq!(eval_num(&wb, "=ROUNDBANK(-3.5, 0)"), -4.0);
    assert_eq!(eval_num(&wb, "=ROUNDBANK(2.345, 2)"), 2.34);
    assert_eq!(eval_num(&wb, "=ROUNDBANK(2.355, 2)"), 2.36);
    assert_eq!(eval_num(&wb, "=ROUNDBANK(25, -1)"), 20.0);
    assert_eq!(eval_num(&wb, "=ROUNDBANK(35, -1)"), 40.0);
}

#[test]
fn imtanh_imcoth_and_imlog_match_complex_identities() {
    let wb = TestBook::from_sheets(vec![SparseSheet::new("S")]);

    let re = eval_num(&wb, "=IMREAL(IMTANH(\"1+2i\"))");
    let im = eval_num(&wb, "=IMAGINARY(IMTANH(\"1+2i\"))");
    let den = (2.0_f64).cosh() + (4.0_f64).cos();
    assert!((re - (2.0_f64).sinh() / den).abs() < 1e-10);
    assert!((im - (4.0_f64).sin() / den).abs() < 1e-10);

    let cre = eval_num(&wb, "=IMREAL(IMCOTH(\"1+2i\"))");
    let cim = eval_num(&wb, "=IMAGINARY(IMCOTH(\"1+2i\"))");
    let cden = (2.0_f64).cosh() - (4.0_f64).cos();
    assert!((cre - (2.0_f64).sinh() / cden).abs() < 1e-10);
    assert!((cim - (-(4.0_f64).sin() / cden)).abs() < 1e-10);
    assert_eq!(eval_err(&wb, "=IMCOTH(\"0\")"), CalcError::Num);

    let l10 = eval_text(&wb, "=IMLOG(\"3+4i\")");
    let l10_ref = eval_text(&wb, "=IMLOG10(\"3+4i\")");
    assert_eq!(l10, l10_ref);

    let l2 = eval_text(&wb, "=IMLOG(\"3+4i\", 2)");
    let l2_ref = eval_text(&wb, "=IMLOG2(\"3+4i\")");
    assert_eq!(l2, l2_ref);

    assert_eq!(eval_err(&wb, "=IMLOG(\"0\", 10)"), CalcError::Num);
    assert_eq!(eval_err(&wb, "=IMLOG(\"3+4i\", 1)"), CalcError::Num);
    assert_eq!(eval_err(&wb, "=IMLOG(\"3+4i\", -2)"), CalcError::Num);
}

#[test]
fn korean_date_time_accrint_oddfprice_and_3d_refs() {
    let mut s1 = SparseSheet::new("Jan");
    let mut s2 = SparseSheet::new("Feb");
    let mut s3 = SparseSheet::new("Mar");
    set_num(&mut s1, "A1", 10.0);
    set_num(&mut s2, "A1", 25.0);
    set_num(&mut s3, "A1", 15.0);
    let wb = TestBook::from_sheets(vec![s1, s2, s3]);

    let expected_date = eval_num(&wb, "=DATEVALUE(\"2026-12-26\")");
    assert_eq!(
        eval_num(&wb, "=DATEVALUE(\"2026년 12월 26일\")"),
        expected_date
    );
    assert_eq!(
        eval_num(&wb, "=DATEVALUE(\"2026. 12. 26.\")"),
        expected_date
    );
    assert_eq!(eval_num(&wb, "=DATEVALUE(\"2026.12.26.\")"), expected_date);

    let t_am = eval_num(&wb, "=TIMEVALUE(\"오전 9:30\")");
    assert!((t_am - (9.5 / 24.0)).abs() < 1e-12);
    let t_pm = eval_num(&wb, "=TIMEVALUE(\"오후 2시 15분 30초\")");
    assert!((t_pm - ((14.0 * 3600.0 + 15.0 * 60.0 + 30.0) / 86_400.0)).abs() < 1e-12);

    assert_eq!(eval_num(&wb, "=SUM(Jan:Mar!A1)"), 50.0);
    for basis in 0..=4 {
        let f =
            format!("=ACCRINT(DATE(2025,1,1),DATE(2025,7,1),DATE(2025,4,1),0.08,1000,2,{basis})");
        let acc = eval_num(&wb, &f);
        assert!(acc > 18.0 && acc < 22.0, "basis={basis} acc={acc}");
    }
    let oddf = eval_num(
        &wb,
        "=ODDFPRICE(DATE(2008,11,11),DATE(2021,3,1),DATE(2008,10,15),DATE(2009,3,1),0.0785,0.0625,100,2,1)",
    );
    assert!((oddf - 113.597717474079).abs() < 1e-4, "oddf={oddf}");
}
