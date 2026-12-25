#![allow(clippy::needless_range_loop, clippy::type_complexity)]
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use xlsx6_formula::{
    evaluate_cell_with_mode, parse_formula, stringify_formula_a1, EvalOutput, Expr,
    FormulaEvalMode, QueryPlanContext, SheetQual, WorkbookView,
};
use xlsx6_grid::{
    parse_formatted_input, ymd_to_serial_with_system, CalcError, CellAddr, CellRect, CellValue,
    ParsedInputKind, SheetId, StoredCell,
};

use crate::{EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellProtectionFlags {
    pub locked: bool,
    pub formula_hidden: bool,
}

impl Default for CellProtectionFlags {
    fn default() -> Self {
        Self {
            locked: true,
            formula_hidden: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedEditRange {
    pub title: String,
    pub rect: CellRect,
    pub password_hash_xor16: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetProtectionSpec {
    pub enabled: bool,
    pub legacy_password_hash: Option<u16>,
    pub agile_sha256_salt: Option<Vec<u8>>,
    pub agile_sha256_spin_count: u32,
    pub agile_sha256_digest: Option<[u8; 32]>,
    pub select_locked_cells: bool,
    pub select_unlocked_cells: bool,
    pub format_cells: bool,
    pub format_columns: bool,
    pub format_rows: bool,
    pub insert_columns: bool,
    pub insert_rows: bool,
    pub insert_hyperlinks: bool,
    pub delete_columns: bool,
    pub delete_rows: bool,
    pub sort: bool,
    pub auto_filter: bool,
    pub pivot_tables: bool,
    pub objects: bool,
    pub scenarios: bool,
    pub allow_edit_ranges: Vec<ProtectedEditRange>,
}

impl Default for SheetProtectionSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            legacy_password_hash: None,
            agile_sha256_salt: None,
            agile_sha256_spin_count: 100_000,
            agile_sha256_digest: None,
            select_locked_cells: true,
            select_unlocked_cells: true,
            format_cells: false,
            format_columns: false,
            format_rows: false,
            insert_columns: false,
            insert_rows: false,
            insert_hyperlinks: false,
            delete_columns: false,
            delete_rows: false,
            sort: false,
            auto_filter: false,
            pivot_tables: false,
            objects: true,
            scenarios: true,
            allow_edit_ranges: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkbookProtectionSpec {
    pub lock_structure: bool,
    pub lock_windows: bool,
    pub legacy_password_hash: Option<u16>,
}

pub fn ecma376_legacy_password_hash(password: &str) -> u16 {
    let utf16: Vec<u16> = password.encode_utf16().collect();
    if utf16.is_empty() {
        return 0;
    }
    let mut hash: u16 = 0;
    for &ch in utf16.iter().rev() {
        let low14 = (hash >> 14) & 0x0001;
        let shifted = (hash << 1) & 0x7FFF;
        hash = (shifted | low14) ^ ch;
    }
    let low14 = (hash >> 14) & 0x0001;
    let shifted = (hash << 1) & 0x7FFF;
    hash = (shifted | low14) ^ (utf16.len() as u16) ^ 0xCE4B;
    hash
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            let j = i * 4;
            w[i] = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (idx, word) in h.iter().enumerate() {
        let bytes = word.to_be_bytes();
        out[idx * 4..idx * 4 + 4].copy_from_slice(&bytes);
    }
    out
}

pub fn ecma376_agile_sha256_password_digest(
    password: &str,
    salt: &[u8],
    spin_count: u32,
) -> [u8; 32] {
    let mut initial = Vec::with_capacity(salt.len() + password.len() * 2);
    initial.extend_from_slice(salt);
    for u in password.encode_utf16() {
        initial.extend_from_slice(&u.to_le_bytes());
    }
    let mut cur = sha256_digest(&initial);
    let mut buf = [0u8; 36];
    for iter in 0..spin_count {
        buf[0..32].copy_from_slice(&cur);
        buf[32..36].copy_from_slice(&iter.to_le_bytes());
        cur = sha256_digest(&buf);
    }
    cur
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AuditCellRef {
    pub sheet: SheetId,
    pub sheet_name: String,
    pub addr: CellAddr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormulaStepEvalNode {
    pub expr_a1: String,
    pub evaluated: CellValue,
    pub children: Vec<FormulaStepEvalNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkbookAuditIssueKind {
    ErrorCell(CalcError),
    CircularReference,
    NumberStoredAsText,
    InconsistentColumnFormula,
    EmptyOrInvalidDefinedName(String),
    VolatileFormulaHotspot,
    UnreferencedFormulaOutput,
    SpillBlocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkbookAuditIssue {
    pub sheet: Option<SheetId>,
    pub addr: Option<CellAddr>,
    pub kind: WorkbookAuditIssueKind,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkbookHealthReport {
    pub total_sheets: usize,
    pub total_populated_cells: usize,
    pub total_formula_cells: usize,
    pub total_error_cells: usize,
    pub circular_cycles: Vec<Vec<AuditCellRef>>,
    pub issues: Vec<WorkbookAuditIssue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextCaseTransform {
    Upper,
    Lower,
    ProperTitle,
    Sentence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnParseFormat {
    General,
    Text,
    DateYmd,
    DateMdy,
    DateDmy,
    SkipColumn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextSplitMode {
    Delimited {
        delimiters: Vec<char>,
        treat_consecutive_as_one: bool,
        text_qualifier: Option<char>,
    },
    FixedWidth {
        break_char_positions: Vec<usize>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextToColumnsSpec {
    pub mode: TextSplitMode,
    pub column_formats: Vec<ColumnParseFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeduplicateReport {
    pub rows_inspected: u32,
    pub duplicate_rows_removed: u32,
    pub unique_rows_remaining: u32,
}

#[derive(Debug, Clone)]
enum FlashPiece {
    Literal(String),
    WholeInput {
        case: Option<TextCaseTransform>,
    },
    WordToken {
        index_from_start: Option<usize>,
        index_from_end: Option<usize>,
        case: Option<TextCaseTransform>,
    },
    SplitSegment {
        delimiter: char,
        part_index: usize,
        case: Option<TextCaseTransform>,
    },
    CharSlice {
        start: usize,
        len: Option<usize>,
        case: Option<TextCaseTransform>,
    },
    DigitsRun {
        run_index: usize,
    },
    AlphaInitials {
        uppercase: bool,
        with_dots: bool,
    },
}

#[derive(Debug, Clone)]
struct FlashProgram {
    pieces: Vec<FlashPiece>,
}

fn apply_case_transform(s: &str, mode: TextCaseTransform) -> String {
    match mode {
        TextCaseTransform::Upper => s.to_uppercase(),
        TextCaseTransform::Lower => s.to_lowercase(),
        TextCaseTransform::ProperTitle => {
            let mut out = String::with_capacity(s.len());
            let mut cap_next = true;
            for ch in s.chars() {
                if ch.is_alphanumeric() {
                    if cap_next {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        cap_next = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    cap_next = true;
                }
            }
            out
        }
        TextCaseTransform::Sentence => {
            let mut out = String::with_capacity(s.len());
            let mut cap_next = true;
            for ch in s.chars() {
                if cap_next && ch.is_alphabetic() {
                    for uc in ch.to_uppercase() {
                        out.push(uc);
                    }
                    cap_next = false;
                } else {
                    for lc in ch.to_lowercase() {
                        out.push(lc);
                    }
                    if ch == '.' || ch == '!' || ch == '?' {
                        cap_next = true;
                    }
                }
            }
            out
        }
    }
}

fn extract_word_tokens(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .collect()
}

fn extract_digit_runs(s: &str) -> Vec<String> {
    let mut runs = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            runs.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        runs.push(cur);
    }
    runs
}

impl FlashPiece {
    fn eval(&self, input: &str) -> Option<String> {
        let map_c = |raw: String, c_opt: Option<TextCaseTransform>| -> String {
            match c_opt {
                Some(cm) => apply_case_transform(&raw, cm),
                None => raw,
            }
        };
        match self {
            FlashPiece::Literal(lit) => Some(lit.clone()),
            FlashPiece::WholeInput { case } => Some(map_c(input.trim().to_owned(), *case)),
            FlashPiece::WordToken {
                index_from_start,
                index_from_end,
                case,
            } => {
                let words = extract_word_tokens(input);
                let tok = if let Some(i) = index_from_start {
                    words.get(*i).copied()?
                } else if let Some(ri) = index_from_end {
                    if *ri >= words.len() {
                        return None;
                    }
                    words[words.len() - 1 - *ri]
                } else {
                    return None;
                };
                Some(map_c(tok.to_owned(), *case))
            }
            FlashPiece::SplitSegment {
                delimiter,
                part_index,
                case,
            } => {
                let parts: Vec<&str> = input.split(*delimiter).collect();
                let seg = parts.get(*part_index)?.trim();
                Some(map_c(seg.to_owned(), *case))
            }
            FlashPiece::CharSlice { start, len, case } => {
                let chars: Vec<char> = input.chars().collect();
                if *start > chars.len() {
                    return None;
                }
                let end = match len {
                    Some(l) => (*start + *l).min(chars.len()),
                    None => chars.len(),
                };
                let sub: String = chars[*start..end].iter().collect();
                Some(map_c(sub, *case))
            }
            FlashPiece::DigitsRun { run_index } => {
                let runs = extract_digit_runs(input);
                runs.get(*run_index).cloned()
            }
            FlashPiece::AlphaInitials {
                uppercase,
                with_dots,
            } => {
                let words = extract_word_tokens(input);
                if words.is_empty() {
                    return None;
                }
                let mut out = String::new();
                for w in words {
                    if let Some(first_ch) = w.chars().next() {
                        if *uppercase {
                            for uc in first_ch.to_uppercase() {
                                out.push(uc);
                            }
                        } else {
                            for lc in first_ch.to_lowercase() {
                                out.push(lc);
                            }
                        }
                        if *with_dots {
                            out.push('.');
                        }
                    }
                }
                Some(out)
            }
        }
    }
}

impl FlashProgram {
    fn eval(&self, input: &str) -> Option<String> {
        let mut out = String::new();
        for p in &self.pieces {
            out.push_str(&p.eval(input)?);
        }
        Some(out)
    }
}

fn candidate_atomic_pieces_for_span(input: &str, target_span: &str) -> Vec<FlashPiece> {
    let mut cands = Vec::new();
    if target_span.is_empty() {
        return cands;
    }

    let cases = [
        None,
        Some(TextCaseTransform::Upper),
        Some(TextCaseTransform::Lower),
        Some(TextCaseTransform::ProperTitle),
    ];

    for &cs in &cases {
        let p = FlashPiece::WholeInput { case: cs };
        if p.eval(input).as_deref() == Some(target_span) {
            cands.push(p);
        }
    }

    let words = extract_word_tokens(input);
    for idx in 0..words.len() {
        for &cs in &cases {
            let p_fwd = FlashPiece::WordToken {
                index_from_start: Some(idx),
                index_from_end: None,
                case: cs,
            };
            if p_fwd.eval(input).as_deref() == Some(target_span) {
                cands.push(p_fwd);
            }
            let p_rev = FlashPiece::WordToken {
                index_from_start: None,
                index_from_end: Some(words.len() - 1 - idx),
                case: cs,
            };
            if p_rev.eval(input).as_deref() == Some(target_span) {
                cands.push(p_rev);
            }
        }
    }

    for delim in ['@', '.', '-', '_', '/', ':', ',', ';', '|', ' '] {
        if input.contains(delim) {
            let part_cnt = input.split(delim).count();
            for idx in 0..part_cnt {
                for &cs in &cases {
                    let p = FlashPiece::SplitSegment {
                        delimiter: delim,
                        part_index: idx,
                        case: cs,
                    };
                    if p.eval(input).as_deref() == Some(target_span) {
                        cands.push(p);
                    }
                }
            }
        }
    }

    let runs = extract_digit_runs(input);
    for idx in 0..runs.len() {
        if runs[idx] == target_span {
            cands.push(FlashPiece::DigitsRun { run_index: idx });
        }
    }

    for &(up, dots) in &[(true, false), (true, true), (false, false), (false, true)] {
        let p = FlashPiece::AlphaInitials {
            uppercase: up,
            with_dots: dots,
        };
        if p.eval(input).as_deref() == Some(target_span) {
            cands.push(p);
        }
    }

    let in_chars: Vec<char> = input.chars().collect();
    let span_char_len = target_span.chars().count();
    if span_char_len <= in_chars.len() && span_char_len > 0 {
        for start in 0..=(in_chars.len() - span_char_len) {
            for &cs in &cases {
                let p = FlashPiece::CharSlice {
                    start,
                    len: Some(span_char_len),
                    case: cs,
                };
                if p.eval(input).as_deref() == Some(target_span) {
                    cands.push(p);
                }
            }
        }
    }

    cands.push(FlashPiece::Literal(target_span.to_owned()));
    cands
}

fn segment_output_into_tokens(s: &str) -> Vec<&str> {
    let mut spans = Vec::new();
    let mut iter = s.char_indices().peekable();
    while let Some(&(start_b, ch)) = iter.peek() {
        let is_alnum = ch.is_alphanumeric();
        let mut end_b = start_b + ch.len_utf8();
        iter.next();
        while let Some(&(nb, nch)) = iter.peek() {
            if nch.is_alphanumeric() == is_alnum {
                end_b = nb + nch.len_utf8();
                iter.next();
            } else {
                break;
            }
        }
        spans.push(&s[start_b..end_b]);
    }
    spans
}

fn synthesize_flash_program(examples: &[(String, String)]) -> Option<FlashProgram> {
    let (first_in, first_out) = examples.first()?;
    if first_out.is_empty() {
        return Some(FlashProgram {
            pieces: vec![FlashPiece::Literal(String::new())],
        });
    }

    for whole_cand in candidate_atomic_pieces_for_span(first_in, first_out) {
        if matches!(whole_cand, FlashPiece::Literal(_)) && examples.len() == 1 {
            continue;
        }
        let prog = FlashProgram {
            pieces: vec![whole_cand],
        };
        if examples
            .iter()
            .all(|(inp, out)| prog.eval(inp).as_deref() == Some(out.as_str()))
        {
            return Some(prog);
        }
    }

    let out_tokens = segment_output_into_tokens(first_out);
    if out_tokens.is_empty() || out_tokens.len() > 24 {
        return None;
    }

    let mut chosen_pieces = Vec::with_capacity(out_tokens.len());
    for tok in out_tokens {
        let cands = candidate_atomic_pieces_for_span(first_in, tok);
        let mut picked = None;
        for cand in cands {
            let is_non_lit = !matches!(cand, FlashPiece::Literal(_));
            if is_non_lit || !tok.chars().all(|c| c.is_alphanumeric()) || examples.len() > 1 {
                picked = Some(cand);
                break;
            }
        }
        chosen_pieces.push(picked.unwrap_or_else(|| FlashPiece::Literal(tok.to_owned())));
    }

    let candidate_prog = FlashProgram {
        pieces: chosen_pieces,
    };
    if examples
        .iter()
        .all(|(inp, out)| candidate_prog.eval(inp).as_deref() == Some(out.as_str()))
    {
        return Some(candidate_prog);
    }

    None
}

fn collect_direct_expr_refs(
    expr: &Expr,
    host_sheet: SheetId,
    wb: &WorkbookEngine,
    out: &mut BTreeSet<(SheetId, CellAddr)>,
) {
    let resolve_q = |q: &SheetQual| -> Option<SheetId> {
        match q {
            SheetQual::Local => Some(host_sheet),
            SheetQual::Named(nm) => wb.sheet_id_by_name(nm),
        }
    };

    match expr {
        Expr::Cell(q, a) => {
            if let Some(sid) = resolve_q(q) {
                out.insert((sid, a.addr));
            }
        }
        Expr::SpillRef(q, a) => {
            if let Some(sid) = resolve_q(q) {
                if let Some(sp) = wb.spill_rect_of(sid, a.addr) {
                    for r in sp.min_row..=sp.max_row {
                        for c in sp.min_col..=sp.max_col {
                            out.insert((sid, CellAddr { row: r, col: c }));
                        }
                    }
                } else {
                    out.insert((sid, a.addr));
                }
            }
        }
        Expr::Range(q, a1, a2) => {
            if let Some(sid) = resolve_q(q) {
                let rect = CellRect::from_addrs(a1.addr, a2.addr);
                if rect.cell_area() <= 16_384 {
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            out.insert((sid, CellAddr { row: r, col: c }));
                        }
                    }
                } else if let Some(sh) = wb.sheet(sid) {
                    for (r, cells) in sh.iter_all_rows() {
                        if r >= rect.min_row && r <= rect.max_row {
                            for (c, _) in cells {
                                if c >= rect.min_col && c <= rect.max_col {
                                    out.insert((sid, CellAddr { row: r, col: c }));
                                }
                            }
                        }
                    }
                }
            }
        }
        Expr::FullColRange(q, c1, c2) => {
            if let Some(sid) = resolve_q(q) {
                let lo = (*c1).min(*c2);
                let hi = (*c1).max(*c2);
                if let Some(sh) = wb.sheet(sid) {
                    for (r, cells) in sh.iter_all_rows() {
                        for (c, _) in cells {
                            if c >= lo && c <= hi {
                                out.insert((sid, CellAddr { row: r, col: c }));
                            }
                        }
                    }
                }
            }
        }
        Expr::FullRowRange(q, r1, r2) => {
            if let Some(sid) = resolve_q(q) {
                let lo = (*r1).min(*r2);
                let hi = (*r1).max(*r2);
                if let Some(sh) = wb.sheet(sid) {
                    for (r, cells) in sh.iter_all_rows() {
                        if r >= lo && r <= hi {
                            for (c, _) in cells {
                                out.insert((sid, CellAddr { row: r, col: c }));
                            }
                        }
                    }
                }
            }
        }
        Expr::NamedRef(nm) => {
            if let Some((dsid, rect)) = wb.resolve_defined_name_in_sheet(host_sheet, nm) {
                for r in rect.min_row..=rect.max_row {
                    for c in rect.min_col..=rect.max_col {
                        out.insert((dsid, CellAddr { row: r, col: c }));
                    }
                }
            } else if let Some(def_f) = wb.resolve_defined_formula_in_sheet(host_sheet, nm) {
                let f_eq = if def_f.starts_with('=') {
                    def_f.to_owned()
                } else {
                    format!("={}", def_f)
                };
                if let Ok(sub_ast) = parse_formula(&f_eq) {
                    collect_direct_expr_refs(&sub_ast, host_sheet, wb, out);
                }
            }
        }
        Expr::TableRef { table, .. } => {
            if let Some(tbl) =
                wb.resolve_table(host_sheet, CellAddr { row: 1, col: 1 }, table.as_deref())
            {
                for r in tbl.rect.min_row..=tbl.rect.max_row {
                    for c in tbl.rect.min_col..=tbl.rect.max_col {
                        out.insert((tbl.sheet_id, CellAddr { row: r, col: c }));
                    }
                }
            }
        }
        Expr::ArrayLit(rows) => {
            for r in rows {
                for e in r {
                    collect_direct_expr_refs(e, host_sheet, wb, out);
                }
            }
        }
        Expr::RefUnion(items) | Expr::Call(_, items) => {
            for e in items {
                collect_direct_expr_refs(e, host_sheet, wb, out);
            }
        }
        Expr::RefIntersect(a, b) | Expr::DynamicRange(a, b) | Expr::Binary(_, a, b) => {
            collect_direct_expr_refs(a, host_sheet, wb, out);
            collect_direct_expr_refs(b, host_sheet, wb, out);
        }
        Expr::Paren(inner)
        | Expr::ImplicitIntersect(inner)
        | Expr::UnaryNeg(inner)
        | Expr::UnaryPlus(inner)
        | Expr::Percent(inner) => {
            collect_direct_expr_refs(inner, host_sheet, wb, out);
        }
        Expr::Invoke(callee, args) => {
            collect_direct_expr_refs(callee, host_sheet, wb, out);
            for a in args {
                collect_direct_expr_refs(a, host_sheet, wb, out);
            }
        }
        Expr::Omitted | Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::ErrorLit(_) => {}
    }
}

fn expr_contains_volatile_call(expr: &Expr) -> bool {
    match expr {
        Expr::Call(name, args) => {
            let up = name.trim_start_matches("_xlfn.").to_ascii_uppercase();
            if matches!(
                up.as_str(),
                "NOW" | "TODAY" | "RAND" | "RANDBETWEEN" | "RANDARRAY" | "OFFSET" | "INDIRECT"
            ) {
                return true;
            }
            args.iter().any(expr_contains_volatile_call)
        }
        Expr::ArrayLit(rows) => rows
            .iter()
            .any(|r| r.iter().any(expr_contains_volatile_call)),
        Expr::RefUnion(items) => items.iter().any(expr_contains_volatile_call),
        Expr::RefIntersect(a, b) | Expr::DynamicRange(a, b) | Expr::Binary(_, a, b) => {
            expr_contains_volatile_call(a) || expr_contains_volatile_call(b)
        }
        Expr::Paren(e)
        | Expr::ImplicitIntersect(e)
        | Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e) => expr_contains_volatile_call(e),
        Expr::Invoke(callee, args) => {
            expr_contains_volatile_call(callee) || args.iter().any(expr_contains_volatile_call)
        }
        _ => false,
    }
}

fn normalize_formula_column_skeleton(expr: &Expr, row: u32) -> String {
    match expr {
        Expr::Cell(q, a) => {
            let dr = (a.addr.row as i64) - (row as i64);
            let r_tok = if a.lock_row {
                format!("${}", a.addr.row)
            } else {
                format!("R[{}]", dr)
            };
            format!(
                "{:?}:C{}{}:{}",
                q,
                if a.lock_col { "$" } else { "" },
                a.addr.col,
                r_tok
            )
        }
        Expr::Range(q, a1, a2) => format!(
            "RNG({}, {})",
            normalize_formula_column_skeleton(&Expr::Cell(q.clone(), *a1), row),
            normalize_formula_column_skeleton(&Expr::Cell(q.clone(), *a2), row),
        ),
        Expr::Binary(op, l, r) => format!(
            "({:?} {} {})",
            op,
            normalize_formula_column_skeleton(l, row),
            normalize_formula_column_skeleton(r, row)
        ),
        Expr::Call(nm, args) => {
            let parts: Vec<String> = args
                .iter()
                .map(|a| normalize_formula_column_skeleton(a, row))
                .collect();
            format!("{}({})", nm.to_ascii_uppercase(), parts.join(","))
        }
        Expr::Paren(e) => normalize_formula_column_skeleton(e, row),
        Expr::ImplicitIntersect(e) => format!("@ {}", normalize_formula_column_skeleton(e, row)),
        Expr::UnaryNeg(e) => format!("-{}", normalize_formula_column_skeleton(e, row)),
        Expr::UnaryPlus(e) => format!("+{}", normalize_formula_column_skeleton(e, row)),
        Expr::Percent(e) => format!("{}%", normalize_formula_column_skeleton(e, row)),
        Expr::Number(n) => format!("N({})", n),
        Expr::Text(s) => format!("S({})", s),
        Expr::Bool(b) => format!("B({})", b),
        other => format!("{:?}", other),
    }
}

impl WorkbookEngine {
    pub fn protect_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        mut spec: SheetProtectionSpec,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        spec.enabled = true;
        if let Some(pw) = password {
            if !pw.is_empty() {
                spec.legacy_password_hash = Some(ecma376_legacy_password_hash(pw));
                let salt = b"xlsx6-ecma376-agile-salt".to_vec();
                let spin = if spec.agile_sha256_spin_count == 0 {
                    1_000
                } else {
                    spec.agile_sha256_spin_count.min(10_000)
                };
                spec.agile_sha256_spin_count = spin;
                spec.agile_sha256_digest =
                    Some(ecma376_agile_sha256_password_digest(pw, &salt, spin));
                spec.agile_sha256_salt = Some(salt);
            }
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.sheet_protections.insert(sid, spec);
            Ok(())
        })
    }

    pub fn unprotect_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if let Some(spec) = self.editor_meta.sheet_protections.get(&sid) {
            if spec.enabled {
                if let (Some(salt), Some(expected_digest)) =
                    (&spec.agile_sha256_salt, &spec.agile_sha256_digest)
                {
                    let pw = password.unwrap_or("");
                    let actual = ecma376_agile_sha256_password_digest(
                        pw,
                        salt,
                        spec.agile_sha256_spin_count,
                    );
                    if &actual != expected_digest {
                        return Err(EngineError::SheetProtected(
                            "incorrect worksheet protection password".to_owned(),
                        ));
                    }
                } else if let Some(expected_xor) = spec.legacy_password_hash {
                    let pw = password.unwrap_or("");
                    if ecma376_legacy_password_hash(pw) != expected_xor {
                        return Err(EngineError::SheetProtected(
                            "incorrect worksheet protection password".to_owned(),
                        ));
                    }
                }
            }
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.sheet_protections.remove(&sid);
            Ok(())
        })
    }

    pub fn is_sheet_protected(&self, sheet: impl IntoSheetSelector) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self
            .editor_meta
            .sheet_protections
            .get(&sid)
            .is_some_and(|sp| sp.enabled))
    }

    pub fn sheet_protection(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<Option<&SheetProtectionSpec>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.editor_meta.sheet_protections.get(&sid))
    }

    pub fn set_range_protection_flags(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        flags: CellProtectionFlags,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    if flags == CellProtectionFlags::default() {
                        eng.editor_meta.cell_protection_flags.remove(&(sid, addr));
                    } else {
                        eng.editor_meta
                            .cell_protection_flags
                            .insert((sid, addr), flags);
                    }
                }
            }
            Ok(())
        })
    }

    pub fn cell_protection_flags(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<CellProtectionFlags, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self
            .editor_meta
            .cell_protection_flags
            .get(&(sid, addr))
            .copied()
            .unwrap_or_default())
    }

    pub fn verify_sheet_cell_write_allowed(
        &self,
        sid: SheetId,
        addr: CellAddr,
    ) -> Result<(), EngineError> {
        if let Some(spec) = self.editor_meta.sheet_protections.get(&sid) {
            if spec.enabled {
                let flags = self
                    .editor_meta
                    .cell_protection_flags
                    .get(&(sid, addr))
                    .copied()
                    .unwrap_or_default();
                if !flags.locked {
                    return Ok(());
                }
                if spec
                    .allow_edit_ranges
                    .iter()
                    .any(|ar| ar.password_hash_xor16.is_none() && ar.rect.contains(addr))
                {
                    return Ok(());
                }
                let sh_name = self
                    .sheets
                    .get(sid.0 as usize)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("SheetId({})", sid.0));
                return Err(EngineError::SheetProtected(sh_name));
            }
        }
        Ok(())
    }

    pub fn protect_workbook_structure(
        &mut self,
        lock_structure: bool,
        lock_windows: bool,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        let hash = password
            .filter(|p| !p.is_empty())
            .map(ecma376_legacy_password_hash);
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.workbook_protection = WorkbookProtectionSpec {
                lock_structure,
                lock_windows,
                legacy_password_hash: hash,
            };
            Ok(())
        })
    }

    pub fn unprotect_workbook_structure(
        &mut self,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        if let Some(expected) = self.editor_meta.workbook_protection.legacy_password_hash {
            let pw = password.unwrap_or("");
            if ecma376_legacy_password_hash(pw) != expected {
                return Err(EngineError::WorkbookProtected(
                    "incorrect workbook structure password".to_owned(),
                ));
            }
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.workbook_protection = WorkbookProtectionSpec::default();
            Ok(())
        })
    }

    pub fn is_workbook_structure_protected(&self) -> bool {
        self.editor_meta.workbook_protection.lock_structure
    }

    pub fn trace_direct_precedents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let raw_opt = self.sheets[sid.0 as usize]
            .get(addr)
            .and_then(|sc| sc.raw_formula.as_deref());
        let raw_f = match raw_opt {
            Some(f) => f,
            None => return Ok(Vec::new()),
        };
        let ast = match parse_formula(raw_f) {
            Ok(a) => a,
            Err(_) => return Ok(Vec::new()),
        };
        let mut set = BTreeSet::new();
        collect_direct_expr_refs(&ast, sid, self, &mut set);
        set.remove(&(sid, addr));
        Ok(set
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    pub fn trace_all_precedents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back((sid, addr));

        while let Some((cur_s, cur_a)) = queue.pop_front() {
            if let Ok(direct) = self.trace_direct_precedents(cur_s, cur_a) {
                for node in direct {
                    if (node.sheet, node.addr) != (sid, addr)
                        && visited.insert((node.sheet, node.addr))
                    {
                        queue.push_back((node.sheet, node.addr));
                    }
                }
            }
        }

        Ok(visited
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    fn build_full_dependency_adjacency(
        &self,
    ) -> (
        BTreeMap<(SheetId, CellAddr), Vec<(SheetId, CellAddr)>>,
        BTreeMap<(SheetId, CellAddr), Vec<(SheetId, CellAddr)>>,
    ) {
        let mut precedents_map: BTreeMap<(SheetId, CellAddr), Vec<(SheetId, CellAddr)>> =
            BTreeMap::new();
        let mut dependents_map: BTreeMap<(SheetId, CellAddr), Vec<(SheetId, CellAddr)>> =
            BTreeMap::new();

        for s_idx in 0..self.sheets.len() {
            let sid = SheetId(s_idx as u16);
            for (r, cells) in self.sheets[s_idx].iter_all_rows() {
                for (c, sc) in cells {
                    if let Some(ref rf) = sc.raw_formula {
                        if let Ok(ast) = parse_formula(rf) {
                            let host = (sid, CellAddr { row: r, col: c });
                            let mut set = BTreeSet::new();
                            collect_direct_expr_refs(&ast, sid, self, &mut set);
                            let list: Vec<(SheetId, CellAddr)> = set.into_iter().collect();
                            for &prec in &list {
                                dependents_map.entry(prec).or_default().push(host);
                            }
                            precedents_map.insert(host, list);
                        }
                    }
                }
            }
        }
        (precedents_map, dependents_map)
    }

    pub fn trace_direct_dependents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let (_, dep_map) = self.build_full_dependency_adjacency();
        let mut list = dep_map.get(&(sid, addr)).cloned().unwrap_or_default();
        list.retain(|&x| x != (sid, addr));
        list.sort();
        list.dedup();
        Ok(list
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    pub fn trace_all_dependents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let (_, dep_map) = self.build_full_dependency_adjacency();

        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back((sid, addr));
        while let Some(cur) = queue.pop_front() {
            if let Some(children) = dep_map.get(&cur) {
                for &ch in children {
                    if ch != (sid, addr) && visited.insert(ch) {
                        queue.push_back(ch);
                    }
                }
            }
        }

        Ok(visited
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    pub fn detect_circular_reference_cycles(&self) -> Vec<Vec<AuditCellRef>> {
        let (prec_map, _) = self.build_full_dependency_adjacency();
        let nodes: Vec<(SheetId, CellAddr)> = prec_map.keys().copied().collect();
        let node_idx_map: HashMap<(SheetId, CellAddr), usize> = nodes
            .iter()
            .copied()
            .enumerate()
            .map(|(i, n)| (n, i))
            .collect();

        let n_count = nodes.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_count];
        let mut self_loop = vec![false; n_count];
        for (u_idx, &u_coord) in nodes.iter().enumerate() {
            if let Some(precs) = prec_map.get(&u_coord) {
                for &v_coord in precs {
                    if v_coord == u_coord {
                        self_loop[u_idx] = true;
                    }
                    if let Some(&v_idx) = node_idx_map.get(&v_coord) {
                        adj[u_idx].push(v_idx);
                    }
                }
            }
        }

        let mut index_counter = 0usize;
        let mut indices: Vec<Option<usize>> = vec![None; n_count];
        let mut lowlink: Vec<usize> = vec![0; n_count];
        let mut on_stack = vec![false; n_count];
        let mut tarjan_stack: Vec<usize> = Vec::new();
        let mut cycles: Vec<Vec<AuditCellRef>> = Vec::new();

        for start in 0..n_count {
            if indices[start].is_some() {
                continue;
            }
            let mut dfs_frames: Vec<(usize, usize)> = vec![(start, 0)];
            indices[start] = Some(index_counter);
            lowlink[start] = index_counter;
            index_counter += 1;
            tarjan_stack.push(start);
            on_stack[start] = true;

            while let Some((v, edge_pos)) = dfs_frames.last_mut() {
                let v_copy = *v;
                if *edge_pos < adj[v_copy].len() {
                    let w = adj[v_copy][*edge_pos];
                    *edge_pos += 1;
                    if indices[w].is_none() {
                        indices[w] = Some(index_counter);
                        lowlink[w] = index_counter;
                        index_counter += 1;
                        tarjan_stack.push(w);
                        on_stack[w] = true;
                        dfs_frames.push((w, 0));
                    } else if on_stack[w] {
                        if let Some(w_idx) = indices[w] {
                            if w_idx < lowlink[v_copy] {
                                lowlink[v_copy] = w_idx;
                            }
                        }
                    }
                } else {
                    dfs_frames.pop();
                    if let Some(&(parent, _)) = dfs_frames.last() {
                        if lowlink[v_copy] < lowlink[parent] {
                            lowlink[parent] = lowlink[v_copy];
                        }
                    }
                    if Some(lowlink[v_copy]) == indices[v_copy] {
                        let mut scc = Vec::new();
                        while let Some(w) = tarjan_stack.pop() {
                            on_stack[w] = false;
                            scc.push(w);
                            if w == v_copy {
                                break;
                            }
                        }
                        if scc.len() > 1 || (scc.len() == 1 && self_loop[scc[0]]) {
                            scc.reverse();
                            let mut comp: Vec<AuditCellRef> = scc
                                .into_iter()
                                .map(|idx| {
                                    let (s, a) = nodes[idx];
                                    AuditCellRef {
                                        sheet: s,
                                        sheet_name: self.sheets[s.0 as usize].name.clone(),
                                        addr: a,
                                    }
                                })
                                .collect();
                            comp.sort();
                            cycles.push(comp);
                        }
                    }
                }
            }
        }
        cycles.sort();
        cycles
    }

    pub fn evaluate_formula_step_tree(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Option<FormulaStepEvalNode>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let raw_f = match self.sheets[sid.0 as usize]
            .get(addr)
            .and_then(|sc| sc.raw_formula.as_deref())
        {
            Some(f) => f,
            None => return Ok(None),
        };
        let ast = parse_formula(raw_f).map_err(|e| {
            EngineError::InvalidActionPayload(format!(
                "cannot step-evaluate unparseable formula '{}': {}",
                raw_f,
                e.as_excel_str()
            ))
        })?;

        let mut plan = QueryPlanContext::default();
        let node = self.eval_expr_step_recursive(&ast, sid, addr, &mut plan);
        Ok(Some(node))
    }

    fn eval_expr_step_recursive(
        &self,
        expr: &Expr,
        sid: SheetId,
        caller: CellAddr,
        plan: &mut QueryPlanContext,
    ) -> FormulaStepEvalNode {
        let children: Vec<FormulaStepEvalNode> = match expr {
            Expr::Paren(inner)
            | Expr::ImplicitIntersect(inner)
            | Expr::UnaryNeg(inner)
            | Expr::UnaryPlus(inner)
            | Expr::Percent(inner) => vec![self.eval_expr_step_recursive(inner, sid, caller, plan)],
            Expr::Binary(_, l, r) | Expr::RefIntersect(l, r) | Expr::DynamicRange(l, r) => vec![
                self.eval_expr_step_recursive(l, sid, caller, plan),
                self.eval_expr_step_recursive(r, sid, caller, plan),
            ],
            Expr::Call(_, args) => args
                .iter()
                .map(|a| self.eval_expr_step_recursive(a, sid, caller, plan))
                .collect(),
            Expr::Invoke(callee, args) => {
                let mut v = vec![self.eval_expr_step_recursive(callee, sid, caller, plan)];
                for a in args {
                    v.push(self.eval_expr_step_recursive(a, sid, caller, plan));
                }
                v
            }
            _ => Vec::new(),
        };

        let out =
            evaluate_cell_with_mode(expr, sid, caller, self, plan, FormulaEvalMode::DynamicArray);
        let scalar = match out {
            EvalOutput::Scalar(v) => v,
            EvalOutput::Array(grid) => grid.get(0, 0).clone(),
        };
        let s = stringify_formula_a1(expr);
        let clean_s = s.strip_prefix('=').unwrap_or(&s).to_owned();
        FormulaStepEvalNode {
            expr_a1: clean_s,
            evaluated: scalar,
            children,
        }
    }

    pub fn audit_workbook_health(&self) -> WorkbookHealthReport {
        let mut total_populated = 0usize;
        let mut total_formulas = 0usize;
        let mut total_errors = 0usize;
        let mut issues = Vec::new();

        let (_, dep_map) = self.build_full_dependency_adjacency();
        let cycles = self.detect_circular_reference_cycles();
        for cyc in &cycles {
            if let Some(first) = cyc.first() {
                issues.push(WorkbookAuditIssue {
                    sheet: Some(first.sheet),
                    addr: Some(first.addr),
                    kind: WorkbookAuditIssueKind::CircularReference,
                    summary: format!(
                        "circular dependency loop spanning {} formula cell(s)",
                        cyc.len()
                    ),
                });
            }
        }

        for s_idx in 0..self.sheets.len() {
            let sid = SheetId(s_idx as u16);
            let mut col_skeletons: HashMap<u16, Vec<(u32, String)>> = HashMap::new();

            for (r, cells) in self.sheets[s_idx].iter_all_rows() {
                for (c, sc) in cells {
                    if sc.is_spill_ghost {
                        continue;
                    }
                    let addr = CellAddr { row: r, col: c };
                    if !sc.value.is_blank() || sc.raw_formula.is_some() {
                        total_populated += 1;
                    }

                    if let CellValue::Error(err) = sc.value {
                        total_errors += 1;
                        let kind = if err == CalcError::Spill {
                            WorkbookAuditIssueKind::SpillBlocked
                        } else {
                            WorkbookAuditIssueKind::ErrorCell(err)
                        };
                        issues.push(WorkbookAuditIssue {
                            sheet: Some(sid),
                            addr: Some(addr),
                            kind,
                            summary: format!(
                                "{}!{} evaluated to {}",
                                self.sheets[s_idx].name,
                                addr.to_a1(),
                                err.as_excel_str()
                            ),
                        });
                    }

                    if sc.raw_formula.is_none() {
                        if let CellValue::Text(ref txt) = sc.value {
                            let trimmed = txt.trim();
                            if !trimmed.is_empty()
                                && !trimmed.starts_with('0')
                                && trimmed.parse::<f64>().is_ok()
                            {
                                issues.push(WorkbookAuditIssue {
                                    sheet: Some(sid),
                                    addr: Some(addr),
                                    kind: WorkbookAuditIssueKind::NumberStoredAsText,
                                    summary: format!(
                                        "numeric literal '{}' stored as text string",
                                        trimmed
                                    ),
                                });
                            }
                        }
                    }

                    if let Some(ref rf) = sc.raw_formula {
                        total_formulas += 1;
                        if let Ok(ast) = parse_formula(rf) {
                            if expr_contains_volatile_call(&ast) {
                                issues.push(WorkbookAuditIssue {
                                    sheet: Some(sid),
                                    addr: Some(addr),
                                    kind: WorkbookAuditIssueKind::VolatileFormulaHotspot,
                                    summary: format!("volatile formula '{}' forces recalc", rf),
                                });
                            }
                            let skel = normalize_formula_column_skeleton(&ast, r);
                            col_skeletons.entry(c).or_default().push((r, skel));
                        }
                        if !dep_map.contains_key(&(sid, addr)) {
                            let _ = WorkbookAuditIssueKind::UnreferencedFormulaOutput;
                        }
                    }
                }
            }

            for (col, mut entries) in col_skeletons {
                entries.sort_by_key(|e| e.0);
                if entries.len() >= 4 {
                    let mut counts: HashMap<&str, usize> = HashMap::new();
                    for (_, sk) in &entries {
                        *counts.entry(sk.as_str()).or_insert(0) += 1;
                    }
                    if let Some((&dominant, &dom_cnt)) = counts.iter().max_by_key(|kv| kv.1) {
                        if dom_cnt >= 3 && dom_cnt < entries.len() {
                            for (row, sk) in &entries {
                                if sk != dominant {
                                    issues.push(WorkbookAuditIssue {
                                        sheet: Some(sid),
                                        addr: Some(CellAddr { row: *row, col }),
                                        kind: WorkbookAuditIssueKind::InconsistentColumnFormula,
                                        summary: "formula differs from neighboring rows in column"
                                            .to_owned(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        for rec in &self.defined_name_records {
            let trimmed = rec.formula.trim();
            let f_eq = if trimmed.starts_with('=') {
                trimmed.to_owned()
            } else {
                format!("={}", trimmed)
            };
            if trimmed.is_empty() || trimmed.contains("#REF!") || parse_formula(&f_eq).is_err() {
                issues.push(WorkbookAuditIssue {
                    sheet: rec.local_sheet_id.map(SheetId),
                    addr: None,
                    kind: WorkbookAuditIssueKind::EmptyOrInvalidDefinedName(rec.name.clone()),
                    summary: format!(
                        "defined name '{}' has broken formula '{}'",
                        rec.name, rec.formula
                    ),
                });
            }
        }

        WorkbookHealthReport {
            total_sheets: self.sheets.len(),
            total_populated_cells: total_populated,
            total_formula_cells: total_formulas,
            total_error_cells: total_errors,
            circular_cycles: cycles,
            issues,
        }
    }

    pub fn remove_duplicates_in_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_header: bool,
        key_cols: &[u16],
    ) -> Result<DeduplicateReport, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }

        let effective_keys: Vec<u16> = if key_cols.is_empty() {
            (rect.min_col..=rect.max_col).collect()
        } else {
            key_cols
                .iter()
                .copied()
                .filter(|&c| c >= rect.min_col && c <= rect.max_col)
                .collect()
        };

        let start_data_row = if has_header && rect.min_row < rect.max_row {
            rect.min_row + 1
        } else {
            rect.min_row
        };
        if start_data_row > rect.max_row {
            return Ok(DeduplicateReport {
                rows_inspected: 0,
                duplicate_rows_removed: 0,
                unique_rows_remaining: 0,
            });
        }

        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let mut seen_keys: HashSet<Vec<String>> = HashSet::new();
            let mut kept_rows: Vec<Vec<StoredCell>> = Vec::new();
            let mut inspected = 0u32;

            for r in start_data_row..=rect.max_row {
                inspected += 1;
                let mut sig = Vec::with_capacity(effective_keys.len());
                for &kc in &effective_keys {
                    let v = eng.sheets[s_idx].get_value(CellAddr { row: r, col: kc });
                    let norm = match v {
                        CellValue::Blank => "B:".to_owned(),
                        CellValue::Number(n) => format!("N:{:.12}", n + 0.0),
                        CellValue::Text(s) => format!("T:{}", s.to_lowercase()),
                        CellValue::Bool(b) => format!("L:{}", b),
                        CellValue::Error(e) => format!("E:{}", e.as_excel_str()),
                    };
                    sig.push(norm);
                }

                if seen_keys.insert(sig) {
                    let mut row_cells =
                        Vec::with_capacity((rect.max_col - rect.min_col + 1) as usize);
                    for c in rect.min_col..=rect.max_col {
                        let mut cell = eng.sheets[s_idx]
                            .get(CellAddr { row: r, col: c })
                            .cloned()
                            .unwrap_or_default();
                        cell.is_spill_ghost = false;
                        row_cells.push(cell);
                    }
                    kept_rows.push(row_cells);
                }
            }

            let unique_cnt = kept_rows.len() as u32;
            let removed = inspected.saturating_sub(unique_cnt);

            if removed > 0 {
                for (offset, row_cells) in kept_rows.into_iter().enumerate() {
                    let dst_r = start_data_row + (offset as u32);
                    for (c_off, cell) in row_cells.into_iter().enumerate() {
                        let dst_c = rect.min_col + (c_off as u16);
                        eng.sheets[s_idx].set_cell(
                            CellAddr {
                                row: dst_r,
                                col: dst_c,
                            },
                            cell,
                        );
                    }
                }
                for clear_r in (start_data_row + unique_cnt)..=rect.max_row {
                    for c in rect.min_col..=rect.max_col {
                        eng.sheets[s_idx].set_cell(
                            CellAddr {
                                row: clear_r,
                                col: c,
                            },
                            StoredCell::default(),
                        );
                    }
                }
                eng.rebuild_all_formula_bindings_and_recalc();
            }

            Ok(DeduplicateReport {
                rows_inspected: inspected,
                duplicate_rows_removed: removed,
                unique_rows_remaining: unique_cnt,
            })
        })
    }

    pub fn trim_and_clean_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<usize, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let mut modified = 0usize;
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    let existing = match eng.sheets[s_idx].get(addr).cloned() {
                        Some(sc) if sc.raw_formula.is_none() && !sc.is_spill_ghost => sc,
                        _ => continue,
                    };
                    if let CellValue::Text(ref s) = existing.value {
                        let cleaned: String = s.chars().filter(|&ch| (ch as u32) >= 32).collect();
                        let words: Vec<&str> = cleaned.split_whitespace().collect();
                        let trimmed = words.join(" ");
                        if &trimmed != s {
                            eng.sheets[s_idx].set_cell(
                                addr,
                                StoredCell {
                                    value: CellValue::Text(trimmed),
                                    ..existing
                                },
                            );
                            modified += 1;
                        }
                    }
                }
            }
            if modified > 0 {
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(modified)
        })
    }

    pub fn change_text_case_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        mode: TextCaseTransform,
    ) -> Result<usize, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let mut modified = 0usize;
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    let existing = match eng.sheets[s_idx].get(addr).cloned() {
                        Some(sc) if sc.raw_formula.is_none() && !sc.is_spill_ghost => sc,
                        _ => continue,
                    };
                    if let CellValue::Text(ref s) = existing.value {
                        let next_s = apply_case_transform(s, mode);
                        if &next_s != s {
                            eng.sheets[s_idx].set_cell(
                                addr,
                                StoredCell {
                                    value: CellValue::Text(next_s),
                                    ..existing
                                },
                            );
                            modified += 1;
                        }
                    }
                }
            }
            if modified > 0 {
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(modified)
        })
    }

    pub fn text_to_columns(
        &mut self,
        sheet: impl IntoSheetSelector,
        source_col_rect: CellRect,
        dest_top_left: Option<CellAddr>,
        spec: &TextToColumnsSpec,
    ) -> Result<CellRect, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let dst_origin = dest_top_left.unwrap_or(CellAddr {
            row: source_col_rect.min_row,
            col: source_col_rect.min_col,
        });

        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let mut max_written_col = dst_origin.col;

            for r in source_col_rect.min_row..=source_col_rect.max_row {
                let src_addr = CellAddr {
                    row: r,
                    col: source_col_rect.min_col,
                };
                let raw_text = match eng.sheets[s_idx].get_value(src_addr) {
                    CellValue::Text(s) => s,
                    CellValue::Number(n) => format!("{}", n),
                    CellValue::Bool(b) => if b { "TRUE" } else { "FALSE" }.to_owned(),
                    _ => String::new(),
                };

                let parts = split_line_by_mode(&raw_text, &spec.mode);
                let dst_row = dst_origin.row + (r - source_col_rect.min_row);
                let mut out_col_offset = 0u16;

                for (part_idx, raw_part) in parts.into_iter().enumerate() {
                    let fmt = spec
                        .column_formats
                        .get(part_idx)
                        .copied()
                        .unwrap_or(ColumnParseFormat::General);
                    if fmt == ColumnParseFormat::SkipColumn {
                        continue;
                    }
                    let target_col = dst_origin.col.saturating_add(out_col_offset);
                    let target_addr = CellAddr::new(dst_row, target_col)?;
                    eng.verify_sheet_cell_write_allowed(sid, target_addr)?;

                    let val = parse_split_token(&raw_part, fmt, eng.locale, eng.date_system);
                    let existing_style = eng.sheets[s_idx]
                        .get(target_addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        target_addr,
                        StoredCell {
                            raw_formula: None,
                            value: val,
                            style: existing_style,
                            is_spill_ghost: false,
                        },
                    );
                    if target_col > max_written_col {
                        max_written_col = target_col;
                    }
                    out_col_offset += 1;
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(CellRect {
                min_row: dst_origin.row,
                min_col: dst_origin.col,
                max_row: dst_origin.row + (source_col_rect.max_row - source_col_rect.min_row),
                max_col: max_written_col,
            })
        })
    }

    pub fn flash_fill_column(
        &mut self,
        sheet: impl IntoSheetSelector,
        source_col: u16,
        target_col: u16,
        min_row: u32,
        max_row: u32,
    ) -> Result<usize, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let s_idx = sid.0 as usize;

        let mut examples: Vec<(String, String)> = Vec::new();
        let mut pending_rows: Vec<(u32, String)> = Vec::new();

        for r in min_row..=max_row {
            let src_val = self.sheets[s_idx].get_value(CellAddr {
                row: r,
                col: source_col,
            });
            let src_str = match src_val {
                CellValue::Text(s) => s,
                CellValue::Number(n) => {
                    if n.fract() == 0.0 && n.abs() < 1e15 {
                        format!("{}", n as i64)
                    } else {
                        format!("{}", n)
                    }
                }
                _ => continue,
            };
            if src_str.trim().is_empty() {
                continue;
            }

            let tgt_addr = CellAddr {
                row: r,
                col: target_col,
            };
            let tgt_val = self.sheets[s_idx].get_value(tgt_addr);
            if !tgt_val.is_blank() {
                let tgt_str = match tgt_val {
                    CellValue::Text(s) => s,
                    CellValue::Number(n) => {
                        if n.fract() == 0.0 && n.abs() < 1e15 {
                            format!("{}", n as i64)
                        } else {
                            format!("{}", n)
                        }
                    }
                    CellValue::Bool(b) => if b { "TRUE" } else { "FALSE" }.to_owned(),
                    CellValue::Error(e) => e.as_excel_str().to_owned(),
                    CellValue::Blank => unreachable!(),
                };
                examples.push((src_str, tgt_str));
            } else {
                self.verify_sheet_cell_write_allowed(sid, tgt_addr)?;
                pending_rows.push((r, src_str));
            }
        }

        if examples.is_empty() {
            return Err(EngineError::InvalidActionPayload(
                "flash fill requires at least one populated example cell in target column"
                    .to_owned(),
            ));
        }

        let program = synthesize_flash_program(&examples).ok_or_else(|| {
            EngineError::InvalidActionPayload(
                "flash fill could not induce a consistent transformation across examples"
                    .to_owned(),
            )
        })?;

        self.run_checkpointed_edit(|eng| {
            let mut filled = 0usize;
            for (r, src_str) in pending_rows {
                if let Some(generated) = program.eval(&src_str) {
                    let addr = CellAddr {
                        row: r,
                        col: target_col,
                    };
                    let existing_style = eng.sheets[s_idx]
                        .get(addr)
                        .map(|sc| sc.style)
                        .unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(generated),
                            style: existing_style,
                            is_spill_ghost: false,
                        },
                    );
                    filled += 1;
                }
            }
            if filled > 0 {
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(filled)
        })
    }
}

fn split_line_by_mode(line: &str, mode: &TextSplitMode) -> Vec<String> {
    match mode {
        TextSplitMode::FixedWidth {
            break_char_positions,
        } => {
            let chars: Vec<char> = line.chars().collect();
            let mut sorted = break_char_positions.clone();
            sorted.sort_unstable();
            sorted.dedup();
            let mut out = Vec::new();
            let mut prev = 0usize;
            for br in sorted {
                if br > prev && br < chars.len() {
                    let seg: String = chars[prev..br].iter().collect();
                    out.push(seg.trim().to_owned());
                    prev = br;
                }
            }
            let tail: String = chars[prev.min(chars.len())..].iter().collect();
            out.push(tail.trim().to_owned());
            out
        }
        TextSplitMode::Delimited {
            delimiters,
            treat_consecutive_as_one,
            text_qualifier,
        } => {
            let mut out = Vec::new();
            let mut cur = String::new();
            let mut in_quote = false;
            let chars: Vec<char> = line.chars().collect();
            let mut i = 0usize;
            while i < chars.len() {
                let ch = chars[i];
                if Some(ch) == *text_qualifier {
                    if in_quote && i + 1 < chars.len() && Some(chars[i + 1]) == *text_qualifier {
                        cur.push(ch);
                        i += 2;
                        continue;
                    }
                    in_quote = !in_quote;
                    i += 1;
                    continue;
                }
                if !in_quote && delimiters.contains(&ch) {
                    out.push(std::mem::take(&mut cur));
                    i += 1;
                    if *treat_consecutive_as_one {
                        while i < chars.len() && delimiters.contains(&chars[i]) {
                            i += 1;
                        }
                    }
                    continue;
                }
                cur.push(ch);
                i += 1;
            }
            out.push(cur);
            out
        }
    }
}

fn parse_split_token(
    raw: &str,
    fmt: ColumnParseFormat,
    locale: xlsx6_grid::GridLocaleId,
    ds: xlsx6_grid::DateSystem,
) -> CellValue {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return CellValue::Blank;
    }
    match fmt {
        ColumnParseFormat::Text => CellValue::Text(raw.to_owned()),
        ColumnParseFormat::SkipColumn => CellValue::Blank,
        ColumnParseFormat::General => {
            let p = parse_formatted_input(trimmed, locale, ds);
            match p.kind {
                ParsedInputKind::Blank => CellValue::Blank,
                ParsedInputKind::Formula => CellValue::Text(trimmed.to_owned()),
                _ => p.value,
            }
        }
        ColumnParseFormat::DateYmd | ColumnParseFormat::DateMdy | ColumnParseFormat::DateDmy => {
            let nums: Vec<i32> = trimmed
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<i32>().ok())
                .collect();
            if nums.len() == 3 {
                let (mut y, m, d) = match fmt {
                    ColumnParseFormat::DateYmd => (nums[0], nums[1], nums[2]),
                    ColumnParseFormat::DateMdy => (nums[2], nums[0], nums[1]),
                    ColumnParseFormat::DateDmy => (nums[2], nums[1], nums[0]),
                    _ => unreachable!(),
                };
                if y < 100 {
                    y += if y < 30 { 2000 } else { 1900 };
                }
                if let Ok(serial) = ymd_to_serial_with_system(y, m, d, ds) {
                    return CellValue::Number(serial);
                }
            }
            CellValue::Text(trimmed.to_owned())
        }
    }
}
