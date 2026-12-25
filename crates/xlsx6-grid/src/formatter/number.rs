use super::lexer::DbNumMode;
use super::parser::{DecorativePiece, DigitSlot, NumericPattern};
use crate::locale::{ja, ko, GridLocaleId};
use std::fmt::Write;

#[derive(Debug, Clone)]
pub struct DecimalSig {
    pub digits: Vec<u8>,
    pub exp10: i32,
}

impl DecimalSig {
    pub fn from_abs_f64(abs_val: f64) -> Self {
        if !abs_val.is_finite() || abs_val == 0.0 {
            return Self {
                digits: Vec::new(),
                exp10: 0,
            };
        }
        let s = format!("{:.14e}", abs_val);
        let (mant, exp_str) = s.split_once('e').unwrap_or((&s, "0"));
        let e: i32 = exp_str.parse().unwrap_or(0);
        let mut digits = Vec::with_capacity(16);
        for b in mant.bytes() {
            if b.is_ascii_digit() {
                digits.push(b - b'0');
            }
        }
        while digits.last() == Some(&0) {
            digits.pop();
        }
        if digits.is_empty() {
            return Self { digits, exp10: 0 };
        }
        let exp10 = e - (digits.len() as i32 - 1);
        Self { digits, exp10 }
    }

    pub fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    pub fn shift_exp10(&mut self, delta: i32) {
        if !self.digits.is_empty() {
            self.exp10 += delta;
        }
    }

    pub fn round_to_frac_places(&self, frac_places: i32) -> Self {
        if self.digits.is_empty() {
            return self.clone();
        }
        let target_exp = -frac_places;
        if self.exp10 >= target_exp {
            return self.clone();
        }
        let drop = (target_exp - self.exp10) as usize;
        if drop > self.digits.len() {
            return Self {
                digits: Vec::new(),
                exp10: 0,
            };
        }
        let keep = self.digits.len() - drop;
        let round_up = self.digits[keep] >= 5;
        let mut kept: Vec<u8> = self.digits[..keep].to_vec();
        if round_up {
            let mut carry = true;
            for d in kept.iter_mut().rev() {
                if *d < 9 {
                    *d += 1;
                    carry = false;
                    break;
                } else {
                    *d = 0;
                }
            }
            if carry {
                kept.insert(0, 1);
            }
        }
        let mut res_exp = target_exp;
        while kept.last() == Some(&0) {
            kept.pop();
            res_exp += 1;
        }
        if kept.is_empty() {
            Self {
                digits: Vec::new(),
                exp10: 0,
            }
        } else {
            Self {
                digits: kept,
                exp10: res_exp,
            }
        }
    }

    pub fn round_to_sig_digits(&self, sig: usize) -> Self {
        if self.digits.is_empty() || sig == 0 || self.digits.len() <= sig {
            return self.clone();
        }
        let drop = self.digits.len() - sig;
        let round_up = self.digits[sig] >= 5;
        let mut kept: Vec<u8> = self.digits[..sig].to_vec();
        let new_exp = self.exp10 + (drop as i32);
        if round_up {
            let mut carry = true;
            for d in kept.iter_mut().rev() {
                if *d < 9 {
                    *d += 1;
                    carry = false;
                    break;
                } else {
                    *d = 0;
                }
            }
            if carry {
                kept.insert(0, 1);
            }
        }
        while kept.last() == Some(&0) {
            kept.pop();
        }
        if kept.is_empty() {
            Self {
                digits: Vec::new(),
                exp10: 0,
            }
        } else {
            let trimmed_zeros =
                (sig + if round_up && kept.len() > sig { 1 } else { 0 }).saturating_sub(kept.len());
            let total_digits_top = (self.digits.len() as i32)
                + self.exp10
                + if round_up && self.all_nines_prefix(sig) {
                    1
                } else {
                    0
                };
            let _ = (new_exp, trimmed_zeros);
            let adj_exp = total_digits_top - (kept.len() as i32);
            Self {
                digits: kept,
                exp10: adj_exp,
            }
        }
    }

    fn all_nines_prefix(&self, n: usize) -> bool {
        self.digits.iter().take(n).all(|&d| d == 9)
    }

    pub fn split_int_frac(&self, frac_len: usize) -> (Vec<u8>, Vec<u8>) {
        if self.digits.is_empty() {
            return (Vec::new(), vec![0u8; frac_len]);
        }
        let top_pow = self.exp10 + (self.digits.len() as i32) - 1;
        let mut int_digits = Vec::new();
        if top_pow >= 0 {
            for p in (0..=top_pow).rev() {
                int_digits.push(self.digit_at_pow10(p));
            }
        }
        let mut frac_digits = Vec::with_capacity(frac_len);
        for k in 1..=(frac_len as i32) {
            frac_digits.push(self.digit_at_pow10(-k));
        }
        (int_digits, frac_digits)
    }

    pub fn digit_at_pow10(&self, pow10: i32) -> u8 {
        if self.digits.is_empty() || pow10 < self.exp10 {
            return 0;
        }
        let offset_from_low = (pow10 - self.exp10) as usize;
        if offset_from_low >= self.digits.len() {
            return 0;
        }
        let idx = self.digits.len() - 1 - offset_from_low;
        self.digits[idx]
    }
}

pub fn render_decorative(
    pieces: &[DecorativePiece],
    text_sub: Option<&str>,
    out: &mut String,
    fill_slot: &mut Option<(usize, char)>,
) {
    for p in pieces {
        match p {
            DecorativePiece::Literal(s) | DecorativePiece::Currency(s) => out.push_str(s),
            DecorativePiece::Spacer => out.push(' '),
            DecorativePiece::FillRepeat(ch) => {
                *fill_slot = Some((out.len(), *ch));
            }
            DecorativePiece::MinusSign => out.push('-'),
            DecorativePiece::PlusSign => out.push('+'),
            DecorativePiece::PercentSign => out.push('%'),
            DecorativePiece::AtValue => {
                if let Some(t) = text_sub {
                    out.push_str(t);
                }
            }
        }
    }
}

pub fn apply_fill_repeat(
    mut rendered: String,
    fill_slot: Option<(usize, char)>,
    target_width: Option<usize>,
) -> String {
    if let (Some((byte_idx, fill_ch)), Some(width)) = (fill_slot, target_width) {
        let cur_chars = rendered.chars().count();
        if width > cur_chars {
            let pad: String = std::iter::repeat(fill_ch).take(width - cur_chars).collect();
            rendered.insert_str(byte_idx, &pad);
        }
    }
    rendered
}

pub fn format_general_number(val: f64, locale: GridLocaleId, dbnum: Option<DbNumMode>) -> String {
    if !val.is_finite() {
        return "#NUM!".to_owned();
    }
    if val == 0.0 {
        if let Some(db) = dbnum {
            return format_dbnum_u128(0, locale, db);
        }
        return "0".to_owned();
    }
    let neg = val < 0.0;
    let abs_v = val.abs();
    let spec = locale.spec();

    if let Some(db) = dbnum {
        if abs_v < (u128::MAX as f64) && abs_v.fract() == 0.0 {
            let s = format_dbnum_u128(abs_v.round() as u128, locale, db);
            return if neg { format!("-{}", s) } else { s };
        }
    }

    if !(1e-4..1e11).contains(&abs_v) {
        if (1e-9..1e-4).contains(&abs_v) {
            let dec = DecimalSig::from_abs_f64(abs_v);
            let lead_zeros = (-dec.exp10 - (dec.digits.len() as i32)) as usize;
            let total_len = 2 + lead_zeros + dec.digits.len();
            if total_len <= 11 {
                let mut out = String::new();
                if neg {
                    out.push('-');
                }
                out.push('0');
                out.push(spec.decimal_sep);
                for _ in 0..lead_zeros {
                    out.push('0');
                }
                for &d in &dec.digits {
                    out.push((b'0' + d) as char);
                }
                return out;
            }
        }
        return format_general_scientific(val, spec.decimal_sep);
    }

    let dec = DecimalSig::from_abs_f64(abs_v).round_to_sig_digits(11);
    let top_pow = if dec.is_zero() {
        0
    } else {
        dec.exp10 + (dec.digits.len() as i32) - 1
    };

    if top_pow >= 11 {
        return format_general_scientific(val, spec.decimal_sep);
    }

    let int_len = if top_pow >= 0 {
        (top_pow + 1) as usize
    } else {
        1
    };
    let max_frac = 10_usize.saturating_sub(int_len);
    let rounded = dec.round_to_frac_places(max_frac as i32);
    let (int_digits, mut frac_digits) = rounded.split_int_frac(max_frac);

    while frac_digits.last() == Some(&0) {
        frac_digits.pop();
    }

    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if int_digits.is_empty() {
        out.push('0');
    } else {
        for d in int_digits {
            out.push((b'0' + d) as char);
        }
    }
    if !frac_digits.is_empty() {
        out.push(spec.decimal_sep);
        for d in frac_digits {
            out.push((b'0' + d) as char);
        }
    }
    out
}

fn format_general_scientific(val: f64, dec_sep: char) -> String {
    let neg = val < 0.0;
    let abs_v = val.abs();
    let dec = DecimalSig::from_abs_f64(abs_v).round_to_sig_digits(6);
    if dec.is_zero() {
        return "0".to_owned();
    }
    let exp = dec.exp10 + (dec.digits.len() as i32) - 1;
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push((b'0' + dec.digits[0]) as char);
    if dec.digits.len() > 1 {
        out.push(dec_sep);
        for &d in &dec.digits[1..] {
            out.push((b'0' + d) as char);
        }
    }
    out.push('E');
    if exp >= 0 {
        out.push('+');
    } else {
        out.push('-');
    }
    let _ = write!(out, "{:02}", exp.abs());
    out
}

fn format_dbnum_u128(val: u128, locale: GridLocaleId, mode: DbNumMode) -> String {
    match locale {
        GridLocaleId::KoKr => ko::format_korean_dbnum(val, mode.code()),
        GridLocaleId::JaJp => ja::format_japanese_dbnum(val, mode.code()),
        _ => ko::format_korean_dbnum(val, mode.code()),
    }
}

pub fn format_numeric_pattern(
    abs_val: f64,
    prepend_minus: bool,
    pat: &NumericPattern,
    locale: GridLocaleId,
    dbnum: Option<DbNumMode>,
    target_width: Option<usize>,
) -> String {
    let spec = locale.spec();
    let mut dec = DecimalSig::from_abs_f64(abs_val);
    let scale_shift = (pat.percent_count as i32) * 2 - (pat.trailing_comma_divisors as i32) * 3;
    dec.shift_exp10(scale_shift);

    let frac_cap = pat.frac_slots.len();
    let rounded = dec.round_to_frac_places(frac_cap as i32);
    let (int_digits, frac_digits) = rounded.split_int_frac(frac_cap);

    let mut out = String::new();
    let mut fill_slot = None;

    if prepend_minus {
        out.push('-');
    }
    render_decorative(&pat.prefix, None, &mut out, &mut fill_slot);

    if let Some(db) = dbnum {
        if pat.frac_slots.is_empty() {
            let mut v128 = 0u128;
            for &d in &int_digits {
                v128 = v128.saturating_mul(10).saturating_add(d as u128);
            }
            let mut db_str = format_dbnum_u128(v128, locale, db);
            if matches!(locale, GridLocaleId::JaJp) && db == DbNumMode::DbNum3 && pat.use_grouping {
                let grouped = render_int_slots(&int_digits, &pat.int_slots, true, ',');
                db_str = ja::to_zenkaku_ascii(&grouped);
            }
            out.push_str(&db_str);
            render_decorative(&pat.suffix, None, &mut out, &mut fill_slot);
            return apply_fill_repeat(out, fill_slot, target_width);
        }
    }

    let int_rendered = render_int_slots(
        &int_digits,
        &pat.int_slots,
        pat.use_grouping,
        spec.group_sep,
    );
    out.push_str(&int_rendered);

    let frac_rendered = render_frac_slots(&frac_digits, &pat.frac_slots);
    if pat.has_decimal_dot && (!frac_rendered.is_empty() || pat.frac_slots.is_empty()) {
        out.push(spec.decimal_sep);
    }
    out.push_str(&frac_rendered);

    render_decorative(&pat.suffix, None, &mut out, &mut fill_slot);
    apply_fill_repeat(out, fill_slot, target_width)
}

fn render_int_slots(
    int_digits: &[u8],
    int_slots: &[DigitSlot],
    use_grouping: bool,
    group_sep: char,
) -> String {
    let mut significant: &[u8] = int_digits;
    while significant.first() == Some(&0) {
        significant = &significant[1..];
    }

    let slot_len = int_slots.len();
    let dig_len = significant.len();
    let total_positions = slot_len.max(dig_len);
    if total_positions == 0 {
        return String::new();
    }

    let mut out = String::with_capacity(total_positions + total_positions / 3);
    for pos in 0..total_positions {
        let pow_from_right = total_positions - 1 - pos;
        let has_digit = pos >= total_positions - dig_len;
        let slot = if pos >= total_positions - slot_len {
            int_slots[pos - (total_positions - slot_len)]
        } else {
            DigitSlot::Hash
        };

        if has_digit {
            let d = significant[pos - (total_positions - dig_len)];
            out.push((b'0' + d) as char);
            if use_grouping && pow_from_right > 0 && pow_from_right % 3 == 0 {
                out.push(group_sep);
            }
        } else {
            match slot {
                DigitSlot::Zero => {
                    out.push('0');
                    if use_grouping && pow_from_right > 0 && pow_from_right % 3 == 0 {
                        out.push(group_sep);
                    }
                }
                DigitSlot::Question => {
                    out.push(' ');
                }
                DigitSlot::Hash => {}
            }
        }
    }
    out
}

fn render_frac_slots(frac_digits: &[u8], frac_slots: &[DigitSlot]) -> String {
    if frac_slots.is_empty() {
        return String::new();
    }
    let last_nonzero = frac_digits.iter().rposition(|&d| d != 0);
    let mut out = String::with_capacity(frac_slots.len());
    for (idx, &slot) in frac_slots.iter().enumerate() {
        let d = frac_digits.get(idx).copied().unwrap_or(0);
        let within_sig = match last_nonzero {
            Some(last) => idx <= last,
            None => false,
        };
        if within_sig {
            out.push((b'0' + d) as char);
        } else {
            match slot {
                DigitSlot::Zero => out.push('0'),
                DigitSlot::Question => out.push(' '),
                DigitSlot::Hash => {}
            }
        }
    }
    out
}
