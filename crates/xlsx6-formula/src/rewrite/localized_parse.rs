use crate::ast::{parse_formula, Expr};
use crate::fn_registry::{canonicalize_localized_fn_name, FormulaLocale};
use xlsx6_grid::{CalcError, GridLocaleId};

pub fn grid_to_formula_locale(locale: GridLocaleId) -> FormulaLocale {
    match locale {
        GridLocaleId::EnUs | GridLocaleId::EnCa => FormulaLocale::EnUs,
        GridLocaleId::EnGb | GridLocaleId::EnAu => FormulaLocale::EnGb,
        GridLocaleId::KoKr => FormulaLocale::KoKr,
        GridLocaleId::JaJp => FormulaLocale::JaJp,
        GridLocaleId::DeDe | GridLocaleId::DeAt | GridLocaleId::DeCh => FormulaLocale::DeDe,
        GridLocaleId::FrFr | GridLocaleId::FrCa | GridLocaleId::FrCh => FormulaLocale::FrFr,
        GridLocaleId::EsEs | GridLocaleId::EsMx | GridLocaleId::EsAr => FormulaLocale::EsEs,
    }
}

pub fn normalize_localized_formula_to_en(raw: &str, locale: GridLocaleId) -> String {
    let spec = locale.spec();
    let fn_loc = grid_to_formula_locale(locale);
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix('=').unwrap_or(trimmed);
    let chars: Vec<char> = body.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(body.len() + 16);

    let mut i = 0usize;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;

    while i < n {
        let ch = chars[i];
        if ch == '"' {
            out.push('"');
            i += 1;
            while i < n {
                out.push(chars[i]);
                if chars[i] == '"' {
                    if i + 1 < n && chars[i + 1] == '"' {
                        out.push('"');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if ch == '\'' {
            out.push('\'');
            i += 1;
            while i < n {
                out.push(chars[i]);
                if chars[i] == '\'' {
                    if i + 1 < n && chars[i + 1] == '\'' {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        if ch == '[' {
            bracket_depth += 1;
            out.push('[');
            i += 1;
            continue;
        }
        if ch == ']' {
            bracket_depth = bracket_depth.saturating_sub(1);
            out.push(']');
            i += 1;
            continue;
        }
        if bracket_depth > 0 {
            out.push(ch);
            i += 1;
            continue;
        }

        if ch == '{' {
            brace_depth += 1;
            out.push('{');
            i += 1;
            continue;
        }
        if ch == '}' {
            brace_depth = brace_depth.saturating_sub(1);
            out.push('}');
            i += 1;
            continue;
        }

        if ch.is_ascii_digit() {
            let start = i;
            while i < n && chars[i].is_ascii_digit() {
                out.push(chars[i]);
                i += 1;
            }
            if i < n && chars[i] == spec.decimal_sep {
                let next_is_digit = i + 1 < n && chars[i + 1].is_ascii_digit();
                if spec.decimal_sep == '.' || next_is_digit {
                    out.push('.');
                    i += 1;
                    while i < n && chars[i].is_ascii_digit() {
                        out.push(chars[i]);
                        i += 1;
                    }
                }
            }
            if i < n && (chars[i] == 'E' || chars[i] == 'e') {
                let has_exp = (i + 1 < n && chars[i + 1].is_ascii_digit())
                    || (i + 2 < n
                        && (chars[i + 1] == '+' || chars[i + 1] == '-')
                        && chars[i + 2].is_ascii_digit());
                if has_exp {
                    out.push(chars[i]);
                    i += 1;
                    if chars[i] == '+' || chars[i] == '-' {
                        out.push(chars[i]);
                        i += 1;
                    }
                    while i < n && chars[i].is_ascii_digit() {
                        out.push(chars[i]);
                        i += 1;
                    }
                }
            }
            let _ = start;
            continue;
        }

        if brace_depth > 0 {
            if ch == spec.array_row_sep {
                out.push(';');
                i += 1;
                continue;
            }
            if ch == spec.array_col_sep {
                out.push(',');
                i += 1;
                continue;
            }
        } else if ch == spec.list_sep {
            out.push(',');
            i += 1;
            continue;
        }

        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            i += 1;
            while i < n
                && (chars[i].is_alphanumeric()
                    || chars[i] == '_'
                    || chars[i] == '.'
                    || chars[i] == '$')
            {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < n && chars[look].is_whitespace() {
                look += 1;
            }
            let next_is_lparen = look < n && chars[look] == '(';
            let next_is_sheet = look < n && chars[look] == '!';

            if !next_is_sheet && next_is_lparen {
                if let Some(canon) = canonicalize_localized_fn_name(&ident, fn_loc) {
                    out.push_str(canon);
                    continue;
                }
            } else if !next_is_sheet {
                if let Some(b) = locale.match_boolean_literal(&ident) {
                    out.push_str(if b { "TRUE" } else { "FALSE" });
                    continue;
                }
            }
            out.push_str(&ident);
            continue;
        }

        out.push(ch);
        i += 1;
    }

    format!("={}", out)
}

pub fn parse_localized_formula(raw: &str, locale: GridLocaleId) -> Result<Expr, CalcError> {
    let en = normalize_localized_formula_to_en(raw, locale);
    parse_formula(&en)
}
