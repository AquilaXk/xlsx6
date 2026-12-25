use crate::cf::types::Cfvo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconSetKind {
    Arrows3,
    Arrows3Gray,
    Flags3,
    TrafficLights3Unrimmed,
    TrafficLights3Rimmed,
    Signs3,
    Symbols3Circled,
    Symbols3Uncircled,
    Stars3,
    Triangles3,
    Arrows4,
    Arrows4Gray,
    RedToBlack4,
    Rating4,
    TrafficLights4,
    Arrows5,
    Arrows5Gray,
    Rating5,
    Quarters5,
    Boxes5,
    NoIcons,
}

impl IconSetKind {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "3Arrows" => Some(IconSetKind::Arrows3),
            "3ArrowsGray" => Some(IconSetKind::Arrows3Gray),
            "3Flags" => Some(IconSetKind::Flags3),
            "3TrafficLights1" => Some(IconSetKind::TrafficLights3Unrimmed),
            "3TrafficLights2" => Some(IconSetKind::TrafficLights3Rimmed),
            "3Signs" => Some(IconSetKind::Signs3),
            "3Symbols" => Some(IconSetKind::Symbols3Circled),
            "3Symbols2" => Some(IconSetKind::Symbols3Uncircled),
            "3Stars" => Some(IconSetKind::Stars3),
            "3Triangles" => Some(IconSetKind::Triangles3),
            "4Arrows" => Some(IconSetKind::Arrows4),
            "4ArrowsGray" => Some(IconSetKind::Arrows4Gray),
            "4RedToBlack" => Some(IconSetKind::RedToBlack4),
            "4Rating" => Some(IconSetKind::Rating4),
            "4TrafficLights" => Some(IconSetKind::TrafficLights4),
            "5Arrows" => Some(IconSetKind::Arrows5),
            "5ArrowsGray" => Some(IconSetKind::Arrows5Gray),
            "5Rating" => Some(IconSetKind::Rating5),
            "5Quarters" => Some(IconSetKind::Quarters5),
            "5Boxes" => Some(IconSetKind::Boxes5),
            "NoIcons" => Some(IconSetKind::NoIcons),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            IconSetKind::Arrows3 => "3Arrows",
            IconSetKind::Arrows3Gray => "3ArrowsGray",
            IconSetKind::Flags3 => "3Flags",
            IconSetKind::TrafficLights3Unrimmed => "3TrafficLights1",
            IconSetKind::TrafficLights3Rimmed => "3TrafficLights2",
            IconSetKind::Signs3 => "3Signs",
            IconSetKind::Symbols3Circled => "3Symbols",
            IconSetKind::Symbols3Uncircled => "3Symbols2",
            IconSetKind::Stars3 => "3Stars",
            IconSetKind::Triangles3 => "3Triangles",
            IconSetKind::Arrows4 => "4Arrows",
            IconSetKind::Arrows4Gray => "4ArrowsGray",
            IconSetKind::RedToBlack4 => "4RedToBlack",
            IconSetKind::Rating4 => "4Rating",
            IconSetKind::TrafficLights4 => "4TrafficLights",
            IconSetKind::Arrows5 => "5Arrows",
            IconSetKind::Arrows5Gray => "5ArrowsGray",
            IconSetKind::Rating5 => "5Rating",
            IconSetKind::Quarters5 => "5Quarters",
            IconSetKind::Boxes5 => "5Boxes",
            IconSetKind::NoIcons => "NoIcons",
        }
    }

    /// Returns true if this icon set requires `<x14:conditionalFormattings>` in OOXML (`3Stars`, `3Triangles`, `5Boxes`).
    pub fn is_x14_extension_set(self) -> bool {
        matches!(
            self,
            IconSetKind::Stars3
                | IconSetKind::Triangles3
                | IconSetKind::Boxes5
                | IconSetKind::NoIcons
        )
    }
}

pub fn all_icon_set_kinds() -> &'static [IconSetKind] {
    &[
        IconSetKind::Arrows3,
        IconSetKind::Arrows3Gray,
        IconSetKind::Flags3,
        IconSetKind::TrafficLights3Unrimmed,
        IconSetKind::TrafficLights3Rimmed,
        IconSetKind::Signs3,
        IconSetKind::Symbols3Circled,
        IconSetKind::Symbols3Uncircled,
        IconSetKind::Stars3,
        IconSetKind::Triangles3,
        IconSetKind::Arrows4,
        IconSetKind::Arrows4Gray,
        IconSetKind::RedToBlack4,
        IconSetKind::Rating4,
        IconSetKind::TrafficLights4,
        IconSetKind::Arrows5,
        IconSetKind::Arrows5Gray,
        IconSetKind::Rating5,
        IconSetKind::Quarters5,
        IconSetKind::Boxes5,
    ]
}

pub fn icon_set_arity(kind: IconSetKind) -> u8 {
    match kind {
        IconSetKind::Arrows3
        | IconSetKind::Arrows3Gray
        | IconSetKind::Flags3
        | IconSetKind::TrafficLights3Unrimmed
        | IconSetKind::TrafficLights3Rimmed
        | IconSetKind::Signs3
        | IconSetKind::Symbols3Circled
        | IconSetKind::Symbols3Uncircled
        | IconSetKind::Stars3
        | IconSetKind::Triangles3 => 3,
        IconSetKind::Arrows4
        | IconSetKind::Arrows4Gray
        | IconSetKind::RedToBlack4
        | IconSetKind::Rating4
        | IconSetKind::TrafficLights4 => 4,
        IconSetKind::Arrows5
        | IconSetKind::Arrows5Gray
        | IconSetKind::Rating5
        | IconSetKind::Quarters5
        | IconSetKind::Boxes5 => 5,
        IconSetKind::NoIcons => 0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconGlyphDescriptor {
    pub set: IconSetKind,
    pub icon_id: u8,
    pub glyph: &'static str,
    pub label: &'static str,
    pub accent_argb: u32,
}

pub fn icon_descriptor(set: IconSetKind, icon_id: u8) -> Option<IconGlyphDescriptor> {
    let arity = icon_set_arity(set);
    if arity == 0 || icon_id >= arity {
        return None;
    }
    let (glyph, label, accent_argb) = match (set, icon_id) {
        (IconSetKind::Arrows3, 0) => ("↓", "Red Down Arrow", 0xFFD9_534F),
        (IconSetKind::Arrows3, 1) => ("→", "Yellow Side Arrow", 0xFFF0_AD4E),
        (IconSetKind::Arrows3, _) => ("↑", "Green Up Arrow", 0xFF5C_B85C),

        (IconSetKind::Arrows3Gray, 0) => ("↓", "Gray Down Arrow", 0xFF80_8080),
        (IconSetKind::Arrows3Gray, 1) => ("→", "Gray Side Arrow", 0xFF80_8080),
        (IconSetKind::Arrows3Gray, _) => ("↑", "Gray Up Arrow", 0xFF80_8080),

        (IconSetKind::Flags3, 0) => ("⚑", "Red Flag", 0xFFD9_534F),
        (IconSetKind::Flags3, 1) => ("⚑", "Yellow Flag", 0xFFF0_AD4E),
        (IconSetKind::Flags3, _) => ("⚑", "Green Flag", 0xFF5C_B85C),

        (IconSetKind::TrafficLights3Unrimmed, 0) => ("●", "Red Traffic Light", 0xFFD9_534F),
        (IconSetKind::TrafficLights3Unrimmed, 1) => ("●", "Yellow Traffic Light", 0xFFF0_AD4E),
        (IconSetKind::TrafficLights3Unrimmed, _) => ("●", "Green Traffic Light", 0xFF5C_B85C),

        (IconSetKind::TrafficLights3Rimmed, 0) => ("◉", "Red Rimmed Light", 0xFFD9_534F),
        (IconSetKind::TrafficLights3Rimmed, 1) => ("◉", "Yellow Rimmed Light", 0xFFF0_AD4E),
        (IconSetKind::TrafficLights3Rimmed, _) => ("◉", "Green Rimmed Light", 0xFF5C_B85C),

        (IconSetKind::Signs3, 0) => ("◆", "Red Diamond", 0xFFD9_534F),
        (IconSetKind::Signs3, 1) => ("▲", "Yellow Triangle", 0xFFF0_AD4E),
        (IconSetKind::Signs3, _) => ("●", "Green Circle", 0xFF5C_B85C),

        (IconSetKind::Symbols3Circled, 0) => ("✖", "Red Circled Cross", 0xFFD9_534F),
        (IconSetKind::Symbols3Circled, 1) => ("!", "Yellow Circled Exclamation", 0xFFF0_AD4E),
        (IconSetKind::Symbols3Circled, _) => ("✔", "Green Circled Check", 0xFF5C_B85C),

        (IconSetKind::Symbols3Uncircled, 0) => ("✗", "Red Cross", 0xFFD9_534F),
        (IconSetKind::Symbols3Uncircled, 1) => ("!", "Yellow Exclamation", 0xFFF0_AD4E),
        (IconSetKind::Symbols3Uncircled, _) => ("✓", "Green Check", 0xFF5C_B85C),

        (IconSetKind::Stars3, 0) => ("☆", "Empty Star", 0xFFC0_C0C0),
        (IconSetKind::Stars3, 1) => ("⯪", "Half Gold Star", 0xFFFF_C000),
        (IconSetKind::Stars3, _) => ("★", "Full Gold Star", 0xFFFF_C000),

        (IconSetKind::Triangles3, 0) => ("▼", "Red Down Triangle", 0xFFD9_534F),
        (IconSetKind::Triangles3, 1) => ("▬", "Yellow Dash", 0xFFF0_AD4E),
        (IconSetKind::Triangles3, _) => ("▲", "Green Up Triangle", 0xFF5C_B85C),

        (IconSetKind::Arrows4, 0) => ("↓", "Red Down Arrow", 0xFFD9_534F),
        (IconSetKind::Arrows4, 1) => ("↘", "Yellow Down-Right Arrow", 0xFFF0_AD4E),
        (IconSetKind::Arrows4, 2) => ("↗", "Yellow Up-Right Arrow", 0xFFF0_AD4E),
        (IconSetKind::Arrows4, _) => ("↑", "Green Up Arrow", 0xFF5C_B85C),

        (IconSetKind::Arrows4Gray, 0) => ("↓", "Gray Down Arrow", 0xFF80_8080),
        (IconSetKind::Arrows4Gray, 1) => ("↘", "Gray Down-Right Arrow", 0xFF80_8080),
        (IconSetKind::Arrows4Gray, 2) => ("↗", "Gray Up-Right Arrow", 0xFF80_8080),
        (IconSetKind::Arrows4Gray, _) => ("↑", "Gray Up Arrow", 0xFF80_8080),

        (IconSetKind::RedToBlack4, 0) => ("●", "Black Circle", 0xFF22_2222),
        (IconSetKind::RedToBlack4, 1) => ("●", "Gray Circle", 0xFF88_8888),
        (IconSetKind::RedToBlack4, 2) => ("●", "Pink Circle", 0xFFF2_9999),
        (IconSetKind::RedToBlack4, _) => ("●", "Red Circle", 0xFFD9_534F),

        (IconSetKind::Rating4, 0) => ("▁", "1 Bar Rating", 0xFF44_72C4),
        (IconSetKind::Rating4, 1) => ("▃", "2 Bars Rating", 0xFF44_72C4),
        (IconSetKind::Rating4, 2) => ("▅", "3 Bars Rating", 0xFF44_72C4),
        (IconSetKind::Rating4, _) => ("▇", "4 Bars Rating", 0xFF44_72C4),

        (IconSetKind::TrafficLights4, 0) => ("●", "Black Traffic Light", 0xFF22_2222),
        (IconSetKind::TrafficLights4, 1) => ("●", "Red Traffic Light", 0xFFD9_534F),
        (IconSetKind::TrafficLights4, 2) => ("●", "Yellow Traffic Light", 0xFFF0_AD4E),
        (IconSetKind::TrafficLights4, _) => ("●", "Green Traffic Light", 0xFF5C_B85C),

        (IconSetKind::Arrows5, 0) => ("↓", "Red Down Arrow", 0xFFD9_534F),
        (IconSetKind::Arrows5, 1) => ("↘", "Yellow Down-Right Arrow", 0xFFF0_AD4E),
        (IconSetKind::Arrows5, 2) => ("→", "Yellow Side Arrow", 0xFFF0_AD4E),
        (IconSetKind::Arrows5, 3) => ("↗", "Yellow Up-Right Arrow", 0xFFF0_AD4E),
        (IconSetKind::Arrows5, _) => ("↑", "Green Up Arrow", 0xFF5C_B85C),

        (IconSetKind::Arrows5Gray, 0) => ("↓", "Gray Down Arrow", 0xFF80_8080),
        (IconSetKind::Arrows5Gray, 1) => ("↘", "Gray Down-Right Arrow", 0xFF80_8080),
        (IconSetKind::Arrows5Gray, 2) => ("→", "Gray Side Arrow", 0xFF80_8080),
        (IconSetKind::Arrows5Gray, 3) => ("↗", "Gray Up-Right Arrow", 0xFF80_8080),
        (IconSetKind::Arrows5Gray, _) => ("↑", "Gray Up Arrow", 0xFF80_8080),

        (IconSetKind::Rating5, 0) => (" ", "0 Bars Rating", 0xFFC0_C0C0),
        (IconSetKind::Rating5, 1) => ("▁", "1 Bar Rating", 0xFF44_72C4),
        (IconSetKind::Rating5, 2) => ("▃", "2 Bars Rating", 0xFF44_72C4),
        (IconSetKind::Rating5, 3) => ("▅", "3 Bars Rating", 0xFF44_72C4),
        (IconSetKind::Rating5, _) => ("▇", "4 Bars Rating", 0xFF44_72C4),

        (IconSetKind::Quarters5, 0) => ("○", "Empty Circle", 0xFF33_3333),
        (IconSetKind::Quarters5, 1) => ("◔", "1 Quarter Circle", 0xFF33_3333),
        (IconSetKind::Quarters5, 2) => ("◑", "Half Circle", 0xFF33_3333),
        (IconSetKind::Quarters5, 3) => ("◕", "3 Quarters Circle", 0xFF33_3333),
        (IconSetKind::Quarters5, _) => ("●", "Full Circle", 0xFF33_3333),

        (IconSetKind::Boxes5, 0) => ("▫", "0 Filled Boxes", 0xFF44_72C4),
        (IconSetKind::Boxes5, 1) => ("◱", "1 Filled Box", 0xFF44_72C4),
        (IconSetKind::Boxes5, 2) => ("◧", "2 Filled Boxes", 0xFF44_72C4),
        (IconSetKind::Boxes5, 3) => ("◩", "3 Filled Boxes", 0xFF44_72C4),
        (IconSetKind::Boxes5, _) => ("◼", "4 Filled Boxes", 0xFF44_72C4),

        (IconSetKind::NoIcons, _) => return None,
    };
    Some(IconGlyphDescriptor {
        set,
        icon_id,
        glyph,
        label,
        accent_argb,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomCfIcon {
    pub icon_set: IconSetKind,
    pub icon_id: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconSetSpec {
    pub set: IconSetKind,
    pub cfvos: Vec<Cfvo>,
    pub show_value: bool,
    pub reverse: bool,
    pub custom_icons: Vec<CustomCfIcon>,
}

impl IconSetSpec {
    pub fn default_for(set: IconSetKind) -> Self {
        let arity = icon_set_arity(set).max(3) as usize;
        let mut cfvos = Vec::with_capacity(arity);
        for i in 0..arity {
            let pct = ((i * 100) as f64 / (arity as f64)).round() as u32;
            cfvos.push(Cfvo::percent(pct.to_string()));
        }
        Self {
            set,
            cfvos,
            show_value: true,
            reverse: false,
            custom_icons: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedCfIcon {
    pub bucket_index: u8,
    pub icon_set: IconSetKind,
    pub icon_id: u8,
    pub glyph: &'static str,
    pub label: &'static str,
    pub accent_argb: u32,
    pub show_value: bool,
}

/// Resolves an icon bucket (`0..N-1`) given numeric `value` and pre-evaluated thresholds `(threshold, gte)` for `cfvos[0..N]`.
/// Note ECMA-376 §18.3.1.49: `cfvos[0]` defines the bottom bucket floor (always fallback bucket `0`),
/// while `cfvos[1..N]` define ascending cutoffs for buckets `1..N-1`.
pub fn resolve_icon_set_cell(
    value: f64,
    spec: &IconSetSpec,
    thresholds_with_gte: &[(f64, bool)],
) -> Option<ResolvedCfIcon> {
    if !value.is_finite() {
        return None;
    }
    let arity = if !spec.custom_icons.is_empty() {
        spec.custom_icons.len()
    } else {
        icon_set_arity(spec.set) as usize
    };
    if arity == 0 {
        return None;
    }

    let mut bucket = 0usize;
    for idx in (1..arity.min(thresholds_with_gte.len())).rev() {
        let (thresh, gte) = thresholds_with_gte[idx];
        let matched = if gte { value >= thresh } else { value > thresh };
        if matched {
            bucket = idx;
            break;
        }
    }

    if !spec.custom_icons.is_empty() {
        let custom = spec.custom_icons.get(bucket)?;
        if custom.icon_set == IconSetKind::NoIcons {
            return None;
        }
        let cid = custom.icon_id?;
        let desc = icon_descriptor(custom.icon_set, cid)?;
        return Some(ResolvedCfIcon {
            bucket_index: bucket as u8,
            icon_set: desc.set,
            icon_id: desc.icon_id,
            glyph: desc.glyph,
            label: desc.label,
            accent_argb: desc.accent_argb,
            show_value: spec.show_value,
        });
    }

    let icon_id = if spec.reverse {
        (arity - 1 - bucket) as u8
    } else {
        bucket as u8
    };
    let desc = icon_descriptor(spec.set, icon_id)?;
    Some(ResolvedCfIcon {
        bucket_index: bucket as u8,
        icon_set: desc.set,
        icon_id: desc.icon_id,
        glyph: desc.glyph,
        label: desc.label,
        accent_argb: desc.accent_argb,
        show_value: spec.show_value,
    })
}
