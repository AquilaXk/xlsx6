#![allow(clippy::needless_range_loop)]
use std::collections::HashSet;

use xlsx6_formula::parse_formula;
use xlsx6_grid::{
    excel_wildcard_match_case_insensitive, format_cell_value_with_width, CalcError, CellAddr,
    CellRect, CellValue, SheetId, StoredCell,
};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

mod regex_engine;
pub use regex_engine::{damerau_levenshtein_distance, CompiledPattern, RegexMatchSpan};
use regex_engine::{
    expand_regex_replacement, find_substring_folded, replace_all_substring_folded,
    wildcard_case_sensitive_match,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchTarget {
    Values,
    Formulas,
    FormattedDisplay,
    Notes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchScope {
    Selection(SheetId, CellRect),
    Sheet(SheetId),
    Workbook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchDirection {
    ByRows,
    ByColumns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatchMode {
    Substring,
    EntireCell,
    ExcelWildcard,
    PatternRegex,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FindQuery {
    pub pattern: String,
    pub target: SearchTarget,
    pub scope: SearchScope,
    pub direction: SearchDirection,
    pub match_mode: MatchMode,
    pub case_sensitive: bool,
    pub skip_hidden_rows_and_cols: bool,
    pub numeric_tolerance: Option<f64>,
}

impl FindQuery {
    pub fn new(pattern: impl Into<String>, scope: SearchScope) -> Self {
        Self {
            pattern: pattern.into(),
            target: SearchTarget::Values,
            scope,
            direction: SearchDirection::ByRows,
            match_mode: MatchMode::Substring,
            case_sensitive: false,
            skip_hidden_rows_and_cols: false,
            numeric_tolerance: None,
        }
    }

    pub fn in_formulas(mut self) -> Self {
        self.target = SearchTarget::Formulas;
        self
    }

    pub fn in_display(mut self) -> Self {
        self.target = SearchTarget::FormattedDisplay;
        self
    }

    pub fn in_notes(mut self) -> Self {
        self.target = SearchTarget::Notes;
        self
    }

    pub fn entire_cell(mut self) -> Self {
        self.match_mode = MatchMode::EntireCell;
        self
    }

    pub fn wildcard(mut self) -> Self {
        self.match_mode = MatchMode::ExcelWildcard;
        self
    }

    pub fn regex(mut self) -> Self {
        self.match_mode = MatchMode::PatternRegex;
        self
    }

    pub fn case_sensitive(mut self, enabled: bool) -> Self {
        self.case_sensitive = enabled;
        self
    }

    pub fn by_columns(mut self) -> Self {
        self.direction = SearchDirection::ByColumns;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindMatch {
    pub sheet: SheetId,
    pub sheet_name: String,
    pub addr: CellAddr,
    pub matched_text: String,
    pub span_bytes: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyFindMatch {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub cell_text: String,
    pub edit_distance: usize,
    pub similarity_bp: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceReport {
    pub cells_visited: usize,
    pub cells_modified: usize,
    pub replacements_made: usize,
    pub skipped_invalid_formulas: usize,
    pub modified_coords: Vec<(SheetId, CellAddr)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueTypeMask {
    pub numbers: bool,
    pub text: bool,
    pub logicals: bool,
    pub errors: bool,
}

impl ValueTypeMask {
    pub const ALL: Self = Self {
        numbers: true,
        text: true,
        logicals: true,
        errors: true,
    };

    pub const ERRORS_ONLY: Self = Self {
        numbers: false,
        text: false,
        logicals: false,
        errors: true,
    };

    pub const NUMBERS_ONLY: Self = Self {
        numbers: true,
        text: false,
        logicals: false,
        errors: false,
    };

    pub fn matches_value(self, val: &CellValue) -> bool {
        match val {
            CellValue::Blank => false,
            CellValue::Number(_) => self.numbers,
            CellValue::Text(_) => self.text,
            CellValue::Bool(_) => self.logicals,
            CellValue::Error(_) => self.errors,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoToSpecialKind {
    Blanks,
    Constants(ValueTypeMask),
    Formulas(ValueTypeMask),
    Notes,
    ConditionalFormats,
    DataValidations,
    VisibleCellsOnly,
    RowDifferences { comparison_col: u16 },
    ColumnDifferences { comparison_row: u32 },
    LastCell,
    MergedCells,
    SpillRanges,
}

fn plain_value_string(val: &CellValue) -> String {
    match val {
        CellValue::Blank => String::new(),
        CellValue::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        CellValue::Text(s) => s.clone(),
        CellValue::Bool(b) => {
            if *b {
                "TRUE".to_owned()
            } else {
                "FALSE".to_owned()
            }
        }
        CellValue::Error(e) => e.as_excel_str().to_owned(),
    }
}

impl WorkbookEngine {
    fn extract_cell_search_surface(
        &self,
        sid: SheetId,
        addr: CellAddr,
        target: SearchTarget,
    ) -> Option<String> {
        let s_idx = sid.0 as usize;
        let sh = self.sheets.get(s_idx)?;
        match target {
            SearchTarget::Notes => self
                .editor_meta
                .cell_notes
                .get(&(sid, addr))
                .map(|n| n.text.clone()),
            SearchTarget::Formulas => {
                let cell = sh.get(addr)?;
                if let Some(ref rf) = cell.raw_formula {
                    Some(rf.clone())
                } else if !cell.value.is_blank() {
                    Some(plain_value_string(&cell.value))
                } else {
                    None
                }
            }
            SearchTarget::Values => {
                let v = sh.get_value(addr);
                if v.is_blank() {
                    None
                } else {
                    Some(plain_value_string(&v))
                }
            }
            SearchTarget::FormattedDisplay => {
                let v = sh.get_value(addr);
                if v.is_blank() {
                    return None;
                }
                let st = self
                    .resolve_cascaded_cell_style(sid, addr)
                    .unwrap_or_default();
                let fmt = format_cell_value_with_width(
                    &v,
                    st.num_fmt.as_deref(),
                    self.locale,
                    self.date_system,
                    None,
                );
                Some(fmt.text)
            }
        }
    }

    fn candidate_coords_for_query(&self, query: &FindQuery) -> Vec<(SheetId, CellAddr)> {
        let sheet_list: Vec<(SheetId, Option<CellRect>)> = match query.scope {
            SearchScope::Selection(sid, rect) => vec![(sid, Some(rect))],
            SearchScope::Sheet(sid) => vec![(sid, None)],
            SearchScope::Workbook => (0..self.sheets.len())
                .map(|i| (SheetId(i as u16), None))
                .collect(),
        };

        let mut out = Vec::new();
        for (sid, rect_opt) in sheet_list {
            let s_idx = sid.0 as usize;
            let sh = match self.sheets.get(s_idx) {
                Some(s) => s,
                None => continue,
            };

            let mut coords: Vec<CellAddr> = if query.target == SearchTarget::Notes {
                self.editor_meta
                    .cell_notes
                    .keys()
                    .filter_map(|&(ns, addr)| {
                        if ns == sid && rect_opt.map_or(true, |r| r.contains(addr)) {
                            Some(addr)
                        } else {
                            None
                        }
                    })
                    .collect()
            } else {
                sh.iter_all_rows()
                    .into_iter()
                    .flat_map(|(r, cells)| {
                        cells
                            .into_iter()
                            .map(move |(c, _)| CellAddr { row: r, col: c })
                    })
                    .filter(|&addr| rect_opt.map_or(true, |r| r.contains(addr)))
                    .collect()
            };

            if query.skip_hidden_rows_and_cols {
                let hidden_cols: HashSet<u16> = sh
                    .col_widths
                    .iter()
                    .filter(|cw| cw.hidden || cw.width <= 0.0)
                    .flat_map(|cw| cw.min_col..=cw.max_col)
                    .collect();
                coords
                    .retain(|addr| !sh.is_row_hidden(addr.row) && !hidden_cols.contains(&addr.col));
            }

            match query.direction {
                SearchDirection::ByRows => {
                    coords.sort_by_key(|a| (a.row, a.col));
                }
                SearchDirection::ByColumns => {
                    coords.sort_by_key(|a| (a.col, a.row));
                }
            }

            for addr in coords {
                out.push((sid, addr));
            }
        }
        out
    }

    pub fn find_all(&self, query: &FindQuery) -> Result<Vec<FindMatch>, EngineError> {
        let compiled_rx = if query.match_mode == MatchMode::PatternRegex {
            Some(CompiledPattern::compile(
                &query.pattern,
                query.case_sensitive,
            )?)
        } else {
            None
        };
        let target_num = query
            .numeric_tolerance
            .and_then(|tol| query.pattern.trim().parse::<f64>().ok().map(|n| (n, tol)));

        let coords = self.candidate_coords_for_query(query);
        let mut matches = Vec::new();

        for (sid, addr) in coords {
            if let Some((goal_n, tol)) = target_num {
                if query.target == SearchTarget::Values {
                    if let CellValue::Number(v) = self.sheets[sid.0 as usize].get_value(addr) {
                        if (v - goal_n).abs() <= tol {
                            let s = plain_value_string(&CellValue::Number(v));
                            matches.push(FindMatch {
                                sheet: sid,
                                sheet_name: self.sheets[sid.0 as usize].name.clone(),
                                addr,
                                span_bytes: Some((0, s.len())),
                                matched_text: s,
                            });
                            continue;
                        }
                    }
                }
            }

            let surface = match self.extract_cell_search_surface(sid, addr, query.target) {
                Some(s) => s,
                None => continue,
            };

            let hit_span: Option<(usize, usize)> = match query.match_mode {
                MatchMode::Substring => {
                    find_substring_folded(&surface, &query.pattern, query.case_sensitive)
                }
                MatchMode::EntireCell => {
                    let eq = if query.case_sensitive {
                        surface == query.pattern
                    } else {
                        surface.to_lowercase() == query.pattern.to_lowercase()
                    };
                    if eq {
                        Some((0, surface.len()))
                    } else {
                        None
                    }
                }
                MatchMode::ExcelWildcard => {
                    let ok = if query.case_sensitive {
                        wildcard_case_sensitive_match(&surface, &query.pattern)
                    } else {
                        excel_wildcard_match_case_insensitive(&query.pattern, &surface)
                    };
                    if ok {
                        Some((0, surface.len()))
                    } else {
                        None
                    }
                }
                MatchMode::PatternRegex => compiled_rx
                    .as_ref()
                    .and_then(|rx| rx.find_first(&surface))
                    .map(|sp| (sp.start, sp.end)),
            };

            if let Some(span) = hit_span {
                matches.push(FindMatch {
                    sheet: sid,
                    sheet_name: self.sheets[sid.0 as usize].name.clone(),
                    addr,
                    matched_text: surface,
                    span_bytes: Some(span),
                });
            }
        }

        Ok(matches)
    }

    pub fn find_next(
        &self,
        query: &FindQuery,
        after: Option<(SheetId, CellAddr)>,
    ) -> Result<Option<FindMatch>, EngineError> {
        let all = self.find_all(query)?;
        if all.is_empty() {
            return Ok(None);
        }
        let cursor = match after {
            Some(c) => c,
            None => return Ok(all.into_iter().next()),
        };

        let cmp_pos = |a: (SheetId, CellAddr), b: (SheetId, CellAddr)| -> std::cmp::Ordering {
            match a.0 .0.cmp(&b.0 .0) {
                std::cmp::Ordering::Equal => match query.direction {
                    SearchDirection::ByRows => (a.1.row, a.1.col).cmp(&(b.1.row, b.1.col)),
                    SearchDirection::ByColumns => (a.1.col, a.1.row).cmp(&(b.1.col, b.1.row)),
                },
                other => other,
            }
        };

        for m in &all {
            if cmp_pos((m.sheet, m.addr), cursor) == std::cmp::Ordering::Greater {
                return Ok(Some(m.clone()));
            }
        }
        Ok(all.into_iter().next())
    }

    pub fn find_previous(
        &self,
        query: &FindQuery,
        before: Option<(SheetId, CellAddr)>,
    ) -> Result<Option<FindMatch>, EngineError> {
        let all = self.find_all(query)?;
        if all.is_empty() {
            return Ok(None);
        }
        let cursor = match before {
            Some(c) => c,
            None => return Ok(all.into_iter().last()),
        };

        let cmp_pos = |a: (SheetId, CellAddr), b: (SheetId, CellAddr)| -> std::cmp::Ordering {
            match a.0 .0.cmp(&b.0 .0) {
                std::cmp::Ordering::Equal => match query.direction {
                    SearchDirection::ByRows => (a.1.row, a.1.col).cmp(&(b.1.row, b.1.col)),
                    SearchDirection::ByColumns => (a.1.col, a.1.row).cmp(&(b.1.col, b.1.row)),
                },
                other => other,
            }
        };

        for m in all.iter().rev() {
            if cmp_pos((m.sheet, m.addr), cursor) == std::cmp::Ordering::Less {
                return Ok(Some(m.clone()));
            }
        }
        Ok(all.into_iter().last())
    }

    pub fn fuzzy_find_cells(
        &self,
        scope: SearchScope,
        search_term: &str,
        max_edit_distance: usize,
        case_sensitive: bool,
    ) -> Vec<FuzzyFindMatch> {
        let q = FindQuery {
            pattern: search_term.to_owned(),
            target: SearchTarget::Values,
            scope,
            direction: SearchDirection::ByRows,
            match_mode: MatchMode::Substring,
            case_sensitive,
            skip_hidden_rows_and_cols: false,
            numeric_tolerance: None,
        };
        let coords = self.candidate_coords_for_query(&q);
        let term_len = search_term.chars().count();
        let mut hits = Vec::new();

        for (sid, addr) in coords {
            let text = match self.extract_cell_search_surface(sid, addr, SearchTarget::Values) {
                Some(t) if !t.is_empty() => t,
                _ => continue,
            };
            let dist = damerau_levenshtein_distance(&text, search_term, case_sensitive);
            if dist <= max_edit_distance {
                let denom = text.chars().count().max(term_len).max(1);
                let sim = (((denom.saturating_sub(dist)) * 10_000) / denom) as u16;
                hits.push(FuzzyFindMatch {
                    sheet: sid,
                    addr,
                    cell_text: text,
                    edit_distance: dist,
                    similarity_bp: sim,
                });
            }
        }

        hits.sort_by(|a, b| {
            a.edit_distance
                .cmp(&b.edit_distance)
                .then_with(|| b.similarity_bp.cmp(&a.similarity_bp))
                .then_with(|| {
                    (a.sheet.0, a.addr.row, a.addr.col).cmp(&(b.sheet.0, b.addr.row, b.addr.col))
                })
        });
        hits
    }

    fn compute_replaced_surface(
        surface: &str,
        query: &FindQuery,
        replacement: &str,
        compiled_rx: Option<&CompiledPattern>,
    ) -> (String, usize) {
        match query.match_mode {
            MatchMode::Substring => replace_all_substring_folded(
                surface,
                &query.pattern,
                replacement,
                query.case_sensitive,
            ),
            MatchMode::EntireCell => {
                let eq = if query.case_sensitive {
                    surface == query.pattern
                } else {
                    surface.to_lowercase() == query.pattern.to_lowercase()
                };
                if eq {
                    (replacement.to_owned(), 1)
                } else {
                    (surface.to_owned(), 0)
                }
            }
            MatchMode::ExcelWildcard => {
                let ok = if query.case_sensitive {
                    wildcard_case_sensitive_match(surface, &query.pattern)
                } else {
                    excel_wildcard_match_case_insensitive(&query.pattern, surface)
                };
                if ok {
                    (replacement.to_owned(), 1)
                } else {
                    (surface.to_owned(), 0)
                }
            }
            MatchMode::PatternRegex => {
                let rx = match compiled_rx {
                    Some(r) => r,
                    None => return (surface.to_owned(), 0),
                };
                let spans = rx.find_all_non_overlapping(surface);
                if spans.is_empty() {
                    return (surface.to_owned(), 0);
                }
                let mut out = String::with_capacity(surface.len());
                let mut cursor = 0usize;
                for sp in &spans {
                    out.push_str(&surface[cursor..sp.start]);
                    out.push_str(&expand_regex_replacement(surface, sp, replacement));
                    cursor = sp.end;
                }
                out.push_str(&surface[cursor..]);
                (out, spans.len())
            }
        }
    }

    pub fn replace_single(
        &mut self,
        sheet: impl IntoSheetSelector,
        addr: CellAddr,
        query: &FindQuery,
        replacement: &str,
        require_valid_formulas: bool,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.verify_sheet_cell_write_allowed(sid, addr)?;
        let single_q = FindQuery {
            scope: SearchScope::Selection(sid, CellRect::single(addr)),
            ..query.clone()
        };
        let rep = self.replace_all(&single_q, replacement, require_valid_formulas)?;
        Ok(rep.cells_modified > 0)
    }

    pub fn replace_all(
        &mut self,
        query: &FindQuery,
        replacement: &str,
        require_valid_formulas: bool,
    ) -> Result<ReplaceReport, EngineError> {
        if query.target == SearchTarget::FormattedDisplay {
            return Err(EngineError::InvalidActionPayload(
                "cannot run replace against read-only FormattedDisplay surface".to_owned(),
            ));
        }
        let compiled_rx = if query.match_mode == MatchMode::PatternRegex {
            Some(CompiledPattern::compile(
                &query.pattern,
                query.case_sensitive,
            )?)
        } else {
            None
        };

        let candidates = self.candidate_coords_for_query(query);
        for &(sid, addr) in &candidates {
            self.verify_sheet_cell_write_allowed(sid, addr)?;
        }

        self.run_checkpointed_edit(|eng| {
            let mut report = ReplaceReport {
                cells_visited: candidates.len(),
                cells_modified: 0,
                replacements_made: 0,
                skipped_invalid_formulas: 0,
                modified_coords: Vec::new(),
            };

            let mut need_recalc = false;
            for (sid, addr) in candidates {
                let surface = match eng.extract_cell_search_surface(sid, addr, query.target) {
                    Some(s) => s,
                    None => continue,
                };
                let (replaced, cnt) = Self::compute_replaced_surface(
                    &surface,
                    query,
                    replacement,
                    compiled_rx.as_ref(),
                );
                if cnt == 0 || replaced == surface {
                    continue;
                }

                if query.target == SearchTarget::Notes {
                    if let Some(note) = eng.editor_meta.cell_notes.get_mut(&(sid, addr)) {
                        note.text = replaced;
                        report.cells_modified += 1;
                        report.replacements_made += cnt;
                        report.modified_coords.push((sid, addr));
                    }
                    continue;
                }

                let s_idx = sid.0 as usize;
                let existing = eng.sheets[s_idx].get(addr).cloned().unwrap_or_default();
                if existing.is_spill_ghost {
                    continue;
                }

                if replaced.starts_with('=') {
                    if require_valid_formulas && parse_formula(&replaced).is_err() {
                        report.skipped_invalid_formulas += 1;
                        continue;
                    }
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            raw_formula: Some(replaced),
                            value: CellValue::Blank,
                            style: existing.style,
                            is_spill_ghost: false,
                        },
                    );
                    need_recalc = true;
                } else {
                    let parsed =
                        xlsx6_grid::parse_formatted_input(&replaced, eng.locale, eng.date_system);
                    let next_val = match parsed.kind {
                        xlsx6_grid::ParsedInputKind::Blank => CellValue::Blank,
                        xlsx6_grid::ParsedInputKind::Formula => CellValue::Text(replaced),
                        _ => parsed.value,
                    };
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            raw_formula: None,
                            value: next_val,
                            style: existing.style,
                            is_spill_ghost: false,
                        },
                    );
                    need_recalc = true;
                }

                report.cells_modified += 1;
                report.replacements_made += cnt;
                report.modified_coords.push((sid, addr));
            }

            if need_recalc {
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(report)
        })
    }

    pub fn go_to_special(
        &self,
        sheet: impl IntoSheetSelector,
        scope_rect: Option<CellRect>,
        kind: GoToSpecialKind,
    ) -> Result<Vec<CellAddr>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let s_idx = sid.0 as usize;
        let sh = &self.sheets[s_idx];

        let effective_rect = match scope_rect {
            Some(r) => r,
            None => match sh.extent() {
                Some(ext) => CellRect {
                    min_row: 1,
                    min_col: 1,
                    max_row: ext.max_row.max(1),
                    max_col: ext.max_col.max(1),
                },
                None => CellRect::single(CellAddr { row: 1, col: 1 }),
            },
        };

        let mut out = Vec::new();
        match kind {
            GoToSpecialKind::LastCell => {
                let mut max_r = 1u32;
                let mut max_c = 1u16;
                if let Some(ext) = sh.extent() {
                    max_r = max_r.max(ext.max_row);
                    max_c = max_c.max(ext.max_col);
                }
                for m in &sh.merges {
                    max_r = max_r.max(m.max_row);
                    max_c = max_c.max(m.max_col);
                }
                for &(ns, addr) in self.editor_meta.cell_notes.keys() {
                    if ns == sid {
                        max_r = max_r.max(addr.row);
                        max_c = max_c.max(addr.col);
                    }
                }
                out.push(CellAddr {
                    row: max_r,
                    col: max_c,
                });
            }
            GoToSpecialKind::Blanks => {
                for r in effective_rect.min_row..=effective_rect.max_row {
                    for c in effective_rect.min_col..=effective_rect.max_col {
                        let addr = CellAddr { row: r, col: c };
                        if sh.get_value(addr).is_blank()
                            && sh
                                .get(addr)
                                .and_then(|sc| sc.raw_formula.as_ref())
                                .is_none()
                        {
                            out.push(addr);
                        }
                    }
                }
            }
            GoToSpecialKind::Constants(mask) => {
                for (r, cells) in sh.iter_all_rows() {
                    if r < effective_rect.min_row || r > effective_rect.max_row {
                        continue;
                    }
                    for (c, sc) in cells {
                        if c < effective_rect.min_col || c > effective_rect.max_col {
                            continue;
                        }
                        if sc.raw_formula.is_none()
                            && !sc.is_spill_ghost
                            && mask.matches_value(&sc.value)
                        {
                            out.push(CellAddr { row: r, col: c });
                        }
                    }
                }
            }
            GoToSpecialKind::Formulas(mask) => {
                for (r, cells) in sh.iter_all_rows() {
                    if r < effective_rect.min_row || r > effective_rect.max_row {
                        continue;
                    }
                    for (c, sc) in cells {
                        if c < effective_rect.min_col || c > effective_rect.max_col {
                            continue;
                        }
                        if sc.raw_formula.is_some() && mask.matches_value(&sc.value) {
                            out.push(CellAddr { row: r, col: c });
                        }
                    }
                }
            }
            GoToSpecialKind::Notes => {
                for &(ns, addr) in self.editor_meta.cell_notes.keys() {
                    if ns == sid && effective_rect.contains(addr) {
                        out.push(addr);
                    }
                }
            }
            GoToSpecialKind::ConditionalFormats => {
                for r in effective_rect.min_row..=effective_rect.max_row {
                    for c in effective_rect.min_col..=effective_rect.max_col {
                        let addr = CellAddr { row: r, col: c };
                        if sh
                            .conditional_formats
                            .iter()
                            .any(|b| b.sqref.0.iter().any(|rc| rc.contains(addr)))
                        {
                            out.push(addr);
                        }
                    }
                }
            }
            GoToSpecialKind::DataValidations => {
                if let Some(rules) = self.editor_meta.data_validations.get(&sid) {
                    for r in effective_rect.min_row..=effective_rect.max_row {
                        for c in effective_rect.min_col..=effective_rect.max_col {
                            let addr = CellAddr { row: r, col: c };
                            if rules
                                .iter()
                                .any(|rl| rl.sqref.0.iter().any(|rc| rc.contains(addr)))
                            {
                                out.push(addr);
                            }
                        }
                    }
                }
            }
            GoToSpecialKind::VisibleCellsOnly => {
                let hidden_cols: HashSet<u16> = sh
                    .col_widths
                    .iter()
                    .filter(|cw| cw.hidden || cw.width <= 0.0)
                    .flat_map(|cw| cw.min_col..=cw.max_col)
                    .collect();
                for r in effective_rect.min_row..=effective_rect.max_row {
                    if sh.is_row_hidden(r) {
                        continue;
                    }
                    for c in effective_rect.min_col..=effective_rect.max_col {
                        if !hidden_cols.contains(&c) {
                            out.push(CellAddr { row: r, col: c });
                        }
                    }
                }
            }
            GoToSpecialKind::MergedCells => {
                for r in effective_rect.min_row..=effective_rect.max_row {
                    for c in effective_rect.min_col..=effective_rect.max_col {
                        let addr = CellAddr { row: r, col: c };
                        if sh.merges.iter().any(|m| m.contains(addr)) {
                            out.push(addr);
                        }
                    }
                }
            }
            GoToSpecialKind::SpillRanges => {
                for (&anchor, &sp_rect) in &self.spill_rects {
                    if anchor.sheet() != sid {
                        continue;
                    }
                    for r in sp_rect.min_row.max(effective_rect.min_row)
                        ..=sp_rect.max_row.min(effective_rect.max_row)
                    {
                        for c in sp_rect.min_col.max(effective_rect.min_col)
                            ..=sp_rect.max_col.min(effective_rect.max_col)
                        {
                            out.push(CellAddr { row: r, col: c });
                        }
                    }
                }
                out.sort_by_key(|a| (a.row, a.col));
                out.dedup();
            }
            GoToSpecialKind::RowDifferences { comparison_col } => {
                for r in effective_rect.min_row..=effective_rect.max_row {
                    let ref_addr = CellAddr {
                        row: r,
                        col: comparison_col,
                    };
                    let ref_val = sh.get_value(ref_addr);
                    let ref_f = sh.get(ref_addr).and_then(|sc| sc.raw_formula.as_deref());
                    for c in effective_rect.min_col..=effective_rect.max_col {
                        if c == comparison_col {
                            continue;
                        }
                        let addr = CellAddr { row: r, col: c };
                        let cur_val = sh.get_value(addr);
                        let cur_f = sh.get(addr).and_then(|sc| sc.raw_formula.as_deref());
                        let differs = match (ref_f, cur_f) {
                            (Some(rf), Some(cf)) => {
                                rf != cf && !cell_values_equiv(&ref_val, &cur_val)
                            }
                            (None, None) => !cell_values_equiv(&ref_val, &cur_val),
                            _ => true,
                        };
                        if differs {
                            out.push(addr);
                        }
                    }
                }
            }
            GoToSpecialKind::ColumnDifferences { comparison_row } => {
                for c in effective_rect.min_col..=effective_rect.max_col {
                    let ref_addr = CellAddr {
                        row: comparison_row,
                        col: c,
                    };
                    let ref_val = sh.get_value(ref_addr);
                    let ref_f = sh.get(ref_addr).and_then(|sc| sc.raw_formula.as_deref());
                    for r in effective_rect.min_row..=effective_rect.max_row {
                        if r == comparison_row {
                            continue;
                        }
                        let addr = CellAddr { row: r, col: c };
                        let cur_val = sh.get_value(addr);
                        let cur_f = sh.get(addr).and_then(|sc| sc.raw_formula.as_deref());
                        let differs = match (ref_f, cur_f) {
                            (Some(rf), Some(cf)) => {
                                rf != cf && !cell_values_equiv(&ref_val, &cur_val)
                            }
                            (None, None) => !cell_values_equiv(&ref_val, &cur_val),
                            _ => true,
                        };
                        if differs {
                            out.push(addr);
                        }
                    }
                }
            }
        }
        let _ = CalcError::Value;
        Ok(out)
    }
}

fn cell_values_equiv(a: &CellValue, b: &CellValue) -> bool {
    match (a, b) {
        (CellValue::Blank, CellValue::Blank) => true,
        (CellValue::Number(x), CellValue::Number(y)) => (x - y).abs() <= 1e-11 * x.abs().max(1.0),
        (CellValue::Text(x), CellValue::Text(y)) => x.eq_ignore_ascii_case(y),
        (CellValue::Bool(x), CellValue::Bool(y)) => x == y,
        (CellValue::Error(x), CellValue::Error(y)) => x == y,
        _ => false,
    }
}
