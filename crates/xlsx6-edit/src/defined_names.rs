use xlsx6_formula::{parse_formula, rename_defined_name_in_expr, stringify_formula_a1};
use xlsx6_grid::{CellAddr, CellRect, DefinedNameRecord, SheetId};

use crate::{EngineError, WorkbookEngine};

/// Validates and trims a spreadsheet defined-name identifier against reserved-name and syntax rules.
pub fn validate_excel_defined_name_identifier(name: &str) -> Result<String, EngineError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(EngineError::InvalidDefinedName(
            "defined name cannot be empty".to_owned(),
        ));
    }
    if trimmed.chars().count() > 255 {
        return Err(EngineError::InvalidDefinedName(
            "defined name exceeds 255 characters".to_owned(),
        ));
    }
    if trimmed.eq_ignore_ascii_case("TRUE")
        || trimmed.eq_ignore_ascii_case("FALSE")
        || trimmed.eq_ignore_ascii_case("C")
        || trimmed.eq_ignore_ascii_case("R")
    {
        return Err(EngineError::InvalidDefinedName(format!(
            "'{}' is a reserved spreadsheet identifier",
            trimmed
        )));
    }
    if CellAddr::from_a1(trimmed).is_ok() {
        return Err(EngineError::InvalidDefinedName(format!(
            "'{}' conflicts with an A1 cell coordinate",
            trimmed
        )));
    }
    // Reject R1C1 coordinate syntax like R10C5
    let up = trimmed.to_ascii_uppercase();
    if let Some(r_after) = up.strip_prefix('R') {
        if let Some(c_pos) = r_after.find('C') {
            let r_part = &r_after[..c_pos];
            let c_part = &r_after[c_pos + 1..];
            if !r_part.is_empty()
                && !c_part.is_empty()
                && r_part.bytes().all(|b| b.is_ascii_digit())
                && c_part.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(EngineError::InvalidDefinedName(format!(
                    "'{}' conflicts with an R1C1 coordinate",
                    trimmed
                )));
            }
        }
    }

    let mut chars = trimmed.chars();
    let first = match chars.next() {
        Some(ch) => ch,
        None => {
            return Err(EngineError::InvalidDefinedName(
                "defined name cannot be empty".to_owned(),
            ));
        }
    };
    if !(first.is_alphabetic() || first == '_' || first == '\\') {
        return Err(EngineError::InvalidDefinedName(format!(
            "defined name '{}' must begin with a letter, '_', or '\\'",
            trimmed
        )));
    }
    for ch in chars {
        if !(ch.is_alphanumeric() || ch == '_' || ch == '.' || ch == '?' || ch == '\\') {
            return Err(EngineError::InvalidDefinedName(format!(
                "defined name '{}' contains invalid character '{}'",
                trimmed, ch
            )));
        }
    }
    Ok(trimmed.to_owned())
}

impl WorkbookEngine {
    /// Inserts or updates a `DefinedNameRecord` and rebuilds formula bindings.
    pub fn upsert_defined_name_record(
        &mut self,
        record: DefinedNameRecord,
    ) -> Result<(), EngineError> {
        let valid_name = validate_excel_defined_name_identifier(&record.name)?;
        self.run_checkpointed_edit(|eng| {
            let mut clean = record.clone();
            clean.name = valid_name.clone();
            let trimmed_f = clean.formula.trim();
            clean.formula = trimmed_f.strip_prefix('=').unwrap_or(trimmed_f).to_owned();

            if let Some(existing) = eng.defined_name_records.iter_mut().find(|r| {
                r.local_sheet_id == clean.local_sheet_id && r.name.eq_ignore_ascii_case(&clean.name)
            }) {
                *existing = clean.clone();
            } else {
                eng.defined_name_records.push(clean.clone());
            }

            eng.sync_defined_name_caches_from_records();
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    /// Deletes a defined name matching `(name, local_sheet_id)`, returning `true` if removed.
    pub fn delete_defined_name_record(
        &mut self,
        name: &str,
        local_sheet_id: Option<u16>,
    ) -> Result<bool, EngineError> {
        self.run_checkpointed_edit(|eng| {
            let before = eng.defined_name_records.len();
            eng.defined_name_records.retain(|r| {
                !(r.local_sheet_id == local_sheet_id && r.name.eq_ignore_ascii_case(name))
            });
            let removed = eng.defined_name_records.len() < before;
            if removed {
                eng.sync_defined_name_caches_from_records();
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(removed)
        })
    }

    /// Renames a defined name and rewrites all formula references to it across the workbook.
    pub fn rename_defined_name_everywhere(
        &mut self,
        old_name: &str,
        new_name: &str,
        local_sheet_id: Option<u16>,
    ) -> Result<(), EngineError> {
        let valid_new = validate_excel_defined_name_identifier(new_name)?;
        if self.defined_name_records.iter().any(|r| {
            r.local_sheet_id == local_sheet_id
                && r.name.eq_ignore_ascii_case(&valid_new)
                && !r.name.eq_ignore_ascii_case(old_name)
        }) {
            return Err(EngineError::InvalidDefinedName(format!(
                "defined name '{}' already exists in this scope",
                valid_new
            )));
        }

        self.run_checkpointed_edit(|eng| {
            let mut found = false;
            for rec in &mut eng.defined_name_records {
                if rec.local_sheet_id == local_sheet_id && rec.name.eq_ignore_ascii_case(old_name) {
                    rec.name = valid_new.clone();
                    found = true;
                }
            }
            if !found {
                return Err(EngineError::InvalidDefinedName(format!(
                    "defined name '{}' not found",
                    old_name
                )));
            }

            for s_idx in 0..eng.sheets.len() {
                if let Some(scope_sid) = local_sheet_id {
                    if (scope_sid as usize) != s_idx {
                        continue;
                    }
                }
                let formulas: Vec<(CellAddr, String)> = eng.sheets[s_idx]
                    .iter_all_rows()
                    .into_iter()
                    .flat_map(|(r, cells)| {
                        cells.into_iter().filter_map(move |(c, cell)| {
                            cell.raw_formula
                                .as_ref()
                                .map(|rf| (CellAddr { row: r, col: c }, rf.clone()))
                        })
                    })
                    .collect();

                for (addr, rf) in formulas {
                    if let Ok(ast) = parse_formula(&rf) {
                        let rw = rename_defined_name_in_expr(&ast, old_name, &valid_new);
                        let new_str = stringify_formula_a1(&rw);
                        if new_str != rf {
                            if let Some(mut cell) = eng.sheets[s_idx].get(addr).cloned() {
                                cell.raw_formula = Some(new_str);
                                eng.sheets[s_idx].set_cell(addr, cell);
                            }
                        }
                    }
                }
            }

            eng.sync_defined_name_caches_from_records();
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })
    }

    pub(crate) fn sync_defined_name_caches_from_records(&mut self) {
        self.scoped_defined_names = self
            .defined_name_records
            .iter()
            .map(|r| (r.name.clone(), r.local_sheet_id, r.formula.clone()))
            .collect();
        self.defined_ranges.clear();
        self.defined_formulas.clear();

        for rec in &self.defined_name_records {
            let scope = rec.local_sheet_id.map(SheetId);
            let upper = rec.name.to_ascii_uppercase();
            let target = rec.formula.trim();
            let mut matched_range = false;
            if let Some(bang) = target.find('!') {
                let sh_part = target[..bang].trim().trim_matches('\'').replace("''", "'");
                let rg_part = target[bang + 1..].trim();
                if !rg_part.contains('(') && !rg_part.contains(',') {
                    if let Some(pos) = self
                        .sheets
                        .iter()
                        .position(|s| s.name.eq_ignore_ascii_case(&sh_part))
                    {
                        if let Ok(rect) = CellRect::from_a1_range(rg_part) {
                            self.defined_ranges
                                .insert((scope, upper.clone()), (SheetId(pos as u16), rect));
                            matched_range = true;
                        }
                    }
                }
            }
            if !matched_range {
                let f_str = if target.starts_with('=') {
                    target.to_owned()
                } else {
                    format!("={}", target)
                };
                self.defined_formulas.insert((scope, upper), f_str);
            }
        }
    }
}
