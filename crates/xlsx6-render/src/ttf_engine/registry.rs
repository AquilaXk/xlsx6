use super::{RasterizedGlyph, TrueTypeFont, MAX_GLYPH_CACHE_ENTRIES};
use crate::ttf_shaping::{split_bidi_runs, OpenTypeShapingTables};
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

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
    shaping_tables: Vec<OpenTypeShapingTables>,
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
        let shaping = OpenTypeShapingTables::parse_from_font(&font);
        self.fonts.push(font);
        self.shaping_tables.push(shaping);
        if !fam.is_empty() {
            self.index.entry((fam.clone(), bold, italic)).or_insert(id);
            // Metric-compatible OOXML/Liberation family aliases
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
                self.index
                    .entry(("aptos".to_owned(), bold, italic))
                    .or_insert(id);
                self.index
                    .entry(("aptos narrow".to_owned(), bold, italic))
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
            } else if fam.contains("liberation serif") {
                self.index
                    .entry(("times new roman".to_owned(), bold, italic))
                    .or_insert(id);
                self.index
                    .entry(("serif".to_owned(), bold, italic))
                    .or_insert(id);
            } else if fam == "times new roman" {
                self.index
                    .entry(("liberation serif".to_owned(), bold, italic))
                    .or_insert(id);
                self.index
                    .entry(("serif".to_owned(), bold, italic))
                    .or_insert(id);
            } else if fam.contains("liberation sans narrow") {
                self.index
                    .entry(("arial narrow".to_owned(), bold, italic))
                    .or_insert(id);
            } else if fam == "arial narrow" {
                self.index
                    .entry(("liberation sans narrow".to_owned(), bold, italic))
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
    ) -> Result<usize, crate::FontError> {
        let font = TrueTypeFont::from_bytes(bytes, face_index)?;
        Ok(self.register_font(font))
    }

    /// Discovers and loads high-precision TrueType fonts from `XLSX6_FONT_DIR`, bundled OFL
    /// `assets/fonts/`, and OS system directories (Linux, macOS, and Windows `C:\Windows\Fonts`).
    /// On `wasm32`, returns an empty registry (caller injects host fonts via `register_font_bytes`).
    pub fn load_system_defaults() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            Self::new()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut reg = Self::new();

            fn load_from_dir(reg: &mut FontRegistry, dir: &Path, filenames: &[&str]) {
                for fname in filenames {
                    let p = dir.join(fname);
                    if p.exists() {
                        if let Ok(font) = TrueTypeFont::from_file(&p, 0) {
                            if font.has_glyf_outlines() {
                                reg.register_font(font);
                            }
                        }
                    }
                }
            }

            const METRIC_COMPAT_FILES: &[&str] = &[
                "LiberationSans-Regular.ttf",
                "LiberationSans-Bold.ttf",
                "LiberationSans-Italic.ttf",
                "LiberationSans-BoldItalic.ttf",
                "Carlito-Regular.ttf",
                "Carlito-Bold.ttf",
                "Carlito-Italic.ttf",
                "Carlito-BoldItalic.ttf",
                "DejaVuSans.ttf",
                "DejaVuSans-Bold.ttf",
            ];

            // 1. Explicit user/harness font directory override (`XLSX6_FONT_DIR`)
            if let Ok(extra_dir) = std::env::var("XLSX6_FONT_DIR") {
                if !extra_dir.trim().is_empty() {
                    load_from_dir(&mut reg, Path::new(&extra_dir), METRIC_COMPAT_FILES);
                }
            }

            // 2. Bundled OFL Carlito fonts (`assets/fonts/Carlito-*.ttf`) for zero-install
            //    Calibri/Aptos metric parity across Linux, macOS, and Windows.
            if !reg
                .index
                .contains_key(&("carlito".to_owned(), false, false))
            {
                let mut bundled_dirs: Vec<std::path::PathBuf> = vec![
                    std::path::PathBuf::from("assets/fonts"),
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts"),
                ];
                if let Ok(exe) = std::env::current_exe() {
                    let mut cur = exe.parent();
                    for _ in 0..5 {
                        if let Some(dir) = cur {
                            bundled_dirs.push(dir.join("assets/fonts"));
                            cur = dir.parent();
                        } else {
                            break;
                        }
                    }
                }
                for bdir in bundled_dirs {
                    if bdir.is_dir() {
                        load_from_dir(
                            &mut reg,
                            &bdir,
                            &[
                                "Carlito-Regular.ttf",
                                "Carlito-Bold.ttf",
                                "Carlito-Italic.ttf",
                                "Carlito-BoldItalic.ttf",
                            ],
                        );
                        if reg
                            .index
                            .contains_key(&("carlito".to_owned(), false, false))
                        {
                            break;
                        }
                    }
                }
            }

            // 3. System font paths on Linux and macOS
            let candidates: &[&str] = &[
                // Linux standard paths (Ubuntu CI / Debian / Fedora)
                "/usr/share/fonts/truetype/crosextra/Carlito-Regular.ttf",
                "/usr/share/fonts/truetype/crosextra/Carlito-Bold.ttf",
                "/usr/share/fonts/truetype/crosextra/Carlito-Italic.ttf",
                "/usr/share/fonts/truetype/crosextra/Carlito-BoldItalic.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Italic.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-BoldItalic.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSans-Italic.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSans-BoldItalic.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSerif-Bold.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSerif-Italic.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSerif-BoldItalic.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSerif-Regular.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSerif-Bold.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSerif-Italic.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSerif-BoldItalic.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSansNarrow-Regular.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSansNarrow-Bold.ttf",
                "/usr/share/fonts/truetype/crosextra/Caladea-Regular.ttf",
                "/usr/share/fonts/truetype/crosextra/Caladea-Bold.ttf",
                "/usr/share/fonts/truetype/crosextra/Caladea-Italic.ttf",
                "/usr/share/fonts/truetype/crosextra/Caladea-BoldItalic.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                // macOS system Arial, Serif, Sans & CJK fallbacks
                "/System/Library/Fonts/Supplemental/Arial.ttf",
                "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
                "/System/Library/Fonts/Supplemental/Arial Italic.ttf",
                "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
                "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
                "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
                "/System/Library/Fonts/Supplemental/Times New Roman Italic.ttf",
                "/System/Library/Fonts/Supplemental/Times New Roman Bold Italic.ttf",
                "/System/Library/Fonts/Supplemental/Verdana.ttf",
                "/System/Library/Fonts/Supplemental/Verdana Bold.ttf",
                "/System/Library/Fonts/Supplemental/Verdana Italic.ttf",
                "/System/Library/Fonts/Supplemental/Verdana Bold Italic.ttf",
                "/System/Library/Fonts/Supplemental/Tahoma.ttf",
                "/System/Library/Fonts/Supplemental/Tahoma Bold.ttf",
                "/System/Library/Fonts/Supplemental/Georgia.ttf",
                "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
                "/System/Library/Fonts/Supplemental/Georgia Italic.ttf",
                "/System/Library/Fonts/Supplemental/Georgia Bold Italic.ttf",
                "/System/Library/Fonts/Supplemental/Courier New.ttf",
                "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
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

            // 4. Windows system fonts (`%WINDIR%\Fonts` / `C:\Windows\Fonts`)
            let win_fonts_dir = std::env::var("WINDIR")
                .map(|w| Path::new(&w).join("Fonts"))
                .unwrap_or_else(|_| std::path::PathBuf::from(r"C:\Windows\Fonts"));
            if win_fonts_dir.is_dir() {
                load_from_dir(
                    &mut reg,
                    &win_fonts_dir,
                    &[
                        "calibri.ttf",
                        "calibrib.ttf",
                        "calibrii.ttf",
                        "calibriz.ttf",
                        "arial.ttf",
                        "arialbd.ttf",
                        "ariali.ttf",
                        "arialbi.ttf",
                        "segoeui.ttf",
                        "segoeuib.ttf",
                        "segoeuii.ttf",
                        "segoeuiz.ttf",
                        "tahoma.ttf",
                        "tahomabd.ttf",
                    ],
                );
            }

            reg
        }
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

    /// Resolves `(font_id, synthetic_bold, synthetic_italic)` for a requested spreadsheet font family/style.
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

    /// Returns parsed OpenType GSUB/GPOS shaping tables for font index `font_id`.
    pub fn shaping_tables(&self, font_id: usize) -> Option<&OpenTypeShapingTables> {
        self.shaping_tables.get(font_id)
    }

    /// Shapes `text` into visual glyph runs using UAX #9 BiDi run splitting, fallback font
    /// resolution, and OpenType GSUB ligature/single substitutions.
    pub fn shape_text_runs(
        &self,
        text: &str,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Vec<Option<(usize, u16, bool, bool)>> {
        let mut out: Vec<Option<(usize, u16, bool, bool)>> = Vec::with_capacity(text.len());
        let runs = split_bidi_runs(text);
        for run in runs {
            // `split_bidi_runs` already returns each RTL run in visual left-to-right order.
            let visual_chars: Vec<char> = run.text.chars().collect();
            let mut run_fid: Option<(usize, bool, bool)> = None;
            let mut run_gids: Vec<u16> = Vec::new();
            let flush = |fid_meta: &mut Option<(usize, bool, bool)>,
                         gids: &mut Vec<u16>,
                         dst: &mut Vec<Option<(usize, u16, bool, bool)>>,
                         shaping: &[OpenTypeShapingTables]| {
                if let Some((fid, sb, si)) = fid_meta.take() {
                    if !gids.is_empty() {
                        let sub = shaping
                            .get(fid)
                            .map(|ot| ot.substitute_glyphs(gids))
                            .unwrap_or_else(|| std::mem::take(gids));
                        for g in sub {
                            dst.push(Some((fid, g, sb, si)));
                        }
                        gids.clear();
                    }
                }
            };
            for ch in visual_chars {
                match self.resolve_glyph_for_char(family, bold, italic, ch) {
                    Some((fid, gid, sb, si)) => {
                        if run_fid != Some((fid, sb, si)) {
                            flush(&mut run_fid, &mut run_gids, &mut out, &self.shaping_tables);
                            run_fid = Some((fid, sb, si));
                        }
                        run_gids.push(gid);
                    }
                    None => {
                        flush(&mut run_fid, &mut run_gids, &mut out, &self.shaping_tables);
                        out.push(None);
                    }
                }
            }
            flush(&mut run_fid, &mut run_gids, &mut out, &self.shaping_tables);
        }
        out
    }

    /// Computes combined TrueType `kern` + OpenType `GPOS` PairPos kerning advance in font units.
    #[inline]
    pub fn pair_kern_units(&self, font_id: usize, left_gid: u16, right_gid: u16) -> i16 {
        let legacy = self
            .fonts
            .get(font_id)
            .map(|f| f.kern_advance(left_gid, right_gid))
            .unwrap_or(0);
        if legacy != 0 {
            return legacy;
        }
        self.shaping_tables
            .get(font_id)
            .map(|ot| ot.pair_kern(left_gid, right_gid))
            .unwrap_or(0)
    }

    /// Measures exact Unicode text width in pixels across the font fallback chain with GSUB/GPOS shaping.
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
        let shaped = self.shape_text_runs(text, family, bold, italic);
        let mut total = 0.0f32;
        let mut prev: Option<(usize, u16)> = None;
        for item in shaped {
            let Some((fid, gid, sb, _)) = item else {
                total += px_size * 0.56;
                prev = None;
                continue;
            };
            let font = &self.fonts[fid];
            let scale = px_size / (font.metrics.units_per_em.max(1) as f32);
            if let Some((pfid, pgid)) = prev {
                if pfid == fid {
                    total += (self.pair_kern_units(fid, pgid, gid) as f32) * scale;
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
            "expected at least one TrueType system font on host"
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
