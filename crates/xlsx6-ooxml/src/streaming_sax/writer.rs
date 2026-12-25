use super::*;

// ---------------------------------------------------------------------------
// StreamingSheetWriter<W: Write>
// ---------------------------------------------------------------------------

/// String storage mode for `StreamingSheetWriter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum StreamingStringMode {
    /// Emit `<c t="inlineStr"><is><t>...</t></is></c>` — zero SST memory, ideal for 1M-row exports.
    #[default]
    InlineStrings,
    /// Intern text cells into an attached `CompactSst` and emit `<c t="s"><v>idx</v></c>`.
    SharedStrings,
}

/// Optional worksheet footer elements appended after `</sheetData>`.
#[derive(Debug, Clone, Default)]
pub struct StreamSheetFooter {
    pub auto_filter_ref: Option<CellRect>,
    pub merged_regions: Vec<CellRect>,
}

/// Constant-memory streaming OOXML worksheet XML writer (`xl/worksheets/sheetN.xml`).
///
/// Writes directly into a bounded internal chunk buffer flushed to `W: Write` every 32 KiB,
/// enforcing strictly monotonic row and column ordering (Fail-Closed).
pub struct StreamingSheetWriter<'sst, W: Write> {
    writer: W,
    buf: Vec<u8>,
    flush_threshold: usize,
    string_mode: StreamingStringMode,
    sst: Option<&'sst mut CompactSst>,
    sst_total_refs: usize,
    header_written: bool,
    finished: bool,
    last_row_written: u32,
    stats: StreamingWriteStats,
}

impl<'sst, W: Write> StreamingSheetWriter<'sst, W> {
    /// Creates a streaming worksheet writer in `InlineStrings` mode (zero SST memory).
    pub fn new_inline(writer: W) -> Self {
        Self {
            writer,
            buf: Vec::with_capacity(64 * 1024),
            flush_threshold: 32 * 1024,
            string_mode: StreamingStringMode::InlineStrings,
            sst: None,
            sst_total_refs: 0,
            header_written: false,
            finished: false,
            last_row_written: 0,
            stats: StreamingWriteStats::default(),
        }
    }

    /// Creates a streaming worksheet writer interning text cells into `sst`.
    pub fn new_shared(writer: W, sst: &'sst mut CompactSst) -> Self {
        Self {
            writer,
            buf: Vec::with_capacity(64 * 1024),
            flush_threshold: 32 * 1024,
            string_mode: StreamingStringMode::SharedStrings,
            sst: Some(sst),
            sst_total_refs: 0,
            header_written: false,
            finished: false,
            last_row_written: 0,
            stats: StreamingWriteStats::default(),
        }
    }

    /// Returns total SST references emitted so far (for `<sst count="...">`).
    #[inline]
    pub fn sst_total_refs(&self) -> usize {
        self.sst_total_refs
    }

    /// Returns live streaming write statistics.
    #[inline]
    pub fn stats(&self) -> StreamingWriteStats {
        self.stats
    }

    /// Writes the XML declaration, `<worksheet>`, optional `<dimension>`, `<sheetFormatPr>`,
    /// `<cols>`, and opens `<sheetData>`.
    pub fn begin_sheet(&mut self, meta: &StreamSheetMetadata) -> Result<(), OoxmlError> {
        if self.header_written {
            return Err(OoxmlError::MalformedXml("begin_sheet called twice"));
        }
        self.header_written = true;
        self.buf.extend_from_slice(
            b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
        );

        if let Some(dim) = meta.dimension {
            self.buf.extend_from_slice(b"<dimension ref=\"");
            self.buf.extend_from_slice(dim.to_a1_range().as_bytes());
            self.buf.extend_from_slice(b"\"/>");
        }

        if meta.default_row_height.is_some() || meta.default_col_width.is_some() {
            self.buf.extend_from_slice(b"<sheetFormatPr");
            if let Some(w) = meta.default_col_width {
                let s = format!(" defaultColWidth=\"{}\"", w);
                self.buf.extend_from_slice(s.as_bytes());
            }
            if let Some(h) = meta.default_row_height {
                let s = format!(" defaultRowHeight=\"{}\"", h);
                self.buf.extend_from_slice(s.as_bytes());
            }
            self.buf.extend_from_slice(b"/>");
        }

        if !meta.col_widths.is_empty() {
            self.buf.extend_from_slice(b"<cols>");
            for cw in &meta.col_widths {
                let mut tag = format!(
                    "<col min=\"{}\" max=\"{}\" width=\"{}\" customWidth=\"1\"",
                    cw.min_col, cw.max_col, cw.width
                );
                if cw.hidden {
                    tag.push_str(" hidden=\"1\"");
                }
                tag.push_str("/>");
                self.buf.extend_from_slice(tag.as_bytes());
            }
            self.buf.extend_from_slice(b"</cols>");
        }

        self.buf.extend_from_slice(b"<sheetData>");
        self.flush_if_needed()
    }

    /// Streams a single `StreamRow` into `<sheetData>`, validating strictly ascending row and
    /// column coordinates.
    pub fn write_row(&mut self, row: &StreamRow) -> Result<(), OoxmlError> {
        if self.finished {
            return Err(OoxmlError::MalformedXml(
                "write_row called after finish_sheet",
            ));
        }
        if !self.header_written {
            self.begin_sheet(&StreamSheetMetadata::default())?;
        }
        if row.row_index == 0 || row.row_index > EXCEL_MAX_ROWS {
            return Err(OoxmlError::SecurityLimitExceeded(
                "streamed row index out of spreadsheet bounds",
            ));
        }
        if row.row_index <= self.last_row_written {
            return Err(OoxmlError::MalformedXml(
                "streaming writer requires strictly ascending row indices",
            ));
        }
        self.last_row_written = row.row_index;

        self.buf.extend_from_slice(b"<row r=\"");
        push_u32_ascii(&mut self.buf, row.row_index);
        self.buf.push(b'"');
        if let Some(ht) = row.height {
            let s = format!(" ht=\"{}\"", ht);
            self.buf.extend_from_slice(s.as_bytes());
        }
        if row.custom_height {
            self.buf.extend_from_slice(b" customHeight=\"1\"");
        }
        if row.hidden {
            self.buf.extend_from_slice(b" hidden=\"1\"");
        }
        if row.outline_level > 0 {
            self.buf.extend_from_slice(b" outlineLevel=\"");
            push_u32_ascii(&mut self.buf, row.outline_level as u32);
            self.buf.push(b'"');
        }

        if row.cells.is_empty() {
            self.buf.extend_from_slice(b"/>");
            self.stats.rows_written += 1;
            return self.flush_if_needed();
        }
        self.buf.push(b'>');

        let mut last_col = 0u16;
        for cell in &row.cells {
            if cell.addr.row != row.row_index {
                return Err(OoxmlError::MalformedXml(
                    "cell row does not match enclosing StreamRow",
                ));
            }
            if cell.addr.col <= last_col || cell.addr.col > EXCEL_MAX_COLS {
                return Err(OoxmlError::MalformedXml(
                    "streaming writer requires strictly ascending column indices",
                ));
            }
            last_col = cell.addr.col;
            self.write_cell_into_buf(cell)?;
            self.stats.cells_written += 1;
        }

        self.buf.extend_from_slice(b"</row>");
        self.stats.rows_written += 1;
        self.flush_if_needed()
    }

    /// Writes a batch of rows in sequence.
    pub fn write_chunk(&mut self, rows: &[StreamRow]) -> Result<(), OoxmlError> {
        for r in rows {
            self.write_row(r)?;
        }
        Ok(())
    }

    /// Closes `</sheetData>`, emits optional footer elements, closes `</worksheet>`, flushes the
    /// underlying writer, and returns final write statistics.
    pub fn finish_sheet(
        mut self,
        footer: Option<&StreamSheetFooter>,
    ) -> Result<(W, StreamingWriteStats), OoxmlError> {
        if !self.header_written {
            self.begin_sheet(&StreamSheetMetadata::default())?;
        }
        if !self.finished {
            self.finished = true;
            self.buf.extend_from_slice(b"</sheetData>");
            if let Some(ft) = footer {
                if let Some(af) = ft.auto_filter_ref {
                    self.buf.extend_from_slice(b"<autoFilter ref=\"");
                    self.buf.extend_from_slice(af.to_a1_range().as_bytes());
                    self.buf.extend_from_slice(b"\"/>");
                }
                if !ft.merged_regions.is_empty() {
                    let open = format!("<mergeCells count=\"{}\">", ft.merged_regions.len());
                    self.buf.extend_from_slice(open.as_bytes());
                    for rect in &ft.merged_regions {
                        self.buf.extend_from_slice(b"<mergeCell ref=\"");
                        self.buf.extend_from_slice(rect.to_a1_range().as_bytes());
                        self.buf.extend_from_slice(b"\"/>");
                    }
                    self.buf.extend_from_slice(b"</mergeCells>");
                }
            }
            self.buf.extend_from_slice(b"</worksheet>");
            self.flush_all()?;
        }
        Ok((self.writer, self.stats))
    }

    pub(super) fn write_cell_into_buf(&mut self, cell: &StreamCell) -> Result<(), OoxmlError> {
        self.buf.extend_from_slice(b"<c r=\"");
        push_col_letters_ascii(&mut self.buf, cell.addr.col);
        push_u32_ascii(&mut self.buf, cell.addr.row);
        self.buf.push(b'"');

        if cell.style.0 != 0 {
            self.buf.extend_from_slice(b" s=\"");
            push_u32_ascii(&mut self.buf, cell.style.0 as u32);
            self.buf.push(b'"');
        }

        let has_formula = cell.formula.is_some();
        if let Some(ref f) = cell.formula {
            if matches!(f.kind, StreamFormulaKind::DynamicArray) {
                self.buf.extend_from_slice(b" cm=\"1\"");
            }
        }

        // Determine `t` attribute and pre-intern SST index if needed
        let mut sst_idx_opt: Option<u32> = None;
        match &cell.value {
            CellValue::Blank => {}
            CellValue::Number(_) => {}
            CellValue::Bool(_) => {
                self.buf.extend_from_slice(b" t=\"b\"");
            }
            CellValue::Error(_) => {
                self.buf.extend_from_slice(b" t=\"e\"");
            }
            CellValue::Text(s) => {
                if has_formula {
                    self.buf.extend_from_slice(b" t=\"str\"");
                } else if self.string_mode == StreamingStringMode::SharedStrings {
                    if let Some(ref mut sst) = self.sst {
                        let id = sst.intern(s)?;
                        self.sst_total_refs += 1;
                        sst_idx_opt = Some(id);
                        self.buf.extend_from_slice(b" t=\"s\"");
                    } else {
                        self.buf.extend_from_slice(b" t=\"inlineStr\"");
                    }
                } else {
                    self.buf.extend_from_slice(b" t=\"inlineStr\"");
                }
            }
        }

        if cell.value.is_blank() && cell.formula.is_none() {
            self.buf.extend_from_slice(b"/>");
            return Ok(());
        }
        self.buf.push(b'>');

        // Emit <f> if present
        if let Some(ref f) = cell.formula {
            self.stats.formulas_written += 1;
            self.buf.extend_from_slice(b"<f");
            match &f.kind {
                StreamFormulaKind::Normal => {}
                StreamFormulaKind::DynamicArray => {
                    self.buf.extend_from_slice(b" t=\"array\" ref=\"");
                    push_col_letters_ascii(&mut self.buf, cell.addr.col);
                    push_u32_ascii(&mut self.buf, cell.addr.row);
                    self.buf.push(b'"');
                }
                StreamFormulaKind::Array(rect_opt) => {
                    self.buf.extend_from_slice(b" t=\"array\"");
                    if let Some(rect) = rect_opt {
                        self.buf.extend_from_slice(b" ref=\"");
                        self.buf.extend_from_slice(rect.to_a1_range().as_bytes());
                        self.buf.push(b'"');
                    }
                }
                StreamFormulaKind::Shared { si, ref_rect } => {
                    self.buf.extend_from_slice(b" t=\"shared\" si=\"");
                    push_u32_ascii(&mut self.buf, *si);
                    self.buf.push(b'"');
                    if let Some(rect) = ref_rect {
                        self.buf.extend_from_slice(b" ref=\"");
                        self.buf.extend_from_slice(rect.to_a1_range().as_bytes());
                        self.buf.push(b'"');
                    }
                }
            }
            if f.text.is_empty() {
                self.buf.extend_from_slice(b"/>");
            } else {
                self.buf.push(b'>');
                write_xml_escaped_swar(&mut self.buf, &f.text);
                self.buf.extend_from_slice(b"</f>");
            }
        }

        // Emit <v> or <is>
        match &cell.value {
            CellValue::Blank => {}
            CellValue::Number(n) => {
                if n.is_finite() {
                    self.buf.extend_from_slice(b"<v>");
                    let s = format!("{}", n);
                    self.buf.extend_from_slice(s.as_bytes());
                    self.buf.extend_from_slice(b"</v>");
                }
            }
            CellValue::Bool(b) => {
                self.buf
                    .extend_from_slice(if *b { b"<v>1</v>" } else { b"<v>0</v>" });
            }
            CellValue::Error(e) => {
                self.buf.extend_from_slice(b"<v>");
                self.buf.extend_from_slice(e.as_excel_str().as_bytes());
                self.buf.extend_from_slice(b"</v>");
            }
            CellValue::Text(s) => {
                if let Some(id) = sst_idx_opt {
                    self.buf.extend_from_slice(b"<v>");
                    push_u32_ascii(&mut self.buf, id);
                    self.buf.extend_from_slice(b"</v>");
                } else if has_formula {
                    self.buf.extend_from_slice(b"<v>");
                    write_xstring_escaped_swar(&mut self.buf, s);
                    self.buf.extend_from_slice(b"</v>");
                } else {
                    self.buf
                        .extend_from_slice(b"<is><t xml:space=\"preserve\">");
                    write_xstring_escaped_swar(&mut self.buf, s);
                    self.buf.extend_from_slice(b"</t></is>");
                }
            }
        }

        self.buf.extend_from_slice(b"</c>");
        Ok(())
    }

    pub(super) fn flush_if_needed(&mut self) -> Result<(), OoxmlError> {
        if self.buf.len() >= self.flush_threshold {
            self.flush_all()?;
        }
        Ok(())
    }

    pub(super) fn flush_all(&mut self) -> Result<(), OoxmlError> {
        if !self.buf.is_empty() {
            self.writer
                .write_all(&self.buf)
                .map_err(|_| OoxmlError::MalformedXml("I/O error flushing streaming sheet"))?;
            self.stats.bytes_written += self.buf.len() as u64;
            self.buf.clear();
        }
        Ok(())
    }
}

/// Zero-allocation decimal u32 encoder pushing ASCII digits directly to `buf`.
#[inline]
pub(super) fn push_u32_ascii(buf: &mut Vec<u8>, mut val: u32) {
    let mut stack = [0u8; 10];
    let mut len = 0usize;
    if val == 0 {
        buf.push(b'0');
        return;
    }
    while val > 0 {
        stack[len] = b'0' + (val % 10) as u8;
        val /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        buf.push(stack[len]);
    }
}

/// Zero-allocation 1-based spreadsheet column letters encoder (`1 -> "A"`, `16384 -> "XFD"`).
#[inline]
pub(super) fn push_col_letters_ascii(buf: &mut Vec<u8>, mut col: u16) {
    let mut stack = [0u8; 3];
    let mut len = 0usize;
    while col > 0 {
        let rem = ((col - 1) % 26) as u8;
        stack[len] = b'A' + rem;
        len += 1;
        col = (col - 1) / 26;
    }
    while len > 0 {
        len -= 1;
        buf.push(stack[len]);
    }
}
