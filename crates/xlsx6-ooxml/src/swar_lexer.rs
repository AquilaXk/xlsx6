//! Branchless 64-bit SWAR (SIMD-Within-A-Register) byte scanners for high-throughput
//! pure-Rust XML (`<`, `>`, `&`, `"`, `'`) and RFC 4180 CSV lexing under `#![forbid(unsafe_code)]`.
//!
//! Uses Mycroft's zero-byte detection trick (`(v - 0x01..01) & !v & 0x80..80`) on little-endian
//! 8-byte chunks read safely via `u64::from_le_bytes`, eliminating per-byte branches on long runs.

const LO_BITS: u64 = 0x0101_0101_0101_0101;
const HI_BITS: u64 = 0x8080_8080_8080_8080;

/// Broadcasts a single byte `b` into all 8 lanes of a `u64`.
#[inline]
pub const fn splat_byte(b: u8) -> u64 {
    (b as u64).wrapping_mul(LO_BITS)
}

/// Returns a bitmask with `0x80` set in each byte lane where `word` equals `0x00`.
#[inline]
pub const fn has_zero_byte(word: u64) -> u64 {
    word.wrapping_sub(LO_BITS) & !word & HI_BITS
}

/// Returns a bitmask with `0x80` set in each byte lane where `word` equals `needle`.
#[inline]
pub const fn match_byte_lanes(word: u64, needle: u8) -> u64 {
    has_zero_byte(word ^ splat_byte(needle))
}

/// Finds the first index of `needle` in `haystack` using 8-byte SWAR chunks.
#[inline]
pub fn find_byte_swar(haystack: &[u8], needle: u8) -> Option<usize> {
    let splat = splat_byte(needle);
    let len = haystack.len();
    let mut i = 0usize;

    while i + 8 <= len {
        let chunk = [
            haystack[i],
            haystack[i + 1],
            haystack[i + 2],
            haystack[i + 3],
            haystack[i + 4],
            haystack[i + 5],
            haystack[i + 6],
            haystack[i + 7],
        ];
        let word = u64::from_le_bytes(chunk);
        let hit = has_zero_byte(word ^ splat);
        if hit != 0 {
            return Some(i + (hit.trailing_zeros() as usize >> 3));
        }
        i += 8;
    }

    while i < len {
        if haystack[i] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the first index matching either `b1` or `b2` in `haystack` using 8-byte SWAR chunks.
#[inline]
pub fn find_any_2_swar(haystack: &[u8], b1: u8, b2: u8) -> Option<usize> {
    let s1 = splat_byte(b1);
    let s2 = splat_byte(b2);
    let len = haystack.len();
    let mut i = 0usize;

    while i + 8 <= len {
        let word = u64::from_le_bytes([
            haystack[i],
            haystack[i + 1],
            haystack[i + 2],
            haystack[i + 3],
            haystack[i + 4],
            haystack[i + 5],
            haystack[i + 6],
            haystack[i + 7],
        ]);
        let hit = has_zero_byte(word ^ s1) | has_zero_byte(word ^ s2);
        if hit != 0 {
            return Some(i + (hit.trailing_zeros() as usize >> 3));
        }
        i += 8;
    }

    while i < len {
        let b = haystack[i];
        if b == b1 || b == b2 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the first index matching `b1`, `b2`, or `b3` in `haystack` using 8-byte SWAR chunks.
#[inline]
pub fn find_any_3_swar(haystack: &[u8], b1: u8, b2: u8, b3: u8) -> Option<usize> {
    let s1 = splat_byte(b1);
    let s2 = splat_byte(b2);
    let s3 = splat_byte(b3);
    let len = haystack.len();
    let mut i = 0usize;

    while i + 8 <= len {
        let word = u64::from_le_bytes([
            haystack[i],
            haystack[i + 1],
            haystack[i + 2],
            haystack[i + 3],
            haystack[i + 4],
            haystack[i + 5],
            haystack[i + 6],
            haystack[i + 7],
        ]);
        let hit = has_zero_byte(word ^ s1) | has_zero_byte(word ^ s2) | has_zero_byte(word ^ s3);
        if hit != 0 {
            return Some(i + (hit.trailing_zeros() as usize >> 3));
        }
        i += 8;
    }

    while i < len {
        let b = haystack[i];
        if b == b1 || b == b2 || b == b3 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the first index matching any of 4 bytes (`b1..b4`), ideal for CSV (`delim`, `"`, `\r`, `\n`)
/// and XML attribute/text scanning (`<`, `>`, `&`, `"`).
#[inline]
pub fn find_any_4_swar(haystack: &[u8], b1: u8, b2: u8, b3: u8, b4: u8) -> Option<usize> {
    let s1 = splat_byte(b1);
    let s2 = splat_byte(b2);
    let s3 = splat_byte(b3);
    let s4 = splat_byte(b4);
    let len = haystack.len();
    let mut i = 0usize;

    while i + 8 <= len {
        let word = u64::from_le_bytes([
            haystack[i],
            haystack[i + 1],
            haystack[i + 2],
            haystack[i + 3],
            haystack[i + 4],
            haystack[i + 5],
            haystack[i + 6],
            haystack[i + 7],
        ]);
        let hit = has_zero_byte(word ^ s1)
            | has_zero_byte(word ^ s2)
            | has_zero_byte(word ^ s3)
            | has_zero_byte(word ^ s4);
        if hit != 0 {
            return Some(i + (hit.trailing_zeros() as usize >> 3));
        }
        i += 8;
    }

    while i < len {
        let b = haystack[i];
        if b == b1 || b == b2 || b == b3 || b == b4 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Fast SWAR check returning `true` iff every byte in `bytes` is 7-bit ASCII (`< 0x80`).
#[inline]
pub fn is_all_ascii_swar(bytes: &[u8]) -> bool {
    let len = bytes.len();
    let mut i = 0usize;
    while i + 8 <= len {
        let word = u64::from_le_bytes([
            bytes[i],
            bytes[i + 1],
            bytes[i + 2],
            bytes[i + 3],
            bytes[i + 4],
            bytes[i + 5],
            bytes[i + 6],
            bytes[i + 7],
        ]);
        if (word & HI_BITS) != 0 {
            return false;
        }
        i += 8;
    }
    while i < len {
        if bytes[i] >= 0x80 {
            return false;
        }
        i += 1;
    }
    true
}

/// Counts occurrences of byte `target` in `bytes` using 8-byte SWAR + POPCNT.
#[inline]
pub fn count_byte_swar(bytes: &[u8], target: u8) -> usize {
    let splat = splat_byte(target);
    let len = bytes.len();
    let mut i = 0usize;
    let mut count = 0usize;
    while i + 8 <= len {
        let word = u64::from_le_bytes([
            bytes[i],
            bytes[i + 1],
            bytes[i + 2],
            bytes[i + 3],
            bytes[i + 4],
            bytes[i + 5],
            bytes[i + 6],
            bytes[i + 7],
        ]);
        count += has_zero_byte(word ^ splat).count_ones() as usize;
        i += 8;
    }
    while i < len {
        if bytes[i] == target {
            count += 1;
        }
        i += 1;
    }
    count
}

/// Finds the closing `>` of an XML tag starting at `start` (after `<`), skipping quoted attribute values
/// using SWAR jumps to `>`, `"`, and `'`.
pub fn find_xml_tag_end_swar(bytes: &[u8], start: usize) -> Option<usize> {
    let mut pos = start;
    let mut in_quote: Option<u8> = None;

    while pos < bytes.len() {
        if let Some(q) = in_quote {
            let rel = find_byte_swar(&bytes[pos..], q)?;
            pos += rel + 1;
            in_quote = None;
        } else {
            let rel = find_any_3_swar(&bytes[pos..], b'>', b'"', b'\'')?;
            pos += rel;
            match bytes[pos] {
                b'>' => return Some(pos),
                b'"' => {
                    in_quote = Some(b'"');
                    pos += 1;
                }
                b'\'' => {
                    in_quote = Some(b'\'');
                    pos += 1;
                }
                _ => pos += 1,
            }
        }
    }
    None
}

/// Scans an XML text slice starting at `start` for the next `<` using SWAR.
#[inline]
pub fn find_xml_lt_swar(bytes: &[u8], start: usize) -> Option<usize> {
    find_byte_swar(&bytes[start..], b'<').map(|rel| start + rel)
}

/// Scans an XML text slice for the first entity escape or tag delimiter (`&` or `<`).
#[inline]
pub fn find_xml_special_swar(bytes: &[u8], start: usize) -> Option<usize> {
    find_any_2_swar(&bytes[start..], b'<', b'&').map(|rel| start + rel)
}

/// Result of scanning a single RFC 4180 CSV field via SWAR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvFieldEnd {
    Delimiter(usize),
    LineFeed(usize),
    CrLf(usize),
    Eof(usize),
}

/// Scans an unquoted RFC 4180 CSV field starting at `start` using 4-byte SWAR detection.
pub fn scan_csv_unquoted_field_swar(bytes: &[u8], start: usize, delim: u8) -> CsvFieldEnd {
    if start >= bytes.len() {
        return CsvFieldEnd::Eof(bytes.len());
    }
    match find_any_3_swar(&bytes[start..], delim, b'\n', b'\r') {
        Some(rel) => {
            let idx = start + rel;
            let b = bytes[idx];
            if b == delim {
                CsvFieldEnd::Delimiter(idx)
            } else if b == b'\n' {
                CsvFieldEnd::LineFeed(idx)
            } else if idx + 1 < bytes.len() && bytes[idx + 1] == b'\n' {
                CsvFieldEnd::CrLf(idx)
            } else {
                CsvFieldEnd::LineFeed(idx)
            }
        }
        None => CsvFieldEnd::Eof(bytes.len()),
    }
}

/// Scans an XML `<!` declaration marker across a document buffer using SWAR `<` jumps
/// to validate absence of `<!DOCTYPE` / `<!ENTITY` at multi-GB/s throughput.
pub fn scan_xml_for_bang_swar(bytes: &[u8], start: usize) -> Option<usize> {
    let mut pos = start;
    while pos < bytes.len() {
        let rel = find_byte_swar(&bytes[pos..], b'<')?;
        let idx = pos + rel;
        if idx + 1 < bytes.len() && bytes[idx + 1] == b'!' {
            return Some(idx);
        }
        pos = idx + 1;
    }
    None
}

/// Fast SWAR CSV record tokenizer that extracts raw field slices (handling RFC 4180 `""` escaping)
/// without per-byte branching on unquoted fields.
pub fn parse_csv_records_swar(input: &str, delim: u8) -> Vec<Vec<String>> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut pos = 0usize;

    if len >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        pos = 3;
    }

    while pos < len {
        if bytes[pos] == b'"' {
            pos += 1;
            let mut field = String::new();
            while pos < len {
                match find_byte_swar(&bytes[pos..], b'"') {
                    Some(rel) => {
                        let q_pos = pos + rel;
                        if let Ok(seg) = std::str::from_utf8(&bytes[pos..q_pos]) {
                            field.push_str(seg);
                        }
                        if q_pos + 1 < len && bytes[q_pos + 1] == b'"' {
                            field.push('"');
                            pos = q_pos + 2;
                        } else {
                            pos = q_pos + 1;
                            break;
                        }
                    }
                    None => {
                        if let Ok(seg) = std::str::from_utf8(&bytes[pos..]) {
                            field.push_str(seg);
                        }
                        pos = len;
                        break;
                    }
                }
            }
            row.push(field);
            if pos < len {
                if bytes[pos] == delim {
                    pos += 1;
                    if pos == len {
                        row.push(String::new());
                    }
                } else if bytes[pos] == b'\r' {
                    pos += 1;
                    if pos < len && bytes[pos] == b'\n' {
                        pos += 1;
                    }
                    records.push(std::mem::take(&mut row));
                } else if bytes[pos] == b'\n' {
                    pos += 1;
                    records.push(std::mem::take(&mut row));
                }
            }
        } else {
            let end = scan_csv_unquoted_field_swar(bytes, pos, delim);
            match end {
                CsvFieldEnd::Delimiter(idx) => {
                    let seg = std::str::from_utf8(&bytes[pos..idx]).unwrap_or("");
                    row.push(seg.to_owned());
                    pos = idx + 1;
                    if pos == len {
                        row.push(String::new());
                    }
                }
                CsvFieldEnd::CrLf(idx) => {
                    let seg = std::str::from_utf8(&bytes[pos..idx]).unwrap_or("");
                    row.push(seg.to_owned());
                    pos = idx + 2;
                    records.push(std::mem::take(&mut row));
                }
                CsvFieldEnd::LineFeed(idx) => {
                    let seg = std::str::from_utf8(&bytes[pos..idx]).unwrap_or("");
                    row.push(seg.to_owned());
                    pos = idx + 1;
                    records.push(std::mem::take(&mut row));
                }
                CsvFieldEnd::Eof(idx) => {
                    let seg = std::str::from_utf8(&bytes[pos..idx]).unwrap_or("");
                    row.push(seg.to_owned());
                    pos = idx;
                }
            }
        }
    }

    if !row.is_empty() {
        records.push(row);
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swar_find_and_count_match_scalar_across_all_alignments() {
        let mut buf = vec![b'a'; 128];
        for pos in [0usize, 1, 7, 8, 9, 15, 16, 63, 64, 127] {
            buf.fill(b'a');
            buf[pos] = b'<';
            assert_eq!(find_byte_swar(&buf, b'<'), Some(pos));
            assert_eq!(find_any_4_swar(&buf, b'>', b'&', b'<', b'"'), Some(pos));
            assert_eq!(count_byte_swar(&buf, b'<'), 1);
        }
        assert!(is_all_ascii_swar(&buf));
        buf[77] = 0xE2;
        assert!(!is_all_ascii_swar(&buf));
    }

    #[test]
    fn swar_xml_tag_end_respects_quotes_and_csv_parses_rfc4180() {
        let xml = br#"<c r="A1" t="str" formula="IF(A>1, 'x>y', 0)"><v>ok</v></c>"#;
        let gt = find_xml_tag_end_swar(xml, 1).expect("closing gt");
        assert_eq!(
            &xml[..=gt],
            br#"<c r="A1" t="str" formula="IF(A>1, 'x>y', 0)">"#
        );

        let csv =
            "Name,Note,Amount\r\n\"Alpha, Inc.\",\"He said \"\"hi\"\"\",1234.50\nBeta,Plain,99\n";
        let recs = parse_csv_records_swar(csv, b',');
        assert_eq!(recs.len(), 3);
        assert_eq!(recs[0], vec!["Name", "Note", "Amount"]);
        assert_eq!(recs[1], vec!["Alpha, Inc.", "He said \"hi\"", "1234.50"]);
        assert_eq!(recs[2], vec!["Beta", "Plain", "99"]);
    }
}
