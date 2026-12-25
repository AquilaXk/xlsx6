use super::*;

// ---------------------------------------------------------------------------
// Hangul canonical Jamo decomposition & KS X 1001 sorting
// ---------------------------------------------------------------------------

/// Unicode Hangul syllable base (`가`, U+AC00).
pub const HANGUL_S_BASE: u32 = 0xAC00;
/// Unicode Hangul syllable end (`힣`, U+D7A3).
pub const HANGUL_S_END: u32 = 0xD7A3;
/// Unicode Hangul leading consonant (Choseong) base (`ᄀ`, U+1100).
pub const HANGUL_L_BASE: u32 = 0x1100;
/// Unicode Hangul medial vowel (Jungseong) base (`ᅡ`, U+1161).
pub const HANGUL_V_BASE: u32 = 0x1161;
/// Unicode Hangul trailing consonant (Jongseong) base (`ᆨ` - 1, U+11A7).
pub const HANGUL_T_BASE: u32 = 0x11A7;
pub const HANGUL_L_COUNT: u32 = 19;
pub const HANGUL_V_COUNT: u32 = 21;
pub const HANGUL_T_COUNT: u32 = 28;
pub const HANGUL_N_COUNT: u32 = HANGUL_V_COUNT * HANGUL_T_COUNT; // 588
pub const HANGUL_S_COUNT: u32 = HANGUL_L_COUNT * HANGUL_N_COUNT; // 11,172

/// Decomposed canonical Hangul syllable components in standard KS X 1001 / Unicode order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HangulDecomposition {
    /// Leading consonant (Choseong) index `0..19` (`ㄱ..ㅎ`).
    pub lead: u8,
    /// Medial vowel (Jungseong) index `0..21` (`ㅏ..ㅣ`).
    pub vowel: u8,
    /// Optional trailing consonant (Jongseong) index `1..28` (`None` if no 받침).
    pub trail: Option<u8>,
}

impl HangulDecomposition {
    /// Converts this decomposition into Unicode canonical Jamo characters (`U+1100..U+11FF`).
    pub fn to_jamo_chars(self) -> (char, char, Option<char>) {
        let l = char::from_u32(HANGUL_L_BASE + self.lead as u32).unwrap_or('\u{1100}');
        let v = char::from_u32(HANGUL_V_BASE + self.vowel as u32).unwrap_or('\u{1161}');
        let t = self
            .trail
            .and_then(|idx| char::from_u32(HANGUL_T_BASE + idx as u32));
        (l, v, t)
    }

    /// Recomposes back into a precomposed Unicode Hangul syllable (`U+AC00..=U+D7A3`).
    pub fn compose(self) -> Option<char> {
        if (self.lead as u32) >= HANGUL_L_COUNT || (self.vowel as u32) >= HANGUL_V_COUNT {
            return None;
        }
        let t_idx = match self.trail {
            Some(t) if (t as u32) > 0 && (t as u32) < HANGUL_T_COUNT => t as u32,
            None => 0,
            _ => return None,
        };
        let cp = HANGUL_S_BASE
            + (self.lead as u32) * HANGUL_N_COUNT
            + (self.vowel as u32) * HANGUL_T_COUNT
            + t_idx;
        char::from_u32(cp)
    }
}

/// Decomposes a precomposed Hangul syllable (`U+AC00..=U+D7A3`) into `(L, V, Option<T>)`.
#[inline]
pub fn decompose_hangul_syllable(ch: char) -> Option<HangulDecomposition> {
    let cp = ch as u32;
    if !(HANGUL_S_BASE..=HANGUL_S_END).contains(&cp) {
        return None;
    }
    let s_index = cp - HANGUL_S_BASE;
    let lead = (s_index / HANGUL_N_COUNT) as u8;
    let vowel = ((s_index % HANGUL_N_COUNT) / HANGUL_T_COUNT) as u8;
    let t_index = (s_index % HANGUL_T_COUNT) as u8;
    Some(HangulDecomposition {
        lead,
        vowel,
        trail: if t_index == 0 { None } else { Some(t_index) },
    })
}

/// Recomposes canonical Hangul Jamo indices (`L: 0..19`, `V: 0..21`, `T: Option<1..28>`)
/// into a precomposed Hangul syllable.
#[inline]
pub fn compose_hangul_jamo(lead: u8, vowel: u8, trail: Option<u8>) -> Option<char> {
    HangulDecomposition { lead, vowel, trail }.compose()
}

/// Maps a Hangul syllable or compatibility consonant to its 19-entry Choseong initial-consonant
/// compatibility character (`'ㄱ'`, `'ㄲ'`, `'ㄴ'`, ..., `'ㅎ'`) for spreadsheet Korean grouping.
pub fn hangul_choseong_bucket(ch: char) -> Option<char> {
    const CHOSEONG_COMPAT: [char; 19] = [
        'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ',
        'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    if let Some(d) = decompose_hangul_syllable(ch) {
        return CHOSEONG_COMPAT.get(d.lead as usize).copied();
    }
    let cp = ch as u32;
    if (0x1100..=0x1112).contains(&cp) {
        return CHOSEONG_COMPAT.get((cp - 0x1100) as usize).copied();
    }
    if let Some(HangulJamoKind::Lead(l)) = map_compat_or_halfwidth_hangul(ch) {
        return CHOSEONG_COMPAT.get(l as usize).copied();
    }
    None
}

/// Classification of an individual Hangul Jamo unit (canonical, compatibility, or halfwidth).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HangulJamoKind {
    Lead(u8),
    Vowel(u8),
    Trail(u8),
}

/// Maps Hangul Compatibility Jamo (`U+3131..=U+3163`) and Halfwidth Hangul (`U+FFA1..=U+FFDC`)
/// into canonical KS X 1001 Jamo indices.
pub(super) fn map_compat_or_halfwidth_hangul(ch: char) -> Option<HangulJamoKind> {
    let cp = ch as u32;
    // Halfwidth Hangul (U+FFA1..=U+FFDC) maps linearly onto Compatibility Jamo (U+3131..=U+3163)
    // with three small gaps in the Unicode block.
    let compat_cp = match cp {
        0x3131..=0x3163 => cp,
        0xFFA1..=0xFFBE => 0x3131 + (cp - 0xFFA1),
        0xFFC2..=0xFFC7 => 0x314F + (cp - 0xFFC2),
        0xFFCA..=0xFFCF => 0x3155 + (cp - 0xFFCA),
        0xFFD2..=0xFFD7 => 0x315B + (cp - 0xFFD2),
        0xFFDA..=0xFFDC => 0x3161 + (cp - 0xFFDA),
        _ => return None,
    };

    match compat_cp {
        // Consonants in compatibility block U+3131..=U+314E
        0x3131 => Some(HangulJamoKind::Lead(0)),   // ㄱ
        0x3132 => Some(HangulJamoKind::Lead(1)),   // ㄲ
        0x3133 => Some(HangulJamoKind::Trail(3)),  // ㄳ
        0x3134 => Some(HangulJamoKind::Lead(2)),   // ㄴ
        0x3135 => Some(HangulJamoKind::Trail(5)),  // ㄵ
        0x3136 => Some(HangulJamoKind::Trail(6)),  // ㄶ
        0x3137 => Some(HangulJamoKind::Lead(3)),   // ㄷ
        0x3138 => Some(HangulJamoKind::Lead(4)),   // ㄸ
        0x3139 => Some(HangulJamoKind::Lead(5)),   // ㄹ
        0x313A => Some(HangulJamoKind::Trail(9)),  // ㄺ
        0x313B => Some(HangulJamoKind::Trail(10)), // ㄻ
        0x313C => Some(HangulJamoKind::Trail(11)), // ㄼ
        0x313D => Some(HangulJamoKind::Trail(12)), // ㄽ
        0x313E => Some(HangulJamoKind::Trail(13)), // ㄾ
        0x313F => Some(HangulJamoKind::Trail(14)), // ㄿ
        0x3140 => Some(HangulJamoKind::Trail(15)), // ㅀ
        0x3141 => Some(HangulJamoKind::Lead(6)),   // ㅁ
        0x3142 => Some(HangulJamoKind::Lead(7)),   // ㅂ
        0x3143 => Some(HangulJamoKind::Lead(8)),   // ㅃ
        0x3144 => Some(HangulJamoKind::Trail(18)), // ㅄ
        0x3145 => Some(HangulJamoKind::Lead(9)),   // ㅅ
        0x3146 => Some(HangulJamoKind::Lead(10)),  // ㅆ
        0x3147 => Some(HangulJamoKind::Lead(11)),  // ㅇ
        0x3148 => Some(HangulJamoKind::Lead(12)),  // ㅈ
        0x3149 => Some(HangulJamoKind::Lead(13)),  // ㅉ
        0x314A => Some(HangulJamoKind::Lead(14)),  // ㅊ
        0x314B => Some(HangulJamoKind::Lead(15)),  // ㅋ
        0x314C => Some(HangulJamoKind::Lead(16)),  // ㅌ
        0x314D => Some(HangulJamoKind::Lead(17)),  // ㅍ
        0x314E => Some(HangulJamoKind::Lead(18)),  // ㅎ
        // Vowels U+314F..=U+3163 map 1-to-1 to Jungseong 0..21
        0x314F..=0x3163 => Some(HangulJamoKind::Vowel((compat_cp - 0x314F) as u8)),
        _ => None,
    }
}

/// KS X 1001 Choseong primary weights (0..19 in standard South Korean alphabetical order:
/// ㄱ < ㄲ < ㄴ < ㄷ < ㄸ < ㄹ < ㅁ < ㅂ < ㅃ < ㅅ < ㅆ < ㅇ < ㅈ < ㅉ < ㅊ < ㅋ < ㅌ < ㅍ < ㅎ).
#[inline]
pub(super) const fn hangul_lead_primary(lead: u8) -> u16 {
    PRIMARY_HANGUL_L_BASE + (lead as u16) * 4
}

/// KS X 1001 Jungseong primary weights (0..21:
/// ㅏ < ㅐ < ㅑ < ㅒ < ㅓ < ㅔ < ㅕ < ㅖ < ㅗ < ㅘ < ㅙ < ㅚ < ㅛ < ㅜ < ㅝ < ㅞ < ㅟ < ㅠ < ㅡ < ㅢ < ㅣ).
#[inline]
pub(super) const fn hangul_vowel_primary(vowel: u8) -> u16 {
    PRIMARY_HANGUL_V_BASE + (vowel as u16) * 4
}

/// KS X 1001 Jongseong primary weights (1..28:
/// ㄱ < ㄲ < ㄳ < ㄴ < ㄵ < ㄶ < ㄷ < ㄹ < ㄺ < ㄻ < ㄼ < ㄽ < ㄾ < ㄿ < ㅀ < ㅁ < ㅂ < ㅄ < ㅅ < ㅆ < ㅇ < ㅈ < ㅊ < ㅋ < ㅌ < ㅍ < ㅎ).
/// Note: syllables with no Jongseong naturally sort before syllables with Jongseong because
/// `PRIMARY_HANGUL_L_BASE` / end-of-string is less than or ordered consistently via explicit
/// no-trail sentinel `PRIMARY_HANGUL_T_BASE` (weight 0).
#[inline]
pub(super) const fn hangul_trail_primary(trail: u8) -> u16 {
    PRIMARY_HANGUL_T_BASE + (trail as u16) * 4
}

// ---------------------------------------------------------------------------
// Japanese Hiragana / Katakana / Halfwidth Kana & Gojuon (JIS X 4061)
// ---------------------------------------------------------------------------

/// Vowel row (`a/i/u/e/o`) used to resolve contextual chouonpu (`ー`, U+30FC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum KanaVowelRow {
    None = 0,
    A = 1,
    I = 2,
    U = 3,
    E = 4,
    O = 5,
}

/// Complete Gojuon descriptor for a Japanese kana character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct KanaInfo {
    /// Base Gojuon primary index (`1..=52`), shared by Hiragana, Katakana, voiced, and small forms.
    pub(super) gojuon_index: u8,
    /// Secondary voicing weight (`SEC_KANA_SEION`, `SEC_KANA_DAKUON`, `SEC_KANA_HANDAKUON`).
    pub(super) voicing: u8,
    /// Tertiary script/size weight.
    pub(super) tertiary: u8,
    /// Vowel row for subsequent `ー` (chouonpu) prolongation.
    pub(super) vowel_row: KanaVowelRow,
}

/// Normalizes a Japanese string by fusing halfwidth Katakana (`U+FF66..=U+FF9F`) including
/// combining halfwidth dakuten (`ﾞ` U+FF9E) and handakuten (`ﾟ` U+FF9F) into standard fullwidth
/// Katakana, and folding fullwidth ASCII digits/letters if requested.
pub fn normalize_japanese_halfwidth_kana(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(full) = halfwidth_kana_to_fullwidth(ch) {
            if i + 1 < chars.len() {
                let next = chars[i + 1];
                if next == '\u{FF9E}' {
                    if let Some(voiced) = apply_dakuten_fullwidth(full) {
                        out.push(voiced);
                        i += 2;
                        continue;
                    }
                } else if next == '\u{FF9F}' {
                    if let Some(semi) = apply_handakuten_fullwidth(full) {
                        out.push(semi);
                        i += 2;
                        continue;
                    }
                }
            }
            out.push(full);
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// Maps a halfwidth Katakana codepoint (`U+FF65..=U+FF9F`) to its fullwidth Katakana counterpart.
pub(super) fn halfwidth_kana_to_fullwidth(ch: char) -> Option<char> {
    match ch {
        '\u{FF65}' => Some('・'),
        '\u{FF66}' => Some('ヲ'),
        '\u{FF67}' => Some('ァ'),
        '\u{FF68}' => Some('ィ'),
        '\u{FF69}' => Some('ゥ'),
        '\u{FF6A}' => Some('ェ'),
        '\u{FF6B}' => Some('ォ'),
        '\u{FF6C}' => Some('ャ'),
        '\u{FF6D}' => Some('ュ'),
        '\u{FF6E}' => Some('ョ'),
        '\u{FF6F}' => Some('ッ'),
        '\u{FF70}' => Some('ー'),
        '\u{FF71}' => Some('ア'),
        '\u{FF72}' => Some('イ'),
        '\u{FF73}' => Some('ウ'),
        '\u{FF74}' => Some('エ'),
        '\u{FF75}' => Some('オ'),
        '\u{FF76}' => Some('カ'),
        '\u{FF77}' => Some('キ'),
        '\u{FF78}' => Some('ク'),
        '\u{FF79}' => Some('ケ'),
        '\u{FF7A}' => Some('コ'),
        '\u{FF7B}' => Some('サ'),
        '\u{FF7C}' => Some('シ'),
        '\u{FF7D}' => Some('ス'),
        '\u{FF7E}' => Some('セ'),
        '\u{FF7F}' => Some('ソ'),
        '\u{FF80}' => Some('タ'),
        '\u{FF81}' => Some('チ'),
        '\u{FF82}' => Some('ツ'),
        '\u{FF83}' => Some('テ'),
        '\u{FF84}' => Some('ト'),
        '\u{FF85}' => Some('ナ'),
        '\u{FF86}' => Some('ニ'),
        '\u{FF87}' => Some('ヌ'),
        '\u{FF88}' => Some('ネ'),
        '\u{FF89}' => Some('ノ'),
        '\u{FF8A}' => Some('ハ'),
        '\u{FF8B}' => Some('ヒ'),
        '\u{FF8C}' => Some('フ'),
        '\u{FF8D}' => Some('ヘ'),
        '\u{FF8E}' => Some('ホ'),
        '\u{FF8F}' => Some('マ'),
        '\u{FF90}' => Some('ミ'),
        '\u{FF91}' => Some('ム'),
        '\u{FF92}' => Some('メ'),
        '\u{FF93}' => Some('モ'),
        '\u{FF94}' => Some('ヤ'),
        '\u{FF95}' => Some('ユ'),
        '\u{FF96}' => Some('ヨ'),
        '\u{FF97}' => Some('ラ'),
        '\u{FF98}' => Some('リ'),
        '\u{FF99}' => Some('ル'),
        '\u{FF9A}' => Some('レ'),
        '\u{FF9B}' => Some('ロ'),
        '\u{FF9C}' => Some('ワ'),
        '\u{FF9D}' => Some('ン'),
        '\u{FF9E}' => Some('\u{3099}'), // combining dakuten
        '\u{FF9F}' => Some('\u{309A}'), // combining handakuten
        _ => None,
    }
}

/// Applies dakuten voicing to a fullwidth Katakana character (`カ -> ガ`, `ウ -> ヴ`, etc.).
pub(super) fn apply_dakuten_fullwidth(ch: char) -> Option<char> {
    match ch {
        'カ' => Some('ガ'),
        'キ' => Some('ギ'),
        'ク' => Some('グ'),
        'ケ' => Some('ゲ'),
        'コ' => Some('ゴ'),
        'サ' => Some('ザ'),
        'シ' => Some('ジ'),
        'ス' => Some('ズ'),
        'セ' => Some('ゼ'),
        'ソ' => Some('ゾ'),
        'タ' => Some('ダ'),
        'チ' => Some('ヂ'),
        'ツ' => Some('ヅ'),
        'テ' => Some('デ'),
        'ト' => Some('ド'),
        'ハ' => Some('バ'),
        'ヒ' => Some('ビ'),
        'フ' => Some('ブ'),
        'ヘ' => Some('ベ'),
        'ホ' => Some('ボ'),
        'ウ' => Some('ヴ'),
        'ワ' => Some('ヷ'),
        'ヰ' => Some('ヸ'),
        'ヱ' => Some('ヹ'),
        'ヲ' => Some('ヺ'),
        _ => None,
    }
}

/// Applies handakuten semi-voicing to a fullwidth Katakana character (`ハ..ホ -> パ..ポ`).
pub(super) fn apply_handakuten_fullwidth(ch: char) -> Option<char> {
    match ch {
        'ハ' => Some('パ'),
        'ヒ' => Some('ピ'),
        'フ' => Some('プ'),
        'ヘ' => Some('ペ'),
        'ホ' => Some('ポ'),
        _ => None,
    }
}

/// Looks up the Gojuon collation descriptor for a fullwidth Hiragana (`U+3041..=U+3096`)
/// or Katakana (`U+30A1..=U+30FA`) character.
pub(super) fn lookup_kana_gojuon(ch: char, is_halfwidth_origin: bool) -> Option<KanaInfo> {
    let cp = ch as u32;
    let (hira_cp, is_kata) = if (0x3041..=0x3096).contains(&cp) {
        (cp, false)
    } else if (0x30A1..=0x30F6).contains(&cp) {
        (cp - 0x60, true)
    } else if cp == 0x30F7 {
        // ヷ (va = wa + dakuten)
        return Some(KanaInfo {
            gojuon_index: 44,
            voicing: SEC_KANA_DAKUON,
            tertiary: if is_halfwidth_origin {
                TERT_KANA_HALF
            } else {
                TERT_KANA_KATA
            },
            vowel_row: KanaVowelRow::A,
        });
    } else if cp == 0x30F8 {
        // ヸ (wi + dakuten)
        return Some(KanaInfo {
            gojuon_index: 45,
            voicing: SEC_KANA_DAKUON,
            tertiary: TERT_KANA_KATA,
            vowel_row: KanaVowelRow::I,
        });
    } else if cp == 0x30F9 {
        // ヹ (we + dakuten)
        return Some(KanaInfo {
            gojuon_index: 46,
            voicing: SEC_KANA_DAKUON,
            tertiary: TERT_KANA_KATA,
            vowel_row: KanaVowelRow::E,
        });
    } else if cp == 0x30FA {
        // ヺ (wo + dakuten)
        return Some(KanaInfo {
            gojuon_index: 47,
            voicing: SEC_KANA_DAKUON,
            tertiary: if is_halfwidth_origin {
                TERT_KANA_HALF
            } else {
                TERT_KANA_KATA
            },
            vowel_row: KanaVowelRow::O,
        });
    } else {
        return None;
    };

    // Map canonical Hiragana codepoint `0x3041..=0x3096` to `(gojuon_index, voicing, is_small, vowel_row)`
    let (gojuon, voicing, is_small, vowel) = match hira_cp {
        // あ行 (1..=5)
        0x3041 => (1, SEC_KANA_SEION, true, KanaVowelRow::A), // ぁ
        0x3042 => (1, SEC_KANA_SEION, false, KanaVowelRow::A), // あ
        0x3043 => (2, SEC_KANA_SEION, true, KanaVowelRow::I), // ぃ
        0x3044 => (2, SEC_KANA_SEION, false, KanaVowelRow::I), // い
        0x3045 => (3, SEC_KANA_SEION, true, KanaVowelRow::U), // ぅ
        0x3046 => (3, SEC_KANA_SEION, false, KanaVowelRow::U), // う
        0x3047 => (4, SEC_KANA_SEION, true, KanaVowelRow::E), // ぇ
        0x3048 => (4, SEC_KANA_SEION, false, KanaVowelRow::E), // え
        0x3049 => (5, SEC_KANA_SEION, true, KanaVowelRow::O), // ぉ
        0x304A => (5, SEC_KANA_SEION, false, KanaVowelRow::O), // お
        // か行 (6..=10)
        0x304B => (6, SEC_KANA_SEION, false, KanaVowelRow::A), // か
        0x304C => (6, SEC_KANA_DAKUON, false, KanaVowelRow::A), // が
        0x304D => (7, SEC_KANA_SEION, false, KanaVowelRow::I), // き
        0x304E => (7, SEC_KANA_DAKUON, false, KanaVowelRow::I), // ぎ
        0x304F => (8, SEC_KANA_SEION, false, KanaVowelRow::U), // く
        0x3050 => (8, SEC_KANA_DAKUON, false, KanaVowelRow::U), // ぐ
        0x3051 => (9, SEC_KANA_SEION, false, KanaVowelRow::E), // け
        0x3052 => (9, SEC_KANA_DAKUON, false, KanaVowelRow::E), // げ
        0x3053 => (10, SEC_KANA_SEION, false, KanaVowelRow::O), // こ
        0x3054 => (10, SEC_KANA_DAKUON, false, KanaVowelRow::O), // ご
        // さ行 (11..=15)
        0x3055 => (11, SEC_KANA_SEION, false, KanaVowelRow::A), // さ
        0x3056 => (11, SEC_KANA_DAKUON, false, KanaVowelRow::A), // ざ
        0x3057 => (12, SEC_KANA_SEION, false, KanaVowelRow::I), // し
        0x3058 => (12, SEC_KANA_DAKUON, false, KanaVowelRow::I), // じ
        0x3059 => (13, SEC_KANA_SEION, false, KanaVowelRow::U), // す
        0x305A => (13, SEC_KANA_DAKUON, false, KanaVowelRow::U), // ず
        0x305B => (14, SEC_KANA_SEION, false, KanaVowelRow::E), // せ
        0x305C => (14, SEC_KANA_DAKUON, false, KanaVowelRow::E), // ぜ
        0x305D => (15, SEC_KANA_SEION, false, KanaVowelRow::O), // そ
        0x305E => (15, SEC_KANA_DAKUON, false, KanaVowelRow::O), // ぞ
        // た行 (16..=20)
        0x305F => (16, SEC_KANA_SEION, false, KanaVowelRow::A), // た
        0x3060 => (16, SEC_KANA_DAKUON, false, KanaVowelRow::A), // だ
        0x3061 => (17, SEC_KANA_SEION, false, KanaVowelRow::I), // ち
        0x3062 => (17, SEC_KANA_DAKUON, false, KanaVowelRow::I), // ぢ
        0x3063 => (18, SEC_KANA_SEION, true, KanaVowelRow::U),  // っ
        0x3064 => (18, SEC_KANA_SEION, false, KanaVowelRow::U), // つ
        0x3065 => (18, SEC_KANA_DAKUON, false, KanaVowelRow::U), // づ
        0x3066 => (19, SEC_KANA_SEION, false, KanaVowelRow::E), // て
        0x3067 => (19, SEC_KANA_DAKUON, false, KanaVowelRow::E), // で
        0x3068 => (20, SEC_KANA_SEION, false, KanaVowelRow::O), // と
        0x3069 => (20, SEC_KANA_DAKUON, false, KanaVowelRow::O), // ど
        // な行 (21..=25)
        0x306A => (21, SEC_KANA_SEION, false, KanaVowelRow::A), // な
        0x306B => (22, SEC_KANA_SEION, false, KanaVowelRow::I), // に
        0x306C => (23, SEC_KANA_SEION, false, KanaVowelRow::U), // ぬ
        0x306D => (24, SEC_KANA_SEION, false, KanaVowelRow::E), // ね
        0x306E => (25, SEC_KANA_SEION, false, KanaVowelRow::O), // の
        // は行 (26..=30)
        0x306F => (26, SEC_KANA_SEION, false, KanaVowelRow::A), // は
        0x3070 => (26, SEC_KANA_DAKUON, false, KanaVowelRow::A), // ば
        0x3071 => (26, SEC_KANA_HANDAKUON, false, KanaVowelRow::A), // ぱ
        0x3072 => (27, SEC_KANA_SEION, false, KanaVowelRow::I), // ひ
        0x3073 => (27, SEC_KANA_DAKUON, false, KanaVowelRow::I), // び
        0x3074 => (27, SEC_KANA_HANDAKUON, false, KanaVowelRow::I), // ぴ
        0x3075 => (28, SEC_KANA_SEION, false, KanaVowelRow::U), // ふ
        0x3076 => (28, SEC_KANA_DAKUON, false, KanaVowelRow::U), // ぶ
        0x3077 => (28, SEC_KANA_HANDAKUON, false, KanaVowelRow::U), // ぷ
        0x3078 => (29, SEC_KANA_SEION, false, KanaVowelRow::E), // へ
        0x3079 => (29, SEC_KANA_DAKUON, false, KanaVowelRow::E), // べ
        0x307A => (29, SEC_KANA_HANDAKUON, false, KanaVowelRow::E), // ぺ
        0x307B => (30, SEC_KANA_SEION, false, KanaVowelRow::O), // ほ
        0x307C => (30, SEC_KANA_DAKUON, false, KanaVowelRow::O), // ぼ
        0x307D => (30, SEC_KANA_HANDAKUON, false, KanaVowelRow::O), // ぽ
        // ま行 (31..=35)
        0x307E => (31, SEC_KANA_SEION, false, KanaVowelRow::A), // ま
        0x307F => (32, SEC_KANA_SEION, false, KanaVowelRow::I), // み
        0x3080 => (33, SEC_KANA_SEION, false, KanaVowelRow::U), // む
        0x3081 => (34, SEC_KANA_SEION, false, KanaVowelRow::E), // め
        0x3082 => (35, SEC_KANA_SEION, false, KanaVowelRow::O), // も
        // や行 (36..=38)
        0x3083 => (36, SEC_KANA_SEION, true, KanaVowelRow::A), // ゃ
        0x3084 => (36, SEC_KANA_SEION, false, KanaVowelRow::A), // や
        0x3085 => (37, SEC_KANA_SEION, true, KanaVowelRow::U), // ゅ
        0x3086 => (37, SEC_KANA_SEION, false, KanaVowelRow::U), // ゆ
        0x3087 => (38, SEC_KANA_SEION, true, KanaVowelRow::O), // ょ
        0x3088 => (38, SEC_KANA_SEION, false, KanaVowelRow::O), // よ
        // ら行 (39..=43)
        0x3089 => (39, SEC_KANA_SEION, false, KanaVowelRow::A), // ら
        0x308A => (40, SEC_KANA_SEION, false, KanaVowelRow::I), // り
        0x308B => (41, SEC_KANA_SEION, false, KanaVowelRow::U), // る
        0x308C => (42, SEC_KANA_SEION, false, KanaVowelRow::E), // れ
        0x308D => (43, SEC_KANA_SEION, false, KanaVowelRow::O), // ろ
        // わ行 (44..=47)
        0x308E => (44, SEC_KANA_SEION, true, KanaVowelRow::A), // ゎ
        0x308F => (44, SEC_KANA_SEION, false, KanaVowelRow::A), // わ
        0x3090 => (45, SEC_KANA_SEION, false, KanaVowelRow::I), // ゐ
        0x3091 => (46, SEC_KANA_SEION, false, KanaVowelRow::E), // ゑ
        0x3092 => (47, SEC_KANA_SEION, false, KanaVowelRow::O), // を
        // ん (48)
        0x3093 => (48, SEC_KANA_SEION, false, KanaVowelRow::None), // ん
        // ゔ, ゕ, ゖ
        0x3094 => (3, SEC_KANA_DAKUON, false, KanaVowelRow::U), // ゔ/ヴ
        0x3095 => (6, SEC_KANA_SEION, true, KanaVowelRow::A),   // ゕ/ヵ
        0x3096 => (9, SEC_KANA_SEION, true, KanaVowelRow::E),   // ゖ/ヶ
        _ => return None,
    };

    let tertiary = if is_halfwidth_origin {
        if is_small {
            TERT_KANA_HALF_SMALL
        } else {
            TERT_KANA_HALF
        }
    } else if is_kata {
        if is_small {
            TERT_KANA_KATA_SMALL
        } else {
            TERT_KANA_KATA
        }
    } else if is_small {
        TERT_KANA_HIRA_SMALL
    } else {
        TERT_KANA_HIRA
    };

    Some(KanaInfo {
        gojuon_index: gojuon,
        voicing,
        tertiary,
        vowel_row: vowel,
    })
}

#[inline]
pub(super) const fn vowel_row_to_gojuon(row: KanaVowelRow) -> Option<u8> {
    match row {
        KanaVowelRow::A => Some(1),
        KanaVowelRow::I => Some(2),
        KanaVowelRow::U => Some(3),
        KanaVowelRow::E => Some(4),
        KanaVowelRow::O => Some(5),
        KanaVowelRow::None => None,
    }
}

// ---------------------------------------------------------------------------
// Latin diacritic folding & ligature decomposition
// ---------------------------------------------------------------------------

/// Decomposed Latin letter carrying base ASCII lowercase letter, secondary diacritic weight,
/// case flag, and optional second letter for ligatures (`æ`, `œ`, `ß`, `ﬁ`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LatinFold {
    pub(super) base1: u8,
    pub(super) base2: u8, // 0 if single character
    pub(super) base3: u8, // 0 unless 3-char ligature (ffi, ffl)
    pub(super) diacritic: u8,
    pub(super) is_upper: bool,
    pub(super) is_fullwidth: bool,
    /// Original codepoint preserved for locale-specific primary tailoring (`ñ`, `ä`, `ø`, `ł`, etc.).
    pub(super) orig_lower: char,
}

impl LatinFold {
    #[inline]
    pub(super) const fn single(base: u8, diacritic: u8, is_upper: bool, orig_lower: char) -> Self {
        Self {
            base1: base,
            base2: 0,
            base3: 0,
            diacritic,
            is_upper,
            is_fullwidth: false,
            orig_lower,
        }
    }

    #[inline]
    pub(super) const fn pair(
        b1: u8,
        b2: u8,
        diacritic: u8,
        is_upper: bool,
        orig_lower: char,
    ) -> Self {
        Self {
            base1: b1,
            base2: b2,
            base3: 0,
            diacritic,
            is_upper,
            is_fullwidth: false,
            orig_lower,
        }
    }

    #[inline]
    pub(super) const fn triple(b1: u8, b2: u8, b3: u8, is_upper: bool, orig_lower: char) -> Self {
        Self {
            base1: b1,
            base2: b2,
            base3: b3,
            diacritic: SEC_LIGATURE,
            is_upper,
            is_fullwidth: false,
            orig_lower,
        }
    }
}

/// Folds ASCII, Fullwidth ASCII, Latin-1 Supplement (`U+00C0..=U+00FF`), Latin Extended-A
/// (`U+0100..=U+017F`), selected Latin Extended-B/Additional letters, and common typographic
/// ligatures into `(base, diacritic, case)`.
pub(super) fn fold_latin_char(ch: char) -> Option<LatinFold> {
    let cp = ch as u32;
    if ch.is_ascii_lowercase() {
        return Some(LatinFold::single(cp as u8, SEC_NONE, false, ch));
    }
    if ch.is_ascii_uppercase() {
        let lower = (cp as u8) + 32;
        return Some(LatinFold::single(lower, SEC_NONE, true, lower as char));
    }
    // Fullwidth ASCII letters (U+FF21..=U+FF3A, U+FF41..=U+FF5A)
    if (0xFF21..=0xFF3A).contains(&cp) {
        let lower = (cp - 0xFF21 + b'a' as u32) as u8;
        let mut f = LatinFold::single(lower, SEC_NONE, true, lower as char);
        f.is_fullwidth = true;
        return Some(f);
    }
    if (0xFF41..=0xFF5A).contains(&cp) {
        let lower = (cp - 0xFF41 + b'a' as u32) as u8;
        let mut f = LatinFold::single(lower, SEC_NONE, false, lower as char);
        f.is_fullwidth = true;
        return Some(f);
    }

    match ch {
        // Latin-1 Supplement uppercase & lowercase
        'À' => Some(LatinFold::single(b'a', SEC_GRAVE, true, 'à')),
        'Á' => Some(LatinFold::single(b'a', SEC_ACUTE, true, 'á')),
        'Â' => Some(LatinFold::single(b'a', SEC_CIRCUMFLEX, true, 'â')),
        'Ã' => Some(LatinFold::single(b'a', SEC_TILDE, true, 'ã')),
        'Ä' => Some(LatinFold::single(b'a', SEC_DIAERESIS, true, 'ä')),
        'Å' => Some(LatinFold::single(b'a', SEC_RING, true, 'å')),
        'Æ' => Some(LatinFold::pair(b'a', b'e', SEC_LIGATURE, true, 'æ')),
        'Ç' => Some(LatinFold::single(b'c', SEC_CEDILLA, true, 'ç')),
        'È' => Some(LatinFold::single(b'e', SEC_GRAVE, true, 'è')),
        'É' => Some(LatinFold::single(b'e', SEC_ACUTE, true, 'é')),
        'Ê' => Some(LatinFold::single(b'e', SEC_CIRCUMFLEX, true, 'ê')),
        'Ë' => Some(LatinFold::single(b'e', SEC_DIAERESIS, true, 'ë')),
        'Ì' => Some(LatinFold::single(b'i', SEC_GRAVE, true, 'ì')),
        'Í' => Some(LatinFold::single(b'i', SEC_ACUTE, true, 'í')),
        'Î' => Some(LatinFold::single(b'i', SEC_CIRCUMFLEX, true, 'î')),
        'Ï' => Some(LatinFold::single(b'i', SEC_DIAERESIS, true, 'ï')),
        'Ð' => Some(LatinFold::single(b'd', SEC_STROKE, true, 'ð')),
        'Ñ' => Some(LatinFold::single(b'n', SEC_TILDE, true, 'ñ')),
        'Ò' => Some(LatinFold::single(b'o', SEC_GRAVE, true, 'ò')),
        'Ó' => Some(LatinFold::single(b'o', SEC_ACUTE, true, 'ó')),
        'Ô' => Some(LatinFold::single(b'o', SEC_CIRCUMFLEX, true, 'ô')),
        'Õ' => Some(LatinFold::single(b'o', SEC_TILDE, true, 'õ')),
        'Ö' => Some(LatinFold::single(b'o', SEC_DIAERESIS, true, 'ö')),
        'Ø' => Some(LatinFold::single(b'o', SEC_STROKE, true, 'ø')),
        'Ù' => Some(LatinFold::single(b'u', SEC_GRAVE, true, 'ù')),
        'Ú' => Some(LatinFold::single(b'u', SEC_ACUTE, true, 'ú')),
        'Û' => Some(LatinFold::single(b'u', SEC_CIRCUMFLEX, true, 'û')),
        'Ü' => Some(LatinFold::single(b'u', SEC_DIAERESIS, true, 'ü')),
        'Ý' => Some(LatinFold::single(b'y', SEC_ACUTE, true, 'ý')),
        'Þ' => Some(LatinFold::pair(b't', b'h', SEC_LIGATURE, true, 'þ')),
        'ß' => Some(LatinFold::pair(b's', b's', SEC_LIGATURE, false, 'ß')),
        'ẞ' => Some(LatinFold::pair(b's', b's', SEC_LIGATURE, true, 'ß')),
        'à' => Some(LatinFold::single(b'a', SEC_GRAVE, false, 'à')),
        'á' => Some(LatinFold::single(b'a', SEC_ACUTE, false, 'á')),
        'â' => Some(LatinFold::single(b'a', SEC_CIRCUMFLEX, false, 'â')),
        'ã' => Some(LatinFold::single(b'a', SEC_TILDE, false, 'ã')),
        'ä' => Some(LatinFold::single(b'a', SEC_DIAERESIS, false, 'ä')),
        'å' => Some(LatinFold::single(b'a', SEC_RING, false, 'å')),
        'æ' => Some(LatinFold::pair(b'a', b'e', SEC_LIGATURE, false, 'æ')),
        'ç' => Some(LatinFold::single(b'c', SEC_CEDILLA, false, 'ç')),
        'è' => Some(LatinFold::single(b'e', SEC_GRAVE, false, 'è')),
        'é' => Some(LatinFold::single(b'e', SEC_ACUTE, false, 'é')),
        'ê' => Some(LatinFold::single(b'e', SEC_CIRCUMFLEX, false, 'ê')),
        'ë' => Some(LatinFold::single(b'e', SEC_DIAERESIS, false, 'ë')),
        'ì' => Some(LatinFold::single(b'i', SEC_GRAVE, false, 'ì')),
        'í' => Some(LatinFold::single(b'i', SEC_ACUTE, false, 'í')),
        'î' => Some(LatinFold::single(b'i', SEC_CIRCUMFLEX, false, 'î')),
        'ï' => Some(LatinFold::single(b'i', SEC_DIAERESIS, false, 'ï')),
        'ð' => Some(LatinFold::single(b'd', SEC_STROKE, false, 'ð')),
        'ñ' => Some(LatinFold::single(b'n', SEC_TILDE, false, 'ñ')),
        'ò' => Some(LatinFold::single(b'o', SEC_GRAVE, false, 'ò')),
        'ó' => Some(LatinFold::single(b'o', SEC_ACUTE, false, 'ó')),
        'ô' => Some(LatinFold::single(b'o', SEC_CIRCUMFLEX, false, 'ô')),
        'õ' => Some(LatinFold::single(b'o', SEC_TILDE, false, 'õ')),
        'ö' => Some(LatinFold::single(b'o', SEC_DIAERESIS, false, 'ö')),
        'ø' => Some(LatinFold::single(b'o', SEC_STROKE, false, 'ø')),
        'ù' => Some(LatinFold::single(b'u', SEC_GRAVE, false, 'ù')),
        'ú' => Some(LatinFold::single(b'u', SEC_ACUTE, false, 'ú')),
        'û' => Some(LatinFold::single(b'u', SEC_CIRCUMFLEX, false, 'û')),
        'ü' => Some(LatinFold::single(b'u', SEC_DIAERESIS, false, 'ü')),
        'ý' => Some(LatinFold::single(b'y', SEC_ACUTE, false, 'ý')),
        'þ' => Some(LatinFold::pair(b't', b'h', SEC_LIGATURE, false, 'þ')),
        'ÿ' => Some(LatinFold::single(b'y', SEC_DIAERESIS, false, 'ÿ')),

        // Latin Extended-A (U+0100..=U+017F)
        'Ā' => Some(LatinFold::single(b'a', SEC_MACRON, true, 'ā')),
        'ā' => Some(LatinFold::single(b'a', SEC_MACRON, false, 'ā')),
        'Ă' => Some(LatinFold::single(b'a', SEC_BREVE, true, 'ă')),
        'ă' => Some(LatinFold::single(b'a', SEC_BREVE, false, 'ă')),
        'Ą' => Some(LatinFold::single(b'a', SEC_OGONEK, true, 'ą')),
        'ą' => Some(LatinFold::single(b'a', SEC_OGONEK, false, 'ą')),
        'Ć' => Some(LatinFold::single(b'c', SEC_ACUTE, true, 'ć')),
        'ć' => Some(LatinFold::single(b'c', SEC_ACUTE, false, 'ć')),
        'Ĉ' => Some(LatinFold::single(b'c', SEC_CIRCUMFLEX, true, 'ĉ')),
        'ĉ' => Some(LatinFold::single(b'c', SEC_CIRCUMFLEX, false, 'ĉ')),
        'Ċ' => Some(LatinFold::single(b'c', SEC_DOT_ABOVE, true, 'ċ')),
        'ċ' => Some(LatinFold::single(b'c', SEC_DOT_ABOVE, false, 'ċ')),
        'Č' => Some(LatinFold::single(b'c', SEC_CARON, true, 'č')),
        'č' => Some(LatinFold::single(b'c', SEC_CARON, false, 'č')),
        'Ď' => Some(LatinFold::single(b'd', SEC_CARON, true, 'ď')),
        'ď' => Some(LatinFold::single(b'd', SEC_CARON, false, 'ď')),
        'Đ' => Some(LatinFold::single(b'd', SEC_STROKE, true, 'đ')),
        'đ' => Some(LatinFold::single(b'd', SEC_STROKE, false, 'đ')),
        'Ē' => Some(LatinFold::single(b'e', SEC_MACRON, true, 'ē')),
        'ē' => Some(LatinFold::single(b'e', SEC_MACRON, false, 'ē')),
        'Ĕ' => Some(LatinFold::single(b'e', SEC_BREVE, true, 'ĕ')),
        'ĕ' => Some(LatinFold::single(b'e', SEC_BREVE, false, 'ĕ')),
        'Ė' => Some(LatinFold::single(b'e', SEC_DOT_ABOVE, true, 'ė')),
        'ė' => Some(LatinFold::single(b'e', SEC_DOT_ABOVE, false, 'ė')),
        'Ę' => Some(LatinFold::single(b'e', SEC_OGONEK, true, 'ę')),
        'ę' => Some(LatinFold::single(b'e', SEC_OGONEK, false, 'ę')),
        'Ě' => Some(LatinFold::single(b'e', SEC_CARON, true, 'ě')),
        'ě' => Some(LatinFold::single(b'e', SEC_CARON, false, 'ě')),
        'Ĝ' => Some(LatinFold::single(b'g', SEC_CIRCUMFLEX, true, 'ĝ')),
        'ĝ' => Some(LatinFold::single(b'g', SEC_CIRCUMFLEX, false, 'ĝ')),
        'Ğ' => Some(LatinFold::single(b'g', SEC_BREVE, true, 'ğ')),
        'ğ' => Some(LatinFold::single(b'g', SEC_BREVE, false, 'ğ')),
        'Ġ' => Some(LatinFold::single(b'g', SEC_DOT_ABOVE, true, 'ġ')),
        'ġ' => Some(LatinFold::single(b'g', SEC_DOT_ABOVE, false, 'ġ')),
        'Ģ' => Some(LatinFold::single(b'g', SEC_CEDILLA, true, 'ģ')),
        'ģ' => Some(LatinFold::single(b'g', SEC_CEDILLA, false, 'ģ')),
        'Ĥ' => Some(LatinFold::single(b'h', SEC_CIRCUMFLEX, true, 'ĥ')),
        'ĥ' => Some(LatinFold::single(b'h', SEC_CIRCUMFLEX, false, 'ĥ')),
        'Ħ' => Some(LatinFold::single(b'h', SEC_STROKE, true, 'ħ')),
        'ħ' => Some(LatinFold::single(b'h', SEC_STROKE, false, 'ħ')),
        'Ĩ' => Some(LatinFold::single(b'i', SEC_TILDE, true, 'ĩ')),
        'ĩ' => Some(LatinFold::single(b'i', SEC_TILDE, false, 'ĩ')),
        'Ī' => Some(LatinFold::single(b'i', SEC_MACRON, true, 'ī')),
        'ī' => Some(LatinFold::single(b'i', SEC_MACRON, false, 'ī')),
        'Ĭ' => Some(LatinFold::single(b'i', SEC_BREVE, true, 'ĭ')),
        'ĭ' => Some(LatinFold::single(b'i', SEC_BREVE, false, 'ĭ')),
        'Į' => Some(LatinFold::single(b'i', SEC_OGONEK, true, 'į')),
        'į' => Some(LatinFold::single(b'i', SEC_OGONEK, false, 'į')),
        'İ' => Some(LatinFold::single(b'i', SEC_DOT_ABOVE, true, 'İ')),
        'ı' => Some(LatinFold::single(b'i', SEC_DOTLESS, false, 'ı')),
        'Ĳ' => Some(LatinFold::pair(b'i', b'j', SEC_LIGATURE, true, 'ĳ')),
        'ĳ' => Some(LatinFold::pair(b'i', b'j', SEC_LIGATURE, false, 'ĳ')),
        'Ĵ' => Some(LatinFold::single(b'j', SEC_CIRCUMFLEX, true, 'ĵ')),
        'ĵ' => Some(LatinFold::single(b'j', SEC_CIRCUMFLEX, false, 'ĵ')),
        'Ķ' => Some(LatinFold::single(b'k', SEC_CEDILLA, true, 'ķ')),
        'ķ' => Some(LatinFold::single(b'k', SEC_CEDILLA, false, 'ķ')),
        'Ĺ' => Some(LatinFold::single(b'l', SEC_ACUTE, true, 'ĺ')),
        'ĺ' => Some(LatinFold::single(b'l', SEC_ACUTE, false, 'ĺ')),
        'Ļ' => Some(LatinFold::single(b'l', SEC_CEDILLA, true, 'ļ')),
        'ļ' => Some(LatinFold::single(b'l', SEC_CEDILLA, false, 'ļ')),
        'Ľ' => Some(LatinFold::single(b'l', SEC_CARON, true, 'ľ')),
        'ľ' => Some(LatinFold::single(b'l', SEC_CARON, false, 'ľ')),
        'Ŀ' => Some(LatinFold::single(b'l', SEC_DOT_ABOVE, true, 'ŀ')),
        'ŀ' => Some(LatinFold::single(b'l', SEC_DOT_ABOVE, false, 'ŀ')),
        'Ł' => Some(LatinFold::single(b'l', SEC_STROKE, true, 'ł')),
        'ł' => Some(LatinFold::single(b'l', SEC_STROKE, false, 'ł')),
        'Ń' => Some(LatinFold::single(b'n', SEC_ACUTE, true, 'ń')),
        'ń' => Some(LatinFold::single(b'n', SEC_ACUTE, false, 'ń')),
        'Ņ' => Some(LatinFold::single(b'n', SEC_CEDILLA, true, 'ņ')),
        'ņ' => Some(LatinFold::single(b'n', SEC_CEDILLA, false, 'ņ')),
        'Ň' => Some(LatinFold::single(b'n', SEC_CARON, true, 'ň')),
        'ň' => Some(LatinFold::single(b'n', SEC_CARON, false, 'ň')),
        'Ō' => Some(LatinFold::single(b'o', SEC_MACRON, true, 'ō')),
        'ō' => Some(LatinFold::single(b'o', SEC_MACRON, false, 'ō')),
        'Ŏ' => Some(LatinFold::single(b'o', SEC_BREVE, true, 'ŏ')),
        'ŏ' => Some(LatinFold::single(b'o', SEC_BREVE, false, 'ŏ')),
        'Ő' => Some(LatinFold::single(b'o', SEC_DOUBLE_ACUTE, true, 'ő')),
        'ő' => Some(LatinFold::single(b'o', SEC_DOUBLE_ACUTE, false, 'ő')),
        'Œ' => Some(LatinFold::pair(b'o', b'e', SEC_LIGATURE, true, 'œ')),
        'œ' => Some(LatinFold::pair(b'o', b'e', SEC_LIGATURE, false, 'œ')),
        'Ŕ' => Some(LatinFold::single(b'r', SEC_ACUTE, true, 'ŕ')),
        'ŕ' => Some(LatinFold::single(b'r', SEC_ACUTE, false, 'ŕ')),
        'Ŗ' => Some(LatinFold::single(b'r', SEC_CEDILLA, true, 'ŗ')),
        'ŗ' => Some(LatinFold::single(b'r', SEC_CEDILLA, false, 'ŗ')),
        'Ř' => Some(LatinFold::single(b'r', SEC_CARON, true, 'ř')),
        'ř' => Some(LatinFold::single(b'r', SEC_CARON, false, 'ř')),
        'Ś' => Some(LatinFold::single(b's', SEC_ACUTE, true, 'ś')),
        'ś' => Some(LatinFold::single(b's', SEC_ACUTE, false, 'ś')),
        'Ŝ' => Some(LatinFold::single(b's', SEC_CIRCUMFLEX, true, 'ŝ')),
        'ŝ' => Some(LatinFold::single(b's', SEC_CIRCUMFLEX, false, 'ŝ')),
        'Ş' => Some(LatinFold::single(b's', SEC_CEDILLA, true, 'ş')),
        'ş' => Some(LatinFold::single(b's', SEC_CEDILLA, false, 'ş')),
        'Š' => Some(LatinFold::single(b's', SEC_CARON, true, 'š')),
        'š' => Some(LatinFold::single(b's', SEC_CARON, false, 'š')),
        'Ţ' => Some(LatinFold::single(b't', SEC_CEDILLA, true, 'ţ')),
        'ţ' => Some(LatinFold::single(b't', SEC_CEDILLA, false, 'ţ')),
        'Ť' => Some(LatinFold::single(b't', SEC_CARON, true, 'ť')),
        'ť' => Some(LatinFold::single(b't', SEC_CARON, false, 'ť')),
        'Ŧ' => Some(LatinFold::single(b't', SEC_STROKE, true, 'ŧ')),
        'ŧ' => Some(LatinFold::single(b't', SEC_STROKE, false, 'ŧ')),
        'Ũ' => Some(LatinFold::single(b'u', SEC_TILDE, true, 'ũ')),
        'ũ' => Some(LatinFold::single(b'u', SEC_TILDE, false, 'ũ')),
        'Ū' => Some(LatinFold::single(b'u', SEC_MACRON, true, 'ū')),
        'ū' => Some(LatinFold::single(b'u', SEC_MACRON, false, 'ū')),
        'Ŭ' => Some(LatinFold::single(b'u', SEC_BREVE, true, 'ŭ')),
        'ŭ' => Some(LatinFold::single(b'u', SEC_BREVE, false, 'ŭ')),
        'Ů' => Some(LatinFold::single(b'u', SEC_RING, true, 'ů')),
        'ů' => Some(LatinFold::single(b'u', SEC_RING, false, 'ů')),
        'Ű' => Some(LatinFold::single(b'u', SEC_DOUBLE_ACUTE, true, 'ű')),
        'ű' => Some(LatinFold::single(b'u', SEC_DOUBLE_ACUTE, false, 'ű')),
        'Ų' => Some(LatinFold::single(b'u', SEC_OGONEK, true, 'ų')),
        'ų' => Some(LatinFold::single(b'u', SEC_OGONEK, false, 'ų')),
        'Ŵ' => Some(LatinFold::single(b'w', SEC_CIRCUMFLEX, true, 'ŵ')),
        'ŵ' => Some(LatinFold::single(b'w', SEC_CIRCUMFLEX, false, 'ŵ')),
        'Ŷ' => Some(LatinFold::single(b'y', SEC_CIRCUMFLEX, true, 'ŷ')),
        'ŷ' => Some(LatinFold::single(b'y', SEC_CIRCUMFLEX, false, 'ŷ')),
        'Ÿ' => Some(LatinFold::single(b'y', SEC_DIAERESIS, true, 'ÿ')),
        'Ź' => Some(LatinFold::single(b'z', SEC_ACUTE, true, 'ź')),
        'ź' => Some(LatinFold::single(b'z', SEC_ACUTE, false, 'ź')),
        'Ż' => Some(LatinFold::single(b'z', SEC_DOT_ABOVE, true, 'ż')),
        'ż' => Some(LatinFold::single(b'z', SEC_DOT_ABOVE, false, 'ż')),
        'Ž' => Some(LatinFold::single(b'z', SEC_CARON, true, 'ž')),
        'ž' => Some(LatinFold::single(b'z', SEC_CARON, false, 'ž')),

        // Romanian S/T with comma below & Vietnamese/Extended-B common letters
        'Ș' => Some(LatinFold::single(b's', SEC_CEDILLA, true, 'ș')),
        'ș' => Some(LatinFold::single(b's', SEC_CEDILLA, false, 'ș')),
        'Ț' => Some(LatinFold::single(b't', SEC_CEDILLA, true, 'ț')),
        'ț' => Some(LatinFold::single(b't', SEC_CEDILLA, false, 'ț')),
        'Ơ' => Some(LatinFold::single(b'o', SEC_COMBINED_EXTRA, true, 'ơ')),
        'ơ' => Some(LatinFold::single(b'o', SEC_COMBINED_EXTRA, false, 'ơ')),
        'Ư' => Some(LatinFold::single(b'u', SEC_COMBINED_EXTRA, true, 'ư')),
        'ư' => Some(LatinFold::single(b'u', SEC_COMBINED_EXTRA, false, 'ư')),

        // Typographic ligatures (U+FB00..=U+FB04)
        '\u{FB00}' => Some(LatinFold::pair(b'f', b'f', SEC_LIGATURE, false, '\u{FB00}')),
        '\u{FB01}' => Some(LatinFold::pair(b'f', b'i', SEC_LIGATURE, false, '\u{FB01}')),
        '\u{FB02}' => Some(LatinFold::pair(b'f', b'l', SEC_LIGATURE, false, '\u{FB02}')),
        '\u{FB03}' => Some(LatinFold::triple(b'f', b'f', b'i', false, '\u{FB03}')),
        '\u{FB04}' => Some(LatinFold::triple(b'f', b'f', b'l', false, '\u{FB04}')),
        _ => None,
    }
}

/// Maps Unicode Combining Diacritical Marks (`U+0300..=U+036F`) to a secondary weight so
/// NFD-decomposed strings (e.g. `'e' + '\u{0301}'`) match NFC precomposed strings (`'é'`).
pub(super) fn combining_diacritic_secondary(ch: char) -> Option<u8> {
    match ch {
        '\u{0300}' => Some(SEC_GRAVE),
        '\u{0301}' => Some(SEC_ACUTE),
        '\u{0302}' => Some(SEC_CIRCUMFLEX),
        '\u{0303}' => Some(SEC_TILDE),
        '\u{0304}' => Some(SEC_MACRON),
        '\u{0306}' => Some(SEC_BREVE),
        '\u{0307}' => Some(SEC_DOT_ABOVE),
        '\u{0308}' => Some(SEC_DIAERESIS),
        '\u{030A}' => Some(SEC_RING),
        '\u{030B}' => Some(SEC_DOUBLE_ACUTE),
        '\u{030C}' => Some(SEC_CARON),
        '\u{0327}' => Some(SEC_CEDILLA),
        '\u{0328}' => Some(SEC_OGONEK),
        '\u{0335}' | '\u{0336}' | '\u{0337}' | '\u{0338}' => Some(SEC_STROKE),
        '\u{0300}'..='\u{036F}' => Some(SEC_COMBINED_EXTRA),
        _ => None,
    }
}

/// Folds a string to its ASCII-base lowercase form by stripping Latin diacritics and
/// expanding common ligatures (useful for quick accent-insensitive indexing and display folding).
pub fn fold_latin_diacritics(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if combining_diacritic_secondary(ch).is_some() {
            continue;
        }
        if let Some(f) = fold_latin_char(ch) {
            out.push(f.base1 as char);
            if f.base2 != 0 {
                out.push(f.base2 as char);
            }
            if f.base3 != 0 {
                out.push(f.base3 as char);
            }
        } else if ch == '\u{3000}' {
            out.push(' ');
        } else if ('\u{FF10}'..='\u{FF19}').contains(&ch) {
            let d = (ch as u32 - 0xFF10 + b'0' as u32) as u8;
            out.push(d as char);
        } else {
            out.push(ch);
        }
    }
    out
}
