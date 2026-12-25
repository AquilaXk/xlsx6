use super::*;

// ---------------------------------------------------------------------------
// StreamingSheetReader<R: Read>
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RawCellType {
    Number,
    SharedString,
    InlineString,
    FormulaString,
    Bool,
    Error,
    IsoDate,
}

impl RawCellType {
    pub(super) fn from_attr(t: Option<&str>) -> Self {
        match t {
            Some("s") => RawCellType::SharedString,
            Some("inlineStr") => RawCellType::InlineString,
            Some("str") => RawCellType::FormulaString,
            Some("b") => RawCellType::Bool,
            Some("e") => RawCellType::Error,
            Some("d") => RawCellType::IsoDate,
            _ => RawCellType::Number,
        }
    }
}

/// Low-memory streaming OOXML worksheet SAX reader (`xl/worksheets/sheetN.xml`).
///
/// Emits rows one-by-one (`next_row`) or in fixed-size chunks (`next_chunk`) without ever
/// materializing the full worksheet XML or DOM in memory.
pub struct StreamingSheetReader<'sst, R: Read> {
    lexer: IncrementalXmlLexer<R>,
    limits: StreamingSaxLimits,
    sst: Option<&'sst CompactSst>,
    metadata: StreamSheetMetadata,
    shared_formulas: SharedFormulaTable,
    stats: StreamingReadStats,
    in_sheet_data: bool,
    finished: bool,
    last_row_index: u32,
}

impl<'sst, R: Read> StreamingSheetReader<'sst, R> {
    /// Creates a new streaming worksheet reader with optional attached `CompactSst`.
    pub fn new(reader: R, sst: Option<&'sst CompactSst>, limits: StreamingSaxLimits) -> Self {
        Self {
            lexer: IncrementalXmlLexer::new(reader, limits),
            limits,
            sst,
            metadata: StreamSheetMetadata::default(),
            shared_formulas: SharedFormulaTable::new(),
            stats: StreamingReadStats::default(),
            in_sheet_data: false,
            finished: false,
            last_row_index: 0,
        }
    }

    /// Returns parsed worksheet metadata (`<dimension>`, `<sheetFormatPr>`, `<cols>`).
    #[inline]
    pub fn metadata(&self) -> &StreamSheetMetadata {
        &self.metadata
    }

    /// Returns live streaming statistics.
    pub fn stats(&self) -> StreamingReadStats {
        let mut s = self.stats;
        s.bytes_read = self.lexer.bytes_read();
        s.peak_buffer_bytes = self.lexer.peak_buffer_bytes();
        s
    }

    /// Reads the next complete `<row>` from the worksheet stream, returning `Ok(None)` at EOF
    /// or after `</sheetData>`.
    pub fn next_row(&mut self) -> Result<Option<StreamRow>, OoxmlError> {
        if self.finished {
            return Ok(None);
        }

        loop {
            let tok = self.lexer.next_token()?;
            match tok {
                SaxToken::Eof => {
                    self.finished = true;
                    return Ok(None);
                }
                SaxToken::StartElement {
                    local_name,
                    attrs,
                    self_closing,
                } => match local_name.as_str() {
                    "dimension" if !self.in_sheet_data => {
                        if let Some(r) = attr_lookup(&attrs, "ref") {
                            if let Ok(rect) = CellRect::from_a1_range_lenient(r) {
                                self.metadata.dimension = Some(rect);
                            }
                        }
                    }
                    "sheetFormatPr" if !self.in_sheet_data => {
                        if let Some(h) = attr_lookup(&attrs, "defaultRowHeight") {
                            self.metadata.default_row_height = h.parse::<f64>().ok();
                        }
                        if let Some(w) = attr_lookup(&attrs, "defaultColWidth") {
                            self.metadata.default_col_width = w.parse::<f64>().ok();
                        }
                    }
                    "col" if !self.in_sheet_data => {
                        if let (Some(min_s), Some(max_s)) =
                            (attr_lookup(&attrs, "min"), attr_lookup(&attrs, "max"))
                        {
                            if let (Ok(min_c), Ok(max_c)) =
                                (min_s.parse::<u16>(), max_s.parse::<u16>())
                            {
                                let width = attr_lookup(&attrs, "width")
                                    .and_then(|w| w.parse::<f64>().ok())
                                    .unwrap_or(8.43);
                                let hidden = attr_lookup(&attrs, "hidden")
                                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                    .unwrap_or(false);
                                self.metadata.col_widths.push(ColSpanWidth {
                                    min_col: min_c,
                                    max_col: max_c,
                                    width,
                                    hidden,
                                });
                            }
                        }
                    }
                    "sheetData" => {
                        if self_closing {
                            self.finished = true;
                            return Ok(None);
                        }
                        self.in_sheet_data = true;
                    }
                    "row" if self.in_sheet_data => {
                        if self.stats.rows_emitted >= self.limits.max_rows {
                            return Err(OoxmlError::SecurityLimitExceeded(
                                "worksheet row count exceeds max_rows limit",
                            ));
                        }
                        let row = self.parse_row_element(&attrs, self_closing)?;
                        self.stats.rows_emitted += 1;
                        return Ok(Some(row));
                    }
                    _ => {}
                },
                SaxToken::EndElement { local_name } if local_name == "sheetData" => {
                    self.in_sheet_data = false;
                    self.finished = true;
                    return Ok(None);
                }
                _ => {}
            }
        }
    }

    /// Reads up to `max_rows` rows in a single batch for chunked ETL / ingestion pipelines.
    pub fn next_chunk(&mut self, max_rows: usize) -> Result<Vec<StreamRow>, OoxmlError> {
        let cap = max_rows.max(1);
        let mut chunk = Vec::with_capacity(cap.min(4096));
        for _ in 0..cap {
            match self.next_row()? {
                Some(row) => chunk.push(row),
                None => break,
            }
        }
        Ok(chunk)
    }

    /// Streams the entire worksheet in chunks of `chunk_rows` rows, invoking `handler` for each
    /// non-empty chunk so caller memory stays O(`chunk_rows`).
    pub fn for_each_chunk<F>(&mut self, chunk_rows: usize, mut handler: F) -> Result<(), OoxmlError>
    where
        F: FnMut(Vec<StreamRow>) -> Result<(), OoxmlError>,
    {
        let cap = chunk_rows.max(1);
        loop {
            let chunk = self.next_chunk(cap)?;
            if chunk.is_empty() {
                break;
            }
            handler(chunk)?;
        }
        Ok(())
    }

    pub(super) fn parse_row_element(
        &mut self,
        row_attrs: &[(String, String)],
        self_closing: bool,
    ) -> Result<StreamRow, OoxmlError> {
        let row_index = match attr_lookup(row_attrs, "r") {
            Some(r_str) => {
                let parsed = r_str
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| OoxmlError::MalformedXml("invalid <row r=...> index"))?;
                if parsed == 0 || parsed > EXCEL_MAX_ROWS {
                    return Err(OoxmlError::SecurityLimitExceeded(
                        "row index outside spreadsheet 1..=1048576 bounds",
                    ));
                }
                parsed
            }
            None => self.last_row_index.saturating_add(1),
        };
        self.last_row_index = row_index;

        let mut row = StreamRow {
            row_index,
            height: attr_lookup(row_attrs, "ht").and_then(|s| s.parse::<f64>().ok()),
            custom_height: attr_lookup(row_attrs, "customHeight")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
            hidden: attr_lookup(row_attrs, "hidden")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
            outline_level: attr_lookup(row_attrs, "outlineLevel")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0),
            cells: Vec::new(),
        };

        if self_closing {
            return Ok(row);
        }

        let mut next_col_implicit = 1u16;
        loop {
            match self.lexer.next_token()? {
                SaxToken::Eof => {
                    return Err(OoxmlError::MalformedXml("unexpected EOF inside <row>"));
                }
                SaxToken::EndElement { local_name } if local_name == "row" => {
                    break;
                }
                SaxToken::StartElement {
                    local_name,
                    attrs,
                    self_closing: cell_self_closing,
                } if local_name == "c" => {
                    if row.cells.len() >= self.limits.max_cells_per_row {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "row cell count exceeds max_cells_per_row",
                        ));
                    }
                    if self.stats.cells_emitted >= self.limits.max_cells {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "worksheet cell count exceeds max_cells",
                        ));
                    }
                    let cell = self.parse_cell_element(
                        row_index,
                        next_col_implicit,
                        &attrs,
                        cell_self_closing,
                    )?;
                    next_col_implicit = cell.addr.col.saturating_add(1);
                    self.stats.cells_emitted += 1;
                    row.cells.push(cell);
                }
                _ => {}
            }
        }
        Ok(row)
    }

    pub(super) fn parse_cell_element(
        &mut self,
        row_index: u32,
        implicit_col: u16,
        cell_attrs: &[(String, String)],
        self_closing: bool,
    ) -> Result<StreamCell, OoxmlError> {
        let addr = match attr_lookup(cell_attrs, "r") {
            Some(r_str) => CellAddr::from_a1_lenient(r_str)
                .map_err(|_| OoxmlError::MalformedXml("invalid <c r=...> A1 coordinate"))?,
            None => CellAddr::new(row_index, implicit_col)
                .map_err(|_| OoxmlError::SecurityLimitExceeded("implicit column out of bounds"))?,
        };

        let style = attr_lookup(cell_attrs, "s")
            .and_then(|s| s.parse::<u16>().ok())
            .map(StyleId)
            .unwrap_or(StyleId(0));
        let raw_type = RawCellType::from_attr(attr_lookup(cell_attrs, "t"));
        let has_cm_dyn = attr_lookup(cell_attrs, "cm")
            .map(|v| v != "0" && !v.is_empty())
            .unwrap_or(false);

        if self_closing {
            return Ok(StreamCell {
                addr,
                value: CellValue::Blank,
                style,
                formula: None,
                raw_sst_index: None,
            });
        }

        let mut in_v = false;
        let mut in_f = false;
        let mut in_is = false;
        let mut in_is_t = false;
        let mut rph_depth = 0usize;

        let mut v_text = String::new();
        let mut saw_v = false;
        let mut is_text = String::new();
        let mut saw_is = false;

        let mut f_text = String::new();
        let mut saw_f = false;
        let mut f_kind = StreamFormulaKind::Normal;

        loop {
            match self.lexer.next_token()? {
                SaxToken::Eof => {
                    return Err(OoxmlError::MalformedXml("unexpected EOF inside <c>"));
                }
                SaxToken::EndElement { local_name } => match local_name.as_str() {
                    "c" => break,
                    "v" => in_v = false,
                    "f" => in_f = false,
                    "is" => {
                        in_is = false;
                        in_is_t = false;
                        rph_depth = 0;
                    }
                    "t" => in_is_t = false,
                    "rPh" => rph_depth = rph_depth.saturating_sub(1),
                    _ => {}
                },
                SaxToken::StartElement {
                    local_name,
                    attrs,
                    self_closing: child_sc,
                } => match local_name.as_str() {
                    "v" => {
                        saw_v = true;
                        if !child_sc {
                            in_v = true;
                        }
                    }
                    "f" => {
                        saw_f = true;
                        f_kind = parse_formula_kind(&attrs, has_cm_dyn);
                        if !child_sc {
                            in_f = true;
                        }
                    }
                    "is" => {
                        saw_is = true;
                        if !child_sc {
                            in_is = true;
                        }
                    }
                    "rPh" if in_is && !child_sc => {
                        rph_depth += 1;
                    }
                    "t" if in_is && rph_depth == 0 && !child_sc => {
                        in_is_t = true;
                    }
                    _ => {}
                },
                SaxToken::Text(t) | SaxToken::CData(t) => {
                    if in_v {
                        let dec = unescape_xml_swar(&t);
                        if v_text.len() + dec.len() > self.limits.max_text_bytes {
                            return Err(OoxmlError::SecurityLimitExceeded(
                                "cell <v> text exceeds max_text_bytes",
                            ));
                        }
                        v_text.push_str(&dec);
                    } else if in_f {
                        let dec = unescape_xml_swar(&t);
                        if f_text.len() + dec.len() > self.limits.max_text_bytes {
                            return Err(OoxmlError::SecurityLimitExceeded(
                                "cell <f> formula exceeds max_text_bytes",
                            ));
                        }
                        f_text.push_str(&dec);
                    } else if in_is_t && rph_depth == 0 {
                        let dec = unescape_xstring_swar(&t);
                        if is_text.len() + dec.len() > self.limits.max_text_bytes {
                            return Err(OoxmlError::SecurityLimitExceeded(
                                "inline string exceeds max_text_bytes",
                            ));
                        }
                        is_text.push_str(&dec);
                    }
                }
            }
        }

        // Resolve formula (including automatic shared-formula offset translation)
        let formula = if saw_f {
            self.stats.formulas_emitted += 1;
            let resolved_text = match &f_kind {
                StreamFormulaKind::Shared { si, ref_rect } => {
                    if !f_text.is_empty() {
                        self.shared_formulas
                            .register(*si, addr, f_text.clone(), *ref_rect);
                        f_text
                    } else if let Some(translated) = self.shared_formulas.translate_for(*si, addr) {
                        self.stats.shared_formulas_expanded += 1;
                        translated
                    } else {
                        String::new()
                    }
                }
                _ => f_text,
            };
            Some(StreamFormula {
                text: resolved_text,
                kind: f_kind,
            })
        } else {
            None
        };

        // Decode typed cell value
        let mut raw_sst_index = None;
        let value = match raw_type {
            RawCellType::InlineString => {
                if saw_is {
                    CellValue::Text(is_text)
                } else {
                    CellValue::Blank
                }
            }
            RawCellType::SharedString => {
                if !saw_v || v_text.trim().is_empty() {
                    CellValue::Blank
                } else {
                    let idx = v_text
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| OoxmlError::MalformedXml("invalid shared string index"))?;
                    raw_sst_index = Some(idx as u32);
                    match self.sst {
                        Some(sst) => match sst.get(idx) {
                            Some(s) => CellValue::Text(s.to_owned()),
                            None => return Err(OoxmlError::InvalidSharedStringIndex(idx)),
                        },
                        None => CellValue::Text(format!("#SST:{}", idx)),
                    }
                }
            }
            RawCellType::FormulaString | RawCellType::IsoDate => {
                if saw_v {
                    CellValue::Text(unescape_xstring_swar(&v_text))
                } else {
                    CellValue::Blank
                }
            }
            RawCellType::Bool => {
                if !saw_v || v_text.trim().is_empty() {
                    CellValue::Blank
                } else {
                    let trimmed = v_text.trim();
                    CellValue::Bool(trimmed == "1" || trimmed.eq_ignore_ascii_case("true"))
                }
            }
            RawCellType::Error => {
                if !saw_v || v_text.trim().is_empty() {
                    CellValue::Blank
                } else {
                    let err = CalcError::from_excel_str(v_text.trim()).unwrap_or(CalcError::Value);
                    CellValue::Error(err)
                }
            }
            RawCellType::Number => {
                if !saw_v || v_text.trim().is_empty() {
                    CellValue::Blank
                } else {
                    match v_text.trim().parse::<f64>() {
                        Ok(n) => CellValue::Number(n),
                        Err(_) => CellValue::Text(v_text),
                    }
                }
            }
        };

        Ok(StreamCell {
            addr,
            value,
            style,
            formula,
            raw_sst_index,
        })
    }
}

pub(super) fn parse_formula_kind(
    attrs: &[(String, String)],
    has_cm_dyn: bool,
) -> StreamFormulaKind {
    match attr_lookup(attrs, "t") {
        Some("shared") => {
            let si = attr_lookup(attrs, "si")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            let ref_rect =
                attr_lookup(attrs, "ref").and_then(|r| CellRect::from_a1_range_lenient(r).ok());
            StreamFormulaKind::Shared { si, ref_rect }
        }
        Some("array") => {
            if has_cm_dyn {
                StreamFormulaKind::DynamicArray
            } else {
                let ref_rect =
                    attr_lookup(attrs, "ref").and_then(|r| CellRect::from_a1_range_lenient(r).ok());
                StreamFormulaKind::Array(ref_rect)
            }
        }
        _ => {
            if has_cm_dyn {
                StreamFormulaKind::DynamicArray
            } else {
                StreamFormulaKind::Normal
            }
        }
    }
}
