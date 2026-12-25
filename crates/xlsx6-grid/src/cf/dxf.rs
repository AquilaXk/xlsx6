use crate::style::{
    BorderEdge, BorderKind, ColorSpec, FillSpec, HAlign, Style, ThemePalette, VAlign,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DxfId(pub u32);

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct DxfFontOverride {
    pub name: Option<String>,
    pub size_half_pt: Option<u16>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub color: Option<ColorSpec>,
}

impl DxfFontOverride {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.size_half_pt.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.strike.is_none()
            && self.color.is_none()
    }
}

/// Differential fill override (`<dxf><fill><patternFill>...`).
/// Note ECMA-376 §18.8.14: inside `<dxf>`, solid fill colors are conventionally stored in `<bgColor>`
/// (even when `patternType` is omitted), whereas `<fills>` in `styles.xml` stores solid fill colors in `<fgColor>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct DxfFillOverride {
    pub pattern_type: Option<String>,
    pub fg_color: Option<ColorSpec>,
    pub bg_color: Option<ColorSpec>,
}

impl DxfFillOverride {
    pub fn solid_bg(color: ColorSpec) -> Self {
        Self {
            pattern_type: None,
            fg_color: None,
            bg_color: Some(color),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pattern_type.is_none() && self.fg_color.is_none() && self.bg_color.is_none()
    }

    pub fn effective_fill_spec(&self) -> Option<FillSpec> {
        if let Some(pt) = self.pattern_type.as_deref() {
            if pt.eq_ignore_ascii_case("none") {
                if self.bg_color.is_none() && self.fg_color.is_none() {
                    return Some(FillSpec::None);
                }
            } else if pt.eq_ignore_ascii_case("gray125") {
                return Some(FillSpec::Gray125);
            }
        }
        if let Some(bg) = self.bg_color {
            if bg != ColorSpec::Auto {
                return Some(FillSpec::Solid(bg));
            }
        }
        if let Some(fg) = self.fg_color {
            if fg != ColorSpec::Auto {
                return Some(FillSpec::Solid(fg));
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DxfEdgeOverride {
    pub kind: Option<BorderKind>,
    pub color: Option<ColorSpec>,
}

impl DxfEdgeOverride {
    pub fn is_empty(&self) -> bool {
        self.kind.is_none() && self.color.is_none()
    }

    pub fn to_border_edge(self) -> BorderEdge {
        BorderEdge {
            kind: self.kind,
            color: self.color.unwrap_or(ColorSpec::Auto),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DxfBorderOverride {
    pub left: Option<DxfEdgeOverride>,
    pub right: Option<DxfEdgeOverride>,
    pub top: Option<DxfEdgeOverride>,
    pub bottom: Option<DxfEdgeOverride>,
}

impl DxfBorderOverride {
    pub fn is_empty(&self) -> bool {
        self.left.is_none() && self.right.is_none() && self.top.is_none() && self.bottom.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DxfNumFmtOverride {
    pub num_fmt_id: u16,
    pub format_code: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DxfAlignOverride {
    pub h_align: Option<HAlign>,
    pub v_align: Option<VAlign>,
    pub wrap_text: Option<bool>,
    pub indent: Option<u8>,
}

impl DxfAlignOverride {
    pub fn is_empty(&self) -> bool {
        self.h_align.is_none()
            && self.v_align.is_none()
            && self.wrap_text.is_none()
            && self.indent.is_none()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct DxfSpec {
    pub font: Option<DxfFontOverride>,
    pub fill: Option<DxfFillOverride>,
    pub border: Option<DxfBorderOverride>,
    pub num_fmt: Option<DxfNumFmtOverride>,
    pub alignment: Option<DxfAlignOverride>,
}

impl DxfSpec {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_font_color(mut self, color: ColorSpec) -> Self {
        let mut f = self.font.unwrap_or_default();
        f.color = Some(color);
        self.font = Some(f);
        self
    }

    pub fn with_bold(mut self, bold: bool) -> Self {
        let mut f = self.font.unwrap_or_default();
        f.bold = Some(bold);
        self.font = Some(f);
        self
    }

    pub fn with_italic(mut self, italic: bool) -> Self {
        let mut f = self.font.unwrap_or_default();
        f.italic = Some(italic);
        self.font = Some(f);
        self
    }

    pub fn with_fill_bg(mut self, color: ColorSpec) -> Self {
        self.fill = Some(DxfFillOverride::solid_bg(color));
        self
    }

    pub fn with_num_fmt(mut self, id: u16, code: impl Into<String>) -> Self {
        self.num_fmt = Some(DxfNumFmtOverride {
            num_fmt_id: id,
            format_code: code.into(),
        });
        self
    }
}

/// Bitmask locking style slots already claimed by a higher-precedence conditional formatting rule (`priority` 1 < 2 < 3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DxfCascadeMask {
    bits: u32,
}

impl DxfCascadeMask {
    const FONT_NAME: u32 = 1 << 0;
    const FONT_SIZE: u32 = 1 << 1;
    const FONT_BOLD: u32 = 1 << 2;
    const FONT_ITALIC: u32 = 1 << 3;
    const FONT_UNDERLINE: u32 = 1 << 4;
    const FONT_STRIKE: u32 = 1 << 5;
    const FONT_COLOR: u32 = 1 << 6;
    const FILL: u32 = 1 << 7;
    const BORDER_LEFT: u32 = 1 << 8;
    const BORDER_RIGHT: u32 = 1 << 9;
    const BORDER_TOP: u32 = 1 << 10;
    const BORDER_BOTTOM: u32 = 1 << 11;
    const NUM_FMT: u32 = 1 << 12;
    const ALIGN_H: u32 = 1 << 13;
    const ALIGN_V: u32 = 1 << 14;
    const ALIGN_WRAP: u32 = 1 << 15;
    const ALIGN_INDENT: u32 = 1 << 16;

    #[inline]
    fn claim(&mut self, flag: u32) -> bool {
        if (self.bits & flag) != 0 {
            false
        } else {
            self.bits |= flag;
            true
        }
    }
}

fn resolve_concrete_color(c: ColorSpec, theme: &ThemePalette) -> ColorSpec {
    match c {
        ColorSpec::Theme { .. } | ColorSpec::Indexed(_) => match c.resolve_argb(theme) {
            Some(argb) => ColorSpec::Argb(argb),
            None => c,
        },
        other => other,
    }
}

pub fn apply_single_dxf(
    target: &mut Style,
    dxf: &DxfSpec,
    mask: &mut DxfCascadeMask,
    theme: &ThemePalette,
) {
    if let Some(font) = &dxf.font {
        if let Some(name) = &font.name {
            if mask.claim(DxfCascadeMask::FONT_NAME) {
                target.font.name = name.clone();
            }
        }
        if let Some(sz) = font.size_half_pt {
            if mask.claim(DxfCascadeMask::FONT_SIZE) {
                target.font.size_half_pt = sz;
            }
        }
        if let Some(b) = font.bold {
            if mask.claim(DxfCascadeMask::FONT_BOLD) {
                target.font.bold = b;
            }
        }
        if let Some(it) = font.italic {
            if mask.claim(DxfCascadeMask::FONT_ITALIC) {
                target.font.italic = it;
            }
        }
        if let Some(u) = font.underline {
            if mask.claim(DxfCascadeMask::FONT_UNDERLINE) {
                target.font.underline = u;
            }
        }
        if let Some(st) = font.strike {
            if mask.claim(DxfCascadeMask::FONT_STRIKE) {
                target.font.strike = st;
            }
        }
        if let Some(col) = font.color {
            if mask.claim(DxfCascadeMask::FONT_COLOR) {
                target.font.color = resolve_concrete_color(col, theme);
            }
        }
    }

    if let Some(fill) = &dxf.fill {
        if let Some(spec) = fill.effective_fill_spec() {
            if mask.claim(DxfCascadeMask::FILL) {
                target.fill = match spec {
                    FillSpec::Solid(c) => FillSpec::Solid(resolve_concrete_color(c, theme)),
                    other => other,
                };
            }
        }
    }

    if let Some(border) = &dxf.border {
        if let Some(edge) = border.left {
            if !edge.is_empty() && mask.claim(DxfCascadeMask::BORDER_LEFT) {
                let mut be = edge.to_border_edge();
                be.color = resolve_concrete_color(be.color, theme);
                target.border.left = be;
            }
        }
        if let Some(edge) = border.right {
            if !edge.is_empty() && mask.claim(DxfCascadeMask::BORDER_RIGHT) {
                let mut be = edge.to_border_edge();
                be.color = resolve_concrete_color(be.color, theme);
                target.border.right = be;
            }
        }
        if let Some(edge) = border.top {
            if !edge.is_empty() && mask.claim(DxfCascadeMask::BORDER_TOP) {
                let mut be = edge.to_border_edge();
                be.color = resolve_concrete_color(be.color, theme);
                target.border.top = be;
            }
        }
        if let Some(edge) = border.bottom {
            if !edge.is_empty() && mask.claim(DxfCascadeMask::BORDER_BOTTOM) {
                let mut be = edge.to_border_edge();
                be.color = resolve_concrete_color(be.color, theme);
                target.border.bottom = be;
            }
        }
    }

    if let Some(nf) = &dxf.num_fmt {
        if mask.claim(DxfCascadeMask::NUM_FMT) {
            target.num_fmt = Some(nf.format_code.clone());
        }
    }

    if let Some(al) = &dxf.alignment {
        if let Some(h) = al.h_align {
            if mask.claim(DxfCascadeMask::ALIGN_H) {
                target.h_align = h;
            }
        }
        if let Some(v) = al.v_align {
            if mask.claim(DxfCascadeMask::ALIGN_V) {
                target.v_align = v;
            }
        }
        if let Some(w) = al.wrap_text {
            if mask.claim(DxfCascadeMask::ALIGN_WRAP) {
                target.wrap_text = w;
            }
        }
        if let Some(ind) = al.indent {
            if mask.claim(DxfCascadeMask::ALIGN_INDENT) {
                target.indent = ind;
            }
        }
    }
}

pub fn apply_dxf_cascade(
    base: &Style,
    dxfs_in_priority_order: &[&DxfSpec],
    theme: &ThemePalette,
) -> Style {
    let mut out = base.clone();
    let mut mask = DxfCascadeMask::default();
    for dxf in dxfs_in_priority_order {
        apply_single_dxf(&mut out, dxf, &mut mask, theme);
    }
    out
}
