//! Pure-Rust `#![forbid(unsafe_code)]` TrueType `/FontFile2` subsetter and `/ToUnicode` CMap
//! generator for PDF 1.7 Type0 (`/Identity-H` CIDFontType2) embedded Unicode fonts.
//!
//! Computes the minimal glyph closure (including recursive composite components + `.notdef`),
//! rebuilds a valid checksummed SFNT TrueType binary containing `head`, `hhea`, `maxp`, `OS/2`,
//! `hmtx`, `loca`, `glyf`, `post` (format 3.0), and hinting tables (`cvt `, `fpgm`, `prep`),
//! and wraps compressed streams with RFC 1950 zlib framing (`deflate_compress` + Adler-32).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use xlsx6_ooxml::deflate_compress;

use crate::ttf_engine::TrueTypeFont;

#[inline]
fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

#[inline]
fn read_i16_be(data: &[u8], off: usize) -> Option<i16> {
    read_u16_be(data, off).map(|v| v as i16)
}

/// Computes RFC 1950 Adler-32 checksum for PDF `/FlateDecode` zlib streams.
pub fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + (byte as u32)) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

/// Compresses `raw` into an RFC 1950 zlib stream (`0x78 0x9C` + DEFLATE + Adler-32) for PDF `/FlateDecode`.
pub fn zlib_compress_pdf(raw: &[u8]) -> Vec<u8> {
    let deflated = deflate_compress(raw);
    let mut out = Vec::with_capacity(deflated.len() + 6);
    out.push(0x78);
    out.push(0x9C);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

/// Computes standard OpenType SFNT table checksum (big-endian `u32` sum, 4-byte zero-padded).
pub fn sfnt_checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    let mut i = 0usize;
    while i + 4 <= data.len() {
        let w = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        sum = sum.wrapping_add(w);
        i += 4;
    }
    if i < data.len() {
        let mut tail = [0u8; 4];
        for (j, &b) in data[i..].iter().enumerate() {
            tail[j] = b;
        }
        sum = sum.wrapping_add(u32::from_be_bytes(tail));
    }
    sum
}

/// Result of subsetting a `TrueTypeFont` for PDF Type0 `/Identity-H` embedding.
#[derive(Debug, Clone)]
pub struct SubsetTrueTypePdf {
    pub subset_tag: String,
    pub base_font_name: String,
    pub sfnt_bytes: Vec<u8>,
    /// Original GID -> compact subset GID (`0..subset_glyph_count`).
    pub old_to_new_gid: BTreeMap<u16, u16>,
    /// Subset GID -> Unicode scalar value (for `/ToUnicode` CMap).
    pub new_gid_to_unicode: BTreeMap<u16, char>,
    /// Subset GID -> advance width scaled to PDF 1000-unit glyph space.
    pub widths_1000: Vec<u16>,
    pub ascent_1000: i32,
    pub descent_1000: i32,
    pub cap_height_1000: i32,
    pub bbox_1000: [i32; 4],
}

impl SubsetTrueTypePdf {
    /// Encodes a Unicode string into PDF `<HHHH...>` hex CID string using `old_to_new_gid`.
    pub fn encode_hex_cids(&self, font: &TrueTypeFont, text: &str) -> String {
        let mut out = String::with_capacity(text.len() * 4 + 2);
        out.push('<');
        for ch in text.chars() {
            let orig_gid = font.glyph_id(ch);
            let sub_gid = self.old_to_new_gid.get(&orig_gid).copied().unwrap_or(0);
            let _ = write!(out, "{:04X}", sub_gid);
        }
        out.push('>');
        out
    }

    /// Generates the PDF `/W [0 [w0 w1 ...]]` CIDFont width array string.
    pub fn pdf_widths_array(&self) -> String {
        let mut out = String::with_capacity(self.widths_1000.len() * 5 + 16);
        out.push_str("[0 [");
        for (i, &w) in self.widths_1000.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            let _ = write!(out, "{}", w);
        }
        out.push_str("]]");
        out
    }

    /// Generates a valid Adobe CMap `/ToUnicode` stream mapping every subset GID back to UTF-16BE.
    pub fn to_unicode_cmap(&self) -> Vec<u8> {
        let mut s = String::new();
        s.push_str("/CIDInit /ProcSet findresource begin\n");
        s.push_str("12 dict begin\n");
        s.push_str("begincmap\n");
        s.push_str("/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n");
        s.push_str("/CMapName /Adobe-Identity-UCS def\n");
        s.push_str("/CMapType 2 def\n");
        s.push_str("1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");

        let pairs: Vec<(u16, char)> = self
            .new_gid_to_unicode
            .iter()
            .map(|(&g, &c)| (g, c))
            .collect();
        for chunk in pairs.chunks(100) {
            let _ = writeln!(s, "{} beginbfchar", chunk.len());
            for &(gid, ch) in chunk {
                let mut u16_buf = [0u16; 2];
                let enc = ch.encode_utf16(&mut u16_buf);
                let _ = write!(s, "<{:04X}> <", gid);
                for &u in enc.iter() {
                    let _ = write!(s, "{:04X}", u);
                }
                s.push_str(">\n");
            }
            s.push_str("endbfchar\n");
        }

        s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        s.into_bytes()
    }
}

/// Builds a minimal, spec-compliant TrueType subset SFNT binary covering `used_chars`.
pub fn subset_truetype_for_pdf(
    font: &TrueTypeFont,
    used_chars: &BTreeSet<char>,
    tag_seed: usize,
) -> Result<SubsetTrueTypePdf, crate::FontError> {
    if !font.has_glyf_outlines() {
        return Err(crate::FontError::InvalidSfnt(
            "font lacks glyf/loca tables for TrueType subsetting".to_owned(),
        ));
    }
    let glyf_orig = font
        .table_slice(b"glyf")
        .ok_or_else(|| crate::FontError::InvalidSfnt("missing glyf".to_owned()))?;

    // 1. Collect initial GIDs + Unicode reverse map
    let mut needed_gids: BTreeSet<u16> = BTreeSet::new();
    needed_gids.insert(0); // .notdef MUST be GID 0
    let mut orig_gid_to_char: BTreeMap<u16, char> = BTreeMap::new();
    for &ch in used_chars {
        let gid = font.glyph_id(ch);
        needed_gids.insert(gid);
        orig_gid_to_char.entry(gid).or_insert(ch);
    }

    // 2. Recursively expand composite glyph dependencies
    let mut queue: Vec<u16> = needed_gids.iter().copied().collect();
    while let Some(gid) = queue.pop() {
        if let Some((start, end)) = font.glyph_loca_range(gid) {
            if start < end {
                if let Some(slice) = glyf_orig.get(start..end) {
                    if slice.len() >= 10 && read_i16_be(slice, 0).unwrap_or(0) < 0 {
                        for comp_gid in collect_composite_component_gids(slice) {
                            if needed_gids.insert(comp_gid) {
                                queue.push(comp_gid);
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Assign dense subset GIDs `0..M`
    let mut old_to_new: BTreeMap<u16, u16> = BTreeMap::new();
    let mut new_to_old: Vec<u16> = Vec::with_capacity(needed_gids.len());
    for (new_idx, &old_gid) in needed_gids.iter().enumerate() {
        old_to_new.insert(old_gid, new_idx as u16);
        new_to_old.push(old_gid);
    }
    let new_num_glyphs = new_to_old.len() as u16;

    let mut new_gid_to_unicode: BTreeMap<u16, char> = BTreeMap::new();
    for (&orig_gid, &ch) in &orig_gid_to_char {
        if let Some(&new_gid) = old_to_new.get(&orig_gid) {
            new_gid_to_unicode.insert(new_gid, ch);
        }
    }

    // 4. Rebuild `glyf`, `loca` (32-bit format 1), and `hmtx`
    let mut new_glyf: Vec<u8> = Vec::new();
    let mut new_loca: Vec<u8> = Vec::with_capacity((new_num_glyphs as usize + 1) * 4);
    let mut new_hmtx: Vec<u8> = Vec::with_capacity((new_num_glyphs as usize) * 4);
    let mut widths_1000: Vec<u16> = Vec::with_capacity(new_num_glyphs as usize);
    let upm = (font.metrics.units_per_em.max(1)) as f64;

    for &old_gid in &new_to_old {
        let hm = font.h_metrics(old_gid);
        new_hmtx.extend_from_slice(&hm.advance_width.to_be_bytes());
        new_hmtx.extend_from_slice(&hm.lsb.to_be_bytes());
        widths_1000.push(((hm.advance_width as f64 * 1000.0) / upm).round() as u16);

        new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
        if let Some((start, end)) = font.glyph_loca_range(old_gid) {
            if start < end {
                if let Some(slice) = glyf_orig.get(start..end) {
                    let mut gbytes = slice.to_vec();
                    if gbytes.len() >= 10 && read_i16_be(&gbytes, 0).unwrap_or(0) < 0 {
                        remap_composite_gids_in_place(&mut gbytes, &old_to_new);
                    }
                    new_glyf.extend_from_slice(&gbytes);
                    while new_glyf.len() % 4 != 0 {
                        new_glyf.push(0);
                    }
                }
            }
        }
    }
    new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
    if new_glyf.is_empty() {
        new_glyf.extend_from_slice(&[0u8; 4]);
    }

    // 5. Patch `head` (checkSumAdjustment = 0, indexToLocFormat = 1), `hhea` (numberOfHMetrics), `maxp` (numGlyphs)
    let mut new_head = font
        .table_slice(b"head")
        .ok_or_else(|| crate::FontError::InvalidSfnt("missing head".to_owned()))?
        .to_vec();
    if new_head.len() < 54 {
        return Err(crate::FontError::InvalidSfnt("head too short".to_owned()));
    }
    new_head[8..12].copy_from_slice(&0u32.to_be_bytes());
    new_head[50..52].copy_from_slice(&1i16.to_be_bytes()); // long 32-bit loca offsets

    let x_min = read_i16_be(&new_head, 36).unwrap_or(-200);
    let y_min = read_i16_be(&new_head, 38).unwrap_or(-250);
    let x_max = read_i16_be(&new_head, 40).unwrap_or(1000);
    let y_max = read_i16_be(&new_head, 42).unwrap_or(950);

    let mut new_hhea = font
        .table_slice(b"hhea")
        .ok_or_else(|| crate::FontError::InvalidSfnt("missing hhea".to_owned()))?
        .to_vec();
    if new_hhea.len() < 36 {
        return Err(crate::FontError::InvalidSfnt("hhea too short".to_owned()));
    }
    new_hhea[34..36].copy_from_slice(&new_num_glyphs.to_be_bytes());

    let mut new_maxp = font
        .table_slice(b"maxp")
        .ok_or_else(|| crate::FontError::InvalidSfnt("missing maxp".to_owned()))?
        .to_vec();
    if new_maxp.len() < 6 {
        return Err(crate::FontError::InvalidSfnt("maxp too short".to_owned()));
    }
    new_maxp[4..6].copy_from_slice(&new_num_glyphs.to_be_bytes());

    // Minimal `post` Format 3.0 header (32 bytes, no glyph names required for CIDFontType2)
    let mut new_post = vec![0u8; 32];
    new_post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    new_post[8..10].copy_from_slice(&font.metrics.underline_position.to_be_bytes());
    new_post[10..12].copy_from_slice(&font.metrics.underline_thickness.to_be_bytes());

    // 6. Assemble sorted SFNT table list
    let mut tables: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    tables.insert(*b"glyf", new_glyf);
    tables.insert(*b"head", new_head);
    tables.insert(*b"hhea", new_hhea);
    tables.insert(*b"hmtx", new_hmtx);
    tables.insert(*b"loca", new_loca);
    tables.insert(*b"maxp", new_maxp);
    tables.insert(*b"post", new_post);
    for opt_tag in [b"OS/2", b"cvt ", b"fpgm", b"prep"] {
        if let Some(sl) = font.table_slice(opt_tag) {
            tables.insert(*opt_tag, sl.to_vec());
        }
    }

    let sfnt_bytes = assemble_sfnt_binary(&tables);

    // Deterministic 6-uppercase-letter subset tag (`AAAAAA`..`ZZZZZZ`)
    let mut tag_chars = [b'A'; 6];
    let mut v = tag_seed.wrapping_mul(2654435761) ^ used_chars.len();
    for ch in &mut tag_chars {
        *ch = b'A' + (v % 26) as u8;
        v /= 26;
    }
    let subset_tag = String::from_utf8_lossy(&tag_chars).into_owned();
    let clean_fam: String = font
        .family_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let style_sfx = match (font.is_bold, font.is_italic) {
        (true, true) => "-BoldItalic",
        (true, false) => "-Bold",
        (false, true) => "-Italic",
        (false, false) => "",
    };
    let base_font_name = format!(
        "{}+{}{}",
        subset_tag,
        if clean_fam.is_empty() {
            "Xlsx6Sans"
        } else {
            &clean_fam
        },
        style_sfx
    );

    let scale_1000 = |u: i16| -> i32 { ((u as f64 * 1000.0) / upm).round() as i32 };
    Ok(SubsetTrueTypePdf {
        subset_tag,
        base_font_name,
        sfnt_bytes,
        old_to_new_gid: old_to_new,
        new_gid_to_unicode,
        widths_1000,
        ascent_1000: scale_1000(font.metrics.ascent),
        descent_1000: scale_1000(font.metrics.descent),
        cap_height_1000: (scale_1000(font.metrics.ascent) * 72) / 100,
        bbox_1000: [
            scale_1000(x_min),
            scale_1000(y_min),
            scale_1000(x_max),
            scale_1000(y_max),
        ],
    })
}

fn collect_composite_component_gids(slice: &[u8]) -> Vec<u16> {
    let mut out = Vec::new();
    let mut pos = 10usize;
    loop {
        if pos + 4 > slice.len() {
            break;
        }
        let flags = read_u16_be(slice, pos).unwrap_or(0);
        let gid = read_u16_be(slice, pos + 2).unwrap_or(0);
        out.push(gid);
        pos += 4;
        pos += if (flags & 0x0001) != 0 { 4 } else { 2 };
        if (flags & 0x0008) != 0 {
            pos += 2;
        } else if (flags & 0x0040) != 0 {
            pos += 4;
        } else if (flags & 0x0080) != 0 {
            pos += 8;
        }
        if (flags & 0x0020) == 0 {
            break;
        }
    }
    out
}

fn remap_composite_gids_in_place(slice: &mut [u8], map: &BTreeMap<u16, u16>) {
    let mut pos = 10usize;
    loop {
        if pos + 4 > slice.len() {
            break;
        }
        let flags = read_u16_be(slice, pos).unwrap_or(0);
        let old_gid = read_u16_be(slice, pos + 2).unwrap_or(0);
        let new_gid = map.get(&old_gid).copied().unwrap_or(0);
        slice[pos + 2..pos + 4].copy_from_slice(&new_gid.to_be_bytes());
        pos += 4;
        pos += if (flags & 0x0001) != 0 { 4 } else { 2 };
        if (flags & 0x0008) != 0 {
            pos += 2;
        } else if (flags & 0x0040) != 0 {
            pos += 4;
        } else if (flags & 0x0080) != 0 {
            pos += 8;
        }
        if (flags & 0x0020) == 0 {
            break;
        }
    }
}

fn assemble_sfnt_binary(tables: &BTreeMap<[u8; 4], Vec<u8>>) -> Vec<u8> {
    let num_tables = tables.len() as u16;
    let mut entry_selector = 0u16;
    let mut p2 = 1u16;
    while p2 * 2 <= num_tables {
        p2 *= 2;
        entry_selector += 1;
    }
    let search_range = p2 * 16;
    let range_shift = num_tables * 16 - search_range;

    let header_len = 12 + (num_tables as usize) * 16;
    let mut out = Vec::with_capacity(header_len + 8192);
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    let mut cur_off = header_len;
    let mut head_offset = None;
    for (tag, data) in tables {
        let csum = sfnt_checksum(data);
        if tag == b"head" {
            head_offset = Some(cur_off);
        }
        out.extend_from_slice(tag);
        out.extend_from_slice(&csum.to_be_bytes());
        out.extend_from_slice(&(cur_off as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        cur_off += (data.len() + 3) & !3;
    }

    for data in tables.values() {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }

    if let Some(hoff) = head_offset {
        let total_csum = sfnt_checksum(&out);
        let adj = 0xB1B0_AFBAu32.wrapping_sub(total_csum);
        if hoff + 12 <= out.len() {
            out[hoff + 8..hoff + 12].copy_from_slice(&adj.to_be_bytes());
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttf_engine::FontRegistry;

    #[test]
    fn truetype_subsetter_builds_valid_parseable_sfnt_and_tounicode_cmap() {
        let reg = FontRegistry::load_system_defaults();
        let font = reg.get(0).expect("system TrueType font");
        let mut chars = BTreeSet::new();
        for ch in "Hello World 12345.67 $€%".chars() {
            chars.insert(ch);
        }
        let sub = subset_truetype_for_pdf(font, &chars, 1).expect("subset succeeds");
        assert!(sub.sfnt_bytes.len() < font.raw_bytes().len());
        // Reparse the subset SFNT with our own TrueTypeFont parser to verify checksums & table integrity!
        let reparsed =
            TrueTypeFont::from_bytes(sub.sfnt_bytes.clone(), 0).expect("valid subset SFNT");
        assert_eq!(reparsed.num_glyphs as usize, sub.widths_1000.len());
        let cmap = String::from_utf8(sub.to_unicode_cmap()).expect("utf8 cmap");
        assert!(cmap.contains("beginbfchar"));
        assert!(cmap.contains("endcmap"));
    }

    #[test]
    fn pdf_subset_checksum_and_zlib_helpers_work() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(
            sfnt_checksum(&[0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03]),
            0x0001_0005
        );
        let z = zlib_compress_pdf(b"BT /F1 12 Tf (Hello PDF) Tj ET");
        assert!(z.len() > 6 && z[0] == 0x78);
    }
}
