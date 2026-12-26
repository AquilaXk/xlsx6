use crate::cf::{DxfId, DxfSpec};
use crate::coord::StyleId;
use std::collections::HashMap;

/// Standard Office 2013-2026 default theme 12-color palette (lt1, dk1, lt2, dk2, accent1..accent6, hlink, folHlink).
pub const DEFAULT_OFFICE_THEME_ARGB: [u32; 12] = [
    0xFFFF_FFFF,
    0xFF00_0000,
    0xFFE7_E6E6,
    0xFF44_546A,
    0xFF44_72C4,
    0xFFED_7D31,
    0xFFA5_A5A5,
    0xFFFF_C000,
    0xFF5B_9BD5,
    0xFF70_AD47,
    0xFF05_63C1,
    0xFF95_4F72,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePalette {
    pub name: String,
    pub colors_argb: [u32; 12],
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self {
            name: "Office Theme".to_owned(),
            colors_argb: DEFAULT_OFFICE_THEME_ARGB,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorSpec {
    #[default]
    Auto,
    Argb(u32),
    /// `tint_bp` stores ECMA-376 tint scaled by `10_000` (`-10_000..=10_000` for `-1.0..=1.0`).
    Theme {
        index: u8,
        tint_bp: i16,
    },
    Indexed(u8),
}

impl ColorSpec {
    pub fn from_hex(hex: &str) -> Option<Self> {
        let s = hex.trim().trim_start_matches('#');
        match s.len() {
            6 => {
                let rgb = u32::from_str_radix(s, 16).ok()?;
                Some(ColorSpec::Argb(0xFF00_0000 | rgb))
            }
            8 => {
                let argb = u32::from_str_radix(s, 16).ok()?;
                Some(ColorSpec::Argb(argb))
            }
            _ => None,
        }
    }

    pub fn to_argb_hex(self, theme: &ThemePalette) -> Option<String> {
        self.resolve_argb(theme).map(|v| format!("{:08X}", v))
    }

    /// Resolves `ColorSpec` to concrete 32-bit `0xAARRGGBB` using ECMA-376 Part 1 §18.8.19 HLS tinting.
    pub fn resolve_argb(self, theme: &ThemePalette) -> Option<u32> {
        match self {
            ColorSpec::Auto => None,
            ColorSpec::Argb(v) => Some(v),
            ColorSpec::Indexed(idx) => Some(indexed_color_argb(idx)),
            ColorSpec::Theme { index, tint_bp } => {
                // ECMA-376 swaps 0<->1 and 2<->3 in spreadsheet theme references (lt1/dk1, lt2/dk2).
                let mapped = match index {
                    0 => 0,
                    1 => 1,
                    2 => 2,
                    3 => 3,
                    i if (i as usize) < theme.colors_argb.len() => i as usize,
                    _ => return Some(0xFF00_0000),
                };
                let base = theme.colors_argb[mapped];
                if tint_bp == 0 {
                    return Some(base);
                }
                let tint = (tint_bp as f64) / 10_000.0;
                Some(apply_ooxml_tint(base, tint))
            }
        }
    }
}

fn apply_ooxml_tint(argb: u32, tint: f64) -> u32 {
    let a = (argb >> 24) & 0xFF;
    let r = ((argb >> 16) & 0xFF) as f64 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f64 / 255.0;
    let b = (argb & 0xFF) as f64 / 255.0;

    let (h, mut l, s) = rgb_to_hls(r, g, b);
    if tint < 0.0 {
        l *= 1.0 + tint;
    } else {
        l = l * (1.0 - tint) + tint;
    }
    l = l.clamp(0.0, 1.0);
    let (nr, ng, nb) = hls_to_rgb(h, l, s);
    let ri = (nr * 255.0).round().clamp(0.0, 255.0) as u32;
    let gi = (ng * 255.0).round().clamp(0.0, 255.0) as u32;
    let bi = (nb * 255.0).round().clamp(0.0, 255.0) as u32;
    (a << 24) | (ri << 16) | (gi << 8) | bi
}

fn rgb_to_hls(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-12 {
        return (0.0, l, 0.0);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-12 {
        (g - b) / d + (if g < b { 6.0 } else { 0.0 })
    } else if (max - g).abs() < 1e-12 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, l, s)
}

fn hls_to_rgb(h: f64, l: f64, s: f64) -> (f64, f64, f64) {
    if s.abs() < 1e-12 {
        return (l, l, l);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    (
        hue_to_rgb(p, q, h + 1.0 / 3.0),
        hue_to_rgb(p, q, h),
        hue_to_rgb(p, q, h - 1.0 / 3.0),
    )
}

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

fn indexed_color_argb(idx: u8) -> u32 {
    crate::formatter::colors::indexed_palette_argb(idx)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontSpec {
    pub name: String,
    /// Size in half-points (`22` = `11.0 pt`) for exact integer equality and hashing.
    pub size_half_pt: u16,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: ColorSpec,
}

impl Default for FontSpec {
    fn default() -> Self {
        Self {
            name: "Liberation Sans".to_owned(),
            size_half_pt: 22,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            color: ColorSpec::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FillSpec {
    #[default]
    None,
    Gray125,
    Solid(ColorSpec),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BorderKind {
    None,
    Thin,
    Medium,
    Thick,
    Double,
    Dashed,
    Dotted,
}

impl BorderKind {
    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            BorderKind::None => "none",
            BorderKind::Thin => "thin",
            BorderKind::Medium => "medium",
            BorderKind::Thick => "thick",
            BorderKind::Double => "double",
            BorderKind::Dashed => "dashed",
            BorderKind::Dotted => "dotted",
        }
    }

    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "thin" | "hair" => BorderKind::Thin,
            "medium" => BorderKind::Medium,
            "thick" => BorderKind::Thick,
            "double" => BorderKind::Double,
            "dashed" | "dashDot" | "dashDotDot" | "mediumDashed" | "mediumDashDot"
            | "mediumDashDotDot" | "slantDashDot" => BorderKind::Dashed,
            "dotted" => BorderKind::Dotted,
            _ => BorderKind::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BorderEdge {
    pub kind: Option<BorderKind>,
    pub color: ColorSpec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BorderSpec {
    pub left: BorderEdge,
    pub right: BorderEdge,
    pub top: BorderEdge,
    pub bottom: BorderEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HAlign {
    General = 0,
    Left = 1,
    Center = 2,
    Right = 3,
    Fill = 4,
    Justify = 5,
}

impl HAlign {
    pub fn as_ooxml_str(self) -> Option<&'static str> {
        match self {
            HAlign::General => None,
            HAlign::Left => Some("left"),
            HAlign::Center => Some("center"),
            HAlign::Right => Some("right"),
            HAlign::Fill => Some("fill"),
            HAlign::Justify => Some("justify"),
        }
    }

    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "left" => HAlign::Left,
            "center" => HAlign::Center,
            "right" => HAlign::Right,
            "fill" => HAlign::Fill,
            "justify" => HAlign::Justify,
            _ => HAlign::General,
        }
    }

    pub const fn from_bits(bits: u64) -> Self {
        match bits & 0x7 {
            1 => HAlign::Left,
            2 => HAlign::Center,
            3 => HAlign::Right,
            4 => HAlign::Fill,
            5 => HAlign::Justify,
            _ => HAlign::General,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VAlign {
    Bottom = 0,
    Center = 1,
    Top = 2,
}

impl VAlign {
    pub fn as_ooxml_str(self) -> Option<&'static str> {
        match self {
            VAlign::Bottom => None,
            VAlign::Center => Some("center"),
            VAlign::Top => Some("top"),
        }
    }

    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "center" => VAlign::Center,
            "top" => VAlign::Top,
            _ => VAlign::Bottom,
        }
    }

    pub const fn from_bits(bits: u64) -> Self {
        match bits & 0x3 {
            1 => VAlign::Center,
            2 => VAlign::Top,
            _ => VAlign::Bottom,
        }
    }
}

/// Bit-packed 64-bit `<xf>` descriptor enabling O(1) flyweight deduplication of cell formats.
/// Layout: `[63..48: num_fmt_id (16b)] [47..36: font_id (12b)] [35..24: fill_id (12b)] [23..12: border_id (12b)]`
/// `[11..9: h_align (3b)] [8..7: v_align (2b)] [6: wrap (1b)] [5..2: indent (4b)] [1: has_align (1b)] [0: locked (1b)]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PackedXf(pub u64);

impl PackedXf {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub const fn pack(
        num_fmt_id: u16,
        font_id: u16,
        fill_id: u16,
        border_id: u16,
        h_align: HAlign,
        v_align: VAlign,
        wrap_text: bool,
        indent: u8,
        has_align: bool,
    ) -> Self {
        let v = ((num_fmt_id as u64) << 48)
            | (((font_id as u64) & 0xFFF) << 36)
            | (((fill_id as u64) & 0xFFF) << 24)
            | (((border_id as u64) & 0xFFF) << 12)
            | (((h_align as u64) & 0x7) << 9)
            | (((v_align as u64) & 0x3) << 7)
            | (if wrap_text { 1u64 << 6 } else { 0 })
            | (((indent & 0xF) as u64) << 2)
            | (if has_align { 1u64 << 1 } else { 0 })
            | 1u64;
        Self(v)
    }

    #[inline]
    pub const fn num_fmt_id(self) -> u16 {
        ((self.0 >> 48) & 0xFFFF) as u16
    }

    #[inline]
    pub const fn font_id(self) -> u16 {
        ((self.0 >> 36) & 0xFFF) as u16
    }

    #[inline]
    pub const fn fill_id(self) -> u16 {
        ((self.0 >> 24) & 0xFFF) as u16
    }

    #[inline]
    pub const fn border_id(self) -> u16 {
        ((self.0 >> 12) & 0xFFF) as u16
    }

    #[inline]
    pub const fn h_align(self) -> HAlign {
        HAlign::from_bits(self.0 >> 9)
    }

    #[inline]
    pub const fn v_align(self) -> VAlign {
        VAlign::from_bits(self.0 >> 7)
    }

    #[inline]
    pub const fn wrap_text(self) -> bool {
        ((self.0 >> 6) & 1) != 0
    }

    #[inline]
    pub const fn indent(self) -> u8 {
        ((self.0 >> 2) & 0xF) as u8
    }

    #[inline]
    pub const fn has_align(self) -> bool {
        ((self.0 >> 1) & 1) != 0
    }
}

/// DX-friendly fluent cell style descriptor compiled into deduplicated OOXML flyweight tables on demand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    pub font: FontSpec,
    pub fill: FillSpec,
    pub border: BorderSpec,
    pub num_fmt: Option<String>,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub wrap_text: bool,
    pub indent: u8,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: FontSpec::default(),
            fill: FillSpec::None,
            border: BorderSpec::default(),
            num_fmt: None,
            h_align: HAlign::General,
            v_align: VAlign::Bottom,
            wrap_text: false,
            indent: 0,
        }
    }
}

impl Style {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn font(mut self, name: impl Into<String>, size_pt: f64) -> Self {
        self.font.name = name.into();
        self.font.size_half_pt = (size_pt * 2.0).round().max(2.0) as u16;
        self
    }

    pub fn font_size(mut self, size_pt: f64) -> Self {
        self.font.size_half_pt = (size_pt * 2.0).round().max(2.0) as u16;
        self
    }

    pub fn bold(mut self) -> Self {
        self.font.bold = true;
        self
    }

    pub fn italic(mut self) -> Self {
        self.font.italic = true;
        self
    }

    pub fn underline(mut self) -> Self {
        self.font.underline = true;
        self
    }

    pub fn color(mut self, hex: &str) -> Self {
        if let Some(c) = ColorSpec::from_hex(hex) {
            self.font.color = c;
        }
        self
    }

    pub fn fill(mut self, hex: &str) -> Self {
        if let Some(c) = ColorSpec::from_hex(hex) {
            self.fill = FillSpec::Solid(c);
        }
        self
    }

    pub fn num_fmt(mut self, code: impl Into<String>) -> Self {
        self.num_fmt = Some(code.into());
        self
    }

    pub fn align_h(mut self, h: HAlign) -> Self {
        self.h_align = h;
        self
    }

    pub fn align_v(mut self, v: VAlign) -> Self {
        self.v_align = v;
        self
    }

    pub fn align_center(mut self) -> Self {
        self.h_align = HAlign::Center;
        self.v_align = VAlign::Center;
        self
    }

    pub fn wrap(mut self) -> Self {
        self.wrap_text = true;
        self
    }

    pub fn border_all(mut self, kind: BorderKind, hex: &str) -> Self {
        let color = ColorSpec::from_hex(hex).unwrap_or(ColorSpec::Auto);
        let edge = BorderEdge {
            kind: Some(kind),
            color,
        };
        self.border = BorderSpec {
            left: edge,
            right: edge,
            top: edge,
            bottom: edge,
        };
        self
    }

    pub fn border_top_bottom(
        mut self,
        top_kind: BorderKind,
        top_hex: &str,
        bottom_kind: BorderKind,
        bottom_hex: &str,
    ) -> Self {
        self.border.top = BorderEdge {
            kind: Some(top_kind),
            color: ColorSpec::from_hex(top_hex).unwrap_or(ColorSpec::Auto),
        };
        self.border.bottom = BorderEdge {
            kind: Some(bottom_kind),
            color: ColorSpec::from_hex(bottom_hex).unwrap_or(ColorSpec::Auto),
        };
        self
    }
}

/// Flyweight style interner conforming to ECMA-376 required seed records (`fill[0]=none`, `fill[1]=gray125`).
#[derive(Debug, Clone)]
pub struct StyleRegistry {
    pub theme: ThemePalette,
    pub custom_indexed_colors: Vec<u32>,
    custom_num_fmts: Vec<(u16, String)>,
    num_fmt_lookup: HashMap<String, u16>,
    fonts: Vec<FontSpec>,
    font_lookup: HashMap<FontSpec, u16>,
    fills: Vec<FillSpec>,
    fill_lookup: HashMap<FillSpec, u16>,
    borders: Vec<BorderSpec>,
    border_lookup: HashMap<BorderSpec, u16>,
    xfs: Vec<PackedXf>,
    xf_lookup: HashMap<PackedXf, StyleId>,
    dxfs: Vec<DxfSpec>,
    custom_table_styles: HashMap<String, Vec<crate::table_styles_catalog::TableStyleElementSpec>>,
}

impl Default for StyleRegistry {
    fn default() -> Self {
        Self::with_default_font("Liberation Sans", 11.0)
    }
}

impl StyleRegistry {
    pub fn with_default_font(font_name: &str, size_pt: f64) -> Self {
        let mut reg = Self {
            theme: ThemePalette::default(),
            custom_indexed_colors: Vec::new(),
            custom_num_fmts: Vec::new(),
            num_fmt_lookup: HashMap::new(),
            fonts: Vec::new(),
            font_lookup: HashMap::new(),
            fills: Vec::new(),
            fill_lookup: HashMap::new(),
            borders: Vec::new(),
            border_lookup: HashMap::new(),
            xfs: Vec::new(),
            xf_lookup: HashMap::new(),
            dxfs: Vec::new(),
            custom_table_styles: HashMap::new(),
        };
        let f0 = FontSpec {
            name: font_name.to_owned(),
            size_half_pt: (size_pt * 2.0).round() as u16,
            ..FontSpec::default()
        };
        reg.intern_font(f0);
        reg.intern_fill(FillSpec::None);
        reg.intern_fill(FillSpec::Gray125);
        reg.intern_border(BorderSpec::default());
        let xf0 = PackedXf::pack(0, 0, 0, 0, HAlign::General, VAlign::Bottom, false, 0, false);
        reg.intern_xf(xf0);
        reg
    }

    pub fn empty_for_import() -> Self {
        Self {
            theme: ThemePalette::default(),
            custom_indexed_colors: Vec::new(),
            custom_num_fmts: Vec::new(),
            num_fmt_lookup: HashMap::new(),
            fonts: Vec::new(),
            font_lookup: HashMap::new(),
            fills: Vec::new(),
            fill_lookup: HashMap::new(),
            borders: Vec::new(),
            border_lookup: HashMap::new(),
            xfs: Vec::new(),
            xf_lookup: HashMap::new(),
            dxfs: Vec::new(),
            custom_table_styles: HashMap::new(),
        }
    }

    pub fn intern_num_fmt(&mut self, code: &str) -> u16 {
        if let Some(builtin) = builtin_num_fmt_id(code) {
            return builtin;
        }
        if let Some(&id) = self.num_fmt_lookup.get(code) {
            return id;
        }
        let next_id = self
            .custom_num_fmts
            .iter()
            .map(|(id, _)| *id + 1)
            .max()
            .unwrap_or(164)
            .max(164);
        self.custom_num_fmts.push((next_id, code.to_owned()));
        self.num_fmt_lookup.insert(code.to_owned(), next_id);
        next_id
    }

    pub fn register_explicit_num_fmt(&mut self, id: u16, code: String) {
        if !self.num_fmt_lookup.contains_key(&code) {
            self.num_fmt_lookup.insert(code.clone(), id);
        }
        if !self.custom_num_fmts.iter().any(|(eid, _)| *eid == id) {
            self.custom_num_fmts.push((id, code));
        }
    }

    pub fn intern_font(&mut self, font: FontSpec) -> u16 {
        if let Some(&id) = self.font_lookup.get(&font) {
            return id;
        }
        let id = self.fonts.len() as u16;
        self.fonts.push(font.clone());
        self.font_lookup.insert(font, id);
        id
    }

    pub fn push_font_preserve(&mut self, font: FontSpec) -> u16 {
        let id = self.fonts.len() as u16;
        self.font_lookup.entry(font.clone()).or_insert(id);
        self.fonts.push(font);
        id
    }

    pub fn intern_fill(&mut self, fill: FillSpec) -> u16 {
        if let Some(&id) = self.fill_lookup.get(&fill) {
            return id;
        }
        let id = self.fills.len() as u16;
        self.fills.push(fill);
        self.fill_lookup.insert(fill, id);
        id
    }

    pub fn push_fill_preserve(&mut self, fill: FillSpec) -> u16 {
        let id = self.fills.len() as u16;
        self.fill_lookup.entry(fill).or_insert(id);
        self.fills.push(fill);
        id
    }

    pub fn intern_border(&mut self, border: BorderSpec) -> u16 {
        if let Some(&id) = self.border_lookup.get(&border) {
            return id;
        }
        let id = self.borders.len() as u16;
        self.borders.push(border);
        self.border_lookup.insert(border, id);
        id
    }

    pub fn push_border_preserve(&mut self, border: BorderSpec) -> u16 {
        let id = self.borders.len() as u16;
        self.border_lookup.entry(border).or_insert(id);
        self.borders.push(border);
        id
    }

    pub fn intern_xf(&mut self, xf: PackedXf) -> StyleId {
        if let Some(&id) = self.xf_lookup.get(&xf) {
            return id;
        }
        let id = StyleId(self.xfs.len() as u16);
        self.xfs.push(xf);
        self.xf_lookup.insert(xf, id);
        id
    }

    pub fn push_xf_preserve(&mut self, xf: PackedXf) -> StyleId {
        let id = StyleId(self.xfs.len() as u16);
        self.xf_lookup.entry(xf).or_insert(id);
        self.xfs.push(xf);
        id
    }

    pub fn intern_style(&mut self, style: &Style) -> StyleId {
        let num_fmt_id = match &style.num_fmt {
            Some(code) => self.intern_num_fmt(code),
            None => 0,
        };
        let font_id = self.intern_font(style.font.clone());
        let fill_id = self.intern_fill(style.fill);
        let border_id = self.intern_border(style.border);
        let has_align = style.h_align != HAlign::General
            || style.v_align != VAlign::Bottom
            || style.wrap_text
            || style.indent > 0;
        let xf = PackedXf::pack(
            num_fmt_id,
            font_id,
            fill_id,
            border_id,
            style.h_align,
            style.v_align,
            style.wrap_text,
            style.indent,
            has_align,
        );
        self.intern_xf(xf)
    }

    pub fn resolve_style(&self, id: StyleId) -> Option<Style> {
        let xf = *self.xfs.get(id.0 as usize)?;
        let font = self.fonts.get(xf.font_id() as usize)?.clone();
        let fill = *self.fills.get(xf.fill_id() as usize)?;
        let border = *self.borders.get(xf.border_id() as usize)?;
        let num_fmt = match xf.num_fmt_id() {
            0 => None,
            nid => builtin_num_fmt_code(nid).map(|s| s.to_owned()).or_else(|| {
                self.custom_num_fmts
                    .iter()
                    .find(|(cid, _)| *cid == nid)
                    .map(|(_, c)| c.clone())
            }),
        };
        Some(Style {
            font,
            fill,
            border,
            num_fmt,
            h_align: xf.h_align(),
            v_align: xf.v_align(),
            wrap_text: xf.wrap_text(),
            indent: xf.indent(),
        })
    }

    pub fn custom_num_fmts(&self) -> &[(u16, String)] {
        &self.custom_num_fmts
    }

    pub fn fonts(&self) -> &[FontSpec] {
        &self.fonts
    }

    pub fn fills(&self) -> &[FillSpec] {
        &self.fills
    }

    pub fn borders(&self) -> &[BorderSpec] {
        &self.borders
    }

    pub fn xfs(&self) -> &[PackedXf] {
        &self.xfs
    }

    pub fn push_dxf_preserve(&mut self, dxf: DxfSpec) -> DxfId {
        let id = DxfId(self.dxfs.len() as u32);
        self.dxfs.push(dxf);
        id
    }

    pub fn intern_dxf(&mut self, dxf: DxfSpec) -> DxfId {
        if let Some(pos) = self.dxfs.iter().position(|existing| existing == &dxf) {
            return DxfId(pos as u32);
        }
        self.push_dxf_preserve(dxf)
    }

    pub fn resolve_dxf(&self, id: DxfId) -> Option<&DxfSpec> {
        self.dxfs.get(id.0 as usize)
    }

    pub fn dxfs(&self) -> &[DxfSpec] {
        &self.dxfs
    }

    #[doc(hidden)]
    pub fn insert_custom_table_style(
        &mut self,
        name: String,
        elements: Vec<crate::table_styles_catalog::TableStyleElementSpec>,
    ) {
        if !elements.is_empty() {
            self.custom_table_styles
                .insert(name.trim().to_ascii_lowercase(), elements);
        }
    }

    #[doc(hidden)]
    pub fn custom_table_style(
        &self,
        name: &str,
    ) -> Option<&[crate::table_styles_catalog::TableStyleElementSpec]> {
        self.custom_table_styles
            .get(&name.trim().to_ascii_lowercase())
            .map(Vec::as_slice)
    }
}

fn builtin_num_fmt_id(code: &str) -> Option<u16> {
    match code {
        "General" => Some(0),
        "0" => Some(1),
        "0.00" => Some(2),
        "#,##0" => Some(3),
        "#,##0.00" => Some(4),
        "0%" => Some(9),
        "0.00%" => Some(10),
        "0.00E+00" => Some(11),
        "yyyy-mm-dd" => Some(14),
        "@" => Some(49),
        _ => None,
    }
}

fn builtin_num_fmt_code(id: u16) -> Option<&'static str> {
    crate::builtin_styles::lookup_builtin_num_fmt_code(id)
}

impl StyleRegistry {
    pub fn resolve_color_argb(&self, color: ColorSpec) -> Option<u32> {
        let argb = match color {
            ColorSpec::Indexed(idx) => {
                if let Some(&custom) = self.custom_indexed_colors.get(idx as usize) {
                    Some(custom)
                } else {
                    color.resolve_argb(&self.theme)
                }
            }
            other => other.resolve_argb(&self.theme),
        };
        // ECMA-376 SpreadsheetML encodes opaque legacy RGB/indexedColors entries with leading `00` alpha (`00RRGGBB`).
        argb.map(|c| if (c >> 24) == 0 { c | 0xFF00_0000 } else { c })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_color_argb_normalizes_zero_alpha_ooxml_colors_to_opaque() {
        let mut reg = StyleRegistry {
            custom_indexed_colors: vec![0x0011_2233; 65],
            ..Default::default()
        };
        reg.custom_indexed_colors[61] = 0x00E0_E0E0;
        reg.custom_indexed_colors[13] = 0x00FC_F305;

        assert_eq!(
            reg.resolve_color_argb(ColorSpec::Indexed(61)),
            Some(0xFFE0_E0E0)
        );
        assert_eq!(
            reg.resolve_color_argb(ColorSpec::Indexed(13)),
            Some(0xFFFC_F305)
        );
        assert_eq!(
            reg.resolve_color_argb(ColorSpec::Argb(0x0012_3456)),
            Some(0xFF12_3456)
        );
        assert_eq!(
            reg.resolve_color_argb(ColorSpec::Argb(0x8012_3456)),
            Some(0x8012_3456)
        );
        assert_eq!(reg.resolve_color_argb(ColorSpec::Auto), None);
    }

    #[test]
    fn border_kind_maps_hair_and_dashdot_variants_and_custom_table_styles_lookup() {
        assert_eq!(BorderKind::from_ooxml_str("hair"), BorderKind::Thin);
        assert_eq!(BorderKind::from_ooxml_str("dashDot"), BorderKind::Dashed);
        assert_eq!(BorderKind::from_ooxml_str("dashDotDot"), BorderKind::Dashed);
        assert_eq!(
            BorderKind::from_ooxml_str("mediumDashed"),
            BorderKind::Dashed
        );
        assert_eq!(
            BorderKind::from_ooxml_str("mediumDashDot"),
            BorderKind::Dashed
        );
        assert_eq!(
            BorderKind::from_ooxml_str("mediumDashDotDot"),
            BorderKind::Dashed
        );
        assert_eq!(
            BorderKind::from_ooxml_str("slantDashDot"),
            BorderKind::Dashed
        );
        assert_eq!(BorderKind::from_ooxml_str("none"), BorderKind::None);

        let mut reg = StyleRegistry::default();
        reg.insert_custom_table_style(
            "CustomGrid".to_owned(),
            vec![crate::table_styles_catalog::TableStyleElementSpec {
                kind: crate::table_styles_catalog::TableStyleElementKind::HeaderRow,
                stripe_size: 1,
                dxf: DxfSpec::default(),
            }],
        );
        assert_eq!(
            reg.custom_table_style("customgrid").map(|v| v.len()),
            Some(1)
        );
        assert!(reg.custom_table_style("MissingStyle").is_none());
    }
}
