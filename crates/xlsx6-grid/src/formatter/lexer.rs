use super::colors::{parse_color_bracket_token, FormatColor};
use crate::locale::GridLocaleId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConditionOp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionCondition {
    pub op: ConditionOp,
    pub threshold: f64,
}

impl SectionCondition {
    pub fn matches(self, val: f64) -> bool {
        match self.op {
            ConditionOp::Lt => val < self.threshold,
            ConditionOp::Le => val <= self.threshold,
            ConditionOp::Gt => val > self.threshold,
            ConditionOp::Ge => val >= self.threshold,
            ConditionOp::Eq => (val - self.threshold).abs() <= 1e-12,
            ConditionOp::Ne => (val - self.threshold).abs() > 1e-12,
        }
    }

    pub fn suppresses_auto_minus(self) -> bool {
        matches!(self.op, ConditionOp::Lt | ConditionOp::Le | ConditionOp::Eq)
            && self.threshold <= 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DbNumMode {
    DbNum1,
    DbNum2,
    DbNum3,
    DbNum4,
}

impl DbNumMode {
    pub fn code(self) -> u8 {
        match self {
            DbNumMode::DbNum1 => 1,
            DbNumMode::DbNum2 => 2,
            DbNumMode::DbNum3 => 3,
            DbNumMode::DbNum4 => 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RawFmtToken {
    General,
    DigitZero,
    DigitHash,
    DigitQuestion,
    Dot,
    Comma,
    Percent,
    Slash,
    Plus,
    Minus,
    ExpUpperPlus,
    ExpUpperMinus,
    ExpLowerPlus,
    ExpLowerMinus,
    AtText,
    FillRepeat(char),
    SpacerWidth(char),
    Literal(String),
    Color(FormatColor),
    Condition(SectionCondition),
    LocaleCurrency {
        currency: Option<String>,
        locale_override: Option<GridLocaleId>,
        raw_lcid: Option<u32>,
    },
    DbNum(DbNumMode),
    ElapsedHours(usize),
    ElapsedMinutes(usize),
    ElapsedSeconds(usize),
    DateLetters(char, usize),
    AmPm {
        upper: bool,
        short: bool,
    },
}

pub fn split_raw_sections(code: &str) -> Vec<String> {
    let mut sections = Vec::new();
    let mut cur = String::new();
    let mut chars = code.chars().peekable();
    let mut in_quotes = false;
    let mut in_brackets = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            cur.push(ch);
            if ch == '"' {
                in_quotes = false;
            }
            continue;
        }
        if in_brackets {
            cur.push(ch);
            if ch == ']' {
                in_brackets = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_quotes = true;
                cur.push(ch);
            }
            '[' => {
                in_brackets = true;
                cur.push(ch);
            }
            '\\' => {
                cur.push(ch);
                if let Some(next_c) = chars.next() {
                    cur.push(next_c);
                }
            }
            '*' | '_' => {
                cur.push(ch);
                if let Some(next_c) = chars.next() {
                    cur.push(next_c);
                }
            }
            ';' => {
                sections.push(cur);
                cur = String::new();
            }
            _ => cur.push(ch),
        }
    }
    sections.push(cur);
    if sections.len() > 4 {
        sections.truncate(4);
    }
    sections
}

pub fn lex_section(section: &str) -> Vec<RawFmtToken> {
    let mut out = Vec::new();
    let chars: Vec<char> = section.chars().collect();
    let n = chars.len();
    let mut i = 0usize;

    while i < n {
        let ch = chars[i];
        match ch {
            '"' => {
                i += 1;
                let mut lit = String::new();
                while i < n && chars[i] != '"' {
                    lit.push(chars[i]);
                    i += 1;
                }
                if i < n && chars[i] == '"' {
                    i += 1;
                }
                if !lit.is_empty() {
                    out.push(RawFmtToken::Literal(lit));
                }
            }
            '\\' => {
                i += 1;
                if i < n {
                    out.push(RawFmtToken::Literal(chars[i].to_string()));
                    i += 1;
                }
            }
            '_' => {
                i += 1;
                if i < n {
                    out.push(RawFmtToken::SpacerWidth(chars[i]));
                    i += 1;
                }
            }
            '*' => {
                i += 1;
                if i < n {
                    out.push(RawFmtToken::FillRepeat(chars[i]));
                    i += 1;
                }
            }
            '[' => {
                let start = i + 1;
                let mut end = start;
                while end < n && chars[end] != ']' {
                    end += 1;
                }
                let inner: String = chars[start..end].iter().collect();
                i = if end < n { end + 1 } else { end };
                if let Some(tok) = parse_bracket_token(&inner) {
                    out.push(tok);
                } else {
                    out.push(RawFmtToken::Literal(format!("[{}]", inner)));
                }
            }
            '0' => {
                out.push(RawFmtToken::DigitZero);
                i += 1;
            }
            '#' => {
                out.push(RawFmtToken::DigitHash);
                i += 1;
            }
            '?' => {
                out.push(RawFmtToken::DigitQuestion);
                i += 1;
            }
            '.' => {
                out.push(RawFmtToken::Dot);
                i += 1;
            }
            ',' => {
                out.push(RawFmtToken::Comma);
                i += 1;
            }
            '%' => {
                out.push(RawFmtToken::Percent);
                i += 1;
            }
            '/' => {
                out.push(RawFmtToken::Slash);
                i += 1;
            }
            '+' => {
                out.push(RawFmtToken::Plus);
                i += 1;
            }
            '-' => {
                out.push(RawFmtToken::Minus);
                i += 1;
            }
            '@' => {
                out.push(RawFmtToken::AtText);
                i += 1;
            }
            _ => {
                if match_ci_slice(&chars[i..], "GENERAL") {
                    out.push(RawFmtToken::General);
                    i += 7;
                    continue;
                }
                if match_ci_slice(&chars[i..], "AM/PM") {
                    let upper = chars[i].is_ascii_uppercase();
                    out.push(RawFmtToken::AmPm {
                        upper,
                        short: false,
                    });
                    i += 5;
                    continue;
                }
                if match_ci_slice(&chars[i..], "A/P") {
                    let upper = chars[i].is_ascii_uppercase();
                    out.push(RawFmtToken::AmPm { upper, short: true });
                    i += 3;
                    continue;
                }
                if (ch == 'E' || ch == 'e')
                    && i + 1 < n
                    && (chars[i + 1] == '+' || chars[i + 1] == '-')
                {
                    let tok = match (ch, chars[i + 1]) {
                        ('E', '+') => RawFmtToken::ExpUpperPlus,
                        ('E', '-') => RawFmtToken::ExpUpperMinus,
                        ('e', '+') => RawFmtToken::ExpLowerPlus,
                        _ => RawFmtToken::ExpLowerMinus,
                    };
                    out.push(tok);
                    i += 2;
                    continue;
                }
                let lc = ch.to_ascii_lowercase();
                if matches!(lc, 'y' | 'm' | 'd' | 'h' | 's' | 'g' | 'e' | 'b' | 'a') {
                    if lc == 'a' {
                        let mut cnt = 1usize;
                        while i + cnt < n && chars[i + cnt].eq_ignore_ascii_case(&'a') {
                            cnt += 1;
                        }
                        if cnt >= 3 {
                            out.push(RawFmtToken::DateLetters('a', cnt));
                            i += cnt;
                            continue;
                        }
                    } else {
                        let mut cnt = 1usize;
                        while i + cnt < n && chars[i + cnt].to_ascii_lowercase() == lc {
                            cnt += 1;
                        }
                        out.push(RawFmtToken::DateLetters(lc, cnt));
                        i += cnt;
                        continue;
                    }
                }
                out.push(RawFmtToken::Literal(ch.to_string()));
                i += 1;
            }
        }
    }
    out
}

fn match_ci_slice(slice: &[char], target_upper: &str) -> bool {
    let t_bytes = target_upper.as_bytes();
    if slice.len() < t_bytes.len() {
        return false;
    }
    for (idx, &tb) in t_bytes.iter().enumerate() {
        if slice[idx].to_ascii_uppercase() as u32 != tb as u32 {
            return false;
        }
    }
    true
}

fn parse_bracket_token(inner: &str) -> Option<RawFmtToken> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix('$') {
        let (curr_part, lcid_part) = match rest.split_once('-') {
            Some((c, l)) => (c, Some(l.trim())),
            None => (rest, None),
        };
        let currency = if curr_part.is_empty() {
            None
        } else {
            Some(curr_part.to_owned())
        };
        let mut raw_lcid = None;
        let mut locale_override = None;
        if let Some(l_str) = lcid_part {
            if let Ok(code) = u32::from_str_radix(l_str, 16) {
                raw_lcid = Some(code);
                locale_override = GridLocaleId::from_lcid(code);
            } else {
                locale_override = GridLocaleId::from_bcp47(l_str);
            }
        }
        return Some(RawFmtToken::LocaleCurrency {
            currency,
            locale_override,
            raw_lcid,
        });
    }

    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "dbnum1" => return Some(RawFmtToken::DbNum(DbNumMode::DbNum1)),
        "dbnum2" => return Some(RawFmtToken::DbNum(DbNumMode::DbNum2)),
        "dbnum3" => return Some(RawFmtToken::DbNum(DbNumMode::DbNum3)),
        "dbnum4" => return Some(RawFmtToken::DbNum(DbNumMode::DbNum4)),
        _ => {}
    }

    if lower.chars().all(|c| c == 'h') {
        return Some(RawFmtToken::ElapsedHours(lower.len()));
    }
    if lower.chars().all(|c| c == 'm') {
        return Some(RawFmtToken::ElapsedMinutes(lower.len()));
    }
    if lower.chars().all(|c| c == 's') {
        return Some(RawFmtToken::ElapsedSeconds(lower.len()));
    }

    if let Some(cond) = parse_condition_bracket(trimmed) {
        return Some(RawFmtToken::Condition(cond));
    }

    if let Some(col) = parse_color_bracket_token(trimmed) {
        return Some(RawFmtToken::Color(col));
    }

    None
}

fn parse_condition_bracket(trimmed: &str) -> Option<SectionCondition> {
    let ops = [
        ("<=", ConditionOp::Le),
        (">=", ConditionOp::Ge),
        ("<>", ConditionOp::Ne),
        ("<", ConditionOp::Lt),
        (">", ConditionOp::Gt),
        ("=", ConditionOp::Eq),
    ];
    for (prefix, op) in ops {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let val = rest.trim().parse::<f64>().ok()?;
            if val.is_finite() {
                return Some(SectionCondition { op, threshold: val });
            }
        }
    }
    None
}
