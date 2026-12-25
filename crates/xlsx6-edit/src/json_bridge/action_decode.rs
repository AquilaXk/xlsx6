use crate::EditorAction;

use super::{req_field, req_str, JsonValue};

pub(super) fn decode_editor_action(v: &JsonValue) -> Result<EditorAction, String> {
    let obj = v.as_obj()?;
    let tag = req_str(obj, "type")?;
    match tag {
        "SetUserInput" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let raw_input = req_field(obj, "raw_input")?;
            Ok(EditorAction::SetUserInput {
                sheet,
                addr,
                raw_input,
            })
        }
        "SetCellValue" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let value = req_field(obj, "value")?;
            Ok(EditorAction::SetCellValue { sheet, addr, value })
        }
        "SetCellFormulaA1" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let formula = req_field(obj, "formula")?;
            Ok(EditorAction::SetCellFormulaA1 {
                sheet,
                addr,
                formula,
            })
        }
        "SetCellFormulaR1C1" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let r1c1_formula = req_field(obj, "r1c1_formula")?;
            Ok(EditorAction::SetCellFormulaR1C1 {
                sheet,
                addr,
                r1c1_formula,
            })
        }
        "SetCellFormulaLocalized" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let localized_formula = req_field(obj, "localized_formula")?;
            Ok(EditorAction::SetCellFormulaLocalized {
                sheet,
                addr,
                localized_formula,
            })
        }
        "ClearCell" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            Ok(EditorAction::ClearCell { sheet, addr })
        }
        "ClearRangeContents" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::ClearRangeContents { sheet, rect })
        }
        "ClearRangeFormats" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::ClearRangeFormats { sheet, rect })
        }
        "ClearRangeAll" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::ClearRangeAll { sheet, rect })
        }
        "InsertRows" => {
            let sheet = req_field(obj, "sheet")?;
            let at_row = req_field(obj, "at_row")?;
            let count = req_field(obj, "count")?;
            Ok(EditorAction::InsertRows {
                sheet,
                at_row,
                count,
            })
        }
        "DeleteRows" => {
            let sheet = req_field(obj, "sheet")?;
            let at_row = req_field(obj, "at_row")?;
            let count = req_field(obj, "count")?;
            Ok(EditorAction::DeleteRows {
                sheet,
                at_row,
                count,
            })
        }
        "MoveRows" => {
            let sheet = req_field(obj, "sheet")?;
            let src_row = req_field(obj, "src_row")?;
            let count = req_field(obj, "count")?;
            let dst_row = req_field(obj, "dst_row")?;
            Ok(EditorAction::MoveRows {
                sheet,
                src_row,
                count,
                dst_row,
            })
        }
        "InsertCols" => {
            let sheet = req_field(obj, "sheet")?;
            let at_col = req_field(obj, "at_col")?;
            let count = req_field(obj, "count")?;
            Ok(EditorAction::InsertCols {
                sheet,
                at_col,
                count,
            })
        }
        "DeleteCols" => {
            let sheet = req_field(obj, "sheet")?;
            let at_col = req_field(obj, "at_col")?;
            let count = req_field(obj, "count")?;
            Ok(EditorAction::DeleteCols {
                sheet,
                at_col,
                count,
            })
        }
        "MoveCols" => {
            let sheet = req_field(obj, "sheet")?;
            let src_col = req_field(obj, "src_col")?;
            let count = req_field(obj, "count")?;
            let dst_col = req_field(obj, "dst_col")?;
            Ok(EditorAction::MoveCols {
                sheet,
                src_col,
                count,
                dst_col,
            })
        }
        "SetRowHeight" => {
            let sheet = req_field(obj, "sheet")?;
            let row = req_field(obj, "row")?;
            let height_pt = req_field(obj, "height_pt")?;
            Ok(EditorAction::SetRowHeight {
                sheet,
                row,
                height_pt,
            })
        }
        "SetDefaultRowHeight" => {
            let sheet = req_field(obj, "sheet")?;
            let height_pt = req_field(obj, "height_pt")?;
            Ok(EditorAction::SetDefaultRowHeight { sheet, height_pt })
        }
        "SetColWidth" => {
            let sheet = req_field(obj, "sheet")?;
            let min_col = req_field(obj, "min_col")?;
            let max_col = req_field(obj, "max_col")?;
            let width_chars = req_field(obj, "width_chars")?;
            Ok(EditorAction::SetColWidth {
                sheet,
                min_col,
                max_col,
                width_chars,
            })
        }
        "SetRowsHidden" => {
            let sheet = req_field(obj, "sheet")?;
            let min_row = req_field(obj, "min_row")?;
            let max_row = req_field(obj, "max_row")?;
            let hidden = req_field(obj, "hidden")?;
            Ok(EditorAction::SetRowsHidden {
                sheet,
                min_row,
                max_row,
                hidden,
            })
        }
        "SetColsHidden" => {
            let sheet = req_field(obj, "sheet")?;
            let min_col = req_field(obj, "min_col")?;
            let max_col = req_field(obj, "max_col")?;
            let hidden = req_field(obj, "hidden")?;
            Ok(EditorAction::SetColsHidden {
                sheet,
                min_col,
                max_col,
                hidden,
            })
        }
        "AutofitColumns" => {
            let sheet = req_field(obj, "sheet")?;
            let min_col = req_field(obj, "min_col")?;
            let max_col = req_field(obj, "max_col")?;
            Ok(EditorAction::AutofitColumns {
                sheet,
                min_col,
                max_col,
            })
        }
        "AutofitRows" => {
            let sheet = req_field(obj, "sheet")?;
            let min_row = req_field(obj, "min_row")?;
            let max_row = req_field(obj, "max_row")?;
            Ok(EditorAction::AutofitRows {
                sheet,
                min_row,
                max_row,
            })
        }
        "InsertSheet" => {
            let at_index = req_field(obj, "at_index")?;
            let name = req_field(obj, "name")?;
            Ok(EditorAction::InsertSheet { at_index, name })
        }
        "RenameSheet" => {
            let sheet = req_field(obj, "sheet")?;
            let new_name = req_field(obj, "new_name")?;
            Ok(EditorAction::RenameSheet { sheet, new_name })
        }
        "DeleteSheet" => {
            let sheet = req_field(obj, "sheet")?;
            Ok(EditorAction::DeleteSheet { sheet })
        }
        "DuplicateSheet" => {
            let source_sheet = req_field(obj, "source_sheet")?;
            let new_name = req_field(obj, "new_name")?;
            Ok(EditorAction::DuplicateSheet {
                source_sheet,
                new_name,
            })
        }
        "ReorderSheet" => {
            let sheet = req_field(obj, "sheet")?;
            let target_index = req_field(obj, "target_index")?;
            Ok(EditorAction::ReorderSheet {
                sheet,
                target_index,
            })
        }
        "SetSheetVisibility" => {
            let sheet = req_field(obj, "sheet")?;
            let visibility = req_field(obj, "visibility")?;
            Ok(EditorAction::SetSheetVisibility { sheet, visibility })
        }
        "SetSheetTabColor" => {
            let sheet = req_field(obj, "sheet")?;
            let color = req_field(obj, "color")?;
            Ok(EditorAction::SetSheetTabColor { sheet, color })
        }
        "SetSheetZoom" => {
            let sheet = req_field(obj, "sheet")?;
            let zoom_pct = req_field(obj, "zoom_pct")?;
            Ok(EditorAction::SetSheetZoom { sheet, zoom_pct })
        }
        "SetShowGridLines" => {
            let sheet = req_field(obj, "sheet")?;
            let visible = req_field(obj, "visible")?;
            Ok(EditorAction::SetShowGridLines { sheet, visible })
        }
        "FreezeRowsAndCols" => {
            let sheet = req_field(obj, "sheet")?;
            let frozen_rows = req_field(obj, "frozen_rows")?;
            let frozen_cols = req_field(obj, "frozen_cols")?;
            Ok(EditorAction::FreezeRowsAndCols {
                sheet,
                frozen_rows,
                frozen_cols,
            })
        }
        "SetActiveSelection" => {
            let sheet = req_field(obj, "sheet")?;
            let active_cell = req_field(obj, "active_cell")?;
            let selection_rect = req_field(obj, "selection_rect")?;
            Ok(EditorAction::SetActiveSelection {
                sheet,
                active_cell,
                selection_rect,
            })
        }
        "ApplyStyleToRange" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let style = req_field(obj, "style")?;
            Ok(EditorAction::ApplyStyleToRange { sheet, rect, style })
        }
        "PatchRangeStyle" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let patch = req_field(obj, "patch")?;
            Ok(EditorAction::PatchRangeStyle { sheet, rect, patch })
        }
        "SetRowDefaultStyle" => {
            let sheet = req_field(obj, "sheet")?;
            let row = req_field(obj, "row")?;
            let style = req_field(obj, "style")?;
            Ok(EditorAction::SetRowDefaultStyle { sheet, row, style })
        }
        "SetColDefaultStyle" => {
            let sheet = req_field(obj, "sheet")?;
            let col = req_field(obj, "col")?;
            let style = req_field(obj, "style")?;
            Ok(EditorAction::SetColDefaultStyle { sheet, col, style })
        }
        "ToggleBold" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::ToggleBold { sheet, rect })
        }
        "ToggleItalic" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::ToggleItalic { sheet, rect })
        }
        "AdjustDecimalPlaces" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let delta = req_field(obj, "delta")?;
            Ok(EditorAction::AdjustDecimalPlaces { sheet, rect, delta })
        }
        "AdjustIndent" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let delta = req_field(obj, "delta")?;
            Ok(EditorAction::AdjustIndent { sheet, rect, delta })
        }
        "RegisterNamedCellStyle" => {
            let name = req_field(obj, "name")?;
            let style = req_field(obj, "style")?;
            Ok(EditorAction::RegisterNamedCellStyle { name, style })
        }
        "ApplyNamedCellStyle" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let style_name = req_field(obj, "style_name")?;
            Ok(EditorAction::ApplyNamedCellStyle {
                sheet,
                rect,
                style_name,
            })
        }
        "CopyFormatBrushAndApply" => {
            let source_sheet = req_field(obj, "source_sheet")?;
            let source_rect = req_field(obj, "source_rect")?;
            let dest_sheet = req_field(obj, "dest_sheet")?;
            let dest_rect = req_field(obj, "dest_rect")?;
            Ok(EditorAction::CopyFormatBrushAndApply {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_rect,
            })
        }
        "SetRangeBorderPreset" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let preset = req_field(obj, "preset")?;
            let color = req_field(obj, "color")?;
            Ok(EditorAction::SetRangeBorderPreset {
                sheet,
                rect,
                preset,
                color,
            })
        }
        "MergeAndStyleRange" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let top_left_value = req_field(obj, "top_left_value")?;
            let style = req_field(obj, "style")?;
            Ok(EditorAction::MergeAndStyleRange {
                sheet,
                rect,
                top_left_value,
                style,
            })
        }
        "MergeAcrossRows" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::MergeAcrossRows { sheet, rect })
        }
        "UnmergeRange" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::UnmergeRange { sheet, rect })
        }
        "CopyPasteRange" => {
            let source_sheet = req_field(obj, "source_sheet")?;
            let source_rect = req_field(obj, "source_rect")?;
            let dest_sheet = req_field(obj, "dest_sheet")?;
            let dest_top_left = req_field(obj, "dest_top_left")?;
            let options = req_field(obj, "options")?;
            Ok(EditorAction::CopyPasteRange {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_top_left,
                options,
            })
        }
        "CutPasteRange" => {
            let source_sheet = req_field(obj, "source_sheet")?;
            let source_rect = req_field(obj, "source_rect")?;
            let dest_sheet = req_field(obj, "dest_sheet")?;
            let dest_top_left = req_field(obj, "dest_top_left")?;
            Ok(EditorAction::CutPasteRange {
                source_sheet,
                source_rect,
                dest_sheet,
                dest_top_left,
            })
        }
        "ImportDelimitedText" => {
            let sheet = req_field(obj, "sheet")?;
            let top_left = req_field(obj, "top_left")?;
            let text = req_field(obj, "text")?;
            let delimiter = req_field(obj, "delimiter")?;
            Ok(EditorAction::ImportDelimitedText {
                sheet,
                top_left,
                text,
                delimiter,
            })
        }
        "ImportMarkdownTable" => {
            let sheet = req_field(obj, "sheet")?;
            let top_left = req_field(obj, "top_left")?;
            let markdown = req_field(obj, "markdown")?;
            Ok(EditorAction::ImportMarkdownTable {
                sheet,
                top_left,
                markdown,
            })
        }
        "ImportJsonRecords" => {
            let sheet = req_field(obj, "sheet")?;
            let top_left = req_field(obj, "top_left")?;
            let json = req_field(obj, "json")?;
            Ok(EditorAction::ImportJsonRecords {
                sheet,
                top_left,
                json,
            })
        }
        "AutoFillRange" => {
            let sheet = req_field(obj, "sheet")?;
            let seed_rect = req_field(obj, "seed_rect")?;
            let direction = req_field(obj, "direction")?;
            let step_count = req_field(obj, "step_count")?;
            let mode = req_field(obj, "mode")?;
            Ok(EditorAction::AutoFillRange {
                sheet,
                seed_rect,
                direction,
                step_count,
                mode,
            })
        }
        "FillDown" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::FillDown { sheet, rect })
        }
        "FillRight" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::FillRight { sheet, rect })
        }
        "UpsertDefinedName" => {
            let record = req_field(obj, "record")?;
            Ok(EditorAction::UpsertDefinedName { record })
        }
        "DeleteDefinedName" => {
            let name = req_field(obj, "name")?;
            let local_sheet_id = req_field(obj, "local_sheet_id")?;
            Ok(EditorAction::DeleteDefinedName {
                name,
                local_sheet_id,
            })
        }
        "RenameDefinedName" => {
            let old_name = req_field(obj, "old_name")?;
            let new_name = req_field(obj, "new_name")?;
            Ok(EditorAction::RenameDefinedName { old_name, new_name })
        }
        "CreateTable" => {
            let sheet = req_field(obj, "sheet")?;
            let name = req_field(obj, "name")?;
            let rect = req_field(obj, "rect")?;
            let has_headers = req_field(obj, "has_headers")?;
            Ok(EditorAction::CreateTable {
                sheet,
                name,
                rect,
                has_headers,
            })
        }
        "RenameTable" => {
            let old_name = req_field(obj, "old_name")?;
            let new_name = req_field(obj, "new_name")?;
            Ok(EditorAction::RenameTable { old_name, new_name })
        }
        "ResizeTable" => {
            let name = req_field(obj, "name")?;
            let new_rect = req_field(obj, "new_rect")?;
            Ok(EditorAction::ResizeTable { name, new_rect })
        }
        "SetTableTotalsRow" => {
            let name = req_field(obj, "name")?;
            let enabled = req_field(obj, "enabled")?;
            let functions = req_field(obj, "functions")?;
            Ok(EditorAction::SetTableTotalsRow {
                name,
                enabled,
                functions,
            })
        }
        "SetTableCalculatedColumn" => {
            let name = req_field(obj, "name")?;
            let col_name = req_field(obj, "col_name")?;
            let formula = req_field(obj, "formula")?;
            Ok(EditorAction::SetTableCalculatedColumn {
                name,
                col_name,
                formula,
            })
        }
        "DeleteTable" => {
            let name = req_field(obj, "name")?;
            let convert_to_range = req_field(obj, "convert_to_range")?;
            Ok(EditorAction::DeleteTable {
                name,
                convert_to_range,
            })
        }
        "SetAutoFilter" => {
            let sheet = req_field(obj, "sheet")?;
            let spec = req_field(obj, "spec")?;
            Ok(EditorAction::SetAutoFilter { sheet, spec })
        }
        "ApplyAutoFilter" => {
            let sheet = req_field(obj, "sheet")?;
            Ok(EditorAction::ApplyAutoFilter { sheet })
        }
        "ClearAutoFilter" => {
            let sheet = req_field(obj, "sheet")?;
            Ok(EditorAction::ClearAutoFilter { sheet })
        }
        "SortRange" => {
            let sheet = req_field(obj, "sheet")?;
            let sort_state = req_field(obj, "sort_state")?;
            let has_header = req_field(obj, "has_header")?;
            Ok(EditorAction::SortRange {
                sheet,
                sort_state,
                has_header,
            })
        }
        "AddConditionalFormatting" => {
            let sheet = req_field(obj, "sheet")?;
            let block = req_field(obj, "block")?;
            Ok(EditorAction::AddConditionalFormatting { sheet, block })
        }
        "ClearConditionalFormatting" => {
            let sheet = req_field(obj, "sheet")?;
            Ok(EditorAction::ClearConditionalFormatting { sheet })
        }
        "SetHyperlink" => {
            let sheet = req_field(obj, "sheet")?;
            let spec = req_field(obj, "spec")?;
            Ok(EditorAction::SetHyperlink { sheet, spec })
        }
        "RemoveHyperlinksInRange" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::RemoveHyperlinksInRange { sheet, rect })
        }
        "AddDataValidation" => {
            let sheet = req_field(obj, "sheet")?;
            let rule = req_field(obj, "rule")?;
            Ok(EditorAction::AddDataValidation { sheet, rule })
        }
        "ClearDataValidationsInRange" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::ClearDataValidationsInRange { sheet, rect })
        }
        "SetCellNote" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let note = req_field(obj, "note")?;
            Ok(EditorAction::SetCellNote { sheet, addr, note })
        }
        "ReplyToCellNote" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let author = req_field(obj, "author")?;
            let reply_text = req_field(obj, "reply_text")?;
            Ok(EditorAction::ReplyToCellNote {
                sheet,
                addr,
                author,
                reply_text,
            })
        }
        "SetCellNoteResolved" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            let resolved = req_field(obj, "resolved")?;
            Ok(EditorAction::SetCellNoteResolved {
                sheet,
                addr,
                resolved,
            })
        }
        "RemoveCellNote" => {
            let sheet = req_field(obj, "sheet")?;
            let addr = req_field(obj, "addr")?;
            Ok(EditorAction::RemoveCellNote { sheet, addr })
        }
        "GroupRows" => {
            let sheet = req_field(obj, "sheet")?;
            let min_row = req_field(obj, "min_row")?;
            let max_row = req_field(obj, "max_row")?;
            Ok(EditorAction::GroupRows {
                sheet,
                min_row,
                max_row,
            })
        }
        "UngroupRows" => {
            let sheet = req_field(obj, "sheet")?;
            let min_row = req_field(obj, "min_row")?;
            let max_row = req_field(obj, "max_row")?;
            Ok(EditorAction::UngroupRows {
                sheet,
                min_row,
                max_row,
            })
        }
        "SetRowGroupCollapsed" => {
            let sheet = req_field(obj, "sheet")?;
            let summary_row = req_field(obj, "summary_row")?;
            let collapsed = req_field(obj, "collapsed")?;
            Ok(EditorAction::SetRowGroupCollapsed {
                sheet,
                summary_row,
                collapsed,
            })
        }
        "GroupCols" => {
            let sheet = req_field(obj, "sheet")?;
            let min_col = req_field(obj, "min_col")?;
            let max_col = req_field(obj, "max_col")?;
            Ok(EditorAction::GroupCols {
                sheet,
                min_col,
                max_col,
            })
        }
        "UngroupCols" => {
            let sheet = req_field(obj, "sheet")?;
            let min_col = req_field(obj, "min_col")?;
            let max_col = req_field(obj, "max_col")?;
            Ok(EditorAction::UngroupCols {
                sheet,
                min_col,
                max_col,
            })
        }
        "SetPrintArea" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::SetPrintArea { sheet, rect })
        }
        "InsertManualPageBreak" => {
            let sheet = req_field(obj, "sheet")?;
            let row_after = req_field(obj, "row_after")?;
            let col_after = req_field(obj, "col_after")?;
            Ok(EditorAction::InsertManualPageBreak {
                sheet,
                row_after,
                col_after,
            })
        }
        "SetPageMargins" => {
            let sheet = req_field(obj, "sheet")?;
            let margins = req_field(obj, "margins")?;
            Ok(EditorAction::SetPageMargins { sheet, margins })
        }
        "SetPageSetup" => {
            let sheet = req_field(obj, "sheet")?;
            let setup = req_field(obj, "setup")?;
            Ok(EditorAction::SetPageSetup { sheet, setup })
        }
        "ProtectSheet" => {
            let sheet = req_field(obj, "sheet")?;
            let spec = req_field(obj, "spec")?;
            let password = req_field(obj, "password")?;
            Ok(EditorAction::ProtectSheet {
                sheet,
                spec,
                password,
            })
        }
        "UnprotectSheet" => {
            let sheet = req_field(obj, "sheet")?;
            let password = req_field(obj, "password")?;
            Ok(EditorAction::UnprotectSheet { sheet, password })
        }
        "SetRangeProtectionFlags" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let flags = req_field(obj, "flags")?;
            Ok(EditorAction::SetRangeProtectionFlags { sheet, rect, flags })
        }
        "ProtectWorkbookStructure" => {
            let lock_structure = req_field(obj, "lock_structure")?;
            let lock_windows = req_field(obj, "lock_windows")?;
            let password = req_field(obj, "password")?;
            Ok(EditorAction::ProtectWorkbookStructure {
                lock_structure,
                lock_windows,
                password,
            })
        }
        "UnprotectWorkbookStructure" => {
            let password = req_field(obj, "password")?;
            Ok(EditorAction::UnprotectWorkbookStructure { password })
        }
        "FindAll" => {
            let query = req_field(obj, "query")?;
            Ok(EditorAction::FindAll { query })
        }
        "ReplaceAll" => {
            let query = req_field(obj, "query")?;
            let replacement = req_field(obj, "replacement")?;
            let require_valid_formulas = req_field(obj, "require_valid_formulas")?;
            Ok(EditorAction::ReplaceAll {
                query,
                replacement,
                require_valid_formulas,
            })
        }
        "GoToSpecial" => {
            let sheet = req_field(obj, "sheet")?;
            let scope_rect = req_field(obj, "scope_rect")?;
            let kind = req_field(obj, "kind")?;
            Ok(EditorAction::GoToSpecial {
                sheet,
                scope_rect,
                kind,
            })
        }
        "RemoveDuplicates" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let has_header = req_field(obj, "has_header")?;
            let key_cols = req_field(obj, "key_cols")?;
            Ok(EditorAction::RemoveDuplicates {
                sheet,
                rect,
                has_header,
                key_cols,
            })
        }
        "TrimAndCleanRange" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            Ok(EditorAction::TrimAndCleanRange { sheet, rect })
        }
        "ChangeTextCaseRange" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let mode = req_field(obj, "mode")?;
            Ok(EditorAction::ChangeTextCaseRange { sheet, rect, mode })
        }
        "TextToColumns" => {
            let sheet = req_field(obj, "sheet")?;
            let source_col_rect = req_field(obj, "source_col_rect")?;
            let dest_top_left = req_field(obj, "dest_top_left")?;
            let spec = req_field(obj, "spec")?;
            Ok(EditorAction::TextToColumns {
                sheet,
                source_col_rect,
                dest_top_left,
                spec,
            })
        }
        "FlashFillColumn" => {
            let sheet = req_field(obj, "sheet")?;
            let source_col = req_field(obj, "source_col")?;
            let target_col = req_field(obj, "target_col")?;
            let min_row = req_field(obj, "min_row")?;
            let max_row = req_field(obj, "max_row")?;
            Ok(EditorAction::FlashFillColumn {
                sheet,
                source_col,
                target_col,
                min_row,
                max_row,
            })
        }
        "GoalSeek" => {
            let target_sheet = req_field(obj, "target_sheet")?;
            let target_addr = req_field(obj, "target_addr")?;
            let desired_value = req_field(obj, "desired_value")?;
            let changing_sheet = req_field(obj, "changing_sheet")?;
            let changing_addr = req_field(obj, "changing_addr")?;
            let options = req_field(obj, "options")?;
            Ok(EditorAction::GoalSeek {
                target_sheet,
                target_addr,
                desired_value,
                changing_sheet,
                changing_addr,
                options,
            })
        }
        "MaterializeDataTable2D" => {
            let sheet = req_field(obj, "sheet")?;
            let table_rect = req_field(obj, "table_rect")?;
            let row_header_input = req_field(obj, "row_header_input")?;
            let col_side_input = req_field(obj, "col_side_input")?;
            Ok(EditorAction::MaterializeDataTable2D {
                sheet,
                table_rect,
                row_header_input,
                col_side_input,
            })
        }
        "UpsertScenario" => {
            let spec = req_field(obj, "spec")?;
            Ok(EditorAction::UpsertScenario { spec })
        }
        "ApplyScenario" => {
            let name = req_field(obj, "name")?;
            Ok(EditorAction::ApplyScenario { name })
        }
        "SolveLinearModel" => {
            let model = req_field(obj, "model")?;
            Ok(EditorAction::SolveLinearModel { model })
        }
        "MaterializePivotTable" => {
            let spec = req_field(obj, "spec")?;
            Ok(EditorAction::MaterializePivotTable { spec })
        }
        "AddSparklineGroup" => {
            let sheet = req_field(obj, "sheet")?;
            let group = req_field(obj, "group")?;
            Ok(EditorAction::AddSparklineGroup { sheet, group })
        }
        "ExecuteEtlPipeline" => {
            let source_sheet = req_field(obj, "source_sheet")?;
            let source_rect = req_field(obj, "source_rect")?;
            let steps = req_field(obj, "steps")?;
            let target_sheet = req_field(obj, "target_sheet")?;
            let target_top_left = req_field(obj, "target_top_left")?;
            Ok(EditorAction::ExecuteEtlPipeline {
                source_sheet,
                source_rect,
                steps,
                target_sheet,
                target_top_left,
            })
        }
        "ConsolidateRanges" => {
            let sources = req_field(obj, "sources")?;
            let dest_sheet = req_field(obj, "dest_sheet")?;
            let dest_top_left = req_field(obj, "dest_top_left")?;
            let options = req_field(obj, "options")?;
            Ok(EditorAction::ConsolidateRanges {
                sources,
                dest_sheet,
                dest_top_left,
                options,
            })
        }
        "InsertAutomaticSubtotals" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let has_headers = req_field(obj, "has_headers")?;
            let spec = req_field(obj, "spec")?;
            Ok(EditorAction::InsertAutomaticSubtotals {
                sheet,
                rect,
                has_headers,
                spec,
            })
        }
        "SanitizeSensitiveData" => {
            let policy = req_field(obj, "policy")?;
            Ok(EditorAction::SanitizeSensitiveData { policy })
        }
        "QuickStats" => {
            let sheet = req_field(obj, "sheet")?;
            let rect = req_field(obj, "rect")?;
            let visible_only = req_field(obj, "visible_only")?;
            Ok(EditorAction::QuickStats {
                sheet,
                rect,
                visible_only,
            })
        }
        "AuditWorkbookHealth" => Ok(EditorAction::AuditWorkbookHealth),
        "ApplyCollabOp" => {
            let op = req_field(obj, "op")?;
            Ok(EditorAction::ApplyCollabOp { op })
        }
        "SetDateSystem" => {
            let date_system = req_field(obj, "date_system")?;
            Ok(EditorAction::SetDateSystem { date_system })
        }
        "SetLocale" => {
            let locale = req_field(obj, "locale")?;
            Ok(EditorAction::SetLocale { locale })
        }
        "SetCalcPr" => {
            let calc_pr = req_field(obj, "calc_pr")?;
            Ok(EditorAction::SetCalcPr { calc_pr })
        }
        "RecalculateAll" => Ok(EditorAction::RecalculateAll),
        "Undo" => Ok(EditorAction::Undo),
        "Redo" => Ok(EditorAction::Redo),
        other => Err(format!("unknown EditorAction variant '{}'", other)),
    }
}
