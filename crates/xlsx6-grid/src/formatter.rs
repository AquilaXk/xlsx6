pub mod catalog;
pub mod colors;
pub mod dates;
pub mod fractions;
pub mod lexer;
pub mod number;
pub mod parse_input;
pub mod parser;
pub mod scientific;

use crate::bitgrid::CellValue;
use crate::date_system::DateSystem;
use crate::locale::GridLocaleId;
use crate::style::HAlign;

pub use catalog::{
    adjust_format_decimal_places, build_accounting_format_code, build_currency_format_code,
    inspect_num_fmt, lookup_iso_currency, lookup_windows_lcid, IsoCurrencySpec, LcidEntry,
    NegativeDisplayStyle, NumFmtDescriptor, ISO_4217_CURRENCIES, WINDOWS_LCID_CATALOG,
};
pub use colors::{
    argb_to_argb_hex, argb_to_rgb_hex, color_from_1_to_56, indexed_palette_argb,
    nearest_color_1_to_56, parse_color_bracket_token, FormatColor, LEGACY_56_COLOR_ARGB,
};
pub use parse_input::{parse_formatted_input, ParsedInputKind, ParsedUserInput};
pub use parser::{compile_num_fmt, CompiledNumFmt, CompiledSection, NumFmtCache, SectionBody};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormattedCell {
    pub text: String,
    pub color: Option<u32>,
    pub color_index_1_to_56: Option<u8>,
    pub align_hint: HAlign,
}

#[derive(Debug, Default, Clone)]
pub struct NumFmtEngine {
    cache: NumFmtCache,
}

impl NumFmtEngine {
    pub fn new() -> Self {
        Self {
            cache: NumFmtCache::default(),
        }
    }

    pub fn format_cell(
        &mut self,
        value: &CellValue,
        num_fmt_code: Option<&str>,
        locale: GridLocaleId,
        system: DateSystem,
        target_width: Option<usize>,
    ) -> FormattedCell {
        let code = num_fmt_code.unwrap_or("General");
        let compiled = self.cache.get_or_compile(code, locale);
        format_with_compiled(value, compiled, locale, system, target_width)
    }

    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }
}

pub fn format_cell_value(
    value: &CellValue,
    num_fmt_code: Option<&str>,
    locale: GridLocaleId,
    system: DateSystem,
) -> FormattedCell {
    format_cell_value_with_width(value, num_fmt_code, locale, system, None)
}

pub fn format_cell_value_with_width(
    value: &CellValue,
    num_fmt_code: Option<&str>,
    locale: GridLocaleId,
    system: DateSystem,
    target_width: Option<usize>,
) -> FormattedCell {
    let code = num_fmt_code.unwrap_or("General");
    let compiled = compile_num_fmt(code, locale);
    format_with_compiled(value, &compiled, locale, system, target_width)
}

pub fn format_with_compiled(
    value: &CellValue,
    compiled: &CompiledNumFmt,
    base_locale: GridLocaleId,
    system: DateSystem,
    target_width: Option<usize>,
) -> FormattedCell {
    match value {
        CellValue::Blank => FormattedCell {
            text: String::new(),
            color: None,
            color_index_1_to_56: None,
            align_hint: HAlign::General,
        },
        CellValue::Bool(b) => {
            let spec = base_locale.spec();
            let txt = if *b { spec.bool_true } else { spec.bool_false };
            FormattedCell {
                text: txt.to_owned(),
                color: None,
                color_index_1_to_56: None,
                align_hint: HAlign::Center,
            }
        }
        CellValue::Error(err) => FormattedCell {
            text: err.as_excel_str().to_owned(),
            color: None,
            color_index_1_to_56: None,
            align_hint: HAlign::Center,
        },
        CellValue::Text(s) => format_text_cell(s, compiled, target_width),
        CellValue::Number(raw_n) => {
            if !raw_n.is_finite() {
                return FormattedCell {
                    text: "#NUM!".to_owned(),
                    color: None,
                    color_index_1_to_56: None,
                    align_hint: HAlign::Center,
                };
            }
            let n = if *raw_n == 0.0 { 0.0 } else { *raw_n };
            format_number_cell(n, compiled, base_locale, system, target_width)
        }
    }
}

fn format_text_cell(
    s: &str,
    compiled: &CompiledNumFmt,
    target_width: Option<usize>,
) -> FormattedCell {
    let sec_opt = if compiled.sections.len() == 4 {
        Some(&compiled.sections[3])
    } else if compiled.sections.len() == 1 {
        match &compiled.sections[0].body {
            SectionBody::TextTemplate(pieces)
                if pieces
                    .iter()
                    .any(|p| matches!(p, parser::DecorativePiece::AtValue)) =>
            {
                Some(&compiled.sections[0])
            }
            _ => None,
        }
    } else {
        None
    };

    if let Some(sec) = sec_opt {
        let color = sec.color.map(|c| c.argb);
        let color_index_1_to_56 = sec.color.map(|c| c.color_index_1_to_56);
        let text = match &sec.body {
            SectionBody::Empty => String::new(),
            SectionBody::TextTemplate(pieces) => {
                let mut out = String::new();
                let mut fill_slot = None;
                number::render_decorative(pieces, Some(s), &mut out, &mut fill_slot);
                number::apply_fill_repeat(out, fill_slot, target_width)
            }
            SectionBody::General { prefix, suffix } => {
                let mut out = String::new();
                let mut fill_slot = None;
                number::render_decorative(prefix, Some(s), &mut out, &mut fill_slot);
                out.push_str(s);
                number::render_decorative(suffix, Some(s), &mut out, &mut fill_slot);
                number::apply_fill_repeat(out, fill_slot, target_width)
            }
            _ => s.to_owned(),
        };
        FormattedCell {
            text,
            color,
            color_index_1_to_56,
            align_hint: HAlign::Left,
        }
    } else {
        FormattedCell {
            text: s.to_owned(),
            color: None,
            color_index_1_to_56: None,
            align_hint: HAlign::Left,
        }
    }
}

fn select_numeric_section(
    val: f64,
    sections: &[CompiledSection],
) -> Option<(&CompiledSection, bool)> {
    let n = sections.len();
    if n == 0 {
        return None;
    }

    let has_any_cond = sections
        .iter()
        .take(n.min(3))
        .any(|s| s.condition.is_some());
    if has_any_cond {
        for (idx, sec) in sections.iter().take(n.min(3)).enumerate() {
            if let Some(cond) = sec.condition {
                if cond.matches(val) {
                    let suppress_minus = idx == 1 || cond.suppresses_auto_minus();
                    return Some((sec, val < 0.0 && !suppress_minus));
                }
            } else {
                let suppress_minus = idx == 1 && n >= 2;
                return Some((sec, val < 0.0 && !suppress_minus));
            }
        }
        return None;
    }

    match n {
        1 => Some((&sections[0], val < 0.0)),
        2 => {
            if val >= 0.0 {
                Some((&sections[0], false))
            } else {
                Some((&sections[1], false))
            }
        }
        _ => {
            if val > 0.0 {
                Some((&sections[0], false))
            } else if val < 0.0 {
                Some((&sections[1], false))
            } else {
                Some((&sections[2], false))
            }
        }
    }
}

fn format_number_cell(
    val: f64,
    compiled: &CompiledNumFmt,
    base_locale: GridLocaleId,
    system: DateSystem,
    target_width: Option<usize>,
) -> FormattedCell {
    let (sec, prepend_minus) = match select_numeric_section(val, &compiled.sections) {
        Some(pair) => pair,
        None => {
            return FormattedCell {
                text: "#####".to_owned(),
                color: None,
                color_index_1_to_56: None,
                align_hint: HAlign::Right,
            };
        }
    };

    let eff_locale = sec.locale_override.unwrap_or(base_locale);
    let color = sec.color.map(|c| c.argb);
    let color_index_1_to_56 = sec.color.map(|c| c.color_index_1_to_56);
    let abs_val = val.abs();

    let text = match &sec.body {
        SectionBody::Empty => String::new(),
        SectionBody::General { prefix, suffix } => {
            let signed_for_gen = if prepend_minus { -abs_val } else { abs_val };
            let core = number::format_general_number(signed_for_gen, eff_locale, sec.dbnum);
            let mut out = String::new();
            let mut fill_slot = None;
            number::render_decorative(prefix, None, &mut out, &mut fill_slot);
            out.push_str(&core);
            number::render_decorative(suffix, None, &mut out, &mut fill_slot);
            number::apply_fill_repeat(out, fill_slot, target_width)
        }
        SectionBody::TextTemplate(pieces) => {
            let mut out = String::new();
            let mut fill_slot = None;
            if prepend_minus {
                out.push('-');
            }
            let gen_sub = number::format_general_number(abs_val, eff_locale, sec.dbnum);
            number::render_decorative(pieces, Some(&gen_sub), &mut out, &mut fill_slot);
            number::apply_fill_repeat(out, fill_slot, target_width)
        }
        SectionBody::DateTime {
            pieces,
            has_ampm,
            max_subsec_digits,
        } => {
            let serial_for_dt = if prepend_minus { -abs_val } else { val };
            dates::format_datetime_pieces(
                serial_for_dt,
                pieces,
                *has_ampm,
                *max_subsec_digits,
                eff_locale,
                system,
                target_width,
            )
        }
        SectionBody::Numeric(pat) => number::format_numeric_pattern(
            abs_val,
            prepend_minus,
            pat,
            eff_locale,
            sec.dbnum,
            target_width,
        ),
        SectionBody::Scientific(pat) => scientific::format_scientific_pattern(
            abs_val,
            prepend_minus,
            pat,
            eff_locale,
            target_width,
        ),
        SectionBody::Fraction(pat) => {
            fractions::format_fraction_pattern(abs_val, prepend_minus, pat, target_width)
        }
    };

    FormattedCell {
        text,
        color,
        color_index_1_to_56,
        align_hint: HAlign::Right,
    }
}
