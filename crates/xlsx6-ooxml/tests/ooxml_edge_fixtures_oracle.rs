#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt::Write;
use xlsx6_grid::{
    CellAddr, CellRect, CellValue, ColorSpec, HyperlinkTarget, PaneQuadrant, PaneState,
};
use xlsx6_ooxml::{
    compare_ooxml_packages, decode_xlsx, encode_xlsx_package, read_opc_zip, write_opc_zip,
    DiffOptions,
};

fn base_opc_parts(
    workbook_path: &str,
    workbook_xml: &str,
    workbook_rels_xml: &str,
    styles_xml: &str,
    sheets: &[(&str, &str)],
    extra_parts: &[(&str, &str)],
) -> Vec<u8> {
    let mut m: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut ct = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>",
    );
    let _ = write!(
        ct,
        "<Override PartName=\"/{}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>",
        workbook_path
    );
    ct.push_str("<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>");
    for (p, _) in sheets {
        let _ = write!(
        ct,
            "<Override PartName=\"/{}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>",
            p
        );
    }
    ct.push_str("</Types>");
    m.insert("[Content_Types].xml".to_owned(), ct.into_bytes());

    let root_rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"{}\"/>\
</Relationships>",
        workbook_path
    );
    m.insert("_rels/.rels".to_owned(), root_rels.into_bytes());
    m.insert(workbook_path.to_owned(), workbook_xml.as_bytes().to_vec());

    let wb_dir = match workbook_path.rfind('/') {
        Some(i) => &workbook_path[..i],
        None => "",
    };
    let wb_name = match workbook_path.rfind('/') {
        Some(i) => &workbook_path[i + 1..],
        None => workbook_path,
    };
    let wb_rels_path = if wb_dir.is_empty() {
        format!("_rels/{}.rels", wb_name)
    } else {
        format!("{}/_rels/{}.rels", wb_dir, wb_name)
    };
    m.insert(wb_rels_path, workbook_rels_xml.as_bytes().to_vec());
    m.insert("xl/styles.xml".to_owned(), styles_xml.as_bytes().to_vec());
    for (p, body) in sheets {
        m.insert((*p).to_owned(), body.as_bytes().to_vec());
    }
    for (p, body) in extra_parts {
        m.insert((*p).to_owned(), body.as_bytes().to_vec());
    }
    write_opc_zip(&m)
}

const MIN_STYLES_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
<fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
<borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/></cellXfs>\
</styleSheet>";

#[test]
fn cleanroom_ooxml_edge_packages_symmetric_roundtrip_and_contracts() {
    // 1. Overlapping/single-cell bad merges + custom indexedColors
    let styles_indexed = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
<fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
<borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellXfs>\
<colors><indexedColors>\
<rgbColor rgb=\"00000000\"/><rgbColor rgb=\"00FFFFFF\"/><rgbColor rgb=\"00FF0000\"/>\
<rgbColor rgb=\"0000FF00\"/><rgbColor rgb=\"000000FF\"/><rgbColor rgb=\"00FFFF00\"/>\
<rgbColor rgb=\"00FF00FF\"/><rgbColor rgb=\"0000FFFF\"/><rgbColor rgb=\"00000000\"/>\
<rgbColor rgb=\"FFBDC0BF\"/>\
</indexedColors></colors></styleSheet>";
    let wb1 = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"S1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let rels1 = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";
    let sh1 = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"2\"><c r=\"B2\"><v>10</v></c></row></sheetData><mergeCells count=\"4\"><mergeCell ref=\"A1:A1\"/><mergeCell ref=\"B2:C3\"/><mergeCell ref=\"C3:D4\"/><mergeCell ref=\"E5:F6\"/></mergeCells></worksheet>";
    let raw_bad_merge = base_opc_parts(
        "xl/workbook.xml",
        wb1,
        rels1,
        styles_indexed,
        &[("xl/worksheets/sheet1.xml", sh1)],
        &[],
    );

    let bad_merge = decode_xlsx(&raw_bad_merge).unwrap();
    assert_eq!(
        bad_merge.sheets[0].merges,
        vec![
            CellRect::from_a1_range("B2:C3").unwrap(),
            CellRect::from_a1_range("E5:F6").unwrap(),
        ]
    );
    assert_eq!(
        bad_merge.styles.resolve_color_argb(ColorSpec::Indexed(9)),
        Some(0xFFBD_C0BF)
    );

    // 2. Pane states (FrozenSplit, Frozen, Split twips) + 4-quadrant selections + showGridLines/showRowColHeaders + calcPr
    let wb2 = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"FS\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"FR\" sheetId=\"2\" r:id=\"rId2\"/><sheet name=\"SP\" sheetId=\"3\" r:id=\"rId3\"/></sheets><calcPr fullCalcOnLoad=\"1\" iterateCount=\"1000\"/></workbook>";
    let rels2 = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet2.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet3.xml\"/></Relationships>";
    let s_fs = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetViews><sheetView showGridLines=\"0\" workbookViewId=\"0\"><pane xSplit=\"1\" ySplit=\"1\" topLeftCell=\"B2\" activePane=\"bottomRight\" state=\"frozenSplit\"/></sheetView></sheetViews><sheetData><row><c><v>77</v></c></row></sheetData><headerFooter><oddHeader>&amp;CReport</oddHeader></headerFooter></worksheet>";
    let s_fr = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetViews><sheetView showGridLines=\"1\" showRowColHeaders=\"0\" workbookViewId=\"0\"><pane ySplit=\"2\" topLeftCell=\"A3\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews><sheetData/></worksheet>";
    let s_sp = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetViews><sheetView workbookViewId=\"0\"><pane xSplit=\"19600\" ySplit=\"8120\" topLeftCell=\"G15\" activePane=\"bottomRight\" state=\"split\"/><selection activeCell=\"A1\" sqref=\"A1\"/><selection pane=\"topRight\" activeCell=\"G1\" sqref=\"G1\"/><selection pane=\"bottomLeft\" activeCell=\"A15\" sqref=\"A15\"/><selection pane=\"bottomRight\" activeCell=\"G15\" sqref=\"G15\"/></sheetView></sheetViews><sheetData/></worksheet>";
    let raw_panes = base_opc_parts(
        "xl/workbook.xml",
        wb2,
        rels2,
        MIN_STYLES_XML,
        &[
            ("xl/worksheets/sheet1.xml", s_fs),
            ("xl/worksheets/sheet2.xml", s_fr),
            ("xl/worksheets/sheet3.xml", s_sp),
        ],
        &[],
    );
    let pkg_panes = decode_xlsx(&raw_panes).unwrap();
    assert_eq!(
        pkg_panes.sheets[0].sheet_view.pane.unwrap().state,
        PaneState::FrozenSplit
    );
    assert!(!pkg_panes.sheets[0].show_grid_lines);
    assert_eq!(
        pkg_panes.sheets[0].get_value(CellAddr { row: 1, col: 1 }),
        CellValue::Number(77.0)
    );
    assert!(pkg_panes.sheets[0].header_footer.is_some());
    assert_eq!(
        pkg_panes.sheets[1].sheet_view.pane.unwrap().state,
        PaneState::Frozen
    );
    assert!(!pkg_panes.sheets[1].sheet_view.show_row_col_headers);
    let sp_pane = pkg_panes.sheets[2].sheet_view.pane.unwrap();
    assert_eq!(sp_pane.state, PaneState::Split);
    assert_eq!(sp_pane.x_split, 19600.0);
    assert_eq!(sp_pane.y_split, 8120.0);
    assert_eq!(pkg_panes.sheets[2].sheet_view.selections.len(), 4);
    assert_eq!(
        pkg_panes.sheets[2].sheet_view.selections[1].pane,
        Some(PaneQuadrant::TopRight)
    );
    assert!(pkg_panes.calc_pr.full_calc_on_load);
    assert_eq!(pkg_panes.calc_pr.iterate_count, 1000);

    // 3. Namespace-prefixed worksheet (<x:row>, <x:c>) + non-standard workbook path (xl/book_main.xml) + hyperlinks + dynamic arrays metadata.xml
    let wb3 = "<x:workbook xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><x:sheets><x:sheet name=\"Main\" sheetId=\"1\" r:id=\"rId1\"/><x:sheet name=\"Target\" sheetId=\"2\" r:id=\"rId2\"/></x:sheets></x:workbook>";
    let rels3 = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet2.xml\"/></Relationships>";
    let sh3_1 = "<x:worksheet xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><x:sheetData><x:row r=\"1\"><x:c r=\"A1\" cm=\"1\"><x:f t=\"array\" ref=\"A1:A2\">_xlfn.SEQUENCE(2)</x:f><x:v>1</x:v></x:c><x:c r=\"B1\"><x:v>2</x:v></x:c><x:c r=\"C1\"><x:v>3</x:v></x:c></x:row></x:sheetData><x:hyperlinks><x:hyperlink ref=\"A1\" r:id=\"rId1\"/><x:hyperlink ref=\"B1\" r:id=\"rId2\"/><x:hyperlink ref=\"C1\" location=\"Target!A1\"/></x:hyperlinks></x:worksheet>";
    let sh3_2 = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData/></worksheet>";
    let sh3_1_rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.org/docs\" TargetMode=\"External\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"mailto:ops@example.org\" TargetMode=\"External\"/></Relationships>";
    let meta_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><metadata xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><metadataTypes count=\"1\"><metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" cellMeta=\"1\"/></metadataTypes><cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata></metadata>";

    let raw_ns = base_opc_parts(
        "xl/book_main.xml",
        wb3,
        rels3,
        MIN_STYLES_XML,
        &[
            ("xl/worksheets/sheet1.xml", sh3_1),
            ("xl/worksheets/sheet2.xml", sh3_2),
        ],
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", sh3_1_rels),
            ("xl/metadata.xml", meta_xml),
        ],
    );
    let pkg_ns = decode_xlsx(&raw_ns).unwrap();
    assert!(pkg_ns.has_dynamic_arrays);
    let hls = &pkg_ns.sheets[0].hyperlinks;
    assert_eq!(hls.len(), 3);
    assert!(hls.iter().any(
        |h| matches!(&h.target, HyperlinkTarget::ExternalUrl(u) if u.starts_with("https://"))
    ));
    assert!(hls
        .iter()
        .any(|h| matches!(&h.target, HyperlinkTarget::ExternalUrl(u) if u.starts_with("mailto:"))));
    assert!(hls
        .iter()
        .any(|h| matches!(&h.target, HyperlinkTarget::InternalLocation(l) if l == "Target!A1")));

    for raw in [&raw_bad_merge, &raw_panes, &raw_ns] {
        let p1 = decode_xlsx(raw).unwrap();
        let re1 = encode_xlsx_package(&p1);
        let p2 = decode_xlsx(&re1).unwrap();
        let re2 = encode_xlsx_package(&p2);
        let p3 = decode_xlsx(&re2).unwrap();
        let diff = compare_ooxml_packages(&p2, &p3, &DiffOptions::default());
        assert!(diff.is_identical(), "roundtrip diff: {:?}", diff.mismatches);
    }
    let dyn_entries = read_opc_zip(&encode_xlsx_package(&pkg_ns)).unwrap();
    assert!(dyn_entries.contains_key("xl/metadata.xml"));
}
