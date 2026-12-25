use super::number::{apply_fill_repeat, render_decorative};
use super::parser::{DigitSlot, FractionPattern};

pub fn best_rational_approx(x: f64, max_den: u64) -> (u64, u64) {
    if max_den <= 1 || x <= 0.0 {
        return (x.round().max(0.0) as u64, 1);
    }
    let mut p0: u64 = 0;
    let mut q0: u64 = 1;
    let mut p1: u64 = 1;
    let mut q1: u64 = 0;
    let mut rem = x;

    for _ in 0..64 {
        let a = rem.floor() as u64;
        let q2 = a.saturating_mul(q1).saturating_add(q0);
        if q2 > max_den {
            let k = (max_den.saturating_sub(q0)) / q1.max(1);
            let cand_p = k.saturating_mul(p1).saturating_add(p0);
            let cand_q = k.saturating_mul(q1).saturating_add(q0);
            let err1 = (x - (p1 as f64) / (q1.max(1) as f64)).abs();
            let err2 = (x - (cand_p as f64) / (cand_q.max(1) as f64)).abs();
            return if cand_q > 0 && err2 < err1 - 1e-15 {
                (cand_p, cand_q)
            } else {
                (p1, q1.max(1))
            };
        }
        let p2 = a.saturating_mul(p1).saturating_add(p0);
        p0 = p1;
        q0 = q1;
        p1 = p2;
        q1 = q2;
        let diff = rem - (a as f64);
        if diff.abs() < 1e-12 {
            break;
        }
        rem = 1.0 / diff;
        if !rem.is_finite() || rem > 1e15 {
            break;
        }
    }
    (p1, q1.max(1))
}

pub fn format_fraction_pattern(
    abs_val: f64,
    prepend_minus: bool,
    pat: &FractionPattern,
    target_width: Option<usize>,
) -> String {
    let has_int_part = !pat.int_slots.is_empty();
    let max_den = match pat.fixed_denominator {
        Some(d) => d.max(1),
        None => {
            let digits = pat.den_slots.len().min(6) as u32;
            10u64.pow(digits).saturating_sub(1).max(1)
        }
    };

    let (mut whole, frac) = if has_int_part {
        let w = abs_val.floor() as u64;
        (w, (abs_val - (w as f64)).max(0.0))
    } else {
        (0u64, abs_val)
    };

    let (mut num, den) = match pat.fixed_denominator {
        Some(d) => ((frac * (d as f64)).round() as u64, d),
        None => best_rational_approx(frac, max_den),
    };

    if has_int_part && num >= den {
        whole += num / den;
        num %= den;
    }

    let mut out = String::new();
    let mut fill_slot = None;
    if prepend_minus && (whole > 0 || num > 0) {
        out.push('-');
    }
    render_decorative(&pat.prefix, None, &mut out, &mut fill_slot);

    if has_int_part {
        let hide_zero_int =
            whole == 0 && num > 0 && pat.int_slots.iter().all(|&s| s != DigitSlot::Zero);
        if !hide_zero_int {
            if whole == 0 && num == 0 {
                let q_pad = pat.int_slots.len().saturating_sub(1);
                for &s in pat.int_slots.iter().take(q_pad) {
                    match s {
                        DigitSlot::Zero => out.push('0'),
                        DigitSlot::Question => out.push(' '),
                        DigitSlot::Hash => {}
                    }
                }
                out.push('0');
            } else {
                out.push_str(&format_slot_uint(whole, &pat.int_slots, true));
            }
        } else {
            let q_spaces = pat
                .int_slots
                .iter()
                .filter(|&&s| s == DigitSlot::Question)
                .count();
            for _ in 0..q_spaces {
                out.push(' ');
            }
        }

        if num == 0 {
            let has_forced_zero_num = pat.num_slots.contains(&DigitSlot::Zero);
            if !has_forced_zero_num {
                let den_w = match pat.fixed_denominator {
                    Some(d) => d.to_string().len(),
                    None => pat.den_slots.len(),
                };
                let blank_width = 1 + pat.num_slots.len() + 1 + den_w;
                let any_question = pat
                    .num_slots
                    .iter()
                    .chain(pat.den_slots.iter())
                    .any(|&s| s == DigitSlot::Question);
                if any_question {
                    for _ in 0..blank_width {
                        out.push(' ');
                    }
                }
                render_decorative(&pat.suffix, None, &mut out, &mut fill_slot);
                return apply_fill_repeat(out, fill_slot, target_width);
            }
        }

        out.push(' ');
    }

    let num_str = format_slot_uint(num, &pat.num_slots, true);
    let den_str = match pat.fixed_denominator {
        Some(d) => d.to_string(),
        None => format_slot_uint(den, &pat.den_slots, false),
    };
    out.push_str(&num_str);
    out.push('/');
    out.push_str(&den_str);

    render_decorative(&pat.suffix, None, &mut out, &mut fill_slot);
    apply_fill_repeat(out, fill_slot, target_width)
}

fn format_slot_uint(val: u64, slots: &[DigitSlot], right_align_questions: bool) -> String {
    let digits = val.to_string();
    let d_bytes = digits.as_bytes();
    let s_len = slots.len();
    let d_len = if val == 0 && slots.iter().all(|&s| s == DigitSlot::Hash) {
        0
    } else {
        d_bytes.len()
    };
    let total = s_len.max(d_len);
    if total == 0 {
        return "0".to_owned();
    }

    if !right_align_questions {
        let mut out = String::with_capacity(total);
        out.push_str(&digits);
        if s_len > d_bytes.len() {
            for &slot in &slots[d_bytes.len()..] {
                match slot {
                    DigitSlot::Zero => out.push('0'),
                    DigitSlot::Question => out.push(' '),
                    DigitSlot::Hash => {}
                }
            }
        }
        return out;
    }

    let mut out = String::with_capacity(total);
    for pos in 0..total {
        if pos >= total - d_len {
            out.push(d_bytes[pos - (total - d_len)] as char);
        } else {
            match slots[pos - (total - s_len)] {
                DigitSlot::Zero => out.push('0'),
                DigitSlot::Question => out.push(' '),
                DigitSlot::Hash => {}
            }
        }
    }
    out
}
