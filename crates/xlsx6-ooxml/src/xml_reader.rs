use crate::swar_lexer::{find_xml_lt_swar, find_xml_tag_end_swar, scan_xml_for_bang_swar};
use crate::zip_opc::OoxmlError;

pub const DEFAULT_MAX_XML_DEPTH: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XmlEvent<'a> {
    StartElement {
        raw_name: &'a str,
        local_name: &'a str,
        attrs_raw: &'a str,
        self_closing: bool,
    },
    EndElement {
        raw_name: &'a str,
        local_name: &'a str,
    },
    Text(&'a str),
    CData(&'a str),
    Eof,
}

#[inline]
pub fn strip_xml_prefix(name: &str) -> &str {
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

/// Scans an XML document for forbidden `<!DOCTYPE` or `<!ENTITY` declarations outside comments and CDATA,
/// accelerated by 64-bit SWAR `<` scanning.
pub fn reject_dtd_and_entities(xml: &str) -> Result<(), OoxmlError> {
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while let Some(bang_pos) = scan_xml_for_bang_swar(bytes, i) {
        let rest = &bytes[bang_pos..];
        if rest.starts_with(b"<!--") {
            if let Some(end) = xml[bang_pos + 4..].find("-->") {
                i = bang_pos + 4 + end + 3;
                continue;
            } else {
                return Err(OoxmlError::MalformedXml("unclosed XML comment"));
            }
        }
        if rest.starts_with(b"<![CDATA[") {
            if let Some(end) = xml[bang_pos + 9..].find("]]>") {
                i = bang_pos + 9 + end + 3;
                continue;
            } else {
                return Err(OoxmlError::MalformedXml("unclosed CDATA section"));
            }
        }
        if starts_with_ascii_ci(rest, b"<!DOCTYPE") || starts_with_ascii_ci(rest, b"<!ENTITY") {
            return Err(OoxmlError::ForbiddenXmlDtdOrEntity);
        }
        i = bang_pos + 2;
    }
    Ok(())
}

/// Pure-Rust streaming state-machine XML pull-reader supporting arbitrary namespace prefixes
/// (`<x:row>`, `<main:c>`, `r:id`), quotes inside attributes, CDATA, comments, and Fail-Closed DTD/XXE blocking.
pub struct XmlTokenReader<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
    max_depth: usize,
}

impl<'a> XmlTokenReader<'a> {
    pub fn new(xml: &'a str) -> Result<Self, OoxmlError> {
        Self::with_max_depth(xml, DEFAULT_MAX_XML_DEPTH)
    }

    pub fn with_max_depth(xml: &'a str, max_depth: usize) -> Result<Self, OoxmlError> {
        let src = xml.strip_prefix('\u{FEFF}').unwrap_or(xml);
        reject_dtd_and_entities(src)?;
        Ok(Self {
            src,
            pos: 0,
            depth: 0,
            max_depth,
        })
    }

    #[inline]
    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn next_event(&mut self) -> Result<XmlEvent<'a>, OoxmlError> {
        let bytes = self.src.as_bytes();
        let len = bytes.len();

        loop {
            if self.pos >= len {
                return Ok(XmlEvent::Eof);
            }
            let lt_rel = match find_xml_lt_swar(bytes, self.pos) {
                Some(idx) => idx - self.pos,
                None => {
                    let txt = &self.src[self.pos..];
                    self.pos = len;
                    return Ok(XmlEvent::Text(txt));
                }
            };
            if lt_rel > 0 {
                let txt = &self.src[self.pos..self.pos + lt_rel];
                self.pos += lt_rel;
                return Ok(XmlEvent::Text(txt));
            }

            let tag_start = self.pos;
            let after_lt = &self.src[tag_start + 1..];
            if after_lt.is_empty() {
                return Err(OoxmlError::MalformedXml("dangling '<' at EOF"));
            }
            let b1 = after_lt.as_bytes()[0];

            if b1 == b'?' {
                let end_rel = after_lt.find("?>").ok_or(OoxmlError::MalformedXml(
                    "unclosed XML processing instruction",
                ))?;
                self.pos = tag_start + 1 + end_rel + 2;
                continue;
            }

            if b1 == b'!' {
                if let Some(body) = after_lt.strip_prefix("!--") {
                    let end_rel = body
                        .find("-->")
                        .ok_or(OoxmlError::MalformedXml("unclosed XML comment"))?;
                    self.pos = tag_start + 4 + end_rel + 3;
                    continue;
                }
                if let Some(body) = after_lt.strip_prefix("![CDATA[") {
                    let end_rel = body
                        .find("]]>")
                        .ok_or(OoxmlError::MalformedXml("unclosed CDATA section"))?;
                    let cdata = &body[..end_rel];
                    self.pos = tag_start + 9 + end_rel + 3;
                    return Ok(XmlEvent::CData(cdata));
                }
                if starts_with_ascii_ci(&bytes[tag_start..], b"<!DOCTYPE")
                    || starts_with_ascii_ci(&bytes[tag_start..], b"<!ENTITY")
                {
                    return Err(OoxmlError::ForbiddenXmlDtdOrEntity);
                }
                return Err(OoxmlError::MalformedXml("unsupported XML declaration"));
            }

            let gt_pos = find_tag_end_respecting_quotes(self.src, tag_start + 1)
                .ok_or(OoxmlError::MalformedXml("unclosed XML element tag"))?;
            let inside = self.src[tag_start + 1..gt_pos].trim();
            self.pos = gt_pos + 1;

            if inside.is_empty() {
                return Err(OoxmlError::MalformedXml("empty XML tag"));
            }

            if let Some(close_body) = inside.strip_prefix('/') {
                let raw_name = close_body.trim();
                if raw_name.is_empty() {
                    return Err(OoxmlError::MalformedXml("empty closing XML tag"));
                }
                self.depth = self.depth.saturating_sub(1);
                return Ok(XmlEvent::EndElement {
                    raw_name,
                    local_name: strip_xml_prefix(raw_name),
                });
            }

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
            let attrs_raw = core[split_idx..].trim();
            if !self_closing {
                self.depth += 1;
                if self.depth > self.max_depth {
                    return Err(OoxmlError::SecurityLimitExceeded(
                        "XML element nesting depth limit exceeded",
                    ));
                }
            }
            return Ok(XmlEvent::StartElement {
                raw_name,
                local_name: strip_xml_prefix(raw_name),
                attrs_raw,
                self_closing,
            });
        }
    }
}

#[inline]
fn find_tag_end_respecting_quotes(src: &str, start: usize) -> Option<usize> {
    find_xml_tag_end_swar(src.as_bytes(), start)
}

pub struct XmlAttrIter<'a> {
    rest: &'a str,
}

impl<'a> Iterator for XmlAttrIter<'a> {
    type Item = (&'a str, &'a str, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let s = self.rest.trim_start();
        if s.is_empty() {
            self.rest = "";
            return None;
        }
        let eq_pos = s.find('=')?;
        let raw_key = s[..eq_pos].trim_end();
        if raw_key.is_empty() {
            self.rest = "";
            return None;
        }
        let after_eq = s[eq_pos + 1..].trim_start();
        let quote_ch = *after_eq.as_bytes().first()?;
        if quote_ch != b'"' && quote_ch != b'\'' {
            self.rest = "";
            return None;
        }
        let val_body = &after_eq[1..];
        let close_q = val_body.find(quote_ch as char)?;
        let raw_val = &val_body[..close_q];
        self.rest = &val_body[close_q + 1..];
        Some((raw_key, strip_xml_prefix(raw_key), raw_val))
    }
}

#[inline]
pub fn iter_xml_attrs(attrs_raw: &str) -> XmlAttrIter<'_> {
    XmlAttrIter { rest: attrs_raw }
}

#[inline]
pub fn get_attr_local<'a>(attrs_raw: &'a str, target_local: &str) -> Option<&'a str> {
    for (_, local_k, v) in iter_xml_attrs(attrs_raw) {
        if local_k == target_local {
            return Some(v);
        }
    }
    None
}

#[inline]
pub fn get_attr_exact_or_local<'a>(
    attrs_raw: &'a str,
    exact: &str,
    local_fallback: &str,
) -> Option<&'a str> {
    let mut fallback = None;
    for (raw_k, local_k, v) in iter_xml_attrs(attrs_raw) {
        if raw_k == exact {
            return Some(v);
        }
        if local_k == local_fallback && fallback.is_none() {
            fallback = Some(v);
        }
    }
    fallback
}
