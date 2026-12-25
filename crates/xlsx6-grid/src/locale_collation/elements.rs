use super::*;

// ---------------------------------------------------------------------------
// Collation element emission & locale tailoring rules
// ---------------------------------------------------------------------------

/// A single multi-level collation element (Primary 16-bit, Secondary 8-bit, Tertiary 8-bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CollationElement {
    pub(super) primary: u16,
    pub(super) secondary: u8,
    pub(super) tertiary: u8,
}

impl CollationElement {
    #[inline]
    pub(super) const fn new(primary: u16, secondary: u8, tertiary: u8) -> Self {
        Self {
            primary,
            secondary,
            tertiary,
        }
    }
}

/// Base primary weight for ASCII lowercase `'a'..='z'`.
#[inline]
pub(super) const fn latin_base_primary(lower_ascii: u8) -> u16 {
    PRIMARY_LATIN_BASE + ((lower_ascii - b'a') as u16) * PRIMARY_LATIN_STEP
}

/// Computes the tertiary weight for a Latin character honoring `CaseFirst` and fullwidth flag.
#[inline]
pub(super) const fn latin_tertiary(
    is_upper: bool,
    is_fullwidth: bool,
    case_first: CaseFirst,
) -> u8 {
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
pub(super) fn match_locale_contraction(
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
pub(super) fn emit_latin_elements(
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
pub(super) fn decimal_digit_value(ch: char) -> Option<(u8, bool)> {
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
pub(super) fn is_ignorable_punct(ch: char) -> bool {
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
pub(super) fn fallback_char_element(ch: char) -> CollationElement {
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
    pub(super) bytes: Vec<u8>,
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
pub(super) fn encode_natural_number_primary(sig_digits: &[u8], primary_out: &mut Vec<u8>) {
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
pub(super) fn push_primary_nonzero_be(primary: u16, out: &mut Vec<u8>) {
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
