use xlsx6_grid::{
    all_builtin_named_cell_styles, resolve_builtin_named_cell_style, CellAddr, CellRect,
    StoredCell, Style,
};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Named cell style definition with an optional spreadsheet built-in style ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedCellStyleEntry {
    pub name: String,
    pub builtin_id: Option<u16>,
    pub style: Style,
}

impl WorkbookEngine {
    /// Registers or overwrites a custom named cell style in workbook metadata.
    pub fn register_named_cell_style(
        &mut self,
        name: impl Into<String>,
        style: Style,
    ) -> Result<(), EngineError> {
        let nm = name.into();
        if nm.trim().is_empty() {
            return Err(EngineError::InvalidDefinedName(
                "named cell style cannot be empty".to_owned(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            let key = nm.to_uppercase();
            let default_font = eng.styles.fonts().first().cloned().unwrap_or_default();
            let builtin_id = all_builtin_named_cell_styles(&default_font.name)
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(&nm))
                .map(|b| b.builtin_id);
            eng.editor_meta.custom_named_styles.insert(
                key,
                NamedCellStyleEntry {
                    name: nm,
                    builtin_id,
                    style,
                },
            );
            Ok(())
        })
    }

    /// Resolves a custom or built-in named cell style by name (case-insensitively).
    pub fn resolve_named_cell_style(&self, name: &str) -> Option<Style> {
        let key = name.to_uppercase();
        if let Some(entry) = self.editor_meta.custom_named_styles.get(&key) {
            return Some(entry.style.clone());
        }
        let default_font = self.styles.fonts().first().cloned().unwrap_or_default();
        resolve_builtin_named_cell_style(name, &default_font.name).map(|b| b.style)
    }

    /// Lists all built-in and custom named cell style names available in the workbook.
    pub fn list_available_named_cell_styles(&self) -> Vec<String> {
        let default_font = self.styles.fonts().first().cloned().unwrap_or_default();
        let mut names: Vec<String> = all_builtin_named_cell_styles(&default_font.name)
            .iter()
            .map(|b| b.name.to_owned())
            .collect();
        for entry in self.editor_meta.custom_named_styles.values() {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&entry.name)) {
                names.push(entry.name.clone());
            }
        }
        names.sort();
        names
    }

    /// Resolves `style_name` and applies it across `rect` on `sheet`.
    pub fn apply_named_cell_style_to_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        style_name: &str,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let resolved = self
            .resolve_named_cell_style(style_name)
            .ok_or_else(|| EngineError::NamedStyleNotFound(style_name.to_owned()))?;

        self.run_checkpointed_edit(|eng| {
            let st_id = eng.styles.intern_style(&resolved);
            let s_idx = sid.0 as usize;
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    let existing = eng.sheets[s_idx].get(addr).cloned().unwrap_or_default();
                    eng.sheets[s_idx].set_cell(
                        addr,
                        StoredCell {
                            style: st_id,
                            ..existing
                        },
                    );
                }
            }
            Ok(())
        })
    }
}
