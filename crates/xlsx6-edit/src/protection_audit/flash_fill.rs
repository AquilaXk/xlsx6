use std::collections::HashSet;

use xlsx6_grid::{
    parse_formatted_input, ymd_to_serial_with_system, CellAddr, CellRect, CellValue,
    ParsedInputKind, StoredCell,
};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

use super::{
    ColumnParseFormat, DeduplicateReport, TextCaseTransform, TextSplitMode, TextToColumnsSpec,
};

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
    for (idx, run) in runs.iter().enumerate() {
        if *run == target_span {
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

impl WorkbookEngine {
    /// Removes duplicate rows inside `rect` based on 0-based relative columns `key_cols` and returns a `DeduplicateReport`.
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

    /// Trims surrounding whitespace and strips control characters from text cells in `rect`, returning the modified count.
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

    /// Converts text cells in `rect` according to `mode`, returning the number of modified cells.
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

    /// Splits single-column text cells in `source_col_rect` into multiple columns according to `spec`.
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

    /// Infers string transformation patterns from populated examples in `target_col` and fills blank rows from `source_col`.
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
