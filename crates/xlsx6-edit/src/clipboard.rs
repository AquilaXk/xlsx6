use xlsx6_formula::{parse_formula, stringify_formula_a1, translate_expr_copy};
use xlsx6_grid::{
    parse_formatted_input, BorderSpec, CalcError, CellAddr, CellRect, CellValue, ParsedInputKind,
    SheetId, StoredCell, Style, StyleId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Content subset transferred by a Paste Special operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PasteMode {
    All,
    ValuesOnly,
    FormulasOnly,
    FormatsOnly,
    ColumnWidthsOnly,
    AllExceptBorders,
    ValuesAndNumberFormats,
    FormulasAndNumberFormats,
}

/// Arithmetic operation combined with existing numeric target cells during Paste Special.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PasteMathOp {
    None,
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// Configuration for `WorkbookEngine::paste_clipboard` (mode, math op, skip blanks, transpose).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PasteSpecialOptions {
    pub mode: PasteMode,
    pub math_op: PasteMathOp,
    pub skip_blanks: bool,
    pub transpose: bool,
}

impl PasteSpecialOptions {
    /// Returns default Paste Special options (`PasteMode::All`, no math op).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the paste content mode.
    pub fn with_mode(mut self, mode: PasteMode) -> Self {
        self.mode = mode;
        self
    }

    /// Sets the arithmetic operation applied against target cells.
    pub fn with_math_op(mut self, math_op: PasteMathOp) -> Self {
        self.math_op = math_op;
        self
    }

    /// Controls whether blank source cells skip overwriting target cells.
    pub fn with_skip_blanks(mut self, skip_blanks: bool) -> Self {
        self.skip_blanks = skip_blanks;
        self
    }

    /// Controls whether pasted rows and columns are transposed.
    pub fn with_transpose(mut self, transpose: bool) -> Self {
        self.transpose = transpose;
        self
    }
}

impl Default for PasteSpecialOptions {
    fn default() -> Self {
        Self {
            mode: PasteMode::All,
            math_op: PasteMathOp::None,
            skip_blanks: false,
            transpose: false,
        }
    }
}

/// Single relative cell snapshot captured inside a `ClipboardPayload`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipboardCell {
    pub d_row: u32,
    pub d_col: u16,
    pub raw_formula: Option<String>,
    pub value: CellValue,
    pub style: Style,
    pub formatted_text: String,
}

/// In-memory clipboard buffer storing copied cells, column widths, merges, and source coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipboardPayload {
    pub source_sheet: SheetId,
    pub source_sheet_name: String,
    pub source_rect: CellRect,
    pub rows: u32,
    pub cols: u16,
    pub cells: Vec<ClipboardCell>,
    pub relative_merges: Vec<(u32, u16, u32, u16)>,
    pub col_widths: Vec<f64>,
    pub row_heights: Vec<Option<f64>>,
}

/// Parses RFC 4180 delimited text (such as TSV or CSV) into a 2D table of field strings.
pub fn parse_rfc4180_delimited(input: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    cur_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur_field.push(ch);
            }
        } else if ch == '"' && cur_field.is_empty() {
            in_quotes = true;
        } else if ch == delimiter {
            cur_row.push(std::mem::take(&mut cur_field));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            cur_row.push(std::mem::take(&mut cur_field));
            rows.push(std::mem::take(&mut cur_row));
        } else if ch == '\n' {
            cur_row.push(std::mem::take(&mut cur_field));
            rows.push(std::mem::take(&mut cur_row));
        } else {
            cur_field.push(ch);
        }
    }
    if !cur_field.is_empty() || !cur_row.is_empty() {
        cur_row.push(cur_field);
        rows.push(cur_row);
    }
    rows
}

/// Serializes a 2D table of field strings into RFC 4180 delimited text.
pub fn encode_rfc4180_delimited(grid: &[Vec<String>], delimiter: char) -> String {
    let mut out = String::new();
    for (r_idx, row) in grid.iter().enumerate() {
        if r_idx > 0 {
            out.push('\n');
        }
        for (c_idx, field) in row.iter().enumerate() {
            if c_idx > 0 {
                out.push(delimiter);
            }
            let needs_quote = field.contains(delimiter)
                || field.contains('"')
                || field.contains('\n')
                || field.contains('\r');
            if needs_quote {
                out.push('"');
                for ch in field.chars() {
                    if ch == '"' {
                        out.push_str("\"\"");
                    } else {
                        out.push(ch);
                    }
                }
                out.push('"');
            } else {
                out.push_str(field);
            }
        }
    }
    out
}

fn apply_paste_math_op(dst_val: &CellValue, src_val: &CellValue, op: PasteMathOp) -> CellValue {
    if op == PasteMathOp::None {
        return src_val.clone();
    }
    let lhs = match dst_val {
        CellValue::Number(n) if n.is_finite() => *n,
        CellValue::Blank => 0.0,
        _ => return dst_val.clone(),
    };
    let rhs = match src_val {
        CellValue::Number(n) if n.is_finite() => *n,
        CellValue::Blank => return dst_val.clone(),
        _ => return dst_val.clone(),
    };
    match op {
        PasteMathOp::None => src_val.clone(),
        PasteMathOp::Add => CellValue::Number(lhs + rhs),
        PasteMathOp::Subtract => CellValue::Number(lhs - rhs),
        PasteMathOp::Multiply => CellValue::Number(lhs * rhs),
        PasteMathOp::Divide => {
            if rhs == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                CellValue::Number(lhs / rhs)
            }
        }
    }
}

impl WorkbookEngine {
    /// Copies values, formulas, styles, merges, and column widths in `rect` into a `ClipboardPayload`.
    pub fn copy_range_to_clipboard(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<ClipboardPayload, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let s_idx = sid.0 as usize;
        let sh = &self.sheets[s_idx];
        let rows = rect.max_row - rect.min_row + 1;
        let cols = rect.max_col - rect.min_col + 1;

        let mut cells = Vec::with_capacity((rows as usize) * (cols as usize));
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                let stored = sh.get(addr);
                let val = sh.get_value(addr);
                let rf = stored.and_then(|sc| {
                    if sc.is_spill_ghost {
                        None
                    } else {
                        sc.raw_formula.clone()
                    }
                });
                let st = self.resolve_cascaded_cell_style(sid, addr)?;
                let fmt_text = self.get_formatted_cell(sid, addr)?.text;
                cells.push(ClipboardCell {
                    d_row: r - rect.min_row,
                    d_col: c - rect.min_col,
                    raw_formula: rf,
                    value: val,
                    style: st,
                    formatted_text: fmt_text,
                });
            }
        }

        let mut relative_merges = Vec::new();
        for m in &sh.merges {
            if m.min_row >= rect.min_row
                && m.max_row <= rect.max_row
                && m.min_col >= rect.min_col
                && m.max_col <= rect.max_col
            {
                relative_merges.push((
                    m.min_row - rect.min_row,
                    m.min_col - rect.min_col,
                    m.max_row - rect.min_row,
                    m.max_col - rect.min_col,
                ));
            }
        }

        let def_w = sh.default_col_width.unwrap_or(11.5);
        let mut col_widths = Vec::with_capacity(cols as usize);
        for c in rect.min_col..=rect.max_col {
            let w = sh
                .col_widths
                .iter()
                .find(|sp| c >= sp.min_col && c <= sp.max_col)
                .map(|sp| sp.width)
                .unwrap_or(def_w);
            col_widths.push(w);
        }

        let mut row_heights = Vec::with_capacity(rows as usize);
        for r in rect.min_row..=rect.max_row {
            row_heights.push(sh.row_props.get(&r).and_then(|p| p.height));
        }

        Ok(ClipboardPayload {
            source_sheet: sid,
            source_sheet_name: sh.name.clone(),
            source_rect: rect,
            rows,
            cols,
            cells,
            relative_merges,
            col_widths,
            row_heights,
        })
    }

    /// Pastes a `ClipboardPayload` at `(dest_sheet, dest_top_left)` using `options` and returns the destination rectangle.
    pub fn paste_clipboard(
        &mut self,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
        payload: &ClipboardPayload,
        options: PasteSpecialOptions,
    ) -> Result<CellRect, EngineError> {
        let dst_sid = dest_sheet.resolve_sheet(self)?;
        let out_rows = if options.transpose {
            payload.cols as u32
        } else {
            payload.rows
        };
        let out_cols = if options.transpose {
            payload.rows as u16
        } else {
            payload.cols
        };
        let max_r = dest_top_left.row.saturating_add(out_rows.saturating_sub(1));
        let max_c = dest_top_left.col.saturating_add(out_cols.saturating_sub(1));
        let _ = CellAddr::new(max_r.min(EXCEL_MAX_ROWS), max_c.min(EXCEL_MAX_COLS))?;
        if max_r > EXCEL_MAX_ROWS || max_c > EXCEL_MAX_COLS {
            return Err(EngineError::Grid(
                CellAddr::new(EXCEL_MAX_ROWS + 1, 1).unwrap_err(),
            ));
        }
        let pasted_rect = CellRect {
            min_row: dest_top_left.row,
            min_col: dest_top_left.col,
            max_row: max_r,
            max_col: max_c,
        };

        self.run_checkpointed_edit(|eng| {
            let s_idx = dst_sid.0 as usize;
            if options.mode == PasteMode::ColumnWidthsOnly {
                for (i, &w) in payload.col_widths.iter().enumerate() {
                    let tc = dest_top_left.col + (i as u16);
                    if tc <= EXCEL_MAX_COLS {
                        eng.set_col_width(dst_sid, tc, tc, w);
                    }
                }
                return Ok(pasted_rect);
            }

            for item in &payload.cells {
                let (tr_off, tc_off) = if options.transpose {
                    (item.d_col as u32, item.d_row as u16)
                } else {
                    (item.d_row, item.d_col)
                };
                let target_addr = CellAddr {
                    row: dest_top_left.row + tr_off,
                    col: dest_top_left.col + tc_off,
                };

                let src_is_blank = item.raw_formula.is_none() && item.value.is_blank();
                if options.skip_blanks && src_is_blank {
                    continue;
                }

                let src_orig_addr = CellAddr {
                    row: payload.source_rect.min_row + item.d_row,
                    col: payload.source_rect.min_col + item.d_col,
                };
                let shift_r = (target_addr.row as i64) - (src_orig_addr.row as i64);
                let shift_c = (target_addr.col as i64) - (src_orig_addr.col as i64);

                let cur_cell = eng.sheets[s_idx]
                    .get(target_addr)
                    .cloned()
                    .unwrap_or_default();
                let mut next_cell = cur_cell.clone();

                let copy_formula = matches!(
                    options.mode,
                    PasteMode::All
                        | PasteMode::AllExceptBorders
                        | PasteMode::FormulasOnly
                        | PasteMode::FormulasAndNumberFormats
                ) && options.math_op == PasteMathOp::None;

                let copy_value = matches!(
                    options.mode,
                    PasteMode::All
                        | PasteMode::AllExceptBorders
                        | PasteMode::ValuesOnly
                        | PasteMode::ValuesAndNumberFormats
                        | PasteMode::FormulasOnly
                        | PasteMode::FormulasAndNumberFormats
                );

                if copy_formula {
                    if let Some(ref rf) = item.raw_formula {
                        let shifted_rf = match parse_formula(rf) {
                            Ok(ast) => {
                                let moved = translate_expr_copy(&ast, shift_r, shift_c);
                                stringify_formula_a1(&moved)
                            }
                            Err(_) => rf.clone(),
                        };
                        next_cell.raw_formula = Some(shifted_rf);
                        next_cell.value = item.value.clone();
                    } else if copy_value {
                        next_cell.raw_formula = None;
                        next_cell.value =
                            apply_paste_math_op(&cur_cell.value, &item.value, options.math_op);
                    }
                } else if copy_value {
                    next_cell.raw_formula = None;
                    next_cell.value =
                        apply_paste_math_op(&cur_cell.value, &item.value, options.math_op);
                }

                match options.mode {
                    PasteMode::All | PasteMode::FormatsOnly => {
                        next_cell.style = eng.styles.intern_style(&item.style);
                    }
                    PasteMode::AllExceptBorders => {
                        let cur_st = eng.styles.resolve_style(cur_cell.style).unwrap_or_default();
                        let mut st = item.style.clone();
                        st.border = cur_st.border;
                        next_cell.style = eng.styles.intern_style(&st);
                    }
                    PasteMode::ValuesAndNumberFormats | PasteMode::FormulasAndNumberFormats => {
                        let mut st = eng.styles.resolve_style(cur_cell.style).unwrap_or_default();
                        st.num_fmt = item.style.num_fmt.clone();
                        next_cell.style = eng.styles.intern_style(&st);
                    }
                    PasteMode::ValuesOnly
                    | PasteMode::FormulasOnly
                    | PasteMode::ColumnWidthsOnly => {
                        let _ = BorderSpec::default();
                    }
                }
                next_cell.is_spill_ghost = false;
                eng.sheets[s_idx].set_cell(target_addr, next_cell);
            }

            if matches!(
                options.mode,
                PasteMode::All | PasteMode::FormatsOnly | PasteMode::AllExceptBorders
            ) {
                eng.sheets[s_idx]
                    .merges
                    .retain(|m| !m.intersects(pasted_rect));
                for &(r0, c0, r1, c1) in &payload.relative_merges {
                    let mr = if options.transpose {
                        CellRect {
                            min_row: dest_top_left.row + (c0 as u32),
                            min_col: dest_top_left.col + (r0 as u16),
                            max_row: dest_top_left.row + (c1 as u32),
                            max_col: dest_top_left.col + (r1 as u16),
                        }
                    } else {
                        CellRect {
                            min_row: dest_top_left.row + r0,
                            min_col: dest_top_left.col + c0,
                            max_row: dest_top_left.row + r1,
                            max_col: dest_top_left.col + c1,
                        }
                    };
                    eng.sheets[s_idx].add_merge(mr);
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(pasted_rect)
        })
    }

    /// Exports `rect` on `sheet` as an RFC 4180 delimited text string.
    pub fn export_range_delimited(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        delimiter: char,
        use_formatted_display: bool,
    ) -> Result<String, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let mut grid = Vec::with_capacity((rect.max_row - rect.min_row + 1) as usize);
        for r in rect.min_row..=rect.max_row {
            let mut row_vec = Vec::with_capacity((rect.max_col - rect.min_col + 1) as usize);
            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                if use_formatted_display {
                    row_vec.push(self.get_formatted_cell(sid, addr)?.text);
                } else {
                    let s = match sh.get_value(addr) {
                        CellValue::Blank => String::new(),
                        CellValue::Text(t) => t,
                        CellValue::Bool(b) => {
                            if b {
                                "TRUE".to_owned()
                            } else {
                                "FALSE".to_owned()
                            }
                        }
                        CellValue::Number(n) => format!("{}", n),
                        CellValue::Error(e) => e.as_excel_str().to_owned(),
                    };
                    row_vec.push(s);
                }
            }
            grid.push(row_vec);
        }
        Ok(encode_rfc4180_delimited(&grid, delimiter))
    }

    /// Parses RFC 4180 delimited text and writes it onto `sheet` starting at `top_left`.
    pub fn import_delimited_into_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        top_left: CellAddr,
        text: &str,
        delimiter: char,
    ) -> Result<CellRect, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let parsed_rows = parse_rfc4180_delimited(text, delimiter);
        if parsed_rows.is_empty() {
            return Ok(CellRect {
                min_row: top_left.row,
                min_col: top_left.col,
                max_row: top_left.row,
                max_col: top_left.col,
            });
        }
        let max_cols = parsed_rows
            .iter()
            .map(|r| r.len())
            .max()
            .unwrap_or(1)
            .max(1);
        let end_r = top_left.row.saturating_add((parsed_rows.len() - 1) as u32);
        let end_c = top_left.col.saturating_add((max_cols - 1) as u16);
        if end_r > EXCEL_MAX_ROWS || end_c > EXCEL_MAX_COLS {
            return Err(EngineError::Grid(
                CellAddr::new(EXCEL_MAX_ROWS + 1, 1).unwrap_err(),
            ));
        }

        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            let loc = eng.locale;
            let ds = eng.date_system;
            for (dr, row_fields) in parsed_rows.iter().enumerate() {
                for (dc, raw_str) in row_fields.iter().enumerate() {
                    let addr = CellAddr {
                        row: top_left.row + (dr as u32),
                        col: top_left.col + (dc as u16),
                    };
                    let parsed = parse_formatted_input(raw_str, loc, ds);
                    let cur_sid = eng.sheets[s_idx]
                        .get(addr)
                        .map(|c| c.style)
                        .unwrap_or(StyleId(0));
                    let new_sid = match parsed.inferred_num_fmt {
                        Some(ref code) if cur_sid == StyleId(0) => {
                            let st = Style {
                                num_fmt: Some(code.clone()),
                                ..Style::default()
                            };
                            eng.styles.intern_style(&st)
                        }
                        _ => cur_sid,
                    };
                    let cell = if parsed.kind == ParsedInputKind::Formula {
                        StoredCell {
                            raw_formula: Some(raw_str.trim().to_owned()),
                            value: CellValue::Blank,
                            style: new_sid,
                            is_spill_ghost: false,
                        }
                    } else {
                        StoredCell {
                            raw_formula: None,
                            value: parsed.value,
                            style: new_sid,
                            is_spill_ghost: false,
                        }
                    };
                    eng.sheets[s_idx].set_cell(addr, cell);
                }
            }
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(CellRect {
                min_row: top_left.row,
                min_col: top_left.col,
                max_row: end_r,
                max_col: end_c,
            })
        })
    }
}
