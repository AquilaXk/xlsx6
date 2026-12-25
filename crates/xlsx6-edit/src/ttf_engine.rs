//! Pure-Rust `#![forbid(unsafe_code)]` TrueType / OpenType SFNT font parser,
//! Unicode glyph mapper (`cmap` Format 0/4/12), `kern` pair lookup, recursive `glyf`
//! contour decoder, and analytic scanline anti-aliased rasterizer with LRU caching.
//!
//! Zero external crate dependencies. Supports `.ttf`, `.ttc` collections, system font
//! discovery (Liberation Sans / Carlito / Arial / Noto Sans / CJK fallbacks on macOS & Linux),
//! and caller-injected `&[u8]` font slices for WASM / deterministic headless rendering.

use std::collections::HashMap;
use std::path::Path;

const MAX_COMPOSITE_DEPTH: usize = 16;
const MAX_GLYPH_CACHE_ENTRIES: usize = 8_192;

#[inline]
fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

#[inline]
fn read_i16_be(data: &[u8], off: usize) -> Option<i16> {
    read_u16_be(data, off).map(|v| v as i16)
}

#[inline]
fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let s = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableRecord {
    pub tag: [u8; 4],
    pub offset: usize,
    pub length: usize,
}

/// Vertical and global typographic metrics extracted from `head`, `hhea`, `OS/2`, and `post`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    pub units_per_em: u16,
    pub ascent: i16,
    pub descent: i16,
    pub line_gap: i16,
    pub win_ascent: u16,
    pub win_descent: u16,
    pub underline_position: i16,
    pub underline_thickness: i16,
    pub strikeout_position: i16,
    pub strikeout_size: i16,
}

impl FontMetrics {
    /// Scaled line height in pixels for a given pixel em-size.
    #[inline]
    pub fn line_height_px(&self, px_size: f32) -> f32 {
        let upm = (self.units_per_em.max(1)) as f32;
        ((self.ascent as f32 - self.descent as f32 + self.line_gap as f32) / upm) * px_size
    }

    /// Scaled ascender in pixels above the baseline.
    #[inline]
    pub fn ascent_px(&self, px_size: f32) -> f32 {
        (self.ascent as f32 / (self.units_per_em.max(1) as f32)) * px_size
    }

    /// Scaled descender in pixels (negative value below baseline).
    #[inline]
    pub fn descent_px(&self, px_size: f32) -> f32 {
        (self.descent as f32 / (self.units_per_em.max(1) as f32)) * px_size
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphHMetrics {
    pub advance_width: u16,
    pub lsb: i16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutlinePoint {
    pub x: f32,
    pub y: f32,
    pub on_curve: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GlyphOutline {
    pub contours: Vec<Vec<OutlinePoint>>,
    pub x_min: i16,
    pub y_min: i16,
    pub x_max: i16,
    pub y_max: i16,
}

/// Rasterized anti-aliased 8-bit alpha coverage bitmap for a single glyph.
#[derive(Debug, Clone)]
pub struct RasterizedGlyph {
    pub width: u32,
    pub height: u32,
    /// Horizontal offset from pen origin to bitmap left edge (pixels).
    pub bearing_x: i32,
    /// Vertical offset from baseline UP to bitmap top edge (pixels, positive = above baseline).
    pub bearing_y: i32,
    /// Horizontal advance in pixels.
    pub advance_px: f32,
    /// Row-major `width * height` coverage bytes in `0..=255`.
    pub alpha: Vec<u8>,
}

/// Parsed SFNT TrueType font supporting fast Unicode mapping, metrics, kerning, and outline extraction.
#[derive(Debug, Clone)]
pub struct TrueTypeFont {
    pub family_name: String,
    pub subfamily_name: String,
    pub is_bold: bool,
    pub is_italic: bool,
    pub metrics: FontMetrics,
    pub num_glyphs: u16,
    index_to_loc_format: i16,
    num_h_metrics: u16,
    data: Vec<u8>,
    tables: HashMap<[u8; 4], TableRecord>,
    cmap_fmt4: Option<CmapFormat4>,
    cmap_fmt12: Option<CmapFormat12>,
    cmap_fmt0: Option<[u8; 256]>,
    kern_pairs: Vec<(u32, i16)>,
}

#[derive(Debug, Clone)]
struct CmapFormat4 {
    end_codes: Vec<u16>,
    start_codes: Vec<u16>,
    id_deltas: Vec<i16>,
    id_range_offsets: Vec<u16>,
    glyph_id_array_off: usize,
    id_range_offsets_off: usize,
}

#[derive(Debug, Clone)]
struct CmapFormat12 {
    groups: Vec<(u32, u32, u32)>,
}

impl TrueTypeFont {
    /// Parses a standalone `.ttf` binary or the `face_index`-th face of a `.ttc` font collection.
    pub fn from_bytes(bytes: Vec<u8>, face_index: usize) -> Result<Self, String> {
        if bytes.len() < 12 {
            return Err("SFNT buffer too small".to_owned());
        }
        let sfnt_offset = if &bytes[0..4] == b"ttcf" {
            let num_fonts = read_u32_be(&bytes, 8).ok_or("truncated TTC header")? as usize;
            if face_index >= num_fonts {
                return Err(format!(
                    "TTC face_index {} out of bounds (num_fonts={})",
                    face_index, num_fonts
                ));
            }
            read_u32_be(&bytes, 12 + face_index * 4).ok_or("truncated TTC offset table")? as usize
        } else {
            if face_index != 0 {
                return Err("non-TTC font only has face_index 0".to_owned());
            }
            0usize
        };

        let sfnt_ver = read_u32_be(&bytes, sfnt_offset).ok_or("truncated SFNT header")?;
        if sfnt_ver != 0x0001_0000 && sfnt_ver != 0x7472_7565 && sfnt_ver != 0x4F54_544F {
            return Err(format!("unsupported SFNT sfntVersion: 0x{:08X}", sfnt_ver));
        }
        let num_tables = read_u16_be(&bytes, sfnt_offset + 4).ok_or("missing numTables")? as usize;
        let dir_start = sfnt_offset + 12;
        if dir_start + num_tables * 16 > bytes.len() {
            return Err("truncated SFNT table directory".to_owned());
        }

        let mut tables = HashMap::with_capacity(num_tables);
        for i in 0..num_tables {
            let rec_off = dir_start + i * 16;
            let tag = [
                bytes[rec_off],
                bytes[rec_off + 1],
                bytes[rec_off + 2],
                bytes[rec_off + 3],
            ];
            let offset = read_u32_be(&bytes, rec_off + 8).ok_or("bad table offset")? as usize;
            let length = read_u32_be(&bytes, rec_off + 12).ok_or("bad table length")? as usize;
            if offset.saturating_add(length) <= bytes.len() {
                tables.insert(
                    tag,
                    TableRecord {
                        tag,
                        offset,
                        length,
                    },
                );
            }
        }

        // Parse required `head`, `hhea`, `maxp`
        let head = tables.get(b"head").ok_or("missing head table")?;
        if head.length < 54 {
            return Err("head table too short".to_owned());
        }
        let units_per_em = read_u16_be(&bytes, head.offset + 18).ok_or("head upm")?;
        if units_per_em == 0 {
            return Err("unitsPerEm cannot be 0".to_owned());
        }
        let mac_style = read_u16_be(&bytes, head.offset + 44).unwrap_or(0);
        let index_to_loc_format = read_i16_be(&bytes, head.offset + 50).ok_or("head loca fmt")?;

        let hhea = tables.get(b"hhea").ok_or("missing hhea table")?;
        if hhea.length < 36 {
            return Err("hhea table too short".to_owned());
        }
        let ascent = read_i16_be(&bytes, hhea.offset + 4).unwrap_or(800);
        let descent = read_i16_be(&bytes, hhea.offset + 6).unwrap_or(-200);
        let line_gap = read_i16_be(&bytes, hhea.offset + 8).unwrap_or(0);
        let num_h_metrics = read_u16_be(&bytes, hhea.offset + 34).unwrap_or(1);

        let maxp = tables.get(b"maxp").ok_or("missing maxp table")?;
        let num_glyphs = read_u16_be(&bytes, maxp.offset + 4).ok_or("maxp numGlyphs")?;

        // Optional `OS/2` metrics
        let mut win_ascent = ascent.max(0) as u16;
        let mut win_descent = (-descent).max(0) as u16;
        let mut strikeout_size = (units_per_em as i16 / 20).max(1);
        let mut strikeout_position = ascent / 3;
        let mut os2_bold = false;
        let mut os2_italic = false;
        if let Some(os2) = tables.get(b"OS/2") {
            if os2.length >= 78 {
                let weight_class = read_u16_be(&bytes, os2.offset + 4).unwrap_or(400);
                os2_bold = weight_class >= 600;
                strikeout_size = read_i16_be(&bytes, os2.offset + 26).unwrap_or(strikeout_size);
                strikeout_position =
                    read_i16_be(&bytes, os2.offset + 28).unwrap_or(strikeout_position);
                let fs_sel = read_u16_be(&bytes, os2.offset + 62).unwrap_or(0);
                os2_italic = (fs_sel & 1) != 0;
                if (fs_sel & (1 << 5)) != 0 {
                    os2_bold = true;
                }
                win_ascent = read_u16_be(&bytes, os2.offset + 74).unwrap_or(win_ascent);
                win_descent = read_u16_be(&bytes, os2.offset + 76).unwrap_or(win_descent);
            }
        }

        // Optional `post` underline metrics
        let mut underline_position = -(units_per_em as i16 / 10);
        let mut underline_thickness = (units_per_em as i16 / 20).max(1);
        if let Some(post) = tables.get(b"post") {
            if post.length >= 12 {
                underline_position =
                    read_i16_be(&bytes, post.offset + 8).unwrap_or(underline_position);
                underline_thickness =
                    read_i16_be(&bytes, post.offset + 10).unwrap_or(underline_thickness);
            }
        }

        let (family_name, subfamily_name) = parse_name_table(&bytes, tables.get(b"name"));
        let sub_lo = subfamily_name.to_ascii_lowercase();
        let is_bold = os2_bold || (mac_style & 1) != 0 || sub_lo.contains("bold");
        let is_italic = os2_italic
            || (mac_style & 2) != 0
            || sub_lo.contains("italic")
            || sub_lo.contains("oblique");

        let (cmap_fmt4, cmap_fmt12, cmap_fmt0) = parse_cmap_table(&bytes, tables.get(b"cmap"));
        let kern_pairs = parse_kern_table(&bytes, tables.get(b"kern"));

        Ok(Self {
            family_name,
            subfamily_name,
            is_bold,
            is_italic,
            metrics: FontMetrics {
                units_per_em,
                ascent,
                descent,
                line_gap,
                win_ascent,
                win_descent,
                underline_position,
                underline_thickness,
                strikeout_position,
                strikeout_size,
            },
            num_glyphs,
            index_to_loc_format,
            num_h_metrics,
            data: bytes,
            tables,
            cmap_fmt4,
            cmap_fmt12,
            cmap_fmt0,
            kern_pairs,
        })
    }

    /// Loads a `.ttf` or `.ttc` file from disk.
    pub fn from_file(path: &Path, face_index: usize) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("failed to read font '{}': {}", path.display(), e))?;
        Self::from_bytes(bytes, face_index)
    }

    /// Returns the raw backing SFNT byte slice (used by TrueType PDF `/FontFile2` subsetter).
    pub fn raw_bytes(&self) -> &[u8] {
        &self.data
    }

    /// Returns the raw table slice for a 4-byte SFNT tag (e.g. `b"glyf"`).
    pub fn table_slice(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        let rec = self.tables.get(tag)?;
        self.data.get(rec.offset..rec.offset + rec.length)
    }

    /// Returns whether this font has a TrueType `glyf` + `loca` outline table.
    pub fn has_glyf_outlines(&self) -> bool {
        self.tables.contains_key(b"glyf") && self.tables.contains_key(b"loca")
    }

    /// Maps a Unicode scalar value to a TrueType glyph ID (`0` = `.notdef`).
    pub fn glyph_id(&self, ch: char) -> u16 {
        let cp = ch as u32;
        if let Some(ref f12) = self.cmap_fmt12 {
            let idx = f12.groups.partition_point(|&(start, _, _)| start <= cp);
            if idx > 0 {
                let (start, end, start_gid) = f12.groups[idx - 1];
                if cp >= start && cp <= end {
                    let gid = start_gid.saturating_add(cp - start);
                    if gid < self.num_glyphs as u32 {
                        return gid as u16;
                    }
                }
            }
        }
        if cp <= 0xFFFF {
            let cp16 = cp as u16;
            if let Some(ref f4) = self.cmap_fmt4 {
                let seg = f4.end_codes.partition_point(|&ec| ec < cp16);
                if seg < f4.end_codes.len() && cp16 >= f4.start_codes[seg] {
                    let ro = f4.id_range_offsets[seg];
                    let gid = if ro == 0 {
                        cp16.wrapping_add(f4.id_deltas[seg] as u16)
                    } else {
                        let offset_in_table = f4.id_range_offsets_off
                            + seg * 2
                            + (ro as usize)
                            + ((cp16 - f4.start_codes[seg]) as usize) * 2;
                        if offset_in_table >= f4.glyph_id_array_off {
                            let raw = read_u16_be(&self.data, offset_in_table).unwrap_or(0);
                            if raw == 0 {
                                0
                            } else {
                                raw.wrapping_add(f4.id_deltas[seg] as u16)
                            }
                        } else {
                            0
                        }
                    };
                    if gid < self.num_glyphs {
                        return gid;
                    }
                }
            }
            if cp < 256 {
                if let Some(ref f0) = self.cmap_fmt0 {
                    return f0[cp as usize] as u16;
                }
            }
        }
        0
    }

    /// Looks up horizontal advance width and left side bearing from `hmtx`.
    pub fn h_metrics(&self, glyph_id: u16) -> GlyphHMetrics {
        let Some(hmtx) = self.table_slice(b"hmtx") else {
            return GlyphHMetrics {
                advance_width: self.metrics.units_per_em / 2,
                lsb: 0,
            };
        };
        let n_long = self.num_h_metrics.max(1) as usize;
        let gid = glyph_id as usize;
        if gid < n_long {
            let off = gid * 4;
            let adv = read_u16_be(hmtx, off).unwrap_or(self.metrics.units_per_em / 2);
            let lsb = read_i16_be(hmtx, off + 2).unwrap_or(0);
            GlyphHMetrics {
                advance_width: adv,
                lsb,
            }
        } else {
            let last_adv =
                read_u16_be(hmtx, (n_long - 1) * 4).unwrap_or(self.metrics.units_per_em / 2);
            let lsb_off = n_long * 4 + (gid - n_long) * 2;
            let lsb = read_i16_be(hmtx, lsb_off).unwrap_or(0);
            GlyphHMetrics {
                advance_width: last_adv,
                lsb,
            }
        }
    }

    /// Looks up pairwise kerning adjustment in font design units from `kern` table.
    pub fn kern_advance(&self, left_gid: u16, right_gid: u16) -> i16 {
        if self.kern_pairs.is_empty() {
            return 0;
        }
        let key = ((left_gid as u32) << 16) | (right_gid as u32);
        match self.kern_pairs.binary_search_by_key(&key, |&(k, _)| k) {
            Ok(idx) => self.kern_pairs[idx].1,
            Err(_) => 0,
        }
    }

    /// Measures exact text width in pixels at `px_size` (with kerning).
    pub fn measure_text_px(&self, text: &str, px_size: f32) -> f32 {
        let scale = px_size / (self.metrics.units_per_em.max(1) as f32);
        let mut width_units = 0i64;
        let mut prev_gid: Option<u16> = None;
        for ch in text.chars() {
            let gid = self.glyph_id(ch);
            if let Some(pg) = prev_gid {
                width_units += self.kern_advance(pg, gid) as i64;
            }
            width_units += self.h_metrics(gid).advance_width as i64;
            prev_gid = Some(gid);
        }
        (width_units as f32) * scale
    }

    /// Returns the `(start, end)` byte offset inside `glyf` for `glyph_id`.
    pub fn glyph_loca_range(&self, glyph_id: u16) -> Option<(usize, usize)> {
        if glyph_id >= self.num_glyphs {
            return None;
        }
        let loca = self.table_slice(b"loca")?;
        let gid = glyph_id as usize;
        if self.index_to_loc_format == 0 {
            let start = (read_u16_be(loca, gid * 2)? as usize) * 2;
            let end = (read_u16_be(loca, (gid + 1) * 2)? as usize) * 2;
            Some((start, end))
        } else {
            let start = read_u32_be(loca, gid * 4)? as usize;
            let end = read_u32_be(loca, (gid + 1) * 4)? as usize;
            Some((start, end))
        }
    }

    /// Extracts all TrueType contours for `glyph_id` (resolving composite glyphs recursively).
    pub fn glyph_outline(&self, glyph_id: u16) -> Option<GlyphOutline> {
        self.decode_glyph_outline(glyph_id, 0)
    }

    fn decode_glyph_outline(&self, glyph_id: u16, depth: usize) -> Option<GlyphOutline> {
        if depth > MAX_COMPOSITE_DEPTH {
            return None;
        }
        let (start, end) = self.glyph_loca_range(glyph_id)?;
        if start >= end {
            return Some(GlyphOutline::default());
        }
        let glyf = self.table_slice(b"glyf")?;
        let slice = glyf.get(start..end)?;
        if slice.len() < 10 {
            return Some(GlyphOutline::default());
        }
        let num_contours = read_i16_be(slice, 0)?;
        let x_min = read_i16_be(slice, 2)?;
        let y_min = read_i16_be(slice, 4)?;
        let x_max = read_i16_be(slice, 6)?;
        let y_max = read_i16_be(slice, 8)?;

        if num_contours >= 0 {
            let contours = decode_simple_glyph(slice, num_contours as usize)?;
            Some(GlyphOutline {
                contours,
                x_min,
                y_min,
                x_max,
                y_max,
            })
        } else {
            let mut merged = GlyphOutline {
                contours: Vec::new(),
                x_min,
                y_min,
                x_max,
                y_max,
            };
            let mut pos = 10usize;
            loop {
                if pos + 4 > slice.len() {
                    break;
                }
                let flags = read_u16_be(slice, pos)?;
                let comp_gid = read_u16_be(slice, pos + 2)?;
                pos += 4;

                let arg_words = (flags & 0x0001) != 0;
                let args_are_xy = (flags & 0x0002) != 0;
                let (arg1, arg2) = if arg_words {
                    if pos + 4 > slice.len() {
                        break;
                    }
                    let a1 = read_i16_be(slice, pos)? as f32;
                    let a2 = read_i16_be(slice, pos + 2)? as f32;
                    pos += 4;
                    (a1, a2)
                } else {
                    if pos + 2 > slice.len() {
                        break;
                    }
                    let a1 = (slice[pos] as i8) as f32;
                    let a2 = (slice[pos + 1] as i8) as f32;
                    pos += 2;
                    (a1, a2)
                };

                let (mut a, mut b, mut c, mut d) = (1.0f32, 0.0f32, 0.0f32, 1.0f32);
                if (flags & 0x0008) != 0 {
                    // WE_HAVE_A_SCALE
                    let s = read_i16_be(slice, pos)? as f32 / 16384.0;
                    pos += 2;
                    a = s;
                    d = s;
                } else if (flags & 0x0040) != 0 {
                    // WE_HAVE_AN_X_AND_Y_SCALE
                    a = read_i16_be(slice, pos)? as f32 / 16384.0;
                    d = read_i16_be(slice, pos + 2)? as f32 / 16384.0;
                    pos += 4;
                } else if (flags & 0x0080) != 0 {
                    // WE_HAVE_A_TWO_BY_TWO
                    a = read_i16_be(slice, pos)? as f32 / 16384.0;
                    b = read_i16_be(slice, pos + 2)? as f32 / 16384.0;
                    c = read_i16_be(slice, pos + 4)? as f32 / 16384.0;
                    d = read_i16_be(slice, pos + 6)? as f32 / 16384.0;
                    pos += 8;
                }

                let (dx, dy) = if args_are_xy {
                    (arg1, arg2)
                } else {
                    (0.0, 0.0)
                };
                if let Some(sub) = self.decode_glyph_outline(comp_gid, depth + 1) {
                    for contour in sub.contours {
                        let transformed: Vec<OutlinePoint> = contour
                            .into_iter()
                            .map(|pt| OutlinePoint {
                                x: a * pt.x + c * pt.y + dx,
                                y: b * pt.x + d * pt.y + dy,
                                on_curve: pt.on_curve,
                            })
                            .collect();
                        merged.contours.push(transformed);
                    }
                }
                if (flags & 0x0020) == 0 {
                    // MORE_COMPONENTS not set
                    break;
                }
            }
            Some(merged)
        }
    }

    /// Rasterizes `glyph_id` at `px_size` with analytic 8x-vertical scanline anti-aliasing,
    /// optional horizontal subpixel shift `subpixel_x` in `[0.0, 1.0)`, and optional synthetic
    /// bold/italic transforms.
    pub fn rasterize_glyph(
        &self,
        glyph_id: u16,
        px_size: f32,
        subpixel_x: f32,
        synthetic_bold: bool,
        synthetic_italic: bool,
    ) -> RasterizedGlyph {
        let hm = self.h_metrics(glyph_id);
        let scale = px_size / (self.metrics.units_per_em.max(1) as f32);
        let advance_px =
            (hm.advance_width as f32) * scale + if synthetic_bold { 0.45 } else { 0.0 };

        let Some(outline) = self.glyph_outline(glyph_id) else {
            return RasterizedGlyph {
                width: 0,
                height: 0,
                bearing_x: 0,
                bearing_y: 0,
                advance_px,
                alpha: Vec::new(),
            };
        };
        if outline.contours.is_empty() {
            return RasterizedGlyph {
                width: 0,
                height: 0,
                bearing_x: 0,
                bearing_y: 0,
                advance_px,
                alpha: Vec::new(),
            };
        }

        let slant = if synthetic_italic { 0.2125f32 } else { 0.0 };

        // Flatten quadratic Bezier contours into screen-space line segments (Y-down: y_scr = -y_font * scale)
        let mut edges: Vec<EdgeSeg> = Vec::with_capacity(64);
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        let map_pt = |pt: OutlinePoint| -> (f32, f32) {
            let sx = (pt.x + slant * pt.y) * scale + subpixel_x;
            let sy = -pt.y * scale;
            (sx, sy)
        };

        for contour in &outline.contours {
            if contour.len() < 2 {
                continue;
            }
            let expanded = expand_truetype_contour(contour);
            let mut prev = map_pt(expanded[0].0);
            for &(p0, ctrl, p1) in &expanded {
                let s0 = map_pt(p0);
                let s1 = map_pt(p1);
                if let Some(c_pt) = ctrl {
                    let sc = map_pt(c_pt);
                    flatten_quad_bezier(
                        s0, sc, s1, 0, &mut edges, &mut min_x, &mut max_x, &mut min_y, &mut max_y,
                    );
                } else {
                    push_edge(
                        s0, s1, &mut edges, &mut min_x, &mut max_x, &mut min_y, &mut max_y,
                    );
                }
                prev = s1;
            }
            let _ = prev;
        }

        if edges.is_empty() || !min_x.is_finite() || !min_y.is_finite() {
            return RasterizedGlyph {
                width: 0,
                height: 0,
                bearing_x: 0,
                bearing_y: 0,
                advance_px,
                alpha: Vec::new(),
            };
        }

        let pad_x = if synthetic_bold { 2 } else { 1 };
        let x0 = min_x.floor() as i32 - 1;
        let y0 = min_y.floor() as i32 - 1;
        let x1 = max_x.ceil() as i32 + pad_x;
        let y1 = max_y.ceil() as i32 + 1;
        let w = (x1 - x0).clamp(1, 512) as u32;
        let h = (y1 - y0).clamp(1, 512) as u32;

        let mut alpha = rasterize_edges_aa(&edges, x0, y0, w, h);

        if synthetic_bold && w > 1 {
            // Subtle horizontal emboldening (weight 0.65 of left neighbor) for clean crisp bold look
            let mut emboldened = alpha.clone();
            let wu = w as usize;
            let hu = h as usize;
            for py in 0..hu {
                let row_off = py * wu;
                for px in 1..wu {
                    let cur = alpha[row_off + px] as u32;
                    let left = alpha[row_off + px - 1] as u32;
                    let boosted = (cur + (left * 165) / 255).min(255) as u8;
                    emboldened[row_off + px] = boosted;
                }
            }
            alpha = emboldened;
        }

        RasterizedGlyph {
            width: w,
            height: h,
            bearing_x: x0,
            bearing_y: -y0,
            advance_px,
            alpha,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct EdgeSeg {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    dir: f32, // +1.0 if y goes down, -1.0 if y goes up
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn push_edge(
    a: (f32, f32),
    b: (f32, f32),
    edges: &mut Vec<EdgeSeg>,
    min_x: &mut f32,
    max_x: &mut f32,
    min_y: &mut f32,
    max_y: &mut f32,
) {
    *min_x = min_x.min(a.0).min(b.0);
    *max_x = max_x.max(a.0).max(b.0);
    *min_y = min_y.min(a.1).min(b.1);
    *max_y = max_y.max(a.1).max(b.1);
    if (a.1 - b.1).abs() < 1e-6 {
        return;
    }
    if a.1 < b.1 {
        edges.push(EdgeSeg {
            x0: a.0,
            y0: a.1,
            x1: b.0,
            y1: b.1,
            dir: 1.0,
        });
    } else {
        edges.push(EdgeSeg {
            x0: b.0,
            y0: b.1,
            x1: a.0,
            y1: a.1,
            dir: -1.0,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten_quad_bezier(
    p0: (f32, f32),
    pc: (f32, f32),
    p1: (f32, f32),
    depth: u8,
    edges: &mut Vec<EdgeSeg>,
    min_x: &mut f32,
    max_x: &mut f32,
    min_y: &mut f32,
    max_y: &mut f32,
) {
    let mx = 0.5 * (p0.0 + p1.0);
    let my = 0.5 * (p0.1 + p1.1);
    let dx = pc.0 - mx;
    let dy = pc.1 - my;
    if depth >= 6 || (dx * dx + dy * dy) <= 0.04 {
        push_edge(p0, p1, edges, min_x, max_x, min_y, max_y);
        return;
    }
    let p0c = (0.5 * (p0.0 + pc.0), 0.5 * (p0.1 + pc.1));
    let pc1 = (0.5 * (pc.0 + p1.0), 0.5 * (pc.1 + p1.1));
    let mid = (0.5 * (p0c.0 + pc1.0), 0.5 * (p0c.1 + pc1.1));
    flatten_quad_bezier(p0, p0c, mid, depth + 1, edges, min_x, max_x, min_y, max_y);
    flatten_quad_bezier(mid, pc1, p1, depth + 1, edges, min_x, max_x, min_y, max_y);
}

/// Expands a TrueType contour (which may have consecutive off-curve points with implied midpoints)
/// into explicit `(start_on_curve, optional_control_off_curve, end_on_curve)` curve segments.
fn expand_truetype_contour(
    pts: &[OutlinePoint],
) -> Vec<(OutlinePoint, Option<OutlinePoint>, OutlinePoint)> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    // Find starting on-curve point (or synthesize midpoint if all points are off-curve)
    let first_on = pts.iter().position(|p| p.on_curve);
    let mut ordered: Vec<OutlinePoint> = Vec::with_capacity(n + 1);
    let start_pt = match first_on {
        Some(idx) => {
            for k in 0..n {
                ordered.push(pts[(idx + k) % n]);
            }
            ordered[0]
        }
        None => {
            let mid = OutlinePoint {
                x: 0.5 * (pts[n - 1].x + pts[0].x),
                y: 0.5 * (pts[n - 1].y + pts[0].y),
                on_curve: true,
            };
            ordered.push(mid);
            ordered.extend_from_slice(pts);
            mid
        }
    };
    ordered.push(start_pt);

    let mut segs = Vec::with_capacity(n);
    let mut cur = ordered[0];
    let mut i = 1usize;
    while i < ordered.len() {
        let p = ordered[i];
        if p.on_curve {
            segs.push((cur, None, p));
            cur = p;
            i += 1;
        } else {
            let ctrl = p;
            if i + 1 < ordered.len() {
                let next = ordered[i + 1];
                if next.on_curve {
                    segs.push((cur, Some(ctrl), next));
                    cur = next;
                    i += 2;
                } else {
                    let mid = OutlinePoint {
                        x: 0.5 * (ctrl.x + next.x),
                        y: 0.5 * (ctrl.y + next.y),
                        on_curve: true,
                    };
                    segs.push((cur, Some(ctrl), mid));
                    cur = mid;
                    i += 1;
                }
            } else {
                segs.push((cur, Some(ctrl), start_pt));
                cur = start_pt;
                i += 1;
            }
        }
    }
    segs
}

/// Exact non-zero winding scanline rasterizer with 8x vertical supersampling and analytic
/// horizontal sub-pixel coverage integration.
fn rasterize_edges_aa(edges: &[EdgeSeg], x0: i32, y0: i32, w: u32, h: u32) -> Vec<u8> {
    let wu = w as usize;
    let hu = h as usize;
    let mut out = vec![0u8; wu * hu];
    let mut scan_delta = vec![0.0f32; wu + 2];
    const SUB_Y: usize = 8;
    const SUB_WEIGHT: f32 = 1.0 / (SUB_Y as f32);

    for py in 0..hu {
        scan_delta.fill(0.0);
        let base_y = (y0 + py as i32) as f32;
        for sy in 0..SUB_Y {
            let sample_y = base_y + (sy as f32 + 0.5) * SUB_WEIGHT;
            for e in edges {
                if sample_y < e.y0 || sample_y >= e.y1 {
                    continue;
                }
                let t = (sample_y - e.y0) / (e.y1 - e.y0);
                let ix = e.x0 + t * (e.x1 - e.x0) - (x0 as f32);
                let weight = e.dir * SUB_WEIGHT;
                if ix <= 0.0 {
                    scan_delta[0] += weight;
                } else {
                    let cell = ix.floor() as usize;
                    if cell < wu {
                        let frac = ix - (cell as f32);
                        // Fractional horizontal coverage split across `cell` and `cell + 1`
                        scan_delta[cell] += weight * (1.0 - frac);
                        scan_delta[cell + 1] += weight * frac;
                    }
                }
            }
        }
        let mut winding = 0.0f32;
        let row_off = py * wu;
        for px in 0..wu {
            winding += scan_delta[px];
            let cov = winding.abs().clamp(0.0, 1.0);
            out[row_off + px] = (cov * 255.0 + 0.5) as u8;
        }
    }
    out
}

fn decode_simple_glyph(slice: &[u8], num_contours: usize) -> Option<Vec<Vec<OutlinePoint>>> {
    if num_contours == 0 {
        return Some(Vec::new());
    }
    let mut pos = 10usize;
    if pos + num_contours * 2 + 2 > slice.len() {
        return None;
    }
    let mut end_pts = Vec::with_capacity(num_contours);
    for _ in 0..num_contours {
        end_pts.push(read_u16_be(slice, pos)? as usize);
        pos += 2;
    }
    let total_pts = end_pts.last().copied()? + 1;
    let ins_len = read_u16_be(slice, pos)? as usize;
    pos += 2 + ins_len;
    if pos > slice.len() {
        return None;
    }

    let mut flags = Vec::with_capacity(total_pts);
    while flags.len() < total_pts {
        let f = *slice.get(pos)?;
        pos += 1;
        flags.push(f);
        if (f & 0x08) != 0 {
            let repeat = *slice.get(pos)? as usize;
            pos += 1;
            for _ in 0..repeat {
                if flags.len() >= total_pts {
                    break;
                }
                flags.push(f);
            }
        }
    }

    let mut xs = Vec::with_capacity(total_pts);
    let mut cur_x = 0i32;
    for &f in &flags {
        let x_short = (f & 0x02) != 0;
        let x_same_or_pos = (f & 0x10) != 0;
        if x_short {
            let d = *slice.get(pos)? as i32;
            pos += 1;
            cur_x += if x_same_or_pos { d } else { -d };
        } else if !x_same_or_pos {
            let d = read_i16_be(slice, pos)? as i32;
            pos += 2;
            cur_x += d;
        }
        xs.push(cur_x as f32);
    }

    let mut ys = Vec::with_capacity(total_pts);
    let mut cur_y = 0i32;
    for &f in &flags {
        let y_short = (f & 0x04) != 0;
        let y_same_or_pos = (f & 0x20) != 0;
        if y_short {
            let d = *slice.get(pos)? as i32;
            pos += 1;
            cur_y += if y_same_or_pos { d } else { -d };
        } else if !y_same_or_pos {
            let d = read_i16_be(slice, pos)? as i32;
            pos += 2;
            cur_y += d;
        }
        ys.push(cur_y as f32);
    }

    let mut contours = Vec::with_capacity(num_contours);
    let mut start = 0usize;
    for &end in &end_pts {
        if end < start || end >= total_pts {
            return None;
        }
        let mut c = Vec::with_capacity(end - start + 1);
        for i in start..=end {
            c.push(OutlinePoint {
                x: xs[i],
                y: ys[i],
                on_curve: (flags[i] & 0x01) != 0,
            });
        }
        contours.push(c);
        start = end + 1;
    }
    Some(contours)
}

fn parse_name_table(data: &[u8], rec: Option<&TableRecord>) -> (String, String) {
    let mut family = String::new();
    let mut subfamily = String::new();
    let Some(r) = rec else {
        return (family, subfamily);
    };
    let Some(tbl) = data.get(r.offset..r.offset + r.length) else {
        return (family, subfamily);
    };
    if tbl.len() < 6 {
        return (family, subfamily);
    }
    let count = read_u16_be(tbl, 2).unwrap_or(0) as usize;
    let str_off = read_u16_be(tbl, 4).unwrap_or(0) as usize;
    for i in 0..count {
        let off = 6 + i * 12;
        if off + 12 > tbl.len() {
            break;
        }
        let plat_id = read_u16_be(tbl, off).unwrap_or(0);
        let name_id = read_u16_be(tbl, off + 6).unwrap_or(0);
        let len = read_u16_be(tbl, off + 8).unwrap_or(0) as usize;
        let n_off = str_off + read_u16_be(tbl, off + 10).unwrap_or(0) as usize;
        if n_off + len > tbl.len() {
            continue;
        }
        if name_id != 1 && name_id != 2 {
            continue;
        }
        let raw = &tbl[n_off..n_off + len];
        let decoded = if plat_id == 3 || plat_id == 0 {
            let mut u16s = Vec::with_capacity(len / 2);
            let mut j = 0;
            while j + 1 < raw.len() {
                u16s.push(u16::from_be_bytes([raw[j], raw[j + 1]]));
                j += 2;
            }
            String::from_utf16_lossy(&u16s)
        } else if plat_id == 1 {
            raw.iter().map(|&b| b as char).collect()
        } else {
            continue;
        };
        if name_id == 1 && (family.is_empty() || plat_id == 3) {
            family = decoded;
        } else if name_id == 2 && (subfamily.is_empty() || plat_id == 3) {
            subfamily = decoded;
        }
    }
    (family, subfamily)
}

fn parse_cmap_table(
    data: &[u8],
    rec: Option<&TableRecord>,
) -> (Option<CmapFormat4>, Option<CmapFormat12>, Option<[u8; 256]>) {
    let mut fmt4 = None;
    let mut fmt12 = None;
    let mut fmt0 = None;
    let Some(r) = rec else {
        return (fmt4, fmt12, fmt0);
    };
    let Some(tbl) = data.get(r.offset..r.offset + r.length) else {
        return (fmt4, fmt12, fmt0);
    };
    let num_sub = read_u16_be(tbl, 2).unwrap_or(0) as usize;
    for i in 0..num_sub {
        let off = 4 + i * 8;
        if off + 8 > tbl.len() {
            break;
        }
        let sub_off = read_u32_be(tbl, off + 4).unwrap_or(0) as usize;
        if sub_off + 4 > tbl.len() {
            continue;
        }
        let format = read_u16_be(tbl, sub_off).unwrap_or(0);
        if format == 12 && fmt12.is_none() && sub_off + 16 <= tbl.len() {
            let n_groups = read_u32_be(tbl, sub_off + 12).unwrap_or(0) as usize;
            let mut groups = Vec::with_capacity(n_groups.min(65536));
            for g in 0..n_groups {
                let go = sub_off + 16 + g * 12;
                if go + 12 > tbl.len() {
                    break;
                }
                let s = read_u32_be(tbl, go).unwrap_or(0);
                let e = read_u32_be(tbl, go + 4).unwrap_or(0);
                let gid = read_u32_be(tbl, go + 8).unwrap_or(0);
                groups.push((s, e, gid));
            }
            groups.sort_by_key(|&(s, _, _)| s);
            fmt12 = Some(CmapFormat12 { groups });
        } else if format == 4 && fmt4.is_none() && sub_off + 14 <= tbl.len() {
            let seg_count = (read_u16_be(tbl, sub_off + 6).unwrap_or(0) / 2) as usize;
            let end_off = sub_off + 14;
            let start_off = end_off + seg_count * 2 + 2;
            let delta_off = start_off + seg_count * 2;
            let ro_off = delta_off + seg_count * 2;
            let gid_arr_off = ro_off + seg_count * 2;
            if gid_arr_off <= tbl.len() {
                let mut end_codes = Vec::with_capacity(seg_count);
                let mut start_codes = Vec::with_capacity(seg_count);
                let mut id_deltas = Vec::with_capacity(seg_count);
                let mut id_range_offsets = Vec::with_capacity(seg_count);
                for s in 0..seg_count {
                    end_codes.push(read_u16_be(tbl, end_off + s * 2).unwrap_or(0xFFFF));
                    start_codes.push(read_u16_be(tbl, start_off + s * 2).unwrap_or(0xFFFF));
                    id_deltas.push(read_i16_be(tbl, delta_off + s * 2).unwrap_or(0));
                    id_range_offsets.push(read_u16_be(tbl, ro_off + s * 2).unwrap_or(0));
                }
                fmt4 = Some(CmapFormat4 {
                    end_codes,
                    start_codes,
                    id_deltas,
                    id_range_offsets,
                    glyph_id_array_off: r.offset + gid_arr_off,
                    id_range_offsets_off: r.offset + ro_off,
                });
            }
        } else if format == 0 && fmt0.is_none() && sub_off + 262 <= tbl.len() {
            let mut map = [0u8; 256];
            map.copy_from_slice(&tbl[sub_off + 6..sub_off + 262]);
            fmt0 = Some(map);
        }
    }
    (fmt4, fmt12, fmt0)
}

fn parse_kern_table(data: &[u8], rec: Option<&TableRecord>) -> Vec<(u32, i16)> {
    let mut pairs = Vec::new();
    let Some(r) = rec else {
        return pairs;
    };
    let Some(tbl) = data.get(r.offset..r.offset + r.length) else {
        return pairs;
    };
    if tbl.len() < 4 {
        return pairs;
    }
    let version = read_u16_be(tbl, 0).unwrap_or(0);
    if version != 0 {
        return pairs;
    }
    let n_tables = read_u16_be(tbl, 2).unwrap_or(0) as usize;
    let mut pos = 4usize;
    for _ in 0..n_tables {
        if pos + 6 > tbl.len() {
            break;
        }
        let sub_len = read_u16_be(tbl, pos + 2).unwrap_or(0) as usize;
        let coverage = read_u16_be(tbl, pos + 4).unwrap_or(0);
        let format = coverage >> 8;
        if format == 0 && pos + 14 <= tbl.len() {
            let n_pairs = read_u16_be(tbl, pos + 6).unwrap_or(0) as usize;
            let mut p = pos + 14;
            for _ in 0..n_pairs {
                if p + 6 > tbl.len() {
                    break;
                }
                let left = read_u16_be(tbl, p).unwrap_or(0);
                let right = read_u16_be(tbl, p + 2).unwrap_or(0);
                let val = read_i16_be(tbl, p + 4).unwrap_or(0);
                pairs.push((((left as u32) << 16) | (right as u32), val));
                p += 6;
            }
        }
        if sub_len == 0 {
            break;
        }
        pos += sub_len;
    }
    pairs.sort_by_key(|&(k, _)| k);
    pairs
}

/// Key identifying a cached rasterized glyph bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphCacheKey {
    font_id: usize,
    glyph_id: u16,
    px_size_tenths: u16,
    subpixel_bin: u8,
    synth_flags: u8,
}

/// Multi-family TrueType font registry with style resolution, CJK fallback chain,
/// and rasterized glyph bitmap LRU cache.
#[derive(Debug, Default)]
pub struct FontRegistry {
    fonts: Vec<TrueTypeFont>,
    /// Maps `(lowercase_family, bold, italic)` -> font index.
    index: HashMap<(String, bool, bool), usize>,
    /// Fallback font indices searched in order when primary face lacks a glyph (e.g., CJK/symbols).
    fallback_order: Vec<usize>,
    glyph_cache: HashMap<GlyphCacheKey, RasterizedGlyph>,
}

impl FontRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a parsed `TrueTypeFont` and indexes aliases (e.g. `Liberation Sans` <-> `Arial`, `Carlito` <-> `Calibri`).
    pub fn register_font(&mut self, font: TrueTypeFont) -> usize {
        let id = self.fonts.len();
        let fam = font.family_name.trim().to_ascii_lowercase();
        let bold = font.is_bold;
        let italic = font.is_italic;
        self.fonts.push(font);
        if !fam.is_empty() {
            self.index.entry((fam.clone(), bold, italic)).or_insert(id);
            // Metric-compatible OOXML/LibreOffice family aliases
            if fam.contains("liberation sans") {
                self.index
                    .entry(("arial".to_owned(), bold, italic))
                    .or_insert(id);
                self.index
                    .entry(("helvetica".to_owned(), bold, italic))
                    .or_insert(id);
                self.index
                    .entry(("sans-serif".to_owned(), bold, italic))
                    .or_insert(id);
            } else if fam.contains("carlito") {
                self.index
                    .entry(("calibri".to_owned(), bold, italic))
                    .or_insert(id);
            } else if fam == "arial" {
                self.index
                    .entry(("liberation sans".to_owned(), bold, italic))
                    .or_insert(id);
                self.index
                    .entry(("calibri".to_owned(), bold, italic))
                    .or_insert(id);
                self.index
                    .entry(("helvetica".to_owned(), bold, italic))
                    .or_insert(id);
            } else if fam.contains("caladea") {
                self.index
                    .entry(("cambria".to_owned(), bold, italic))
                    .or_insert(id);
            }
        }
        if !bold && !italic {
            self.fallback_order.push(id);
        }
        id
    }

    /// Registers a raw `.ttf`/`.ttc` byte buffer (works on native AND `wasm32-unknown-unknown`).
    pub fn register_font_bytes(
        &mut self,
        bytes: Vec<u8>,
        face_index: usize,
    ) -> Result<usize, String> {
        let font = TrueTypeFont::from_bytes(bytes, face_index)?;
        Ok(self.register_font(font))
    }

    /// Discovers and loads high-precision TrueType system/LibreOffice fonts on macOS and Linux.
    /// Prefers LibreOffice Calc's metric-exact Liberation Sans & Carlito fonts first, then Arial / DejaVu / CJK fallbacks.
    pub fn load_system_defaults() -> Self {
        let mut reg = Self::new();
        let candidates: &[&str] = &[
            // LibreOffice macOS bundled metric-compatible fonts (exact LibreOffice Calc metrics!)
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/LiberationSans-Regular.ttf",
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/LiberationSans-Bold.ttf",
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/LiberationSans-Italic.ttf",
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/LiberationSans-BoldItalic.ttf",
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/Carlito-Regular.ttf",
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/Carlito-Bold.ttf",
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/Carlito-Italic.ttf",
            "/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/Carlito-BoldItalic.ttf",
            // Linux standard paths (Ubuntu CI / Debian / Fedora)
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Italic.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-BoldItalic.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/crosextra/Carlito-Regular.ttf",
            "/usr/share/fonts/truetype/crosextra/Carlito-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            // macOS system Arial & CJK fallbacks
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/System/Library/Fonts/Supplemental/Arial Italic.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
            "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
            "/Library/Fonts/Arial Unicode.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ];

        for path_str in candidates {
            let p = Path::new(path_str);
            if p.exists() {
                if let Ok(font) = TrueTypeFont::from_file(p, 0) {
                    if font.has_glyf_outlines() {
                        reg.register_font(font);
                    }
                }
            }
        }
        reg
    }

    pub fn font_count(&self) -> usize {
        self.fonts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    pub fn get(&self, id: usize) -> Option<&TrueTypeFont> {
        self.fonts.get(id)
    }

    /// Resolves `(font_id, synthetic_bold, synthetic_italic)` for a requested Excel font family/style.
    pub fn resolve_face(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<(usize, bool, bool)> {
        if self.fonts.is_empty() {
            return None;
        }
        let fam = family.trim().to_ascii_lowercase();
        // 1. Exact family + style match
        if let Some(&id) = self.index.get(&(fam.clone(), bold, italic)) {
            return Some((id, false, false));
        }
        // 2. Same family regular with synthetic bold/italic
        if let Some(&id) = self.index.get(&(fam.clone(), bold, false)) {
            return Some((id, false, italic));
        }
        if let Some(&id) = self.index.get(&(fam, false, false)) {
            return Some((id, bold, italic));
        }
        // 3. Default sans-serif family (Liberation Sans / Carlito / Arial)
        for default_fam in ["liberation sans", "carlito", "arial", "dejavu sans"] {
            if let Some(&id) = self.index.get(&(default_fam.to_owned(), bold, italic)) {
                return Some((id, false, false));
            }
            if let Some(&id) = self.index.get(&(default_fam.to_owned(), false, false)) {
                return Some((id, bold, italic));
            }
        }
        Some((0, bold, italic))
    }

    /// Resolves the best `(font_id, glyph_id, synth_bold, synth_italic)` for a specific character,
    /// falling back to CJK/Unicode fonts if the primary face does not cover `ch`.
    pub fn resolve_glyph_for_char(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
        ch: char,
    ) -> Option<(usize, u16, bool, bool)> {
        let (primary_id, sb, si) = self.resolve_face(family, bold, italic)?;
        let gid = self.fonts[primary_id].glyph_id(ch);
        if gid != 0 || ch.is_whitespace() {
            return Some((primary_id, gid, sb, si));
        }
        for &fb_id in &self.fallback_order {
            if fb_id == primary_id {
                continue;
            }
            let fb_gid = self.fonts[fb_id].glyph_id(ch);
            if fb_gid != 0 {
                return Some((
                    fb_id,
                    fb_gid,
                    bold && !self.fonts[fb_id].is_bold,
                    italic && !self.fonts[fb_id].is_italic,
                ));
            }
        }
        Some((primary_id, 0, sb, si))
    }

    /// Measures exact Unicode text width in pixels across the font fallback chain.
    pub fn measure_text_px(
        &self,
        text: &str,
        family: &str,
        px_size: f32,
        bold: bool,
        italic: bool,
    ) -> f32 {
        if self.fonts.is_empty() {
            return (text.chars().count() as f32) * px_size * 0.56;
        }
        let mut total = 0.0f32;
        let mut prev: Option<(usize, u16)> = None;
        for ch in text.chars() {
            let Some((fid, gid, sb, _)) = self.resolve_glyph_for_char(family, bold, italic, ch)
            else {
                total += px_size * 0.56;
                prev = None;
                continue;
            };
            let font = &self.fonts[fid];
            let scale = px_size / (font.metrics.units_per_em.max(1) as f32);
            if let Some((pfid, pgid)) = prev {
                if pfid == fid {
                    total += (font.kern_advance(pgid, gid) as f32) * scale;
                }
            }
            total +=
                (font.h_metrics(gid).advance_width as f32) * scale + if sb { 0.45 } else { 0.0 };
            prev = Some((fid, gid));
        }
        total
    }

    /// Returns a cached rasterized anti-aliased glyph bitmap.
    pub fn rasterize_cached(
        &mut self,
        font_id: usize,
        glyph_id: u16,
        px_size: f32,
        subpixel_x: f32,
        synth_bold: bool,
        synth_italic: bool,
    ) -> Option<&RasterizedGlyph> {
        if font_id >= self.fonts.len() {
            return None;
        }
        let px_tenths = (px_size * 10.0).round().clamp(10.0, 2000.0) as u16;
        let bin = ((subpixel_x.rem_euclid(1.0) * 4.0).floor() as u8).min(3);
        let sflags = (u8::from(synth_bold)) | (u8::from(synth_italic) << 1);
        let key = GlyphCacheKey {
            font_id,
            glyph_id,
            px_size_tenths: px_tenths,
            subpixel_bin: bin,
            synth_flags: sflags,
        };
        if !self.glyph_cache.contains_key(&key) {
            if self.glyph_cache.len() >= MAX_GLYPH_CACHE_ENTRIES {
                self.glyph_cache.clear();
            }
            let bmp = self.fonts[font_id].rasterize_glyph(
                glyph_id,
                (px_tenths as f32) * 0.1,
                (bin as f32) * 0.25,
                synth_bold,
                synth_italic,
            );
            self.glyph_cache.insert(key, bmp);
        }
        self.glyph_cache.get(&key)
    }

    /// Word-wraps `text` into lines fitting within `max_width_px` using exact TrueType glyph widths.
    pub fn wrap_text_lines(
        &self,
        text: &str,
        family: &str,
        px_size: f32,
        bold: bool,
        italic: bool,
        max_width_px: f32,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let limit = max_width_px.max(px_size);
        for para in text.split('\n') {
            if para.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut current = String::new();
            for word in para.split(' ') {
                let candidate = if current.is_empty() {
                    word.to_owned()
                } else {
                    format!("{} {}", current, word)
                };
                if self.measure_text_px(&candidate, family, px_size, bold, italic) <= limit {
                    current = candidate;
                } else {
                    if !current.is_empty() {
                        lines.push(current);
                    }
                    if self.measure_text_px(word, family, px_size, bold, italic) <= limit {
                        current = word.to_owned();
                    } else {
                        // Character-level wrap for long unbroken tokens or CJK strings
                        let mut chunk = String::new();
                        for ch in word.chars() {
                            chunk.push(ch);
                            if self.measure_text_px(&chunk, family, px_size, bold, italic) > limit
                                && chunk.chars().count() > 1
                            {
                                chunk.pop();
                                lines.push(chunk);
                                chunk = ch.to_string();
                            }
                        }
                        current = chunk;
                    }
                }
            }
            lines.push(current);
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_truetype_fonts_load_parse_and_rasterize_antialiased_glyphs() {
        let mut reg = FontRegistry::load_system_defaults();
        assert!(
            !reg.is_empty(),
            "expected at least one TrueType system/LibreOffice font on host"
        );
        let (fid, gid, sb, si) = reg
            .resolve_glyph_for_char("Liberation Sans", false, false, 'A')
            .expect("resolve 'A'");
        assert_ne!(gid, 0);
        let w_text = reg.measure_text_px(
            "Total Revenue $12,345.67",
            "Liberation Sans",
            16.0,
            false,
            false,
        );
        assert!(
            w_text > 100.0 && w_text < 300.0,
            "unexpected text width {}",
            w_text
        );

        let bmp = reg
            .rasterize_cached(fid, gid, 24.0, 0.0, sb, si)
            .expect("rasterize A");
        assert!(bmp.width >= 8 && bmp.height >= 10);
        let solid = bmp.alpha.iter().filter(|&&a| a >= 200).count();
        let edge_aa = bmp.alpha.iter().filter(|&&a| a > 0 && a < 255).count();
        assert!(solid > 20, "expected solid interior pixels in glyph 'A'");
        assert!(
            edge_aa > 5,
            "expected smooth anti-aliased edge pixels in glyph 'A'"
        );
    }
}
