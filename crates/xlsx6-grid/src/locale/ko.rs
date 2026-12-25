use super::{CurrencyPlacement, DateOrder, GridLocaleId, LocaleSpec};

pub static KO_KR_LOCALE: LocaleSpec = LocaleSpec {
    id: GridLocaleId::KoKr,
    bcp47: "ko-KR",
    primary_lcid: 0x0412,
    decimal_sep: '.',
    group_sep: ',',
    alt_group_sep: None,
    list_sep: ',',
    array_col_sep: ',',
    array_row_sep: ';',
    date_sep: '-',
    time_sep: ':',
    date_order: DateOrder::Ymd,
    currency_symbol: "₩",
    currency_code: "KRW",
    currency_placement: CurrencyPlacement::PrefixNoSpace,
    bool_true: "참",
    bool_false: "거짓",
    am_text: "오전",
    pm_text: "오후",
    am_short: "오전",
    pm_short: "오후",
    months_full: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    months_genitive: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    months_short: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    months_narrow: [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
    ],
    weekdays_full: [
        "일요일",
        "월요일",
        "화요일",
        "수요일",
        "목요일",
        "금요일",
        "토요일",
    ],
    weekdays_short: ["일", "월", "화", "수", "목", "금", "토"],
    weekdays_narrow: ["일", "월", "화", "수", "목", "금", "토"],
    short_date_format: "yyyy-mm-dd",
    long_date_format: "yyyy\"년\" m\"월\" d\"일\" dddd",
    short_time_format: "AM/PM h:mm",
    long_time_format: "AM/PM h:mm:ss",
    datetime_format: "yyyy-mm-dd h:mm",
};

pub fn builtin_ko_kr(id: u16) -> Option<&'static str> {
    match id {
        0 => Some("General"),
        1 => Some("0"),
        2 => Some("0.00"),
        3 => Some("#,##0"),
        4 => Some("#,##0.00"),
        5 => Some("₩#,##0;-₩#,##0"),
        6 => Some("₩#,##0;[Red]-₩#,##0"),
        7 => Some("₩#,##0.00;-₩#,##0.00"),
        8 => Some("₩#,##0.00;[Red]-₩#,##0.00"),
        9 => Some("0%"),
        10 => Some("0.00%"),
        11 => Some("0.00E+00"),
        12 => Some("# ?/?"),
        13 => Some("# ??/??"),
        14 => Some("yyyy-mm-dd"),
        15 => Some("yy-mmm-d"),
        16 => Some("mmm-d"),
        17 => Some("yy-mmm"),
        18 => Some("AM/PM h:mm"),
        19 => Some("AM/PM h:mm:ss"),
        20 => Some("h:mm"),
        21 => Some("h:mm:ss"),
        22 => Some("yyyy-mm-dd h:mm"),
        27 => Some("yyyy\"년\" m\"월\" d\"일\""),
        28 => Some("mm-dd"),
        29 => Some("mm-dd"),
        30 => Some("mm-dd-yy"),
        31 => Some("yyyy\"년\" m\"월\" d\"일\""),
        32 => Some("h\"시\" mm\"분\""),
        33 => Some("h\"시\" mm\"분\" ss\"초\""),
        34 => Some("AM/PM h\"시\" mm\"분\""),
        35 => Some("AM/PM h\"시\" mm\"분\" ss\"초\""),
        36 => Some("yyyy\"년\" m\"월\""),
        37 => Some("#,##0;-#,##0"),
        38 => Some("#,##0;[Red]-#,##0"),
        39 => Some("#,##0.00;-#,##0.00"),
        40 => Some("#,##0.00;[Red]-#,##0.00"),
        41 => Some("_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)"),
        42 => Some("_(₩* #,##0_);_(₩* (#,##0);_(₩* \"-\"_);_(@_)"),
        43 => Some("_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)"),
        44 => Some("_(₩* #,##0.00_);_(₩* (#,##0.00);_(₩* \"-\"??_);_(@_)"),
        45 => Some("mm:ss"),
        46 => Some("[h]:mm:ss"),
        47 => Some("mm:ss.0"),
        48 => Some("##0.0E+0"),
        49 => Some("@"),
        50 => Some("yyyy\"년\" m\"월\""),
        51 => Some("m\"월\" d\"일\""),
        52 => Some("yyyy\"년\" m\"월\""),
        53 => Some("m\"월\" d\"일\""),
        54 => Some("yyyy\"년\" m\"월\" d\"일\""),
        55 => Some("AM/PM h\"시\" mm\"분\""),
        56 => Some("AM/PM h\"시\" mm\"분\" ss\"초\""),
        57 => Some("yyyy\"년\" m\"월\""),
        58 => Some("m\"월\" d\"일\""),
        _ => None,
    }
}

const KO_HANJA_STD: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
const KO_HANJA_FIN: [char; 10] = ['零', '壹', '貳', '參', '肆', '伍', '陸', '柒', '捌', '玖'];
const KO_HANGUL_DIG: [char; 10] = ['영', '일', '이', '삼', '사', '오', '육', '칠', '팔', '구'];

const KO_SMALL_HANJA_STD: [&str; 4] = ["", "十", "百", "千"];
const KO_SMALL_HANJA_FIN: [&str; 4] = ["", "拾", "百", "仟"];
const KO_SMALL_HANGUL: [&str; 4] = ["", "십", "백", "천"];

const KO_BIG_HANJA: [&str; 5] = ["", "萬", "億", "兆", "京"];
const KO_BIG_HANGUL: [&str; 5] = ["", "만", "억", "조", "경"];

pub fn format_korean_dbnum(val: u128, mode: u8) -> String {
    match mode {
        1 => format_ko_positional(
            val,
            &KO_HANJA_STD,
            &KO_SMALL_HANJA_STD,
            &KO_BIG_HANJA,
            false,
        ),
        2 => format_ko_positional(val, &KO_HANJA_FIN, &KO_SMALL_HANJA_FIN, &KO_BIG_HANJA, true),
        3 => format_ko_hangul_mixed(val),
        4 => format_ko_positional(val, &KO_HANGUL_DIG, &KO_SMALL_HANGUL, &KO_BIG_HANGUL, false),
        _ => val.to_string(),
    }
}

fn format_ko_positional(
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
    let mut g_count = 0usize;
    while val > 0 && g_count < 5 {
        groups[g_count] = (val % 10_000) as u16;
        val /= 10_000;
        g_count += 1;
    }
    let mut out = String::new();
    for gi in (0..g_count).rev() {
        let g = groups[gi];
        if g == 0 {
            continue;
        }
        let d3 = (g / 1000) % 10;
        let d2 = (g / 100) % 10;
        let d1 = (g / 10) % 10;
        let d0 = g % 10;
        let sub = [d0, d1, d2, d3];
        for si in (0..4).rev() {
            let d = sub[si] as usize;
            if d == 0 {
                continue;
            }
            if d == 1 && si > 0 && !explicit_ones {
                out.push_str(small[si]);
            } else if d == 1 && si == 0 && gi == 1 && g == 1 && !explicit_ones && digits[1] == '일'
            {
            } else {
                out.push(digits[d]);
                out.push_str(small[si]);
            }
        }
        out.push_str(big[gi]);
    }
    out
}

fn format_ko_hangul_mixed(mut val: u128) -> String {
    if val == 0 {
        return "0".to_owned();
    }
    let mut groups = [0u16; 5];
    let mut g_count = 0usize;
    while val > 0 && g_count < 5 {
        groups[g_count] = (val % 10_000) as u16;
        val /= 10_000;
        g_count += 1;
    }
    let mut out = String::new();
    for gi in (0..g_count).rev() {
        let g = groups[gi];
        if g == 0 {
            continue;
        }
        out.push_str(&g.to_string());
        out.push_str(KO_BIG_HANGUL[gi]);
    }
    out
}
