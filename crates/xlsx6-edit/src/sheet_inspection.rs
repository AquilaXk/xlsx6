//! Sheet inspection & metadata APIs:
//! - Error-checking rules engine covering 11 formula error rules + 3 non-error rules
//!   (`InconsistentFormula`, `NumberStoredAsText`, `FormulaOmitsAdjacentCells`), filtered
//!   through standard ECMA-376 `<ignoredErrors>`.
//! - Watch-window evaluation helper backed by `<extLst>` round-trip.
//! - Bounded step-by-step formula evaluation trace API with cell drill-down and cycle guard.
//! - OMML `<a14:m>` equation extraction and preservation over DrawingML parts.

use std::collections::{BTreeMap, HashSet};

use xlsx6_formula::{
    evaluate_cell_in_workbook, parse_formula, stringify_formula_a1, stringify_formula_r1c1, Expr,
    QueryPlanContext, SheetQual, WorkbookView,
};
use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, SheetId, StoredCell};

use crate::ooxml_standard_parts::IgnoredErrorEntry;
use crate::{EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

/// Fail-Closed cap on findings returned by [`WorkbookEngine::inspect_sheet_errors`].
pub const MAX_ERROR_CHECK_FINDINGS: usize = 4_096;
/// Fail-Closed cap on cells scanned per sheet during error checking.
pub const MAX_INSPECTED_CELLS: usize = 200_000;
/// Fail-Closed cap on formula source length accepted by [`WorkbookEngine::trace_formula_evaluation`].
pub const MAX_TRACE_FORMULA_CHARS: usize = 8_192;
/// Fail-Closed cap on AST recursion depth during formula evaluation trace.
pub const MAX_TRACE_DEPTH: usize = 64;
/// Fail-Closed cap on AST nodes visited during formula evaluation trace.
pub const MAX_TRACE_NODES: usize = 1_024;
/// Fail-Closed cap on trace steps emitted for a single formula evaluation trace.
pub const MAX_TRACE_STEPS: usize = 256;
/// Fail-Closed cap on cross-cell drill-down depth during formula evaluation trace.
pub const MAX_TRACE_DRILL_DEPTH: usize = 8;
/// Fail-Closed cap on OMML `<a14:m>` equations extracted from a workbook.
pub const MAX_OMML_EQUATIONS: usize = 512;
/// Fail-Closed cap on individual OMML XML payload bytes (256 KiB).
pub const MAX_OMML_XML_BYTES: usize = 256 * 1024;

/// Classification of the 11 formula error rules + 3 non-error worksheet inspection rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorCheckRuleKind {
    // 11 standard formula error rules
    DivZero,
    NotAvailable,
    Name,
    Null,
    Num,
    Ref,
    Value,
    Spill,
    Calc,
    Blocked,
    Connect,
    // 3 non-error inspection rules
    InconsistentFormula,
    NumberStoredAsText,
    FormulaOmitsAdjacentCells,
}

impl ErrorCheckRuleKind {
    /// Maps a [`CalcError`] to its corresponding error-checking rule.
    pub fn from_calc_error(err: CalcError) -> Self {
        match err {
            CalcError::DivZero => Self::DivZero,
            CalcError::NotAvailable => Self::NotAvailable,
            CalcError::Name => Self::Name,
            CalcError::Null => Self::Null,
            CalcError::Num => Self::Num,
            CalcError::Ref => Self::Ref,
            CalcError::Value => Self::Value,
            CalcError::Spill => Self::Spill,
            CalcError::Calc | CalcError::Cycle => Self::Calc,
            CalcError::Blocked => Self::Blocked,
            CalcError::Connect => Self::Connect,
            _ => Self::Value,
        }
    }

    /// Returns `true` if `entry` suppresses this rule at `addr`.
    pub fn is_ignored_by(self, entry: &IgnoredErrorEntry, addr: CellAddr) -> bool {
        if !entry.sqref.contains(addr) {
            return false;
        }
        match self {
            Self::DivZero
            | Self::NotAvailable
            | Self::Name
            | Self::Null
            | Self::Num
            | Self::Ref
            | Self::Value
            | Self::Spill
            | Self::Calc
            | Self::Blocked
            | Self::Connect => entry.eval_error,
            Self::NumberStoredAsText => entry.number_stored_as_text,
            Self::InconsistentFormula => entry.formula,
            Self::FormulaOmitsAdjacentCells => entry.formula_range,
        }
    }
}

/// Single diagnostic finding emitted by [`WorkbookEngine::inspect_sheet_errors`].
#[derive(Debug, Clone, PartialEq)]
pub struct SheetErrorCheckFinding {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub rule: ErrorCheckRuleKind,
    pub message: String,
}

/// Live evaluated snapshot of a [`crate::WatchWindowEntry`].
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedWatchEntry {
    pub sheet_name: String,
    pub addr: CellAddr,
    pub defined_name: Option<String>,
    pub formula: Option<String>,
    pub value: CellValue,
}

/// Single bottom-up step recorded by [`WorkbookEngine::trace_formula_evaluation`].
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaEvalStep {
    pub step_index: usize,
    pub sub_expression: String,
    pub evaluated_value: CellValue,
    pub drill_down: Option<Vec<FormulaEvalStep>>,
}

/// Complete bounded step-by-step evaluation trace for a single formula cell.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaEvalTrace {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub formula: String,
    pub final_value: CellValue,
    pub steps: Vec<FormulaEvalStep>,
    pub truncated: bool,
}

/// Preserved OMML math equation (`<a14:m>...</a14:m>`) extracted from a DrawingML part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmmlEquationSpec {
    pub part_path: String,
    pub index: usize,
    pub raw_xml: String,
}

/// Extracts bounded `<a14:m>...</a14:m>` OMML math blocks from preserved OOXML drawing parts.
pub fn extract_omml_equations_from_parts(
    parts: &BTreeMap<String, Vec<u8>>,
) -> Vec<OmmlEquationSpec> {
    let mut out = Vec::new();
    for (path, bytes) in parts {
        if out.len() >= MAX_OMML_EQUATIONS {
            break;
        }
        let lower = path.to_ascii_lowercase();
        if !lower.starts_with("xl/drawings/") || !lower.ends_with(".xml") {
            continue;
        }
        let Ok(xml) = std::str::from_utf8(bytes) else {
            continue;
        };
        let mut cursor = 0usize;
        let mut idx = 0usize;
        while out.len() < MAX_OMML_EQUATIONS {
            let Some(rel_start) = xml[cursor..].find("<a14:m") else {
                break;
            };
            let start = cursor + rel_start;
            let after_tag = &xml[start + "<a14:m".len()..];
            // Ensure exact tag name match (`<a14:m>` or `<a14:m ...>`)
            let valid_delim = after_tag
                .as_bytes()
                .first()
                .is_some_and(|&b| b == b'>' || b == b' ' || b == b'/' || b == b'\t' || b == b'\n');
            if !valid_delim {
                cursor = start + "<a14:m".len();
                continue;
            }
            let Some(rel_end) = xml[start..].find("</a14:m>") else {
                break;
            };
            let end = start + rel_end + "</a14:m>".len();
            if end - start <= MAX_OMML_XML_BYTES {
                out.push(OmmlEquationSpec {
                    part_path: path.clone(),
                    index: idx,
                    raw_xml: xml[start..end].to_owned(),
                });
                idx += 1;
            }
            cursor = end;
        }
    }
    out
}

fn is_numeric_text(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 64 {
        return false;
    }
    t.parse::<f64>().is_ok_and(f64::is_finite)
}

fn cell_r1c1_signature(cell: &StoredCell, anchor: CellAddr) -> Option<String> {
    let f = cell.raw_formula.as_deref()?;
    let ast = parse_formula(f).ok()?;
    Some(stringify_formula_r1c1(&ast, anchor))
}

fn formula_omits_adjacent_numeric(
    engine: &WorkbookEngine,
    sid: SheetId,
    expr: &Expr,
) -> Option<CellRect> {
    match expr {
        Expr::Call(fn_name, args) => {
            let up = fn_name.to_ascii_uppercase();
            if matches!(
                up.as_str(),
                "SUM" | "AVERAGE" | "COUNT" | "COUNTA" | "MIN" | "MAX"
            ) {
                for arg in args {
                    if let Expr::Range(qual, a1, a2) = arg {
                        let target_sid = match qual {
                            SheetQual::Local => sid,
                            SheetQual::Named(s) => engine.sheet_id_by_name(s).unwrap_or(sid),
                        };
                        let rect = CellRect {
                            min_row: a1.addr.row.min(a2.addr.row),
                            max_row: a1.addr.row.max(a2.addr.row),
                            min_col: a1.addr.col.min(a2.addr.col),
                            max_col: a1.addr.col.max(a2.addr.col),
                        };
                        if let Some(sh) = engine.sheet(target_sid) {
                            // Vertical range (single column, height >= 2): check cell directly above / below
                            if rect.min_col == rect.max_col && rect.max_row > rect.min_row {
                                let c = rect.min_col;
                                if rect.min_row > 1
                                    && matches!(
                                        sh.get_value(CellAddr {
                                            row: rect.min_row - 1,
                                            col: c,
                                        }),
                                        CellValue::Number(_)
                                    )
                                {
                                    return Some(rect);
                                }
                                if matches!(
                                    sh.get_value(CellAddr {
                                        row: rect.max_row.saturating_add(1),
                                        col: c,
                                    }),
                                    CellValue::Number(_)
                                ) {
                                    return Some(rect);
                                }
                            }
                            // Horizontal range (single row, width >= 2): check cell directly left / right
                            if rect.min_row == rect.max_row && rect.max_col > rect.min_col {
                                let r = rect.min_row;
                                if rect.min_col > 1
                                    && matches!(
                                        sh.get_value(CellAddr {
                                            row: r,
                                            col: rect.min_col - 1,
                                        }),
                                        CellValue::Number(_)
                                    )
                                {
                                    return Some(rect);
                                }
                                if matches!(
                                    sh.get_value(CellAddr {
                                        row: r,
                                        col: rect.max_col.saturating_add(1),
                                    }),
                                    CellValue::Number(_)
                                ) {
                                    return Some(rect);
                                }
                            }
                        }
                    }
                }
            }
            for arg in args {
                if let Some(r) = formula_omits_adjacent_numeric(engine, sid, arg) {
                    return Some(r);
                }
            }
            None
        }
        Expr::Binary(_, l, r) => formula_omits_adjacent_numeric(engine, sid, l)
            .or_else(|| formula_omits_adjacent_numeric(engine, sid, r)),
        Expr::Paren(inner)
        | Expr::UnaryNeg(inner)
        | Expr::UnaryPlus(inner)
        | Expr::Percent(inner) => formula_omits_adjacent_numeric(engine, sid, inner),
        _ => None,
    }
}

struct TraceState {
    steps: Vec<FormulaEvalStep>,
    nodes_visited: usize,
    truncated: bool,
    active_cells: HashSet<(SheetId, CellAddr)>,
}

fn trace_expr_node(
    engine: &WorkbookEngine,
    sid: SheetId,
    caller: CellAddr,
    expr: &Expr,
    depth: usize,
    drill_left: usize,
    state: &mut TraceState,
) {
    if state.truncated
        || depth > MAX_TRACE_DEPTH
        || state.nodes_visited >= MAX_TRACE_NODES
        || state.steps.len() >= MAX_TRACE_STEPS
    {
        state.truncated = true;
        return;
    }
    state.nodes_visited += 1;

    match expr {
        Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::ErrorLit(_) | Expr::Omitted => {}
        Expr::Paren(inner) => {
            trace_expr_node(engine, sid, caller, inner, depth + 1, drill_left, state);
        }
        Expr::UnaryNeg(inner)
        | Expr::UnaryPlus(inner)
        | Expr::Percent(inner)
        | Expr::ImplicitIntersect(inner) => {
            trace_expr_node(engine, sid, caller, inner, depth + 1, drill_left, state);
            record_step(engine, sid, caller, expr, None, state);
        }
        Expr::Binary(_, lhs, rhs) => {
            trace_expr_node(engine, sid, caller, lhs, depth + 1, drill_left, state);
            trace_expr_node(engine, sid, caller, rhs, depth + 1, drill_left, state);
            record_step(engine, sid, caller, expr, None, state);
        }
        Expr::Call(_, args) => {
            for arg in args {
                trace_expr_node(engine, sid, caller, arg, depth + 1, drill_left, state);
            }
            record_step(engine, sid, caller, expr, None, state);
        }
        Expr::Cell(qual, anchor) => {
            let target_sid = match qual {
                SheetQual::Local => sid,
                SheetQual::Named(s) => engine.sheet_id_by_name(s).unwrap_or(sid),
            };
            let target_addr = anchor.addr;
            let mut drill_steps = None;
            if drill_left > 0
                && !state.active_cells.contains(&(target_sid, target_addr))
                && state.steps.len() < MAX_TRACE_STEPS
            {
                if let Some(f) = engine
                    .sheet(target_sid)
                    .and_then(|s| s.get(target_addr))
                    .and_then(|c| c.raw_formula.as_deref())
                {
                    if f.len() <= MAX_TRACE_FORMULA_CHARS {
                        if let Ok(sub_ast) = parse_formula(f) {
                            state.active_cells.insert((target_sid, target_addr));
                            let mut sub_state = TraceState {
                                steps: Vec::new(),
                                nodes_visited: state.nodes_visited,
                                truncated: false,
                                active_cells: state.active_cells.clone(),
                            };
                            trace_expr_node(
                                engine,
                                target_sid,
                                target_addr,
                                &sub_ast,
                                0,
                                drill_left - 1,
                                &mut sub_state,
                            );
                            state.nodes_visited = sub_state.nodes_visited;
                            state.truncated |= sub_state.truncated;
                            state.active_cells.remove(&(target_sid, target_addr));
                            if !sub_state.steps.is_empty() {
                                drill_steps = Some(sub_state.steps);
                            }
                        }
                    }
                }
            }
            record_step(engine, sid, caller, expr, drill_steps, state);
        }
        _ => {
            record_step(engine, sid, caller, expr, None, state);
        }
    }
}

fn record_step(
    engine: &WorkbookEngine,
    sid: SheetId,
    caller: CellAddr,
    expr: &Expr,
    drill_down: Option<Vec<FormulaEvalStep>>,
    state: &mut TraceState,
) {
    if state.steps.len() >= MAX_TRACE_STEPS {
        state.truncated = true;
        return;
    }
    let mut plan = QueryPlanContext::new();
    let val = evaluate_cell_in_workbook(expr, sid, caller, engine, &mut plan).into_scalar();
    let idx = state.steps.len();
    state.steps.push(FormulaEvalStep {
        step_index: idx,
        sub_expression: stringify_formula_a1(expr),
        evaluated_value: val,
        drill_down,
    });
}

impl WorkbookEngine {
    /// Runs the 11-error + 3-non-error worksheet inspection rules over `sheet`, automatically
    /// suppressing any findings covered by `<ignoredErrors>`.
    pub fn inspect_sheet_errors(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<Vec<SheetErrorCheckFinding>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let Some(sh) = self.sheets.get(sid.0 as usize) else {
            return Ok(Vec::new());
        };
        let ignored = self.ignored_errors(sid).unwrap_or(&[]);
        let is_suppressed = |addr: CellAddr, rule: ErrorCheckRuleKind| -> bool {
            ignored.iter().any(|e| rule.is_ignored_by(e, addr))
        };

        let mut findings = Vec::new();
        let mut scanned = 0usize;

        'scan: for (row, cols) in sh.iter_all_rows() {
            for (col, cell) in cols {
                if scanned >= MAX_INSPECTED_CELLS || findings.len() >= MAX_ERROR_CHECK_FINDINGS {
                    break 'scan;
                }
                let addr = CellAddr { row, col };
                scanned += 1;

                // 1. 11 formula error rules
                if let CellValue::Error(err) = cell.value {
                    let rule = ErrorCheckRuleKind::from_calc_error(err);
                    if !is_suppressed(addr, rule) {
                        findings.push(SheetErrorCheckFinding {
                            sheet: sid,
                            addr,
                            rule,
                            message: format!(
                                "cell {} evaluates to {}",
                                addr.to_a1(),
                                err.as_excel_str()
                            ),
                        });
                    }
                    continue;
                }

                // 2. Non-error rule: Number stored as text
                if cell.raw_formula.is_none() {
                    if let CellValue::Text(ref txt) = cell.value {
                        if is_numeric_text(txt)
                            && !is_suppressed(addr, ErrorCheckRuleKind::NumberStoredAsText)
                        {
                            findings.push(SheetErrorCheckFinding {
                                sheet: sid,
                                addr,
                                rule: ErrorCheckRuleKind::NumberStoredAsText,
                                message: format!("number stored as text in {}", addr.to_a1()),
                            });
                        }
                    }
                    continue;
                }

                // 3. Non-error rule: Inconsistent formula compared with immediate neighbors
                if let Some(sig) = cell_r1c1_signature(cell, addr) {
                    let mut inconsistent = false;
                    if addr.row > 1 {
                        let up = CellAddr {
                            row: addr.row - 1,
                            col: addr.col,
                        };
                        let dn = CellAddr {
                            row: addr.row.saturating_add(1),
                            col: addr.col,
                        };
                        if let (Some(u_sig), Some(d_sig)) = (
                            sh.get(up).and_then(|c| cell_r1c1_signature(c, up)),
                            sh.get(dn).and_then(|c| cell_r1c1_signature(c, dn)),
                        ) {
                            if u_sig == d_sig && sig != u_sig {
                                inconsistent = true;
                            }
                        }
                    }
                    if !inconsistent && addr.col > 1 {
                        let lt = CellAddr {
                            row: addr.row,
                            col: addr.col - 1,
                        };
                        let rt = CellAddr {
                            row: addr.row,
                            col: addr.col.saturating_add(1),
                        };
                        if let (Some(l_sig), Some(r_sig)) = (
                            sh.get(lt).and_then(|c| cell_r1c1_signature(c, lt)),
                            sh.get(rt).and_then(|c| cell_r1c1_signature(c, rt)),
                        ) {
                            if l_sig == r_sig && sig != l_sig {
                                inconsistent = true;
                            }
                        }
                    }
                    if inconsistent && !is_suppressed(addr, ErrorCheckRuleKind::InconsistentFormula)
                    {
                        findings.push(SheetErrorCheckFinding {
                            sheet: sid,
                            addr,
                            rule: ErrorCheckRuleKind::InconsistentFormula,
                            message: format!(
                                "formula in {} differs from adjacent formula pattern",
                                addr.to_a1()
                            ),
                        });
                    }
                }

                // 4. Non-error rule: Formula omits adjacent numeric cells
                if let Some(raw_f) = cell.raw_formula.as_deref() {
                    if let Ok(ast) = parse_formula(raw_f) {
                        if let Some(rect) = formula_omits_adjacent_numeric(self, sid, &ast) {
                            if !is_suppressed(addr, ErrorCheckRuleKind::FormulaOmitsAdjacentCells) {
                                findings.push(SheetErrorCheckFinding {
                                    sheet: sid,
                                    addr,
                                    rule: ErrorCheckRuleKind::FormulaOmitsAdjacentCells,
                                    message: format!(
                                        "formula in {} over {} omits adjacent numeric cell",
                                        addr.to_a1(),
                                        rect.to_a1_range()
                                    ),
                                });
                            }
                        }
                    }
                }
            }
        }

        Ok(findings)
    }

    /// Evaluates every watch-window entry currently registered on the workbook.
    pub fn evaluate_watch_entries(&self) -> Vec<EvaluatedWatchEntry> {
        let mut out = Vec::with_capacity(self.watch_entries().len());
        for w in self.watch_entries() {
            let sid_opt = self.sheet_id_by_name(&w.sheet_name);
            let (formula, value, defined_name) = match sid_opt {
                Some(sid) => {
                    let cell = self.sheets[sid.0 as usize].get(w.addr);
                    let f = cell.and_then(|c| c.raw_formula.clone());
                    let v = cell.map(|c| c.value.clone()).unwrap_or(CellValue::Blank);
                    let dn = self
                        .defined_name_records()
                        .iter()
                        .find(|rec| {
                            self.resolve_defined_name_in_sheet(sid, &rec.name)
                                .is_some_and(|(dsid, rect)| dsid == sid && rect.contains(w.addr))
                        })
                        .map(|rec| rec.name.clone());
                    (f, v, dn)
                }
                None => (None, CellValue::Error(CalcError::Ref), None),
            };
            out.push(EvaluatedWatchEntry {
                sheet_name: w.sheet_name.clone(),
                addr: w.addr,
                defined_name,
                formula,
                value,
            });
        }
        out
    }

    /// Produces a bounded bottom-up step-by-step evaluation trace for the formula in `(sheet, coord)`.
    pub fn trace_formula_evaluation(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
        max_drill_depth: usize,
    ) -> Result<FormulaEvalTrace, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let cell = self.sheets.get(sid.0 as usize).and_then(|s| s.get(addr));
        let Some(raw_formula) = cell.and_then(|c| c.raw_formula.as_deref()) else {
            return Err(EngineError::InvalidActionPayload(format!(
                "cell {} does not contain a formula",
                addr.to_a1()
            )));
        };
        if raw_formula.len() > MAX_TRACE_FORMULA_CHARS {
            return Err(EngineError::InvalidActionPayload(format!(
                "formula length exceeds Fail-Closed trace cap ({MAX_TRACE_FORMULA_CHARS})"
            )));
        }
        let ast = parse_formula(raw_formula).map_err(|e| {
            EngineError::InvalidActionPayload(format!("cannot parse formula for trace: {e:?}"))
        })?;
        let drill = max_drill_depth.min(MAX_TRACE_DRILL_DEPTH);
        let mut active = HashSet::new();
        active.insert((sid, addr));
        let mut state = TraceState {
            steps: Vec::new(),
            nodes_visited: 0,
            truncated: false,
            active_cells: active,
        };
        trace_expr_node(self, sid, addr, &ast, 0, drill, &mut state);
        let mut plan = QueryPlanContext::new();
        let final_value = evaluate_cell_in_workbook(&ast, sid, addr, self, &mut plan).into_scalar();
        Ok(FormulaEvalTrace {
            sheet: sid,
            addr,
            formula: raw_formula.to_owned(),
            final_value,
            steps: state.steps,
            truncated: state.truncated,
        })
    }

    /// Returns all OMML math equations (`<a14:m>...</a14:m>`) preserved in DrawingML parts.
    pub fn omml_equations(&self) -> Vec<OmmlEquationSpec> {
        extract_omml_equations_from_parts(&self.preserved_parts)
    }

    /// Attaches or replaces a raw preserved OOXML part (such as a DrawingML part containing
    /// `<a14:m>` OMML equations) for verbatim round-trip preservation.
    pub fn set_preserved_ooxml_part(&mut self, part_path: impl Into<String>, bytes: Vec<u8>) {
        self.preserved_parts.insert(part_path.into(), bytes);
    }
}
