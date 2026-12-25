//! Low-memory streaming OOXML worksheet SAX reader (`StreamingSheetReader`) and writer
//! (`StreamingSheetWriter`) powered by `crate::swar_lexer`.
//!
//! Pure-Rust, zero external dependencies, `#![forbid(unsafe_code)]`.
//!
//! Designed for 1,048,576-row worksheets without full DOM materialization:
//! - `IncrementalXmlLexer<R: Read>`: bounded sliding-window byte lexer using 64-bit SWAR
//!   (`find_byte_swar`, `find_any_2_swar`, `find_xml_lt_swar`, `find_xml_tag_end_swar`) that
//!   handles tags, attributes, comments, CDATA, entities, and UTF-8 codepoints split across
//!   arbitrary `Read` chunk boundaries (down to 1 byte at a time).
//! - `CompactSst` & `StreamingSstReader<R: Read>`: contiguous arena shared-string table avoiding
//!   per-string heap allocation overhead for million-entry `xl/sharedStrings.xml` streams.
//! - `SharedFormulaTable`: automatic ECMA-376 shared-formula relative A1 offset translator.
//! - `StreamingSheetReader<R: Read>`: chunked row emission (`next_row`, `next_chunk`,
//!   `for_each_chunk`) with Fail-Closed DTD/XXE, depth, row, cell, text, and byte bounds.
//! - `StreamingSheetWriter<W: Write>`: constant-memory streaming worksheet XML emitter with
//!   SWAR-accelerated XML escaping and monotonic row/column validation.

use std::collections::HashMap;
use std::io::{Read, Write};

use xlsx6_grid::{
    col_to_letters, CalcError, CellAddr, CellRect, CellValue, ColSpanWidth, StyleId,
    EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

use crate::swar_lexer::{
    find_any_2_swar, find_any_3_swar, find_byte_swar, find_xml_lt_swar, find_xml_tag_end_swar,
};
use crate::zip_opc::OoxmlError;

// ---------------------------------------------------------------------------
// Fail-Closed Security Limits & Streaming Statistics
// ---------------------------------------------------------------------------

/// Fail-Closed security and memory bounds enforced during streaming SAX ingestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamingSaxLimits {
    /// Maximum XML element nesting depth (default 64).
    pub max_xml_depth: usize,
    /// Maximum number of worksheet rows emitted (default `EXCEL_MAX_ROWS` = 1,048,576).
    pub max_rows: usize,
    /// Maximum total cells emitted per worksheet (default 10,000,000).
    pub max_cells: usize,
    /// Maximum cells in a single `<row>` (default `EXCEL_MAX_COLS` = 16,384).
    pub max_cells_per_row: usize,
    /// Maximum total raw XML bytes read from input stream (default 512 MiB).
    pub max_input_bytes: u64,
    /// Maximum byte size of a single XML tag / comment / CDATA token (default 4 MiB).
    pub max_token_bytes: usize,
    /// Maximum byte length of a single decoded cell string or formula (default 1 MiB).
    pub max_text_bytes: usize,
    /// Maximum attributes allowed on a single XML start tag (default 64).
    pub max_attrs_per_element: usize,
    /// Internal read chunk buffer size in bytes (default 64 KiB).
    pub io_buffer_bytes: usize,
    /// Maximum entries in a streamed Shared String Table (default 2,000,000).
    pub max_sst_entries: usize,
    /// Maximum total UTF-8 bytes in a streamed Shared String Table (default 128 MiB).
    pub max_sst_total_bytes: usize,
}

impl Default for StreamingSaxLimits {
    fn default() -> Self {
        Self {
            max_xml_depth: 64,
            max_rows: EXCEL_MAX_ROWS as usize,
            max_cells: 10_000_000,
            max_cells_per_row: EXCEL_MAX_COLS as usize,
            max_input_bytes: 512 * 1024 * 1024,
            max_token_bytes: 4 * 1024 * 1024,
            max_text_bytes: 1024 * 1024,
            max_attrs_per_element: 64,
            io_buffer_bytes: 64 * 1024,
            max_sst_entries: 2_000_000,
            max_sst_total_bytes: 128 * 1024 * 1024,
        }
    }
}

/// Live telemetry collected by `StreamingSheetReader`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreamingReadStats {
    pub bytes_read: u64,
    pub rows_emitted: usize,
    pub cells_emitted: usize,
    pub formulas_emitted: usize,
    pub shared_formulas_expanded: usize,
    pub peak_buffer_bytes: usize,
}

/// Live telemetry collected by `StreamingSheetWriter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreamingWriteStats {
    pub bytes_written: u64,
    pub rows_written: usize,
    pub cells_written: usize,
    pub formulas_written: usize,
}

// ---------------------------------------------------------------------------
// SWAR-Accelerated XML Entity & OOXML `_xHHHH_` Unescaping / Escaping
// ---------------------------------------------------------------------------

/// Fast SWAR XML entity unescaper (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&#N;`, `&#xH;`).
/// Returns immediately without scanning character-by-character when no `&` exists in `raw`.
pub fn unescape_xml_swar(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let Some(first_amp) = find_byte_swar(bytes, b'&') else {
        return raw.to_owned();
    };
    let mut out = String::with_capacity(raw.len());
    out.push_str(&raw[..first_amp]);
    let mut pos = first_amp;

    while pos < bytes.len() {
        let Some(rel_amp) = find_byte_swar(&bytes[pos..], b'&') else {
            out.push_str(&raw[pos..]);
            break;
        };
        let amp = pos + rel_amp;
        out.push_str(&raw[pos..amp]);
        let after = amp + 1;
        // Scan up to 12 bytes ahead for ';' (longest valid numeric/named XML entity is <= 10 chars)
        let search_end = (after + 16).min(bytes.len());
        if let Some(rel_semi) = find_byte_swar(&bytes[after..search_end], b';') {
            let ent = &raw[after..after + rel_semi];
            let decoded = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                pos = after + rel_semi + 1;
                continue;
            }
        }
        out.push('&');
        pos = after;
    }
    out
}

/// Decodes OOXML XML entities, CRLF normalization, and `_xHHHH_` (including UTF-16 surrogate pair
/// `_xD8XX__xDCXX_`) escapes using SWAR fast-skip scanning.
pub fn unescape_xstring_swar(raw: &str) -> String {
    let normalized = if find_byte_swar(raw.as_bytes(), b'\r').is_some() {
        raw.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        raw.to_owned()
    };
    let unescaped = unescape_xml_swar(&normalized);
    let bytes = unescaped.as_bytes();
    if find_byte_swar(bytes, b'_').is_none() {
        return unescaped;
    }

    let mut out = String::with_capacity(unescaped.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel_u) = find_byte_swar(&bytes[i..], b'_') else {
            out.push_str(&unescaped[i..]);
            break;
        };
        let u_pos = i + rel_u;
        out.push_str(&unescaped[i..u_pos]);
        if u_pos + 7 <= bytes.len()
            && (bytes[u_pos + 1] == b'x' || bytes[u_pos + 1] == b'X')
            && bytes[u_pos + 6] == b'_'
            && bytes[u_pos + 2..u_pos + 6]
                .iter()
                .all(|b| b.is_ascii_hexdigit())
        {
            if let Ok(code) = u16::from_str_radix(&unescaped[u_pos + 2..u_pos + 6], 16) {
                if (0xD800..=0xDBFF).contains(&code)
                    && u_pos + 14 <= bytes.len()
                    && bytes[u_pos + 7] == b'_'
                    && (bytes[u_pos + 8] == b'x' || bytes[u_pos + 8] == b'X')
                    && bytes[u_pos + 13] == b'_'
                    && bytes[u_pos + 9..u_pos + 13]
                        .iter()
                        .all(|b| b.is_ascii_hexdigit())
                {
                    if let Ok(low) = u16::from_str_radix(&unescaped[u_pos + 9..u_pos + 13], 16) {
                        if (0xDC00..=0xDFFF).contains(&low) {
                            let cp =
                                0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                                i = u_pos + 14;
                                continue;
                            }
                        }
                    }
                }
                if let Some(ch) = char::from_u32(code as u32) {
                    out.push(ch);
                    i = u_pos + 7;
                    continue;
                }
            }
        }
        out.push('_');
        i = u_pos + 1;
    }
    out
}

/// Streams XML-escaped text directly into `out` using SWAR scanning to bulk-copy safe spans
/// without per-byte branching or intermediate `String` allocations.
pub fn write_xml_escaped_swar(out: &mut Vec<u8>, raw: &str) {
    let bytes = raw.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        // Scan for '<', '>', '&', '"' (and handle '\'' when encountered in remaining checks)
        let next_special = find_any_3_swar(&bytes[pos..], b'&', b'<', b'>').map(|r| pos + r);
        let next_quote = find_any_2_swar(&bytes[pos..], b'"', b'\'').map(|r| pos + r);
        let hit = match (next_special, next_quote) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        match hit {
            Some(idx) => {
                out.extend_from_slice(&bytes[pos..idx]);
                match bytes[idx] {
                    b'&' => out.extend_from_slice(b"&amp;"),
                    b'<' => out.extend_from_slice(b"&lt;"),
                    b'>' => out.extend_from_slice(b"&gt;"),
                    b'"' => out.extend_from_slice(b"&quot;"),
                    b'\'' => out.extend_from_slice(b"&apos;"),
                    other => out.push(other),
                }
                pos = idx + 1;
            }
            None => {
                out.extend_from_slice(&bytes[pos..]);
                break;
            }
        }
    }
}

/// Streams OOXML `_xHHHH_`-safe and XML-escaped text directly into `out`.
pub fn write_xstring_escaped_swar(out: &mut Vec<u8>, raw: &str) {
    let bytes = raw.as_bytes();
    let has_ctrl_or_underscore = bytes
        .iter()
        .any(|&b| b == b'_' || (b < 0x20 && b != b'\t' && b != b'\n') || b == b'\r');
    if !has_ctrl_or_underscore {
        write_xml_escaped_swar(out, raw);
        return;
    }

    let mut i = 0usize;
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && bytes[i] == b'_'
            && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
            && bytes[i + 6] == b'_'
            && bytes[i + 2..i + 6].iter().all(|b| b.is_ascii_hexdigit())
        {
            out.extend_from_slice(b"_x005F_");
            i += 1;
            continue;
        }
        let b = bytes[i];
        match b {
            b'&' => {
                out.extend_from_slice(b"&amp;");
                i += 1;
            }
            b'<' => {
                out.extend_from_slice(b"&lt;");
                i += 1;
            }
            b'>' => {
                out.extend_from_slice(b"&gt;");
                i += 1;
            }
            b'"' => {
                out.extend_from_slice(b"&quot;");
                i += 1;
            }
            b'\'' => {
                out.extend_from_slice(b"&apos;");
                i += 1;
            }
            c if (c < 0x20 && c != b'\t' && c != b'\n') || c == b'\r' => {
                let hex = format!("_x{:04X}_", c);
                out.extend_from_slice(hex.as_bytes());
                i += 1;
            }
            _ => {
                // Copy full UTF-8 character safely
                let ch_len = utf8_char_width(b);
                let end = (i + ch_len).min(bytes.len());
                out.extend_from_slice(&bytes[i..end]);
                i = end;
            }
        }
    }
}

#[inline]
const fn utf8_char_width(first_byte: u8) -> usize {
    if first_byte < 0x80 {
        1
    } else if first_byte < 0xE0 {
        2
    } else if first_byte < 0xF0 {
        3
    } else {
        4
    }
}

// ---------------------------------------------------------------------------
// Compact Arena Shared-String Table (CompactSst)
// ---------------------------------------------------------------------------

/// Memory-compact Shared String Table storing all strings in one contiguous UTF-8 byte arena
/// plus a `u32` offset index — eliminates millions of separate `String` heap allocations.
#[derive(Debug, Clone, Default)]
pub struct CompactSst {
    arena: String,
    /// `offsets.len() == entry_count + 1`; string `i` lives at `arena[offsets[i]..offsets[i+1]]`.
    offsets: Vec<u32>,
    /// Optional deduplication lookup populated when interning via `intern`.
    dedup: HashMap<String, u32>,
}

impl CompactSst {
    pub fn new() -> Self {
        Self {
            arena: String::new(),
            offsets: vec![0],
            dedup: HashMap::new(),
        }
    }

    pub fn with_capacity(entries: usize, arena_bytes: usize) -> Self {
        let mut offsets = Vec::with_capacity(entries + 1);
        offsets.push(0);
        Self {
            arena: String::with_capacity(arena_bytes),
            offsets,
            dedup: HashMap::new(),
        }
    }

    /// Appends a string directly without deduplication (used when decoding `xl/sharedStrings.xml`).
    pub fn push_raw(&mut self, s: &str) -> Result<u32, OoxmlError> {
        if self.offsets.is_empty() {
            self.offsets.push(0);
        }
        let next_len = self
            .arena
            .len()
            .checked_add(s.len())
            .ok_or(OoxmlError::SecurityLimitExceeded("SST arena overflow"))?;
        if next_len > u32::MAX as usize {
            return Err(OoxmlError::SecurityLimitExceeded(
                "SST arena exceeds 4 GiB offset limit",
            ));
        }
        let idx = (self.offsets.len() - 1) as u32;
        self.arena.push_str(s);
        self.offsets.push(next_len as u32);
        Ok(idx)
    }

    /// Interns a string with deduplication (used when streaming-writing worksheets).
    pub fn intern(&mut self, s: &str) -> Result<u32, OoxmlError> {
        if let Some(&id) = self.dedup.get(s) {
            return Ok(id);
        }
        let id = self.push_raw(s)?;
        self.dedup.insert(s.to_owned(), id);
        Ok(id)
    }

    /// Resolves a shared string index in O(1) without allocating.
    #[inline]
    pub fn get(&self, index: usize) -> Option<&str> {
        if self.offsets.len() < 2 || index + 1 >= self.offsets.len() {
            return None;
        }
        let start = self.offsets[index] as usize;
        let end = self.offsets[index + 1] as usize;
        self.arena.get(start..end)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn arena_bytes(&self) -> usize {
        self.arena.len()
    }

    /// Iterates all stored strings in index order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).filter_map(|i| self.get(i))
    }
}

// ---------------------------------------------------------------------------
// Incremental Byte-Chunked SWAR SAX Lexer
// ---------------------------------------------------------------------------

/// Owned SAX token emitted by `IncrementalXmlLexer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaxToken {
    StartElement {
        local_name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    EndElement {
        local_name: String,
    },
    Text(String),
    CData(String),
    Eof,
}

/// Streaming, bounded-memory XML SAX pull-lexer backed by `crate::swar_lexer`.
///
/// Works over any `R: Read` without loading the entire document into memory. Splits across
/// arbitrary chunk boundaries (including 1-byte reads inside `<tag>`, `<!--`, `<![CDATA[`,
/// `<!DOCTYPE`, or multi-byte UTF-8 sequences) are handled seamlessly.
pub struct IncrementalXmlLexer<R: Read> {
    reader: R,
    limits: StreamingSaxLimits,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
    started: bool,
    bytes_read: u64,
    peak_buffer_bytes: usize,
    /// Open element local-name stack for strict nesting and Fail-Closed depth checking.
    open_stack: Vec<String>,
}

impl<R: Read> IncrementalXmlLexer<R> {
    pub fn new(reader: R, limits: StreamingSaxLimits) -> Self {
        let cap = limits.io_buffer_bytes.clamp(512, 4 * 1024 * 1024);
        Self {
            reader,
            limits,
            buf: Vec::with_capacity(cap),
            pos: 0,
            eof: false,
            started: false,
            bytes_read: 0,
            peak_buffer_bytes: 0,
            open_stack: Vec::with_capacity(16),
        }
    }

    #[inline]
    pub fn bytes_read(&self) -> u64 {
        self.bytes_read
    }

    #[inline]
    pub fn peak_buffer_bytes(&self) -> usize {
        self.peak_buffer_bytes
    }

    #[inline]
    pub fn depth(&self) -> usize {
        self.open_stack.len()
    }

    /// Reads another chunk from `self.reader` into `self.buf`, compacting consumed prefix first.
    /// Returns `Ok(true)` if new bytes arrived, `Ok(false)` on true EOF.
    fn fill_more(&mut self) -> Result<bool, OoxmlError> {
        if self.eof {
            return Ok(false);
        }
        // Compact consumed bytes whenever cursor has moved past half the buffer or buffer is empty
        if self.pos > 0 {
            if self.pos >= self.buf.len() {
                self.buf.clear();
                self.pos = 0;
            } else if self.pos >= 4096 || self.pos * 2 >= self.buf.len() {
                self.buf.drain(..self.pos);
                self.pos = 0;
            }
        }

        let unconsumed = self.buf.len() - self.pos;
        if unconsumed > self.limits.max_token_bytes {
            return Err(OoxmlError::SecurityLimitExceeded(
                "single XML token exceeds max_token_bytes limit",
            ));
        }

        let chunk_sz = self.limits.io_buffer_bytes.clamp(256, 256 * 1024);
        let old_len = self.buf.len();
        self.buf.resize(old_len + chunk_sz, 0);
        let n = self
            .reader
            .read(&mut self.buf[old_len..])
            .map_err(|_| OoxmlError::MalformedXml("I/O error while reading XML stream"))?;
        self.buf.truncate(old_len + n);

        if n == 0 {
            self.eof = true;
            return Ok(false);
        }
        self.bytes_read = self.bytes_read.saturating_add(n as u64);
        if self.bytes_read > self.limits.max_input_bytes {
            return Err(OoxmlError::SecurityLimitExceeded(
                "XML input stream exceeds max_input_bytes limit",
            ));
        }
        if self.buf.len() > self.peak_buffer_bytes {
            self.peak_buffer_bytes = self.buf.len();
        }
        Ok(true)
    }

    /// Ensures at least `min_avail` unread bytes are buffered, unless EOF is reached first.
    fn ensure_avail(&mut self, min_avail: usize) -> Result<(), OoxmlError> {
        while (self.buf.len() - self.pos) < min_avail && !self.eof {
            if !self.fill_more()? {
                break;
            }
        }
        Ok(())
    }

    /// Strips optional UTF-8 BOM at the start of the XML document.
    fn strip_bom_if_start(&mut self) -> Result<(), OoxmlError> {
        if self.started {
            return Ok(());
        }
        self.started = true;
        self.ensure_avail(3)?;
        if self.buf.len() - self.pos >= 3
            && self.buf[self.pos] == 0xEF
            && self.buf[self.pos + 1] == 0xBB
            && self.buf[self.pos + 2] == 0xBF
        {
            self.pos += 3;
        }
        Ok(())
    }

    /// Returns the next streaming `SaxToken`.
    pub fn next_token(&mut self) -> Result<SaxToken, OoxmlError> {
        self.strip_bom_if_start()?;

        loop {
            if self.pos >= self.buf.len() && !self.fill_more()? {
                if !self.open_stack.is_empty() {
                    return Err(OoxmlError::MalformedXml("unclosed XML element at EOF"));
                }
                return Ok(SaxToken::Eof);
            }

            // 1. Text run before the next '<' (SWAR accelerated)
            if self.buf[self.pos] != b'<' {
                let mut text_bytes = Vec::new();
                loop {
                    if let Some(lt_idx) = find_xml_lt_swar(&self.buf, self.pos) {
                        text_bytes.extend_from_slice(&self.buf[self.pos..lt_idx]);
                        self.pos = lt_idx;
                        break;
                    } else {
                        // Consume up to last complete UTF-8 codepoint boundary if not at EOF
                        let avail = &self.buf[self.pos..];
                        let safe_len = if self.eof {
                            avail.len()
                        } else {
                            complete_utf8_prefix_len(avail)
                        };
                        text_bytes.extend_from_slice(&avail[..safe_len]);
                        self.pos += safe_len;
                        if text_bytes.len() > self.limits.max_text_bytes {
                            return Err(OoxmlError::SecurityLimitExceeded(
                                "XML text node exceeds max_text_bytes",
                            ));
                        }
                        if !self.fill_more()? {
                            if self.pos < self.buf.len() {
                                text_bytes.extend_from_slice(&self.buf[self.pos..]);
                                self.pos = self.buf.len();
                            }
                            break;
                        }
                    }
                }
                if text_bytes.len() > self.limits.max_text_bytes {
                    return Err(OoxmlError::SecurityLimitExceeded(
                        "XML text node exceeds max_text_bytes",
                    ));
                }
                let text = String::from_utf8(text_bytes)
                    .map_err(|_| OoxmlError::MalformedXml("invalid UTF-8 in XML text node"))?;
                return Ok(SaxToken::Text(text));
            }

            // 2. Tag/comment/CDATA/PI starting with '<'
            self.ensure_avail(2)?;
            if self.buf.len() - self.pos < 2 {
                return Err(OoxmlError::MalformedXml("dangling '<' at EOF"));
            }
            let b1 = self.buf[self.pos + 1];

            // Processing Instruction: <? ... ?>
            if b1 == b'?' {
                self.pos += 2;
                self.skip_until_delimiter(b"?>", "unclosed XML processing instruction")?;
                continue;
            }

            // Declaration / Comment / CDATA: <! ... >
            if b1 == b'!' {
                self.ensure_avail(9)?;
                let rest = &self.buf[self.pos..];
                if rest.starts_with(b"<!--") {
                    self.pos += 4;
                    self.skip_until_delimiter(b"-->", "unclosed XML comment")?;
                    continue;
                }
                if rest.starts_with(b"<![CDATA[") {
                    self.pos += 9;
                    let cdata_bytes =
                        self.read_until_delimiter(b"]]>", "unclosed CDATA section")?;
                    let cdata = String::from_utf8(cdata_bytes)
                        .map_err(|_| OoxmlError::MalformedXml("invalid UTF-8 in CDATA"))?;
                    return Ok(SaxToken::CData(cdata));
                }
                if starts_with_ascii_ci(rest, b"<!DOCTYPE")
                    || starts_with_ascii_ci(rest, b"<!ENTITY")
                {
                    return Err(OoxmlError::ForbiddenXmlDtdOrEntity);
                }
                return Err(OoxmlError::MalformedXml("unsupported XML declaration"));
            }

            // Regular StartElement or EndElement: scan to closing '>' respecting quotes using SWAR
            let tag_end = loop {
                if let Some(gt) = find_xml_tag_end_swar(&self.buf, self.pos + 1) {
                    break gt;
                }
                if !self.fill_more()? {
                    return Err(OoxmlError::MalformedXml("unclosed XML element tag"));
                }
            };

            let raw_inside = std::str::from_utf8(&self.buf[self.pos + 1..tag_end])
                .map_err(|_| OoxmlError::MalformedXml("invalid UTF-8 inside XML tag"))?;
            let inside = raw_inside.trim();
            if inside.is_empty() {
                return Err(OoxmlError::MalformedXml("empty XML tag"));
            }

            // Closing tag: </name>
            if let Some(close_raw) = inside.strip_prefix('/') {
                let close_name = strip_prefix(close_raw.trim()).to_owned();
                self.pos = tag_end + 1;
                if close_name.is_empty() {
                    return Err(OoxmlError::MalformedXml("empty closing XML tag"));
                }
                match self.open_stack.pop() {
                    Some(expected) if expected == close_name => {}
                    _ => {
                        return Err(OoxmlError::MalformedXml(
                            "mismatched closing XML element tag",
                        ));
                    }
                }
                return Ok(SaxToken::EndElement {
                    local_name: close_name,
                });
            }

            // Opening or self-closing tag
            let self_closing = inside.ends_with('/');
            let core = if self_closing {
                inside[..inside.len() - 1].trim_end()
            } else {
                inside
            };
            let split_idx = core
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(core.len());
            let raw_name = &core[..split_idx];
            if raw_name.is_empty() {
                return Err(OoxmlError::MalformedXml("missing XML element name"));
            }
            let local_name = strip_prefix(raw_name).to_owned();
            let attrs = parse_tag_attrs(&core[split_idx..], self.limits.max_attrs_per_element)?;
            self.pos = tag_end + 1;

            if !self_closing {
                if self.open_stack.len() >= self.limits.max_xml_depth {
                    return Err(OoxmlError::SecurityLimitExceeded(
                        "XML element nesting depth limit exceeded",
                    ));
                }
                self.open_stack.push(local_name.clone());
            }

            return Ok(SaxToken::StartElement {
                local_name,
                attrs,
                self_closing,
            });
        }
    }

    fn skip_until_delimiter(
        &mut self,
        delim: &[u8],
        err_msg: &'static str,
    ) -> Result<(), OoxmlError> {
        let mut skipped = 0usize;
        let first = delim[0];
        loop {
            let search = &self.buf[self.pos..];
            if let Some(rel) = find_byte_swar(search, first) {
                let candidate = self.pos + rel;
                if self.buf.len() - candidate >= delim.len() {
                    if &self.buf[candidate..candidate + delim.len()] == delim {
                        self.pos = candidate + delim.len();
                        return Ok(());
                    }
                    skipped += rel + 1;
                    self.pos = candidate + 1;
                    if skipped > self.limits.max_token_bytes {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "XML comment/PI exceeds max_token_bytes",
                        ));
                    }
                    continue;
                } else {
                    skipped += rel;
                    self.pos = candidate;
                }
            } else {
                skipped += search.len();
                self.pos = self.buf.len();
                if skipped > self.limits.max_token_bytes {
                    return Err(OoxmlError::SecurityLimitExceeded(
                        "XML comment/PI exceeds max_token_bytes",
                    ));
                }
            }
            if !self.fill_more()? {
                return Err(OoxmlError::MalformedXml(err_msg));
            }
        }
    }

    fn read_until_delimiter(
        &mut self,
        delim: &[u8],
        err_msg: &'static str,
    ) -> Result<Vec<u8>, OoxmlError> {
        let mut out = Vec::new();
        let first = delim[0];
        loop {
            let search = &self.buf[self.pos..];
            if let Some(rel) = find_byte_swar(search, first) {
                let candidate = self.pos + rel;
                if self.buf.len() - candidate >= delim.len() {
                    out.extend_from_slice(&self.buf[self.pos..candidate]);
                    if &self.buf[candidate..candidate + delim.len()] == delim {
                        self.pos = candidate + delim.len();
                        return Ok(out);
                    }
                    out.push(first);
                    self.pos = candidate + 1;
                } else {
                    out.extend_from_slice(&self.buf[self.pos..candidate]);
                    self.pos = candidate;
                }
            } else {
                out.extend_from_slice(search);
                self.pos = self.buf.len();
            }
            if out.len() > self.limits.max_text_bytes {
                return Err(OoxmlError::SecurityLimitExceeded(
                    "CDATA section exceeds max_text_bytes",
                ));
            }
            if !self.fill_more()? {
                return Err(OoxmlError::MalformedXml(err_msg));
            }
        }
    }
}

#[inline]
fn strip_prefix(name: &str) -> &str {
    match name.find(':') {
        Some(idx) => &name[idx + 1..],
        None => name,
    }
}

#[inline]
fn starts_with_ascii_ci(haystack: &[u8], needle_upper: &[u8]) -> bool {
    if haystack.len() < needle_upper.len() {
        return false;
    }
    for i in 0..needle_upper.len() {
        if haystack[i].to_ascii_uppercase() != needle_upper[i] {
            return false;
        }
    }
    true
}

/// Computes the longest prefix length of `bytes` ending on a complete UTF-8 codepoint boundary.
fn complete_utf8_prefix_len(bytes: &[u8]) -> usize {
    let len = bytes.len();
    if len == 0 {
        return 0;
    }
    // Check last 1..=3 bytes for an incomplete trailing multi-byte UTF-8 sequence
    let back_limit = len.min(4);
    for back in 1..=back_limit {
        let idx = len - back;
        let b = bytes[idx];
        if b < 0x80 {
            return len;
        }
        // Leading byte (not continuation 10xxxxxx)
        if (b & 0xC0) != 0x80 {
            let expected_width = utf8_char_width(b);
            return if back < expected_width { idx } else { len };
        }
    }
    len
}

fn parse_tag_attrs(raw: &str, max_attrs: usize) -> Result<Vec<(String, String)>, OoxmlError> {
    let mut attrs = Vec::new();
    let mut rest = raw.trim();
    while !rest.is_empty() {
        if attrs.len() >= max_attrs {
            return Err(OoxmlError::SecurityLimitExceeded(
                "XML element exceeds max_attrs_per_element",
            ));
        }
        let Some(eq) = rest.find('=') else {
            break;
        };
        let key_raw = rest[..eq].trim();
        let after_eq = rest[eq + 1..].trim_start();
        let Some(&q) = after_eq.as_bytes().first() else {
            return Err(OoxmlError::MalformedXml("missing attribute value quote"));
        };
        if q != b'"' && q != b'\'' {
            return Err(OoxmlError::MalformedXml("unquoted XML attribute value"));
        }
        let body = &after_eq[1..];
        let Some(close_q) = find_byte_swar(body.as_bytes(), q) else {
            return Err(OoxmlError::MalformedXml("unterminated XML attribute quote"));
        };
        let val_raw = &body[..close_q];
        attrs.push((strip_prefix(key_raw).to_owned(), unescape_xml_swar(val_raw)));
        rest = body[close_q + 1..].trim_start();
    }
    Ok(attrs)
}

#[inline]
fn attr_lookup<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

// ---------------------------------------------------------------------------
// Streaming Shared String Table Reader & Writer
// ---------------------------------------------------------------------------

/// Streams `xl/sharedStrings.xml` directly into a `CompactSst` arena with Fail-Closed limits,
/// ignoring `<rPh>` phonetic runs and concatenating `<r><t>` rich-text runs.
pub fn read_compact_sst_streaming<R: Read>(
    reader: R,
    limits: StreamingSaxLimits,
) -> Result<CompactSst, OoxmlError> {
    let mut lexer = IncrementalXmlLexer::new(reader, limits);
    let mut sst = CompactSst::new();
    let mut in_si = false;
    let mut in_t = false;
    let mut rph_depth = 0usize;
    let mut current_si = String::new();

    loop {
        match lexer.next_token()? {
            SaxToken::Eof => break,
            SaxToken::StartElement {
                local_name,
                self_closing,
                ..
            } => match local_name.as_str() {
                "si" => {
                    if sst.len() >= limits.max_sst_entries {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "SST entry count exceeds max_sst_entries",
                        ));
                    }
                    if self_closing {
                        sst.push_raw("")?;
                    } else {
                        in_si = true;
                        current_si.clear();
                    }
                }
                "rPh" if in_si && !self_closing => {
                    rph_depth += 1;
                }
                "t" if in_si && rph_depth == 0 && !self_closing => {
                    in_t = true;
                }
                _ => {}
            },
            SaxToken::EndElement { local_name } => match local_name.as_str() {
                "t" => {
                    in_t = false;
                }
                "rPh" => {
                    rph_depth = rph_depth.saturating_sub(1);
                }
                "si" if in_si => {
                    in_si = false;
                    in_t = false;
                    rph_depth = 0;
                    if sst.arena_bytes() + current_si.len() > limits.max_sst_total_bytes {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "SST total UTF-8 bytes exceed max_sst_total_bytes",
                        ));
                    }
                    sst.push_raw(&current_si)?;
                }
                _ => {}
            },
            SaxToken::Text(t) | SaxToken::CData(t) => {
                if in_t && rph_depth == 0 {
                    let dec = unescape_xstring_swar(&t);
                    if current_si.len() + dec.len() > limits.max_text_bytes {
                        return Err(OoxmlError::SecurityLimitExceeded(
                            "SST entry exceeds max_text_bytes",
                        ));
                    }
                    current_si.push_str(&dec);
                }
            }
        }
    }

    Ok(sst)
}

/// Streams a `CompactSst` directly to `W: Write` as valid ECMA-376 `xl/sharedStrings.xml`
/// using bounded chunk flushing.
pub fn write_compact_sst_streaming<W: Write>(
    writer: &mut W,
    sst: &CompactSst,
    total_refs: usize,
) -> Result<u64, OoxmlError> {
    let mut buf = Vec::with_capacity(64 * 1024);
    let mut written = 0u64;

    let hdr = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"{}\" uniqueCount=\"{}\">",
        total_refs,
        sst.len()
    );
    buf.extend_from_slice(hdr.as_bytes());

    for s in sst.iter() {
        buf.extend_from_slice(b"<si><t xml:space=\"preserve\">");
        write_xstring_escaped_swar(&mut buf, s);
        buf.extend_from_slice(b"</t></si>");
        if buf.len() >= 32 * 1024 {
            writer
                .write_all(&buf)
                .map_err(|_| OoxmlError::MalformedXml("I/O error writing SST"))?;
            written += buf.len() as u64;
            buf.clear();
        }
    }

    buf.extend_from_slice(b"</sst>");
    writer
        .write_all(&buf)
        .map_err(|_| OoxmlError::MalformedXml("I/O error writing SST footer"))?;
    written += buf.len() as u64;
    Ok(written)
}

// ---------------------------------------------------------------------------
// ECMA-376 Shared-Formula Relative A1 Offset Translator
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct SharedFormulaMaster {
    anchor: CellAddr,
    formula: String,
    #[allow(dead_code)]
    ref_rect: Option<CellRect>,
}

/// Tracks `<f t="shared" si="N" ref="...">` masters during streaming sheet ingestion and
/// translates relative A1 references (`A2`, `$A2`, `A$2`, `$A$2`) for follower cells.
#[derive(Debug, Clone, Default)]
pub struct SharedFormulaTable {
    masters: HashMap<u32, SharedFormulaMaster>,
}

impl SharedFormulaTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        si: u32,
        anchor: CellAddr,
        formula: String,
        ref_rect: Option<CellRect>,
    ) {
        self.masters.insert(
            si,
            SharedFormulaMaster {
                anchor,
                formula,
                ref_rect,
            },
        );
    }

    /// Reconstructs the shifted A1 formula for `target` sharing group `si`.
    pub fn translate_for(&self, si: u32, target: CellAddr) -> Option<String> {
        let master = self.masters.get(&si)?;
        let dr = (target.row as i64) - (master.anchor.row as i64);
        let dc = (target.col as i64) - (master.anchor.col as i64);
        if dr == 0 && dc == 0 {
            return Some(master.formula.clone());
        }
        Some(shift_formula_a1_refs(&master.formula, dr, dc))
    }
}

/// Shifts relative A1 cell references in an Excel formula by `(dr, dc)` while skipping string
/// literals (`"..."`), quoted sheet names (`'...'!`), function names (`SUM(`), and error tokens.
pub fn shift_formula_a1_refs(formula: &str, dr: i64, dc: i64) -> String {
    let bytes = formula.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 8);
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        // Double-quoted string literal: copy verbatim (including doubled "" escapes)
        if b == b'"' {
            out.push('"');
            i += 1;
            while i < len {
                out.push(bytes[i] as char);
                if bytes[i] == b'"' {
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        out.push('"');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        // Single-quoted sheet name: copy verbatim up to closing quote
        if b == b'\'' {
            out.push('\'');
            i += 1;
            while i < len {
                out.push(bytes[i] as char);
                if bytes[i] == b'\'' {
                    if i + 1 < len && bytes[i + 1] == b'\'' {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        // Candidate A1 reference start: '$' or ASCII alphabetic, NOT preceded by identifier char
        let prev_is_ident = i > 0
            && (bytes[i - 1].is_ascii_alphanumeric()
                || bytes[i - 1] == b'_'
                || bytes[i - 1] == b'.');
        if !prev_is_ident && (b == b'$' || b.is_ascii_alphabetic()) {
            if let Some((shifted, end_idx)) = try_parse_and_shift_a1(bytes, i, dr, dc) {
                out.push_str(&shifted);
                i = end_idx;
                continue;
            }
        }

        // Copy UTF-8 char
        let ch_len = utf8_char_width(b);
        let end = (i + ch_len).min(len);
        if let Ok(s) = std::str::from_utf8(&bytes[i..end]) {
            out.push_str(s);
        }
        i = end;
    }

    out
}

fn try_parse_and_shift_a1(bytes: &[u8], start: usize, dr: i64, dc: i64) -> Option<(String, usize)> {
    let len = bytes.len();
    let mut p = start;

    let lock_col = if p < len && bytes[p] == b'$' {
        p += 1;
        true
    } else {
        false
    };

    let col_start = p;
    let mut col_acc = 0u32;
    while p < len && bytes[p].is_ascii_alphabetic() {
        let up = bytes[p].to_ascii_uppercase();
        col_acc = col_acc
            .checked_mul(26)?
            .checked_add((up - b'A' + 1) as u32)?;
        p += 1;
        if p - col_start > 3 {
            return None;
        }
    }
    if p == col_start || col_acc == 0 || col_acc > EXCEL_MAX_COLS as u32 {
        return None;
    }

    let lock_row = if p < len && bytes[p] == b'$' {
        p += 1;
        true
    } else {
        false
    };

    let row_start = p;
    let mut row_acc = 0u32;
    if p >= len || !bytes[p].is_ascii_digit() || bytes[p] == b'0' {
        return None;
    }
    while p < len && bytes[p].is_ascii_digit() {
        row_acc = row_acc
            .checked_mul(10)?
            .checked_add((bytes[p] - b'0') as u32)?;
        p += 1;
        if row_acc > EXCEL_MAX_ROWS {
            return None;
        }
    }
    if p == row_start || row_acc == 0 {
        return None;
    }

    // Reject if followed by '(' (function name like LOG10), '!' (unquoted sheet name like Sheet1!),
    // or identifier continuation (named range like Q1_Sales).
    if p < len {
        let next = bytes[p];
        if next == b'('
            || next == b'!'
            || next == b'_'
            || next == b'.'
            || next.is_ascii_alphabetic()
        {
            return None;
        }
    }

    let new_col = if lock_col {
        col_acc as i64
    } else {
        (col_acc as i64) + dc
    };
    let new_row = if lock_row {
        row_acc as i64
    } else {
        (row_acc as i64) + dr
    };

    if new_col < 1
        || new_col > EXCEL_MAX_COLS as i64
        || new_row < 1
        || new_row > EXCEL_MAX_ROWS as i64
    {
        return Some(("#REF!".to_owned(), p));
    }

    let mut out = String::with_capacity(12);
    if lock_col {
        out.push('$');
    }
    out.push_str(&col_to_letters(new_col as u16));
    if lock_row {
        out.push('$');
    }
    out.push_str(&new_row.to_string());
    Some((out, p))
}

// ---------------------------------------------------------------------------
// Streaming Worksheet Data Model
// ---------------------------------------------------------------------------

/// Worksheet metadata header fields encountered before `<sheetData>`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamSheetMetadata {
    pub dimension: Option<CellRect>,
    pub default_row_height: Option<f64>,
    pub default_col_width: Option<f64>,
    pub col_widths: Vec<ColSpanWidth>,
}

/// Formula classification decoded from `<f ...>` on a streamed cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamFormulaKind {
    Normal,
    Array(Option<CellRect>),
    DynamicArray,
    Shared { si: u32, ref_rect: Option<CellRect> },
}

/// Decoded formula payload on a streamed cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamFormula {
    pub text: String,
    pub kind: StreamFormulaKind,
}

/// Single streamed worksheet cell.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamCell {
    pub addr: CellAddr,
    pub value: CellValue,
    pub style: StyleId,
    pub formula: Option<StreamFormula>,
    /// Preserved raw shared-string index when no SST was attached to the reader.
    pub raw_sst_index: Option<u32>,
}

/// Single streamed worksheet row emitted by `StreamingSheetReader` or accepted by `StreamingSheetWriter`.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamRow {
    pub row_index: u32,
    pub height: Option<f64>,
    pub custom_height: bool,
    pub hidden: bool,
    pub outline_level: u8,
    pub cells: Vec<StreamCell>,
}

impl StreamRow {
    pub fn new(row_index: u32) -> Self {
        Self {
            row_index,
            height: None,
            custom_height: false,
            hidden: false,
            outline_level: 0,
            cells: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// StreamingSheetReader<R: Read>
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawCellType {
    Number,
    SharedString,
    InlineString,
    FormulaString,
    Bool,
    Error,
    IsoDate,
}

impl RawCellType {
    fn from_attr(t: Option<&str>) -> Self {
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

    fn parse_row_element(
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
                        "row index outside Excel 1..=1048576 bounds",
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

    fn parse_cell_element(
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

fn parse_formula_kind(attrs: &[(String, String)], has_cm_dyn: bool) -> StreamFormulaKind {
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

// ---------------------------------------------------------------------------
// StreamingSheetWriter<W: Write>
// ---------------------------------------------------------------------------

/// String storage mode for `StreamingSheetWriter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
                "streamed row index out of Excel bounds",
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

    fn write_cell_into_buf(&mut self, cell: &StreamCell) -> Result<(), OoxmlError> {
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

    fn flush_if_needed(&mut self) -> Result<(), OoxmlError> {
        if self.buf.len() >= self.flush_threshold {
            self.flush_all()?;
        }
        Ok(())
    }

    fn flush_all(&mut self) -> Result<(), OoxmlError> {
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
fn push_u32_ascii(buf: &mut Vec<u8>, mut val: u32) {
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

/// Zero-allocation 1-based Excel column letters encoder (`1 -> "A"`, `16384 -> "XFD"`).
#[inline]
fn push_col_letters_ascii(buf: &mut Vec<u8>, mut col: u16) {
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

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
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
        let two_rows =
            b"<worksheet><sheetData><row r=\"1\"/><row r=\"2\"/></sheetData></worksheet>";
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
}
