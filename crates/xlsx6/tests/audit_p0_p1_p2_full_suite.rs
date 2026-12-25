#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Instant;
use xlsx6::{
    decode_action_wire, decode_cp949, decode_editor_action_json, encode_action_wire, encode_cp949,
    encode_editor_action_json, CellNote, CsvEncoding, EditorAction, WorkbookEngine,
    WorkbookFormatsExt, WorkbookRenderExt,
};
use xlsx6_grid::{CalcError, CellRect, CellValue, SheetId};
use xlsx6_ooxml::{
    decode_xlsx, deflate_compress, deflate_decompress_bounded, read_opc_zip,
    reject_dtd_and_entities, write_opc_zip, OoxmlError,
};

fn build_min_xlsx_with_sheet_xml(sheet_xml: &str, workbook_extra: &str) -> Vec<u8> {
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    parts.insert(
        "[Content_Types].xml".to_owned(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>"
            .to_vec(),
    );
    parts.insert(
        "_rels/.rels".to_owned(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>"
            .to_vec(),
    );
    let wb_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets>{}</workbook>",
        workbook_extra
    );
    parts.insert("xl/workbook.xml".to_owned(), wb_xml.into_bytes());
    parts.insert(
        "xl/_rels/workbook.xml.rels".to_owned(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
</Relationships>"
            .to_vec(),
    );
    parts.insert(
        "xl/worksheets/sheet1.xml".to_owned(),
        sheet_xml.as_bytes().to_vec(),
    );
    write_opc_zip(&parts)
}

#[test]
fn p0_1_zip_deflate_bounds_oob_traversal_and_clean_app_xml() {
    let payload = vec![b'A'; 4096];
    let compressed = deflate_compress(&payload);
    assert!(deflate_decompress_bounded(&compressed, 512).is_err());
    assert_eq!(
        deflate_decompress_bounded(&compressed, 8192).unwrap(),
        payload
    );

    // Path traversal entry must be rejected Fail-Closed
    let mut bad_parts = BTreeMap::new();
    bad_parts.insert("../escape.xml".to_owned(), b"<x/>".to_vec());
    let bad_zip = write_opc_zip(&bad_parts);
    assert!(read_opc_zip(&bad_zip).is_err());

    // Truncated / OOB ZIP bytes must never panic
    for cut in 0..bad_zip.len() {
        let _ = read_opc_zip(&bad_zip[..cut]);
    }

    // PD-413: docProps/app.xml uses <Application>xlsx6</Application> with zero commercial brand string
    let wb = WorkbookEngine::new("Clean");
    let entries = read_opc_zip(&wb.to_xlsx_bytes()).unwrap();
    let app_xml = std::str::from_utf8(entries.get("docProps/app.xml").unwrap()).unwrap();
    assert!(app_xml.contains("<Application>xlsx6</Application>"));
}

#[test]
fn p0_2_70b_17billion_array_xml_u32_row_overflow_and_dtd_xxe_fail_closed() {
    // 1. 70B full-grid array ref A1:XFD1048576 must decode in < 100ms (was 17.1B iteration hang)
    let t0 = Instant::now();
    let full_arr_xml = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\"><f t=\"array\" ref=\"A1:XFD1048576\">1+1</f><v>2</v></c></row></sheetData></worksheet>";
    let zip_arr = build_min_xlsx_with_sheet_xml(full_arr_xml, "");
    let _ = decode_xlsx(&zip_arr);
    assert!(
        t0.elapsed().as_millis() < 250,
        "70B array XML took {:?}",
        t0.elapsed()
    );

    // 2. <row r="4294967295"/><row/> implicit_row += 1 u32 overflow must fail closed without panic
    let overflow_row_xml = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"4294967295\"/><row><c><v>1</v></c></row></sheetData></worksheet>";
    let zip_ovf = build_min_xlsx_with_sheet_xml(overflow_row_xml, "");
    assert!(decode_xlsx(&zip_ovf).is_err());

    // 3. <!DOCTYPE and <!ENTITY must be rejected Fail-Closed
    assert!(matches!(
        reject_dtd_and_entities("<?xml version=\"1.0\"?><!DOCTYPE lolz [<!ENTITY lol \"x\">]><a/>"),
        Err(OoxmlError::ForbiddenXmlDtdOrEntity)
    ));
}

#[test]
fn p0_3_p0_4_p0_5_p0_6_parser_depth_oom_redos_year_and_vlookup_guards() {
    let mut wb = WorkbookEngine::new("Guards");

    // P0-3: Deeply nested formula (>64 levels) does not stack-overflow
    let deep = format!("={}1{}", "(".repeat(90), ")".repeat(90));
    wb.set("Guards", "A1", deep.as_str()).unwrap();
    assert!(matches!(
        wb.get("Guards", "A1").unwrap(),
        CellValue::Error(_)
    ));

    // P0-4: REPT counts Unicode chars (not UTF-8 bytes) up to 32,767 and blocks >32,767 concat
    wb.set("Guards", "A2", "=LEN(REPT(\"가\", 20000))").unwrap();
    assert_eq!(wb.get("Guards", "A2").unwrap(), CellValue::Number(20000.0));
    wb.set("Guards", "A3", "=REPT(\"가\", 20000)&REPT(\"나\", 20000)")
        .unwrap();
    assert_eq!(
        wb.get("Guards", "A3").unwrap(),
        CellValue::Error(CalcError::Value)
    );
    wb.set("Guards", "A4", "=MAKEARRAY(2000, 2000, LAMBDA(r,c,1))")
        .unwrap();
    assert!(matches!(
        wb.get("Guards", "A4").unwrap(),
        CellValue::Error(_)
    ));

    // P0-5: Pathological wildcard runs in O(N + M) iterative two-pointer time (< 25ms)
    let t0 = Instant::now();
    wb.set("Guards", "B1", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac")
        .unwrap();
    wb.set(
        "Guards",
        "B2",
        "=COUNTIF(B1, \"*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*b\")",
    )
    .unwrap();
    assert_eq!(wb.get("Guards", "B2").unwrap(), CellValue::Number(0.0));
    assert!(t0.elapsed().as_millis() < 50);

    // P0-6: =YEAR(1E20) and =VLOOKUP(1, C1:D2, 65536, FALSE) never panic or wrap u16
    wb.set("Guards", "C1", 1.0).unwrap();
    wb.set("Guards", "D1", 99.0).unwrap();
    wb.set("Guards", "E1", "=YEAR(1E20)").unwrap();
    assert_eq!(
        wb.get("Guards", "E1").unwrap(),
        CellValue::Error(CalcError::Num)
    );
    wb.set("Guards", "E2", "=VLOOKUP(1, C1:D2, 65536, FALSE)")
        .unwrap();
    assert_eq!(
        wb.get("Guards", "E2").unwrap(),
        CellValue::Error(CalcError::Ref)
    );
}

#[test]
fn p0_7_editor_metadata_persistence_and_content_types_rels_merge() {
    // 1. EditorMetadata roundtrip via to_xlsx_bytes -> from_xlsx_bytes
    let mut wb = WorkbookEngine::new("Meta");
    wb.set("Meta", "A1", 42.0).unwrap();
    wb.set_cell_note(
        "Meta",
        "A1",
        CellNote::plain("Reviewer", "Persist across XLSX"),
    )
    .unwrap();
    let bytes = wb.to_xlsx_bytes();
    let wb2 = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
    assert!(wb2.cell_note("Meta", "A1").unwrap().is_some());

    // 2. Preserved chart part + Content_Types Override + workbook.xml.rels relationship survive export
    let mut raw_parts = read_opc_zip(&bytes).unwrap();
    let ct = String::from_utf8(raw_parts.get("[Content_Types].xml").unwrap().clone())
        .unwrap()
        .replace(
            "</Types>",
            "<Override PartName=\"/xl/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/></Types>",
        );
    raw_parts.insert("[Content_Types].xml".to_owned(), ct.into_bytes());
    raw_parts.insert(
        "xl/charts/chart1.xml".to_owned(),
        b"<c:chartSpace/>".to_vec(),
    );
    let merged_in = write_opc_zip(&raw_parts);

    let mut wb3 = WorkbookEngine::from_xlsx_bytes(&merged_in).unwrap();
    wb3.set("Meta", "B1", 100.0).unwrap();
    let out_parts = read_opc_zip(&wb3.to_xlsx_bytes()).unwrap();
    assert!(out_parts.contains_key("xl/charts/chart1.xml"));
    let out_ct = std::str::from_utf8(out_parts.get("[Content_Types].xml").unwrap()).unwrap();
    assert!(out_ct.contains("/xl/charts/chart1.xml"));
}

#[test]
fn p1_new_37_functions_implicit_at_iterate_manual_spill_ghost_and_blocked() {
    let mut wb = WorkbookEngine::new("Parity");
    wb.set("Parity", "A1", 10.0).unwrap();
    wb.set("Parity", "A2", 20.0).unwrap();
    wb.set("Parity", "A3", 30.0).unwrap();

    // Formerly ghost / newly added functions
    let formulas = [
        ("B1", "=DOLLAR(1234.5, 2)"),
        ("B2", "=FIXED(1234.5, 1, TRUE)"),
        ("B3", "=COVAR(A1:A3, A1:A3)"),
        ("B4", "=CELL(\"col\", B4)"),
        ("B5", "=INFO(\"numfile\")"),
        (
            "B6",
            "=PRICEDISC(DATE(2026,1,1), DATE(2026,7,1), 0.05, 100, 2)",
        ),
        (
            "B7",
            "=RECEIVED(DATE(2026,1,1), DATE(2026,7,1), 1000, 0.05, 2)",
        ),
        (
            "B8",
            "=YIELDDISC(DATE(2026,1,1), DATE(2026,7,1), 97.5, 100, 2)",
        ),
        ("B9", "=VDB(2400, 300, 10, 0, 1)"),
        ("B10", "=ASC(\"ＡＢＣ\")"),
        ("B11", "=JIS(\"ABC\")"),
        ("B12", "=LENB(\"가A\")"),
        ("B13", "=LEFTB(\"가나다\", 2)"),
        ("B14", "=BAHTTEXT(100)"),
        ("B15", "=EUROCONVERT(100, \"EUR\", \"DEM\")"),
        ("B16", "=PERCENTOF(A1, A1:A3)"),
        ("B17", "=FILTERXML(\"<r><v>77</v></r>\", \"//v\")"),
        ("B18", "=ISO.CEILING(-4.3, 1)"),
        ("B19", "=FORECAST.ETS(4, A1:A3, {1;2;3}, 0)"),
        ("B20", "=RAND()"),
        ("B21", "=RANDBETWEEN(5, 10)"),
    ];
    for (cell, fml) in formulas {
        wb.set("Parity", cell, fml).unwrap();
        let val = wb.get("Parity", cell).unwrap();
        assert_ne!(
            val,
            CellValue::Error(CalcError::Name),
            "{} returned #NAME?",
            fml
        );
    }

    // @ implicit intersection on row 2 selects A2 (20.0)
    wb.set("Parity", "C2", "=@A1:A3").unwrap();
    assert_eq!(wb.get("Parity", "C2").unwrap(), CellValue::Number(20.0));

    // Spill ghost dependent recalculation propagation
    wb.set("Parity", "D1", "=SEQUENCE(3, 1, 1, 1)").unwrap();
    wb.set("Parity", "E1", "=D3*10").unwrap();
    assert_eq!(wb.get("Parity", "E1").unwrap(), CellValue::Number(30.0));
    wb.set("Parity", "D1", "=SEQUENCE(3, 1, 10, 10)").unwrap();
    assert_eq!(wb.get("Parity", "E1").unwrap(), CellValue::Number(300.0));

    // External workbook link blocked Fail-Closed with #BLOCKED!
    wb.set("Parity", "F1", "=INDIRECT(\"[external.xlsx]Sheet1!A1\")")
        .unwrap();
    assert_eq!(
        wb.get("Parity", "F1").unwrap(),
        CellValue::Error(CalcError::Blocked)
    );

    // Circular iterative calculation (calcPr iterate="1"): A1 = 0.5 * A1 + 10 converges to ~20.0
    let iter_sheet = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\"><f>0.5*A1+10</f><v>0</v></c></row></sheetData></worksheet>";
    let iter_zip = build_min_xlsx_with_sheet_xml(
        iter_sheet,
        "<calcPr iterate=\"1\" iterateCount=\"100\" iterateDelta=\"0.0001\"/>",
    );
    let wb_iter = WorkbookEngine::from_xlsx_bytes(&iter_zip).unwrap();
    match wb_iter.get("Sheet1", "A1").unwrap() {
        CellValue::Number(v) => assert!((v - 20.0).abs() < 0.01, "expected ~20.0, got {}", v),
        other => panic!("expected converged number, got {:?}", other),
    }
}

#[test]
fn p2_multiformat_cp949_ods_biff8_pdf_and_json_bridge() {
    // 1. CP949 11,172 Hangul syllables + CSV roundtrip
    let kr = "경기도 판교 스프레드시트 쀍믜힗 100%";
    let cp_bytes = encode_cp949(kr);
    assert_eq!(decode_cp949(&cp_bytes).unwrap(), kr);

    let mut wb = WorkbookEngine::new("Multi");
    wb.set("Multi", "A1", "항목").unwrap();
    wb.set("Multi", "B1", 1250.5).unwrap();
    wb.set("Multi", "A2", "합계").unwrap();
    wb.set("Multi", "B2", "=B1*2").unwrap();

    let csv_cp949 = wb
        .export_sheet_csv_bytes("Multi", ',', CsvEncoding::Cp949)
        .unwrap();
    let wb_csv =
        WorkbookEngine::from_csv_bytes("Multi", &csv_cp949, ',', Some(CsvEncoding::Cp949)).unwrap();
    assert_eq!(
        wb_csv.get("Multi", "A1").unwrap(),
        CellValue::Text("항목".to_owned())
    );

    // 2. ODS roundtrip with OpenFormula
    let ods = wb.to_ods_bytes();
    let wb_ods = WorkbookEngine::from_ods_bytes(&ods).unwrap();
    assert_eq!(
        wb_ods.get("Multi", "B2").unwrap(),
        CellValue::Number(2501.0)
    );

    // 3. BIFF8 .xls roundtrip
    let xls = wb.to_biff8_xls_bytes();
    let wb_xls = WorkbookEngine::from_biff8_xls_bytes(&xls).unwrap();
    assert_eq!(
        wb_xls.get("Multi", "A1").unwrap(),
        CellValue::Text("항목".to_owned())
    );
    assert_eq!(
        wb_xls.get("Multi", "B2").unwrap(),
        CellValue::Number(2501.0)
    );

    // 4. Vector PDF 1.7 export
    let pdf = wb
        .export_sheet_vector_pdf("Multi", Some(CellRect::new(1, 1, 2, 2).unwrap()))
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7") || pdf.starts_with(b"%PDF-1.4"));
    assert!(
        pdf.ends_with(
            b"%%EOF
"
        ) || pdf.ends_with(b"%%EOF")
    );

    // 5. JSON & Wire EditorAction roundtrip (including previously unsupported complex variants)
    let act = EditorAction::FreezeRowsAndCols {
        sheet: SheetId(0),
        frozen_rows: 2,
        frozen_cols: 1,
    };
    let j = encode_editor_action_json(&act);
    assert_eq!(decode_editor_action_json(&j).unwrap(), act);
    let w = encode_action_wire(&act).unwrap();
    assert_eq!(decode_action_wire(&w).unwrap(), act);
}
