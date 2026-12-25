#[cfg(test)]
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
        "", "a", "A", "ä", "ae", "ß", "ss", "Item 2", "Item 10", "가", "각", "あ", "ア", "ｶﾞ", "ガ",
        "ñ", "ch", "ll", "å", "æ", "ø", "ı", "İ", "ł",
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
