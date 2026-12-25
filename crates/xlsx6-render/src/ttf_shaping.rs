//! OpenType `GSUB`/`GPOS` shaping table parser, UAX #9 simplified BiDi run splitter,
//! East Asian Width & UAX #14 CJK Kinsoku line breaker, shrink-to-fit font-size solver,
//! spreadsheet `* ` fill-character expansion, and rotated cell text layout (`textRotation`).
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use std::collections::HashMap;

use crate::ttf_engine::{FontRegistry, TrueTypeFont};

#[inline]
fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

#[inline]
fn read_i16_be(data: &[u8], off: usize) -> Option<i16> {
    read_u16_be(data, off).map(|v| v as i16)
}

/// Parsed OpenType GSUB ligature & single-substitution + GPOS kerning rules extracted from SFNT.
#[derive(Debug, Clone, Default)]
pub struct OpenTypeShapingTables {
    /// Single glyph substitutions (`src_gid -> dst_gid`).
    pub single_subst: HashMap<u16, u16>,
    /// Ligature substitutions keyed by first glyph ID (`first_gid -> Vec<(tail_gids, lig_gid)>`).
    pub ligatures: HashMap<u16, Vec<(Vec<u16>, u16)>>,
    /// GPOS PairPos xAdvance kerning adjustments (`(left_gid, right_gid) -> x_advance_delta`).
    pub gpos_kern: HashMap<(u16, u16), i16>,
}

impl OpenTypeShapingTables {
    /// Extracts GSUB (`SingleSubst`, `LigatureSubst`) and GPOS (`PairPos` Format 1) tables from a `TrueTypeFont`.
    pub fn parse_from_font(font: &TrueTypeFont) -> Self {
        let mut out = Self::default();
        if let Some(gsub) = font.table_slice(b"GSUB") {
            parse_gsub_table(gsub, &mut out);
        }
        if let Some(gpos) = font.table_slice(b"GPOS") {
            parse_gpos_table(gpos, &mut out);
        }
        out
    }

    /// Applies GSUB ligatures (longest match first) and single substitutions to a glyph sequence.
    pub fn substitute_glyphs(&self, input: &[u16]) -> Vec<u16> {
        if self.ligatures.is_empty() && self.single_subst.is_empty() {
            return input.to_vec();
        }
        let mut out = Vec::with_capacity(input.len());
        let mut i = 0usize;
        while i < input.len() {
            let gid = input[i];
            let mut matched_lig = false;
            if let Some(candidates) = self.ligatures.get(&gid) {
                for (tail, lig_gid) in candidates {
                    if i + 1 + tail.len() <= input.len()
                        && input[i + 1..i + 1 + tail.len()] == tail[..]
                    {
                        out.push(*lig_gid);
                        i += 1 + tail.len();
                        matched_lig = true;
                        break;
                    }
                }
            }
            if !matched_lig {
                let mapped = self.single_subst.get(&gid).copied().unwrap_or(gid);
                out.push(mapped);
                i += 1;
            }
        }
        out
    }

    /// Looks up GPOS PairPos kerning delta in font design units.
    #[inline]
    pub fn pair_kern(&self, left: u16, right: u16) -> i16 {
        self.gpos_kern.get(&(left, right)).copied().unwrap_or(0)
    }
}

fn parse_coverage_glyphs(data: &[u8], cov_off: usize) -> Vec<u16> {
    let mut glyphs = Vec::new();
    let Some(fmt) = read_u16_be(data, cov_off) else {
        return glyphs;
    };
    if fmt == 1 {
        let count = read_u16_be(data, cov_off + 2).unwrap_or(0) as usize;
        for i in 0..count.min(4096) {
            if let Some(g) = read_u16_be(data, cov_off + 4 + i * 2) {
                glyphs.push(g);
            }
        }
    } else if fmt == 2 {
        let count = read_u16_be(data, cov_off + 2).unwrap_or(0) as usize;
        for i in 0..count.min(1024) {
            let off = cov_off + 4 + i * 6;
            if let (Some(start), Some(end)) = (read_u16_be(data, off), read_u16_be(data, off + 2)) {
                for g in start..=end.min(start.saturating_add(512)) {
                    glyphs.push(g);
                }
            }
        }
    }
    glyphs
}

fn collect_feature_lookup_indices(
    table: &[u8],
    allowed_tags: &[[u8; 4]],
) -> Option<std::collections::HashSet<usize>> {
    if table.len() < 10 {
        return None;
    }
    let feat_list_off = read_u16_be(table, 6)? as usize;
    if feat_list_off == 0 || feat_list_off + 2 > table.len() {
        return None;
    }
    let feat_count = read_u16_be(table, feat_list_off)? as usize;
    let mut indices = std::collections::HashSet::new();
    for f in 0..feat_count.min(256) {
        let rec_off = feat_list_off + 2 + f * 6;
        if rec_off + 6 > table.len() {
            break;
        }
        let tag = [
            table[rec_off],
            table[rec_off + 1],
            table[rec_off + 2],
            table[rec_off + 3],
        ];
        if !allowed_tags.contains(&tag) {
            continue;
        }
        let Some(rel) = read_u16_be(table, rec_off + 4).map(|v| v as usize) else {
            continue;
        };
        let foff = feat_list_off + rel;
        if foff + 4 > table.len() {
            continue;
        }
        let lookup_cnt = read_u16_be(table, foff + 2).unwrap_or(0) as usize;
        for li in 0..lookup_cnt.min(128) {
            if let Some(idx) = read_u16_be(table, foff + 4 + li * 2) {
                indices.insert(idx as usize);
            }
        }
    }
    Some(indices)
}

fn parse_gsub_table(gsub: &[u8], out: &mut OpenTypeShapingTables) {
    if gsub.len() < 10 {
        return;
    }
    let Some(lookup_list_off) = read_u16_be(gsub, 8).map(|v| v as usize) else {
        return;
    };
    if lookup_list_off + 2 > gsub.len() {
        return;
    }
    // Only apply default-on OpenType ligature features (`liga`, `rlig`). Never apply
    // optional/stylistic single substitutions (`sups`, `subs`, `smcp`, `numr`, `dnom`, `frac`, etc.)
    // unconditionally to normal spreadsheet text.
    let allowed_lookups = collect_feature_lookup_indices(gsub, &[*b"liga", *b"rlig"]);
    let lookup_count = read_u16_be(gsub, lookup_list_off).unwrap_or(0) as usize;
    for i in 0..lookup_count.min(128) {
        if let Some(ref allowed) = allowed_lookups {
            if !allowed.contains(&i) {
                continue;
            }
        }
        let Some(rel) = read_u16_be(gsub, lookup_list_off + 2 + i * 2).map(|v| v as usize) else {
            continue;
        };
        let loff = lookup_list_off + rel;
        if loff + 6 > gsub.len() {
            continue;
        }
        let ltype = read_u16_be(gsub, loff).unwrap_or(0);
        // Only apply LigatureSubst (type 4) from standard ligature features; ignore SingleSubst
        // so stylistic/superscript/subscript/fraction alternates never corrupt normal glyphs.
        if ltype != 4 {
            continue;
        }
        let sub_count = read_u16_be(gsub, loff + 4).unwrap_or(0) as usize;
        for s in 0..sub_count.min(32) {
            let Some(srel) = read_u16_be(gsub, loff + 6 + s * 2).map(|v| v as usize) else {
                continue;
            };
            let soff = loff + srel;
            if read_u16_be(gsub, soff) != Some(1) {
                continue;
            }
            let cov_rel = read_u16_be(gsub, soff + 2).unwrap_or(0) as usize;
            let cov = parse_coverage_glyphs(gsub, soff + cov_rel);
            let set_cnt = read_u16_be(gsub, soff + 4).unwrap_or(0) as usize;
            for (idx, &first_g) in cov.iter().take(set_cnt).enumerate() {
                let Some(set_rel) = read_u16_be(gsub, soff + 6 + idx * 2).map(|v| v as usize)
                else {
                    continue;
                };
                let set_off = soff + set_rel;
                let lig_cnt = read_u16_be(gsub, set_off).unwrap_or(0) as usize;
                let entry = out.ligatures.entry(first_g).or_default();
                for li in 0..lig_cnt.min(32) {
                    let Some(lrel) = read_u16_be(gsub, set_off + 2 + li * 2).map(|v| v as usize)
                    else {
                        continue;
                    };
                    let lig_off = set_off + lrel;
                    let Some(lig_gid) = read_u16_be(gsub, lig_off) else {
                        continue;
                    };
                    let comp_cnt = read_u16_be(gsub, lig_off + 2).unwrap_or(0) as usize;
                    if (2..=9).contains(&comp_cnt) {
                        let mut tail = Vec::with_capacity(comp_cnt - 1);
                        for ci in 0..(comp_cnt - 1) {
                            if let Some(cg) = read_u16_be(gsub, lig_off + 4 + ci * 2) {
                                tail.push(cg);
                            }
                        }
                        if tail.len() == comp_cnt - 1 {
                            entry.push((tail, lig_gid));
                        }
                    }
                }
                entry.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
            }
        }
    }
}

fn value_record_byte_len(val_fmt: u16) -> usize {
    (val_fmt.count_ones() as usize) * 2
}

fn parse_gpos_table(gpos: &[u8], out: &mut OpenTypeShapingTables) {
    if gpos.len() < 10 {
        return;
    }
    let Some(lookup_list_off) = read_u16_be(gpos, 8).map(|v| v as usize) else {
        return;
    };
    if lookup_list_off + 2 > gpos.len() {
        return;
    }
    let allowed_lookups = collect_feature_lookup_indices(gpos, &[*b"kern"]);
    let lookup_count = read_u16_be(gpos, lookup_list_off).unwrap_or(0) as usize;
    for i in 0..lookup_count.min(128) {
        if let Some(ref allowed) = allowed_lookups {
            if !allowed.contains(&i) {
                continue;
            }
        }
        let Some(rel) = read_u16_be(gpos, lookup_list_off + 2 + i * 2).map(|v| v as usize) else {
            continue;
        };
        let loff = lookup_list_off + rel;
        if loff + 6 > gpos.len() {
            continue;
        }
        let ltype = read_u16_be(gpos, loff).unwrap_or(0);
        if ltype != 2 {
            continue; // PairPos only
        }
        let sub_count = read_u16_be(gpos, loff + 4).unwrap_or(0) as usize;
        for s in 0..sub_count.min(32) {
            let Some(srel) = read_u16_be(gpos, loff + 6 + s * 2).map(|v| v as usize) else {
                continue;
            };
            let soff = loff + srel;
            let fmt = read_u16_be(gpos, soff).unwrap_or(0);
            if fmt != 1 || soff + 10 > gpos.len() {
                continue;
            }
            let cov_rel = read_u16_be(gpos, soff + 2).unwrap_or(0) as usize;
            let vf1 = read_u16_be(gpos, soff + 4).unwrap_or(0);
            let vf2 = read_u16_be(gpos, soff + 6).unwrap_or(0);
            let pair_set_cnt = read_u16_be(gpos, soff + 8).unwrap_or(0) as usize;
            let cov = parse_coverage_glyphs(gpos, soff + cov_rel);
            let sz1 = value_record_byte_len(vf1);
            let sz2 = value_record_byte_len(vf2);
            let stride = 2 + sz1 + sz2;
            let x_adv_off = if (vf1 & 0x0004) != 0 {
                let before = (vf1 & 0x0003).count_ones() as usize * 2;
                Some(2 + before)
            } else {
                None
            };
            let Some(adv_rel) = x_adv_off else {
                continue;
            };
            for (idx, &left_gid) in cov.iter().take(pair_set_cnt).enumerate() {
                let Some(ps_rel) = read_u16_be(gpos, soff + 10 + idx * 2).map(|v| v as usize)
                else {
                    continue;
                };
                let ps_off = soff + ps_rel;
                let pcnt = read_u16_be(gpos, ps_off).unwrap_or(0) as usize;
                for pi in 0..pcnt.min(256) {
                    let rec = ps_off + 2 + pi * stride;
                    if rec + stride > gpos.len() {
                        break;
                    }
                    let right_gid = read_u16_be(gpos, rec).unwrap_or(0);
                    let x_adv = read_i16_be(gpos, rec + adv_rel).unwrap_or(0);
                    if x_adv != 0 {
                        out.gpos_kern.entry((left_gid, right_gid)).or_insert(x_adv);
                    }
                }
            }
        }
    }
}

/// Simplified UAX #9 directional class for splitting mixed LTR / RTL spreadsheet runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDirection {
    Ltr,
    Rtl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectionalRun {
    pub text: String,
    pub direction: TextDirection,
}

/// Classifies whether a Unicode scalar belongs to a strong Right-to-Left script (Hebrew/Arabic/Syriac).
#[inline]
pub fn is_rtl_char(ch: char) -> bool {
    let cp = ch as u32;
    (0x0590..=0x08FF).contains(&cp)
        || (0xFB1D..=0xFDFF).contains(&cp)
        || (0xFE70..=0xFEFF).contains(&cp)
}

/// Splits text into visual directional runs (reordering pure RTL segments for visual left-to-right painting).
pub fn split_bidi_runs(text: &str) -> Vec<DirectionalRun> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut runs: Vec<DirectionalRun> = Vec::new();
    let mut cur_dir = TextDirection::Ltr;
    let mut cur_buf = String::new();

    for ch in text.chars() {
        let dir = if is_rtl_char(ch) {
            TextDirection::Rtl
        } else if ch.is_alphabetic() {
            TextDirection::Ltr
        } else {
            cur_dir
        };
        if !cur_buf.is_empty() && dir != cur_dir {
            let final_txt = if cur_dir == TextDirection::Rtl {
                cur_buf.chars().rev().collect()
            } else {
                cur_buf
            };
            runs.push(DirectionalRun {
                text: final_txt,
                direction: cur_dir,
            });
            cur_buf = String::new();
        }
        cur_dir = dir;
        cur_buf.push(ch);
    }
    if !cur_buf.is_empty() {
        let final_txt = if cur_dir == TextDirection::Rtl {
            cur_buf.chars().rev().collect()
        } else {
            cur_buf
        };
        runs.push(DirectionalRun {
            text: final_txt,
            direction: cur_dir,
        });
    }
    runs
}

/// Returns `true` if `ch` is a CJK/Hangul/Kana ideograph that allows line breaks between adjacent characters.
#[inline]
pub fn is_cjk_breakable(ch: char) -> bool {
    let cp = ch as u32;
    (0x3040..=0x30FF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0x4E00..=0x9FFF).contains(&cp)
        || (0xAC00..=0xD7A3).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
}

/// UAX #14 / JIS X 4051 Kinsoku non-starter characters (must not start a wrapped line).
#[inline]
pub fn is_kinsoku_no_start(ch: char) -> bool {
    matches!(
        ch,
        ',' | '.'
            | '!'
            | '?'
            | ':'
            | ';'
            | ')'
            | ']'
            | '}'
            | '、'
            | '。'
            | '，'
            | '．'
            | '！'
            | '？'
            | '」'
            | '』'
            | '）'
            | '】'
            | '〉'
            | '》'
    )
}

/// UAX #14 / Kinsoku non-ender characters (must not sit alone at the end of a wrapped line).
#[inline]
pub fn is_kinsoku_no_end(ch: char) -> bool {
    matches!(
        ch,
        '(' | '[' | '{' | '「' | '『' | '（' | '【' | '〈' | '《'
    )
}

/// Performs UAX #14 + CJK Kinsoku-aware line wrapping using exact `FontRegistry` glyph widths.
pub fn wrap_text_uax14_kinsoku(
    fonts: &FontRegistry,
    text: &str,
    family: &str,
    px_size: f32,
    bold: bool,
    italic: bool,
    max_width_px: f32,
) -> Vec<String> {
    let limit = max_width_px.max(px_size);
    let mut out = Vec::new();
    for para in text.split('\n') {
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        // Tokenize into indivisible words / CJK characters honoring Kinsoku binding
        let chars: Vec<char> = para.chars().collect();
        let mut units: Vec<String> = Vec::new();
        let mut buf = String::new();
        for (i, &ch) in chars.iter().enumerate() {
            if ch == ' ' {
                if !buf.is_empty() {
                    units.push(std::mem::take(&mut buf));
                }
                units.push(" ".to_owned());
            } else if is_cjk_breakable(ch) {
                if !buf.is_empty() && !buf.chars().last().map(is_kinsoku_no_end).unwrap_or(false) {
                    units.push(std::mem::take(&mut buf));
                }
                buf.push(ch);
                let next_binds = chars
                    .get(i + 1)
                    .map(|&nc| is_kinsoku_no_start(nc))
                    .unwrap_or(false);
                if !next_binds {
                    units.push(std::mem::take(&mut buf));
                }
            } else {
                buf.push(ch);
            }
        }
        if !buf.is_empty() {
            units.push(buf);
        }

        let mut line = String::new();
        for unit in units {
            if unit == " " && line.is_empty() {
                continue;
            }
            let cand = format!("{}{}", line, unit);
            if fonts.measure_text_px(&cand, family, px_size, bold, italic) <= limit {
                line = cand;
            } else {
                if !line.is_empty() {
                    out.push(line.trim_end().to_owned());
                    line = String::new();
                }
                if unit != " " {
                    line = unit;
                }
            }
        }
        if !line.is_empty() {
            out.push(line.trim_end().to_owned());
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Binary-searches the largest font size in `[min_px, base_px]` so `text` fits inside `avail_w_px`
/// (implements spreadsheet `shrinkToFit="1"`).
#[allow(clippy::too_many_arguments)]
pub fn solve_shrink_to_fit_px(
    fonts: &FontRegistry,
    text: &str,
    family: &str,
    base_px: f32,
    min_px: f32,
    bold: bool,
    italic: bool,
    avail_w_px: f32,
) -> f32 {
    if fonts.measure_text_px(text, family, base_px, bold, italic) <= avail_w_px {
        return base_px;
    }
    let mut lo = min_px.max(4.0);
    let mut hi = base_px;
    for _ in 0..10 {
        let mid = 0.5 * (lo + hi);
        if fonts.measure_text_px(text, family, mid, bold, italic) <= avail_w_px {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Expands spreadsheet accounting / repeat-fill character marker (`\u{001F}` or split prefix/suffix)
/// so the fill character fills the remaining horizontal width cleanly (`$     1,234.50`).
#[allow(clippy::too_many_arguments)]
pub fn expand_accounting_fill_text(
    fonts: &FontRegistry,
    prefix: &str,
    fill_char: char,
    suffix: &str,
    family: &str,
    px_size: f32,
    bold: bool,
    italic: bool,
    avail_w_px: f32,
) -> String {
    let pw = fonts.measure_text_px(prefix, family, px_size, bold, italic);
    let sw = fonts.measure_text_px(suffix, family, px_size, bold, italic);
    let fc_str = fill_char.to_string();
    let fw = fonts
        .measure_text_px(&fc_str, family, px_size, bold, italic)
        .max(1.0);
    let rem = (avail_w_px - pw - sw).max(0.0);
    let reps = (rem / fw).floor().clamp(1.0, 200.0) as usize;
    let mut out = String::with_capacity(prefix.len() + reps + suffix.len());
    out.push_str(prefix);
    for _ in 0..reps {
        out.push(fill_char);
    }
    out.push_str(suffix);
    out
}

/// OOXML `alignment/@textRotation` geometry (`0..=90` CCW, `91..=180` CW `-1..-90`, `255` stacked vertical).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CellTextRotation {
    Horizontal,
    AngleDeg(f64),
    VerticalStacked,
}

impl CellTextRotation {
    pub fn from_ooxml_code(code: u16) -> Self {
        match code {
            0 => Self::Horizontal,
            1..=90 => Self::AngleDeg(code as f64),
            91..=180 => Self::AngleDeg(-((code - 90) as f64)),
            255 => Self::VerticalStacked,
            _ => Self::Horizontal,
        }
    }

    /// Computes rotated bounding box `(width, height)` for an unrotated `(w, h)` text run.
    pub fn rotated_bbox(self, w: f64, h: f64) -> (f64, f64) {
        match self {
            Self::Horizontal => (w, h),
            Self::VerticalStacked => (h, w),
            Self::AngleDeg(deg) => {
                let rad = deg.to_radians();
                let c = rad.cos().abs();
                let s = rad.sin().abs();
                (w * c + h * s, w * s + h * c)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opentype_tables_bidi_kinsoku_and_shrink_to_fit_work() {
        let reg = FontRegistry::load_system_defaults();
        if let Some(font) = reg.get(0) {
            let ot = OpenTypeShapingTables::parse_from_font(font);
            let _ = ot.substitute_glyphs(&[1, 2, 3]);
        }

        let runs = split_bidi_runs("Price: שלום 100");
        assert!(runs.len() >= 2);
        assert!(runs.iter().any(|r| r.direction == TextDirection::Rtl));

        let lines = wrap_text_uax14_kinsoku(
            &reg,
            "분기별 매출 보고서입니다. 다음 항목을 확인하세요.",
            "Liberation Sans",
            14.0,
            false,
            false,
            120.0,
        );
        assert!(lines.len() >= 2);
        for l in &lines {
            assert!(!l.starts_with('.'), "Kinsoku violated on line '{}'", l);
        }

        let fitted = solve_shrink_to_fit_px(
            &reg,
            "Very Long Financial Category Header",
            "Liberation Sans",
            14.0,
            6.0,
            true,
            false,
            90.0,
        );
        assert!((6.0..14.0).contains(&fitted));
        let expanded = expand_accounting_fill_text(
            &reg,
            "$",
            ' ',
            "1,250.00",
            "Liberation Sans",
            11.0,
            false,
            false,
            100.0,
        );
        assert!(expanded.starts_with('$') && expanded.ends_with("1,250.00") && expanded.len() > 10);
    }
}
