#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use xlsx6_formula::fn_registry::{list_functions_in_domain, FnDomain, EXCEL_FN_CATALOG};
use xlsx6_formula::{
    evaluate_cell_in_workbook, parse_formula, EvalOutput, QueryPlanContext, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, SheetId, SparseSheet, StoredCell,
    StyleId, TableSpec,
};

struct CoreBook {
    sheets: Vec<SparseSheet>,
    spill_rect: Option<(SheetId, CellAddr, CellRect)>,
}

impl CoreBook {
    fn new() -> Self {
        let mut s = SparseSheet::new("Main");
        // Database table A1:C5 (Tree, Height, Yield)
        let headers = ["Tree", "Height", "Yield"];
        for (c, h) in headers.iter().enumerate() {
            Self::put_txt(&mut s, 1, (c + 1) as u16, h);
        }
        let rows = [
            ("Apple", 18.0, 14.0),
            ("Pear", 12.0, 10.0),
            ("Cherry", 13.0, 9.0),
            ("Apple", 14.0, 10.0),
        ];
        for (i, &(tree, h, y)) in rows.iter().enumerate() {
            let r = (i + 2) as u32;
            Self::put_txt(&mut s, r, 1, tree);
            Self::put_num(&mut s, r, 2, h);
            Self::put_num(&mut s, r, 3, y);
        }
        // Criteria E1:E2 -> Tree = "Apple"
        Self::put_txt(&mut s, 1, 5, "Tree");
        Self::put_txt(&mut s, 2, 5, "Apple");
        // Criteria F1:F2 -> Tree = "Cherry" (unique row for DGET)
        Self::put_txt(&mut s, 1, 6, "Tree");
        Self::put_txt(&mut s, 2, 6, "Cherry");

        // Sorted lookup table H1:I4
        for (i, &(k, v)) in [(10.0, "Low"), (20.0, "Mid"), (30.0, "High"), (40.0, "Max")]
            .iter()
            .enumerate()
        {
            let r = (i + 1) as u32;
            Self::put_num(&mut s, r, 8, k);
            Self::put_txt(&mut s, r, 9, v);
        }
        // Formula cell at K1 for FORMULATEXT / ISFORMULA
        s.set_cell(
            CellAddr { row: 1, col: 11 },
            StoredCell {
                raw_formula: Some("=1+2".to_owned()),
                value: CellValue::Number(3.0),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
        // Pivot-like summary grid M1:N4 for GETPIVOTDATA
        Self::put_txt(&mut s, 1, 13, "Region");
        Self::put_txt(&mut s, 1, 14, "Sales");
        Self::put_txt(&mut s, 2, 13, "East");
        Self::put_num(&mut s, 2, 14, 120.0);
        Self::put_txt(&mut s, 3, 13, "West");
        Self::put_num(&mut s, 3, 14, 250.0);
        Self::put_txt(&mut s, 4, 13, "Grand Total");
        Self::put_num(&mut s, 4, 14, 370.0);

        // Spill anchor at P1:P3 for ANCHORARRAY
        Self::put_num(&mut s, 1, 16, 100.0);
        Self::put_num(&mut s, 2, 16, 200.0);
        Self::put_num(&mut s, 3, 16, 300.0);

        Self {
            sheets: vec![s, SparseSheet::new("Aux")],
            spill_rect: Some((
                SheetId(0),
                CellAddr { row: 1, col: 16 },
                CellRect::new(1, 16, 3, 16).unwrap(),
            )),
        }
    }

    fn put_num(s: &mut SparseSheet, r: u32, c: u16, v: f64) {
        s.set_cell(
            CellAddr { row: r, col: c },
            StoredCell {
                raw_formula: None,
                value: CellValue::Number(v),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    fn put_txt(s: &mut SparseSheet, r: u32, c: u16, v: &str) {
        s.set_cell(
            CellAddr { row: r, col: c },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text(v.to_owned()),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    fn eval(&self, f: &str) -> CellValue {
        self.eval_at(f, CellAddr { row: 2, col: 2 }).into_scalar()
    }

    fn eval_out(&self, f: &str) -> EvalOutput {
        self.eval_at(f, CellAddr { row: 2, col: 2 })
    }

    fn eval_at(&self, f: &str, caller: CellAddr) -> EvalOutput {
        let ast = parse_formula(f).unwrap_or_else(|e| panic!("parse failed for {f}: {e:?}"));
        let mut plan = QueryPlanContext::new();
        evaluate_cell_in_workbook(&ast, SheetId(0), caller, self, &mut plan)
    }
}

impl WorkbookView for CoreBook {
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
    fn spill_rect_of(&self, sheet: SheetId, anchor: CellAddr) -> Option<CellRect> {
        self.spill_rect.and_then(|(s, a, rect)| {
            if s == sheet && a == anchor {
                Some(rect)
            } else {
                None
            }
        })
    }
}

fn assert_num(actual: CellValue, expected: f64, tol: f64, ctx: &str) {
    match actual {
        CellValue::Number(v) => {
            let scale = expected.abs().max(1.0);
            assert!(
                (v - expected).abs() <= tol * scale,
                "{ctx}: expected {expected}, got {v}"
            );
        }
        other => panic!("{ctx}: expected Number({expected}), got {other:?}"),
    }
}

#[test]
fn text_all_50_functions_oracle() {
    let b = CoreBook::new();
    let mut exercised = BTreeSet::new();

    let txt_cases: &[(&str, &str, &str)] = &[
        ("ARRAYTOTEXT", "=ARRAYTOTEXT({1,2;3,4},0)", "1, 2, 3, 4"),
        ("ASC", "=ASC(\"ＡＢＣ１２３\")", "ABC123"),
        ("CHAR", "=CHAR(65)", "A"),
        ("CLEAN", "=CLEAN(\"ab\"&CHAR(7)&\"cd\")", "abcd"),
        ("CONCAT", "=CONCAT(\"xl\",\"sx\",\"6\")", "xlsx6"),
        ("CONCATENATE", "=CONCATENATE(\"a\",\"-\",\"b\")", "a-b"),
        ("DBCS", "=DBCS(\"ABC\")", "ＡＢＣ"),
        ("DOLLAR", "=DOLLAR(1234.567,2)", "$1,234.57"),
        ("ENCODEURL", "=ENCODEURL(\"a b&c\")", "a%20b%26c"),
        (
            "FILTERXML",
            "=FILTERXML(\"<r><a>hello</a></r>\",\"//a\")",
            "hello",
        ),
        ("FIXED", "=FIXED(1234.567,1,TRUE)", "1234.6"),
        ("JIS", "=JIS(\"123\")", "１２３"),
        ("LEFT", "=LEFT(\"spreadsheet\",6)", "spread"),
        ("LEFTB", "=LEFTB(\"abcdef\",3)", "abc"),
        ("LOWER", "=LOWER(\"HeLLo\")", "hello"),
        ("MID", "=MID(\"spreadsheet\",7,5)", "sheet"),
        ("MIDB", "=MIDB(\"abcdef\",2,3)", "bcd"),
        ("PHONETIC", "=PHONETIC(A2)", "Apple"),
        ("PROPER", "=PROPER(\"hello WORLD\")", "Hello World"),
        (
            "REGEXEXTRACT",
            "=REGEXEXTRACT(\"id-2026-ok\",\"[0-9]+\")",
            "2026",
        ),
        (
            "REGEXREPLACE",
            "=REGEXREPLACE(\"a1b2c3\",\"[0-9]\",\"#\")",
            "a#b#c#",
        ),
        ("REPLACE", "=REPLACE(\"abcdef\",3,2,\"XY\")", "abXYef"),
        ("REPLACEB", "=REPLACEB(\"abcdef\",3,2,\"Z\")", "abZef"),
        ("REPT", "=REPT(\"ha\",3)", "hahaha"),
        ("RIGHT", "=RIGHT(\"spreadsheet\",5)", "sheet"),
        ("RIGHTB", "=RIGHTB(\"abcdef\",2)", "ef"),
        (
            "SUBSTITUTE",
            "=SUBSTITUTE(\"a-b-c\",\"-\",\":\",2)",
            "a-b:c",
        ),
        ("T", "=T(\"keep\")", "keep"),
        ("TEXT", "=TEXT(1234.5,\"#,##0.00\")", "1,234.50"),
        ("TEXTAFTER", "=TEXTAFTER(\"a/b/c\",\"/\",2)", "c"),
        ("TEXTBEFORE", "=TEXTBEFORE(\"a/b/c\",\"/\",2)", "a/b"),
        ("TEXTJOIN", "=TEXTJOIN(\",\",TRUE,\"x\",\"\",\"y\")", "x,y"),
        ("TRIM", "=TRIM(\"  hi   there  \")", "hi there"),
        ("UNICHAR", "=UNICHAR(9731)", "☃"),
        ("UPPER", "=UPPER(\"HeLLo\")", "HELLO"),
        ("VALUETOTEXT", "=VALUETOTEXT(\"hi\",1)", "\"hi\""),
    ];
    for &(fn_name, formula, expected) in txt_cases {
        exercised.insert(fn_name);
        assert_eq!(
            b.eval(formula),
            CellValue::Text(expected.to_owned()),
            "{formula}"
        );
    }

    // BAHTTEXT non-empty Thai currency output
    exercised.insert("BAHTTEXT");
    if let CellValue::Text(bt) = b.eval("=BAHTTEXT(1234)") {
        assert!(!bt.is_empty(), "BAHTTEXT returned empty string");
    } else {
        panic!("BAHTTEXT did not return Text");
    }

    // Numeric & Bool text functions
    let num_cases: &[(&str, &str, f64)] = &[
        ("CODE", "=CODE(\"A\")", 65.0),
        ("FIND", "=FIND(\"e\",\"sheet\")", 3.0),
        ("FINDB", "=FINDB(\"c\",\"abcde\")", 3.0),
        ("LEN", "=LEN(\"xlsx6\")", 5.0),
        ("LENB", "=LENB(\"abc\")", 3.0),
        (
            "NUMBERVALUE",
            "=NUMBERVALUE(\"1.234,56\",\",\",\".\")",
            1234.56,
        ),
        ("SEARCH", "=SEARCH(\"S*T\",\"spreadsheet\")", 1.0),
        ("SEARCHB", "=SEARCHB(\"C\",\"abcde\")", 3.0),
        ("UNICODE", "=UNICODE(\"☃\")", 9731.0),
        ("VALUE", "=VALUE(\"42.5\")", 42.5),
    ];
    for &(fn_name, formula, expected) in num_cases {
        exercised.insert(fn_name);
        assert_num(b.eval(formula), expected, 1e-12, formula);
    }

    exercised.insert("EXACT");
    assert_eq!(b.eval("=EXACT(\"Abc\",\"Abc\")"), CellValue::Bool(true));
    assert_eq!(b.eval("=EXACT(\"Abc\",\"abc\")"), CellValue::Bool(false));
    exercised.insert("REGEXTEST");
    assert_eq!(
        b.eval("=REGEXTEST(\"abc123\",\"[0-9]+\")"),
        CellValue::Bool(true)
    );

    exercised.insert("TEXTSPLIT");
    if let EvalOutput::Array(sp) = b.eval_out("=TEXTSPLIT(\"a,b;c,d\",\",\",\";\")") {
        assert_eq!((sp.rows, sp.cols), (2, 2));
        assert_eq!(sp.get(0, 0), &CellValue::Text("a".to_owned()));
        assert_eq!(sp.get(1, 1), &CellValue::Text("d".to_owned()));
    } else {
        panic!("TEXTSPLIT must return 2x2 array");
    }

    let missing: Vec<&str> = list_functions_in_domain(FnDomain::Text)
        .into_iter()
        .map(|m| m.canonical)
        .filter(|name| !exercised.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "unexercised Text functions: {missing:?}"
    );
}

#[test]
fn logical_information_database_lookup_and_dynamic_array_all_94_functions_oracle() {
    let b = CoreBook::new();
    let mut exercised = BTreeSet::new();

    // 1. Logical (12)
    let logical_cases: &[(&str, &str, CellValue)] = &[
        ("AND", "=AND(TRUE,1=1,2>1)", CellValue::Bool(true)),
        ("FALSE", "=FALSE()", CellValue::Bool(false)),
        (
            "IF",
            "=IF(2>1,\"yes\",\"no\")",
            CellValue::Text("yes".to_owned()),
        ),
        ("IFERROR", "=IFERROR(1/0,99)", CellValue::Number(99.0)),
        (
            "IFNA",
            "=IFNA(NA(),\"fallback\")",
            CellValue::Text("fallback".to_owned()),
        ),
        (
            "IFS",
            "=IFS(1>2,\"a\",2>1,\"b\")",
            CellValue::Text("b".to_owned()),
        ),
        (
            "ISOMITTED",
            "=LAMBDA(x,IF(ISOMITTED(x),\"def\",x))()",
            CellValue::Text("def".to_owned()),
        ),
        ("NOT", "=NOT(FALSE)", CellValue::Bool(true)),
        ("OR", "=OR(FALSE,1=1)", CellValue::Bool(true)),
        (
            "SWITCH",
            "=SWITCH(2,1,\"one\",2,\"two\",\"other\")",
            CellValue::Text("two".to_owned()),
        ),
        ("TRUE", "=TRUE()", CellValue::Bool(true)),
        ("XOR", "=XOR(TRUE,FALSE,FALSE)", CellValue::Bool(true)),
    ];
    for &(fn_name, formula, ref expected) in logical_cases {
        exercised.insert(fn_name);
        assert_eq!(&b.eval(formula), expected, "{formula}");
    }

    // 2. Information (21)
    let info_cases: &[(&str, &str, CellValue)] = &[
        ("CELL", "=CELL(\"col\",B2)", CellValue::Number(2.0)),
        ("ERROR.TYPE", "=ERROR.TYPE(#DIV/0!)", CellValue::Number(2.0)),
        (
            "FORMULATEXT",
            "=FORMULATEXT(K1)",
            CellValue::Text("=1+2".to_owned()),
        ),
        ("INFO", "=INFO(\"numfile\")", CellValue::Number(2.0)),
        ("ISBLANK", "=ISBLANK(Z99)", CellValue::Bool(true)),
        ("ISERR", "=ISERR(#DIV/0!)", CellValue::Bool(true)),
        ("ISERROR", "=ISERROR(#N/A)", CellValue::Bool(true)),
        ("ISEVEN", "=ISEVEN(4)", CellValue::Bool(true)),
        ("ISFORMULA", "=ISFORMULA(K1)", CellValue::Bool(true)),
        ("ISLOGICAL", "=ISLOGICAL(TRUE)", CellValue::Bool(true)),
        ("ISNA", "=ISNA(NA())", CellValue::Bool(true)),
        ("ISNONTEXT", "=ISNONTEXT(42)", CellValue::Bool(true)),
        ("ISNUMBER", "=ISNUMBER(42)", CellValue::Bool(true)),
        ("ISODD", "=ISODD(5)", CellValue::Bool(true)),
        ("ISREF", "=ISREF(A1)", CellValue::Bool(true)),
        ("ISTEXT", "=ISTEXT(\"abc\")", CellValue::Bool(true)),
        ("N", "=N(TRUE)", CellValue::Number(1.0)),
        ("NA", "=NA()", CellValue::Error(CalcError::NotAvailable)),
        ("SHEET", "=SHEET(Aux!A1)", CellValue::Number(2.0)),
        ("SHEETS", "=SHEETS()", CellValue::Number(2.0)),
        ("TYPE", "=TYPE(\"abc\")", CellValue::Number(2.0)),
    ];
    for &(fn_name, formula, ref expected) in info_cases {
        exercised.insert(fn_name);
        assert_eq!(&b.eval(formula), expected, "{formula}");
    }

    // 3. Database (12) — Apple heights are [18, 14], yields [14, 10]
    let db_cases: &[(&str, &str, f64)] = &[
        ("DAVERAGE", "=DAVERAGE(A1:C5,\"Height\",E1:E2)", 16.0),
        ("DCOUNT", "=DCOUNT(A1:C5,\"Height\",E1:E2)", 2.0),
        ("DCOUNTA", "=DCOUNTA(A1:C5,\"Tree\",E1:E2)", 2.0),
        ("DGET", "=DGET(A1:C5,\"Height\",F1:F2)", 13.0),
        ("DMAX", "=DMAX(A1:C5,\"Height\",E1:E2)", 18.0),
        ("DMIN", "=DMIN(A1:C5,\"Height\",E1:E2)", 14.0),
        ("DPRODUCT", "=DPRODUCT(A1:C5,\"Height\",E1:E2)", 252.0),
        (
            "DSTDEV",
            "=DSTDEV(A1:C5,\"Height\",E1:E2)",
            (8.0_f64).sqrt(),
        ),
        ("DSTDEVP", "=DSTDEVP(A1:C5,\"Height\",E1:E2)", 2.0),
        ("DSUM", "=DSUM(A1:C5,\"Yield\",E1:E2)", 24.0),
        ("DVAR", "=DVAR(A1:C5,\"Height\",E1:E2)", 8.0),
        ("DVARP", "=DVARP(A1:C5,\"Height\",E1:E2)", 4.0),
    ];
    for &(fn_name, formula, expected) in db_cases {
        exercised.insert(fn_name);
        assert_num(b.eval(formula), expected, 1e-9, formula);
    }

    // 4. LookupRef (21)
    let lookup_cases: &[(&str, &str, CellValue)] = &[
        (
            "ADDRESS",
            "=ADDRESS(2,3,1)",
            CellValue::Text("$C$2".to_owned()),
        ),
        ("AREAS", "=AREAS(A1:C5)", CellValue::Number(1.0)),
        (
            "CHOOSE",
            "=CHOOSE(2,\"x\",\"y\",\"z\")",
            CellValue::Text("y".to_owned()),
        ),
        ("COLUMN", "=COLUMN(D5)", CellValue::Number(4.0)),
        ("COLUMNS", "=COLUMNS(A1:C5)", CellValue::Number(3.0)),
        (
            "GETPIVOTDATA",
            "=GETPIVOTDATA(\"Sales\",M1,\"Region\",\"West\")",
            CellValue::Number(250.0),
        ),
        (
            "HLOOKUP",
            "=HLOOKUP(\"Height\",A1:C5,2,FALSE)",
            CellValue::Number(18.0),
        ),
        (
            "HYPERLINK",
            "=HYPERLINK(\"https://example.org\",\"Docs\")",
            CellValue::Text("Docs".to_owned()),
        ),
        (
            "INDEX",
            "=INDEX(A1:C5,3,1)",
            CellValue::Text("Pear".to_owned()),
        ),
        ("INDIRECT", "=INDIRECT(\"B2\")", CellValue::Number(18.0)),
        (
            "LOOKUP",
            "=LOOKUP(25,H1:H4,I1:I4)",
            CellValue::Text("Mid".to_owned()),
        ),
        ("MATCH", "=MATCH(30,H1:H4,0)", CellValue::Number(3.0)),
        ("OFFSET", "=OFFSET(A1,1,1)", CellValue::Number(18.0)),
        ("ROW", "=ROW(D5)", CellValue::Number(5.0)),
        ("ROWS", "=ROWS(A1:C5)", CellValue::Number(5.0)),
        ("SINGLE", "=SINGLE(H1:H4)", CellValue::Number(20.0)), // caller is row 2
        (
            "VLOOKUP",
            "=VLOOKUP(30,H1:I4,2,FALSE)",
            CellValue::Text("High".to_owned()),
        ),
        (
            "XLOOKUP",
            "=XLOOKUP(30,H1:H4,I1:I4)",
            CellValue::Text("High".to_owned()),
        ),
        ("XMATCH", "=XMATCH(30,H1:H4)", CellValue::Number(3.0)),
    ];
    for &(fn_name, formula, ref expected) in lookup_cases {
        exercised.insert(fn_name);
        assert_eq!(&b.eval(formula), expected, "{formula}");
    }
    exercised.insert("ANCHORARRAY");
    assert_num(b.eval("=SUM(ANCHORARRAY(P1))"), 600.0, 1e-12, "ANCHORARRAY");
    exercised.insert("TRANSPOSE");
    if let EvalOutput::Array(tr) = b.eval_out("=TRANSPOSE({1,2,3;4,5,6})") {
        assert_eq!((tr.rows, tr.cols), (3, 2));
        assert_num(tr.get(2, 1).clone(), 6.0, 1e-12, "TRANSPOSE(2,1)");
    } else {
        panic!("TRANSPOSE must return 3x2 array");
    }

    // 5. DynamicArray (28)
    let dyn_scalar_checks: &[(&str, &str, f64)] = &[
        ("BYCOL", "=SUM(BYCOL({1,2;3,4},LAMBDA(c,SUM(c))))", 10.0),
        ("BYROW", "=SUM(BYROW({1,2;3,4},LAMBDA(r,SUM(r))))", 10.0),
        ("CHOOSECOLS", "=SUM(CHOOSECOLS({1,2,3;4,5,6},1,3))", 14.0),
        ("CHOOSEROWS", "=SUM(CHOOSEROWS({1,2;3,4;5,6},1,3))", 14.0),
        ("DROP", "=SUM(DROP({1,2,3;4,5,6},1))", 15.0),
        ("EXPAND", "=SUM(EXPAND({1,2},2,2,5))", 13.0),
        ("FILTER", "=SUM(FILTER({10;20;30},{1;0;1}))", 40.0),
        ("HSTACK", "=SUM(HSTACK({1;2},{3;4}))", 10.0),
        ("LAMBDA", "=LAMBDA(a,b,a*b)(6,7)", 42.0),
        ("LET", "=LET(x,10,y,x*2,y+5)", 25.0),
        ("MAKEARRAY", "=SUM(MAKEARRAY(2,3,LAMBDA(r,c,r*c)))", 18.0),
        ("MAP", "=SUM(MAP({1,2,3},LAMBDA(x,x*x)))", 14.0),
        ("REDUCE", "=REDUCE(0,{1,2,3,4},LAMBDA(acc,v,acc+v))", 10.0),
        ("SCAN", "=SUM(SCAN(0,{1,2,3},LAMBDA(acc,v,acc+v)))", 10.0),
        ("SEQUENCE", "=SUM(SEQUENCE(4,1,1,1))", 10.0),
        ("SORT", "=INDEX(SORT({30;10;20}),1,1)", 10.0),
        ("SORTBY", "=INDEX(SORTBY({100;200;300},{3;1;2}),1,1)", 200.0),
        ("TAKE", "=SUM(TAKE({1,2,3;4,5,6},1,2))", 3.0),
        ("TOCOL", "=SUM(TOCOL({1,2;3,4}))", 10.0),
        ("TOROW", "=SUM(TOROW({1,2;3,4}))", 10.0),
        ("TRIMRANGE", "=ROWS(TRIMRANGE(A1:A10))", 5.0),
        ("UNIQUE", "=ROWS(UNIQUE({1;2;2;3;3}))", 3.0),
        ("VSTACK", "=SUM(VSTACK({1,2},{3,4}))", 10.0),
        ("WRAPCOLS", "=SUM(WRAPCOLS({1,2,3,4},2))", 10.0),
        ("WRAPROWS", "=SUM(WRAPROWS({1,2,3,4},2))", 10.0),
    ];
    for &(fn_name, formula, expected) in dyn_scalar_checks {
        exercised.insert(fn_name);
        assert_num(b.eval(formula), expected, 1e-12, formula);
    }

    exercised.insert("RANDARRAY");
    if let EvalOutput::Array(ra) = b.eval_out("=RANDARRAY(2,3,1,10,TRUE)") {
        assert_eq!((ra.rows, ra.cols), (2, 3));
        for r in 0..2 {
            for c in 0..3 {
                if let CellValue::Number(v) = *ra.get(r, c) {
                    assert!((1.0..=10.0).contains(&v) && v.fract() == 0.0);
                } else {
                    panic!("RANDARRAY element not number");
                }
            }
        }
    } else {
        panic!("RANDARRAY(2,3) must return 2x3 array");
    }

    exercised.insert("GROUPBY");
    if let EvalOutput::Array(gb) = b.eval_out("=GROUPBY(A2:A5,C2:C5,SUM)") {
        assert!(gb.rows >= 3 && gb.cols >= 2);
    } else {
        panic!("GROUPBY must return summary array");
    }

    exercised.insert("PIVOTBY");
    if let EvalOutput::Array(pb) = b.eval_out("=PIVOTBY(A2:A5,A2:A5,C2:C5,SUM)") {
        assert!(pb.rows >= 3 && pb.cols >= 2);
    } else {
        panic!("PIVOTBY must return pivot array");
    }

    let target_domains = [
        FnDomain::Logical,
        FnDomain::Information,
        FnDomain::Database,
        FnDomain::LookupRef,
        FnDomain::DynamicArray,
    ];
    let missing: Vec<&str> = target_domains
        .iter()
        .flat_map(|&d| list_functions_in_domain(d))
        .map(|m| m.canonical)
        .filter(|name| !exercised.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "unexercised Logical/Information/Database/LookupRef/DynamicArray functions: {missing:?}"
    );
}

#[test]
fn catalog_508_global_domain_partition_completeness() {
    let all_domains = [
        FnDomain::MathTrig,
        FnDomain::DateTime,
        FnDomain::Financial,
        FnDomain::Statistical,
        FnDomain::Engineering,
        FnDomain::Text,
        FnDomain::Logical,
        FnDomain::LookupRef,
        FnDomain::Information,
        FnDomain::Database,
        FnDomain::DynamicArray,
        FnDomain::Compatibility,
    ];
    let mut seen = BTreeSet::new();
    for d in all_domains {
        for meta in list_functions_in_domain(d) {
            assert!(
                seen.insert(meta.canonical),
                "duplicate canonical function in catalog: {}",
                meta.canonical
            );
        }
    }
    assert_eq!(seen.len(), 508);
    assert_eq!(EXCEL_FN_CATALOG.len(), 508);
}

#[test]
fn formula_parity_text_format_address_arity_and_dag_regressions() {
    let b = CoreBook::new();
    // Conditional TEXT sections + General fallback + 4th text section on booleans
    assert_eq!(
        b.eval("=TEXT(5,\"[<10]0.0;0\")"),
        CellValue::Text("5.0".to_owned())
    );
    assert_eq!(
        b.eval("=TEXT(15,\"[<10]0.0\")"),
        CellValue::Text("15".to_owned())
    );
    assert_eq!(
        b.eval("=TEXT(TRUE,\";;;@!\")"),
        CellValue::Text("TRUE!".to_owned())
    );
    // Elapsed time [s].000 and AM/PM uppercase
    assert_eq!(
        b.eval("=TEXT(1.5,\"[h]:mm\")"),
        CellValue::Text("36:00".to_owned())
    );
    assert_eq!(
        b.eval("=TEXT(0.25,\"h:mm AM/PM\")"),
        CellValue::Text("6:00 AM".to_owned())
    );
    // ? comma space-padding and scientific sign placement inside literals
    assert_eq!(
        b.eval("=TEXT(1234567,\"?,?????????\")"),
        CellValue::Text("    1,234,567".to_owned())
    );
    assert_eq!(
        b.eval("=TEXT(123456.789,\"|#|e+|#|\")"),
        CellValue::Text("|1|e|+5|".to_owned())
    );
    // Fraction hide-integer separator suppression
    assert_eq!(
        b.eval("=TEXT(0.75,\"|#\\:#/#|\")"),
        CellValue::Text("|3/4|".to_owned())
    );
    // ADDRESS workbook-qualified sheet name without spaces must not be over-quoted
    assert_eq!(
        b.eval("=ADDRESS(2,3,3,TRUE,\"[Book1]Sheet1\")"),
        CellValue::Text("[Book1]Sheet1!$C2".to_owned())
    );
    // FLOOR wrong arity returns #VALUE!, never #NAME?
    assert_eq!(b.eval("=FLOOR(10)"), CellValue::Error(CalcError::Value));
}
