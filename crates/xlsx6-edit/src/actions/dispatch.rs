use xlsx6_grid::{BorderKind, CellAddr, CellValue, SheetId, Sqref};

use crate::{CellInput, EngineError, TableTotalsFn, ThreadedReply, WorkbookEngine};

use super::{relocate_action_for_macro, ActionDispatchOutput, EditorAction, MacroRecording};

impl WorkbookEngine {
    /// Executes a single `EditorAction` against this workbook and returns its `ActionDispatchOutput`.
    pub fn dispatch_action(
        &mut self,
        action: &EditorAction,
    ) -> Result<ActionDispatchOutput, EngineError> {
        match action {
            EditorAction::SetUserInput {
                sheet,
                addr,
                raw_input,
            } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                self.verify_sheet_cell_write_allowed(*sheet, *addr)?;
                self.set_user_input(*sheet, *addr, raw_input);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetCellValue { sheet, addr, value } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                self.verify_sheet_cell_write_allowed(*sheet, *addr)?;
                self.put_cell(*sheet, *addr, CellInput::Value(value.clone()), None);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetCellFormulaA1 {
                sheet,
                addr,
                formula,
            } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                self.verify_sheet_cell_write_allowed(*sheet, *addr)?;
                let f = if formula.starts_with('=') {
                    formula.clone()
                } else {
                    format!("={}", formula)
                };
                self.put_cell(*sheet, *addr, CellInput::Formula(f), None);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetCellFormulaR1C1 {
                sheet,
                addr,
                r1c1_formula,
            } => {
                self.verify_sheet_cell_write_allowed(*sheet, *addr)?;
                self.set_r1c1_formula(*sheet, *addr, r1c1_formula)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetCellFormulaLocalized {
                sheet,
                addr,
                localized_formula,
            } => {
                self.verify_sheet_cell_write_allowed(*sheet, *addr)?;
                self.set_localized_formula(*sheet, *addr, localized_formula, self.locale)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ClearCell { sheet, addr } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                self.verify_sheet_cell_write_allowed(*sheet, *addr)?;
                self.put_cell(*sheet, *addr, CellInput::Clear, None);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ClearRangeContents { sheet, rect } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                for r in rect.min_row..=rect.max_row {
                    for c in rect.min_col..=rect.max_col {
                        self.verify_sheet_cell_write_allowed(*sheet, CellAddr { row: r, col: c })?;
                    }
                }
                self.run_checkpointed_edit(|eng| {
                    let s_idx = sheet.0 as usize;
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let addr = CellAddr { row: r, col: c };
                            let st = eng.sheets[s_idx]
                                .get(addr)
                                .map(|sc| sc.style)
                                .unwrap_or_default();
                            if st.0 > 0 {
                                eng.sheets[s_idx].set_cell(
                                    addr,
                                    xlsx6_grid::StoredCell {
                                        raw_formula: None,
                                        value: CellValue::Blank,
                                        style: st,
                                        is_spill_ghost: false,
                                    },
                                );
                            } else {
                                eng.sheets[s_idx].set_cell(addr, xlsx6_grid::StoredCell::default());
                            }
                        }
                    }
                    eng.rebuild_all_formula_bindings_and_recalc();
                    Ok(())
                })?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ClearRangeFormats { sheet, rect } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                self.run_checkpointed_edit(|eng| {
                    let s_idx = sheet.0 as usize;
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let addr = CellAddr { row: r, col: c };
                            if let Some(mut existing) = eng.sheets[s_idx].get(addr).cloned() {
                                existing.style = Default::default();
                                eng.sheets[s_idx].set_cell(addr, existing);
                            }
                        }
                    }
                    Ok(())
                })?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ClearRangeAll { sheet, rect } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                for r in rect.min_row..=rect.max_row {
                    for c in rect.min_col..=rect.max_col {
                        self.verify_sheet_cell_write_allowed(*sheet, CellAddr { row: r, col: c })?;
                    }
                }
                self.run_checkpointed_edit(|eng| {
                    let s_idx = sheet.0 as usize;
                    eng.sheets[s_idx].merges.retain(|m| !m.intersects(*rect));
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let addr = CellAddr { row: r, col: c };
                            eng.sheets[s_idx].set_cell(addr, xlsx6_grid::StoredCell::default());
                            eng.editor_meta.cell_notes.remove(&(*sheet, addr));
                        }
                    }
                    eng.rebuild_all_formula_bindings_and_recalc();
                    Ok(())
                })?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::InsertRows {
                sheet,
                at_row,
                count,
            } => {
                self.insert_rows(*sheet, *at_row, *count)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::DeleteRows {
                sheet,
                at_row,
                count,
            } => {
                self.delete_rows(*sheet, *at_row, *count)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::MoveRows {
                sheet,
                src_row,
                count,
                dst_row,
            } => {
                self.move_rows(*sheet, *src_row, *count, *dst_row)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::InsertCols {
                sheet,
                at_col,
                count,
            } => {
                self.insert_cols(*sheet, *at_col, *count)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::DeleteCols {
                sheet,
                at_col,
                count,
            } => {
                self.delete_cols(*sheet, *at_col, *count)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::MoveCols {
                sheet,
                src_col,
                count,
                dst_col,
            } => {
                self.move_cols(*sheet, *src_col, *count, *dst_col)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetRowHeight {
                sheet,
                row,
                height_pt,
            } => {
                self.set_row_height(*sheet, *row, *height_pt);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetDefaultRowHeight { sheet, height_pt } => {
                self.set_default_row_height(*sheet, *height_pt);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetColWidth {
                sheet,
                min_col,
                max_col,
                width_chars,
            } => {
                self.set_col_width(*sheet, *min_col, *max_col, *width_chars);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetRowsHidden {
                sheet,
                min_row,
                max_row,
                hidden,
            } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                self.run_checkpointed_edit(|eng| {
                    for r in *min_row..=*max_row {
                        eng.set_row_hidden(*sheet, r, *hidden)?;
                    }
                    Ok(())
                })?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetColsHidden {
                sheet,
                min_col,
                max_col,
                hidden,
            } => {
                self.set_cols_hidden(*sheet, *min_col, *max_col, *hidden)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::AutofitColumns {
                sheet,
                min_col,
                max_col,
            } => {
                self.autofit_columns(*sheet, *min_col, *max_col)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::AutofitRows {
                sheet,
                min_row,
                max_row,
            } => {
                self.autofit_rows(*sheet, *min_row, *max_row)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::InsertSheet { at_index, name } => {
                if self.is_workbook_structure_protected() {
                    return Err(EngineError::WorkbookProtected(
                        "cannot insert sheet when workbook structure is locked".to_owned(),
                    ));
                }
                let sid = self.insert_sheet_at(*at_index, name)?;
                Ok(ActionDispatchOutput::Sheet(sid))
            }
            EditorAction::RenameSheet { sheet, new_name } => {
                if self.is_workbook_structure_protected() {
                    return Err(EngineError::WorkbookProtected(
                        "cannot rename sheet when workbook structure is locked".to_owned(),
                    ));
                }
                self.rename_sheet(*sheet, new_name)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::DeleteSheet { sheet } => {
                if self.is_workbook_structure_protected() {
                    return Err(EngineError::WorkbookProtected(
                        "cannot delete sheet when workbook structure is locked".to_owned(),
                    ));
                }
                self.delete_sheet(*sheet)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::DuplicateSheet {
                source_sheet,
                new_name,
            } => {
                if self.is_workbook_structure_protected() {
                    return Err(EngineError::WorkbookProtected(
                        "cannot duplicate sheet when workbook structure is locked".to_owned(),
                    ));
                }
                let sid = self.duplicate_sheet(*source_sheet, Some(new_name.as_str()))?;
                Ok(ActionDispatchOutput::Sheet(sid))
            }
            EditorAction::ReorderSheet {
                sheet,
                target_index,
            } => {
                if self.is_workbook_structure_protected() {
                    return Err(EngineError::WorkbookProtected(
                        "cannot reorder sheets when workbook structure is locked".to_owned(),
                    ));
                }
                self.reorder_sheet(*sheet, *target_index)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetSheetVisibility { sheet, visibility } => {
                if self.is_workbook_structure_protected() {
                    return Err(EngineError::WorkbookProtected(
                        "cannot change sheet visibility when workbook structure is locked"
                            .to_owned(),
                    ));
                }
                self.set_sheet_visibility(*sheet, *visibility)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetSheetTabColor { sheet, color } => {
                self.set_sheet_tab_color(*sheet, *color)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetSheetZoom { sheet, zoom_pct } => {
                self.set_sheet_zoom(*sheet, *zoom_pct)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetShowGridLines { sheet, visible } => {
                self.set_show_grid_lines(*sheet, *visible);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::FreezeRowsAndCols {
                sheet,
                frozen_rows,
                frozen_cols,
            } => {
                self.freeze_rows_and_cols(*sheet, *frozen_rows, *frozen_cols)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetActiveSelection {
                sheet,
                active_cell,
                selection_rect,
            } => {
                self.set_active_selection(*sheet, *active_cell, Sqref(vec![*selection_rect]))?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ApplyStyleToRange { sheet, rect, style } => {
                self.apply_style_rect(*sheet, *rect, style);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::PatchRangeStyle { sheet, rect, patch } => {
                self.apply_style_patch_to_range(*sheet, *rect, patch)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetRowDefaultStyle { sheet, row, style } => {
                self.set_row_default_style(*sheet, *row, style.as_ref())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetColDefaultStyle { sheet, col, style } => {
                self.set_col_default_style(*sheet, *col, style.as_ref())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ToggleBold { sheet, rect } => {
                let b = self.toggle_range_bold(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Bool(b))
            }
            EditorAction::ToggleItalic { sheet, rect } => {
                let b = self.toggle_range_italic(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Bool(b))
            }
            EditorAction::AdjustDecimalPlaces { sheet, rect, delta } => {
                self.adjust_range_decimal_places(*sheet, *rect, *delta)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::AdjustIndent { sheet, rect, delta } => {
                self.adjust_range_indent(*sheet, *rect, *delta)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::RegisterNamedCellStyle { name, style } => {
                self.register_named_cell_style(name.clone(), style.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ApplyNamedCellStyle {
                sheet,
                rect,
                style_name,
            } => {
                self.apply_named_cell_style_to_range(*sheet, *rect, style_name)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::CopyFormatBrushAndApply {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_rect,
            } => {
                let brush = self.copy_format_brush(*source_sheet, *source_rect)?;
                self.apply_format_brush(*dest_sheet, *dest_rect, &brush)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetRangeBorderPreset {
                sheet,
                rect,
                preset,
                color,
            } => {
                self.set_range_border_preset(*sheet, *rect, *preset, BorderKind::Thin, *color)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::MergeAndStyleRange {
                sheet,
                rect,
                top_left_value,
                style,
            } => {
                self.merge_and_style_rect(
                    *sheet,
                    *rect,
                    CellInput::Value(top_left_value.clone()),
                    style,
                )?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::MergeAcrossRows { sheet, rect } => {
                self.merge_across(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::UnmergeRange { sheet, rect } => {
                let cnt = self.unmerge_range(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Count(cnt))
            }
            EditorAction::CopyPasteRange {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_top_left,
                options,
            } => {
                let payload = self.copy_range_to_clipboard(*source_sheet, *source_rect)?;
                let out = self.paste_clipboard(*dest_sheet, *dest_top_left, &payload, *options)?;
                Ok(ActionDispatchOutput::Rect(out))
            }
            EditorAction::CutPasteRange {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_top_left,
            } => {
                let out =
                    self.cut_paste_range(*source_sheet, *source_rect, *dest_sheet, *dest_top_left)?;
                Ok(ActionDispatchOutput::Rect(out))
            }
            EditorAction::ImportDelimitedText {
                sheet,
                top_left,
                text,
                delimiter,
            } => {
                let out = self.import_delimited_into_sheet(*sheet, *top_left, text, *delimiter)?;
                Ok(ActionDispatchOutput::Rect(out))
            }
            EditorAction::ImportMarkdownTable {
                sheet,
                top_left,
                markdown,
            } => {
                let out = self.import_markdown_table_into_sheet(*sheet, *top_left, markdown)?;
                Ok(ActionDispatchOutput::Rect(out))
            }
            EditorAction::ImportJsonRecords {
                sheet,
                top_left,
                json,
            } => {
                let out = self.import_json_records_into_sheet(*sheet, *top_left, json)?;
                Ok(ActionDispatchOutput::Rect(out))
            }
            EditorAction::AutoFillRange {
                sheet,
                seed_rect,
                direction,
                step_count,
                mode,
            } => {
                let out =
                    self.autofill_range(*sheet, *seed_rect, *direction, *step_count, *mode)?;
                Ok(ActionDispatchOutput::Rect(out))
            }
            EditorAction::FillDown { sheet, rect } => {
                self.fill_down(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Rect(*rect))
            }
            EditorAction::FillRight { sheet, rect } => {
                self.fill_right(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Rect(*rect))
            }
            EditorAction::UpsertDefinedName { record } => {
                self.upsert_defined_name_record(record.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::DeleteDefinedName {
                name,
                local_sheet_id,
            } => {
                let removed = self.delete_defined_name_record(name, *local_sheet_id)?;
                Ok(ActionDispatchOutput::Bool(removed))
            }
            EditorAction::RenameDefinedName { old_name, new_name } => {
                self.rename_defined_name_everywhere(old_name, new_name, None)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::CreateTable {
                sheet,
                name,
                rect,
                has_headers,
            } => {
                let id = self.create_table_from_range(*sheet, name, *rect, *has_headers)?;
                Ok(ActionDispatchOutput::TableId(id))
            }
            EditorAction::RenameTable { old_name, new_name } => {
                self.rename_table_everywhere(old_name, new_name)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ResizeTable { name, new_rect } => {
                self.resize_table(name, *new_rect)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetTableTotalsRow {
                name,
                enabled,
                functions,
            } => {
                let mapped_fns: Vec<(usize, TableTotalsFn)> =
                    functions.iter().map(|&(c, f)| (c as usize, f)).collect();
                self.set_table_totals_row(name, *enabled, &mapped_fns)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetTableCalculatedColumn {
                name,
                col_name,
                formula,
            } => {
                let col_idx = self
                    .tables
                    .iter()
                    .find(|t| {
                        t.name.eq_ignore_ascii_case(name)
                            || t.display_name.eq_ignore_ascii_case(name)
                    })
                    .and_then(|t| {
                        t.columns
                            .iter()
                            .position(|c| c.eq_ignore_ascii_case(col_name))
                    })
                    .unwrap_or(0);
                self.set_table_calculated_column(name, col_idx, formula)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::DeleteTable {
                name,
                convert_to_range: _,
            } => {
                self.delete_table(name)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetAutoFilter { sheet, spec } => {
                self.set_auto_filter(*sheet, spec.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ApplyAutoFilter { sheet } => {
                self.apply_auto_filter(*sheet)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ClearAutoFilter { sheet } => {
                self.clear_auto_filter(*sheet)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SortRange {
                sheet,
                sort_state,
                has_header: _,
            } => {
                self.sort_range_in_sheet(*sheet, sort_state)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::AddConditionalFormatting { sheet, block } => {
                self.add_conditional_formatting(*sheet, block.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ClearConditionalFormatting { sheet } => {
                self.clear_conditional_formatting(*sheet)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetHyperlink { sheet, spec } => {
                self.set_hyperlink(*sheet, spec.clone(), true)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::RemoveHyperlinksInRange { sheet, rect } => {
                let cnt = self.remove_hyperlinks_in_range(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Count(cnt))
            }
            EditorAction::AddDataValidation { sheet, rule } => {
                self.add_data_validation(*sheet, rule.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ClearDataValidationsInRange { sheet, rect } => {
                let cnt = self.clear_data_validations_in_range(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Count(cnt))
            }
            EditorAction::SetCellNote { sheet, addr, note } => {
                self.set_cell_note(*sheet, *addr, note.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ReplyToCellNote {
                sheet,
                addr,
                author,
                reply_text,
            } => {
                self.reply_to_cell_note(
                    *sheet,
                    *addr,
                    ThreadedReply {
                        author: author.clone(),
                        text: reply_text.clone(),
                        created_utc_serial: 46159.0,
                    },
                )?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetCellNoteResolved {
                sheet,
                addr,
                resolved,
            } => {
                self.set_cell_note_resolved(*sheet, *addr, *resolved)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::RemoveCellNote { sheet, addr } => {
                let removed = self.remove_cell_note(*sheet, *addr)?;
                Ok(ActionDispatchOutput::Bool(removed))
            }
            EditorAction::GroupRows {
                sheet,
                min_row,
                max_row,
            } => {
                self.group_rows(*sheet, *min_row, *max_row)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::UngroupRows {
                sheet,
                min_row,
                max_row,
            } => {
                self.ungroup_rows(*sheet, *min_row, *max_row)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetRowGroupCollapsed {
                sheet,
                summary_row,
                collapsed,
            } => {
                self.set_row_group_collapsed(*sheet, *summary_row, *summary_row, *collapsed)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::GroupCols {
                sheet,
                min_col,
                max_col,
            } => {
                self.group_cols(*sheet, *min_col, *max_col)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::UngroupCols {
                sheet,
                min_col,
                max_col,
            } => {
                self.ungroup_cols(*sheet, *min_col, *max_col)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetPrintArea { sheet, rect } => {
                self.set_print_area(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::InsertManualPageBreak {
                sheet,
                row_after,
                col_after,
            } => {
                self.insert_manual_page_break(*sheet, *row_after, *col_after)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetPageMargins { sheet, margins } => {
                self.set_page_margins(*sheet, *margins);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetPageSetup { sheet, setup } => {
                self.set_page_setup(*sheet, *setup);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ProtectSheet {
                sheet,
                spec,
                password,
            } => {
                self.protect_sheet(*sheet, spec.clone(), password.as_deref())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::UnprotectSheet { sheet, password } => {
                self.unprotect_sheet(*sheet, password.as_deref())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetRangeProtectionFlags { sheet, rect, flags } => {
                self.set_range_protection_flags(*sheet, *rect, *flags)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ProtectWorkbookStructure {
                lock_structure,
                lock_windows,
                password,
            } => {
                self.protect_workbook_structure(
                    *lock_structure,
                    *lock_windows,
                    password.as_deref(),
                )?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::UnprotectWorkbookStructure { password } => {
                self.unprotect_workbook_structure(password.as_deref())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::FindAll { query } => {
                let hits = self.find_all(query)?;
                Ok(ActionDispatchOutput::FindMatches(hits))
            }
            EditorAction::ReplaceAll {
                query,
                replacement,
                require_valid_formulas,
            } => {
                let rep = self.replace_all(query, replacement, *require_valid_formulas)?;
                Ok(ActionDispatchOutput::Replace(rep))
            }
            EditorAction::GoToSpecial {
                sheet,
                scope_rect,
                kind,
            } => {
                let coords = self.go_to_special(*sheet, *scope_rect, *kind)?;
                Ok(ActionDispatchOutput::Coords(coords))
            }
            EditorAction::RemoveDuplicates {
                sheet,
                rect,
                has_header,
                key_cols,
            } => {
                let rep = self.remove_duplicates_in_range(*sheet, *rect, *has_header, key_cols)?;
                Ok(ActionDispatchOutput::Deduplicate(rep))
            }
            EditorAction::TrimAndCleanRange { sheet, rect } => {
                let cnt = self.trim_and_clean_range(*sheet, *rect)?;
                Ok(ActionDispatchOutput::Count(cnt))
            }
            EditorAction::ChangeTextCaseRange { sheet, rect, mode } => {
                let cnt = self.change_text_case_range(*sheet, *rect, *mode)?;
                Ok(ActionDispatchOutput::Count(cnt))
            }
            EditorAction::TextToColumns {
                sheet,
                source_col_rect,
                dest_top_left,
                spec,
            } => {
                let out = self.text_to_columns(*sheet, *source_col_rect, *dest_top_left, spec)?;
                Ok(ActionDispatchOutput::Rect(out))
            }
            EditorAction::FlashFillColumn {
                sheet,
                source_col,
                target_col,
                min_row,
                max_row,
            } => {
                let cnt =
                    self.flash_fill_column(*sheet, *source_col, *target_col, *min_row, *max_row)?;
                Ok(ActionDispatchOutput::Count(cnt))
            }
            EditorAction::GoalSeek {
                target_sheet,
                target_addr,
                desired_value,
                changing_sheet,
                changing_addr,
                options,
            } => {
                let rep = self.goal_seek(
                    *target_sheet,
                    *target_addr,
                    *desired_value,
                    *changing_sheet,
                    *changing_addr,
                    *options,
                )?;
                Ok(ActionDispatchOutput::GoalSeek(rep))
            }
            EditorAction::MaterializeDataTable2D {
                sheet,
                table_rect,
                row_header_input,
                col_side_input,
            } => {
                let _ = self.materialize_data_table_2d(
                    *sheet,
                    *table_rect,
                    *row_header_input,
                    *col_side_input,
                )?;
                Ok(ActionDispatchOutput::Rect(*table_rect))
            }
            EditorAction::UpsertScenario { spec } => {
                self.upsert_scenario(spec.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ApplyScenario { name } => {
                self.apply_scenario(name)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SolveLinearModel { model } => {
                let sol = self.solve_spreadsheet_linear_model(model)?;
                Ok(ActionDispatchOutput::Solver(sol))
            }
            EditorAction::MaterializePivotTable { spec } => {
                let (rect, _) = self.materialize_pivot_to_sheet(spec.clone())?;
                Ok(ActionDispatchOutput::Rect(rect))
            }
            EditorAction::AddSparklineGroup { sheet, group } => {
                self.add_sparkline_group(*sheet, group.clone())?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::ExecuteEtlPipeline {
                source_sheet,
                source_rect,
                steps,
                target_sheet,
                target_top_left,
            } => {
                let src = self.extract_dataframe_from_range(*source_sheet, *source_rect, true)?;
                let (_, df) = self.execute_etl_pipeline_to_sheet(
                    src,
                    steps,
                    *target_sheet,
                    *target_top_left,
                    None,
                )?;
                Ok(ActionDispatchOutput::DataFrame(df))
            }
            EditorAction::ConsolidateRanges {
                sources,
                dest_sheet,
                dest_top_left,
                options,
            } => {
                let r = self.consolidate_ranges_to_sheet(
                    sources,
                    *dest_sheet,
                    *dest_top_left,
                    options.clone(),
                )?;
                Ok(ActionDispatchOutput::Rect(r))
            }
            EditorAction::InsertAutomaticSubtotals {
                sheet,
                rect,
                has_headers,
                spec,
            } => {
                let r = self.insert_automatic_subtotals(*sheet, *rect, *has_headers, spec)?;
                Ok(ActionDispatchOutput::Rect(r))
            }
            EditorAction::SanitizeSensitiveData { policy } => {
                let rep = self.sanitize_workbook_sensitive_data(*policy)?;
                Ok(ActionDispatchOutput::Sanitized(rep))
            }
            EditorAction::QuickStats {
                sheet,
                rect,
                visible_only,
            } => {
                let st = self.compute_selection_quick_stats(*sheet, *rect, *visible_only)?;
                Ok(ActionDispatchOutput::Stats(st))
            }
            EditorAction::AuditWorkbookHealth => {
                Ok(ActionDispatchOutput::Health(self.audit_workbook_health()))
            }
            EditorAction::ApplyCollabOp { op } => {
                self.apply_collab_op(op)?;
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetDateSystem { date_system } => {
                self.set_date_system(*date_system);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetLocale { locale } => {
                self.set_locale(*locale);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::SetCalcPr { calc_pr } => {
                self.set_calc_pr(*calc_pr);
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::RecalculateAll => {
                self.recalculate_all();
                Ok(ActionDispatchOutput::Unit)
            }
            EditorAction::Undo => Ok(ActionDispatchOutput::Bool(self.undo())),
            EditorAction::Redo => Ok(ActionDispatchOutput::Bool(self.redo())),
        }
    }

    /// Executes a slice of `EditorAction` items atomically as a single undoable checkpointed transaction.
    pub fn dispatch_action_batch(
        &mut self,
        actions: &[EditorAction],
    ) -> Result<Vec<ActionDispatchOutput>, EngineError> {
        let before = self.capture_checkpoint();
        let saved_undo = self.undo_stack.clone();
        let saved_redo = self.redo_stack.clone();

        let mut outputs = Vec::with_capacity(actions.len());
        for act in actions {
            match self.dispatch_action(act) {
                Ok(out) => outputs.push(out),
                Err(err) => {
                    self.restore_checkpoint(before);
                    self.undo_stack = saved_undo;
                    self.redo_stack = saved_redo;
                    return Err(err);
                }
            }
        }
        Ok(outputs)
    }

    /// Replays a `MacroRecording`, optionally rebasing coordinates relative to `replay_origin`.
    pub fn replay_macro(
        &mut self,
        recording: &MacroRecording,
        replay_origin: Option<(SheetId, CellAddr)>,
    ) -> Result<Vec<ActionDispatchOutput>, EngineError> {
        let (target_sheet, dr, dc) = match (recording.anchor_origin, replay_origin) {
            (Some((_, rec_addr)), Some((tgt_sid, tgt_addr))) => (
                Some(tgt_sid),
                (tgt_addr.row as i64) - (rec_addr.row as i64),
                (tgt_addr.col as i64) - (rec_addr.col as i64),
            ),
            _ => (None, 0, 0),
        };

        let mut relocated = Vec::with_capacity(recording.actions.len());
        for act in &recording.actions {
            relocated.push(relocate_action_for_macro(act, target_sheet, dr, dc)?);
        }
        self.dispatch_action_batch(&relocated)
    }
}
