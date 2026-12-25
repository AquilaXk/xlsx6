#[cfg(test)]
use super::*;

/// Artificial `Read` adapter delivering at most `step` bytes per `read()` call to stress
/// chunk-boundary splitting across tags, attributes, comments, CDATA, and multi-byte UTF-8.
struct ChunkedReader<'a> {
    data: &'a [u8],
    pos: usize,
    step: usize,
}

impl<'a> ChunkedReader<'a> {
    fn new(data: &'a [u8], step: usize) -> Self {
        Self {
            data,
            pos: 0,
            step: step.max(1),
        }
    }
}

impl<'a> Read for ChunkedReader<'a> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.data.len() {
            return Ok(0);
        }
        let take = out.len().min(self.step).min(self.data.len() - self.pos);
        out[..take].copy_from_slice(&self.data[self.pos..self.pos + take]);
        self.pos += take;
        Ok(take)
    }
}

fn cell_addr(r: u32, c: u16) -> CellAddr {
    CellAddr::new(r, c).expect("valid addr")
}

#[test]
fn streaming_roundtrip_all_cell_types_and_arbitrary_chunk_sizes() {
    let mut sst = CompactSst::new();
    let mut xml_out = Vec::new();

    let meta = StreamSheetMetadata {
        dimension: Some(CellRect::new(1, 1, 3, 6).expect("dim")),
        default_row_height: Some(15.0),
        default_col_width: Some(10.5),
        col_widths: vec![ColSpanWidth {
            min_col: 1,
            max_col: 3,
            width: 14.0,
            hidden: false,
        }],
    };

    let row1 = StreamRow {
        row_index: 1,
        height: Some(22.5),
        custom_height: true,
        hidden: false,
        outline_level: 0,
        cells: vec![
            StreamCell {
                addr: cell_addr(1, 1),
                value: CellValue::Text("Revenue & Costs <Q1> \"한국어\"".into()),
                style: StyleId(3),
                formula: None,
                raw_sst_index: None,
            },
            StreamCell {
                addr: cell_addr(1, 2),
                value: CellValue::Number(12345.678),
                style: StyleId(1),
                formula: None,
                raw_sst_index: None,
            },
            StreamCell {
                addr: cell_addr(1, 3),
                value: CellValue::Bool(true),
                style: StyleId(0),
                formula: None,
                raw_sst_index: None,
            },
            StreamCell {
                addr: cell_addr(1, 4),
                value: CellValue::Error(CalcError::DivZero),
                style: StyleId(0),
                formula: None,
                raw_sst_index: None,
            },
            StreamCell {
                addr: cell_addr(1, 5),
                value: CellValue::Text("A_x000A_B\nLine2".into()),
                style: StyleId(0),
                formula: None,
                raw_sst_index: None,
            },
        ],
    };

    let row2 = StreamRow {
        row_index: 2,
        height: None,
        custom_height: false,
        hidden: true,
        outline_level: 2,
        cells: vec![
            StreamCell {
                addr: cell_addr(2, 1),
                value: CellValue::Number(24691.356),
                style: StyleId(0),
                formula: Some(StreamFormula {
                    text: "B1*2".into(),
                    kind: StreamFormulaKind::Normal,
                }),
                raw_sst_index: None,
            },
            StreamCell {
                addr: cell_addr(2, 2),
                value: CellValue::Text("OK & Ready".into()),
                style: StyleId(0),
                formula: Some(StreamFormula {
                    text: "IF(C1,\"OK & Ready\",\"No\")".into(),
                    kind: StreamFormulaKind::DynamicArray,
                }),
                raw_sst_index: None,
            },
        ],
    };

    let mut writer = StreamingSheetWriter::new_shared(&mut xml_out, &mut sst);
    writer.begin_sheet(&meta).expect("begin");
    writer.write_row(&row1).expect("row1");
    writer.write_row(&row2).expect("row2");
    let sst_refs = writer.sst_total_refs();
    let (_, wstats) = writer
        .finish_sheet(Some(&StreamSheetFooter {
            auto_filter_ref: Some(CellRect::new(1, 1, 2, 5).expect("af")),
            merged_regions: vec![],
        }))
        .expect("finish");
    assert_eq!(wstats.rows_written, 2);
    assert_eq!(wstats.cells_written, 7);
    assert_eq!(wstats.formulas_written, 2);

    // Also roundtrip CompactSst through StreamingSstWriter -> StreamingSstReader!
    let mut sst_xml = Vec::new();
    write_compact_sst_streaming(&mut sst_xml, &sst, sst_refs).expect("write sst");
    let decoded_sst = read_compact_sst_streaming(
        ChunkedReader::new(&sst_xml, 3),
        StreamingSaxLimits::default(),
    )
    .expect("read sst");
    assert_eq!(decoded_sst.len(), sst.len());

    // Stress-read the worksheet XML across chunk sizes 1, 3, 7, 19, and 4096 bytes!
    for step in [1usize, 3, 7, 19, 4096] {
        let mut reader = StreamingSheetReader::new(
            ChunkedReader::new(&xml_out, step),
            Some(&decoded_sst),
            StreamingSaxLimits::default(),
        );
        let rows = reader.next_chunk(10).expect("read chunk");
        assert_eq!(rows.len(), 2, "step={}", step);
        assert_eq!(reader.metadata().dimension, meta.dimension);
        assert_eq!(reader.metadata().col_widths.len(), 1);
        assert_eq!(rows[0].height, Some(22.5));
        assert_eq!(
            rows[0].cells[0].value,
            CellValue::Text("Revenue & Costs <Q1> \"한국어\"".into())
        );
        assert_eq!(rows[0].cells[0].style, StyleId(3));
        assert_eq!(rows[0].cells[1].value, CellValue::Number(12345.678));
        assert_eq!(rows[0].cells[2].value, CellValue::Bool(true));
        assert_eq!(rows[0].cells[3].value, CellValue::Error(CalcError::DivZero));
        assert_eq!(
            rows[0].cells[4].value,
            CellValue::Text("A_x000A_B\nLine2".into())
        );
        assert!(rows[1].hidden);
        assert_eq!(rows[1].outline_level, 2);
        assert_eq!(
            rows[1].cells[0].formula.as_ref().map(|f| f.text.as_str()),
            Some("B1*2")
        );
        assert_eq!(
            rows[1].cells[1].formula.as_ref().map(|f| &f.kind),
            Some(&StreamFormulaKind::DynamicArray)
        );
    }
}

#[test]
fn shared_formula_translation_rich_inline_strings_and_rph_stripping() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- comment with <fake> tags & entities -->
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
<row r="2">
  <c r="A2" t="inlineStr"><is><r><t>Hello </t></r><r><t>World</t></r><rPh sb="0" eb="5"><t>PHONETIC</t></rPh></is></c>
  <c r="B2"><f t="shared" ref="B2:B4" si="0">SUM($A$1:A2)+IF(A2="A2",1,0)</f><v>10</v></c>
</row>
<row>
  <c r="B3"><f t="shared" si="0"/><v>20</v></c>
</row>
<row r="4">
  <c r="B4"><f t="shared" si="0"/><v>30</v></c>
</row>
  </sheetData>
</worksheet>"#;

    let mut reader = StreamingSheetReader::new(
        ChunkedReader::new(xml.as_bytes(), 5),
        None,
        StreamingSaxLimits::default(),
    );
    let rows = reader.next_chunk(10).expect("parse");
    assert_eq!(rows.len(), 3);
    // Rich inline string concatenated, <rPh> ignored
    assert_eq!(
        rows[0].cells[0].value,
        CellValue::Text("Hello World".into())
    );
    // Implicit sequential row 3 got translated shared formula!
    assert_eq!(rows[1].row_index, 3);
    assert_eq!(
        rows[1].cells[0].formula.as_ref().map(|f| f.text.as_str()),
        Some("SUM($A$1:A3)+IF(A3=\"A2\",1,0)")
    );
    // Row 4 translated shared formula preserves string literal "A2" and absolute $A$1!
    assert_eq!(
        rows[2].cells[0].formula.as_ref().map(|f| f.text.as_str()),
        Some("SUM($A$1:A4)+IF(A4=\"A2\",1,0)")
    );
    assert_eq!(reader.stats().shared_formulas_expanded, 2);
}

#[test]
fn high_volume_50k_row_streaming_keeps_bounded_buffer_memory() {
    let mut sink = Vec::new();
    let mut writer = StreamingSheetWriter::new_inline(&mut sink);
    writer
        .begin_sheet(&StreamSheetMetadata::default())
        .expect("begin");

    let total_rows = 50_000u32;
    for r in 1..=total_rows {
        let row = StreamRow {
            row_index: r,
            height: None,
            custom_height: false,
            hidden: false,
            outline_level: 0,
            cells: vec![
                StreamCell {
                    addr: cell_addr(r, 1),
                    value: CellValue::Number(r as f64),
                    style: StyleId(0),
                    formula: None,
                    raw_sst_index: None,
                },
                StreamCell {
                    addr: cell_addr(r, 2),
                    value: CellValue::Text(format!("Row-{}", r)),
                    style: StyleId(0),
                    formula: None,
                    raw_sst_index: None,
                },
            ],
        };
        writer.write_row(&row).expect("write row");
    }
    let (_, wstats) = writer.finish_sheet(None).expect("finish");
    assert_eq!(wstats.rows_written, total_rows as usize);
    assert_eq!(wstats.cells_written, (total_rows * 2) as usize);

    // Stream back in 1,000-row chunks with a 16 KiB I/O buffer
    let limits = StreamingSaxLimits {
        io_buffer_bytes: 16 * 1024,
        ..StreamingSaxLimits::default()
    };
    let mut reader = StreamingSheetReader::new(sink.as_slice(), None, limits);
    let mut chunk_count = 0usize;
    let mut sum_col1 = 0.0f64;
    reader
        .for_each_chunk(1_000, |chunk| {
            chunk_count += 1;
            for row in chunk {
                if let CellValue::Number(n) = row.cells[0].value {
                    sum_col1 += n;
                }
            }
            Ok(())
        })
        .expect("stream chunks");

    assert_eq!(chunk_count, 50);
    let expected_sum = (total_rows as f64) * ((total_rows + 1) as f64) / 2.0;
    assert_eq!(sum_col1, expected_sum);
    let rstats = reader.stats();
    assert_eq!(rstats.rows_emitted, total_rows as usize);
    // Peak lexer buffer stayed tiny (< 64 KiB) despite multi-megabyte worksheet XML!
    assert!(
        rstats.peak_buffer_bytes < 64 * 1024,
        "peak_buffer_bytes was {}",
        rstats.peak_buffer_bytes
    );
}

#[test]
fn fail_closed_security_limits_dtd_depth_rows_and_out_of_order_writer() {
    // 1. DTD/XXE split across 2-byte chunks is caught Fail-Closed
    let dtd = b"<?xml version=\"1.0\"?><!DOCTYPE sheet [<!ENTITY x \"y\">]><worksheet/>";
    let mut reader = StreamingSheetReader::new(
        ChunkedReader::new(dtd, 2),
        None,
        StreamingSaxLimits::default(),
    );
    assert_eq!(reader.next_row(), Err(OoxmlError::ForbiddenXmlDtdOrEntity));

    // 2. Depth limit exceeded
    let deep = b"<a><b><c><d><e/></d></c></b></a>";
    let mut deep_reader = StreamingSheetReader::new(
        deep.as_slice(),
        None,
        StreamingSaxLimits {
            max_xml_depth: 3,
            ..StreamingSaxLimits::default()
        },
    );
    assert_eq!(
        deep_reader.next_row(),
        Err(OoxmlError::SecurityLimitExceeded(
            "XML element nesting depth limit exceeded"
        ))
    );

    // 3. Row limit exceeded
    let two_rows = b"<worksheet><sheetData><row r=\"1\"/><row r=\"2\"/></sheetData></worksheet>";
    let mut row_lim = StreamingSheetReader::new(
        two_rows.as_slice(),
        None,
        StreamingSaxLimits {
            max_rows: 1,
            ..StreamingSaxLimits::default()
        },
    );
    assert!(row_lim.next_row().expect("row 1").is_some());
    assert_eq!(
        row_lim.next_row(),
        Err(OoxmlError::SecurityLimitExceeded(
            "worksheet row count exceeds max_rows limit"
        ))
    );

    // 4. Writer rejects non-monotonic rows
    let mut buf = Vec::new();
    let mut w = StreamingSheetWriter::new_inline(&mut buf);
    w.write_row(&StreamRow::new(5)).expect("row 5");
    assert!(matches!(
        w.write_row(&StreamRow::new(5)),
        Err(OoxmlError::MalformedXml(_))
    ));
}
