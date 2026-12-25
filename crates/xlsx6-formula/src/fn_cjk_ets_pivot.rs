#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use crate::array_val::{ArrayGrid, MAX_ARRAY_CELL_BUDGET, MAX_CELL_TEXT_CHARS};
use crate::fn_special_dist::fn_norm_inv;
use crate::fn_stat_text::excel_wildcard_match;
use crate::normalize_excel_f64;
use crate::optimizer::WorkbookView;
use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, SheetId, SparseSheet};

#[inline]
pub fn is_dbcs_wide_char(ch: char) -> bool {
    let u = ch as u32;
    // Halfwidth Katakana & ASCII are 1 byte in CP932/CP949/CP936/CP950; CJK, Hangul, Kana, Fullwidth are 2 bytes
    if u <= 0x007F || (0xFF61..=0xFF9F).contains(&u) {
        return false;
    }
    (0x1100..=0x11FF).contains(&u)
        || (0x2E80..=0x9FFF).contains(&u)
        || (0xAC00..=0xD7AF).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE6F).contains(&u)
        || (0xFF01..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x3000..=0x30FF).contains(&u)
        || (0x3130..=0x318F).contains(&u)
        || (0x20000..=0x2FA1F).contains(&u)
        || matches!(
            u,
            0x00A2
                | 0x00A3
                | 0x00A5
                | 0x00A6
                | 0x00AC
                | 0x00AF
                | 0x00B0
                | 0x00B1
                | 0x00B4
                | 0x00B6
                | 0x00D7
                | 0x00F7
                | 0x2010..=0x266F
        )
}

#[inline]
pub fn dbcs_char_width(ch: char) -> usize {
    if is_dbcs_wide_char(ch) {
        2
    } else {
        1
    }
}

pub fn fn_lenb(s: &str) -> usize {
    s.chars().map(dbcs_char_width).sum()
}

/// Slices a string by 0-based DBCS byte interval `[start_b, end_b)`, emitting `' '` when a 2-byte character is split.
fn slice_dbcs_window(s: &str, start_b: usize, end_b: usize) -> Result<String, CalcError> {
    if start_b >= end_b {
        return Ok(String::new());
    }
    let mut out = String::new();
    let mut out_chars = 0usize;
    let mut cur_b = 0usize;
    for ch in s.chars() {
        let w = dbcs_char_width(ch);
        let ch_start = cur_b;
        let ch_end = cur_b + w;
        cur_b = ch_end;
        if ch_end <= start_b {
            continue;
        }
        if ch_start >= end_b {
            break;
        }
        if ch_start >= start_b && ch_end <= end_b {
            out_chars += 1;
            if out_chars > MAX_CELL_TEXT_CHARS {
                return Err(CalcError::Value);
            }
            out.push(ch);
        } else {
            // Split 2-byte character boundary produces single-byte ASCII space per overlapped byte
            let overlap = ch_end.min(end_b) - ch_start.max(start_b);
            for _ in 0..overlap {
                out_chars += 1;
                if out_chars > MAX_CELL_TEXT_CHARS {
                    return Err(CalcError::Value);
                }
                out.push(' ');
            }
        }
    }
    Ok(out)
}

pub fn fn_leftb(s: &str, num_bytes: i64) -> Result<String, CalcError> {
    if num_bytes < 0 {
        return Err(CalcError::Value);
    }
    let total = fn_lenb(s);
    let end = (num_bytes as usize).min(total);
    slice_dbcs_window(s, 0, end)
}

pub fn fn_rightb(s: &str, num_bytes: i64) -> Result<String, CalcError> {
    if num_bytes < 0 {
        return Err(CalcError::Value);
    }
    let total = fn_lenb(s);
    let take = (num_bytes as usize).min(total);
    slice_dbcs_window(s, total - take, total)
}

pub fn fn_midb(s: &str, start_byte: i64, num_bytes: i64) -> Result<String, CalcError> {
    if start_byte < 1 || num_bytes < 0 {
        return Err(CalcError::Value);
    }
    let total = fn_lenb(s);
    let st0 = (start_byte as usize) - 1;
    if st0 >= total || num_bytes == 0 {
        return Ok(String::new());
    }
    let end0 = st0.saturating_add(num_bytes as usize).min(total);
    slice_dbcs_window(s, st0, end0)
}

pub fn fn_replaceb(
    old_text: &str,
    start_byte: i64,
    num_bytes: i64,
    new_text: &str,
) -> Result<String, CalcError> {
    if start_byte < 1 || num_bytes < 0 {
        return Err(CalcError::Value);
    }
    let total = fn_lenb(old_text);
    let st0 = ((start_byte as usize) - 1).min(total);
    let end0 = st0.saturating_add(num_bytes as usize).min(total);
    let prefix = slice_dbcs_window(old_text, 0, st0)?;
    let suffix = slice_dbcs_window(old_text, end0, total)?;
    let total_chars = prefix.chars().count() + new_text.chars().count() + suffix.chars().count();
    if total_chars > MAX_CELL_TEXT_CHARS {
        return Err(CalcError::Value);
    }
    Ok(format!("{}{}{}", prefix, new_text, suffix))
}

pub fn fn_findb_or_searchb(
    needle: &str,
    haystack: &str,
    start_byte: usize,
    case_insensitive_wild: bool,
) -> Result<f64, CalcError> {
    let total_b = fn_lenb(haystack);
    if start_byte == 0 || start_byte > total_b + 1 {
        return Err(CalcError::Value);
    }
    if needle.is_empty() {
        return Ok(start_byte as f64);
    }
    let mut char_offsets: Vec<(usize, usize)> = Vec::new();
    let mut cur_b = 1usize;
    for (ci, ch) in haystack.chars().enumerate() {
        char_offsets.push((ci, cur_b));
        cur_b += dbcs_char_width(ch);
    }
    let h_chars: Vec<char> = haystack.chars().collect();
    if !case_insensitive_wild {
        let n_chars: Vec<char> = needle.chars().collect();
        for &(ci, b_pos) in &char_offsets {
            if b_pos < start_byte {
                continue;
            }
            if ci + n_chars.len() <= h_chars.len() && h_chars[ci..ci + n_chars.len()] == n_chars[..]
            {
                return Ok(b_pos as f64);
            }
        }
        Err(CalcError::Value)
    } else {
        let pat_star = format!("{}*", needle);
        for &(ci, b_pos) in &char_offsets {
            if b_pos < start_byte {
                continue;
            }
            let tail: String = h_chars[ci..].iter().collect();
            if excel_wildcard_match(&pat_star, &tail) {
                return Ok(b_pos as f64);
            }
        }
        Err(CalcError::Value)
    }
}

const KATAKANA_FULL_TO_HALF: &[(char, &str)] = &[
    ('。', "｡"),
    ('「', "｢"),
    ('」', "｣"),
    ('、', "､"),
    ('・', "･"),
    ('ヲ', "ｦ"),
    ('ァ', "ｧ"),
    ('ィ', "ｨ"),
    ('ゥ', "ｩ"),
    ('ェ', "ｪ"),
    ('ォ', "ｫ"),
    ('ャ', "ｬ"),
    ('ュ', "ｭ"),
    ('ョ', "ｮ"),
    ('ッ', "ｯ"),
    ('ー', "ｰ"),
    ('ア', "ｱ"),
    ('イ', "ｲ"),
    ('ウ', "ｳ"),
    ('エ', "ｴ"),
    ('オ', "ｵ"),
    ('カ', "ｶ"),
    ('キ', "ｷ"),
    ('ク', "ｸ"),
    ('ケ', "ｹ"),
    ('コ', "ｺ"),
    ('サ', "ｻ"),
    ('シ', "ｼ"),
    ('ス', "ｽ"),
    ('セ', "ｾ"),
    ('ソ', "ｿ"),
    ('タ', "ﾀ"),
    ('チ', "ﾁ"),
    ('ツ', "ﾂ"),
    ('テ', "ﾃ"),
    ('ト', "ﾄ"),
    ('ナ', "ﾅ"),
    ('ニ', "ﾆ"),
    ('ヌ', "ﾇ"),
    ('ネ', "ﾈ"),
    ('ノ', "ﾉ"),
    ('ハ', "ﾊ"),
    ('ヒ', "ﾋ"),
    ('フ', "ﾌ"),
    ('ヘ', "ﾍ"),
    ('ホ', "ﾎ"),
    ('マ', "ﾏ"),
    ('ミ', "ﾐ"),
    ('ム', "ﾑ"),
    ('メ', "ﾒ"),
    ('モ', "ﾓ"),
    ('ヤ', "ﾔ"),
    ('ユ', "ﾕ"),
    ('ヨ', "ﾖ"),
    ('ラ', "ﾗ"),
    ('リ', "ﾘ"),
    ('ル', "ﾙ"),
    ('レ', "ﾚ"),
    ('ロ', "ﾛ"),
    ('ワ', "ﾜ"),
    ('ン', "ﾝ"),
    ('゛', "ﾞ"),
    ('゜', "ﾟ"),
    ('ガ', "ｶﾞ"),
    ('ギ', "ｷﾞ"),
    ('グ', "ｸﾞ"),
    ('ゲ', "ｹﾞ"),
    ('ゴ', "ｺﾞ"),
    ('ザ', "ｻﾞ"),
    ('ジ', "ｼﾞ"),
    ('ズ', "ｽﾞ"),
    ('ゼ', "ｾﾞ"),
    ('ゾ', "ｿﾞ"),
    ('ダ', "ﾀﾞ"),
    ('ヂ', "ﾁﾞ"),
    ('ヅ', "ﾂﾞ"),
    ('デ', "ﾃﾞ"),
    ('ド', "ﾄﾞ"),
    ('バ', "ﾊﾞ"),
    ('ビ', "ﾋﾞ"),
    ('ブ', "ﾌﾞ"),
    ('ベ', "ﾍﾞ"),
    ('ボ', "ﾎﾞ"),
    ('パ', "ﾊﾟ"),
    ('ピ', "ﾋﾟ"),
    ('プ', "ﾌﾟ"),
    ('ペ', "ﾍﾟ"),
    ('ポ', "ﾎﾟ"),
    ('ヴ', "ｳﾞ"),
];

pub fn fn_asc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let u = ch as u32;
        if u == 0x3000 {
            out.push(' ');
        } else if (0xFF01..=0xFF5E).contains(&u) {
            if let Some(ascii) = char::from_u32(u - 0xFEE0) {
                out.push(ascii);
            } else {
                out.push(ch);
            }
        } else if ch == '￥' {
            out.push('\\');
        } else if ch == '”' || ch == '“' {
            out.push('"');
        } else if ch == '’' || ch == '‘' {
            out.push('\'');
        } else if let Some(&(_, hw)) = KATAKANA_FULL_TO_HALF.iter().find(|&&(fw, _)| fw == ch) {
            out.push_str(hw);
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn fn_jis_or_dbcs(text: &str) -> Result<String, CalcError> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() * 2);
    let mut out_count = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        let u = ch as u32;
        // Check 2-char halfwidth Katakana + voiced/semi-voiced mark first
        if i + 1 < chars.len() && (chars[i + 1] == 'ﾞ' || chars[i + 1] == 'ﾟ') {
            let pair: String = chars[i..=i + 1].iter().collect();
            if let Some(&(fw, _)) = KATAKANA_FULL_TO_HALF.iter().find(|&&(_, hw)| hw == pair) {
                out_count += 1;
                if out_count > MAX_CELL_TEXT_CHARS {
                    return Err(CalcError::Value);
                }
                out.push(fw);
                i += 2;
                continue;
            }
        }
        let mapped = if ch == ' ' {
            '　'
        } else if ch == '\\' {
            '￥'
        } else if (0x0021..=0x007E).contains(&u) {
            char::from_u32(u + 0xFEE0).unwrap_or(ch)
        } else {
            let mut single_s = [0u8; 4];
            let s_ref = ch.encode_utf8(&mut single_s);
            if let Some(&(fw, _)) = KATAKANA_FULL_TO_HALF.iter().find(|&&(_, hw)| hw == s_ref) {
                fw
            } else {
                ch
            }
        };
        out_count += 1;
        if out_count > MAX_CELL_TEXT_CHARS {
            return Err(CalcError::Value);
        }
        out.push(mapped);
        i += 1;
    }
    Ok(out)
}

pub fn fn_phonetic(sheet: &SparseSheet, rect: CellRect) -> String {
    let mut out = String::new();
    for (addr, cell) in
        sheet.iter_populated_in_rect(rect.min_row, rect.min_col, rect.max_row, rect.max_col)
    {
        if let Some(ph) = sheet.phonetic_cells.get(&(addr.row, addr.col)) {
            out.push_str(ph);
        } else if let CellValue::Text(ref s) = cell.value {
            out.push_str(s);
        }
    }
    out
}

fn thai_under_million(mut n: u64) -> String {
    const DIGITS: [&str; 10] = [
        "ศูนย์",
        "หนึ่ง",
        "สอง",
        "สาม",
        "สี่",
        "ห้า",
        "หก",
        "เจ็ด",
        "แปด",
        "เก้า",
    ];
    const POS: [&str; 6] = ["", "สิบ", "ร้อย", "พัน", "หมื่น", "แสน"];
    if n == 0 {
        return String::new();
    }
    let mut digits = [0u8; 6];
    for slot in &mut digits {
        *slot = (n % 10) as u8;
        n /= 10;
    }
    let mut has_higher = false;
    let mut out = String::new();
    for pos in (0..6).rev() {
        let d = digits[pos] as usize;
        if d == 0 {
            continue;
        }
        if pos == 1 {
            if d == 1 {
                out.push_str("สิบ");
            } else if d == 2 {
                out.push_str("ยี่สิบ");
            } else {
                out.push_str(DIGITS[d]);
                out.push_str("สิบ");
            }
            has_higher = true;
        } else if pos == 0 {
            if d == 1 && has_higher {
                out.push_str("เอ็ด");
            } else {
                out.push_str(DIGITS[d]);
            }
        } else {
            out.push_str(DIGITS[d]);
            out.push_str(POS[pos]);
            has_higher = true;
        }
    }
    out
}

fn thai_integer_words(mut n: u128) -> String {
    if n == 0 {
        return "ศูนย์".to_owned();
    }
    let mut groups = Vec::new();
    while n > 0 {
        groups.push((n % 1_000_000) as u64);
        n /= 1_000_000;
    }
    let mut out = String::new();
    for (idx, &grp) in groups.iter().enumerate().rev() {
        if grp > 0 {
            if idx == 0 && groups.len() > 1 && grp == 1 {
                out.push_str("เอ็ด");
            } else {
                out.push_str(&thai_under_million(grp));
            }
        }
        if idx > 0 {
            out.push_str("ล้าน");
        }
    }
    out
}

pub fn fn_bahttext(val: f64) -> Result<String, CalcError> {
    if !val.is_finite() || val.abs() > 1e24 {
        return Err(CalcError::Value);
    }
    let neg = val < 0.0;
    let total_satang = (val.abs() * 100.0).round();
    if total_satang == 0.0 {
        return Ok("ศูนย์บาทถ้วน".to_owned());
    }
    let satang_u = total_satang as u128;
    let baht = satang_u / 100;
    let satang = (satang_u % 100) as u64;
    let mut out = String::new();
    if neg {
        out.push_str("ลบ");
    }
    if baht > 0 {
        out.push_str(&thai_integer_words(baht));
        out.push_str("บาท");
    }
    if satang == 0 {
        out.push_str("ถ้วน");
    } else {
        out.push_str(&thai_under_million(satang));
        out.push_str("สตางค์");
    }
    Ok(out)
}

pub fn fn_fixed_or_dollar(
    num: f64,
    decimals: i32,
    no_commas: bool,
    with_dollar: bool,
) -> Result<String, CalcError> {
    if !num.is_finite() || !(-127..=127).contains(&decimals) {
        return Err(CalcError::Value);
    }
    let neg = num < 0.0;
    let abs_v = num.abs();
    let rounded = if decimals >= 0 {
        let factor = 10f64.powi(decimals);
        (abs_v * factor + 0.5).floor() / factor
    } else {
        let factor = 10f64.powi(-decimals);
        ((abs_v / factor + 0.5).floor()) * factor
    };
    if rounded == 0.0 && decimals <= 0 {
        return Ok(if with_dollar {
            "$0".to_owned()
        } else {
            "0".to_owned()
        });
    }
    let dec_places = decimals.max(0) as usize;
    let raw = format!("{:.*}", dec_places, rounded);
    let is_zero = raw.bytes().all(|b| b == b'0' || b == b'.');
    let (int_part, frac_part) = match raw.find('.') {
        Some(dot) => (&raw[..dot], Some(&raw[dot + 1..])),
        None => (raw.as_str(), None),
    };
    let formatted_int = if no_commas {
        int_part.to_owned()
    } else {
        let mut rev = String::with_capacity(int_part.len() + int_part.len() / 3);
        for (idx, ch) in int_part.chars().rev().enumerate() {
            if idx > 0 && idx % 3 == 0 {
                rev.push(',');
            }
            rev.push(ch);
        }
        rev.chars().rev().collect()
    };
    let core = match frac_part {
        Some(fp) if !fp.is_empty() => format!("{}.{}", formatted_int, fp),
        _ => formatted_int,
    };
    let out = if with_dollar {
        if neg && !is_zero {
            format!("(${})", core)
        } else {
            format!("${}", core)
        }
    } else if neg && !is_zero {
        format!("-{}", core)
    } else {
        core
    };
    if out.chars().count() > MAX_CELL_TEXT_CHARS {
        return Err(CalcError::Value);
    }
    Ok(out)
}

pub fn fn_covar_pop(xs: &[f64], ys: &[f64]) -> Result<f64, CalcError> {
    if xs.is_empty() || xs.len() != ys.len() {
        return Err(CalcError::DivZero);
    }
    let n = xs.len() as f64;
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let mut acc = 0.0;
    for (x, y) in xs.iter().zip(ys.iter()) {
        acc += (*x - mx) * (*y - my);
    }
    Ok(normalize_excel_f64(acc / n))
}

pub fn fn_vdb(
    cost: f64,
    salvage: f64,
    life: f64,
    start_period: f64,
    end_period: f64,
    factor: f64,
    no_switch: bool,
) -> Result<f64, CalcError> {
    if cost < 0.0
        || salvage < 0.0
        || life <= 0.0
        || factor <= 0.0
        || start_period < 0.0
        || end_period < start_period
        || end_period > life
    {
        return Err(CalcError::Num);
    }
    if cost == 0.0 || start_period == end_period {
        return Ok(0.0);
    }
    let max_depr = (cost - salvage).max(0.0);
    if max_depr == 0.0 {
        return Ok(0.0);
    }
    let max_step = end_period.ceil() as usize;
    if max_step > 100_000 {
        return Err(CalcError::Num);
    }
    let mut book = cost;
    let mut total_window_depr = 0.0;
    let mut switched = false;
    let mut sl_depr = 0.0;

    for p in 0..max_step {
        let p_start = p as f64;
        let p_end = ((p + 1) as f64).min(life);
        let seg_len = p_end - p_start;
        if seg_len <= 0.0 {
            break;
        }
        let ddb = (book * (factor / life) * seg_len).min((book - salvage).max(0.0));
        let period_depr = if no_switch {
            ddb
        } else {
            if !switched {
                let rem_life = life - p_start;
                let cand_sl = if rem_life > 0.0 {
                    ((book - salvage).max(0.0) / rem_life) * seg_len
                } else {
                    0.0
                };
                if cand_sl > ddb {
                    switched = true;
                    sl_depr = (book - salvage).max(0.0) / rem_life;
                }
            }
            if switched {
                (sl_depr * seg_len).min((book - salvage).max(0.0))
            } else {
                ddb
            }
        };

        let ov_lo = start_period.max(p_start);
        let ov_hi = end_period.min(p_end);
        if ov_hi > ov_lo {
            let frac = (ov_hi - ov_lo) / seg_len;
            total_window_depr += period_depr * frac;
        }
        book = (book - period_depr).max(salvage);
    }
    Ok(normalize_excel_f64(total_window_depr))
}

fn euro_rate_and_calc_prec(code: &str) -> Option<(f64, i32, i32)> {
    // Official EU fixed conversion rates (1 EUR = rate currency) + (display_prec, default_triang_prec)
    match code.trim().to_ascii_uppercase().as_str() {
        "EUR" => Some((1.0, 2, 3)),
        "ATS" => Some((13.7603, 2, 3)),
        "BEF" => Some((40.3399, 0, 3)),
        "CYP" => Some((0.585274, 2, 3)),
        "DEM" => Some((1.95583, 2, 3)),
        "EEK" => Some((15.6466, 2, 3)),
        "ESP" => Some((166.386, 0, 3)),
        "FIM" => Some((5.94573, 2, 3)),
        "FRF" => Some((6.55957, 2, 3)),
        "GRD" | "EL" => Some((340.750, 0, 3)),
        "HRK" => Some((7.53450, 2, 3)),
        "IEP" => Some((0.787564, 2, 3)),
        "ITL" => Some((1936.27, 0, 3)),
        "LTL" => Some((3.45280, 2, 3)),
        "LUF" => Some((40.3399, 0, 3)),
        "LVL" => Some((0.702804, 2, 3)),
        "MTL" => Some((0.429300, 2, 3)),
        "NLG" => Some((2.20371, 2, 3)),
        "PTE" => Some((200.482, 0, 3)),
        "SIT" => Some((239.640, 2, 3)),
        "SKK" => Some((30.1260, 2, 3)),
        _ => None,
    }
}

fn round_dec(v: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (v * f).round() / f
}

pub fn fn_euroconvert(
    number: f64,
    source: &str,
    target: &str,
    full_precision: bool,
    triangulation_precision: Option<i32>,
) -> Result<f64, CalcError> {
    if !number.is_finite() {
        return Err(CalcError::Value);
    }
    let (src_rate, _, _) = euro_rate_and_calc_prec(source).ok_or(CalcError::Value)?;
    let (tgt_rate, tgt_disp_prec, _) = euro_rate_and_calc_prec(target).ok_or(CalcError::Value)?;
    if let Some(tp) = triangulation_precision {
        if tp < 3 {
            return Err(CalcError::Value);
        }
    }
    if source.trim().eq_ignore_ascii_case(target.trim()) {
        return Ok(normalize_excel_f64(if full_precision {
            number
        } else {
            round_dec(number, tgt_disp_prec)
        }));
    }
    let mut eur = number / src_rate;
    if !source.trim().eq_ignore_ascii_case("EUR") && !target.trim().eq_ignore_ascii_case("EUR") {
        if let Some(tp) = triangulation_precision {
            eur = round_dec(eur, tp);
        }
    }
    let raw_out = eur * tgt_rate;
    let final_out = if full_precision {
        raw_out
    } else {
        round_dec(raw_out, tgt_disp_prec)
    };
    Ok(normalize_excel_f64(final_out))
}

// --- Holt-Winters Additive Exponential Smoothing (FORECAST.ETS*) ---

pub struct EtsFitResult {
    pub forecast: f64,
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    pub mase: f64,
    pub smape: f64,
    pub mae: f64,
    pub rmse: f64,
    pub step_size: f64,
    pub seasonality: usize,
    pub horizon_steps: f64,
}

fn aggregate_bucket(vals: &[f64], agg_code: i32) -> Result<f64, CalcError> {
    if vals.is_empty() {
        return Ok(0.0);
    }
    match agg_code {
        1 => Ok(vals.iter().sum::<f64>() / (vals.len() as f64)), // AVERAGE
        2 | 3 => Ok(vals.len() as f64),                          // COUNT / COUNTA
        4 => Ok(vals.iter().copied().fold(f64::NEG_INFINITY, f64::max)), // MAX
        5 => {
            let mut s = vals.to_vec();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mid = s.len() / 2;
            if s.len() % 2 == 1 {
                Ok(s[mid])
            } else {
                Ok(0.5 * (s[mid - 1] + s[mid]))
            }
        }
        6 => Ok(vals.iter().copied().fold(f64::INFINITY, f64::min)), // MIN
        7 => Ok(vals.iter().sum::<f64>()),                           // SUM
        _ => Err(CalcError::Num),
    }
}

fn detect_ets_seasonality(ys: &[f64]) -> usize {
    let n = ys.len();
    if n < 6 {
        return 0;
    }
    let mean = ys.iter().sum::<f64>() / (n as f64);
    let denom: f64 = ys.iter().map(|v| (*v - mean) * (*v - mean)).sum();
    if denom <= 1e-12 {
        return 0;
    }
    let max_lag = (n / 2).min(24);
    let mut best_lag = 0usize;
    let mut best_acf = 0.35f64;
    for lag in 2..=max_lag {
        let mut num = 0.0;
        for i in lag..n {
            num += (ys[i] - mean) * (ys[i - lag] - mean);
        }
        let acf = num / denom;
        if acf > best_acf {
            best_acf = acf;
            best_lag = lag;
        }
    }
    best_lag
}

fn simulate_hw_additive(
    ys: &[f64],
    m: usize,
    alpha: f64,
    beta: f64,
    gamma: f64,
) -> (f64, f64, Vec<f64>, Vec<f64>) {
    let n = ys.len();
    let mut season = vec![0.0; m.max(1)];
    let (mut level, mut trend) = if m >= 2 && n >= m * 2 {
        let avg1 = ys[..m].iter().sum::<f64>() / (m as f64);
        let avg2 = ys[m..2 * m].iter().sum::<f64>() / (m as f64);
        for i in 0..m {
            season[i] = ys[i] - avg1;
        }
        (avg1, (avg2 - avg1) / (m as f64))
    } else {
        let l0 = ys[0];
        let t0 = if n >= 2 {
            (ys[n - 1] - ys[0]) / ((n - 1) as f64)
        } else {
            0.0
        };
        (l0, t0)
    };

    let mut fitted = Vec::with_capacity(n);
    for (idx, &y) in ys.iter().enumerate() {
        if idx == 0 {
            fitted.push(y);
            continue;
        }
        let s_prev = if m >= 2 { season[idx % m] } else { 0.0 };
        let pred = level + trend + s_prev;
        fitted.push(pred);
        let prev_level = level;
        level = alpha * (y - s_prev) + (1.0 - alpha) * (prev_level + trend);
        trend = beta * (level - prev_level) + (1.0 - beta) * trend;
        if m >= 2 {
            season[idx % m] = gamma * (y - level) + (1.0 - gamma) * s_prev;
        }
    }
    (level, trend, season, fitted)
}

pub fn fit_forecast_ets(
    target_date: Option<f64>,
    raw_values: &[Option<f64>],
    raw_timeline: &[f64],
    seasonality_opt: i32,
    data_completion: i32,
    aggregation: i32,
) -> Result<EtsFitResult, CalcError> {
    if raw_values.len() != raw_timeline.len() || raw_timeline.len() < 2 {
        return Err(CalcError::NotAvailable);
    }
    if !(0..=1).contains(&data_completion)
        || !(1..=7).contains(&aggregation)
        || !(0..=8784).contains(&seasonality_opt)
    {
        return Err(CalcError::Num);
    }

    // Group duplicate timestamps and sort ascending
    let mut pairs: Vec<(f64, Option<f64>)> = raw_timeline
        .iter()
        .copied()
        .zip(raw_values.iter().copied())
        .collect();
    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut ts: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    let mut idx = 0usize;
    while idx < pairs.len() {
        let t0 = pairs[idx].0;
        let mut bucket = Vec::new();
        let mut saw_any = false;
        while idx < pairs.len() && (pairs[idx].0 - t0).abs() <= 1e-9 {
            saw_any = true;
            if let Some(v) = pairs[idx].1 {
                bucket.push(v);
            }
            idx += 1;
        }
        if !bucket.is_empty() {
            ts.push(t0);
            ys.push(aggregate_bucket(&bucket, aggregation)?);
        } else if saw_any {
            ts.push(t0);
            if data_completion == 0 {
                ys.push(0.0);
            } else {
                let prev = ys.last().copied().unwrap_or(0.0);
                ys.push(prev);
            }
        }
    }
    if ts.len() < 2 {
        return Err(CalcError::Value);
    }

    // Verify uniform step size (or median step)
    let mut diffs: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).collect();
    diffs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let step = diffs[diffs.len() / 2];
    if step <= 0.0 {
        return Err(CalcError::Num);
    }
    let min_diff = diffs[0];
    let max_diff = diffs[diffs.len() - 1];
    // Allow monthly ~28..31 day variance; reject wildly irregular timelines
    if (max_diff - min_diff) > step * 0.25 && (max_diff - min_diff) > 3.5 {
        return Err(CalcError::Num);
    }

    let m = match seasonality_opt {
        0 => 0,
        1 => detect_ets_seasonality(&ys),
        k => {
            let ku = k as usize;
            if ys.len() < ku {
                0
            } else {
                ku
            }
        }
    };

    let grid = [0.1, 0.25, 0.5, 0.75, 0.9];
    let mut best_params = (0.5, 0.1, 0.0);
    let mut best_sse = f64::INFINITY;
    let gammas: &[f64] = if m >= 2 { &grid } else { &[0.0] };
    for &a in &grid {
        for &b in &[0.0, 0.1, 0.3, 0.6] {
            for &g in gammas {
                let (_, _, _, fit) = simulate_hw_additive(&ys, m, a, b, g);
                let sse: f64 = ys
                    .iter()
                    .zip(fit.iter())
                    .skip(1)
                    .map(|(y, f)| (*y - *f) * (*y - *f))
                    .sum();
                if sse < best_sse {
                    best_sse = sse;
                    best_params = (a, b, g);
                }
            }
        }
    }

    let (alpha, beta, gamma) = best_params;
    let (level, trend, season, fitted) = simulate_hw_additive(&ys, m, alpha, beta, gamma);

    let n_err = (ys.len() - 1).max(1) as f64;
    let mut abs_sum = 0.0;
    let mut sq_sum = 0.0;
    let mut smape_sum = 0.0;
    let mut naive_sum = 0.0;
    for i in 1..ys.len() {
        let e = (ys[i] - fitted[i]).abs();
        abs_sum += e;
        sq_sum += e * e;
        let den = ys[i].abs() + fitted[i].abs();
        if den > 1e-12 {
            smape_sum += (2.0 * e) / den;
        }
        naive_sum += (ys[i] - ys[i - 1]).abs();
    }
    let mae = abs_sum / n_err;
    let rmse = (sq_sum / n_err).sqrt();
    let smape = smape_sum / n_err;
    let naive_mae = naive_sum / n_err;
    let mase = if naive_mae > 1e-12 {
        mae / naive_mae
    } else {
        0.0
    };

    let last_t = ts[ts.len() - 1];
    let tgt = target_date.unwrap_or(last_t + step);
    let h = (tgt - last_t) / step;
    let forecast = if h >= 0.0 {
        let h_round = h.round() as usize;
        let s_term = if m >= 2 && h_round > 0 {
            season[(ys.len() + h_round - 1) % m]
        } else {
            0.0
        };
        level + h * trend + s_term
    } else {
        level + h * trend
    };

    Ok(EtsFitResult {
        forecast: normalize_excel_f64(forecast),
        alpha: normalize_excel_f64(alpha),
        beta: normalize_excel_f64(beta),
        gamma: normalize_excel_f64(gamma),
        mase: normalize_excel_f64(mase),
        smape: normalize_excel_f64(smape),
        mae: normalize_excel_f64(mae),
        rmse: normalize_excel_f64(rmse),
        step_size: normalize_excel_f64(step),
        seasonality: m,
        horizon_steps: h.max(1.0),
    })
}

pub fn fn_forecast_ets_confint(
    fit: &EtsFitResult,
    confidence_level: f64,
) -> Result<f64, CalcError> {
    if !(confidence_level > 0.0 && confidence_level < 1.0) {
        return Err(CalcError::Num);
    }
    let p = 0.5 + 0.5 * confidence_level;
    let z = fn_norm_inv(p, 0.0, 1.0)?;
    let var_mult = (1.0 + fit.alpha * fit.alpha * (fit.horizon_steps - 1.0).max(0.0)).sqrt();
    Ok(normalize_excel_f64(z * fit.rmse * var_mult))
}

// --- Pure-Rust FILTERXML (DOM + XPath subset) ---

#[derive(Debug, Clone)]
struct DomNode {
    name: String,
    attrs: Vec<(String, String)>,
    text_chunks: Vec<String>,
    children: Vec<DomNode>,
}

impl DomNode {
    fn full_text(&self) -> String {
        let mut out = String::new();
        for t in &self.text_chunks {
            out.push_str(t);
        }
        for c in &self.children {
            out.push_str(&c.full_text());
        }
        out
    }
}

fn unescape_basic_xml(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn parse_dom_xml(xml: &str) -> Result<DomNode, CalcError> {
    let trimmed_xml = xml.trim();
    let src = trimmed_xml.strip_prefix('\u{FEFF}').unwrap_or(trimmed_xml);
    let upper = src.to_ascii_uppercase();
    if upper.contains("<!DOCTYPE") || upper.contains("<!ENTITY") {
        return Err(CalcError::Blocked);
    }
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut stack: Vec<DomNode> = vec![DomNode {
        name: "#document".to_owned(),
        attrs: Vec::new(),
        text_chunks: Vec::new(),
        children: Vec::new(),
    }];

    while i < bytes.len() {
        if stack.len() > 65 {
            return Err(CalcError::Value);
        }
        let lt_rel = match src[i..].find('<') {
            Some(pos) => pos,
            None => {
                let txt = unescape_basic_xml(&src[i..]);
                if !txt.is_empty() {
                    if let Some(top) = stack.last_mut() {
                        top.text_chunks.push(txt);
                    }
                }
                break;
            }
        };
        if lt_rel > 0 {
            let txt = unescape_basic_xml(&src[i..i + lt_rel]);
            if !txt.is_empty() {
                if let Some(top) = stack.last_mut() {
                    top.text_chunks.push(txt);
                }
            }
            i += lt_rel;
        }
        let after = &src[i + 1..];
        if after.starts_with('?') {
            let end = after.find("?>").ok_or(CalcError::Value)?;
            i += 1 + end + 2;
            continue;
        }
        if let Some(comment_body) = after.strip_prefix("!--") {
            let end = comment_body.find("-->").ok_or(CalcError::Value)?;
            i += 4 + end + 3;
            continue;
        }
        if let Some(cdata_body) = after.strip_prefix("![CDATA[") {
            let end = cdata_body.find("]]>").ok_or(CalcError::Value)?;
            if let Some(top) = stack.last_mut() {
                top.text_chunks.push(cdata_body[..end].to_owned());
            }
            i += 9 + end + 3;
            continue;
        }
        // scan until '>' outside quotes
        let mut j = i + 1;
        let mut q = 0u8;
        let mut gt = None;
        while j < bytes.len() {
            if q != 0 {
                if bytes[j] == q {
                    q = 0;
                }
            } else if bytes[j] == b'"' || bytes[j] == b'\'' {
                q = bytes[j];
            } else if bytes[j] == b'>' {
                gt = Some(j);
                break;
            }
            j += 1;
        }
        let gt_pos = gt.ok_or(CalcError::Value)?;
        let inside = src[i + 1..gt_pos].trim();
        i = gt_pos + 1;
        if let Some(close_raw) = inside.strip_prefix('/') {
            let cname_full = close_raw.trim();
            let cname = match cname_full.find(':') {
                Some(c) => &cname_full[c + 1..],
                None => cname_full,
            };
            if stack.len() <= 1 {
                return Err(CalcError::Value);
            }
            let popped = match stack.pop() {
                Some(n) => n,
                None => return Err(CalcError::Value),
            };
            if popped.name != cname {
                return Err(CalcError::Value);
            }
            if let Some(parent) = stack.last_mut() {
                parent.children.push(popped);
            }
            continue;
        }

        let self_close = inside.ends_with('/');
        let core = if self_close {
            inside[..inside.len() - 1].trim_end()
        } else {
            inside
        };
        let sp = core
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(core.len());
        let raw_name = &core[..sp];
        if raw_name.is_empty() {
            return Err(CalcError::Value);
        }
        let local_name = match raw_name.find(':') {
            Some(c) => &raw_name[c + 1..],
            None => raw_name,
        };
        let mut attrs = Vec::new();
        let mut arest = core[sp..].trim();
        while !arest.is_empty() {
            let eq = match arest.find('=') {
                Some(pos) => pos,
                None => break,
            };
            let ak_raw = arest[..eq].trim();
            let ak = match ak_raw.find(':') {
                Some(c) => &ak_raw[c + 1..],
                None => ak_raw,
            };
            let av_rest = arest[eq + 1..].trim_start();
            let qc = match av_rest.as_bytes().first() {
                Some(&b) => b,
                None => break,
            };
            if qc != b'"' && qc != b'\'' {
                break;
            }
            let end_q = match av_rest[1..].find(qc as char) {
                Some(pos) => pos,
                None => return Err(CalcError::Value),
            };
            attrs.push((ak.to_owned(), unescape_basic_xml(&av_rest[1..1 + end_q])));
            arest = av_rest[1 + end_q + 1..].trim_start();
        }
        let node = DomNode {
            name: local_name.to_owned(),
            attrs,
            text_chunks: Vec::new(),
            children: Vec::new(),
        };
        if self_close {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            }
        } else {
            stack.push(node);
        }
    }
    if stack.len() != 1 {
        return Err(CalcError::Value);
    }
    let doc = match stack.pop() {
        Some(d) => d,
        None => return Err(CalcError::Value),
    };
    if doc.children.is_empty() {
        return Err(CalcError::Value);
    }
    Ok(doc)
}

fn collect_descendants<'a>(node: &'a DomNode, out: &mut Vec<&'a DomNode>) {
    for c in &node.children {
        out.push(c);
        collect_descendants(c, out);
    }
}

pub fn fn_filterxml(xml: &str, xpath: &str) -> Result<ArrayGrid, CalcError> {
    let xp = xpath.trim();
    if xp.is_empty() || xml.trim().is_empty() {
        return Err(CalcError::Value);
    }
    let doc = parse_dom_xml(xml)?;

    // Tokenize XPath steps preserving '//' recursive descent vs '/' child steps
    let mut steps: Vec<(bool, &str)> = Vec::new();
    let mut rest = xp;
    while !rest.is_empty() {
        let deep = if let Some(r) = rest.strip_prefix("//") {
            rest = r;
            true
        } else if let Some(r) = rest.strip_prefix('/') {
            rest = r;
            false
        } else {
            false
        };
        if rest.is_empty() {
            return Err(CalcError::Value);
        }
        // find next '/' outside brackets/quotes
        let rb = rest.as_bytes();
        let mut k = 0usize;
        let mut brk = 0i32;
        let mut q = 0u8;
        while k < rb.len() {
            if q != 0 {
                if rb[k] == q {
                    q = 0;
                }
            } else if rb[k] == b'"' || rb[k] == b'\'' {
                q = rb[k];
            } else if rb[k] == b'[' {
                brk += 1;
            } else if rb[k] == b']' {
                brk -= 1;
            } else if rb[k] == b'/' && brk == 0 {
                break;
            }
            k += 1;
        }
        steps.push((deep, &rest[..k]));
        rest = &rest[k..];
    }

    let mut current: Vec<&DomNode> = vec![&doc];
    let mut extracted_strings: Option<Vec<String>> = None;

    for (si, &(deep, step_raw)) in steps.iter().enumerate() {
        if let Some(attr_name) = step_raw.strip_prefix('@') {
            if si + 1 != steps.len() {
                return Err(CalcError::Value);
            }
            let target_a = match attr_name.find(':') {
                Some(c) => &attr_name[c + 1..],
                None => attr_name,
            };
            let mut vals = Vec::new();
            for n in &current {
                let mut pool = Vec::new();
                if deep {
                    collect_descendants(n, &mut pool);
                } else {
                    pool.push(*n);
                }
                for cand in pool {
                    for (k, v) in &cand.attrs {
                        if target_a == "*" || k == target_a {
                            vals.push(v.clone());
                        }
                    }
                }
            }
            extracted_strings = Some(vals);
            break;
        }
        if step_raw == "text()" {
            if si + 1 != steps.len() {
                return Err(CalcError::Value);
            }
            let vals: Vec<String> = current.iter().map(|n| n.full_text()).collect();
            extracted_strings = Some(vals);
            break;
        }

        let (tag_part, pred_opt) = match step_raw.find('[') {
            Some(lb) if step_raw.ends_with(']') => (
                &step_raw[..lb],
                Some(step_raw[lb + 1..step_raw.len() - 1].trim()),
            ),
            Some(_) => return Err(CalcError::Value),
            None => (step_raw, None),
        };
        let local_tag = match tag_part.find(':') {
            Some(c) => &tag_part[c + 1..],
            None => tag_part,
        };

        let mut next_nodes: Vec<&DomNode> = Vec::new();
        for n in &current {
            let mut cands = Vec::new();
            if deep {
                collect_descendants(n, &mut cands);
            } else {
                for ch in &n.children {
                    cands.push(ch);
                }
            }
            let mut matched: Vec<&DomNode> = cands
                .into_iter()
                .filter(|c| local_tag == "*" || c.name == local_tag)
                .collect();

            if let Some(pred) = pred_opt {
                if let Ok(idx1) = pred.parse::<usize>() {
                    if idx1 >= 1 && idx1 <= matched.len() {
                        matched = vec![matched[idx1 - 1]];
                    } else {
                        matched.clear();
                    }
                } else if pred == "last()" {
                    if let Some(last) = matched.pop() {
                        matched = vec![last];
                    }
                } else if let Some(rest_a) = pred.strip_prefix('@') {
                    if let Some(eq_p) = rest_a.find('=') {
                        let ak = rest_a[..eq_p].trim();
                        let av = rest_a[eq_p + 1..]
                            .trim()
                            .trim_matches('"')
                            .trim_matches('\'');
                        matched.retain(|c| c.attrs.iter().any(|(k, v)| k == ak && v == av));
                    } else {
                        matched.retain(|c| c.attrs.iter().any(|(k, _)| k == rest_a.trim()));
                    }
                } else if let Some(eq_p) = pred.find('=') {
                    let child_k = pred[..eq_p].trim();
                    let child_v = pred[eq_p + 1..].trim().trim_matches('"').trim_matches('\'');
                    matched.retain(|c| {
                        c.children
                            .iter()
                            .any(|ch| ch.name == child_k && ch.full_text().trim() == child_v)
                    });
                }
            }
            next_nodes.extend(matched);
        }
        current = next_nodes;
    }

    let raw_strings = match extracted_strings {
        Some(v) => v,
        None => current.into_iter().map(|n| n.full_text()).collect(),
    };
    if raw_strings.is_empty() {
        return Err(CalcError::Value);
    }
    if raw_strings.len() > MAX_ARRAY_CELL_BUDGET {
        return Err(CalcError::Num);
    }
    let cells: Vec<CellValue> = raw_strings
        .into_iter()
        .map(|s| {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                if let Ok(n) = trimmed.parse::<f64>() {
                    if n.is_finite() {
                        return CellValue::Number(n);
                    }
                }
            }
            CellValue::Text(s)
        })
        .collect();
    let rows = u32::try_from(cells.len()).map_err(|_| CalcError::Value)?;
    ArrayGrid::new(rows, 1, cells)
}

pub fn fn_cell_info(
    info_type: &str,
    target_opt: Option<(SheetId, &SparseSheet, CellRect)>,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
) -> Result<CellValue, CalcError> {
    let key = info_type.trim().to_ascii_lowercase();
    let (sid, sh, addr) = match target_opt {
        Some((s, sheet, r)) => (
            s,
            sheet,
            CellAddr {
                row: r.min_row,
                col: r.min_col,
            },
        ),
        None => {
            let sheet = wb.sheet(current_sheet).ok_or(CalcError::Ref)?;
            (current_sheet, sheet, caller)
        }
    };
    let anchor_str = format!("${}${}", xlsx6_grid::col_to_letters(addr.col), addr.row);
    match key.as_str() {
        "address" => {
            if sid == current_sheet {
                Ok(CellValue::Text(anchor_str))
            } else {
                let sh_name = if sh.name.contains(' ') {
                    format!("'{}'", sh.name.replace('\'', "''"))
                } else {
                    sh.name.clone()
                };
                Ok(CellValue::Text(format!("{}!{}", sh_name, anchor_str)))
            }
        }
        "col" => Ok(CellValue::Number(addr.col as f64)),
        "row" => Ok(CellValue::Number(addr.row as f64)),
        "contents" => Ok(match sh.get_value(addr) {
            CellValue::Blank => CellValue::Number(0.0),
            other => other,
        }),
        "type" => {
            let code = match sh.get_value(addr) {
                CellValue::Blank => "b",
                CellValue::Text(_) => "l",
                _ => "v",
            };
            Ok(CellValue::Text(code.to_owned()))
        }
        "width" => {
            let w = sh
                .col_widths
                .iter()
                .find(|cw| addr.col >= cw.min_col && addr.col <= cw.max_col)
                .map(|cw| cw.width.round())
                .unwrap_or_else(|| sh.default_col_width.unwrap_or(8.0).round());
            Ok(CellValue::Number(w))
        }
        "filename" => Ok(CellValue::Text(String::new())),
        "format" => Ok(CellValue::Text("G".to_owned())),
        "protect" => Ok(CellValue::Number(1.0)),
        "prefix" => Ok(CellValue::Text(String::new())),
        "color" | "parentheses" => Ok(CellValue::Number(0.0)),
        _ => Err(CalcError::Value),
    }
}

pub fn fn_info_env(type_text: &str, wb: &dyn WorkbookView) -> Result<CellValue, CalcError> {
    match type_text.trim().to_ascii_lowercase().as_str() {
        "numfile" => Ok(CellValue::Number(wb.sheet_count() as f64)),
        "origin" => Ok(CellValue::Text("$A:$A$1".to_owned())),
        "osversion" => Ok(CellValue::Text("xlsx6 Pure-Rust Clean-Room 1.0".to_owned())),
        "recalc" => Ok(CellValue::Text("Automatic".to_owned())),
        "release" => Ok(CellValue::Text("16.0".to_owned())),
        "system" => Ok(CellValue::Text("pcdos".to_owned())),
        "directory" => Ok(CellValue::Text("/".to_owned())),
        _ => Err(CalcError::Value),
    }
}

pub fn fn_getpivotdata(
    data_field: &str,
    sheet: &SparseSheet,
    top_left: CellAddr,
    pairs: &[(String, String)],
) -> Result<CellValue, CalcError> {
    if data_field.trim().is_empty() {
        return Err(CalcError::Ref);
    }
    let ext = sheet.extent().ok_or(CalcError::Ref)?;
    if top_left.row > ext.max_row || top_left.col > ext.max_col {
        return Err(CalcError::Ref);
    }
    // Scan contiguous pivot block starting from top_left
    let max_r = ext.max_row.min(top_left.row.saturating_add(5000));
    let max_c = ext.max_col.min(top_left.col.saturating_add(256));
    let cell_txt = |r: u32, c: u16| -> String {
        match sheet.get_value(CellAddr { row: r, col: c }) {
            CellValue::Text(s) => s,
            CellValue::Number(n) => format!("{}", n),
            CellValue::Bool(b) => {
                if b {
                    "TRUE".to_owned()
                } else {
                    "FALSE".to_owned()
                }
            }
            _ => String::new(),
        }
    };

    // Locate header row (top_left.row or top_left.row + 1 when column header banner precedes it)
    let mut header_row = top_left.row;
    let mut target_col_opt: Option<u16> = None;
    let df_low = data_field.trim().to_lowercase();
    for hr in top_left.row..=(top_left.row + 2).min(max_r) {
        for c in top_left.col..=max_c {
            let h = cell_txt(hr, c).trim().to_lowercase();
            if !h.is_empty()
                && (h == df_low
                    || h == format!("sum of {}", df_low)
                    || h == format!("count of {}", df_low)
                    || h == format!("average of {}", df_low)
                    || h.ends_with(&format!(" of {}", df_low)))
            {
                header_row = hr;
                target_col_opt = Some(c);
                break;
            }
        }
        if target_col_opt.is_some() {
            break;
        }
    }

    // If pairs specify a column dimension item (e.g. col headers above or on header_row), refine target_col
    let mut row_filters: Vec<(Option<u16>, String)> = Vec::new();
    for (field, item) in pairs {
        let f_low = field.trim().to_lowercase();
        let it_low = item.trim().to_lowercase();
        let mut matched_field_col = None;
        for c in top_left.col..=max_c {
            if cell_txt(header_row, c).trim().to_lowercase() == f_low {
                matched_field_col = Some(c);
                break;
            }
        }
        if matched_field_col.is_some() {
            row_filters.push((matched_field_col, it_low));
        } else {
            // Check if item matches a column header directly across header_row
            let mut found_col_item = None;
            for c in top_left.col..=max_c {
                if cell_txt(header_row, c).trim().to_lowercase() == it_low {
                    found_col_item = Some(c);
                    break;
                }
            }
            if let Some(ci) = found_col_item {
                target_col_opt = Some(ci);
            } else {
                row_filters.push((None, it_low));
            }
        }
    }

    let val_col = target_col_opt.unwrap_or(max_c);
    if pairs.is_empty() || row_filters.is_empty() {
        // Return Grand Total row (bottom-most populated row of pivot block) if present
        for r in ((header_row + 1)..=max_r).rev() {
            let lbl = cell_txt(r, top_left.col).trim().to_lowercase();
            if lbl.contains("grand total") || lbl == "total" {
                let v = sheet.get_value(CellAddr {
                    row: r,
                    col: val_col,
                });
                if !v.is_blank() {
                    return Ok(v);
                }
            }
        }
    }

    for r in (header_row + 1)..=max_r {
        let ok = row_filters.iter().all(|(col_opt, want)| match col_opt {
            Some(fc) => cell_txt(r, *fc).trim().to_lowercase() == *want,
            None => {
                (top_left.col..val_col).any(|cc| cell_txt(r, cc).trim().to_lowercase() == *want)
            }
        });
        if ok && !row_filters.is_empty() {
            let v = sheet.get_value(CellAddr {
                row: r,
                col: val_col,
            });
            if !v.is_blank() {
                return Ok(v);
            }
        }
    }
    Err(CalcError::Ref)
}
