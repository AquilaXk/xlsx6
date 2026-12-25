#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FormatColor {
    pub color_index_1_to_56: u8,
    pub ooxml_indexed: u8,
    pub argb: u32,
    pub canonical_name: Option<&'static str>,
}

pub const LEGACY_56_COLOR_ARGB: [u32; 56] = [
    0xFF00_0000, // Color1  (OOXML indexed 8)  - Black
    0xFFFF_FFFF, // Color2  (OOXML indexed 9)  - White
    0xFFFF_0000, // Color3  (OOXML indexed 10) - Red
    0xFF00_FF00, // Color4  (OOXML indexed 11) - Green
    0xFF00_00FF, // Color5  (OOXML indexed 12) - Blue
    0xFFFF_FF00, // Color6  (OOXML indexed 13) - Yellow
    0xFFFF_00FF, // Color7  (OOXML indexed 14) - Magenta
    0xFF00_FFFF, // Color8  (OOXML indexed 15) - Cyan
    0xFF80_0000, // Color9  (OOXML indexed 16) - Dark Red
    0xFF00_8000, // Color10 (OOXML indexed 17) - Dark Green
    0xFF00_0080, // Color11 (OOXML indexed 18) - Dark Blue
    0xFF80_8000, // Color12 (OOXML indexed 19) - Olive
    0xFF80_0080, // Color13 (OOXML indexed 20) - Purple
    0xFF00_8080, // Color14 (OOXML indexed 21) - Teal
    0xFFC0_C0C0, // Color15 (OOXML indexed 22) - Silver
    0xFF80_8080, // Color16 (OOXML indexed 23) - Gray
    0xFF99_99FF, // Color17 (OOXML indexed 24) - Periwinkle
    0xFF99_3366, // Color18 (OOXML indexed 25) - Plum
    0xFFFF_FFCC, // Color19 (OOXML indexed 26) - Ivory
    0xFFCC_FFFF, // Color20 (OOXML indexed 27) - Lite Cyan
    0xFF66_0066, // Color21 (OOXML indexed 28) - Dark Purple
    0xFFFF_8080, // Color22 (OOXML indexed 29) - Coral
    0xFF00_66CC, // Color23 (OOXML indexed 30) - Ocean Blue
    0xFFCC_CCFF, // Color24 (OOXML indexed 31) - Ice Blue
    0xFF00_0080, // Color25 (OOXML indexed 32) - Navy
    0xFFFF_00FF, // Color26 (OOXML indexed 33) - Pink
    0xFFFF_FF00, // Color27 (OOXML indexed 34) - Yellow 2
    0xFF00_FFFF, // Color28 (OOXML indexed 35) - Turquoise 2
    0xFF80_0080, // Color29 (OOXML indexed 36) - Violet 2
    0xFF80_0000, // Color30 (OOXML indexed 37) - Dark Red 2
    0xFF00_8080, // Color31 (OOXML indexed 38) - Teal 2
    0xFF00_00FF, // Color32 (OOXML indexed 39) - Blue 2
    0xFF00_CCFF, // Color33 (OOXML indexed 40) - Sky Blue
    0xFFCC_FFFF, // Color34 (OOXML indexed 41) - Light Turquoise
    0xFFCC_FFCC, // Color35 (OOXML indexed 42) - Light Green
    0xFFFF_FF99, // Color36 (OOXML indexed 43) - Light Yellow
    0xFF99_CCFF, // Color37 (OOXML indexed 44) - Pale Blue
    0xFFFF_99CC, // Color38 (OOXML indexed 45) - Rose
    0xFFCC_99FF, // Color39 (OOXML indexed 46) - Lavender
    0xFFFF_CC99, // Color40 (OOXML indexed 47) - Tan
    0xFF33_66FF, // Color41 (OOXML indexed 48) - Light Blue
    0xFF33_CCCC, // Color42 (OOXML indexed 49) - Aqua
    0xFF99_CC00, // Color43 (OOXML indexed 50) - Lime
    0xFFFF_CC00, // Color44 (OOXML indexed 51) - Gold
    0xFFFF_9900, // Color45 (OOXML indexed 52) - Light Orange
    0xFFFF_6600, // Color46 (OOXML indexed 53) - Orange
    0xFF66_6699, // Color47 (OOXML indexed 54) - Blue-Gray
    0xFF96_9696, // Color48 (OOXML indexed 55) - Gray-40%
    0xFF00_3366, // Color49 (OOXML indexed 56) - Dark Teal
    0xFF33_9966, // Color50 (OOXML indexed 57) - Sea Green
    0xFF00_3300, // Color51 (OOXML indexed 58) - Dark Green 2
    0xFF33_3300, // Color52 (OOXML indexed 59) - Olive Green
    0xFF99_3300, // Color53 (OOXML indexed 60) - Brown
    0xFF99_3366, // Color54 (OOXML indexed 61) - Plum 2
    0xFF33_3399, // Color55 (OOXML indexed 62) - Indigo
    0xFF33_3333, // Color56 (OOXML indexed 63) - Gray-80%
];

pub fn indexed_palette_argb(idx: u8) -> u32 {
    match idx {
        0..=7 => LEGACY_56_COLOR_ARGB[idx as usize],
        8..=63 => LEGACY_56_COLOR_ARGB[(idx - 8) as usize],
        64 => 0xFF00_0000,
        65 => 0xFFFF_FFFF,
        _ => 0xFF00_0000,
    }
}

pub fn color_from_1_to_56(index_1_to_56: u8) -> Option<FormatColor> {
    if !(1..=56).contains(&index_1_to_56) {
        return None;
    }
    let argb = LEGACY_56_COLOR_ARGB[(index_1_to_56 - 1) as usize];
    let canonical_name = match index_1_to_56 {
        1 => Some("Black"),
        2 => Some("White"),
        3 => Some("Red"),
        4 => Some("Green"),
        5 => Some("Blue"),
        6 => Some("Yellow"),
        7 => Some("Magenta"),
        8 => Some("Cyan"),
        _ => None,
    };
    Some(FormatColor {
        color_index_1_to_56: index_1_to_56,
        ooxml_indexed: index_1_to_56 + 7,
        argb,
        canonical_name,
    })
}

pub fn parse_color_bracket_token(inner: &str) -> Option<FormatColor> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    match lower.as_str() {
        "black" | "검정" | "黒" | "schwarz" | "noir" | "negro" => return color_from_1_to_56(1),
        "white" | "흰색" | "하양" | "白" | "weiß" | "weiss" | "blanc" | "blanco" => {
            return color_from_1_to_56(2);
        }
        "red" | "빨강" | "적색" | "赤" | "rot" | "rouge" | "rojo" => {
            return color_from_1_to_56(3)
        }
        "green" | "녹색" | "초록" | "緑" | "grün" | "gruen" | "vert" | "verde" => {
            return color_from_1_to_56(4);
        }
        "blue" | "파랑" | "청색" | "青" | "blau" | "bleu" | "azul" => {
            return color_from_1_to_56(5)
        }
        "yellow" | "노랑" | "황색" | "黄" | "gelb" | "jaune" | "amarillo" => {
            return color_from_1_to_56(6);
        }
        "magenta" | "자홍" | "マゼンタ" | "자홍색" => return color_from_1_to_56(7),
        "cyan" | "청록" | "녹청" | "シアン" | "록청" => return color_from_1_to_56(8),
        _ => {}
    }

    let prefixes = ["color", "colour", "색", "색상", "色", "farbe", "couleur"];
    for prefix in prefixes {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let digits = rest.trim();
            if let Ok(idx) = digits.parse::<u8>() {
                return color_from_1_to_56(idx);
            }
        }
    }
    None
}

pub fn argb_to_rgb_hex(argb: u32) -> String {
    format!("#{:06X}", argb & 0x00FF_FFFF)
}

pub fn argb_to_argb_hex(argb: u32) -> String {
    format!("{:08X}", argb)
}

pub fn nearest_color_1_to_56(argb: u32) -> FormatColor {
    let tr = ((argb >> 16) & 0xFF) as i32;
    let tg = ((argb >> 8) & 0xFF) as i32;
    let tb = (argb & 0xFF) as i32;
    let mut best_idx = 1u8;
    let mut best_dist = i32::MAX;
    for i in 1..=56u8 {
        let c = LEGACY_56_COLOR_ARGB[(i - 1) as usize];
        let cr = ((c >> 16) & 0xFF) as i32;
        let cg = ((c >> 8) & 0xFF) as i32;
        let cb = (c & 0xFF) as i32;
        let dist = (tr - cr) * (tr - cr) + (tg - cg) * (tg - cg) + (tb - cb) * (tb - cb);
        if dist < best_dist {
            best_dist = dist;
            best_idx = i;
            if dist == 0 {
                break;
            }
        }
    }
    color_from_1_to_56(best_idx).unwrap_or(FormatColor {
        color_index_1_to_56: 1,
        ooxml_indexed: 8,
        argb: 0xFF00_0000,
        canonical_name: Some("Black"),
    })
}
