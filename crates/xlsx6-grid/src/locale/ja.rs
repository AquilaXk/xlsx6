use super::{CurrencyPlacement, DateOrder, GridLocaleId, LocaleSpec};

pub static JA_JP_LOCALE: LocaleSpec = LocaleSpec {
    id: GridLocaleId::JaJp,
    bcp47: "ja-JP",
    primary_lcid: 0x0411,
    decimal_sep: '.',
    group_sep: ',',
    alt_group_sep: None,
    list_sep: ',',
    array_col_sep: ',',
    array_row_sep: ';',
    date_sep: '/',
    time_sep: ':',
    date_order: DateOrder::Ymd,
    currency_symbol: "¥",
    currency_code: "JPY",
    currency_placement: CurrencyPlacement::PrefixNoSpace,
    bool_true: "TRUE",
    bool_false: "FALSE",
    am_text: "午前",
    pm_text: "午後",
    am_short: "午前",
    pm_short: "午後",
    months_full: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_genitive: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_narrow: [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
    ],
    weekdays_full: [
        "日曜日",
        "月曜日",
        "火曜日",
        "水曜日",
        "木曜日",
        "金曜日",
        "土曜日",
    ],
    weekdays_short: ["日", "月", "火", "水", "木", "金", "土"],
    weekdays_narrow: ["日", "月", "火", "水", "木", "金", "土"],
    short_date_format: "yyyy/mm/dd",
    long_date_format: "yyyy\"年\"m\"月\"d\"日\"",
    short_time_format: "h:mm",
    long_time_format: "h:mm:ss",
    datetime_format: "yyyy/mm/dd h:mm",
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WarekiEra {
    pub latin_letter: &'static str,
    pub short_kanji: &'static str,
    pub full_kanji: &'static str,
    pub era_year: i32,
}

pub fn resolve_wareki_era(year: i32, month: u8, day: u8) -> Option<WarekiEra> {
    let ymd = year * 10_000 + (month as i32) * 100 + (day as i32);
    if ymd >= 2019_0501 {
        Some(WarekiEra {
            latin_letter: "R",
            short_kanji: "令",
            full_kanji: "令和",
            era_year: year - 2018,
        })
    } else if ymd >= 1989_0108 {
        Some(WarekiEra {
            latin_letter: "H",
            short_kanji: "平",
            full_kanji: "平成",
            era_year: year - 1988,
        })
    } else if ymd >= 1926_1225 {
        Some(WarekiEra {
            latin_letter: "S",
            short_kanji: "昭",
            full_kanji: "昭和",
            era_year: year - 1925,
        })
    } else if ymd >= 1912_0730 {
        Some(WarekiEra {
            latin_letter: "T",
            short_kanji: "大",
            full_kanji: "大正",
            era_year: year - 1911,
        })
    } else if ymd >= 1868_0908 {
        Some(WarekiEra {
            latin_letter: "M",
            short_kanji: "明",
            full_kanji: "明治",
            era_year: year - 1867,
        })
    } else {
        None
    }
}

pub fn builtin_ja_jp(id: u16) -> Option<&'static str> {
    match id {
        0 => Some("General"),
        1 => Some("0"),
        2 => Some("0.00"),
        3 => Some("#,##0"),
        4 => Some("#,##0.00"),
        5 => Some("¥#,##0;-¥#,##0"),
        6 => Some("¥#,##0;[Red]-¥#,##0"),
        7 => Some("¥#,##0.00;-¥#,##0.00"),
        8 => Some("¥#,##0.00;[Red]-¥#,##0.00"),
        9 => Some("0%"),
        10 => Some("0.00%"),
        11 => Some("0.00E+00"),
        12 => Some("# ?/?"),
        13 => Some("# ??/??"),
        14 => Some("yyyy/m/d"),
        15 => Some("d-mmm-yy"),
        16 => Some("d-mmm"),
        17 => Some("mmm-yy"),
        18 => Some("h:mm AM/PM"),
        19 => Some("h:mm:ss AM/PM"),
        20 => Some("h:mm"),
        21 => Some("h:mm:ss"),
        22 => Some("yyyy/m/d h:mm"),
        27 => Some("ge.m.d"),
        28 => Some("ggge\"年\"m\"月\"d\"日\""),
        29 => Some("ggge\"年\"m\"月\"d\"日\""),
        30 => Some("m/d/yy"),
        31 => Some("yyyy\"年\"m\"月\"d\"日\""),
        32 => Some("h\"時\"mm\"分\""),
        33 => Some("h\"時\"mm\"分\"ss\"秒\""),
        34 => Some("yyyy\"年\"m\"月\""),
        35 => Some("m\"月\"d\"日\""),
        36 => Some("ge.m.d"),
        37 => Some("#,##0;-#,##0"),
        38 => Some("#,##0;[Red]-#,##0"),
        39 => Some("#,##0.00;-#,##0.00"),
        40 => Some("#,##0.00;[Red]-#,##0.00"),
        41 => Some("_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)"),
        42 => Some("_(¥* #,##0_);_(¥* (#,##0);_(¥* \"-\"_);_(@_)"),
        43 => Some("_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)"),
        44 => Some("_(¥* #,##0.00_);_(¥* (#,##0.00);_(¥* \"-\"??_);_(@_)"),
        45 => Some("mm:ss"),
        46 => Some("[h]:mm:ss"),
        47 => Some("mm:ss.0"),
        48 => Some("##0.0E+0"),
        49 => Some("@"),
        50 => Some("ggge\"年\"m\"月\""),
        51 => Some("m\"月\"d\"日\""),
        52 => Some("yyyy\"年\"m\"月\""),
        53 => Some("m\"月\"d\"日\""),
        54 => Some("ggge\"年\"m\"月\"d\"日\""),
        55 => Some("yyyy\"年\"m\"月\""),
        56 => Some("m\"月\"d\"日\""),
        57 => Some("ge.m.d"),
        58 => Some("ggge\"年\"m\"月\"d\"日\""),
        _ => None,
    }
}

const JA_KANJI_STD: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
const JA_KANJI_DAIJI: [char; 10] = ['零', '壱', '弐', '参', '四', '伍', '六', '七', '八', '九'];
const JA_ZENKAKU: [char; 10] = ['０', '１', '２', '３', '４', '５', '６', '７', '８', '９'];

const JA_SMALL_STD: [&str; 4] = ["", "十", "百", "千"];
const JA_SMALL_DAIJI: [&str; 4] = ["", "拾", "百", "阡"];
const JA_BIG_STD: [&str; 5] = ["", "万", "億", "兆", "京"];
const JA_BIG_DAIJI: [&str; 5] = ["", "萬", "億", "兆", "京"];

pub fn format_japanese_dbnum(val: u128, mode: u8) -> String {
    match mode {
        1 => format_ja_kanji(val, &JA_KANJI_STD, &JA_SMALL_STD, &JA_BIG_STD, false),
        2 => format_ja_kanji(val, &JA_KANJI_DAIJI, &JA_SMALL_DAIJI, &JA_BIG_DAIJI, true),
        3 => to_zenkaku_ascii(&val.to_string()),
        _ => val.to_string(),
    }
}

pub fn to_zenkaku_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            out.push(JA_ZENKAKU[(ch as u8 - b'0') as usize]);
        } else if ch == ',' {
            out.push('，');
        } else if ch == '.' {
            out.push('．');
        } else if ch == '-' {
            out.push('－');
        } else {
            out.push(ch);
        }
    }
    out
}

fn format_ja_kanji(
    mut val: u128,
    digits: &[char; 10],
    small: &[&str; 4],
    big: &[&str; 5],
    explicit_ones: bool,
) -> String {
    if val == 0 {
        return digits[0].to_string();
    }
    let mut groups = [0u16; 5];
    let mut count = 0usize;
    while val > 0 && count < 5 {
        groups[count] = (val % 10_000) as u16;
        val /= 10_000;
        count += 1;
    }
    let mut out = String::new();
    for gi in (0..count).rev() {
        let g = groups[gi];
        if g == 0 {
            continue;
        }
        let sub = [g % 10, (g / 10) % 10, (g / 100) % 10, (g / 1000) % 10];
        for si in (0..4).rev() {
            let d = sub[si] as usize;
            if d == 0 {
                continue;
            }
            if d == 1 && si > 0 && !explicit_ones {
                out.push_str(small[si]);
            } else {
                out.push(digits[d]);
                out.push_str(small[si]);
            }
        }
        out.push_str(big[gi]);
    }
    out
}
