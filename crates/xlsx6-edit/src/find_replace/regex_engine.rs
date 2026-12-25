#[derive(Debug, Clone)]
enum CharAtom {
    Any,
    Literal(char),
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
}

#[derive(Debug, Clone)]
struct QuantifiedToken {
    atom: CharAtom,
    min_rep: usize,
    max_rep: Option<usize>,
    greedy: bool,
}

#[derive(Debug, Clone)]
enum RegexPiece {
    StartAnchor,
    EndAnchor,
    WordBoundary,
    Token(QuantifiedToken),
    Group {
        index: usize,
        branches: Vec<Vec<RegexPiece>>,
    },
}

/// Compiled zero-dependency regular expression pattern used by regex Find & Replace.
#[derive(Debug, Clone)]
pub struct CompiledPattern {
    branches: Vec<Vec<RegexPiece>>,
    case_sensitive: bool,
    group_count: usize,
}

/// Byte span and capture-group spans produced by matching a `CompiledPattern`.
#[derive(Debug, Clone)]
pub struct RegexMatchSpan {
    pub start: usize,
    pub end: usize,
    pub captures: Vec<Option<(usize, usize)>>,
}

fn fold_char(ch: char, case_sensitive: bool) -> char {
    if case_sensitive {
        ch
    } else {
        ch.to_lowercase().next().unwrap_or(ch)
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

impl CharAtom {
    fn matches(&self, ch: char, case_sensitive: bool) -> bool {
        let fch = fold_char(ch, case_sensitive);
        match self {
            CharAtom::Any => ch != '\n' && ch != '\r',
            CharAtom::Literal(lit) => fch == fold_char(*lit, case_sensitive),
            CharAtom::Digit => ch.is_ascii_digit(),
            CharAtom::NotDigit => !ch.is_ascii_digit(),
            CharAtom::Word => is_word_char(ch),
            CharAtom::NotWord => !is_word_char(ch),
            CharAtom::Space => ch.is_whitespace(),
            CharAtom::NotSpace => !ch.is_whitespace(),
            CharAtom::Class { negated, ranges } => {
                let mut hit = false;
                for &(lo, hi) in ranges {
                    let flo = fold_char(lo, case_sensitive);
                    let fhi = fold_char(hi, case_sensitive);
                    let a = flo.min(fhi);
                    let b = flo.max(fhi);
                    if fch >= a && fch <= b {
                        hit = true;
                        break;
                    }
                }
                if *negated {
                    !hit
                } else {
                    hit
                }
            }
        }
    }
}

fn parse_char_class(chars: &[char], start_idx: usize) -> Result<(CharAtom, usize), String> {
    let mut i = start_idx;
    let negated = if i < chars.len() && (chars[i] == '^' || chars[i] == '!') {
        i += 1;
        true
    } else {
        false
    };
    let mut ranges = Vec::new();
    let mut first = true;
    while i < chars.len() {
        let c = chars[i];
        if c == ']' && !first {
            return Ok((CharAtom::Class { negated, ranges }, i + 1));
        }
        first = false;
        let lo = if c == '\\' {
            i += 1;
            if i >= chars.len() {
                return Err("unterminated escape inside character class".to_owned());
            }
            match chars[i] {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            }
        } else {
            c
        };
        i += 1;
        if i + 1 < chars.len() && chars[i] == '-' && chars[i + 1] != ']' {
            i += 1;
            let hi = if chars[i] == '\\' {
                i += 1;
                if i >= chars.len() {
                    return Err("unterminated range escape in character class".to_owned());
                }
                chars[i]
            } else {
                chars[i]
            };
            i += 1;
            ranges.push((lo, hi));
        } else {
            ranges.push((lo, lo));
        }
    }
    Err("unclosed character class '['".to_owned())
}

fn parse_brace_quantifier(
    chars: &[char],
    start_idx: usize,
) -> Option<(usize, Option<usize>, usize)> {
    let mut i = start_idx;
    let mut min_str = String::new();
    while i < chars.len() && chars[i].is_ascii_digit() {
        min_str.push(chars[i]);
        i += 1;
    }
    if min_str.is_empty() {
        return None;
    }
    let min_v: usize = min_str.parse().ok()?;
    if i < chars.len() && chars[i] == '}' {
        return Some((min_v, Some(min_v), i + 1));
    }
    if i < chars.len() && chars[i] == ',' {
        i += 1;
        if i < chars.len() && chars[i] == '}' {
            return Some((min_v, None, i + 1));
        }
        let mut max_str = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            max_str.push(chars[i]);
            i += 1;
        }
        if !max_str.is_empty() && i < chars.len() && chars[i] == '}' {
            let max_v: usize = max_str.parse().ok()?;
            if max_v >= min_v {
                return Some((min_v, Some(max_v), i + 1));
            }
        }
    }
    None
}

fn parse_regex_branches(
    chars: &[char],
    mut i: usize,
    stop_on_paren: bool,
    next_group: &mut usize,
) -> Result<(Vec<Vec<RegexPiece>>, usize), String> {
    let mut branches: Vec<Vec<RegexPiece>> = Vec::new();
    let mut current: Vec<RegexPiece> = Vec::new();

    while i < chars.len() {
        let ch = chars[i];
        if stop_on_paren && ch == ')' {
            branches.push(current);
            return Ok((branches, i + 1));
        }
        if ch == '|' {
            branches.push(current);
            current = Vec::new();
            i += 1;
            continue;
        }
        if ch == '^' {
            current.push(RegexPiece::StartAnchor);
            i += 1;
            continue;
        }
        if ch == '$' {
            current.push(RegexPiece::EndAnchor);
            i += 1;
            continue;
        }
        if ch == '(' {
            *next_group += 1;
            let gid = *next_group;
            let (sub_branches, next_i) = parse_regex_branches(chars, i + 1, true, next_group)?;
            current.push(RegexPiece::Group {
                index: gid,
                branches: sub_branches,
            });
            i = next_i;
            continue;
        }

        let atom = if ch == '.' {
            i += 1;
            CharAtom::Any
        } else if ch == '[' {
            let (cls, next_i) = parse_char_class(chars, i + 1)?;
            i = next_i;
            cls
        } else if ch == '\\' {
            i += 1;
            if i >= chars.len() {
                return Err("trailing backslash in regex pattern".to_owned());
            }
            let esc = chars[i];
            i += 1;
            if esc == 'b' {
                current.push(RegexPiece::WordBoundary);
                continue;
            }
            match esc {
                'd' => CharAtom::Digit,
                'D' => CharAtom::NotDigit,
                'w' => CharAtom::Word,
                'W' => CharAtom::NotWord,
                's' => CharAtom::Space,
                'S' => CharAtom::NotSpace,
                'n' => CharAtom::Literal('\n'),
                'r' => CharAtom::Literal('\r'),
                't' => CharAtom::Literal('\t'),
                lit => CharAtom::Literal(lit),
            }
        } else {
            i += 1;
            CharAtom::Literal(ch)
        };

        let mut min_rep = 1usize;
        let mut max_rep = Some(1usize);
        let mut greedy = true;

        if i < chars.len() {
            match chars[i] {
                '*' => {
                    min_rep = 0;
                    max_rep = None;
                    i += 1;
                }
                '+' => {
                    min_rep = 1;
                    max_rep = None;
                    i += 1;
                }
                '?' => {
                    min_rep = 0;
                    max_rep = Some(1);
                    i += 1;
                }
                '{' => {
                    if let Some((mn, mx, next_i)) = parse_brace_quantifier(chars, i + 1) {
                        min_rep = mn;
                        max_rep = mx;
                        i = next_i;
                    }
                }
                _ => {}
            }
            if i < chars.len() && chars[i] == '?' && (min_rep != 1 || max_rep != Some(1)) {
                greedy = false;
                i += 1;
            }
        }

        current.push(RegexPiece::Token(QuantifiedToken {
            atom,
            min_rep,
            max_rep,
            greedy,
        }));
    }

    if stop_on_paren {
        return Err("unclosed '(' in regex pattern".to_owned());
    }
    branches.push(current);
    Ok((branches, i))
}

impl CompiledPattern {
    /// Compiles a regex pattern string into a `CompiledPattern` with the requested case sensitivity.
    pub fn compile(pattern: &str, case_sensitive: bool) -> Result<Self, crate::EngineError> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut group_count = 0usize;
        let (branches, _) = parse_regex_branches(&chars, 0, false, &mut group_count)
            .map_err(crate::EngineError::InvalidPattern)?;
        Ok(Self {
            branches,
            case_sensitive,
            group_count,
        })
    }

    /// Returns the first match span of this pattern within `hay`, if any.
    pub fn find_first(&self, hay: &str) -> Option<RegexMatchSpan> {
        let chars: Vec<(usize, char)> = hay.char_indices().collect();
        let total_chars = chars.len();
        let byte_at = |cidx: usize| -> usize {
            if cidx >= total_chars {
                hay.len()
            } else {
                chars[cidx].0
            }
        };

        for start_c in 0..=total_chars {
            let mut caps = vec![None; self.group_count + 1];
            if let Some(end_c) = self.match_branches_at(&self.branches, &chars, start_c, &mut caps)
            {
                let b_start = byte_at(start_c);
                let b_end = byte_at(end_c);
                caps[0] = Some((b_start, b_end));
                return Some(RegexMatchSpan {
                    start: b_start,
                    end: b_end,
                    captures: caps,
                });
            }
        }
        None
    }

    /// Returns all non-overlapping match spans of this pattern within `hay` from left to right.
    pub fn find_all_non_overlapping(&self, hay: &str) -> Vec<RegexMatchSpan> {
        let chars: Vec<(usize, char)> = hay.char_indices().collect();
        let total_chars = chars.len();
        let byte_at = |cidx: usize| -> usize {
            if cidx >= total_chars {
                hay.len()
            } else {
                chars[cidx].0
            }
        };

        let mut results = Vec::new();
        let mut cidx = 0usize;
        while cidx <= total_chars {
            let mut caps = vec![None; self.group_count + 1];
            if let Some(end_c) = self.match_branches_at(&self.branches, &chars, cidx, &mut caps) {
                let b_start = byte_at(cidx);
                let b_end = byte_at(end_c);
                caps[0] = Some((b_start, b_end));
                results.push(RegexMatchSpan {
                    start: b_start,
                    end: b_end,
                    captures: caps,
                });
                if end_c == cidx {
                    cidx += 1;
                } else {
                    cidx = end_c;
                }
            } else {
                cidx += 1;
            }
        }
        results
    }

    fn match_branches_at(
        &self,
        branches: &[Vec<RegexPiece>],
        chars: &[(usize, char)],
        pos: usize,
        caps: &mut Vec<Option<(usize, usize)>>,
    ) -> Option<usize> {
        for branch in branches {
            let saved = caps.clone();
            if let Some(end_pos) = self.match_seq(branch, 0, chars, pos, caps) {
                return Some(end_pos);
            }
            *caps = saved;
        }
        None
    }

    fn match_seq(
        &self,
        seq: &[RegexPiece],
        piece_idx: usize,
        chars: &[(usize, char)],
        pos: usize,
        caps: &mut Vec<Option<(usize, usize)>>,
    ) -> Option<usize> {
        if piece_idx >= seq.len() {
            return Some(pos);
        }
        match &seq[piece_idx] {
            RegexPiece::StartAnchor => {
                if pos == 0 {
                    self.match_seq(seq, piece_idx + 1, chars, pos, caps)
                } else {
                    None
                }
            }
            RegexPiece::EndAnchor => {
                if pos == chars.len() {
                    self.match_seq(seq, piece_idx + 1, chars, pos, caps)
                } else {
                    None
                }
            }
            RegexPiece::WordBoundary => {
                let prev_w = if pos > 0 {
                    is_word_char(chars[pos - 1].1)
                } else {
                    false
                };
                let next_w = if pos < chars.len() {
                    is_word_char(chars[pos].1)
                } else {
                    false
                };
                if prev_w != next_w {
                    self.match_seq(seq, piece_idx + 1, chars, pos, caps)
                } else {
                    None
                }
            }
            RegexPiece::Group { index, branches } => {
                let start_byte = if pos < chars.len() {
                    chars[pos].0
                } else {
                    chars.last().map(|&(b, c)| b + c.len_utf8()).unwrap_or(0)
                };
                for br in branches {
                    let saved = caps.clone();
                    if let Some(group_end) = self.match_seq(br, 0, chars, pos, caps) {
                        let end_byte = if group_end < chars.len() {
                            chars[group_end].0
                        } else {
                            chars.last().map(|&(b, c)| b + c.len_utf8()).unwrap_or(0)
                        };
                        if *index < caps.len() {
                            caps[*index] = Some((start_byte, end_byte));
                        }
                        if let Some(final_end) =
                            self.match_seq(seq, piece_idx + 1, chars, group_end, caps)
                        {
                            return Some(final_end);
                        }
                    }
                    *caps = saved;
                }
                None
            }
            RegexPiece::Token(qt) => {
                let max_possible = qt
                    .max_rep
                    .unwrap_or_else(|| chars.len().saturating_sub(pos));
                let mut count = 0usize;
                while count < max_possible && pos + count < chars.len() {
                    if qt.atom.matches(chars[pos + count].1, self.case_sensitive) {
                        count += 1;
                    } else {
                        break;
                    }
                }
                if count < qt.min_rep {
                    return None;
                }
                if qt.greedy {
                    let mut k = count;
                    loop {
                        let saved = caps.clone();
                        if let Some(end_p) =
                            self.match_seq(seq, piece_idx + 1, chars, pos + k, caps)
                        {
                            return Some(end_p);
                        }
                        *caps = saved;
                        if k == qt.min_rep {
                            break;
                        }
                        k -= 1;
                    }
                    None
                } else {
                    for k in qt.min_rep..=count {
                        let saved = caps.clone();
                        if let Some(end_p) =
                            self.match_seq(seq, piece_idx + 1, chars, pos + k, caps)
                        {
                            return Some(end_p);
                        }
                        *caps = saved;
                    }
                    None
                }
            }
        }
    }
}

pub(super) fn expand_regex_replacement(source: &str, m: &RegexMatchSpan, template: &str) -> String {
    let mut out = String::with_capacity(template.len() + (m.end - m.start));
    let chars: Vec<char> = template.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            let nxt = chars[i + 1];
            if nxt == '$' {
                out.push('$');
                i += 2;
                continue;
            }
            if nxt == '&' {
                out.push_str(&source[m.start..m.end]);
                i += 2;
                continue;
            }
            if nxt.is_ascii_digit() {
                let gid = (nxt as u8 - b'0') as usize;
                if let Some(Some((s, e))) = m.captures.get(gid) {
                    out.push_str(&source[*s..*e]);
                }
                i += 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Computes the Damerau-Levenshtein edit distance (including adjacent transpositions) between `a` and `b`.
pub fn damerau_levenshtein_distance(a: &str, b: &str, case_sensitive: bool) -> usize {
    let ac: Vec<char> = a.chars().map(|c| fold_char(c, case_sensitive)).collect();
    let bc: Vec<char> = b.chars().map(|c| fold_char(c, case_sensitive)).collect();
    let m = ac.len();
    let n = bc.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let width = n + 1;
    let mut dp = vec![0usize; (m + 1) * width];
    for i in 0..=m {
        dp[i * width] = i;
    }
    for (j, slot) in dp.iter_mut().enumerate().take(n + 1) {
        *slot = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = if ac[i - 1] == bc[j - 1] { 0 } else { 1 };
            let del = dp[(i - 1) * width + j] + 1;
            let ins = dp[i * width + (j - 1)] + 1;
            let sub = dp[(i - 1) * width + (j - 1)] + cost;
            let mut best = del.min(ins).min(sub);
            if i > 1 && j > 1 && ac[i - 1] == bc[j - 2] && ac[i - 2] == bc[j - 1] {
                let trans = dp[(i - 2) * width + (j - 2)] + 1;
                if trans < best {
                    best = trans;
                }
            }
            dp[i * width + j] = best;
        }
    }
    dp[m * width + n]
}

pub(super) fn find_substring_folded(
    hay: &str,
    needle: &str,
    case_sensitive: bool,
) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return Some((0, 0));
    }
    if case_sensitive {
        return hay.find(needle).map(|idx| (idx, idx + needle.len()));
    }
    let needle_chars: Vec<char> = needle.chars().map(|c| fold_char(c, false)).collect();
    let hay_chars: Vec<(usize, char)> = hay
        .char_indices()
        .map(|(b, c)| (b, fold_char(c, false)))
        .collect();
    if needle_chars.len() > hay_chars.len() {
        return None;
    }
    for start in 0..=(hay_chars.len() - needle_chars.len()) {
        let mut ok = true;
        for k in 0..needle_chars.len() {
            if hay_chars[start + k].1 != needle_chars[k] {
                ok = false;
                break;
            }
        }
        if ok {
            let b_start = hay_chars[start].0;
            let end_idx = start + needle_chars.len();
            let b_end = if end_idx < hay_chars.len() {
                hay_chars[end_idx].0
            } else {
                hay.len()
            };
            return Some((b_start, b_end));
        }
    }
    None
}

pub(super) fn replace_all_substring_folded(
    hay: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> (String, usize) {
    if needle.is_empty() {
        return (hay.to_owned(), 0);
    }
    if case_sensitive {
        let cnt = hay.matches(needle).count();
        if cnt == 0 {
            return (hay.to_owned(), 0);
        }
        return (hay.replace(needle, replacement), cnt);
    }
    let mut out = String::with_capacity(hay.len());
    let mut rest = hay;
    let mut count = 0usize;
    while let Some((s, e)) = find_substring_folded(rest, needle, false) {
        out.push_str(&rest[..s]);
        out.push_str(replacement);
        count += 1;
        rest = &rest[e..];
    }
    out.push_str(rest);
    (out, count)
}

pub(super) fn wildcard_case_sensitive_match(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let mut dp = vec![vec![false; p.len() + 1]; t.len() + 1];
    dp[0][0] = true;

    let mut pi = 0usize;
    while pi < p.len() {
        if p[pi] == '*' {
            dp[0][pi + 1] = dp[0][pi];
        }
        pi += 1;
    }

    for ti in 0..t.len() {
        let mut pj = 0usize;
        while pj < p.len() {
            let pc = p[pj];
            if pc == '~' && pj + 1 < p.len() {
                let lit = p[pj + 1];
                if dp[ti][pj] && t[ti] == lit {
                    dp[ti + 1][pj + 2] = true;
                }
                pj += 2;
                continue;
            }
            if pc == '*' {
                dp[ti + 1][pj + 1] = dp[ti + 1][pj] || dp[ti][pj + 1];
            } else if pc == '?' || pc == t[ti] {
                dp[ti + 1][pj + 1] = dp[ti][pj];
            }
            pj += 1;
        }
    }
    dp[t.len()][p.len()]
}
