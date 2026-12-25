//! Complete Unicode natural and locale-aware collation engine for spreadsheet grid sorting,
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
//! - spreadsheet `CellValue` type-precedence collation and multi-column row sorting with custom lists.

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
    /// spreadsheet default: blank cells ALWAYS sort last, in both ascending and descending sorts.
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

mod collator;
mod elements;
mod scripts;
#[cfg(test)]
mod tests;

pub use collator::{
    calc_error_rank, canonical_f64_order_bits, compare_natural_locale, sort_strings_locale,
    CellSortKey, Collator, ColumnSortSpec, MultiColumnComparator,
};
pub use elements::SortKey;
use elements::*;
use scripts::*;
pub use scripts::{
    compose_hangul_jamo, decompose_hangul_syllable, fold_latin_diacritics, hangul_choseong_bucket,
    normalize_japanese_halfwidth_kana, HangulDecomposition, HANGUL_L_BASE, HANGUL_L_COUNT,
    HANGUL_N_COUNT, HANGUL_S_BASE, HANGUL_S_COUNT, HANGUL_S_END, HANGUL_T_BASE, HANGUL_T_COUNT,
    HANGUL_V_BASE, HANGUL_V_COUNT,
};
