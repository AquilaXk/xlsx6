use super::{RasterizedGlyph, TrueTypeFont, MAX_GLYPH_CACHE_ENTRIES, MAX_TTC_FACES};
use crate::ttf_shaping::{split_bidi_runs, OpenTypeShapingTables};
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::sync::Arc;

/// Returns `true` if `ch` has East Asian Wide (`W`) or Fullwidth (`F`) width per UAX #11
/// (CJK ideographs, Hangul syllables/jamo, Kana, fullwidth forms, and CJK punctuation).
#[inline]
pub fn is_east_asian_wide(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1100..=0x115F
            | 0x2329..=0x232A
            | 0x2E80..=0x303E
            | 0x3040..=0x3247
            | 0x3250..=0x4DBF
            | 0x4E00..=0xA4CF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6B
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

/// Returns the fallback horizontal advance width in em units for `ch` when no loaded font covers it.
///
/// East Asian Wide/Fullwidth characters (Hangul, Han, Kana, fullwidth punctuation) return `1.0` em,
/// halfwidth CJK forms return `0.5` em, and Latin/other characters use the standard `0.56` em metric.
#[inline]
pub fn fallback_char_width_em(ch: char) -> f32 {
    if is_east_asian_wide(ch) {
        return 1.0;
    }
    let cp = ch as u32;
    if (0xFF61..=0xFFDC).contains(&cp) || (0xFFE8..=0xFFEE).contains(&cp) {
        return 0.5;
    }
    0.56
}

fn read_ttc_face_count(bytes: &[u8]) -> usize {
    if bytes.len() >= 12 && &bytes[0..4] == b"ttcf" {
        let n = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        n.clamp(1, MAX_TTC_FACES)
    } else {
        1
    }
}

/// Immutable, thread-safe (`Send + Sync`) font database suitable for sharing across worker threads
/// and host render pipelines with zero disk probing when constructed in isolated mode.
#[derive(Debug, Clone)]
pub struct SharedFontDb {
    inner: Arc<SharedFontDbInner>,
}

#[derive(Debug, Default)]
struct SharedFontDbInner {
    fonts: Vec<Arc<TrueTypeFont>>,
    shaping_tables: Vec<Arc<OpenTypeShapingTables>>,
    index: HashMap<(String, bool, bool), usize>,
    fallback_order: Vec<usize>,
    isolated: bool,
}

impl Default for SharedFontDb {
    fn default() -> Self {
        Self::isolated()
    }
}

impl SharedFontDb {
    /// Creates an empty isolated font database that performs zero filesystem or environment probing.
    pub fn isolated() -> Self {
        Self {
            inner: Arc::new(SharedFontDbInner {
                isolated: true,
                ..SharedFontDbInner::default()
            }),
        }
    }

    /// Starts an isolated [`SharedFontDbBuilder`] for injecting host-supplied font bytes and aliases
    /// with zero filesystem probing.
    pub fn builder() -> SharedFontDbBuilder {
        SharedFontDbBuilder::new()
    }

    /// Loads system default fonts once into a shared, immutable `Send + Sync` font database.
    pub fn from_system_defaults() -> Self {
        let reg = FontRegistry::load_system_defaults();
        Self {
            inner: Arc::new(SharedFontDbInner {
                fonts: reg.fonts,
                shaping_tables: reg.shaping_tables,
                index: reg.index,
                fallback_order: reg.fallback_order,
                isolated: false,
            }),
        }
    }

    /// Returns `true` if this database was constructed in isolated mode (no system disk probing).
    pub fn is_isolated(&self) -> bool {
        self.inner.isolated
    }

    /// Returns the number of loaded font faces.
    pub fn font_count(&self) -> usize {
        self.inner.fonts.len()
    }

    /// Returns `true` if no font faces are registered.
    pub fn is_empty(&self) -> bool {
        self.inner.fonts.is_empty()
    }

    /// Creates a lightweight [`FontRegistry`] sharing the parsed SFNT faces via `Arc` with a fresh
    /// per-render glyph bitmap cache.
    pub fn to_registry(&self) -> FontRegistry {
        FontRegistry::from_shared(self)
    }
}

/// Builder for constructing an isolated [`SharedFontDb`] from host-supplied TrueType/TTC byte buffers.
#[derive(Debug, Default)]
pub struct SharedFontDbBuilder {
    registry: FontRegistry,
}

impl SharedFontDbBuilder {
    /// Creates a new isolated builder that performs zero disk probing.
    pub fn new() -> Self {
        Self {
            registry: FontRegistry::isolated(),
        }
    }

    /// Registers a parsed [`TrueTypeFont`] and returns its font index.
    pub fn add_font(&mut self, font: TrueTypeFont) -> usize {
        self.registry.register_font(font)
    }

    /// Parses and registers a single face from a `.ttf` or `.ttc` byte buffer.
    pub fn add_font_bytes(
        &mut self,
        bytes: Vec<u8>,
        face_index: usize,
    ) -> Result<usize, crate::FontError> {
        self.registry.register_font_bytes(bytes, face_index)
    }

    /// Parses and registers all faces from a `.ttf` or `.ttc` collection buffer.
    pub fn add_font_collection_bytes(
        &mut self,
        bytes: &[u8],
    ) -> Result<Vec<usize>, crate::FontError> {
        self.registry.register_font_collection_bytes(bytes)
    }

    /// Maps `alias_family` to resolve to the styles already registered under `target_family`.
    pub fn add_family_alias(&mut self, alias_family: &str, target_family: &str) -> bool {
        self.registry
            .register_family_alias(alias_family, target_family)
    }

    /// Finalizes the isolated [`SharedFontDb`].
    pub fn build(self) -> SharedFontDb {
        SharedFontDb {
            inner: Arc::new(SharedFontDbInner {
                fonts: self.registry.fonts,
                shaping_tables: self.registry.shaping_tables,
                index: self.registry.index,
                fallback_order: self.registry.fallback_order,
                isolated: true,
            }),
        }
    }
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
    fonts: Vec<Arc<TrueTypeFont>>,
    shaping_tables: Vec<Arc<OpenTypeShapingTables>>,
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

    /// Creates an empty isolated font registry with zero filesystem or environment probing.
    pub fn isolated() -> Self {
        Self::default()
    }

    /// Creates a lightweight `FontRegistry` sharing parsed font faces from a [`SharedFontDb`]
    /// without copying SFNT byte buffers.
    pub fn from_shared(db: &SharedFontDb) -> Self {
        Self {
            fonts: db.inner.fonts.clone(),
            shaping_tables: db.inner.shaping_tables.clone(),
            index: db.inner.index.clone(),
            fallback_order: db.inner.fallback_order.clone(),
            glyph_cache: HashMap::new(),
        }
    }

    /// Registers a parsed `TrueTypeFont` and indexes aliases (e.g. `Liberation Sans` <-> `Arial`, `Carlito` <-> `Calibri`, and CJK families).
    pub fn register_font(&mut self, font: TrueTypeFont) -> usize {
        let id = self.fonts.len();
        let fam = font.family_name.trim().to_ascii_lowercase();
        let bold = font.is_bold;
        let italic = font.is_italic;
        let shaping = Arc::new(OpenTypeShapingTables::parse_from_font(&font));
        self.fonts.push(Arc::new(font));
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

            // CJK / Hangul metric-compatible family aliases (exact family matches take priority via or_insert)
            let is_korean_cjk = fam.contains("noto sans kr")
                || fam.contains("noto sans cjk kr")
                || fam.contains("malgun gothic")
                || fam.contains("맑은 고딕")
                || fam.contains("applegothic")
                || fam.contains("apple sd gothic")
                || fam.contains("nanum")
                || fam.contains("나눔")
                || fam.contains("gulim")
                || fam.contains("굴림")
                || fam.contains("dotum")
                || fam.contains("돋움")
                || fam.contains("batang")
                || fam.contains("바탕")
                || fam.contains("gungsuh")
                || fam.contains("궁서")
                || fam.contains("pretendard");
            let is_general_cjk = is_korean_cjk
                || fam.contains("noto sans cjk")
                || fam.contains("noto sans sc")
                || fam.contains("noto sans tc")
                || fam.contains("noto sans jp")
                || fam.contains("simsun")
                || fam.contains("宋体")
                || fam.contains("simhei")
                || fam.contains("黑体")
                || fam.contains("yahei")
                || fam.contains("微软雅黑")
                || fam.contains("mingliu")
                || fam.contains("yu gothic")
                || fam.contains("meiryo")
                || fam.contains("ms gothic")
                || fam.contains("ms pgothic")
                || fam.contains("ms mincho")
                || fam.contains("hiragino");
            if is_korean_cjk {
                for alias in [
                    "malgun gothic",
                    "맑은 고딕",
                    "gulim",
                    "굴림",
                    "dotum",
                    "돋움",
                    "batang",
                    "바탕",
                    "gungsuh",
                    "궁서",
                    "nanumgothic",
                    "나눔고딕",
                    "noto sans kr",
                    "applegothic",
                ] {
                    self.index
                        .entry((alias.to_owned(), bold, italic))
                        .or_insert(id);
                }
            }
            if is_general_cjk {
                for alias in [
                    "simsun",
                    "宋体",
                    "nsimsun",
                    "新宋体",
                    "simhei",
                    "黑体",
                    "microsoft yahei",
                    "微软雅黑",
                    "mingliu",
                    "yu gothic",
                    "meiryo",
                    "ms gothic",
                    "ms pgothic",
                ] {
                    self.index
                        .entry((alias.to_owned(), bold, italic))
                        .or_insert(id);
                }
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

    /// Registers all faces contained in a `.ttf` or `.ttc` collection buffer.
    pub fn register_font_collection_bytes(
        &mut self,
        bytes: &[u8],
    ) -> Result<Vec<usize>, crate::FontError> {
        let count = read_ttc_face_count(bytes);
        let mut ids = Vec::with_capacity(count);
        for face_idx in 0..count {
            let font = TrueTypeFont::from_bytes(bytes.to_vec(), face_idx)?;
            ids.push(self.register_font(font));
        }
        Ok(ids)
    }

    /// Registers an explicit family alias mapping `alias_family` to every `(bold, italic)` variant
    /// currently registered for `target_family`. Returns `true` if at least one variant was mapped.
    pub fn register_family_alias(&mut self, alias_family: &str, target_family: &str) -> bool {
        let alias = alias_family.trim().to_ascii_lowercase();
        let target = target_family.trim().to_ascii_lowercase();
        if alias.is_empty() || target.is_empty() {
            return false;
        }
        let matches: Vec<(bool, bool, usize)> = self
            .index
            .iter()
            .filter_map(|((fam, b, i), &id)| {
                if fam == &target {
                    Some((*b, *i, id))
                } else {
                    None
                }
            })
            .collect();
        if matches.is_empty() {
            return false;
        }
        for (b, i, id) in matches {
            self.index.insert((alias.clone(), b, i), id);
        }
        true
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
        self.fonts.get(id).map(Arc::as_ref)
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
        self.shaping_tables.get(font_id).map(Arc::as_ref)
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
                         shaping: &[Arc<OpenTypeShapingTables>]| {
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

    /// Measures exact Unicode text width in pixels across the font fallback chain with GSUB/GPOS shaping
    /// and UAX #11 East Asian Wide CJK fallback metrics when no loaded font covers a CJK character.
    pub fn measure_text_px(
        &self,
        text: &str,
        family: &str,
        px_size: f32,
        bold: bool,
        italic: bool,
    ) -> f32 {
        if self.fonts.is_empty() {
            let bold_extra = if bold { 0.45 } else { 0.0 };
            return text
                .chars()
                .map(|ch| fallback_char_width_em(ch) * px_size + bold_extra)
                .sum();
        }
        // Check if any character resolves to `.notdef` (gid == 0) for an East Asian wide glyph;
        // if none do (fast common path for Latin and covered CJK fonts), use the full GSUB/GPOS run path.
        let has_uncovered_wide = text.chars().any(|ch| {
            is_east_asian_wide(ch)
                && self
                    .resolve_glyph_for_char(family, bold, italic, ch)
                    .map(|(_, gid, _, _)| gid == 0)
                    .unwrap_or(true)
        });
        if !has_uncovered_wide {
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
                total += (font.h_metrics(gid).advance_width as f32) * scale
                    + if sb { 0.45 } else { 0.0 };
                prev = Some((fid, gid));
            }
            return total;
        }

        let mut total = 0.0f32;
        let mut prev: Option<(usize, u16)> = None;
        for run in split_bidi_runs(text) {
            for ch in run.text.chars() {
                match self.resolve_glyph_for_char(family, bold, italic, ch) {
                    Some((_, 0, sb, _)) if is_east_asian_wide(ch) => {
                        total += px_size + if sb { 0.45 } else { 0.0 };
                        prev = None;
                    }
                    Some((fid, gid, sb, _)) => {
                        let font = &self.fonts[fid];
                        let scale = px_size / (font.metrics.units_per_em.max(1) as f32);
                        if let Some((pfid, pgid)) = prev {
                            if pfid == fid {
                                total += (self.pair_kern_units(fid, pgid, gid) as f32) * scale;
                            }
                        }
                        total += (font.h_metrics(gid).advance_width as f32) * scale
                            + if sb { 0.45 } else { 0.0 };
                        prev = Some((fid, gid));
                    }
                    None => {
                        total += fallback_char_width_em(ch) * px_size;
                        prev = None;
                    }
                }
            }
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

    #[test]
    fn shared_font_db_is_send_sync_isolated_and_measures_cjk_widths() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SharedFontDb>();

        // Isolated DB does zero disk probing and starts empty
        let empty_db = SharedFontDb::isolated();
        assert!(empty_db.is_isolated());
        assert!(empty_db.is_empty());
        let empty_reg = empty_db.to_registry();
        assert!(empty_reg.is_empty());

        // CJK wide characters measure ~1.0 em while ASCII narrow characters measure less
        let w_cjk =
            empty_reg.measure_text_px("한글テスト漢字", "Malgun Gothic", 16.0, false, false);
        assert!(
            (w_cjk - 112.0).abs() < 0.01,
            "expected 7 wide CJK chars at 16px = 112px, got {w_cjk}"
        );
        let w_latin = empty_reg.measure_text_px("aaaaaaa", "Arial", 16.0, false, false);
        assert!(
            (w_latin - 7.0 * 16.0 * 0.56).abs() < 0.01,
            "Latin fallback should remain 0.56 em per char, got {w_latin}"
        );
        assert!(
            w_latin < w_cjk * 0.65,
            "Latin should be narrower than CJK wide"
        );

        // Host font byte injection into SharedFontDbBuilder with explicit alias
        let carlito_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/Carlito-Regular.ttf");
        if carlito_path.is_file() {
            let bytes = std::fs::read(&carlito_path).expect("read Carlito");
            let mut builder = SharedFontDb::builder();
            builder.add_font_bytes(bytes, 0).expect("inject Carlito");
            assert!(builder.add_family_alias("HostCustomSans", "Carlito"));
            let shared = builder.build();
            assert!(shared.is_isolated());
            assert_eq!(shared.font_count(), 1);

            let reg = FontRegistry::from_shared(&shared);
            let (fid, sb, si) = reg
                .resolve_face("HostCustomSans", false, false)
                .expect("alias resolves");
            assert_eq!((fid, sb, si), (0, false, false));

            // Even with a Latin-only font injected, uncovered CJK uses 1.0em width instead of .notdef width
            let w_hangul = reg.measure_text_px("가나다", "Carlito", 20.0, false, false);
            assert!(
                (w_hangul - 60.0).abs() < 0.01,
                "expected 3 uncovered Hangul glyphs at 20px = 60px, got {w_hangul}"
            );
        }

        // Adversarial malformed TTC header (> MAX_TTC_FACES) rejected Fail-Closed
        let mut bad_ttc = b"ttcf\x00\x01\x00\x00".to_vec();
        bad_ttc.extend_from_slice(&9999u32.to_be_bytes());
        assert!(TrueTypeFont::from_bytes(bad_ttc, 0).is_err());
    }
}
