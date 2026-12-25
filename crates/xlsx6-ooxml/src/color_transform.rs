//! Full ECMA-376 DrawingML color space & transform evaluator (`sRGB` <-> `HSL` <-> linear `scRGB`),
//! theme `schemeClr` resolver, `<a:srgbClr>`/`<a:schemeClr>`/`<a:prstClr>` XML parser/serializer,
//! and WCAG relative luminance / contrast computation.
//!
//! Supports all DrawingML §20.1.2.3.x transforms: `tint`, `shade`, `lumMod`, `lumOff`,
//! `satMod`, `satOff`, `hueMod`, `hueOff`, `alpha`, `alphaMod`, `alphaOff`, `redMod`, `greenMod`,
//! `blueMod`, `comp`, `inv`, `gray`, `gamma`, and `invGamma`.

use std::fmt::Write;

use xlsx6_grid::ThemePalette;

use crate::xml_reader::{get_attr_local, XmlEvent, XmlTokenReader};

/// Normalized RGBA color with floating-point channels in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbaF64 {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl RgbaF64 {
    pub fn from_argb(argb: u32) -> Self {
        Self {
            a: ((argb >> 24) & 0xFF) as f64 / 255.0,
            r: ((argb >> 16) & 0xFF) as f64 / 255.0,
            g: ((argb >> 8) & 0xFF) as f64 / 255.0,
            b: (argb & 0xFF) as f64 / 255.0,
        }
    }

    pub fn to_argb(self) -> u32 {
        let a = (self.a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let r = (self.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let g = (self.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let b = (self.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        (a << 24) | (r << 16) | (g << 8) | b
    }

    /// Converts sRGB channels to HSL (`h` in `[0, 360)`, `s` in `[0, 1]`, `l` in `[0, 1]`).
    pub fn to_hsl(self) -> (f64, f64, f64) {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let l = 0.5 * (max + min);
        let d = max - min;
        if d <= 1e-12 {
            return (0.0, 0.0, l);
        }
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let mut h = if (max - self.r).abs() <= 1e-12 {
            (self.g - self.b) / d + if self.g < self.b { 6.0 } else { 0.0 }
        } else if (max - self.g).abs() <= 1e-12 {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        h *= 60.0;
        if h >= 360.0 {
            h -= 360.0;
        }
        (h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
    }

    /// Constructs sRGB from HSL (`h` in degrees, `s` and `l` in `[0, 1]`) preserving alpha `a`.
    pub fn from_hsl(h: f64, s: f64, l: f64, a: f64) -> Self {
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        if s <= 1e-12 {
            return Self {
                r: l,
                g: l,
                b: l,
                a,
            };
        }
        let hue = h.rem_euclid(360.0) / 360.0;
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let hue_to_rgb = |mut t: f64| -> f64 {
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
        };
        Self {
            r: hue_to_rgb(hue + 1.0 / 3.0),
            g: hue_to_rgb(hue),
            b: hue_to_rgb(hue - 1.0 / 3.0),
            a,
        }
    }

    /// sRGB -> linear scRGB transfer function (IEC 61966-2-1).
    pub fn to_linear(self) -> Self {
        let f = |c: f64| -> f64 {
            let c = c.clamp(0.0, 1.0);
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        Self {
            r: f(self.r),
            g: f(self.g),
            b: f(self.b),
            a: self.a,
        }
    }

    /// linear scRGB -> sRGB gamma-encoded transfer function.
    pub fn from_linear(self) -> Self {
        let f = |c: f64| -> f64 {
            let c = c.clamp(0.0, 1.0);
            if c <= 0.0031308 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        };
        Self {
            r: f(self.r),
            g: f(self.g),
            b: f(self.b),
            a: self.a,
        }
    }

    /// WCAG 2.1 relative luminance in `[0.0, 1.0]`.
    pub fn relative_luminance(self) -> f64 {
        let lin = self.to_linear();
        0.2126 * lin.r + 0.7152 * lin.g + 0.0722 * lin.b
    }

    /// WCAG 2.1 contrast ratio against `other` in `[1.0, 21.0]`.
    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }
}

/// DrawingML ECMA-376 color modifier operations applied sequentially in document order.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum ColorTransformOp {
    Tint(f64),     // 0.0..=1.0 (100000 = 1.0)
    Shade(f64),    // 0.0..=1.0
    LumMod(f64),   // multiplier
    LumOff(f64),   // additive offset
    SatMod(f64),   // multiplier
    SatOff(f64),   // additive offset
    HueMod(f64),   // multiplier
    HueOff(f64),   // degrees offset (in 60000ths of degree)
    Alpha(f64),    // absolute alpha
    AlphaMod(f64), // multiplier
    AlphaOff(f64), // offset
    RedMod(f64),
    GreenMod(f64),
    BlueMod(f64),
    Comp,
    Inv,
    Gray,
    Gamma,
    InvGamma,
}

/// Complete DrawingML color specification with base source and ordered transform pipeline.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawingColorSpec {
    pub base: DrawingColorBase,
    pub transforms: Vec<ColorTransformOp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DrawingColorBase {
    Srgb(u32),
    Scheme(String),
    Preset(String),
    System { name: String, last_clr: Option<u32> },
}

impl DrawingColorSpec {
    pub fn srgb(rgb24: u32) -> Self {
        Self {
            base: DrawingColorBase::Srgb(rgb24 & 0x00FF_FFFF),
            transforms: Vec::new(),
        }
    }

    pub fn scheme(name: impl Into<String>) -> Self {
        Self {
            base: DrawingColorBase::Scheme(name.into()),
            transforms: Vec::new(),
        }
    }

    pub fn with_transform(mut self, op: ColorTransformOp) -> Self {
        self.transforms.push(op);
        self
    }

    /// Evaluates the full DrawingML color transform pipeline against `theme` to a final 0xAARRGGBB color.
    pub fn resolve_argb(&self, theme: &ThemePalette) -> u32 {
        let base_argb = match &self.base {
            DrawingColorBase::Srgb(rgb) => 0xFF00_0000 | (*rgb & 0x00FF_FFFF),
            DrawingColorBase::Scheme(name) => resolve_scheme_color_name(name, theme),
            DrawingColorBase::Preset(name) => lookup_preset_color(name).unwrap_or(0xFF00_0000),
            DrawingColorBase::System { last_clr, name } => last_clr
                .map(|c| 0xFF00_0000 | (c & 0x00FF_FFFF))
                .unwrap_or_else(|| {
                    if name.eq_ignore_ascii_case("window") {
                        0xFFFF_FFFF
                    } else {
                        0xFF00_0000
                    }
                }),
        };
        apply_color_transforms(RgbaF64::from_argb(base_argb), &self.transforms).to_argb()
    }

    /// Emits ECMA-376 DrawingML XML (`<a:srgbClr>` / `<a:schemeClr>` + child transform tags).
    pub fn to_drawingml_xml(&self) -> String {
        let mut out = String::new();
        let (tag, attr_name, attr_val) = match &self.base {
            DrawingColorBase::Srgb(rgb) => {
                ("a:srgbClr", "val", format!("{:06X}", rgb & 0x00FF_FFFF))
            }
            DrawingColorBase::Scheme(name) => ("a:schemeClr", "val", name.clone()),
            DrawingColorBase::Preset(name) => ("a:prstClr", "val", name.clone()),
            DrawingColorBase::System { name, .. } => ("a:sysClr", "val", name.clone()),
        };
        if self.transforms.is_empty() {
            let _ = write!(out, "<{} {}=\"{}\"/>", tag, attr_name, attr_val);
            return out;
        }
        let _ = write!(out, "<{} {}=\"{}\">", tag, attr_name, attr_val);
        for op in &self.transforms {
            match *op {
                ColorTransformOp::Tint(v) => {
                    let _ = write!(out, "<a:tint val=\"{}\"/>", (v * 100_000.0).round() as i64);
                }
                ColorTransformOp::Shade(v) => {
                    let _ = write!(out, "<a:shade val=\"{}\"/>", (v * 100_000.0).round() as i64);
                }
                ColorTransformOp::LumMod(v) => {
                    let _ = write!(
                        out,
                        "<a:lumMod val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::LumOff(v) => {
                    let _ = write!(
                        out,
                        "<a:lumOff val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::SatMod(v) => {
                    let _ = write!(
                        out,
                        "<a:satMod val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::SatOff(v) => {
                    let _ = write!(
                        out,
                        "<a:satOff val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::HueMod(v) => {
                    let _ = write!(
                        out,
                        "<a:hueMod val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::HueOff(deg) => {
                    let _ = write!(
                        out,
                        "<a:hueOff val=\"{}\"/>",
                        (deg * 60_000.0).round() as i64
                    );
                }
                ColorTransformOp::Alpha(v) => {
                    let _ = write!(out, "<a:alpha val=\"{}\"/>", (v * 100_000.0).round() as i64);
                }
                ColorTransformOp::AlphaMod(v) => {
                    let _ = write!(
                        out,
                        "<a:alphaMod val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::AlphaOff(v) => {
                    let _ = write!(
                        out,
                        "<a:alphaOff val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::RedMod(v) => {
                    let _ = write!(
                        out,
                        "<a:redMod val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::GreenMod(v) => {
                    let _ = write!(
                        out,
                        "<a:greenMod val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::BlueMod(v) => {
                    let _ = write!(
                        out,
                        "<a:blueMod val=\"{}\"/>",
                        (v * 100_000.0).round() as i64
                    );
                }
                ColorTransformOp::Comp => out.push_str("<a:comp/>"),
                ColorTransformOp::Inv => out.push_str("<a:inv/>"),
                ColorTransformOp::Gray => out.push_str("<a:gray/>"),
                ColorTransformOp::Gamma => out.push_str("<a:gamma/>"),
                ColorTransformOp::InvGamma => out.push_str("<a:invGamma/>"),
            }
        }
        let _ = write!(out, "</{}>", tag);
        out
    }
}

/// Applies an ordered list of ECMA-376 DrawingML transforms to an `RgbaF64` color.
pub fn apply_color_transforms(mut c: RgbaF64, ops: &[ColorTransformOp]) -> RgbaF64 {
    for &op in ops {
        match op {
            ColorTransformOp::Tint(f) => {
                // ECMA-376 §20.1.2.3.34: tint operates in linear scRGB space toward white
                let mut lin = c.to_linear();
                let t = f.clamp(0.0, 1.0);
                lin.r = lin.r * t + (1.0 - t);
                lin.g = lin.g * t + (1.0 - t);
                lin.b = lin.b * t + (1.0 - t);
                c = lin.from_linear();
            }
            ColorTransformOp::Shade(f) => {
                // ECMA-376 §20.1.2.3.31: shade scales linear scRGB channels toward black
                let mut lin = c.to_linear();
                let s = f.clamp(0.0, 1.0);
                lin.r *= s;
                lin.g *= s;
                lin.b *= s;
                c = lin.from_linear();
            }
            ColorTransformOp::LumMod(m) => {
                let (h, s, l) = c.to_hsl();
                c = RgbaF64::from_hsl(h, s, (l * m).clamp(0.0, 1.0), c.a);
            }
            ColorTransformOp::LumOff(o) => {
                let (h, s, l) = c.to_hsl();
                c = RgbaF64::from_hsl(h, s, (l + o).clamp(0.0, 1.0), c.a);
            }
            ColorTransformOp::SatMod(m) => {
                let (h, s, l) = c.to_hsl();
                c = RgbaF64::from_hsl(h, (s * m).clamp(0.0, 1.0), l, c.a);
            }
            ColorTransformOp::SatOff(o) => {
                let (h, s, l) = c.to_hsl();
                c = RgbaF64::from_hsl(h, (s + o).clamp(0.0, 1.0), l, c.a);
            }
            ColorTransformOp::HueMod(m) => {
                let (h, s, l) = c.to_hsl();
                c = RgbaF64::from_hsl((h * m).rem_euclid(360.0), s, l, c.a);
            }
            ColorTransformOp::HueOff(deg) => {
                let (h, s, l) = c.to_hsl();
                c = RgbaF64::from_hsl((h + deg).rem_euclid(360.0), s, l, c.a);
            }
            ColorTransformOp::Alpha(a) => c.a = a.clamp(0.0, 1.0),
            ColorTransformOp::AlphaMod(m) => c.a = (c.a * m).clamp(0.0, 1.0),
            ColorTransformOp::AlphaOff(o) => c.a = (c.a + o).clamp(0.0, 1.0),
            ColorTransformOp::RedMod(m) => c.r = (c.r * m).clamp(0.0, 1.0),
            ColorTransformOp::GreenMod(m) => c.g = (c.g * m).clamp(0.0, 1.0),
            ColorTransformOp::BlueMod(m) => c.b = (c.b * m).clamp(0.0, 1.0),
            ColorTransformOp::Comp => {
                let (h, s, l) = c.to_hsl();
                c = RgbaF64::from_hsl((h + 180.0).rem_euclid(360.0), s, l, c.a);
            }
            ColorTransformOp::Inv => {
                c.r = 1.0 - c.r;
                c.g = 1.0 - c.g;
                c.b = 1.0 - c.b;
            }
            ColorTransformOp::Gray => {
                let y = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
                c.r = y;
                c.g = y;
                c.b = y;
            }
            ColorTransformOp::Gamma => c = c.from_linear(),
            ColorTransformOp::InvGamma => c = c.to_linear(),
        }
    }
    c
}

/// Resolves an OOXML DrawingML `schemeClr` token (`dk1`, `lt1`, `accent1..6`, `tx1`, `bg1`, `hlink`, etc.).
pub fn resolve_scheme_color_name(name: &str, theme: &ThemePalette) -> u32 {
    let idx = match name.trim() {
        "lt1" | "bg1" => 0,
        "dk1" | "tx1" => 1,
        "lt2" | "bg2" => 2,
        "dk2" | "tx2" => 3,
        "accent1" => 4,
        "accent2" => 5,
        "accent3" => 6,
        "accent4" => 7,
        "accent5" => 8,
        "accent6" => 9,
        "hlink" => 10,
        "folHlink" => 11,
        _ => 1,
    };
    theme.colors_argb.get(idx).copied().unwrap_or(0xFF00_0000)
}

/// Looks up common ECMA-376 §20.1.10.47 preset color names (`prstClr`).
pub fn lookup_preset_color(name: &str) -> Option<u32> {
    let rgb = match name.trim().to_ascii_lowercase().as_str() {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "lime" => 0x00FF00,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "cyan" | "aqua" => 0x00FFFF,
        "magenta" | "fuchsia" => 0xFF00FF,
        "silver" => 0xC0C0C0,
        "gray" | "grey" => 0x808080,
        "darkgray" | "darkgrey" => 0xA9A9A9,
        "lightgray" | "lightgrey" => 0xD3D3D3,
        "dimgray" | "dimgrey" => 0x696969,
        "maroon" => 0x800000,
        "olive" => 0x808000,
        "navy" => 0x000080,
        "purple" => 0x800080,
        "teal" => 0x008080,
        "orange" => 0xFFA500,
        "darkorange" => 0xFF8C00,
        "gold" => 0xFFD700,
        "crimson" => 0xDC143C,
        "coral" => 0xFF7F50,
        "tomato" => 0xFF6347,
        "steelblue" => 0x4682B4,
        "royalblue" => 0x4169E1,
        "cornflowerblue" => 0x6495ED,
        "dodgerblue" => 0x1E90FF,
        "skyblue" => 0x87CEEB,
        "midnightblue" => 0x191970,
        "forestgreen" => 0x228B22,
        "seagreen" => 0x2E8B57,
        "slategray" | "slategrey" => 0x708090,
        "indigo" => 0x4B0082,
        "violet" => 0xEE82EE,
        "khaki" => 0xF0E68C,
        "wheat" => 0xF5DEB3,
        "ivory" => 0xFFFFF0,
        "beige" => 0xF5F5DC,
        _ => return None,
    };
    Some(0xFF00_0000 | rgb)
}

/// Parses a DrawingML color XML fragment (`<a:srgbClr>`, `<a:schemeClr>`, `<a:prstClr>`, `<a:sysClr>`)
/// including all nested color transform child elements.
pub fn parse_drawingml_color_xml(xml_fragment: &str) -> Option<DrawingColorSpec> {
    let mut reader = XmlTokenReader::new(xml_fragment).ok()?;
    let mut spec: Option<DrawingColorSpec> = None;

    let parse_pct = |attrs: &str| -> Option<f64> {
        let raw = get_attr_local(attrs, "val")?;
        if let Some(p) = raw.strip_suffix('%') {
            p.parse::<f64>().ok().map(|v| v / 100.0)
        } else {
            raw.parse::<f64>().ok().map(|v| v / 100_000.0)
        }
    };

    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                ..
            } => {
                if spec.is_none() {
                    match local_name {
                        "srgbClr" => {
                            if let Some(hex) = get_attr_local(attrs_raw, "val") {
                                if let Ok(v) = u32::from_str_radix(hex.trim(), 16) {
                                    spec = Some(DrawingColorSpec::srgb(v));
                                }
                            }
                        }
                        "schemeClr" => {
                            if let Some(v) = get_attr_local(attrs_raw, "val") {
                                spec = Some(DrawingColorSpec::scheme(v));
                            }
                        }
                        "prstClr" => {
                            if let Some(v) = get_attr_local(attrs_raw, "val") {
                                spec = Some(DrawingColorSpec {
                                    base: DrawingColorBase::Preset(v.to_owned()),
                                    transforms: Vec::new(),
                                });
                            }
                        }
                        "sysClr" => {
                            let name = get_attr_local(attrs_raw, "val")
                                .unwrap_or("windowText")
                                .to_owned();
                            let last_clr = get_attr_local(attrs_raw, "lastClr")
                                .and_then(|h| u32::from_str_radix(h.trim(), 16).ok());
                            spec = Some(DrawingColorSpec {
                                base: DrawingColorBase::System { name, last_clr },
                                transforms: Vec::new(),
                            });
                        }
                        _ => {}
                    }
                } else if let Some(ref mut sp) = spec {
                    match local_name {
                        "tint" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::Tint(v));
                            }
                        }
                        "shade" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::Shade(v));
                            }
                        }
                        "lumMod" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::LumMod(v));
                            }
                        }
                        "lumOff" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::LumOff(v));
                            }
                        }
                        "satMod" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::SatMod(v));
                            }
                        }
                        "satOff" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::SatOff(v));
                            }
                        }
                        "hueMod" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::HueMod(v));
                            }
                        }
                        "hueOff" => {
                            if let Some(raw) = get_attr_local(attrs_raw, "val") {
                                if let Ok(v) = raw.parse::<f64>() {
                                    sp.transforms.push(ColorTransformOp::HueOff(v / 60_000.0));
                                }
                            }
                        }
                        "alpha" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::Alpha(v));
                            }
                        }
                        "alphaMod" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::AlphaMod(v));
                            }
                        }
                        "alphaOff" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::AlphaOff(v));
                            }
                        }
                        "redMod" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::RedMod(v));
                            }
                        }
                        "greenMod" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::GreenMod(v));
                            }
                        }
                        "blueMod" => {
                            if let Some(v) = parse_pct(attrs_raw) {
                                sp.transforms.push(ColorTransformOp::BlueMod(v));
                            }
                        }
                        "comp" => sp.transforms.push(ColorTransformOp::Comp),
                        "inv" => sp.transforms.push(ColorTransformOp::Inv),
                        "gray" => sp.transforms.push(ColorTransformOp::Gray),
                        "gamma" => sp.transforms.push(ColorTransformOp::Gamma),
                        "invGamma" => sp.transforms.push(ColorTransformOp::InvGamma),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    spec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawingml_color_transform_pipeline_and_xml_roundtrip() {
        let xml = r#"<a:schemeClr val="accent1"><a:lumMod val="75000"/><a:lumOff val="25000"/><a:alpha val="90000"/></a:schemeClr>"#;
        let parsed = parse_drawingml_color_xml(xml).expect("parsed schemeClr");
        let theme = ThemePalette::default();
        let resolved = parsed.resolve_argb(&theme);
        assert_eq!((resolved >> 24) & 0xFF, 230); // 90% alpha
        let emitted = parsed.to_drawingml_xml();
        let reparsed = parse_drawingml_color_xml(&emitted).expect("roundtrip");
        assert_eq!(parsed.resolve_argb(&theme), reparsed.resolve_argb(&theme));

        // WCAG black vs white contrast == 21.0
        let cr = RgbaF64::from_argb(0xFF00_0000).contrast_ratio(RgbaF64::from_argb(0xFFFF_FFFF));
        assert!((cr - 21.0).abs() < 0.01);
    }
}
