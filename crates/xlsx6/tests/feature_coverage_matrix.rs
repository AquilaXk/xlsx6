#![forbid(unsafe_code)]

//! Automated validation of `docs/FEATURE_COVERAGE_MATRIX.md`, plus expanded corpus tests for:
//! - Multi-sheet `.ods` (core + styled + OpenFormula + XXE/corrupt Fail-Closed)
//! - `.csv` (UTF-8, UTF-8 BOM, Korean CP949, RFC 4180 quoted newlines, `;` and `\t` delimiters)
//! - OOXML Slicers & Timelines (`xl/slicers/*`, `xl/slicerCaches/*`, `xl/timelines/*`,
//!   `xl/timelineCaches/*`) lossless OPC roundtrip + multi-slicer `BitsetSlicer` OLAP cross-filtering.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use xlsx6::formats::{
    decode_cp949, encode_cp949, evaluate_olap_cube, export_ods_styled_bytes,
    import_ods_styled_bytes, materialize_olap_cube_to_sheet, parse_rfc4180_records, BitsetSlicer,
    CsvEncoding, OlapCubeConfig, OlapMeasureOp, OlapShowAs, WorkbookFormatsExt,
};
use xlsx6::grid::{CellAddr, CellValue, SheetId, Style};
use xlsx6::ooxml::zip_opc::{read_opc_zip, write_opc_zip};
use xlsx6::{Formula, WorkbookEngine};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("resolve repository root")
}

#[test]
fn feature_coverage_matrix_doc_references_real_verified_samples() {
    let root = repo_root();
    let doc_path = root.join("docs/FEATURE_COVERAGE_MATRIX.md");
    let content = fs::read_to_string(&doc_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", doc_path.display()));

    let mut feature_rows = 0usize;
    let mut external_fixtures_checked = 0usize;
    let mut fail_closed_checked = 0usize;

    for line in content.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("| `F") {
            continue;
        }
        feature_rows += 1;
        let cols: Vec<&str> = trimmed.split('|').map(str::trim).collect();
        assert!(
            cols.len() >= 6,
            "matrix row must have at least 5 columns: {trimmed}"
        );
        let feature_id = cols[1].trim_matches('`');
        let samples_col = cols[4];
        let mut backtick_paths = Vec::new();
        let mut rest = samples_col;
        while let Some(start) = rest.find('`') {
            let after = &rest[start + 1..];
            if let Some(end) = after.find('`') {
                backtick_paths.push(&after[..end]);
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        assert!(
            !backtick_paths.is_empty(),
            "feature {feature_id} must cite at least one fixture/test sample"
        );

        for sample in backtick_paths {
            if sample.starts_with("tests/fixtures/external/") || sample.starts_with("assets/") {
                let abs = root.join(sample);
                assert!(
                    abs.is_file(),
                    "feature {feature_id} cites missing sample {}",
                    abs.display()
                );
                if sample.starts_with("tests/fixtures/external/") {
                    let raw = fs::read(&abs).expect("read corpus fixture");
                    if feature_id == "F19" {
                        let lower = sample.to_ascii_lowercase();
                        if lower.ends_with(".xls") {
                            assert!(
                                WorkbookEngine::from_biff8_xls_bytes(&raw).is_err(),
                                "F19 legacy/malformed .xls sample {sample} must fail closed"
                            );
                        } else {
                            assert!(
                                WorkbookEngine::from_xlsx_bytes_cached(&raw).is_err(),
                                "F19 malformed/encrypted OOXML sample {sample} must fail closed"
                            );
                        }
                        fail_closed_checked += 1;
                    } else if sample.to_ascii_lowercase().ends_with(".xls") {
                        let wb = WorkbookEngine::from_biff8_xls_bytes(&raw)
                            .unwrap_or_else(|e| panic!("failed to decode {sample}: {e:?}"));
                        assert!(wb.sheet_count() >= 1, "{sample} must have >=1 sheet");
                    } else {
                        let wb = WorkbookEngine::from_xlsx_bytes_cached(&raw)
                            .unwrap_or_else(|e| panic!("failed to decode {sample}: {e:?}"));
                        assert!(wb.sheet_count() >= 1, "{sample} must have >=1 sheet");
                    }
                    external_fixtures_checked += 1;
                }
            }
        }
    }

    assert!(
        feature_rows >= 20,
        "expected >= 20 feature rows in docs/FEATURE_COVERAGE_MATRIX.md, found {feature_rows}"
    );
    assert!(
        external_fixtures_checked >= 25,
        "expected >= 25 real corpus fixtures validated by matrix, found {external_fixtures_checked}"
    );
    assert!(
        fail_closed_checked >= 3,
        "expected >= 3 Fail-Closed F19 samples validated, found {fail_closed_checked}"
    );
}

#[test]
fn ods_multisheet_styled_openformula_and_fail_closed_corpus() {
    let mut wb = WorkbookEngine::new("Ledger");
    let summary_id = wb.add_sheet("Summary");

    let header_style = Style::new().bold().fill("#1F4E79").color("#FFFFFF");

    wb.set_styled(SheetId(0), "A1", "Account", &header_style)
        .expect("A1");
    wb.set_styled(SheetId(0), "B1", "Amount", &header_style)
        .expect("B1");
    wb.set_styled(SheetId(0), "C1", "Active", &header_style)
        .expect("C1");

    wb.set(SheetId(0), "A2", "매출액 (KRW)").expect("A2");
    wb.set(SheetId(0), "B2", 125_400.5).expect("B2");
    wb.set(SheetId(0), "C2", true).expect("C2");

    wb.set(SheetId(0), "A3", "영업비용 & 세금 <Q4>")
        .expect("A3");
    wb.set(SheetId(0), "B3", -42_150.25).expect("B3");
    wb.set(SheetId(0), "C3", false).expect("C3");

    wb.set(SheetId(0), "A4", "Net").expect("A4");
    wb.set(SheetId(0), "B4", Formula("=SUM(B2:B3)"))
        .expect("B4");
    wb.set(SheetId(0), "C4", Formula("=1/0")).expect("C4");

    wb.set(summary_id, "A1", "Ledger Net").expect("Summary A1");
    wb.set(summary_id, "B1", Formula("=Ledger!B4"))
        .expect("Summary B1");
    wb.set(summary_id, "B2", Formula("=IF(B1>0,B1*1.1,0)"))
        .expect("Summary B2");
    wb.recalculate_all();

    // 1. Core ODS roundtrip
    let ods_core = wb.to_ods_bytes();
    assert_eq!(&ods_core[0..2], b"PK");
    let mut back_core = WorkbookEngine::from_ods_bytes(&ods_core).expect("decode core .ods");
    back_core.recalculate_all();
    assert_eq!(back_core.sheet_count(), 2);
    assert_eq!(
        back_core.get_value(SheetId(0), CellAddr::from_a1("A2").expect("A2")),
        CellValue::Text("매출액 (KRW)".to_owned())
    );
    assert_eq!(
        back_core.get_value(SheetId(0), CellAddr::from_a1("A3").expect("A3")),
        CellValue::Text("영업비용 & 세금 <Q4>".to_owned())
    );
    assert_eq!(
        back_core.get_value(SheetId(0), CellAddr::from_a1("C2").expect("C2")),
        CellValue::Bool(true)
    );
    assert_eq!(
        back_core.get_value(SheetId(0), CellAddr::from_a1("C3").expect("C3")),
        CellValue::Bool(false)
    );
    match back_core.get_value(SheetId(0), CellAddr::from_a1("B4").expect("B4")) {
        CellValue::Number(v) => assert!((v - 83_250.25).abs() < 1e-4, "got {v}"),
        other => panic!("expected numeric SUM in core ODS, got {other:?}"),
    }
    match back_core.get_value(SheetId(1), CellAddr::from_a1("B1").expect("B1")) {
        CellValue::Number(v) => assert!((v - 83_250.25).abs() < 1e-4, "got {v}"),
        other => panic!("expected cross-sheet ref in core ODS, got {other:?}"),
    }

    // 2. Styled ODS roundtrip
    let ods_styled = export_ods_styled_bytes(&wb).expect("export styled .ods");
    let mut back_styled = import_ods_styled_bytes(&ods_styled).expect("decode styled .ods");
    back_styled.recalculate_all();
    assert_eq!(back_styled.sheet_count(), 2);
    assert_eq!(
        back_styled.get_value(SheetId(0), CellAddr::from_a1("A2").expect("A2")),
        CellValue::Text("매출액 (KRW)".to_owned())
    );
    match back_styled.get_value(SheetId(0), CellAddr::from_a1("B4").expect("B4")) {
        CellValue::Number(v) => assert!((v - 83_250.25).abs() < 1e-4, "got {v}"),
        other => panic!("expected numeric SUM in styled ODS, got {other:?}"),
    }

    // 3. Fail-Closed XXE & corrupt ZIP rejection in ODS
    let mut xxe_parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    xxe_parts.insert(
        "mimetype".to_owned(),
        b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
    );
    xxe_parts.insert(
        "content.xml".to_owned(),
        b"<?xml version=\"1.0\"?><!DOCTYPE office:document-content [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]><office:document-content/>".to_vec(),
    );
    let xxe_zip = write_opc_zip(&xxe_parts);
    assert!(
        WorkbookEngine::from_ods_bytes(&xxe_zip).is_err(),
        "ODS decoder must reject DTD/XXE payloads fail-closed"
    );
    assert!(
        WorkbookEngine::from_ods_bytes(b"not-a-valid-zip-archive").is_err(),
        "ODS decoder must reject corrupt bytes fail-closed"
    );
}

#[test]
fn csv_utf8_bom_cp949_rfc4180_and_delimiters_corpus() {
    let mut wb = WorkbookEngine::new("LedgerCSV");
    wb.set(SheetId(0), "A1", "부서").expect("A1");
    wb.set(SheetId(0), "B1", "메모").expect("B1");
    wb.set(SheetId(0), "C1", "금액").expect("C1");
    wb.set(SheetId(0), "D1", "확정").expect("D1");

    wb.set(SheetId(0), "A2", "재무팀").expect("A2");
    wb.set(SheetId(0), "B2", "1분기, \"핵심\" 조정\n재검토")
        .expect("B2");
    wb.set(SheetId(0), "C2", 9_876.5).expect("C2");
    wb.set(SheetId(0), "D2", true).expect("D2");

    wb.set(SheetId(0), "A3", "개발팀").expect("A3");
    wb.set(SheetId(0), "B3", "정상").expect("B3");
    wb.set(SheetId(0), "C3", -420.0).expect("C3");
    wb.set(SheetId(0), "D3", false).expect("D3");

    // UTF-8 BOM with comma delimiter
    let bom_csv = wb
        .export_sheet_csv_bytes(0usize, ',', CsvEncoding::Utf8Bom)
        .expect("export UTF-8 BOM CSV");
    assert_eq!(&bom_csv[0..3], &[0xEF, 0xBB, 0xBF]);
    let from_bom =
        WorkbookEngine::from_csv_bytes("FromBom", &bom_csv, ',', None).expect("import BOM CSV");
    assert_eq!(
        from_bom.get_value(SheetId(0), CellAddr::from_a1("A1").expect("A1")),
        CellValue::Text("부서".to_owned())
    );
    assert_eq!(
        from_bom.get_value(SheetId(0), CellAddr::from_a1("B2").expect("B2")),
        CellValue::Text("1분기, \"핵심\" 조정\n재검토".to_owned())
    );
    assert_eq!(
        from_bom.get_value(SheetId(0), CellAddr::from_a1("C2").expect("C2")),
        CellValue::Number(9_876.5)
    );
    assert_eq!(
        from_bom.get_value(SheetId(0), CellAddr::from_a1("D2").expect("D2")),
        CellValue::Bool(true)
    );

    // Semicolon and tab delimiters
    for delim in [';', '\t'] {
        let encoded = wb
            .export_sheet_csv_bytes(0usize, delim, CsvEncoding::Utf8)
            .expect("export delimited CSV");
        let back =
            WorkbookEngine::from_csv_bytes("Delim", &encoded, delim, Some(CsvEncoding::Utf8))
                .expect("import delimited CSV");
        assert_eq!(
            back.get_value(SheetId(0), CellAddr::from_a1("A3").expect("A3")),
            CellValue::Text("개발팀".to_owned())
        );
        assert_eq!(
            back.get_value(SheetId(0), CellAddr::from_a1("C3").expect("C3")),
            CellValue::Number(-420.0)
        );
    }

    // Korean CP949 export + explicit and auto-detected import
    let cp949_csv = wb
        .export_sheet_csv_bytes(0usize, ',', CsvEncoding::Cp949)
        .expect("export CP949 CSV");
    assert!(
        std::str::from_utf8(&cp949_csv).is_err(),
        "Korean CP949 payload must not be valid UTF-8"
    );
    let from_cp949 = WorkbookEngine::from_csv_bytes("FromCp949", &cp949_csv, ',', None)
        .expect("auto-detect CP949 CSV");
    assert_eq!(
        from_cp949.get_value(SheetId(0), CellAddr::from_a1("A2").expect("A2")),
        CellValue::Text("재무팀".to_owned())
    );
    let roundtrip_cp = decode_cp949(&encode_cp949("가나다라마바사 12345")).expect("CP949 codec");
    assert_eq!(roundtrip_cp, "가나다라마바사 12345");

    // RFC 4180 multi-line quoted fields & empty trailing cells
    let rfc = parse_rfc4180_records(
        "col1,col2,col3\r\n\"line1\r\nline2\",\"a\"\"b\",\r\n10,20,30\r\n",
        ',',
    );
    assert_eq!(rfc.len(), 3);
    assert_eq!(rfc[1], vec!["line1\r\nline2", "a\"b", ""]);
    assert_eq!(rfc[2], vec!["10", "20", "30"]);
}

#[test]
fn slicer_and_timeline_ooxml_preservation_and_olap_cross_filtering() {
    // Part A: Build a real OOXML package containing Slicer + SlicerCache + Timeline + TimelineCache
    // parts, relationships, and [Content_Types].xml overrides, and verify lossless preservation
    // across decode -> cell edit -> recalc -> re-encode -> reload.
    let mut seed = WorkbookEngine::new("Dashboard");
    seed.set(SheetId(0), "A1", "Region").expect("A1");
    seed.set(SheetId(0), "B1", "Quarter").expect("B1");
    seed.set(SheetId(0), "C1", "Sales").expect("C1");
    seed.set(SheetId(0), "A2", "APAC").expect("A2");
    seed.set(SheetId(0), "B2", "2026-Q1").expect("B2");
    seed.set(SheetId(0), "C2", 100.0).expect("C2");
    seed.set(SheetId(0), "D2", Formula("=C2*2")).expect("D2");
    seed.recalculate_all();

    let base_bytes = seed.to_xlsx_bytes();
    let mut parts = read_opc_zip(&base_bytes).expect("read base OPC zip");

    let slicer_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<slicers xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main">
  <slicer name="RegionSlicer" cache="Slicer_Region" caption="Region" columnCount="1"/>
</slicers>"#
        .to_vec();
    let slicer_cache_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<slicerCacheDefinition xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" name="Slicer_Region" sourceName="Region"/>"#
        .to_vec();
    let timeline_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<timelines xmlns="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main">
  <timeline name="QuarterTimeline" cache="NativeTimeline_Quarter" caption="Quarter" level="1"/>
</timelines>"#
        .to_vec();
    let timeline_cache_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<timelineCacheDefinition xmlns="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main" name="NativeTimeline_Quarter" sourceName="Quarter"/>"#
        .to_vec();

    parts.insert("xl/slicers/slicer1.xml".to_owned(), slicer_xml.clone());
    parts.insert(
        "xl/slicerCaches/slicerCache1.xml".to_owned(),
        slicer_cache_xml.clone(),
    );
    parts.insert(
        "xl/timelines/timeline1.xml".to_owned(),
        timeline_xml.clone(),
    );
    parts.insert(
        "xl/timelineCaches/timelineCache1.xml".to_owned(),
        timeline_cache_xml.clone(),
    );

    let sheet_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdSlicer1" Type="http://schemas.microsoft.com/office/2007/relationships/slicer" Target="../slicers/slicer1.xml"/>
  <Relationship Id="rIdTimeline1" Type="http://schemas.microsoft.com/office/2011/relationships/timeline" Target="../timelines/timeline1.xml"/>
</Relationships>"#
        .to_vec();
    parts.insert("xl/worksheets/_rels/sheet1.xml.rels".to_owned(), sheet_rels);

    let ct_raw = String::from_utf8(
        parts
            .get("[Content_Types].xml")
            .expect("content types")
            .clone(),
    )
    .expect("utf8 content types");
    let extra_ct = concat!(
        "<Override PartName=\"/xl/slicers/slicer1.xml\" ContentType=\"application/vnd.ms-excel.slicer+xml\"/>",
        "<Override PartName=\"/xl/slicerCaches/slicerCache1.xml\" ContentType=\"application/vnd.ms-excel.slicerCache+xml\"/>",
        "<Override PartName=\"/xl/timelines/timeline1.xml\" ContentType=\"application/vnd.ms-excel.timeline+xml\"/>",
        "<Override PartName=\"/xl/timelineCaches/timelineCache1.xml\" ContentType=\"application/vnd.ms-excel.timelineCache+xml\"/>",
        "</Types>"
    );
    let patched_ct = ct_raw.replacen("</Types>", extra_ct, 1);
    parts.insert("[Content_Types].xml".to_owned(), patched_ct.into_bytes());

    let wb_rels_raw = String::from_utf8(
        parts
            .get("xl/_rels/workbook.xml.rels")
            .expect("workbook rels")
            .clone(),
    )
    .expect("utf8 wb rels");
    let extra_wb_rels = concat!(
        "<Relationship Id=\"rIdSlicerCache1\" Type=\"http://schemas.microsoft.com/office/2007/relationships/slicerCache\" Target=\"slicerCaches/slicerCache1.xml\"/>",
        "<Relationship Id=\"rIdTimelineCache1\" Type=\"http://schemas.microsoft.com/office/2011/relationships/timelineCache\" Target=\"timelineCaches/timelineCache1.xml\"/>",
        "</Relationships>"
    );
    let patched_wb_rels = wb_rels_raw.replacen("</Relationships>", extra_wb_rels, 1);
    parts.insert(
        "xl/_rels/workbook.xml.rels".to_owned(),
        patched_wb_rels.into_bytes(),
    );

    let with_slicers_bytes = write_opc_zip(&parts);
    let mut loaded =
        WorkbookEngine::from_xlsx_bytes_cached(&with_slicers_bytes).expect("decode slicer xlsx");
    loaded.set(SheetId(0), "C2", 250.0).expect("mutate C2");
    loaded.recalculate_all();
    assert_eq!(
        loaded.get_value(SheetId(0), CellAddr::from_a1("D2").expect("D2")),
        CellValue::Number(500.0)
    );

    let saved = loaded.to_xlsx_bytes();
    let saved_parts = read_opc_zip(&saved).expect("read roundtripped zip");
    assert_eq!(
        saved_parts.get("xl/slicers/slicer1.xml"),
        Some(&slicer_xml),
        "xl/slicers/slicer1.xml must survive roundtrip byte-for-byte"
    );
    assert_eq!(
        saved_parts.get("xl/slicerCaches/slicerCache1.xml"),
        Some(&slicer_cache_xml),
        "xl/slicerCaches/slicerCache1.xml must survive roundtrip byte-for-byte"
    );
    assert_eq!(
        saved_parts.get("xl/timelines/timeline1.xml"),
        Some(&timeline_xml),
        "xl/timelines/timeline1.xml must survive roundtrip byte-for-byte"
    );
    assert_eq!(
        saved_parts.get("xl/timelineCaches/timelineCache1.xml"),
        Some(&timeline_cache_xml),
        "xl/timelineCaches/timelineCache1.xml must survive roundtrip byte-for-byte"
    );
    let saved_ct = String::from_utf8(
        saved_parts
            .get("[Content_Types].xml")
            .expect("saved content types")
            .clone(),
    )
    .expect("utf8 saved ct");
    assert!(saved_ct.contains("/xl/slicers/slicer1.xml"));
    assert!(saved_ct.contains("/xl/timelines/timeline1.xml"));

    // Part B: Multi-slicer OLAP cube + timeline quarter window cross-filtering
    // Columns: 0=Region, 1=Quarter (Timeline), 2=Product, 3=Revenue
    let rows = vec![
        vec![
            CellValue::Text("APAC".into()),
            CellValue::Text("2026-Q1".into()),
            CellValue::Text("Core".into()),
            CellValue::Number(120.0),
        ],
        vec![
            CellValue::Text("APAC".into()),
            CellValue::Text("2026-Q2".into()),
            CellValue::Text("Core".into()),
            CellValue::Number(180.0),
        ],
        vec![
            CellValue::Text("APAC".into()),
            CellValue::Text("2026-Q3".into()),
            CellValue::Text("Pro".into()),
            CellValue::Number(240.0),
        ],
        vec![
            CellValue::Text("EMEA".into()),
            CellValue::Text("2026-Q1".into()),
            CellValue::Text("Core".into()),
            CellValue::Number(90.0),
        ],
        vec![
            CellValue::Text("EMEA".into()),
            CellValue::Text("2026-Q2".into()),
            CellValue::Text("Pro".into()),
            CellValue::Number(210.0),
        ],
        vec![
            CellValue::Text("NA".into()),
            CellValue::Text("2026-Q2".into()),
            CellValue::Text("Core".into()),
            CellValue::Number(300.0),
        ],
    ];

    let region_slicer = BitsetSlicer::build(
        &rows,
        0,
        BTreeSet::from(["APAC".to_owned(), "EMEA".to_owned()]),
    );
    let timeline_slicer = BitsetSlicer::build(
        &rows,
        1,
        BTreeSet::from(["2026-Q1".to_owned(), "2026-Q2".to_owned()]),
    );

    let cfg = OlapCubeConfig {
        row_dims: vec![0],
        col_dims: vec![2],
        measure_col: 3,
        op: OlapMeasureOp::Sum,
        show_as: OlapShowAs::Normal,
        include_row_grand_totals: true,
        include_col_grand_totals: true,
        top_n_rows: None,
    };
    let cube = evaluate_olap_cube(
        &rows,
        &cfg,
        &[region_slicer.clone(), timeline_slicer.clone()],
    );
    assert_eq!(cube.active_source_rows, 4);
    assert!((cube.grand_total - 600.0).abs() < 1e-9);

    let pct_cfg = OlapCubeConfig {
        show_as: OlapShowAs::PctOfGrandTotal,
        ..cfg.clone()
    };
    let pct_cube = evaluate_olap_cube(&rows, &pct_cfg, &[region_slicer, timeline_slicer]);
    let pct_sum: f64 = pct_cube.matrix.iter().flatten().copied().sum();
    assert!(
        (pct_sum - 1.0).abs() < 1e-9,
        "pct sum should be 1.0, got {pct_sum}"
    );

    let mut out_wb = WorkbookEngine::new("OlapView");
    materialize_olap_cube_to_sheet(
        &mut out_wb,
        SheetId(0),
        CellAddr::from_a1("A1").expect("A1"),
        &cube,
    )
    .expect("materialize OLAP cube");
    assert_eq!(
        out_wb.get_value(SheetId(0), CellAddr::from_a1("B1").expect("B1")),
        CellValue::Text("Core".to_owned())
    );
    assert_eq!(
        out_wb.get_value(SheetId(0), CellAddr::from_a1("D1").expect("D1")),
        CellValue::Text("Grand Total".to_owned())
    );
    assert_eq!(
        out_wb.get_value(SheetId(0), CellAddr::from_a1("A2").expect("A2")),
        CellValue::Text("APAC".to_owned())
    );
}
