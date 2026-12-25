use super::*;

// ---------------------------------------------------------------------------
// Incremental Byte-Chunked SWAR SAX Lexer
// ---------------------------------------------------------------------------

/// Owned SAX token emitted by `IncrementalXmlLexer`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
    pub(super) fn fill_more(&mut self) -> Result<bool, OoxmlError> {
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
    pub(super) fn ensure_avail(&mut self, min_avail: usize) -> Result<(), OoxmlError> {
        while (self.buf.len() - self.pos) < min_avail && !self.eof {
            if !self.fill_more()? {
                break;
            }
        }
        Ok(())
    }

    /// Strips optional UTF-8 BOM at the start of the XML document.
    pub(super) fn strip_bom_if_start(&mut self) -> Result<(), OoxmlError> {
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

    pub(super) fn skip_until_delimiter(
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

    pub(super) fn read_until_delimiter(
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
pub(super) fn strip_prefix(name: &str) -> &str {
    match name.find(':') {
        Some(idx) => &name[idx + 1..],
        None => name,
    }
}

#[inline]
pub(super) fn starts_with_ascii_ci(haystack: &[u8], needle_upper: &[u8]) -> bool {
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
pub(super) fn complete_utf8_prefix_len(bytes: &[u8]) -> usize {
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

pub(super) fn parse_tag_attrs(
    raw: &str,
    max_attrs: usize,
) -> Result<Vec<(String, String)>, OoxmlError> {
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
pub(super) fn attr_lookup<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}
