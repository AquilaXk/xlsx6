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
#[non_exhaustive]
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

impl StreamingSaxLimits {
    /// Returns the default Fail-Closed streaming SAX limits.
    pub fn new() -> Self {
        Self::default()
    }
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

mod lexer;
mod reader;
#[cfg(test)]
mod tests;
mod writer;

use lexer::attr_lookup;
pub use lexer::{IncrementalXmlLexer, SaxToken};
pub use reader::StreamingSheetReader;
pub use writer::{StreamSheetFooter, StreamingSheetWriter, StreamingStringMode};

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

/// Shifts relative A1 cell references in a spreadsheet formula by `(dr, dc)` while skipping string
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
#[non_exhaustive]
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
