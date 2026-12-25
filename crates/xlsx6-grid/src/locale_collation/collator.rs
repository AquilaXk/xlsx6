use super::*;

// ---------------------------------------------------------------------------
// Core Collator engine
// ---------------------------------------------------------------------------

/// Locale-aware Unicode collator supporting natural numeric chunks, Hangul KS X 1001,
/// Japanese Gojuon + halfwidth normalization, Latin diacritics & contractions, and
/// spreadsheet `CellValue` sorting.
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

    /// Compares two spreadsheet `CellValue`s using spreadsheet type precedence (`Number < Text < Bool < Error`)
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

    pub(super) fn compare_non_blank_cells(&self, a: &CellValue, b: &CellValue) -> Ordering {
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
    pub(super) fn can_use_fast_ascii_path(&self) -> bool {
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

    pub(super) fn compare_ascii_fast(&self, a: &[u8], b: &[u8]) -> Ordering {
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

    pub(super) fn primary_only_bytes(&self, input: &str) -> Vec<u8> {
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
    pub(super) fn extract_levels(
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
pub(super) const fn ascii_primary_weight(b: u8) -> u16 {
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
// spreadsheet CellValue type precedence & canonical ordering helpers
// ---------------------------------------------------------------------------

/// spreadsheet cell value type precedence rank: Number(0) < Text(1) < Bool(2) < Error(3) < Blank(4).
#[inline]
pub(super) const fn cell_type_rank(val: &CellValue) -> u8 {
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

/// Deterministic spreadsheet error rank for stable sorting across all `CalcError` variants.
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
    pub(super) fn type_rank(&self) -> u8 {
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

/// Specification for one sort column in a multi-column spreadsheet table or range sort.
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
pub(super) struct CompiledColumnSpec {
    pub(super) col_index: usize,
    pub(super) descending: bool,
    pub(super) collator: Collator,
    /// Folded primary sort keys for any custom list entries.
    pub(super) custom_keys: Vec<SortKey>,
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

    pub(super) fn key_for_column(&self, spec: &CompiledColumnSpec, val: &CellValue) -> CellSortKey {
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
