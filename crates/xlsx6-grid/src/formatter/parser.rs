use super::colors::FormatColor;
use super::lexer::{lex_section, split_raw_sections, DbNumMode, RawFmtToken, SectionCondition};
use crate::locale::GridLocaleId;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigitSlot {
    Zero,
    Hash,
    Question,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecorativePiece {
    Literal(String),
    Spacer,
    FillRepeat(char),
    Currency(String),
    MinusSign,
    PlusSign,
    PercentSign,
    AtValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DatePiece {
    Year2,
    Year4,
    EraLetter(usize),
    EraYear(usize),
    MonthNum1,
    MonthNum2,
    MonthShort,
    MonthFull,
    MonthNarrow,
    DayNum1,
    DayNum2,
    WeekdayShort,
    WeekdayFull,
    CjkWeekdayShort,
    CjkWeekdayFull,
    Hour1,
    Hour2,
    Minute1,
    Minute2,
    Second1,
    Second2,
    SubSecond(usize),
    ElapsedHours(usize),
    ElapsedMinutes(usize),
    ElapsedSeconds(usize),
    AmPm { upper: bool, short: bool },
    Literal(String),
    FillRepeat(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericPattern {
    pub prefix: Vec<DecorativePiece>,
    pub int_slots: Vec<DigitSlot>,
    pub frac_slots: Vec<DigitSlot>,
    pub has_decimal_dot: bool,
    pub use_grouping: bool,
    pub trailing_comma_divisors: u32,
    pub percent_count: u32,
    pub suffix: Vec<DecorativePiece>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScientificPattern {
    pub prefix: Vec<DecorativePiece>,
    pub int_slots: Vec<DigitSlot>,
    pub frac_slots: Vec<DigitSlot>,
    pub exp_slots: Vec<DigitSlot>,
    pub exp_letter: char,
    pub always_exp_sign: bool,
    pub suffix: Vec<DecorativePiece>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FractionPattern {
    pub prefix: Vec<DecorativePiece>,
    pub int_slots: Vec<DigitSlot>,
    pub num_slots: Vec<DigitSlot>,
    pub den_slots: Vec<DigitSlot>,
    pub fixed_denominator: Option<u64>,
    pub suffix: Vec<DecorativePiece>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionBody {
    Empty,
    General {
        prefix: Vec<DecorativePiece>,
        suffix: Vec<DecorativePiece>,
    },
    TextTemplate(Vec<DecorativePiece>),
    DateTime {
        pieces: Vec<DatePiece>,
        has_ampm: bool,
        max_subsec_digits: usize,
    },
    Numeric(NumericPattern),
    Scientific(ScientificPattern),
    Fraction(FractionPattern),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledSection {
    pub color: Option<FormatColor>,
    pub condition: Option<SectionCondition>,
    pub locale_override: Option<GridLocaleId>,
    pub dbnum: Option<DbNumMode>,
    pub body: SectionBody,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledNumFmt {
    pub raw_code: String,
    pub sections: Vec<CompiledSection>,
}

impl CompiledNumFmt {
    pub fn is_date_like(&self) -> bool {
        self.sections
            .first()
            .map(|s| matches!(s.body, SectionBody::DateTime { .. }))
            .unwrap_or(false)
    }
}

#[derive(Debug, Default, Clone)]
pub struct NumFmtCache {
    entries: HashMap<(String, GridLocaleId), CompiledNumFmt>,
}

impl NumFmtCache {
    pub fn get_or_compile(&mut self, code: &str, locale: GridLocaleId) -> &CompiledNumFmt {
        let key = (code.to_owned(), locale);
        self.entries
            .entry(key)
            .or_insert_with(|| compile_num_fmt(code, locale))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub fn compile_num_fmt(code: &str, base_locale: GridLocaleId) -> CompiledNumFmt {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("General") {
        return CompiledNumFmt {
            raw_code: code.to_owned(),
            sections: vec![CompiledSection {
                color: None,
                condition: None,
                locale_override: None,
                dbnum: None,
                body: SectionBody::General {
                    prefix: Vec::new(),
                    suffix: Vec::new(),
                },
            }],
        };
    }

    let raw_secs = split_raw_sections(code);
    let mut sections = Vec::with_capacity(raw_secs.len());
    for raw in &raw_secs {
        sections.push(compile_single_section(raw, base_locale));
    }
    CompiledNumFmt {
        raw_code: code.to_owned(),
        sections,
    }
}

fn compile_single_section(raw: &str, base_locale: GridLocaleId) -> CompiledSection {
    let tokens = lex_section(raw);
    let mut color = None;
    let mut condition = None;
    let mut locale_override = None;
    let mut dbnum = None;
    let mut filtered: Vec<RawFmtToken> = Vec::with_capacity(tokens.len());

    for tok in tokens {
        match tok {
            RawFmtToken::Color(c) => color = Some(c),
            RawFmtToken::Condition(cond) => {
                if condition.is_none() {
                    condition = Some(cond);
                }
            }
            RawFmtToken::DbNum(d) => dbnum = Some(d),
            RawFmtToken::LocaleCurrency {
                currency,
                locale_override: loc,
                ..
            } => {
                if let Some(l) = loc {
                    locale_override = Some(l);
                }
                if let Some(cur) = currency {
                    filtered.push(RawFmtToken::Literal(cur));
                }
            }
            other => filtered.push(other),
        }
    }

    let eff_locale = locale_override.unwrap_or(base_locale);
    let body = classify_and_build_body(&filtered, eff_locale);

    CompiledSection {
        color,
        condition,
        locale_override,
        dbnum,
        body,
    }
}

fn token_to_digit_slot(tok: &RawFmtToken) -> Option<DigitSlot> {
    match tok {
        RawFmtToken::DigitZero => Some(DigitSlot::Zero),
        RawFmtToken::DigitHash => Some(DigitSlot::Hash),
        RawFmtToken::DigitQuestion => Some(DigitSlot::Question),
        _ => None,
    }
}

fn is_date_section(tokens: &[RawFmtToken]) -> bool {
    let mut has_date_tok = false;
    let mut has_num_slot = false;
    let mut idx = 0usize;
    while idx < tokens.len() {
        match &tokens[idx] {
            RawFmtToken::DateLetters(_, _)
            | RawFmtToken::ElapsedHours(_)
            | RawFmtToken::ElapsedMinutes(_)
            | RawFmtToken::ElapsedSeconds(_)
            | RawFmtToken::AmPm { .. } => {
                has_date_tok = true;
            }
            RawFmtToken::Dot => {
                if has_date_tok
                    && idx + 1 < tokens.len()
                    && matches!(tokens[idx + 1], RawFmtToken::DigitZero)
                {
                    idx += 1;
                    while idx < tokens.len() && matches!(tokens[idx], RawFmtToken::DigitZero) {
                        idx += 1;
                    }
                    continue;
                }
            }
            RawFmtToken::DigitZero | RawFmtToken::DigitHash | RawFmtToken::DigitQuestion => {
                has_num_slot = true;
            }
            RawFmtToken::General
            | RawFmtToken::ExpUpperPlus
            | RawFmtToken::ExpUpperMinus
            | RawFmtToken::ExpLowerPlus
            | RawFmtToken::ExpLowerMinus => return false,
            _ => {}
        }
        idx += 1;
    }
    has_date_tok && !has_num_slot
}

fn classify_and_build_body(tokens: &[RawFmtToken], _locale: GridLocaleId) -> SectionBody {
    if tokens.is_empty() {
        return SectionBody::Empty;
    }

    if tokens.iter().any(|t| matches!(t, RawFmtToken::General)) {
        let mut prefix = Vec::new();
        let mut suffix = Vec::new();
        let mut seen_gen = false;
        for t in tokens {
            if matches!(t, RawFmtToken::General) {
                seen_gen = true;
                continue;
            }
            if let Some(dp) = raw_to_decorative(t) {
                if !seen_gen {
                    prefix.push(dp);
                } else {
                    suffix.push(dp);
                }
            }
        }
        return SectionBody::General { prefix, suffix };
    }

    if is_date_section(tokens) {
        return build_datetime_body(tokens);
    }

    if let Some(exp_pos) = tokens.iter().position(|t| {
        matches!(
            t,
            RawFmtToken::ExpUpperPlus
                | RawFmtToken::ExpUpperMinus
                | RawFmtToken::ExpLowerPlus
                | RawFmtToken::ExpLowerMinus
        )
    }) {
        return build_scientific_body(tokens, exp_pos);
    }

    if let Some(slash_pos) = tokens.iter().position(|t| matches!(t, RawFmtToken::Slash)) {
        let has_digit_before = tokens[..slash_pos]
            .iter()
            .any(|t| token_to_digit_slot(t).is_some());
        let has_digit_after = tokens[slash_pos + 1..]
            .iter()
            .any(|t| token_to_digit_slot(t).is_some() || is_literal_digits(t));
        if has_digit_before && has_digit_after {
            return build_fraction_body(tokens, slash_pos);
        }
    }

    let has_any_digit = tokens.iter().any(|t| token_to_digit_slot(t).is_some());
    if has_any_digit {
        return build_numeric_body(tokens);
    }

    let mut pieces = Vec::new();
    for t in tokens {
        if let Some(dp) = raw_to_decorative(t) {
            pieces.push(dp);
        }
    }
    SectionBody::TextTemplate(pieces)
}

fn is_literal_digits(tok: &RawFmtToken) -> bool {
    match tok {
        RawFmtToken::Literal(s) => !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

fn raw_to_decorative(tok: &RawFmtToken) -> Option<DecorativePiece> {
    match tok {
        RawFmtToken::Literal(s) => Some(DecorativePiece::Literal(s.clone())),
        RawFmtToken::SpacerWidth(_) => Some(DecorativePiece::Spacer),
        RawFmtToken::FillRepeat(c) => Some(DecorativePiece::FillRepeat(*c)),
        RawFmtToken::Minus => Some(DecorativePiece::MinusSign),
        RawFmtToken::Plus => Some(DecorativePiece::PlusSign),
        RawFmtToken::Percent => Some(DecorativePiece::PercentSign),
        RawFmtToken::Dot => Some(DecorativePiece::Literal(".".to_owned())),
        RawFmtToken::Comma => Some(DecorativePiece::Literal(",".to_owned())),
        RawFmtToken::Slash => Some(DecorativePiece::Literal("/".to_owned())),
        RawFmtToken::AtText => Some(DecorativePiece::AtValue),
        RawFmtToken::DateLetters(ch, cnt) => Some(DecorativePiece::Literal(
            std::iter::repeat(*ch).take(*cnt).collect(),
        )),
        _ => None,
    }
}

fn build_datetime_body(tokens: &[RawFmtToken]) -> SectionBody {
    let mut pieces = Vec::new();
    let mut has_ampm = false;
    let mut max_subsec_digits = 0usize;

    for t in tokens {
        if matches!(t, RawFmtToken::AmPm { .. }) {
            has_ampm = true;
        }
    }

    let mut prev_was_hour = false;
    let mut i = 0usize;
    while i < tokens.len() {
        match &tokens[i] {
            RawFmtToken::DateLetters('y', cnt) | RawFmtToken::DateLetters('b', cnt) => {
                prev_was_hour = false;
                if *cnt <= 2 {
                    pieces.push(DatePiece::Year2);
                } else {
                    pieces.push(DatePiece::Year4);
                }
            }
            RawFmtToken::DateLetters('g', cnt) => {
                prev_was_hour = false;
                pieces.push(DatePiece::EraLetter(*cnt));
            }
            RawFmtToken::DateLetters('e', cnt) => {
                prev_was_hour = false;
                pieces.push(DatePiece::EraYear(*cnt));
            }
            RawFmtToken::DateLetters('d', cnt) => {
                prev_was_hour = false;
                match *cnt {
                    1 => pieces.push(DatePiece::DayNum1),
                    2 => pieces.push(DatePiece::DayNum2),
                    3 => pieces.push(DatePiece::WeekdayShort),
                    _ => pieces.push(DatePiece::WeekdayFull),
                }
            }
            RawFmtToken::DateLetters('a', cnt) => {
                prev_was_hour = false;
                if *cnt == 3 {
                    pieces.push(DatePiece::CjkWeekdayShort);
                } else {
                    pieces.push(DatePiece::CjkWeekdayFull);
                }
            }
            RawFmtToken::DateLetters('h', cnt) => {
                prev_was_hour = true;
                if *cnt == 1 {
                    pieces.push(DatePiece::Hour1);
                } else {
                    pieces.push(DatePiece::Hour2);
                }
            }
            RawFmtToken::DateLetters('s', cnt) => {
                prev_was_hour = false;
                if *cnt == 1 {
                    pieces.push(DatePiece::Second1);
                } else {
                    pieces.push(DatePiece::Second2);
                }
            }
            RawFmtToken::DateLetters('m', cnt) => {
                let next_is_sec = lookahead_is_seconds(&tokens[i + 1..]);
                let is_minute = (*cnt <= 2) && (prev_was_hour || next_is_sec);
                prev_was_hour = false;
                if is_minute {
                    if *cnt == 1 {
                        pieces.push(DatePiece::Minute1);
                    } else {
                        pieces.push(DatePiece::Minute2);
                    }
                } else {
                    match *cnt {
                        1 => pieces.push(DatePiece::MonthNum1),
                        2 => pieces.push(DatePiece::MonthNum2),
                        3 => pieces.push(DatePiece::MonthShort),
                        4 => pieces.push(DatePiece::MonthFull),
                        5 => pieces.push(DatePiece::MonthNarrow),
                        _ => pieces.push(DatePiece::MonthFull),
                    }
                }
            }
            RawFmtToken::ElapsedHours(cnt) => {
                prev_was_hour = true;
                pieces.push(DatePiece::ElapsedHours(*cnt));
            }
            RawFmtToken::ElapsedMinutes(cnt) => {
                prev_was_hour = false;
                pieces.push(DatePiece::ElapsedMinutes(*cnt));
            }
            RawFmtToken::ElapsedSeconds(cnt) => {
                prev_was_hour = false;
                pieces.push(DatePiece::ElapsedSeconds(*cnt));
            }
            RawFmtToken::AmPm { upper, short } => {
                pieces.push(DatePiece::AmPm {
                    upper: *upper,
                    short: *short,
                });
            }
            RawFmtToken::Dot => {
                let mut z_cnt = 0usize;
                while i + 1 + z_cnt < tokens.len()
                    && matches!(tokens[i + 1 + z_cnt], RawFmtToken::DigitZero)
                {
                    z_cnt += 1;
                }
                if z_cnt > 0 {
                    let clamped = z_cnt.min(3);
                    max_subsec_digits = max_subsec_digits.max(clamped);
                    pieces.push(DatePiece::SubSecond(clamped));
                    i += z_cnt;
                } else {
                    pieces.push(DatePiece::Literal(".".to_owned()));
                }
            }
            RawFmtToken::Comma => pieces.push(DatePiece::Literal(",".to_owned())),
            RawFmtToken::Slash => pieces.push(DatePiece::Literal("/".to_owned())),
            RawFmtToken::Minus => pieces.push(DatePiece::Literal("-".to_owned())),
            RawFmtToken::Plus => pieces.push(DatePiece::Literal("+".to_owned())),
            RawFmtToken::SpacerWidth(_) => pieces.push(DatePiece::Literal(" ".to_owned())),
            RawFmtToken::FillRepeat(c) => pieces.push(DatePiece::FillRepeat(*c)),
            RawFmtToken::Literal(s) => pieces.push(DatePiece::Literal(s.clone())),
            _ => {}
        }
        i += 1;
    }

    SectionBody::DateTime {
        pieces,
        has_ampm,
        max_subsec_digits,
    }
}

fn lookahead_is_seconds(rest: &[RawFmtToken]) -> bool {
    for tok in rest {
        match tok {
            RawFmtToken::DateLetters('s', _) | RawFmtToken::ElapsedSeconds(_) => return true,
            RawFmtToken::Literal(s) if s == ":" || s.trim().is_empty() => continue,
            RawFmtToken::SpacerWidth(_) => continue,
            _ => return false,
        }
    }
    false
}

fn build_scientific_body(tokens: &[RawFmtToken], exp_pos: usize) -> SectionBody {
    let (exp_letter, always_exp_sign) = match tokens[exp_pos] {
        RawFmtToken::ExpUpperPlus => ('E', true),
        RawFmtToken::ExpUpperMinus => ('E', false),
        RawFmtToken::ExpLowerPlus => ('e', true),
        RawFmtToken::ExpLowerMinus => ('e', false),
        _ => ('E', true),
    };

    let left = &tokens[..exp_pos];
    let right = &tokens[exp_pos + 1..];

    let first_d = left
        .iter()
        .position(|t| token_to_digit_slot(t).is_some())
        .unwrap_or(0);
    let mut prefix = Vec::new();
    for t in &left[..first_d] {
        if let Some(dp) = raw_to_decorative(t) {
            prefix.push(dp);
        }
    }

    let mut int_slots = Vec::new();
    let mut frac_slots = Vec::new();
    let mut seen_dot = false;
    for t in &left[first_d..] {
        if matches!(t, RawFmtToken::Dot) {
            seen_dot = true;
            continue;
        }
        if let Some(slot) = token_to_digit_slot(t) {
            if !seen_dot {
                int_slots.push(slot);
            } else {
                frac_slots.push(slot);
            }
        }
    }

    let mut exp_slots = Vec::new();
    let mut suffix = Vec::new();
    let mut past_exp_digits = false;
    for t in right {
        if !past_exp_digits {
            if let Some(slot) = token_to_digit_slot(t) {
                exp_slots.push(slot);
                continue;
            }
            if !exp_slots.is_empty() {
                past_exp_digits = true;
            }
        }
        if let Some(dp) = raw_to_decorative(t) {
            suffix.push(dp);
        }
    }
    if exp_slots.is_empty() {
        exp_slots.push(DigitSlot::Zero);
    }

    SectionBody::Scientific(ScientificPattern {
        prefix,
        int_slots,
        frac_slots,
        exp_slots,
        exp_letter,
        always_exp_sign,
        suffix,
    })
}

fn build_fraction_body(tokens: &[RawFmtToken], slash_pos: usize) -> SectionBody {
    let left = &tokens[..slash_pos];
    let right = &tokens[slash_pos + 1..];

    let first_d = left
        .iter()
        .position(|t| token_to_digit_slot(t).is_some())
        .unwrap_or(0);
    let mut prefix = Vec::new();
    for t in &left[..first_d] {
        if let Some(dp) = raw_to_decorative(t) {
            prefix.push(dp);
        }
    }

    let mut groups: Vec<Vec<DigitSlot>> = Vec::new();
    let mut cur_group: Vec<DigitSlot> = Vec::new();
    for t in &left[first_d..] {
        if let Some(slot) = token_to_digit_slot(t) {
            cur_group.push(slot);
        } else if !cur_group.is_empty() {
            groups.push(cur_group);
            cur_group = Vec::new();
        }
    }
    if !cur_group.is_empty() {
        groups.push(cur_group);
    }

    let (int_slots, num_slots) = if groups.len() >= 2 {
        let num = groups.pop().unwrap_or_else(|| vec![DigitSlot::Question]);
        let mut int_s = Vec::new();
        for g in groups {
            int_s.extend(g);
        }
        (int_s, num)
    } else {
        (
            Vec::new(),
            groups.pop().unwrap_or_else(|| vec![DigitSlot::Question]),
        )
    };

    let mut den_slots = Vec::new();
    let mut fixed_den_digits = String::new();
    let mut suffix = Vec::new();

    let mut idx = 0usize;
    while idx < right.len() {
        if let RawFmtToken::Literal(s) = &right[idx] {
            if s.chars().all(|c| c.is_whitespace())
                && den_slots.is_empty()
                && fixed_den_digits.is_empty()
            {
                idx += 1;
                continue;
            }
        }
        break;
    }

    let starts_with_fixed_nonzero = idx < right.len()
        && matches!(&right[idx], RawFmtToken::Literal(s) if s.chars().next().map(|c| ('1'..='9').contains(&c)).unwrap_or(false));

    if starts_with_fixed_nonzero {
        while idx < right.len() {
            match &right[idx] {
                RawFmtToken::DigitZero => {
                    fixed_den_digits.push('0');
                    idx += 1;
                }
                RawFmtToken::Literal(s) => {
                    let mut consumed = 0usize;
                    for ch in s.chars() {
                        if ch.is_ascii_digit() {
                            fixed_den_digits.push(ch);
                            consumed += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if consumed == s.len() {
                        idx += 1;
                    } else {
                        if consumed > 0 {
                            let rem = &s[consumed..];
                            suffix.push(DecorativePiece::Literal(rem.to_owned()));
                            idx += 1;
                        }
                        break;
                    }
                }
                _ => break,
            }
        }
    } else {
        while idx < right.len() {
            if let Some(slot) = token_to_digit_slot(&right[idx]) {
                den_slots.push(slot);
                idx += 1;
            } else {
                break;
            }
        }
    }

    while idx < right.len() {
        if let Some(dp) = raw_to_decorative(&right[idx]) {
            suffix.push(dp);
        }
        idx += 1;
    }

    let mut fixed_denominator = None;
    if !fixed_den_digits.is_empty() {
        if let Ok(v) = fixed_den_digits.parse::<u64>() {
            if v > 0 {
                fixed_denominator = Some(v);
                if den_slots.is_empty() {
                    den_slots = vec![DigitSlot::Zero; fixed_den_digits.len()];
                }
            }
        }
    }
    if den_slots.is_empty() {
        den_slots.push(DigitSlot::Question);
    }

    SectionBody::Fraction(FractionPattern {
        prefix,
        int_slots,
        num_slots,
        den_slots,
        fixed_denominator,
        suffix,
    })
}

fn build_numeric_body(tokens: &[RawFmtToken]) -> SectionBody {
    let first_d = tokens
        .iter()
        .position(|t| token_to_digit_slot(t).is_some() || matches!(t, RawFmtToken::Dot))
        .unwrap_or(0);
    let last_d = tokens
        .iter()
        .rposition(|t| token_to_digit_slot(t).is_some() || matches!(t, RawFmtToken::Dot))
        .unwrap_or(first_d);

    let mut prefix = Vec::new();
    let mut percent_count = 0u32;
    for t in &tokens[..first_d] {
        if matches!(t, RawFmtToken::Percent) {
            percent_count += 1;
        }
        if let Some(dp) = raw_to_decorative(t) {
            prefix.push(dp);
        }
    }

    let mut int_slots = Vec::new();
    let mut frac_slots = Vec::new();
    let mut has_decimal_dot = false;
    let mut use_grouping = false;
    let mut pending_commas = 0u32;

    for t in &tokens[first_d..=last_d] {
        match t {
            RawFmtToken::Dot => {
                if !has_decimal_dot {
                    has_decimal_dot = true;
                }
            }
            RawFmtToken::Comma => {
                if !has_decimal_dot {
                    pending_commas += 1;
                }
            }
            _ => {
                if let Some(slot) = token_to_digit_slot(t) {
                    if !has_decimal_dot {
                        if pending_commas > 0 && !int_slots.is_empty() {
                            use_grouping = true;
                        }
                        pending_commas = 0;
                        int_slots.push(slot);
                    } else {
                        frac_slots.push(slot);
                    }
                }
            }
        }
    }

    let mut trailing_comma_divisors = pending_commas;
    let mut suffix = Vec::new();
    let mut at_trailing_commas = true;
    for t in &tokens[last_d + 1..] {
        if at_trailing_commas && matches!(t, RawFmtToken::Comma) {
            trailing_comma_divisors += 1;
            continue;
        }
        at_trailing_commas = false;
        if matches!(t, RawFmtToken::Percent) {
            percent_count += 1;
        }
        if let Some(dp) = raw_to_decorative(t) {
            suffix.push(dp);
        }
    }

    SectionBody::Numeric(NumericPattern {
        prefix,
        int_slots,
        frac_slots,
        has_decimal_dot,
        use_grouping,
        trailing_comma_divisors,
        percent_count,
        suffix,
    })
}
