use super::*;

#[derive(Debug, Clone)]
pub(super) enum ReNode {
    Seq(Vec<ReNode>),
    Alt(Vec<ReNode>),
    Repeat {
        inner: Box<ReNode>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
    },
    Group {
        inner: Box<ReNode>,
        cap_idx: Option<usize>,
    },
    AnchorStart,
    AnchorEnd,
    WordBoundary(bool),
    Dot,
    Lit(char),
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
}

#[derive(Debug, Clone)]
pub(super) enum ClassItem {
    Single(char),
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

pub(super) const MAX_REGEX_PATTERN_CHARS: usize = 4_096;
pub(super) const MAX_REGEX_PARSE_DEPTH: usize = 64;
pub(super) const MAX_REGEX_QUANTIFIER_BOUND: usize = 4_096;
pub(super) const MAX_REGEX_SHARED_STEPS: usize = 100_000;

pub(super) struct ReParser {
    chars: Vec<char>,
    pos: usize,
    next_cap: usize,
}

impl ReParser {
    pub(super) fn new(pat: &str) -> Result<Self, CalcError> {
        if pat.len() > MAX_REGEX_PATTERN_CHARS * 4 || pat.chars().count() > MAX_REGEX_PATTERN_CHARS
        {
            return Err(CalcError::Value);
        }
        Ok(Self {
            chars: pat.chars().collect(),
            pos: 0,
            next_cap: 1,
        })
    }

    pub(super) fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    pub(super) fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    pub(super) fn parse_alt(&mut self, depth: usize) -> Result<ReNode, CalcError> {
        if depth > MAX_REGEX_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let mut branches = vec![self.parse_seq(depth + 1)?];
        while self.peek() == Some('|') {
            self.bump();
            branches.push(self.parse_seq(depth + 1)?);
        }
        if branches.len() == 1 {
            branches.pop().ok_or(CalcError::Value)
        } else {
            Ok(ReNode::Alt(branches))
        }
    }

    pub(super) fn parse_seq(&mut self, depth: usize) -> Result<ReNode, CalcError> {
        if depth > MAX_REGEX_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == ')' || c == '|' {
                break;
            }
            let atom = self.parse_atom(depth + 1)?;
            let quantified = self.parse_quantifier(atom)?;
            items.push(quantified);
        }
        Ok(ReNode::Seq(items))
    }

    pub(super) fn parse_atom(&mut self, depth: usize) -> Result<ReNode, CalcError> {
        if depth > MAX_REGEX_PARSE_DEPTH {
            return Err(CalcError::Value);
        }
        let c = self.bump().ok_or(CalcError::Value)?;
        match c {
            '^' => Ok(ReNode::AnchorStart),
            '$' => Ok(ReNode::AnchorEnd),
            '.' => Ok(ReNode::Dot),
            '(' => {
                let cap_idx = if self.peek() == Some('?') {
                    self.bump();
                    if self.bump() != Some(':') {
                        return Err(CalcError::Value);
                    }
                    None
                } else {
                    let idx = self.next_cap;
                    self.next_cap += 1;
                    Some(idx)
                };
                let inner = self.parse_alt(depth + 1)?;
                if self.bump() != Some(')') {
                    return Err(CalcError::Value);
                }
                Ok(ReNode::Group {
                    inner: Box::new(inner),
                    cap_idx,
                })
            }
            '[' => self.parse_class(),
            '\\' => {
                let esc = self.bump().ok_or(CalcError::Value)?;
                match esc {
                    'd' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Digit(true)],
                    }),
                    'D' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Digit(false)],
                    }),
                    'w' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Word(true)],
                    }),
                    'W' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Word(false)],
                    }),
                    's' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Space(true)],
                    }),
                    'S' => Ok(ReNode::Class {
                        negated: false,
                        items: vec![ClassItem::Space(false)],
                    }),
                    'b' => Ok(ReNode::WordBoundary(true)),
                    'B' => Ok(ReNode::WordBoundary(false)),
                    'n' => Ok(ReNode::Lit('\n')),
                    'r' => Ok(ReNode::Lit('\r')),
                    't' => Ok(ReNode::Lit('\t')),
                    other => Ok(ReNode::Lit(other)),
                }
            }
            '*' | '+' | '?' | ')' => Err(CalcError::Value),
            other => Ok(ReNode::Lit(other)),
        }
    }

    pub(super) fn parse_class(&mut self) -> Result<ReNode, CalcError> {
        let mut negated = false;
        if self.peek() == Some('^') {
            self.bump();
            negated = true;
        }
        let mut items = Vec::new();
        let mut first = true;
        while let Some(c) = self.bump() {
            if c == ']' && !first {
                return Ok(ReNode::Class { negated, items });
            }
            first = false;
            let item = if c == '\\' {
                let esc = self.bump().ok_or(CalcError::Value)?;
                match esc {
                    'd' => ClassItem::Digit(true),
                    'D' => ClassItem::Digit(false),
                    'w' => ClassItem::Word(true),
                    'W' => ClassItem::Word(false),
                    's' => ClassItem::Space(true),
                    'S' => ClassItem::Space(false),
                    'n' => ClassItem::Single('\n'),
                    'r' => ClassItem::Single('\r'),
                    't' => ClassItem::Single('\t'),
                    o => ClassItem::Single(o),
                }
            } else {
                ClassItem::Single(c)
            };
            if let ClassItem::Single(start_ch) = item {
                if self.peek() == Some('-') && self.chars.get(self.pos + 1) != Some(&']') {
                    self.bump();
                    let end_raw = self.bump().ok_or(CalcError::Value)?;
                    let end_ch = if end_raw == '\\' {
                        self.bump().ok_or(CalcError::Value)?
                    } else {
                        end_raw
                    };
                    items.push(ClassItem::Range(start_ch, end_ch));
                    continue;
                }
            }
            items.push(item);
        }
        Err(CalcError::Value)
    }

    pub(super) fn parse_quantifier(&mut self, atom: ReNode) -> Result<ReNode, CalcError> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.bump();
                (0, None)
            }
            Some('+') => {
                self.bump();
                (1, None)
            }
            Some('?') => {
                self.bump();
                (0, Some(1))
            }
            Some('{') => {
                let saved = self.pos;
                self.bump();
                match self.try_parse_braced_quant()? {
                    Some((mn, mx)) => (mn, mx),
                    None => {
                        self.pos = saved;
                        return Ok(atom);
                    }
                }
            }
            _ => return Ok(atom),
        };
        let greedy = if self.peek() == Some('?') {
            self.bump();
            false
        } else {
            true
        };
        Ok(ReNode::Repeat {
            inner: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    pub(super) fn try_parse_braced_quant(
        &mut self,
    ) -> Result<Option<(usize, Option<usize>)>, CalcError> {
        let mut s1 = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                s1.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if s1.is_empty() {
            return Ok(None);
        }
        let min: usize = s1.parse().map_err(|_| CalcError::Value)?;
        if min > MAX_REGEX_QUANTIFIER_BOUND {
            return Err(CalcError::Value);
        }
        let sep = match self.bump() {
            Some(ch) => ch,
            None => return Ok(None),
        };
        match sep {
            '}' => Ok(Some((min, Some(min)))),
            ',' => {
                if self.peek() == Some('}') {
                    self.bump();
                    return Ok(Some((min, None)));
                }
                let mut s2 = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        s2.push(c);
                        self.bump();
                    } else {
                        break;
                    }
                }
                if s2.is_empty() || self.bump() != Some('}') {
                    return Ok(None);
                }
                let max: usize = s2.parse().map_err(|_| CalcError::Value)?;
                if max < min || max > MAX_REGEX_QUANTIFIER_BOUND {
                    return Err(CalcError::Value);
                }
                Ok(Some((min, Some(max))))
            }
            _ => Ok(None),
        }
    }
}

pub(super) fn compile_regex(pat: &str) -> Result<(ReNode, usize), CalcError> {
    let mut p = ReParser::new(pat)?;
    let root = p.parse_alt(0)?;
    if p.pos != p.chars.len() {
        return Err(CalcError::Value);
    }
    Ok((root, p.next_cap - 1))
}

pub(super) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub(super) fn char_eq(a: char, b: char, ci: bool) -> bool {
    if !ci {
        a == b
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

pub(super) fn match_class_item(it: &ClassItem, ch: char, ci: bool) -> bool {
    match it {
        ClassItem::Single(c) => char_eq(*c, ch, ci),
        ClassItem::Range(lo, hi) => {
            if !ci {
                ch >= *lo && ch <= *hi
            } else {
                let cl = ch.to_lowercase().next().unwrap_or(ch);
                let ll = lo.to_lowercase().next().unwrap_or(*lo);
                let hl = hi.to_lowercase().next().unwrap_or(*hi);
                (cl >= ll && cl <= hl) || (ch >= *lo && ch <= *hi)
            }
        }
        ClassItem::Digit(pos) => ch.is_ascii_digit() == *pos,
        ClassItem::Word(pos) => is_word_char(ch) == *pos,
        ClassItem::Space(pos) => ch.is_whitespace() == *pos,
    }
}

pub(super) struct ReMatch {
    start: usize,
    end: usize,
    caps: Vec<Option<(usize, usize)>>,
}

pub(super) fn match_nodes(
    nodes: &[ReNode],
    text: &[char],
    pos: usize,
    ci: bool,
    caps: &mut Vec<Option<(usize, usize)>>,
    steps: &mut usize,
    depth: usize,
) -> Result<Option<usize>, CalcError> {
    *steps += 1;
    if *steps > MAX_REGEX_SHARED_STEPS || depth > 512 {
        return Err(CalcError::Value);
    }
    let first = match nodes.first() {
        None => return Ok(Some(pos)),
        Some(n) => n,
    };
    let rest = &nodes[1..];
    match first {
        ReNode::Seq(sub) => {
            let mut combined = Vec::with_capacity(sub.len() + rest.len());
            combined.extend_from_slice(sub);
            combined.extend_from_slice(rest);
            match_nodes(&combined, text, pos, ci, caps, steps, depth + 1)
        }
        ReNode::Alt(branches) => {
            let saved_caps = caps.clone();
            for br in branches {
                let mut combined = Vec::with_capacity(1 + rest.len());
                combined.push(br.clone());
                combined.extend_from_slice(rest);
                if let Some(end) = match_nodes(&combined, text, pos, ci, caps, steps, depth + 1)? {
                    return Ok(Some(end));
                }
                *caps = saved_caps.clone();
            }
            Ok(None)
        }
        ReNode::AnchorStart => {
            if pos == 0 {
                match_nodes(rest, text, pos, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::AnchorEnd => {
            if pos == text.len() {
                match_nodes(rest, text, pos, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::WordBoundary(want_boundary) => {
            let left_w = pos > 0 && is_word_char(text[pos - 1]);
            let right_w = pos < text.len() && is_word_char(text[pos]);
            let is_b = left_w != right_w;
            if is_b == *want_boundary {
                match_nodes(rest, text, pos, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Dot => {
            if pos < text.len() && text[pos] != '\n' {
                match_nodes(rest, text, pos + 1, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Lit(c) => {
            if pos < text.len() && char_eq(*c, text[pos], ci) {
                match_nodes(rest, text, pos + 1, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Class { negated, items } => {
            if pos >= text.len() {
                return Ok(None);
            }
            let ch = text[pos];
            let hit = items.iter().any(|it| match_class_item(it, ch, ci));
            if hit != *negated {
                match_nodes(rest, text, pos + 1, ci, caps, steps, depth + 1)
            } else {
                Ok(None)
            }
        }
        ReNode::Group { inner, cap_idx } => {
            let saved = caps.clone();
            if let Some(mid) = match_nodes(
                std::slice::from_ref(inner.as_ref()),
                text,
                pos,
                ci,
                caps,
                steps,
                depth + 1,
            )? {
                if let Some(idx) = cap_idx {
                    if *idx <= caps.len() {
                        caps[*idx - 1] = Some((pos, mid));
                    }
                }
                if let Some(end) = match_nodes(rest, text, mid, ci, caps, steps, depth + 1)? {
                    return Ok(Some(end));
                }
            }
            *caps = saved;
            Ok(None)
        }
        ReNode::Repeat {
            inner,
            min,
            max,
            greedy,
        } => {
            type RepeatState = (usize, Vec<Option<(usize, usize)>>);
            let mut states: Vec<RepeatState> = Vec::new();
            let mut cur_pos = pos;
            let mut cur_caps = caps.clone();
            states.push((cur_pos, cur_caps.clone()));
            let limit = max.unwrap_or(text.len() - pos + 1);
            for count in 0..limit {
                let mut tmp_caps = cur_caps.clone();
                match match_nodes(
                    std::slice::from_ref(inner.as_ref()),
                    text,
                    cur_pos,
                    ci,
                    &mut tmp_caps,
                    steps,
                    depth + 1,
                )? {
                    Some(next_pos) => {
                        if next_pos == cur_pos && count >= *min {
                            break;
                        }
                        cur_pos = next_pos;
                        cur_caps = tmp_caps;
                        states.push((cur_pos, cur_caps.clone()));
                    }
                    None => break,
                }
            }
            if states.len() <= *min {
                return Ok(None);
            }
            let valid = &states[*min..];
            if *greedy {
                for (p_try, c_try) in valid.iter().rev() {
                    let mut c_work = c_try.clone();
                    if let Some(end) =
                        match_nodes(rest, text, *p_try, ci, &mut c_work, steps, depth + 1)?
                    {
                        *caps = c_work;
                        return Ok(Some(end));
                    }
                }
            } else {
                for (p_try, c_try) in valid.iter() {
                    let mut c_work = c_try.clone();
                    if let Some(end) =
                        match_nodes(rest, text, *p_try, ci, &mut c_work, steps, depth + 1)?
                    {
                        *caps = c_work;
                        return Ok(Some(end));
                    }
                }
            }
            Ok(None)
        }
    }
}

pub(super) fn find_all_matches(
    root: &ReNode,
    num_caps: usize,
    text: &[char],
    ci: bool,
    max_matches: usize,
) -> Result<Vec<ReMatch>, CalcError> {
    let mut out = Vec::new();
    let mut idx = 0usize;
    let mut shared_steps = 0usize;
    let slice = std::slice::from_ref(root);
    while idx <= text.len() && out.len() < max_matches {
        let mut caps = vec![None; num_caps];
        if let Some(end) = match_nodes(slice, text, idx, ci, &mut caps, &mut shared_steps, 0)? {
            out.push(ReMatch {
                start: idx,
                end,
                caps,
            });
            if end == idx {
                idx += 1;
            } else {
                idx = end;
            }
        } else {
            idx += 1;
        }
    }
    Ok(out)
}

pub fn fn_regextest(text: &str, pattern: &str, case_opt: i32) -> Result<bool, CalcError> {
    if !matches!(case_opt, 0 | 1) {
        return Err(CalcError::Value);
    }
    let (root, num_caps) = compile_regex(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let hits = find_all_matches(&root, num_caps, &chars, case_opt == 1, 1)?;
    Ok(!hits.is_empty())
}

pub fn fn_regexextract(
    text: &str,
    pattern: &str,
    return_mode: i32,
    case_opt: i32,
) -> Result<ArrayGrid, CalcError> {
    if !matches!(return_mode, 0..=2) || !matches!(case_opt, 0 | 1) {
        return Err(CalcError::Value);
    }
    let (root, num_caps) = compile_regex(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let max_m = if return_mode == 1 { usize::MAX } else { 1 };
    let hits = find_all_matches(&root, num_caps, &chars, case_opt == 1, max_m)?;
    if hits.is_empty() {
        return Err(CalcError::NotAvailable);
    }
    match return_mode {
        0 => {
            let s: String = chars[hits[0].start..hits[0].end].iter().collect();
            ArrayGrid::new(1, 1, vec![CellValue::Text(s)])
        }
        1 => {
            if hits.len() > xlsx6_grid::EXCEL_MAX_COLS as usize {
                return Err(CalcError::Value);
            }
            let vals: Vec<CellValue> = hits
                .iter()
                .map(|m| CellValue::Text(chars[m.start..m.end].iter().collect()))
                .collect();
            let c = u16::try_from(vals.len()).map_err(|_| CalcError::Value)?;
            ArrayGrid::new(1, c, vals)
        }
        _ => {
            if num_caps == 0 {
                let s: String = chars[hits[0].start..hits[0].end].iter().collect();
                return ArrayGrid::new(1, 1, vec![CellValue::Text(s)]);
            }
            if num_caps > xlsx6_grid::EXCEL_MAX_COLS as usize {
                return Err(CalcError::Value);
            }
            let vals: Vec<CellValue> = hits[0]
                .caps
                .iter()
                .map(|cap| match cap {
                    Some((a, b)) => CellValue::Text(chars[*a..*b].iter().collect()),
                    None => CellValue::Error(CalcError::NotAvailable),
                })
                .collect();
            let c = u16::try_from(num_caps).map_err(|_| CalcError::Value)?;
            ArrayGrid::new(1, c, vals)
        }
    }
}

pub fn fn_regexreplace(
    text: &str,
    pattern: &str,
    replacement: &str,
    occurrence: i32,
    case_opt: i32,
) -> Result<String, CalcError> {
    if occurrence < 0 || !matches!(case_opt, 0 | 1) {
        return Err(CalcError::Value);
    }
    let (root, num_caps) = compile_regex(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let hits = find_all_matches(&root, num_caps, &chars, case_opt == 1, usize::MAX)?;
    if hits.is_empty() {
        return Ok(text.to_owned());
    }
    let mut out = String::with_capacity(text.len().min(32_767));
    let mut char_budget = 0usize;
    let push_checked = |out: &mut String, budget: &mut usize, ch: char| -> Result<(), CalcError> {
        *budget += 1;
        if *budget > crate::array_val::MAX_CELL_TEXT_CHARS {
            return Err(CalcError::Value);
        }
        out.push(ch);
        Ok(())
    };
    let mut cursor = 0usize;
    for (idx, m) in hits.iter().enumerate() {
        let one_based = (idx + 1) as i32;
        if occurrence == 0 || occurrence == one_based {
            for &ch in &chars[cursor..m.start] {
                push_checked(&mut out, &mut char_budget, ch)?;
            }
            expand_replacement_bounded(&mut out, &mut char_budget, replacement, &chars, m)?;
            cursor = m.end;
        }
    }
    for &ch in &chars[cursor..] {
        push_checked(&mut out, &mut char_budget, ch)?;
    }
    Ok(out)
}

pub(super) fn expand_replacement_bounded(
    out: &mut String,
    char_budget: &mut usize,
    rep: &str,
    chars: &[char],
    m: &ReMatch,
) -> Result<(), CalcError> {
    let rchars: Vec<char> = rep.chars().collect();
    let mut i = 0usize;
    let mut push_ch = |ch: char| -> Result<(), CalcError> {
        *char_budget += 1;
        if *char_budget > crate::array_val::MAX_CELL_TEXT_CHARS {
            return Err(CalcError::Value);
        }
        out.push(ch);
        Ok(())
    };
    while i < rchars.len() {
        if (rchars[i] == '$' || rchars[i] == '\\') && i + 1 < rchars.len() {
            let nxt = rchars[i + 1];
            if nxt == '$' || nxt == '\\' {
                push_ch(nxt)?;
                i += 2;
                continue;
            }
            if nxt == '0' || nxt == '&' {
                for &c in &chars[m.start..m.end] {
                    push_ch(c)?;
                }
                i += 2;
                continue;
            }
            if nxt.is_ascii_digit() {
                let g = (nxt as usize) - ('0' as usize);
                if g >= 1 && g <= m.caps.len() {
                    if let Some((a, b)) = m.caps[g - 1] {
                        for &c in &chars[a..b] {
                            push_ch(c)?;
                        }
                    }
                }
                i += 2;
                continue;
            }
        }
        push_ch(rchars[i])?;
        i += 1;
    }
    Ok(())
}
