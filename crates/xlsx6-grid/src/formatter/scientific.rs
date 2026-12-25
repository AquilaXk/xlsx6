use super::number::{apply_fill_repeat, render_decorative, DecimalSig};
use super::parser::{DigitSlot, ScientificPattern};
use crate::locale::GridLocaleId;

pub fn format_scientific_pattern(
    abs_val: f64,
    prepend_minus: bool,
    pat: &ScientificPattern,
    locale: GridLocaleId,
    target_width: Option<usize>,
) -> String {
    let spec = locale.spec();
    let stride = pat.int_slots.len().max(1) as i32;
    let frac_len = pat.frac_slots.len();

    let raw_dec = DecimalSig::from_abs_f64(abs_val);
    let (mant_dec, disp_exp) = if raw_dec.is_zero() {
        (raw_dec, 0i32)
    } else {
        let raw_top_exp = raw_dec.exp10 + (raw_dec.digits.len() as i32) - 1;
        let mut grp_exp = if stride == 1 {
            raw_top_exp
        } else {
            raw_top_exp.div_euclid(stride) * stride
        };

        let mut shifted = raw_dec.clone();
        shifted.shift_exp10(-grp_exp);
        let mut rounded = shifted.round_to_frac_places(frac_len as i32);

        let top_after = if rounded.is_zero() {
            0
        } else {
            rounded.exp10 + (rounded.digits.len() as i32) - 1
        };
        if top_after >= stride {
            grp_exp += stride;
            let mut reshifted = raw_dec;
            reshifted.shift_exp10(-grp_exp);
            rounded = reshifted.round_to_frac_places(frac_len as i32);
        }
        (rounded, grp_exp)
    };

    let (int_digits, frac_digits) = mant_dec.split_int_frac(frac_len);

    let mut out = String::new();
    let mut fill_slot = None;
    if prepend_minus {
        out.push('-');
    }
    render_decorative(&pat.prefix, None, &mut out, &mut fill_slot);

    let mut sig_int: &[u8] = &int_digits;
    while sig_int.first() == Some(&0) {
        sig_int = &sig_int[1..];
    }
    if sig_int.is_empty() {
        let forced_zeros = pat
            .int_slots
            .iter()
            .filter(|&&s| s == DigitSlot::Zero)
            .count()
            .max(1);
        for _ in 0..forced_zeros {
            out.push('0');
        }
    } else {
        let slot_len = pat.int_slots.len();
        let dig_len = sig_int.len();
        let total = slot_len.max(dig_len);
        for pos in 0..total {
            let has_d = pos >= total - dig_len;
            let slot = if pos >= total - slot_len {
                pat.int_slots[pos - (total - slot_len)]
            } else {
                DigitSlot::Hash
            };
            if has_d {
                out.push((b'0' + sig_int[pos - (total - dig_len)]) as char);
            } else {
                match slot {
                    DigitSlot::Zero => out.push('0'),
                    DigitSlot::Question => out.push(' '),
                    DigitSlot::Hash => {}
                }
            }
        }
    }

    if !pat.frac_slots.is_empty() {
        let last_nz = frac_digits.iter().rposition(|&d| d != 0);
        let mut frac_buf = String::with_capacity(pat.frac_slots.len());
        for (i, &slot) in pat.frac_slots.iter().enumerate() {
            let d = frac_digits.get(i).copied().unwrap_or(0);
            if last_nz.map(|l| i <= l).unwrap_or(false) {
                frac_buf.push((b'0' + d) as char);
            } else {
                match slot {
                    DigitSlot::Zero => frac_buf.push('0'),
                    DigitSlot::Question => frac_buf.push(' '),
                    DigitSlot::Hash => {}
                }
            }
        }
        if !frac_buf.is_empty() {
            out.push(spec.decimal_sep);
            out.push_str(&frac_buf);
        }
    }

    out.push(pat.exp_letter);
    if disp_exp < 0 {
        out.push('-');
    } else if pat.always_exp_sign {
        out.push('+');
    }

    let exp_abs_str = disp_exp.abs().to_string();
    let exp_bytes = exp_abs_str.as_bytes();
    let e_slots = pat.exp_slots.len();
    let e_digs = exp_bytes.len();
    let e_tot = e_slots.max(e_digs);
    for pos in 0..e_tot {
        if pos >= e_tot - e_digs {
            out.push(exp_bytes[pos - (e_tot - e_digs)] as char);
        } else {
            match pat.exp_slots[pos - (e_tot - e_slots)] {
                DigitSlot::Zero => out.push('0'),
                DigitSlot::Question => out.push(' '),
                DigitSlot::Hash => {}
            }
        }
    }

    render_decorative(&pat.suffix, None, &mut out, &mut fill_slot);
    apply_fill_repeat(out, fill_slot, target_width)
}
