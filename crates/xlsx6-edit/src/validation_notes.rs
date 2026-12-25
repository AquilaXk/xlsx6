use xlsx6_formula::{
    evaluate_cell_with_mode, parse_formula, translate_expr_copy, FormulaEvalMode, QueryPlanContext,
};
use xlsx6_grid::{
    parse_formatted_input, CellAddr, CellIsOperator, CellRect, CellValue, SheetId, Sqref,
};

use crate::{EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

/// Data type category enforced by a worksheet data-validation rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataValidationKind {
    Any,
    Whole,
    Decimal,
    List,
    Date,
    Time,
    TextLength,
    Custom,
}

/// Alert severity shown when a candidate cell input violates a data-validation rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ValidationErrorStyle {
    #[default]
    Stop,
    Warning,
    Information,
}

/// Worksheet data-validation rule restricting values entered into `sqref`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataValidationRule {
    pub sqref: Sqref,
    pub kind: DataValidationKind,
    pub operator: CellIsOperator,
    pub formula1: Option<String>,
    pub formula2: Option<String>,
    pub allow_blank: bool,
    pub show_dropdown: bool,
    pub show_input_message: bool,
    pub show_error_message: bool,
    pub error_style: ValidationErrorStyle,
    pub prompt_title: Option<String>,
    pub prompt_body: Option<String>,
    pub error_title: Option<String>,
    pub error_body: Option<String>,
}

impl DataValidationRule {
    /// Creates a dropdown list validation rule sourced from a CSV literal or range formula.
    pub fn list(sqref: Sqref, csv_or_range: impl Into<String>) -> Self {
        Self {
            sqref,
            kind: DataValidationKind::List,
            operator: CellIsOperator::Between,
            formula1: Some(csv_or_range.into()),
            formula2: None,
            allow_blank: true,
            show_dropdown: true,
            show_input_message: true,
            show_error_message: true,
            error_style: ValidationErrorStyle::Stop,
            prompt_title: None,
            prompt_body: None,
            error_title: None,
            error_body: None,
        }
    }

    /// Creates a whole-number or decimal comparison validation rule.
    pub fn numeric_range(
        sqref: Sqref,
        whole_only: bool,
        operator: CellIsOperator,
        min_expr: impl Into<String>,
        max_expr: Option<String>,
    ) -> Self {
        Self {
            sqref,
            kind: if whole_only {
                DataValidationKind::Whole
            } else {
                DataValidationKind::Decimal
            },
            operator,
            formula1: Some(min_expr.into()),
            formula2: max_expr,
            allow_blank: true,
            show_dropdown: false,
            show_input_message: true,
            show_error_message: true,
            error_style: ValidationErrorStyle::Stop,
            prompt_title: None,
            prompt_body: None,
            error_title: None,
            error_body: None,
        }
    }

    /// Creates a custom boolean formula validation rule.
    pub fn custom_formula(sqref: Sqref, formula: impl Into<String>) -> Self {
        Self {
            sqref,
            kind: DataValidationKind::Custom,
            operator: CellIsOperator::Equal,
            formula1: Some(formula.into()),
            formula2: None,
            allow_blank: true,
            show_dropdown: false,
            show_input_message: true,
            show_error_message: true,
            error_style: ValidationErrorStyle::Stop,
            prompt_title: None,
            prompt_body: None,
            error_title: None,
            error_body: None,
        }
    }
}

/// Outcome of validating a candidate cell input against applicable data-validation rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationVerdict {
    Valid,
    Rejected {
        style: ValidationErrorStyle,
        title: Option<String>,
        message: Option<String>,
    },
}

impl ValidationVerdict {
    /// Returns `true` if the candidate input passed validation.
    pub fn is_valid(&self) -> bool {
        matches!(self, ValidationVerdict::Valid)
    }
}

/// Single reply entry inside a threaded cell note conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadedReply {
    pub author: String,
    pub text: String,
    pub created_utc_serial: f64,
}

/// Cell comment or threaded note attached to a worksheet coordinate.
#[derive(Debug, Clone, PartialEq)]
pub struct CellNote {
    pub author: String,
    pub text: String,
    pub created_utc_serial: f64,
    pub resolved: bool,
    pub replies: Vec<ThreadedReply>,
}

impl CellNote {
    /// Creates an unresolved plain-text `CellNote` with no replies.
    pub fn plain(author: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            author: author.into(),
            text: text.into(),
            created_utc_serial: 46159.0,
            resolved: false,
            replies: Vec::new(),
        }
    }
}

fn compare_f64_with_op(val: f64, op: CellIsOperator, b1: f64, b2_opt: Option<f64>) -> bool {
    match op {
        CellIsOperator::GreaterThan => val > b1,
        CellIsOperator::GreaterThanOrEqual => val >= b1,
        CellIsOperator::LessThan => val < b1,
        CellIsOperator::LessThanOrEqual => val <= b1,
        CellIsOperator::Equal => (val - b1).abs() <= 1e-11 * val.abs().max(1.0),
        CellIsOperator::NotEqual => (val - b1).abs() > 1e-11 * val.abs().max(1.0),
        CellIsOperator::Between | CellIsOperator::NotBetween => {
            let b2 = match b2_opt {
                Some(v) => v,
                None => return false,
            };
            let lo = b1.min(b2);
            let hi = b1.max(b2);
            let inside = val >= lo && val <= hi;
            if op == CellIsOperator::Between {
                inside
            } else {
                !inside
            }
        }
    }
}

impl WorkbookEngine {
    /// Adds a `DataValidationRule` to `sheet`.
    pub fn add_data_validation(
        &mut self,
        sheet: impl IntoSheetSelector,
        rule: DataValidationRule,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta
                .data_validations
                .entry(sid)
                .or_default()
                .push(rule);
            Ok(())
        })
    }

    /// Removes or trims data-validation rules intersecting `rect` and returns the affected count.
    pub fn clear_data_validations_in_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<usize, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let list = match eng.editor_meta.data_validations.get_mut(&sid) {
                Some(v) => v,
                None => return Ok(0),
            };
            let before = list.len();
            list.retain(|r| !r.sqref.0.iter().any(|sr| sr.intersects(rect)));
            Ok(before - list.len())
        })
    }

    /// Returns all data-validation rules configured on `sheet`.
    pub fn data_validations(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<&[DataValidationRule], EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self
            .editor_meta
            .data_validations
            .get(&sid)
            .map(|v| v.as_slice())
            .unwrap_or(&[]))
    }

    fn eval_validation_bound(
        &self,
        sid: SheetId,
        anchor: CellAddr,
        target: CellAddr,
        expr_str: &str,
    ) -> Option<f64> {
        let trimmed = expr_str.trim();
        if let Ok(lit) = trimmed.parse::<f64>() {
            if lit.is_finite() {
                return Some(lit);
            }
        }
        let with_eq = if trimmed.starts_with('=') {
            trimmed.to_owned()
        } else {
            format!("={}", trimmed)
        };
        let ast = parse_formula(&with_eq).ok()?;
        let dr = (target.row as i64) - (anchor.row as i64);
        let dc = (target.col as i64) - (anchor.col as i64);
        let shifted = if dr == 0 && dc == 0 {
            ast
        } else {
            translate_expr_copy(&ast, dr, dc)
        };
        let mut plan = QueryPlanContext::new();
        match evaluate_cell_with_mode(
            &shifted,
            sid,
            target,
            self,
            &mut plan,
            FormulaEvalMode::LegacyScalar,
        )
        .into_scalar()
        {
            CellValue::Number(n) if n.is_finite() => Some(n),
            _ => None,
        }
    }

    /// Resolves the list of dropdown options for a list-validated cell, if applicable.
    pub fn resolve_validation_dropdown_items(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Option<Vec<String>>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let rule = match self
            .editor_meta
            .data_validations
            .get(&sid)
            .and_then(|list| list.iter().rev().find(|r| r.sqref.contains(addr)))
        {
            Some(r) if r.kind == DataValidationKind::List => r,
            _ => return Ok(None),
        };
        let raw_f1 = match &rule.formula1 {
            Some(s) => s.trim(),
            None => return Ok(Some(Vec::new())),
        };
        if let Some(stripped) = raw_f1.strip_prefix('=') {
            let ref_part = stripped.trim();
            let (ref_sid, rect_opt) = if let Some(bang) = ref_part.find('!') {
                let sh_name = ref_part[..bang]
                    .trim()
                    .trim_matches('\'')
                    .replace("''", "'");
                let rg = ref_part[bang + 1..].trim();
                let found_sid = self
                    .sheets
                    .iter()
                    .position(|s| s.name.eq_ignore_ascii_case(&sh_name))
                    .map(|i| SheetId(i as u16))
                    .unwrap_or(sid);
                (found_sid, CellRect::from_a1_range(rg).ok())
            } else {
                (sid, CellRect::from_a1_range(ref_part).ok())
            };
            if let Some(rect) = rect_opt {
                let mut items = Vec::new();
                for r in rect.min_row..=rect.max_row {
                    for c in rect.min_col..=rect.max_col {
                        let txt = self
                            .get_formatted_cell(ref_sid, CellAddr { row: r, col: c })?
                            .text;
                        if !txt.is_empty() {
                            items.push(txt);
                        }
                    }
                }
                return Ok(Some(items));
            }
        }
        let unquoted = raw_f1.trim_matches('"');
        let items: Vec<String> = unquoted
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        Ok(Some(items))
    }

    /// Evaluates whether `candidate_raw` satisfies all data-validation rules covering `(sheet, coord)`.
    pub fn validate_candidate_input(
        &mut self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
        candidate_raw: &str,
    ) -> Result<ValidationVerdict, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let rule = match self
            .editor_meta
            .data_validations
            .get(&sid)
            .and_then(|list| list.iter().rev().find(|r| r.sqref.contains(addr)))
            .cloned()
        {
            Some(r) => r,
            None => return Ok(ValidationVerdict::Valid),
        };

        if candidate_raw.trim().is_empty() {
            return if rule.allow_blank {
                Ok(ValidationVerdict::Valid)
            } else {
                Ok(ValidationVerdict::Rejected {
                    style: rule.error_style,
                    title: rule.error_title,
                    message: rule.error_body,
                })
            };
        }

        let anchor = rule
            .sqref
            .bounding_top_left()
            .unwrap_or(CellAddr { row: 1, col: 1 });
        let parsed = parse_formatted_input(candidate_raw, self.locale, self.date_system);

        let passed = match rule.kind {
            DataValidationKind::Any => true,
            DataValidationKind::Whole => match parsed.value {
                CellValue::Number(n) if n.is_finite() && (n - n.trunc()).abs() <= 1e-12 => {
                    let b1 = rule
                        .formula1
                        .as_deref()
                        .and_then(|f| self.eval_validation_bound(sid, anchor, addr, f));
                    let b2 = rule
                        .formula2
                        .as_deref()
                        .and_then(|f| self.eval_validation_bound(sid, anchor, addr, f));
                    match b1 {
                        Some(v1) => compare_f64_with_op(n, rule.operator, v1, b2),
                        None => false,
                    }
                }
                _ => false,
            },
            DataValidationKind::Decimal | DataValidationKind::Date | DataValidationKind::Time => {
                match parsed.value {
                    CellValue::Number(n) if n.is_finite() => {
                        let b1 = rule
                            .formula1
                            .as_deref()
                            .and_then(|f| self.eval_validation_bound(sid, anchor, addr, f));
                        let b2 = rule
                            .formula2
                            .as_deref()
                            .and_then(|f| self.eval_validation_bound(sid, anchor, addr, f));
                        match b1 {
                            Some(v1) => compare_f64_with_op(n, rule.operator, v1, b2),
                            None => false,
                        }
                    }
                    _ => false,
                }
            }
            DataValidationKind::TextLength => {
                let char_len = candidate_raw.chars().count() as f64;
                let b1 = rule
                    .formula1
                    .as_deref()
                    .and_then(|f| self.eval_validation_bound(sid, anchor, addr, f));
                let b2 = rule
                    .formula2
                    .as_deref()
                    .and_then(|f| self.eval_validation_bound(sid, anchor, addr, f));
                match b1 {
                    Some(v1) => compare_f64_with_op(char_len, rule.operator, v1, b2),
                    None => false,
                }
            }
            DataValidationKind::List => {
                let allowed = self
                    .resolve_validation_dropdown_items(sid, addr)?
                    .unwrap_or_default();
                let cand = candidate_raw.trim();
                allowed.iter().any(|item| item.eq_ignore_ascii_case(cand))
            }
            DataValidationKind::Custom => {
                if let Some(ref f1) = rule.formula1 {
                    let prev_cell = self.sheets[sid.0 as usize].get(addr).cloned();
                    self.set_user_input(sid, addr, candidate_raw);
                    let with_eq = if f1.trim().starts_with('=') {
                        f1.trim().to_owned()
                    } else {
                        format!("={}", f1.trim())
                    };
                    let ok = match parse_formula(&with_eq) {
                        Ok(ast) => {
                            let dr = (addr.row as i64) - (anchor.row as i64);
                            let dc = (addr.col as i64) - (anchor.col as i64);
                            let shifted = translate_expr_copy(&ast, dr, dc);
                            let mut plan = QueryPlanContext::new();
                            match evaluate_cell_with_mode(
                                &shifted,
                                sid,
                                addr,
                                self,
                                &mut plan,
                                FormulaEvalMode::LegacyScalar,
                            )
                            .into_scalar()
                            {
                                CellValue::Bool(b) => b,
                                CellValue::Number(n) => n.is_finite() && n != 0.0,
                                _ => false,
                            }
                        }
                        Err(_) => false,
                    };
                    match prev_cell {
                        Some(pc) => self.sheets[sid.0 as usize].set_cell(addr, pc),
                        None => self.sheets[sid.0 as usize].set_cell(addr, Default::default()),
                    }
                    self.rebuild_all_formula_bindings_and_recalc();
                    ok
                } else {
                    true
                }
            }
        };

        if passed {
            Ok(ValidationVerdict::Valid)
        } else {
            Ok(ValidationVerdict::Rejected {
                style: rule.error_style,
                title: rule.error_title,
                message: rule.error_body,
            })
        }
    }

    /// Sets or replaces the `CellNote` attached to `(sheet, coord)`.
    pub fn set_cell_note(
        &mut self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
        note: CellNote,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.cell_notes.insert((sid, addr), note);
            Ok(())
        })
    }

    /// Appends a `ThreadedReply` to an existing cell note, returning `true` if the note existed.
    pub fn reply_to_cell_note(
        &mut self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
        reply: ThreadedReply,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        if !self.editor_meta.cell_notes.contains_key(&(sid, addr)) {
            return Ok(false);
        }
        self.run_checkpointed_edit(|eng| {
            if let Some(note) = eng.editor_meta.cell_notes.get_mut(&(sid, addr)) {
                note.replies.push(reply);
                return Ok(true);
            }
            Ok(false)
        })
    }

    /// Marks an existing cell note as resolved or unresolved, returning `true` if the note existed.
    pub fn set_cell_note_resolved(
        &mut self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
        resolved: bool,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        if !self.editor_meta.cell_notes.contains_key(&(sid, addr)) {
            return Ok(false);
        }
        self.run_checkpointed_edit(|eng| {
            if let Some(note) = eng.editor_meta.cell_notes.get_mut(&(sid, addr)) {
                note.resolved = resolved;
                return Ok(true);
            }
            Ok(false)
        })
    }

    /// Removes the cell note at `(sheet, coord)`, returning `true` if one was present.
    pub fn remove_cell_note(
        &mut self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        self.run_checkpointed_edit(|eng| {
            Ok(eng.editor_meta.cell_notes.remove(&(sid, addr)).is_some())
        })
    }

    /// Returns the `CellNote` attached to `(sheet, coord)`, if any.
    pub fn cell_note(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Option<&CellNote>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self.editor_meta.cell_notes.get(&(sid, addr)))
    }
}
