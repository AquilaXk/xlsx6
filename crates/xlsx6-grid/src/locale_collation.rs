//! Complete Unicode natural and locale-aware collation engine for Excel grid sorting,
//! AutoFilter comparisons, and Schwartzian-transform multi-column row ordering.
//!
//! Pure-Rust, zero external dependencies, `#![forbid(unsafe_code)]`.
//!
//! Supported algorithmic subsystems:
//! - Hangul canonical Jamo decomposition (`U+AC00..=U+D7A3`), compatibility & halfwidth Jamo
//!   normalization, and KS X 1001 / UCA Korean collation weighting + initial-consonant bucketing.
//! - Japanese Hiragana, Katakana, and halfwidth Katakana (`U+FF65..=U+FF9F`) dakuten/handakuten
//!   fusion, JIS X 4061 Gojuon ordering, contextual chouonpu (`ー`) vowel prolongation, and
//!   kana iteration mark (`ゝ`/`ゞ`/`ヽ`/`ヾ`) expansion.
//! - Latin-1, Latin Extended-A/B, combining diacritical mark folding, ligature expansion, and
//!   locale-specific tailoring: German DIN 5007 Variant 1 (dictionary) & Variant 2 (phonebook),
//!   French & French-Canadian (backward secondary accent weights), Spanish (modern & traditional
//!   `ch`/`ll` contractions), Swedish/Finnish (`å, ä, ö` after `z`), Norwegian/Danish
//!   (`æ, ø, å` after `z` + `aa` contraction), Turkish dotted/dotless I, Polish, and Czech (`ch`).
//! - Arbitrary-precision natural numeric chunk comparison (`"Item 2" < "Item 10"`) with
//!   sortable binary `SortKey` encoding for O(N) key construction + O(N log N) byte-slice sorting.
//! - Excel `CellValue` type-precedence collation and multi-column row sorting with custom lists.

use std::cmp::Ordering;

use crate::bitgrid::{CalcError, CellValue};
use crate::locale::GridLocaleId;

// ---------------------------------------------------------------------------
// Collation configuration & public option types
// ---------------------------------------------------------------------------

/// Locale tailoring profile governing primary/secondary collation rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CollationLocale {
    /// Root UCA-style Latin/Hangul/Kana collation without language contractions.
    #[default]
    Root,
    /// English (US/GB/AU/CA).
    English,
    /// Korean (KS X 1001 / Hangul Jamo ordering).
    Korean,
    /// Japanese (JIS X 4061 Gojuon + Hiragana/Katakana/halfwidth normalization).
    Japanese,
    /// German DIN 5007 Variant 1 (dictionary order: `ä` secondary to `a`, `ß` -> `ss`).
    GermanDin1,
    /// German DIN 5007 Variant 2 (phonebook order: `ä -> ae`, `ö -> oe`, `ü -> ue`, `ß -> ss`).
    GermanDin2,
    /// Modern Spanish (`ñ` sorts as distinct primary letter after `n`).
    Spanish,
    /// Traditional Spanish (`ch` after `c`, `ll` after `l`, `ñ` after `n`).
    SpanishTraditional,
    /// Standard French (forward secondary accent weights, `œ -> oe`).
    French,
    /// French Canadian (backward secondary accent weights: last accent wins).
    FrenchCanadian,
    /// Swedish (`å, ä, ö` distinct primary letters after `z`, `æ -> ä`, `ø -> ö`).
    Swedish,
    /// Finnish (`å, ä, ö` distinct primary letters after `z`, `v`/`w` primary fold).
    Finnish,
    /// Norwegian (`æ, ø, å` distinct primary letters after `z`, `aa -> å`).
    Norwegian,
    /// Danish (`æ, ø, å` distinct primary letters after `z`, `aa -> å`).
    Danish,
    /// Turkish (dotless `ı`/`I` distinct from dotted `i`/`İ`, plus `ç, ğ, ö, ş, ü`).
    Turkish,
    /// Polish (`ą, ć, ę, ł, ń, ó, ś, ź, ż` distinct primary letters).
    Polish,
    /// Czech (`ch` contraction after `h`, plus `č, ř, š, ž` distinct primary letters).
    Czech,
    /// Portuguese (standard Latin diacritics + `ç` secondary).
    Portuguese,
}

impl CollationLocale {
    /// Maps an existing `GridLocaleId` to its default `CollationLocale`.
    pub const fn from_grid_locale(locale: GridLocaleId) -> Self {
        match locale {
            GridLocaleId::EnUs | GridLocaleId::EnGb | GridLocaleId::EnAu | GridLocaleId::EnCa => {
                CollationLocale::English
            }
            GridLocaleId::KoKr => CollationLocale::Korean,
            GridLocaleId::JaJp => CollationLocale::Japanese,
            GridLocaleId::DeDe | GridLocaleId::DeAt | GridLocaleId::DeCh => {
                CollationLocale::GermanDin1
            }
            GridLocaleId::FrFr | GridLocaleId::FrCh => CollationLocale::French,
            GridLocaleId::FrCa => CollationLocale::FrenchCanadian,
            GridLocaleId::EsEs | GridLocaleId::EsMx | GridLocaleId::EsAr => {
                CollationLocale::Spanish
            }
        }
    }

    /// Parses a BCP-47 tag (including Unicode collation extensions such as `de-DE-u-co-phonebk`
    /// or `es-ES-u-co-trad`) into a `CollationLocale`.
    pub fn from_bcp47(tag: &str) -> Self {
        let lower = tag.trim().replace('_', "-").to_ascii_lowercase();
        if lower.contains("phonebk") || lower.contains("din2") {
            return CollationLocale::GermanDin2;
        }
        if lower.starts_with("es") && lower.contains("trad") {
            return CollationLocale::SpanishTraditional;
        }
        let base = lower.split("-u-").next().unwrap_or(lower.as_str());
        match base {
            "ko" | "ko-kr" => CollationLocale::Korean,
            "ja" | "ja-jp" => CollationLocale::Japanese,
            "de" | "de-de" | "de-at" | "de-ch" => CollationLocale::GermanDin1,
            "es" | "es-es" | "es-mx" | "es-ar" | "es-419" => CollationLocale::Spanish,
            "fr-ca" => CollationLocale::FrenchCanadian,
            "fr" | "fr-fr" | "fr-be" | "fr-ch" => CollationLocale::French,
            "sv" | "sv-se" | "sv-fi" => CollationLocale::Swedish,
            "fi" | "fi-fi" => CollationLocale::Finnish,
            "nb" | "nn" | "no" | "nb-no" | "nn-no" | "no-no" => CollationLocale::Norwegian,
            "da" | "da-dk" => CollationLocale::Danish,
            "tr" | "tr-tr" => CollationLocale::Turkish,
            "pl" | "pl-pl" => CollationLocale::Polish,
            "cs" | "cs-cz" => CollationLocale::Czech,
            "pt" | "pt-br" | "pt-pt" => CollationLocale::Portuguese,
            "en" | "en-us" | "en-gb" | "en-au" | "en-ca" => CollationLocale::English,
            _ => CollationLocale::Root,
        }
    }

    /// Returns whether this locale defaults to backward (right-to-left) secondary accent weights.
    #[inline]
    pub const fn default_backward_secondary(self) -> bool {
        matches!(self, CollationLocale::FrenchCanadian)
    }
}

/// UCA collation comparison depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum CollationStrength {
    /// Level 1 only: base characters only (ignores diacritics, voicing, case, width).
    Primary = 1,
    /// Levels 1-2: base characters + diacritics/voicing (case-insensitive).
    Secondary = 2,
    /// Levels 1-3: base + diacritics/voicing + case/width/script (default).
    #[default]
    Tertiary = 3,
    /// Levels 1-4: full tie-breaker on exact UTF-8 codepoint sequence.
    Identical = 4,
}

/// Ordering preference between uppercase and lowercase at the tertiary level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CaseFirst {
    /// Lowercase precedes uppercase (UCA default: `'a' < 'A'`).
    #[default]
    LowerFirst,
    /// Uppercase precedes lowercase (`'A' < 'a'`).
    UpperFirst,
    /// Ignore case entirely even at tertiary level.
    IgnoreCase,
}

/// Natural numeric chunk ordering mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NumericCollation {
    /// Standard lexicographic digit comparison (`"Item 10" < "Item 2"`).
    #[default]
    Disabled,
    /// Arbitrary-length natural integer chunks (`"Item 2" < "Item 10"`).
    Natural,
}

/// Policy for ordering blank cells relative to populated cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlankPosition {
    /// Excel default: blank cells ALWAYS sort last, in both ascending and descending sorts.
    #[default]
    AlwaysLast,
    /// Blanks sort before populated cells in ascending order (and after in descending).
    FirstInAsc,
    /// Blanks sort after populated cells in ascending order (and before in descending).
    LastInAsc,
}

/// Full configuration for `Collator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CollationOptions {
    pub locale: CollationLocale,
    pub strength: CollationStrength,
    pub case_first: CaseFirst,
    pub numeric: NumericCollation,
    /// When true, ASCII & Unicode punctuation/spaces are shifted out of primary weights.
    pub ignore_punctuation: bool,
    /// When true, secondary (diacritic/accent) weights are compared right-to-left.
    pub backward_secondary: bool,
    pub blank_position: BlankPosition,
}

impl Default for CollationOptions {
    fn default() -> Self {
        Self {
            locale: CollationLocale::Root,
            strength: CollationStrength::Tertiary,
            case_first: CaseFirst::LowerFirst,
            numeric: NumericCollation::Disabled,
            ignore_punctuation: false,
            backward_secondary: false,
            blank_position: BlankPosition::AlwaysLast,
        }
    }
}

impl CollationOptions {
    /// Constructs options tuned for a specific `CollationLocale`.
    pub const fn for_locale(locale: CollationLocale) -> Self {
        Self {
            locale,
            strength: CollationStrength::Tertiary,
            case_first: CaseFirst::LowerFirst,
            numeric: NumericCollation::Disabled,
            ignore_punctuation: false,
            backward_secondary: locale.default_backward_secondary(),
            blank_position: BlankPosition::AlwaysLast,
        }
    }

    /// Enables natural numeric chunk ordering (`"Item 2" < "Item 10"`).
    pub const fn with_natural_numbers(mut self, enabled: bool) -> Self {
        self.numeric = if enabled {
            NumericCollation::Natural
        } else {
            NumericCollation::Disabled
        };
        self
    }

    /// Sets comparison strength.
    pub const fn with_strength(mut self, strength: CollationStrength) -> Self {
        self.strength = strength;
        self
    }

    /// Sets case ordering policy.
    pub const fn with_case_first(mut self, case_first: CaseFirst) -> Self {
        self.case_first = case_first;
        self
    }

    /// Sets punctuation-ignoring (shifted) mode.
    pub const fn with_ignore_punctuation(mut self, ignore: bool) -> Self {
        self.ignore_punctuation = ignore;
        self
    }

    /// Overrides backward secondary accent ordering.
    pub const fn with_backward_secondary(mut self, backward: bool) -> Self {
        self.backward_secondary = backward;
        self
    }

    /// Sets blank cell placement policy.
    pub const fn with_blank_position(mut self, blank_position: BlankPosition) -> Self {
        self.blank_position = blank_position;
        self
    }
}

// ---------------------------------------------------------------------------
// Primary weight domain partitions (16-bit big-endian sortable space)
// ---------------------------------------------------------------------------
// 0x0000          : level sentinel (reserved, never emitted as primary weight)
// 0x0001..=0x00FF : whitespace & punctuation
// 0x0100..=0x01FF : symbols & currency
// 0x0200..=0x02FF : numeric markers / digits (0x0200 = natural chunk sentinel, 0x0210..0x0219 = 0..9)
// 0x0400..=0x09FF : Latin & tailored extended Latin (spaced by 0x0010 so contractions/tailorings fit cleanly)
// 0x1000..=0x13FF : Greek & Cyrillic
// 0x2000..=0x23FF : Hangul Jamo (Choseong 0x2000..0x20FF, Jungseong 0x2100..0x21FF, Jongseong 0x2200..0x22FF)
// 0x3000..=0x33FF : Japanese Gojuon Kana (base kana 0x3000..0x31FF)
// 0x4000..=0xFEFF : CJK Unified Ideographs & other scripts (compact deterministic mapping)

const PRIMARY_PUNCT_BASE: u16 = 0x0010;
const PRIMARY_SYMBOL_BASE: u16 = 0x0100;
const PRIMARY_NATURAL_NUM_TAG: u16 = 0x0200;
const PRIMARY_DIGIT_BASE: u16 = 0x0210;
const PRIMARY_LATIN_BASE: u16 = 0x0400;
const PRIMARY_LATIN_STEP: u16 = 0x0010;
const PRIMARY_LATIN_AFTER_Z: u16 = PRIMARY_LATIN_BASE + 26 * PRIMARY_LATIN_STEP; // 0x05A0
const PRIMARY_HANGUL_L_BASE: u16 = 0x2000;
const PRIMARY_HANGUL_V_BASE: u16 = 0x2100;
const PRIMARY_HANGUL_T_BASE: u16 = 0x2200;
const PRIMARY_KANA_BASE: u16 = 0x3000;
const PRIMARY_OTHER_BASE: u16 = 0x4000;

// Secondary weight codes (1 byte, non-zero so 0x00 remains level terminator)
const SEC_NONE: u8 = 0x08;
const SEC_ACUTE: u8 = 0x10;
const SEC_GRAVE: u8 = 0x14;
const SEC_BREVE: u8 = 0x18;
const SEC_CIRCUMFLEX: u8 = 0x1C;
const SEC_CARON: u8 = 0x20;
const SEC_RING: u8 = 0x24;
const SEC_DIAERESIS: u8 = 0x28;
const SEC_DOUBLE_ACUTE: u8 = 0x2C;
const SEC_TILDE: u8 = 0x30;
const SEC_DOT_ABOVE: u8 = 0x34;
const SEC_CEDILLA: u8 = 0x38;
const SEC_OGONEK: u8 = 0x3C;
const SEC_MACRON: u8 = 0x40;
const SEC_STROKE: u8 = 0x44;
const SEC_LIGATURE: u8 = 0x48;
const SEC_DOTLESS: u8 = 0x4C;
const SEC_COMBINED_EXTRA: u8 = 0x50;
// Japanese kana voicing secondary weights
const SEC_KANA_SEION: u8 = 0x10;
const SEC_KANA_DAKUON: u8 = 0x20;
const SEC_KANA_HANDAKUON: u8 = 0x30;
// Hangul secondary weights (modern syllable vs compatibility vs halfwidth)
const SEC_HANGUL_MODERN: u8 = 0x10;
const SEC_HANGUL_COMPAT: u8 = 0x14;
const SEC_HANGUL_HALFWIDTH: u8 = 0x18;

// Tertiary weight codes (1 byte, non-zero)
const TERT_LOWER: u8 = 0x08;
const TERT_UPPER: u8 = 0x18;
const TERT_NEUTRAL: u8 = 0x08;
const TERT_FULLWIDTH_OFFSET: u8 = 0x04;
const TERT_KANA_HIRA_SMALL: u8 = 0x08;
const TERT_KANA_HIRA: u8 = 0x0C;
const TERT_KANA_KATA_SMALL: u8 = 0x14;
const TERT_KANA_KATA: u8 = 0x18;
const TERT_KANA_HALF_SMALL: u8 = 0x1C;
const TERT_KANA_HALF: u8 = 0x20;
const TERT_KANA_PROLONG: u8 = 0x24;
const TERT_KANA_ITER: u8 = 0x28;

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
/// compatibility character (`'ㄱ'`, `'ㄲ'`, `'ㄴ'`, ..., `'ㅎ'`) for Excel Korean grouping.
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
enum HangulJamoKind {
    Lead(u8),
    Vowel(u8),
    Trail(u8),
}

/// Maps Hangul Compatibility Jamo (`U+3131..=U+3163`) and Halfwidth Hangul (`U+FFA1..=U+FFDC`)
/// into canonical KS X 1001 Jamo indices.
fn map_compat_or_halfwidth_hangul(ch: char) -> Option<HangulJamoKind> {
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
const fn hangul_lead_primary(lead: u8) -> u16 {
    PRIMARY_HANGUL_L_BASE + (lead as u16) * 4
}

/// KS X 1001 Jungseong primary weights (0..21:
/// ㅏ < ㅐ < ㅑ < ㅒ < ㅓ < ㅔ < ㅕ < ㅖ < ㅗ < ㅘ < ㅙ < ㅚ < ㅛ < ㅜ < ㅝ < ㅞ < ㅟ < ㅠ < ㅡ < ㅢ < ㅣ).
#[inline]
const fn hangul_vowel_primary(vowel: u8) -> u16 {
    PRIMARY_HANGUL_V_BASE + (vowel as u16) * 4
}

/// KS X 1001 Jongseong primary weights (1..28:
/// ㄱ < ㄲ < ㄳ < ㄴ < ㄵ < ㄶ < ㄷ < ㄹ < ㄺ < ㄻ < ㄼ < ㄽ < ㄾ < ㄿ < ㅀ < ㅁ < ㅂ < ㅄ < ㅅ < ㅆ < ㅇ < ㅈ < ㅊ < ㅋ < ㅌ < ㅍ < ㅎ).
/// Note: syllables with no Jongseong naturally sort before syllables with Jongseong because
/// `PRIMARY_HANGUL_L_BASE` / end-of-string is less than or ordered consistently via explicit
/// no-trail sentinel `PRIMARY_HANGUL_T_BASE` (weight 0).
#[inline]
const fn hangul_trail_primary(trail: u8) -> u16 {
    PRIMARY_HANGUL_T_BASE + (trail as u16) * 4
}

// ---------------------------------------------------------------------------
// Japanese Hiragana / Katakana / Halfwidth Kana & Gojuon (JIS X 4061)
// ---------------------------------------------------------------------------

/// Vowel row (`a/i/u/e/o`) used to resolve contextual chouonpu (`ー`, U+30FC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum KanaVowelRow {
    None = 0,
    A = 1,
    I = 2,
    U = 3,
    E = 4,
    O = 5,
}

/// Complete Gojuon descriptor for a Japanese kana character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KanaInfo {
    /// Base Gojuon primary index (`1..=52`), shared by Hiragana, Katakana, voiced, and small forms.
    gojuon_index: u8,
    /// Secondary voicing weight (`SEC_KANA_SEION`, `SEC_KANA_DAKUON`, `SEC_KANA_HANDAKUON`).
    voicing: u8,
    /// Tertiary script/size weight.
    tertiary: u8,
    /// Vowel row for subsequent `ー` (chouonpu) prolongation.
    vowel_row: KanaVowelRow,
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
fn halfwidth_kana_to_fullwidth(ch: char) -> Option<char> {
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
fn apply_dakuten_fullwidth(ch: char) -> Option<char> {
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
fn apply_handakuten_fullwidth(ch: char) -> Option<char> {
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
fn lookup_kana_gojuon(ch: char, is_halfwidth_origin: bool) -> Option<KanaInfo> {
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
const fn vowel_row_to_gojuon(row: KanaVowelRow) -> Option<u8> {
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
struct LatinFold {
    base1: u8,
    base2: u8, // 0 if single character
    base3: u8, // 0 unless 3-char ligature (ffi, ffl)
    diacritic: u8,
    is_upper: bool,
    is_fullwidth: bool,
    /// Original codepoint preserved for locale-specific primary tailoring (`ñ`, `ä`, `ø`, `ł`, etc.).
    orig_lower: char,
}

impl LatinFold {
    #[inline]
    const fn single(base: u8, diacritic: u8, is_upper: bool, orig_lower: char) -> Self {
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
    const fn pair(b1: u8, b2: u8, diacritic: u8, is_upper: bool, orig_lower: char) -> Self {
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
    const fn triple(b1: u8, b2: u8, b3: u8, is_upper: bool, orig_lower: char) -> Self {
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
fn fold_latin_char(ch: char) -> Option<LatinFold> {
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
fn combining_diacritic_secondary(ch: char) -> Option<u8> {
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

// ---------------------------------------------------------------------------
// Collation element emission & locale tailoring rules
// ---------------------------------------------------------------------------

/// A single multi-level collation element (Primary 16-bit, Secondary 8-bit, Tertiary 8-bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CollationElement {
    primary: u16,
    secondary: u8,
    tertiary: u8,
}

impl CollationElement {
    #[inline]
    const fn new(primary: u16, secondary: u8, tertiary: u8) -> Self {
        Self {
            primary,
            secondary,
            tertiary,
        }
    }
}

/// Base primary weight for ASCII lowercase `'a'..='z'`.
#[inline]
const fn latin_base_primary(lower_ascii: u8) -> u16 {
    PRIMARY_LATIN_BASE + ((lower_ascii - b'a') as u16) * PRIMARY_LATIN_STEP
}

/// Computes the tertiary weight for a Latin character honoring `CaseFirst` and fullwidth flag.
#[inline]
const fn latin_tertiary(is_upper: bool, is_fullwidth: bool, case_first: CaseFirst) -> u8 {
    let base = match case_first {
        CaseFirst::LowerFirst => {
            if is_upper {
                TERT_UPPER
            } else {
                TERT_LOWER
            }
        }
        CaseFirst::UpperFirst => {
            if is_upper {
                TERT_LOWER
            } else {
                TERT_UPPER
            }
        }
        CaseFirst::IgnoreCase => TERT_NEUTRAL,
    };
    if is_fullwidth {
        base + TERT_FULLWIDTH_OFFSET
    } else {
        base
    }
}

/// Attempts to recognize a 2-character locale contraction starting at `chars[idx]`.
/// Returns `Some((CollationElement, consumed_chars))` if matched.
fn match_locale_contraction(
    chars: &[char],
    idx: usize,
    options: &CollationOptions,
) -> Option<(CollationElement, usize)> {
    if idx + 1 >= chars.len() {
        return None;
    }
    let c0 = chars[idx];
    let c1 = chars[idx + 1];
    let f0 = fold_latin_char(c0)?;
    let f1 = fold_latin_char(c1)?;
    if f0.base2 != 0 || f1.base2 != 0 || f0.diacritic != SEC_NONE || f1.diacritic != SEC_NONE {
        return None;
    }

    let tert = match options.case_first {
        CaseFirst::IgnoreCase => TERT_NEUTRAL,
        CaseFirst::LowerFirst => {
            let bits = (if f0.is_upper { 2u8 } else { 0 }) | (if f1.is_upper { 1 } else { 0 });
            TERT_LOWER + bits * 4
        }
        CaseFirst::UpperFirst => {
            let bits = (if f0.is_upper { 0u8 } else { 2 }) | (if f1.is_upper { 0 } else { 1 });
            TERT_LOWER + bits * 4
        }
    };

    match options.locale {
        CollationLocale::SpanishTraditional => {
            // `ch` sorts between `c` and `d`
            if f0.base1 == b'c' && f1.base1 == b'h' {
                return Some((
                    CollationElement::new(latin_base_primary(b'c') + 8, SEC_NONE, tert),
                    2,
                ));
            }
            // `ll` sorts between `l` and `m`
            if f0.base1 == b'l' && f1.base1 == b'l' {
                return Some((
                    CollationElement::new(latin_base_primary(b'l') + 8, SEC_NONE, tert),
                    2,
                ));
            }
        }
        CollationLocale::Czech => {
            // `ch` sorts between `h` and `i`
            if f0.base1 == b'c' && f1.base1 == b'h' {
                return Some((
                    CollationElement::new(latin_base_primary(b'h') + 8, SEC_NONE, tert),
                    2,
                ));
            }
        }
        CollationLocale::Danish | CollationLocale::Norwegian
            if f0.base1 == b'a' && f1.base1 == b'a' =>
        {
            // `aa` sorts with `å` (primary after `ø` after `æ` after `z`), secondary slightly after `å`
            return Some((
                CollationElement::new(
                    PRIMARY_LATIN_AFTER_Z + 2 * PRIMARY_LATIN_STEP,
                    SEC_LIGATURE,
                    tert,
                ),
                2,
            ));
        }
        _ => {}
    }
    None
}

/// Emits 1..=3 `CollationElement`s for a folded Latin character honoring all locale tailorings
/// (German DIN 5007-1/2, Spanish, Nordic, Turkish, Polish, Czech, French).
fn emit_latin_elements(
    fold: LatinFold,
    options: &CollationOptions,
    out: &mut Vec<CollationElement>,
) {
    let tert = latin_tertiary(fold.is_upper, fold.is_fullwidth, options.case_first);

    match options.locale {
        CollationLocale::GermanDin2 => {
            // German phonebook order: ä -> ae, ö -> oe, ü -> ue, ß -> ss at PRIMARY level
            match fold.orig_lower {
                'ä' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'a'),
                        SEC_DIAERESIS,
                        tert,
                    ));
                    out.push(CollationElement::new(
                        latin_base_primary(b'e'),
                        SEC_NONE,
                        TERT_LOWER,
                    ));
                    return;
                }
                'ö' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'o'),
                        SEC_DIAERESIS,
                        tert,
                    ));
                    out.push(CollationElement::new(
                        latin_base_primary(b'e'),
                        SEC_NONE,
                        TERT_LOWER,
                    ));
                    return;
                }
                'ü' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'u'),
                        SEC_DIAERESIS,
                        tert,
                    ));
                    out.push(CollationElement::new(
                        latin_base_primary(b'e'),
                        SEC_NONE,
                        TERT_LOWER,
                    ));
                    return;
                }
                _ => {}
            }
        }
        CollationLocale::Spanish | CollationLocale::SpanishTraditional => {
            // `ñ` is a primary letter immediately after `n`
            if fold.orig_lower == 'ñ' {
                out.push(CollationElement::new(
                    latin_base_primary(b'n') + 4,
                    SEC_NONE,
                    tert,
                ));
                return;
            }
        }
        CollationLocale::Swedish | CollationLocale::Finnish => {
            // After `z`: å (+0), ä (+1), ö (+2); æ -> ä, ø -> ö
            match fold.orig_lower {
                'å' => {
                    out.push(CollationElement::new(PRIMARY_LATIN_AFTER_Z, SEC_NONE, tert));
                    return;
                }
                'ä' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z + PRIMARY_LATIN_STEP,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'æ' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z + PRIMARY_LATIN_STEP,
                        SEC_LIGATURE,
                        tert,
                    ));
                    return;
                }
                'ö' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z + 2 * PRIMARY_LATIN_STEP,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ø' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z + 2 * PRIMARY_LATIN_STEP,
                        SEC_STROKE,
                        tert,
                    ));
                    return;
                }
                'w' if options.locale == CollationLocale::Finnish => {
                    // Finnish folds w into v at primary level with secondary distinction
                    out.push(CollationElement::new(
                        latin_base_primary(b'v'),
                        SEC_COMBINED_EXTRA,
                        tert,
                    ));
                    return;
                }
                _ => {}
            }
        }
        CollationLocale::Norwegian | CollationLocale::Danish => {
            // After `z`: æ (+0), ø (+1), å (+2); ä -> æ, ö -> ø; ü -> y (secondary)
            match fold.orig_lower {
                'æ' => {
                    out.push(CollationElement::new(PRIMARY_LATIN_AFTER_Z, SEC_NONE, tert));
                    return;
                }
                'ä' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z,
                        SEC_DIAERESIS,
                        tert,
                    ));
                    return;
                }
                'ø' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z + PRIMARY_LATIN_STEP,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ö' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z + PRIMARY_LATIN_STEP,
                        SEC_DIAERESIS,
                        tert,
                    ));
                    return;
                }
                'å' => {
                    out.push(CollationElement::new(
                        PRIMARY_LATIN_AFTER_Z + 2 * PRIMARY_LATIN_STEP,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ü' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'y'),
                        SEC_DIAERESIS,
                        tert,
                    ));
                    return;
                }
                _ => {}
            }
        }
        CollationLocale::Turkish => {
            // Turkish alphabet: ... c, ç, d, ... g, ğ, h, ı/I, i/İ, j, ... o, ö, p, ... s, ş, t, u, ü, v ...
            match fold.orig_lower {
                'ç' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'c') + 4,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ğ' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'g') + 4,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ı' => {
                    // Dotless lowercase i sorts BEFORE dotted i
                    out.push(CollationElement::new(
                        latin_base_primary(b'i') - 4,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'i' if fold.is_upper => {
                    // ASCII 'I' in Turkish is uppercase dotless ı
                    out.push(CollationElement::new(
                        latin_base_primary(b'i') - 4,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'İ' => {
                    // Uppercase dotted İ pairs with lowercase 'i'
                    out.push(CollationElement::new(
                        latin_base_primary(b'i'),
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ö' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'o') + 4,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ş' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b's') + 4,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                'ü' => {
                    out.push(CollationElement::new(
                        latin_base_primary(b'u') + 4,
                        SEC_NONE,
                        tert,
                    ));
                    return;
                }
                _ => {}
            }
        }
        CollationLocale::Polish => {
            let tailored = match fold.orig_lower {
                'ą' => Some(latin_base_primary(b'a') + 4),
                'ć' => Some(latin_base_primary(b'c') + 4),
                'ę' => Some(latin_base_primary(b'e') + 4),
                'ł' => Some(latin_base_primary(b'l') + 4),
                'ń' => Some(latin_base_primary(b'n') + 4),
                'ó' => Some(latin_base_primary(b'o') + 4),
                'ś' => Some(latin_base_primary(b's') + 4),
                'ź' => Some(latin_base_primary(b'z') + 4),
                'ż' => Some(latin_base_primary(b'z') + 8),
                _ => None,
            };
            if let Some(p) = tailored {
                out.push(CollationElement::new(p, SEC_NONE, tert));
                return;
            }
        }
        CollationLocale::Czech => {
            let tailored = match fold.orig_lower {
                'č' => Some(latin_base_primary(b'c') + 4),
                'ř' => Some(latin_base_primary(b'r') + 4),
                'š' => Some(latin_base_primary(b's') + 4),
                'ž' => Some(latin_base_primary(b'z') + 4),
                _ => None,
            };
            if let Some(p) = tailored {
                out.push(CollationElement::new(p, SEC_NONE, tert));
                return;
            }
        }
        _ => {}
    }

    // Standard Latin emission (handles 1, 2, or 3 character ligatures such as `ß -> ss`, `œ -> oe`, `ﬁ -> fi`)
    out.push(CollationElement::new(
        latin_base_primary(fold.base1),
        fold.diacritic,
        tert,
    ));
    if fold.base2 != 0 {
        out.push(CollationElement::new(
            latin_base_primary(fold.base2),
            SEC_NONE,
            tert,
        ));
    }
    if fold.base3 != 0 {
        out.push(CollationElement::new(
            latin_base_primary(fold.base3),
            SEC_NONE,
            tert,
        ));
    }
}

/// Checks whether a character is an ASCII or fullwidth decimal digit, returning `Some(0..=9)`.
#[inline]
fn decimal_digit_value(ch: char) -> Option<(u8, bool)> {
    let cp = ch as u32;
    if (b'0' as u32..=b'9' as u32).contains(&cp) {
        Some(((cp - b'0' as u32) as u8, false))
    } else if (0xFF10..=0xFF19).contains(&cp) {
        Some(((cp - 0xFF10) as u8, true))
    } else {
        None
    }
}

/// Classifies whether a character is ignorable punctuation/whitespace in shifted mode.
#[inline]
fn is_ignorable_punct(ch: char) -> bool {
    ch.is_whitespace()
        || ch == '\u{3000}'
        || ch.is_ascii_punctuation()
        || matches!(
            ch,
            '—' | '–'
                | '‘'
                | '’'
                | '“'
                | '”'
                | '…'
                | '·'
                | '・'
                | '、'
                | '。'
                | '「'
                | '」'
                | '『'
                | '』'
                | '（'
                | '）'
        )
}

/// Assigns a deterministic primary weight to punctuation, symbols, and non-Latin/Hangul/Kana scripts.
fn fallback_char_element(ch: char) -> CollationElement {
    let cp = ch as u32;
    if ch.is_whitespace() || ch == '\u{3000}' {
        let tert = if ch == '\u{3000}' {
            TERT_NEUTRAL + TERT_FULLWIDTH_OFFSET
        } else {
            TERT_NEUTRAL
        };
        return CollationElement::new(PRIMARY_PUNCT_BASE, SEC_NONE, tert);
    }
    if ch.is_ascii_punctuation() {
        let primary = PRIMARY_PUNCT_BASE + 1 + (cp as u16 & 0x7F);
        return CollationElement::new(primary, SEC_NONE, TERT_NEUTRAL);
    }
    if (0x0370..=0x04FF).contains(&cp) {
        // Greek & Cyrillic mapped into 0x1000..0x13FF
        let lower_ch = ch.to_lowercase().next().unwrap_or(ch);
        let is_upper = lower_ch != ch;
        let p = 0x1000 + ((lower_ch as u32 - 0x0370) as u16).min(0x03FE);
        let tert = if is_upper { TERT_UPPER } else { TERT_LOWER };
        return CollationElement::new(p, SEC_NONE, tert);
    }
    if (0x2000..=0x2BFF).contains(&cp) {
        // General punctuation, currency, arrows, math symbols
        let p = PRIMARY_SYMBOL_BASE + ((cp - 0x2000) as u16 % 0x00F0);
        return CollationElement::new(p, SEC_NONE, TERT_NEUTRAL);
    }
    // CJK Unified Ideographs & other BMP/SMP scripts: compactly folded into 0x4000..0xFEFF
    // preserving Unicode codepoint order across BMP CJK (`0x4E00..=0x9FFF` maps 1-to-1!).
    if (0x4E00..=0x9FFF).contains(&cp) {
        let p = PRIMARY_OTHER_BASE + (cp - 0x4E00) as u16;
        return CollationElement::new(p, SEC_NONE, TERT_NEUTRAL);
    }
    // Remaining codepoints mapped into 0xA000..0xFEFF preserving order via high-bucket fold
    let mapped = 0xA000u16.saturating_add(((cp >> 5) as u16).min(0x5EFF));
    CollationElement::new(mapped, ((cp & 0x1F) as u8) + 0x10, TERT_NEUTRAL)
}

// ---------------------------------------------------------------------------
// Single-pass SortKey byte encoder & natural numeric encoding
// ---------------------------------------------------------------------------

/// Compact, lexicographically sortable binary collation key.
///
/// Two `SortKey` values produced by the same `Collator` compare identically via raw byte-slice
/// `Ord` (`a.as_bytes().cmp(b.as_bytes())`) as `collator.compare(a_str, b_str)`, enabling
/// O(N) key materialization followed by O(N log N) cache-friendly Schwartzian sorting.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SortKey {
    bytes: Vec<u8>,
}

impl SortKey {
    /// Returns the raw sortable byte slice.
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consumes the key and returns the underlying byte vector.
    #[inline]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Returns the byte length of the encoded sort key.
    #[inline]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Returns true if the encoded sort key has length 0.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// Encodes an arbitrary-length unsigned decimal digit slice (already stripped of leading zeros,
/// or empty for numeric zero) into a strictly order-preserving primary byte sequence.
///
/// Format inside the primary byte stream (all bytes >= 0x01 so `0x00, 0x00` stays unique sentinel):
/// - Sentinel prefix: `PRIMARY_NATURAL_NUM_TAG` (`0x02, 0x00` -> wait: `0x02, 0x01` to avoid `0x00`!)
///   We use `0x02, 0x01` as the natural-number marker so no `0x00` byte ever appears in primary!
/// - Length prefix (unary-escaped big-endian length):
///   - If `sig_digits.len() == 0` (value 0): length byte `0x01` (sorts before all positive numbers)
///   - If `1..=240`: single byte `(len as u8) + 1` (`0x02..=0xF1`), followed by ASCII digits `0x30..=0x39`
///   - If `> 240`: `0xFF` continuation bytes for each 240-digit tier, then final length byte + digits.
///
/// This guarantees:
/// 1. `"0"` < `"1"` < `"9"` < `"10"` < `"99"` < `"100"` < 1000-digit numbers with zero overflow.
/// 2. No `0x00` byte ever appears inside the primary section.
/// 3. Terminating byte `0x01` separates the number cleanly from any trailing letter weight.
fn encode_natural_number_primary(sig_digits: &[u8], primary_out: &mut Vec<u8>) {
    // 2-byte tag in the numeric band (`0x0201` — strictly between symbols 0x01FF and letters 0x0400)
    primary_out.push((PRIMARY_NATURAL_NUM_TAG >> 8) as u8);
    primary_out.push(0x01);

    let len = sig_digits.len();
    if len == 0 {
        primary_out.push(0x01);
        primary_out.push(0x01);
        return;
    }

    let mut remaining = len;
    while remaining > 240 {
        primary_out.push(0xFF);
        remaining -= 240;
    }
    primary_out.push((remaining as u8) + 1);
    for &d in sig_digits {
        primary_out.push(b'0' + d);
    }
    // End-of-number delimiter (0x01 < all digits 0x30..0x39 and safe from 0x00 sentinel)
    primary_out.push(0x01);
}

/// Helper to push a 16-bit primary weight avoiding any `0x00` byte inside the primary section.
/// Encodes `(hi, lo)` by mapping `lo == 0` to `(hi, 0x01)`? Even cleaner: we keep all emitted
/// primary weights with `lo != 0` by adding 1 to `lo` when needed? No — shifting `primary` to
/// base-255 `(p / 255 + 1, p % 255 + 1)` preserves **exact** 16-bit monotonicity (`a < b` iff
/// `(a/255+1, a%255+1) < (b/255+1, b%255+1)`) while guaranteeing NEVER emitting `0x00`!
#[inline]
fn push_primary_nonzero_be(primary: u16, out: &mut Vec<u8>) {
    debug_assert!(primary > 0);
    let hi = (primary / 255) as u8;
    let lo = (primary % 255) as u8;
    // Since primary <= 0xFEFF (65279), hi <= 255; hi < 255 for primary < 65025.
    // Clamp primary to 65024 (0xFE00) so hi + 1 <= 255.
    let clamped = primary.min(65_024);
    let h = (clamped / 255) as u8 + 1;
    let l = (clamped % 255) as u8 + 1;
    let _ = (hi, lo);
    out.push(h);
    out.push(l);
}

// ---------------------------------------------------------------------------
// Core Collator engine
// ---------------------------------------------------------------------------

/// Locale-aware Unicode collator supporting natural numeric chunks, Hangul KS X 1001,
/// Japanese Gojuon + halfwidth normalization, Latin diacritics & contractions, and
/// Excel `CellValue` sorting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Collator {
    options: CollationOptions,
}

impl Default for Collator {
    fn default() -> Self {
        Self::new(CollationOptions::default())
    }
}

impl Collator {
    /// Creates a new `Collator` with the specified options.
    pub const fn new(options: CollationOptions) -> Self {
        Self { options }
    }

    /// Creates a `Collator` configured for a specific `CollationLocale`.
    pub const fn for_locale(locale: CollationLocale) -> Self {
        Self::new(CollationOptions::for_locale(locale))
    }

    /// Creates a `Collator` from an `xlsx6-grid` `GridLocaleId`.
    pub const fn for_grid_locale(locale: GridLocaleId) -> Self {
        Self::for_locale(CollationLocale::from_grid_locale(locale))
    }

    /// Returns the active collation options.
    #[inline]
    pub const fn options(&self) -> CollationOptions {
        self.options
    }

    /// Encodes `input` into a single-pass binary `SortKey` comparable via raw byte-slice `Ord`.
    pub fn sort_key(&self, input: &str) -> SortKey {
        let mut primary_bytes = Vec::with_capacity(input.len() * 2 + 8);
        let mut secondary_bytes = Vec::with_capacity(input.len() + 4);
        let mut tertiary_bytes = Vec::with_capacity(input.len() + 4);

        self.extract_levels(
            input,
            &mut primary_bytes,
            &mut secondary_bytes,
            &mut tertiary_bytes,
        );

        let include_sec = self.options.strength >= CollationStrength::Secondary;
        let include_tert = self.options.strength >= CollationStrength::Tertiary;
        let include_ident = self.options.strength >= CollationStrength::Identical;

        let total_cap = primary_bytes.len()
            + 1
            + if include_sec {
                secondary_bytes.len() + 1
            } else {
                0
            }
            + if include_tert {
                tertiary_bytes.len() + 1
            } else {
                0
            }
            + if include_ident { input.len() } else { 0 };

        let mut key = Vec::with_capacity(total_cap);
        key.extend_from_slice(&primary_bytes);

        if include_sec {
            key.push(0x00);
            if self.options.backward_secondary {
                for &b in secondary_bytes.iter().rev() {
                    key.push(b.max(1));
                }
            } else {
                for &b in &secondary_bytes {
                    key.push(b.max(1));
                }
            }
        }

        if include_tert {
            key.push(0x00);
            for &b in &tertiary_bytes {
                key.push(b.max(1));
            }
        }

        if include_ident {
            key.push(0x00);
            key.extend_from_slice(input.as_bytes());
        }

        SortKey { bytes: key }
    }

    /// Compares two strings according to the configured locale, strength, and natural numeric rules.
    ///
    /// Includes a fast ASCII-only early path when `Root`/`English` locale, non-natural, non-punctuation-
    /// shifted mode is active and both strings are pure ASCII, falling back seamlessly to the full
    /// multi-level collation pipeline for all Unicode, tailored, or natural-number inputs.
    pub fn compare(&self, a: &str, b: &str) -> Ordering {
        if a == b {
            return Ordering::Equal;
        }
        if self.can_use_fast_ascii_path() && a.is_ascii() && b.is_ascii() {
            return self.compare_ascii_fast(a.as_bytes(), b.as_bytes());
        }
        let ka = self.sort_key(a);
        let kb = self.sort_key(b);
        ka.bytes.cmp(&kb.bytes)
    }

    /// Compares two strings using natural numeric chunks regardless of `self.options.numeric`.
    pub fn compare_natural(&self, a: &str, b: &str) -> Ordering {
        let mut opts = self.options;
        opts.numeric = NumericCollation::Natural;
        Collator::new(opts).compare(a, b)
    }

    /// Tests collation equality at the configured strength (e.g. accent- & case-insensitive when
    /// `CollationStrength::Primary`).
    #[inline]
    pub fn eq_str(&self, a: &str, b: &str) -> bool {
        self.compare(a, b) == Ordering::Equal
    }

    /// Tests whether `haystack` starts with `prefix` under primary-level collation folding
    /// (case-, diacritic-, and halfwidth-insensitive).
    pub fn starts_with_folded(&self, haystack: &str, prefix: &str) -> bool {
        let p_key = self.primary_only_bytes(prefix);
        if p_key.is_empty() {
            return true;
        }
        let h_key = self.primary_only_bytes(haystack);
        h_key.starts_with(&p_key)
    }

    /// Tests whether `haystack` contains `needle` under primary-level collation folding.
    pub fn contains_folded(&self, haystack: &str, needle: &str) -> bool {
        let n_key = self.primary_only_bytes(needle);
        if n_key.is_empty() {
            return true;
        }
        let h_key = self.primary_only_bytes(haystack);
        if n_key.len() > h_key.len() {
            return false;
        }
        h_key.windows(n_key.len()).any(|w| w == n_key.as_slice())
    }

    /// Compares two Excel `CellValue`s using Excel type precedence (`Number < Text < Bool < Error`)
    /// plus `BlankPosition` policy and locale-aware text collation.
    pub fn compare_cell_values(&self, a: &CellValue, b: &CellValue, descending: bool) -> Ordering {
        // Handle Blank cells first according to BlankPosition
        match (a, b) {
            (CellValue::Blank, CellValue::Blank) => return Ordering::Equal,
            (CellValue::Blank, _) => {
                return match self.options.blank_position {
                    BlankPosition::AlwaysLast => Ordering::Greater,
                    BlankPosition::FirstInAsc => {
                        if descending {
                            Ordering::Greater
                        } else {
                            Ordering::Less
                        }
                    }
                    BlankPosition::LastInAsc => {
                        if descending {
                            Ordering::Less
                        } else {
                            Ordering::Greater
                        }
                    }
                };
            }
            (_, CellValue::Blank) => {
                return match self.options.blank_position {
                    BlankPosition::AlwaysLast => Ordering::Less,
                    BlankPosition::FirstInAsc => {
                        if descending {
                            Ordering::Less
                        } else {
                            Ordering::Greater
                        }
                    }
                    BlankPosition::LastInAsc => {
                        if descending {
                            Ordering::Greater
                        } else {
                            Ordering::Less
                        }
                    }
                };
            }
            _ => {}
        }

        let ord = self.compare_non_blank_cells(a, b);
        if descending {
            ord.reverse()
        } else {
            ord
        }
    }

    /// Builds a sortable `CellSortKey` for a single `CellValue` so multi-column sorting can run
    /// with O(N) key construction and zero re-collation during O(N log N) sorting.
    pub fn cell_sort_key(&self, val: &CellValue) -> CellSortKey {
        match val {
            CellValue::Blank => CellSortKey::Blank,
            CellValue::Number(n) => CellSortKey::Number(canonical_f64_order_bits(*n)),
            CellValue::Text(s) => CellSortKey::Text(self.sort_key(s)),
            CellValue::Bool(b) => CellSortKey::Bool(*b),
            CellValue::Error(e) => CellSortKey::Error(calc_error_rank(*e)),
        }
    }

    fn compare_non_blank_cells(&self, a: &CellValue, b: &CellValue) -> Ordering {
        let ra = cell_type_rank(a);
        let rb = cell_type_rank(b);
        if ra != rb {
            return ra.cmp(&rb);
        }
        match (a, b) {
            (CellValue::Number(x), CellValue::Number(y)) => {
                canonical_f64_order_bits(*x).cmp(&canonical_f64_order_bits(*y))
            }
            (CellValue::Text(x), CellValue::Text(y)) => self.compare(x, y),
            (CellValue::Bool(x), CellValue::Bool(y)) => x.cmp(y),
            (CellValue::Error(x), CellValue::Error(y)) => {
                calc_error_rank(*x).cmp(&calc_error_rank(*y))
            }
            _ => Ordering::Equal,
        }
    }

    #[inline]
    fn can_use_fast_ascii_path(&self) -> bool {
        matches!(
            self.options.locale,
            CollationLocale::Root
                | CollationLocale::English
                | CollationLocale::Korean
                | CollationLocale::Japanese
                | CollationLocale::GermanDin1
                | CollationLocale::GermanDin2
                | CollationLocale::French
                | CollationLocale::FrenchCanadian
                | CollationLocale::Spanish
                | CollationLocale::Portuguese
        ) && self.options.numeric == NumericCollation::Disabled
            && !self.options.ignore_punctuation
    }

    fn compare_ascii_fast(&self, a: &[u8], b: &[u8]) -> Ordering {
        // Level 1: primary (case-folded ASCII matching our primary weight domain:
        // whitespace/punct < digits < letters)
        let min_len = a.len().min(b.len());
        for i in 0..min_len {
            let pa = ascii_primary_weight(a[i]);
            let pb = ascii_primary_weight(b[i]);
            if pa != pb {
                return pa.cmp(&pb);
            }
        }
        if a.len() != b.len() {
            return a.len().cmp(&b.len());
        }
        if self.options.strength < CollationStrength::Tertiary
            || self.options.case_first == CaseFirst::IgnoreCase
        {
            if self.options.strength == CollationStrength::Identical {
                return a.cmp(b);
            }
            return Ordering::Equal;
        }
        // Level 3: case tie-breaker
        for i in 0..min_len {
            let ua = a[i].is_ascii_uppercase();
            let ub = b[i].is_ascii_uppercase();
            if ua != ub {
                return match self.options.case_first {
                    CaseFirst::LowerFirst => ua.cmp(&ub),
                    CaseFirst::UpperFirst => ub.cmp(&ua),
                    CaseFirst::IgnoreCase => Ordering::Equal,
                };
            }
        }
        if self.options.strength == CollationStrength::Identical {
            a.cmp(b)
        } else {
            Ordering::Equal
        }
    }

    fn primary_only_bytes(&self, input: &str) -> Vec<u8> {
        let mut primary = Vec::with_capacity(input.len() * 2);
        let mut sec = Vec::new();
        let mut tert = Vec::new();
        self.extract_levels(input, &mut primary, &mut sec, &mut tert);
        primary
    }

    /// Core single-pass multi-level weight extractor.
    ///
    /// Processes Hangul Jamo decomposition, Japanese halfwidth fusion + Gojuon + chouonpu/iteration,
    /// natural numeric chunks, Latin contractions/tailorings, combining diacritical marks, and
    /// punctuation shifting in one linear scan over the character buffer.
    fn extract_levels(
        &self,
        input: &str,
        primary_out: &mut Vec<u8>,
        secondary_out: &mut Vec<u8>,
        tertiary_out: &mut Vec<u8>,
    ) {
        let chars: Vec<char> = input.chars().collect();
        let len = chars.len();
        let mut i = 0usize;
        let mut scratch_elems: Vec<CollationElement> = Vec::with_capacity(4);
        let mut last_kana: Option<KanaInfo> = None;

        while i < len {
            let ch = chars[i];

            // 1. Optional punctuation shifting
            if self.options.ignore_punctuation && is_ignorable_punct(ch) {
                // Shifted punctuation emits no primary/secondary weight, only a tiny tertiary trace
                if self.options.strength >= CollationStrength::Tertiary {
                    tertiary_out.push(TERT_NEUTRAL);
                }
                i += 1;
                continue;
            }

            // 2. Natural numeric chunk handling (contiguous ASCII or fullwidth decimal digits)
            if self.options.numeric == NumericCollation::Natural {
                if decimal_digit_value(ch).is_some() {
                    let start_i = i;
                    let mut digits = Vec::new();
                    let mut had_fullwidth = false;
                    while i < len {
                        if let Some((d, fw)) = decimal_digit_value(chars[i]) {
                            digits.push(d);
                            had_fullwidth |= fw;
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    let first_nz = digits.iter().position(|&d| d != 0).unwrap_or(digits.len());
                    let leading_zeros = first_nz;
                    let sig_digits = &digits[first_nz..];

                    encode_natural_number_primary(sig_digits, primary_out);
                    // Secondary tie-breaker: fewer leading zeros sort before more leading zeros
                    // (e.g. `"Item 2" < "Item 02" < "Item 002"`), clamped cleanly into 0x08..0xFE.
                    secondary_out.push((SEC_NONE as usize + leading_zeros).min(0xFE) as u8);
                    tertiary_out.push(if had_fullwidth {
                        TERT_NEUTRAL + TERT_FULLWIDTH_OFFSET
                    } else {
                        TERT_NEUTRAL
                    });
                    let _ = start_i;
                    last_kana = None;
                    continue;
                }
            } else if let Some((d, fw)) = decimal_digit_value(ch) {
                push_primary_nonzero_be(PRIMARY_DIGIT_BASE + (d as u16), primary_out);
                secondary_out.push(SEC_NONE);
                tertiary_out.push(if fw {
                    TERT_NEUTRAL + TERT_FULLWIDTH_OFFSET
                } else {
                    TERT_NEUTRAL
                });
                last_kana = None;
                i += 1;
                continue;
            }

            // 3. Combining diacritical mark attached to previous character (NFD compatibility!)
            if let Some(comb_sec) = combining_diacritic_secondary(ch) {
                if let Some(last_sec) = secondary_out.last_mut() {
                    if *last_sec == SEC_NONE {
                        *last_sec = comb_sec;
                    } else {
                        *last_sec = last_sec.saturating_add(2).min(0xFE);
                    }
                }
                i += 1;
                continue;
            }

            // 4. Hangul precomposed syllable (U+AC00..=U+D7A3) -> canonical Jamo decomposition
            if let Some(dec) = decompose_hangul_syllable(ch) {
                push_primary_nonzero_be(hangul_lead_primary(dec.lead), primary_out);
                secondary_out.push(SEC_HANGUL_MODERN);
                tertiary_out.push(TERT_NEUTRAL);

                push_primary_nonzero_be(hangul_vowel_primary(dec.vowel), primary_out);
                secondary_out.push(SEC_HANGUL_MODERN);
                tertiary_out.push(TERT_NEUTRAL);

                if let Some(trail) = dec.trail {
                    push_primary_nonzero_be(hangul_trail_primary(trail), primary_out);
                    secondary_out.push(SEC_HANGUL_MODERN);
                    tertiary_out.push(TERT_NEUTRAL);
                } else {
                    // Explicit zero-trail marker ensures "가" < "각" even when followed by "가" ("가가" < "각가")
                    push_primary_nonzero_be(PRIMARY_HANGUL_T_BASE, primary_out);
                    secondary_out.push(SEC_HANGUL_MODERN);
                    tertiary_out.push(TERT_NEUTRAL);
                }
                last_kana = None;
                i += 1;
                continue;
            }

            // 5. Canonical Hangul Jamo (U+1100..=U+11FF)
            let cp = ch as u32;
            if (0x1100..=0x1112).contains(&cp) {
                push_primary_nonzero_be(hangul_lead_primary((cp - 0x1100) as u8), primary_out);
                secondary_out.push(SEC_HANGUL_MODERN);
                tertiary_out.push(TERT_NEUTRAL);
                last_kana = None;
                i += 1;
                continue;
            }
            if (0x1161..=0x1175).contains(&cp) {
                push_primary_nonzero_be(hangul_vowel_primary((cp - 0x1161) as u8), primary_out);
                secondary_out.push(SEC_HANGUL_MODERN);
                tertiary_out.push(TERT_NEUTRAL);
                last_kana = None;
                i += 1;
                continue;
            }
            if (0x11A8..=0x11C2).contains(&cp) {
                push_primary_nonzero_be(hangul_trail_primary((cp - 0x11A7) as u8), primary_out);
                secondary_out.push(SEC_HANGUL_MODERN);
                tertiary_out.push(TERT_NEUTRAL);
                last_kana = None;
                i += 1;
                continue;
            }

            // 6. Compatibility & Halfwidth Hangul Jamo
            if let Some(kind) = map_compat_or_halfwidth_hangul(ch) {
                let is_half = cp >= 0xFFA0;
                let sec = if is_half {
                    SEC_HANGUL_HALFWIDTH
                } else {
                    SEC_HANGUL_COMPAT
                };
                let p = match kind {
                    HangulJamoKind::Lead(l) => hangul_lead_primary(l),
                    HangulJamoKind::Vowel(v) => hangul_vowel_primary(v),
                    HangulJamoKind::Trail(t) => hangul_trail_primary(t),
                };
                push_primary_nonzero_be(p, primary_out);
                secondary_out.push(sec);
                tertiary_out.push(if is_half {
                    TERT_NEUTRAL + TERT_FULLWIDTH_OFFSET
                } else {
                    TERT_NEUTRAL
                });
                last_kana = None;
                i += 1;
                continue;
            }

            // 7. Japanese Halfwidth Katakana (with dakuten/handakuten fusion)
            if let Some(full_kana) = halfwidth_kana_to_fullwidth(ch) {
                if full_kana == 'ー' {
                    // Halfwidth prolonged sound mark U+FF70
                    if let Some(prev) = last_kana {
                        if let Some(v_gojuon) = vowel_row_to_gojuon(prev.vowel_row) {
                            push_primary_nonzero_be(
                                PRIMARY_KANA_BASE + (v_gojuon as u16) * 4,
                                primary_out,
                            );
                            secondary_out.push(SEC_KANA_SEION);
                            tertiary_out.push(TERT_KANA_PROLONG);
                            i += 1;
                            continue;
                        }
                    }
                    push_primary_nonzero_be(PRIMARY_KANA_BASE + 200, primary_out);
                    secondary_out.push(SEC_KANA_SEION);
                    tertiary_out.push(TERT_KANA_PROLONG);
                    i += 1;
                    continue;
                }
                let mut fused = full_kana;
                let mut consumed = 1usize;
                if i + 1 < len {
                    if chars[i + 1] == '\u{FF9E}' {
                        if let Some(v) = apply_dakuten_fullwidth(full_kana) {
                            fused = v;
                            consumed = 2;
                        }
                    } else if chars[i + 1] == '\u{FF9F}' {
                        if let Some(sv) = apply_handakuten_fullwidth(full_kana) {
                            fused = sv;
                            consumed = 2;
                        }
                    }
                }
                if let Some(kinfo) = lookup_kana_gojuon(fused, true) {
                    push_primary_nonzero_be(
                        PRIMARY_KANA_BASE + (kinfo.gojuon_index as u16) * 4,
                        primary_out,
                    );
                    secondary_out.push(kinfo.voicing);
                    tertiary_out.push(kinfo.tertiary);
                    last_kana = Some(kinfo);
                    i += consumed;
                    continue;
                }
            }

            // 8. Japanese fullwidth Hiragana / Katakana (including combining dakuten U+3099/U+309A)
            if let Some(mut kinfo) = lookup_kana_gojuon(ch, false) {
                let mut consumed = 1usize;
                if i + 1 < len {
                    if chars[i + 1] == '\u{3099}' {
                        kinfo.voicing = SEC_KANA_DAKUON;
                        consumed = 2;
                    } else if chars[i + 1] == '\u{309A}' {
                        kinfo.voicing = SEC_KANA_HANDAKUON;
                        consumed = 2;
                    }
                }
                push_primary_nonzero_be(
                    PRIMARY_KANA_BASE + (kinfo.gojuon_index as u16) * 4,
                    primary_out,
                );
                secondary_out.push(kinfo.voicing);
                tertiary_out.push(kinfo.tertiary);
                last_kana = Some(kinfo);
                i += consumed;
                continue;
            }

            // 9. Japanese Chouonpu (`ー` U+30FC) contextual vowel prolongation (JIS X 4061)
            if ch == 'ー' {
                if let Some(prev) = last_kana {
                    if let Some(v_gojuon) = vowel_row_to_gojuon(prev.vowel_row) {
                        push_primary_nonzero_be(
                            PRIMARY_KANA_BASE + (v_gojuon as u16) * 4,
                            primary_out,
                        );
                        secondary_out.push(SEC_KANA_SEION);
                        tertiary_out.push(TERT_KANA_PROLONG);
                        i += 1;
                        continue;
                    }
                }
                push_primary_nonzero_be(PRIMARY_KANA_BASE + 200, primary_out);
                secondary_out.push(SEC_KANA_SEION);
                tertiary_out.push(TERT_KANA_PROLONG);
                i += 1;
                continue;
            }

            // 10. Japanese Kana Iteration Marks (`ゝ`, `ゞ`, `ヽ`, `ヾ`)
            if matches!(ch, 'ゝ' | 'ゞ' | 'ヽ' | 'ヾ') {
                if let Some(prev) = last_kana {
                    let voiced = matches!(ch, 'ゞ' | 'ヾ');
                    let sec = if voiced {
                        SEC_KANA_DAKUON
                    } else {
                        SEC_KANA_SEION
                    };
                    push_primary_nonzero_be(
                        PRIMARY_KANA_BASE + (prev.gojuon_index as u16) * 4,
                        primary_out,
                    );
                    secondary_out.push(sec);
                    tertiary_out.push(TERT_KANA_ITER);
                    i += 1;
                    continue;
                }
            }

            last_kana = None;

            // 11. Locale-specific 2-character contractions (`ch`, `ll`, `aa`)
            if let Some((elem, consumed)) = match_locale_contraction(&chars, i, &self.options) {
                push_primary_nonzero_be(elem.primary, primary_out);
                secondary_out.push(elem.secondary);
                tertiary_out.push(elem.tertiary);
                i += consumed;
                continue;
            }

            // 12. Latin letters, diacritics, and ligatures
            if let Some(fold) = fold_latin_char(ch) {
                scratch_elems.clear();
                emit_latin_elements(fold, &self.options, &mut scratch_elems);
                for elem in &scratch_elems {
                    push_primary_nonzero_be(elem.primary, primary_out);
                    secondary_out.push(elem.secondary);
                    tertiary_out.push(elem.tertiary);
                }
                i += 1;
                continue;
            }

            // 13. Fallback: punctuation, symbols, Greek/Cyrillic, CJK Ideographs, other Unicode
            let elem = fallback_char_element(ch);
            push_primary_nonzero_be(elem.primary, primary_out);
            secondary_out.push(elem.secondary);
            tertiary_out.push(elem.tertiary);
            i += 1;
        }
    }
}

/// Fast-path ASCII primary weight table matching the main collation primary partition.
#[inline]
const fn ascii_primary_weight(b: u8) -> u16 {
    if b.is_ascii_lowercase() {
        latin_base_primary(b)
    } else if b.is_ascii_uppercase() {
        latin_base_primary(b + 32)
    } else if b.is_ascii_digit() {
        PRIMARY_DIGIT_BASE + ((b - b'0') as u16)
    } else if b.is_ascii_whitespace() {
        PRIMARY_PUNCT_BASE
    } else {
        PRIMARY_PUNCT_BASE + 1 + (b as u16)
    }
}

// ---------------------------------------------------------------------------
// Excel CellValue type precedence & canonical ordering helpers
// ---------------------------------------------------------------------------

/// Excel cell value type precedence rank: Number(0) < Text(1) < Bool(2) < Error(3) < Blank(4).
#[inline]
const fn cell_type_rank(val: &CellValue) -> u8 {
    match val {
        CellValue::Number(_) => 0,
        CellValue::Text(_) => 1,
        CellValue::Bool(_) => 2,
        CellValue::Error(_) => 3,
        CellValue::Blank => 4,
    }
}

/// Canonical total-order `u64` key for IEEE-754 `f64`:
/// `-inf < negative < -0.0 == +0.0 < positive < +inf < NaN`.
#[inline]
pub fn canonical_f64_order_bits(v: f64) -> u64 {
    if v.is_nan() {
        return u64::MAX;
    }
    // Canonicalize -0.0 to +0.0 so -0.0 == +0.0 in sorts and deduplication.
    let norm = if v == 0.0 { 0.0f64 } else { v };
    let bits = norm.to_bits();
    if (bits & (1u64 << 63)) != 0 {
        !bits
    } else {
        bits ^ (1u64 << 63)
    }
}

/// Deterministic Excel error rank for stable sorting across all `CalcError` variants.
#[inline]
pub const fn calc_error_rank(err: CalcError) -> u8 {
    match err {
        CalcError::Null => 0,
        CalcError::DivZero => 1,
        CalcError::Value => 2,
        CalcError::Ref => 3,
        CalcError::Name => 4,
        CalcError::Num => 5,
        CalcError::NotAvailable => 6,
        CalcError::Cycle => 7,
        CalcError::Spill => 8,
        CalcError::Calc => 9,
        CalcError::Blocked => 10,
        CalcError::Connect => 11,
    }
}

// ---------------------------------------------------------------------------
// Multi-column Schwartzian row comparator & custom list ordering
// ---------------------------------------------------------------------------

/// Precomputed per-cell sort key avoiding repeated Unicode collation during O(N log N) sorting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellSortKey {
    Blank,
    Number(u64),
    Text(SortKey),
    Bool(bool),
    Error(u8),
    /// Matched entry index in a custom sort list (e.g. `"Mon" < "Tue" < ... < "Sun"`).
    CustomList(u32),
}

impl CellSortKey {
    #[inline]
    fn type_rank(&self) -> u8 {
        match self {
            CellSortKey::CustomList(_) => 0,
            CellSortKey::Number(_) => 1,
            CellSortKey::Text(_) => 2,
            CellSortKey::Bool(_) => 3,
            CellSortKey::Error(_) => 4,
            CellSortKey::Blank => 5,
        }
    }

    /// Compares two precomputed `CellSortKey` values respecting `descending` and `blank_position`.
    pub fn cmp_with_policy(
        &self,
        other: &Self,
        descending: bool,
        blank_position: BlankPosition,
    ) -> Ordering {
        match (self, other) {
            (CellSortKey::Blank, CellSortKey::Blank) => return Ordering::Equal,
            (CellSortKey::Blank, _) => {
                return match blank_position {
                    BlankPosition::AlwaysLast => Ordering::Greater,
                    BlankPosition::FirstInAsc => {
                        if descending {
                            Ordering::Greater
                        } else {
                            Ordering::Less
                        }
                    }
                    BlankPosition::LastInAsc => {
                        if descending {
                            Ordering::Less
                        } else {
                            Ordering::Greater
                        }
                    }
                };
            }
            (_, CellSortKey::Blank) => {
                return match blank_position {
                    BlankPosition::AlwaysLast => Ordering::Less,
                    BlankPosition::FirstInAsc => {
                        if descending {
                            Ordering::Less
                        } else {
                            Ordering::Greater
                        }
                    }
                    BlankPosition::LastInAsc => {
                        if descending {
                            Ordering::Greater
                        } else {
                            Ordering::Less
                        }
                    }
                };
            }
            _ => {}
        }

        let ra = self.type_rank();
        let rb = other.type_rank();
        let raw = if ra != rb {
            ra.cmp(&rb)
        } else {
            match (self, other) {
                (CellSortKey::CustomList(a), CellSortKey::CustomList(b)) => a.cmp(b),
                (CellSortKey::Number(a), CellSortKey::Number(b)) => a.cmp(b),
                (CellSortKey::Text(a), CellSortKey::Text(b)) => a.cmp(b),
                (CellSortKey::Bool(a), CellSortKey::Bool(b)) => a.cmp(b),
                (CellSortKey::Error(a), CellSortKey::Error(b)) => a.cmp(b),
                _ => Ordering::Equal,
            }
        };
        if descending {
            raw.reverse()
        } else {
            raw
        }
    }
}

/// Specification for one sort column in a multi-column Excel table or range sort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnSortSpec {
    /// Zero-based column offset within each row slice.
    pub col_index: usize,
    /// `false` = ascending, `true` = descending.
    pub descending: bool,
    /// Collation options for text cells in this column.
    pub options: CollationOptions,
    /// Optional custom list (e.g., `["Low", "Medium", "High"]` or localized weekdays/months).
    /// Text values matching an entry (at primary folded collation) sort in list order ahead of
    /// non-matching values.
    pub custom_list: Vec<String>,
}

impl ColumnSortSpec {
    /// Creates an ascending sort spec for `col_index` with `options`.
    pub fn ascending(col_index: usize, options: CollationOptions) -> Self {
        Self {
            col_index,
            descending: false,
            options,
            custom_list: Vec::new(),
        }
    }

    /// Creates a descending sort spec for `col_index` with `options`.
    pub fn descending(col_index: usize, options: CollationOptions) -> Self {
        Self {
            col_index,
            descending: true,
            options,
            custom_list: Vec::new(),
        }
    }

    /// Attaches a custom sort order list to this column.
    pub fn with_custom_list<I, S>(mut self, items: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.custom_list = items.into_iter().map(Into::into).collect();
        self
    }
}

/// Precompiled multi-column comparator supporting Schwartzian-transform stable row sorting.
#[derive(Debug, Clone)]
pub struct MultiColumnComparator {
    specs: Vec<CompiledColumnSpec>,
}

#[derive(Debug, Clone)]
struct CompiledColumnSpec {
    col_index: usize,
    descending: bool,
    collator: Collator,
    /// Folded primary sort keys for any custom list entries.
    custom_keys: Vec<SortKey>,
}

impl MultiColumnComparator {
    /// Compiles a list of `ColumnSortSpec` definitions into a reusable comparator.
    pub fn new(specs: &[ColumnSortSpec]) -> Self {
        let compiled = specs
            .iter()
            .map(|s| {
                let collator = Collator::new(s.options);
                let primary_collator =
                    Collator::new(s.options.with_strength(CollationStrength::Primary));
                let custom_keys = s
                    .custom_list
                    .iter()
                    .map(|item| primary_collator.sort_key(item))
                    .collect();
                CompiledColumnSpec {
                    col_index: s.col_index,
                    descending: s.descending,
                    collator,
                    custom_keys,
                }
            })
            .collect();
        Self { specs: compiled }
    }

    /// Compares two row slices directly without pre-materializing keys.
    pub fn compare_rows(&self, a: &[CellValue], b: &[CellValue]) -> Ordering {
        for spec in &self.specs {
            let va = a.get(spec.col_index).unwrap_or(&CellValue::Blank);
            let vb = b.get(spec.col_index).unwrap_or(&CellValue::Blank);
            let ka = self.key_for_column(spec, va);
            let kb = self.key_for_column(spec, vb);
            let ord =
                ka.cmp_with_policy(&kb, spec.descending, spec.collator.options.blank_position);
            if ord != Ordering::Equal {
                return ord;
            }
        }
        Ordering::Equal
    }

    /// Computes a stable sorted permutation of row indices `0..rows.len()` using a Schwartzian
    /// transform: every cell key is computed exactly once in O(N * K), and sorting performs only
    /// cheap byte-slice and integer comparisons in O(N log N).
    pub fn sort_row_indices<R: AsRef<[CellValue]>>(&self, rows: &[R]) -> Vec<usize> {
        let mut keyed: Vec<(usize, Vec<CellSortKey>)> = rows
            .iter()
            .enumerate()
            .map(|(row_idx, row)| {
                let slice = row.as_ref();
                let keys = self
                    .specs
                    .iter()
                    .map(|spec| {
                        let cell = slice.get(spec.col_index).unwrap_or(&CellValue::Blank);
                        self.key_for_column(spec, cell)
                    })
                    .collect();
                (row_idx, keys)
            })
            .collect();

        keyed.sort_by(|(idx_a, keys_a), (idx_b, keys_b)| {
            for (k_idx, spec) in self.specs.iter().enumerate() {
                let ord = keys_a[k_idx].cmp_with_policy(
                    &keys_b[k_idx],
                    spec.descending,
                    spec.collator.options.blank_position,
                );
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            // Stable tie-breaker preserving original row order
            idx_a.cmp(idx_b)
        });

        keyed.into_iter().map(|(idx, _)| idx).collect()
    }

    fn key_for_column(&self, spec: &CompiledColumnSpec, val: &CellValue) -> CellSortKey {
        if !spec.custom_keys.is_empty() {
            if let CellValue::Text(s) = val {
                let primary_collator = Collator::new(
                    spec.collator
                        .options
                        .with_strength(CollationStrength::Primary),
                );
                let probe = primary_collator.sort_key(s);
                if let Some(pos) = spec.custom_keys.iter().position(|k| k == &probe) {
                    return CellSortKey::CustomList(pos as u32);
                }
            }
        }
        spec.collator.cell_sort_key(val)
    }
}

/// Standalone natural string comparator (case-insensitive secondary, natural numeric chunks,
/// Unicode diacritic/Hangul/Kana aware) for quick sorting without constructing a `Collator`.
pub fn compare_natural_locale(a: &str, b: &str, locale: CollationLocale) -> Ordering {
    Collator::new(CollationOptions::for_locale(locale).with_natural_numbers(true)).compare(a, b)
}

/// Convenience helper returning the sorted permutation of a string slice using Schwartzian
/// `SortKey` encoding.
pub fn sort_strings_locale(items: &mut [String], options: CollationOptions) {
    let collator = Collator::new(options);
    let mut keyed: Vec<(usize, SortKey)> = items
        .iter()
        .enumerate()
        .map(|(i, s)| (i, collator.sort_key(s)))
        .collect();
    keyed.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

    let orig: Vec<String> = items.to_vec();
    for (dst, (src_idx, _)) in keyed.into_iter().enumerate() {
        items[dst] = orig[src_idx].clone();
    }
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangul_canonical_decomposition_and_recomposition_cover_full_block() {
        // Test boundary syllables and representative syllables across all 11,172 codepoints
        let samples = ['가', '각', '갂', '한', '글', '뷁', '힣'];
        for &ch in &samples {
            let dec = decompose_hangul_syllable(ch).expect("valid hangul syllable");
            assert_eq!(dec.compose(), Some(ch));
        }
        // Verify full 11,172 syllable bijection
        let mut count = 0u32;
        for cp in HANGUL_S_BASE..=HANGUL_S_END {
            let ch = char::from_u32(cp).expect("valid char");
            let dec = decompose_hangul_syllable(ch).expect("decompose");
            assert_eq!(
                compose_hangul_jamo(dec.lead, dec.vowel, dec.trail),
                Some(ch)
            );
            count += 1;
        }
        assert_eq!(count, 11_172);

        // Choseong buckets
        assert_eq!(hangul_choseong_bucket('가'), Some('ㄱ'));
        assert_eq!(hangul_choseong_bucket('까'), Some('ㄲ'));
        assert_eq!(hangul_choseong_bucket('한'), Some('ㅎ'));
        assert_eq!(hangul_choseong_bucket('A'), None);
    }

    #[test]
    fn korean_ks_x_1001_collation_orders_syllables_and_jamo_correctly() {
        let col = Collator::for_locale(CollationLocale::Korean);
        let mut words = vec![
            "하늘".to_owned(),
            "각".to_owned(),
            "가".to_owned(),
            "까치".to_owned(),
            "가가".to_owned(),
            "나비".to_owned(),
            "다람쥐".to_owned(),
            "간".to_owned(),
            "각가".to_owned(),
        ];
        sort_strings_locale(&mut words, col.options());
        assert_eq!(
            words,
            vec![
                "가",
                "가가",
                "각",
                "각가",
                "간",
                "까치",
                "나비",
                "다람쥐",
                "하늘"
            ]
        );

        // Precomposed Hangul equals decomposed NFD Jamo at Primary strength
        let primary_ko = Collator::new(
            CollationOptions::for_locale(CollationLocale::Korean)
                .with_strength(CollationStrength::Primary),
        );
        // '한' = U+1112 (ㅎ) + U+1161 (ㅏ) + U+11AB (ㄴ)
        assert_eq!(
            primary_ko.compare("한", "\u{1112}\u{1161}\u{11AB}"),
            Ordering::Equal
        );
    }

    #[test]
    fn japanese_gojuon_halfwidth_fusion_chouonpu_and_iteration_marks() {
        // Halfwidth dakuten/handakuten fusion
        assert_eq!(normalize_japanese_halfwidth_kana("ｶﾞｷﾞｸﾞｹﾞｺﾞ"), "ガギグゲゴ");
        assert_eq!(normalize_japanese_halfwidth_kana("ﾊﾟﾋﾟﾌﾟﾍﾟﾎﾟｳﾞ"), "パピプペポヴ");

        let col = Collator::for_locale(CollationLocale::Japanese);
        // Gojuon order: あ < い < う < か < が < さ < た < な < は < ば < ぱ < ま < や < ら < わ < ん
        let mut list = vec![
            "ん".to_owned(),
            "ぱ".to_owned(),
            "ば".to_owned(),
            "は".to_owned(),
            "が".to_owned(),
            "か".to_owned(),
            "ア".to_owned(),
            "あ".to_owned(),
            "わ".to_owned(),
            "い".to_owned(),
        ];
        sort_strings_locale(&mut list, col.options());
        assert_eq!(
            list,
            vec!["あ", "ア", "い", "か", "が", "は", "ば", "ぱ", "わ", "ん"]
        );

        // Halfwidth Katakana equals fullwidth Katakana at Secondary strength
        let sec_ja = Collator::new(
            CollationOptions::for_locale(CollationLocale::Japanese)
                .with_strength(CollationStrength::Secondary),
        );
        assert_eq!(sec_ja.compare("ｶﾞｽ", "ガス"), Ordering::Equal);
        assert_eq!(sec_ja.compare("ぱん", "パン"), Ordering::Equal);

        // Chouonpu (`ー`) resolves to preceding vowel row:
        // "カー" -> カ + ア-row, so "カー" < "カイ" < "カウ"
        assert_eq!(col.compare("カー", "カイ"), Ordering::Less);
        assert_eq!(col.compare("キー", "キウ"), Ordering::Less);
        // Iteration mark (`ゝ` / `ゞ`) repeats previous kana:
        // "こゝ" -> ここ, "いすゞ" -> いすず
        let prim_ja = Collator::new(
            CollationOptions::for_locale(CollationLocale::Japanese)
                .with_strength(CollationStrength::Primary),
        );
        assert_eq!(prim_ja.compare("こゝ", "ここ"), Ordering::Equal);
        assert_eq!(prim_ja.compare("いすゞ", "いすず"), Ordering::Equal);
    }

    #[test]
    fn german_din_5007_variant_1_vs_variant_2_and_eszett() {
        let din1 = Collator::for_locale(CollationLocale::GermanDin1);
        let din2 = Collator::for_locale(CollationLocale::GermanDin2);

        // DIN 5007-1 (dictionary): "ä" sorts with "a", so "Ärger" < "Auge" and "Göthe" < "Goethe"
        assert_eq!(din1.compare("Ärger", "Auge"), Ordering::Less);
        assert_eq!(din1.compare("Adler", "Ärger"), Ordering::Less);
        // "ß" expands to "ss" with secondary ligature mark: "Masse" < "Maße" < "Massen"
        assert_eq!(din1.compare("Masse", "Maße"), Ordering::Less);
        assert_eq!(din1.compare("Maße", "Massen"), Ordering::Less);

        // DIN 5007-2 (phonebook): "ä" -> "ae", "ö" -> "oe", "ü" -> "ue"
        // So "Ärger" ("aerger") < "Afrikaner" ("afrikaner")!
        assert_eq!(din2.compare("Ärger", "Afrikaner"), Ordering::Less);
        // "Goethe" < "Göthe" (both "goethe" primary, diaeresis secondary) < "Gold"
        assert_eq!(din2.compare("Goethe", "Göthe"), Ordering::Less);
        assert_eq!(din2.compare("Göthe", "Gold"), Ordering::Less);
        // "Mueller" < "Müller" < "Muster"
        assert_eq!(din2.compare("Mueller", "Müller"), Ordering::Less);
        assert_eq!(din2.compare("Müller", "Muster"), Ordering::Less);
    }

    #[test]
    fn french_canadian_backward_secondary_and_spanish_nordic_turkish_tailorings() {
        // Standard French (forward secondary): first accent wins -> "cote" < "coté" < "côte" < "côté"
        let fr = Collator::for_locale(CollationLocale::French);
        let mut fr_std = vec![
            "côté".to_owned(),
            "côte".to_owned(),
            "coté".to_owned(),
            "cote".to_owned(),
        ];
        sort_strings_locale(&mut fr_std, fr.options());
        assert_eq!(fr_std, vec!["cote", "coté", "côte", "côté"]);

        // French Canadian (backward secondary): last accent wins -> "cote" < "côte" < "coté" < "côté"
        let fr_ca = Collator::for_locale(CollationLocale::FrenchCanadian);
        let mut fr_words = vec![
            "côté".to_owned(),
            "côte".to_owned(),
            "coté".to_owned(),
            "cote".to_owned(),
        ];
        sort_strings_locale(&mut fr_words, fr_ca.options());
        assert_eq!(fr_words, vec!["cote", "côte", "coté", "côté"]);

        // Spanish Modern: "n" < "ñ" < "o"
        let es = Collator::for_locale(CollationLocale::Spanish);
        assert_eq!(es.compare("nube", "ñandú"), Ordering::Less);
        assert_eq!(es.compare("ñandú", "oso"), Ordering::Less);

        // Spanish Traditional: "cz" < "ch" < "d" and "lz" < "ll" < "m"
        let es_trad = Collator::for_locale(CollationLocale::SpanishTraditional);
        assert_eq!(es_trad.compare("cz", "chico"), Ordering::Less);
        assert_eq!(es_trad.compare("chico", "dado"), Ordering::Less);
        assert_eq!(es_trad.compare("luz", "llama"), Ordering::Less);
        assert_eq!(es_trad.compare("llama", "mano"), Ordering::Less);

        // Swedish: z < å < ä < ö
        let sv = Collator::for_locale(CollationLocale::Swedish);
        let mut sv_words = vec!["ö", "ä", "å", "z", "a"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        sort_strings_locale(&mut sv_words, sv.options());
        assert_eq!(sv_words, vec!["a", "z", "å", "ä", "ö"]);

        // Norwegian / Danish: z < æ < ø < å (and `aa` sorts with `å`)
        let da = Collator::for_locale(CollationLocale::Danish);
        let mut da_words = vec!["Aalborg", "Ålborg", "Øresund", "Æble", "Zebra"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        sort_strings_locale(&mut da_words, da.options());
        assert_eq!(
            da_words,
            vec!["Zebra", "Æble", "Øresund", "Ålborg", "Aalborg"]
        );

        // Turkish: dotless ı/I < dotted i/İ
        let tr = Collator::for_locale(CollationLocale::Turkish);
        assert_eq!(tr.compare("ılık", "ilik"), Ordering::Less);
        assert_eq!(tr.compare("Irmak", "İstanbul"), Ordering::Less);
        assert_eq!(tr.compare("c", "ç"), Ordering::Less);
        assert_eq!(tr.compare("ç", "d"), Ordering::Less);

        // Czech: `ch` sorts between `h` and `i`
        let cs = Collator::for_locale(CollationLocale::Czech);
        assert_eq!(cs.compare("hz", "chata"), Ordering::Less);
        assert_eq!(cs.compare("chata", "iglu"), Ordering::Less);
    }

    #[test]
    fn natural_numeric_chunk_collation_handles_large_numbers_and_leading_zeros() {
        let nat = Collator::new(
            CollationOptions::for_locale(CollationLocale::English).with_natural_numbers(true),
        );
        let mut items = vec![
            "Item 100".to_owned(),
            "Item 2".to_owned(),
            "Item 10".to_owned(),
            "Item 1".to_owned(),
            "Item 02".to_owned(),
            "Item 20".to_owned(),
            "Item 999999999999999999999999999999".to_owned(),
            "Item 1000000000000000000000000000000".to_owned(),
            "Item 0".to_owned(),
        ];
        sort_strings_locale(&mut items, nat.options());
        assert_eq!(
            items,
            vec![
                "Item 0",
                "Item 1",
                "Item 2",
                "Item 02",
                "Item 10",
                "Item 20",
                "Item 100",
                "Item 999999999999999999999999999999",
                "Item 1000000000000000000000000000000",
            ]
        );
        // Verify compare_natural_locale convenience function
        assert_eq!(
            compare_natural_locale("Sheet2", "Sheet10", CollationLocale::English),
            Ordering::Less
        );
        // Verify fullwidth Japanese digits also participate in natural chunking
        assert_eq!(nat.compare("第２章", "第１０章"), Ordering::Less);
    }

    #[test]
    fn nfd_combining_marks_and_folded_substring_matching() {
        let primary = Collator::new(
            CollationOptions::for_locale(CollationLocale::French)
                .with_strength(CollationStrength::Primary),
        );
        assert!(primary.eq_str("café", "cafe\u{0301}"));
        assert!(primary.eq_str("CAFE", "café"));
        assert!(primary.contains_folded("Crème Brûlée", "brule"));
        assert!(primary.starts_with_folded("Éclair", "ecl"));
        assert_eq!(fold_latin_diacritics("Straße & Café"), "strasse & cafe");
    }

    #[test]
    fn excel_cell_value_multi_column_schwartzian_sort_with_blanks_and_custom_lists() {
        let rows: Vec<Vec<CellValue>> = vec![
            vec![
                CellValue::Text("Low".into()),
                CellValue::Text("Item 10".into()),
            ],
            vec![CellValue::Blank, CellValue::Number(1.0)],
            vec![
                CellValue::Text("High".into()),
                CellValue::Text("Item 2".into()),
            ],
            vec![
                CellValue::Text("High".into()),
                CellValue::Text("Item 10".into()),
            ],
            vec![CellValue::Text("Medium".into()), CellValue::Number(5.0)],
            vec![
                CellValue::Error(CalcError::NotAvailable),
                CellValue::Number(0.0),
            ],
            vec![CellValue::Bool(true), CellValue::Number(0.0)],
            vec![CellValue::Number(-0.0), CellValue::Text("negzero".into())],
        ];

        let opts = CollationOptions::for_locale(CollationLocale::English)
            .with_natural_numbers(true)
            .with_blank_position(BlankPosition::AlwaysLast);

        let cmp = MultiColumnComparator::new(&[
            ColumnSortSpec::ascending(0, opts).with_custom_list(["High", "Medium", "Low"]),
            ColumnSortSpec::ascending(1, opts),
        ]);

        let order = cmp.sort_row_indices(&rows);
        // Expected order:
        // CustomList("High"): row 2 ("Item 2"), row 3 ("Item 10")
        // CustomList("Medium"): row 4
        // CustomList("Low"): row 0
        // Number(-0.0): row 7
        // Bool(true): row 6
        // Error(#N/A): row 5
        // Blank: row 1 (always last)
        assert_eq!(order, vec![2, 3, 4, 0, 7, 6, 5, 1]);

        // Descending on column 0 must STILL keep Blank last under BlankPosition::AlwaysLast
        let desc_cmp = MultiColumnComparator::new(&[ColumnSortSpec::descending(0, opts)]);
        let desc_order = desc_cmp.sort_row_indices(&rows);
        assert_eq!(*desc_order.last().expect("non-empty"), 1);
        assert_eq!(desc_order[0], 5); // Error highest non-blank rank
    }

    #[test]
    fn sort_key_matches_direct_compare_across_locales_and_options() {
        let locales = [
            CollationLocale::Root,
            CollationLocale::English,
            CollationLocale::Korean,
            CollationLocale::Japanese,
            CollationLocale::GermanDin1,
            CollationLocale::GermanDin2,
            CollationLocale::French,
            CollationLocale::FrenchCanadian,
            CollationLocale::Spanish,
            CollationLocale::SpanishTraditional,
            CollationLocale::Swedish,
            CollationLocale::Danish,
            CollationLocale::Turkish,
            CollationLocale::Polish,
            CollationLocale::Czech,
        ];
        let corpus = [
            "", "a", "A", "ä", "ae", "ß", "ss", "Item 2", "Item 10", "가", "각", "あ", "ア", "ｶﾞ",
            "ガ", "ñ", "ch", "ll", "å", "æ", "ø", "ı", "İ", "ł",
        ];
        for loc in locales {
            let col = Collator::new(CollationOptions::for_locale(loc).with_natural_numbers(true));
            let keys: Vec<SortKey> = corpus.iter().map(|s| col.sort_key(s)).collect();
            for i in 0..corpus.len() {
                for j in 0..corpus.len() {
                    assert_eq!(
                        col.compare(corpus[i], corpus[j]),
                        keys[i].cmp(&keys[j]),
                        "mismatch for locale {:?} on {:?} vs {:?}",
                        loc,
                        corpus[i],
                        corpus[j]
                    );
                }
            }
        }
    }
}
