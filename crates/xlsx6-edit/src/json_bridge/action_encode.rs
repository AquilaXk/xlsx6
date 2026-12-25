use std::collections::BTreeMap;

use crate::EditorAction;

use super::{JsonCodec, JsonValue};

pub(super) fn encode_editor_action(action: &EditorAction) -> JsonValue {
    match action {
        EditorAction::SetUserInput {
            sheet,
            addr,
            raw_input,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetUserInput".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("raw_input".to_owned(), raw_input.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetCellValue { sheet, addr, value } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetCellValue".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("value".to_owned(), value.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetCellFormulaA1 {
            sheet,
            addr,
            formula,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetCellFormulaA1".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("formula".to_owned(), formula.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetCellFormulaR1C1 {
            sheet,
            addr,
            r1c1_formula,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetCellFormulaR1C1".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("r1c1_formula".to_owned(), r1c1_formula.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetCellFormulaLocalized {
            sheet,
            addr,
            localized_formula,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetCellFormulaLocalized".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("localized_formula".to_owned(), localized_formula.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ClearCell { sheet, addr } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("ClearCell".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ClearRangeContents { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ClearRangeContents".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ClearRangeFormats { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ClearRangeFormats".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ClearRangeAll { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ClearRangeAll".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::InsertRows {
            sheet,
            at_row,
            count,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("InsertRows".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("at_row".to_owned(), at_row.to_json());
            m.insert("count".to_owned(), count.to_json());
            JsonValue::Object(m)
        }
        EditorAction::DeleteRows {
            sheet,
            at_row,
            count,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("DeleteRows".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("at_row".to_owned(), at_row.to_json());
            m.insert("count".to_owned(), count.to_json());
            JsonValue::Object(m)
        }
        EditorAction::MoveRows {
            sheet,
            src_row,
            count,
            dst_row,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("MoveRows".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("src_row".to_owned(), src_row.to_json());
            m.insert("count".to_owned(), count.to_json());
            m.insert("dst_row".to_owned(), dst_row.to_json());
            JsonValue::Object(m)
        }
        EditorAction::InsertCols {
            sheet,
            at_col,
            count,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("InsertCols".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("at_col".to_owned(), at_col.to_json());
            m.insert("count".to_owned(), count.to_json());
            JsonValue::Object(m)
        }
        EditorAction::DeleteCols {
            sheet,
            at_col,
            count,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("DeleteCols".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("at_col".to_owned(), at_col.to_json());
            m.insert("count".to_owned(), count.to_json());
            JsonValue::Object(m)
        }
        EditorAction::MoveCols {
            sheet,
            src_col,
            count,
            dst_col,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("MoveCols".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("src_col".to_owned(), src_col.to_json());
            m.insert("count".to_owned(), count.to_json());
            m.insert("dst_col".to_owned(), dst_col.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetRowHeight {
            sheet,
            row,
            height_pt,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetRowHeight".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("row".to_owned(), row.to_json());
            m.insert("height_pt".to_owned(), height_pt.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetDefaultRowHeight { sheet, height_pt } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetDefaultRowHeight".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("height_pt".to_owned(), height_pt.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetColWidth {
            sheet,
            min_col,
            max_col,
            width_chars,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetColWidth".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_col".to_owned(), min_col.to_json());
            m.insert("max_col".to_owned(), max_col.to_json());
            m.insert("width_chars".to_owned(), width_chars.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetRowsHidden {
            sheet,
            min_row,
            max_row,
            hidden,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetRowsHidden".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_row".to_owned(), min_row.to_json());
            m.insert("max_row".to_owned(), max_row.to_json());
            m.insert("hidden".to_owned(), hidden.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetColsHidden {
            sheet,
            min_col,
            max_col,
            hidden,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetColsHidden".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_col".to_owned(), min_col.to_json());
            m.insert("max_col".to_owned(), max_col.to_json());
            m.insert("hidden".to_owned(), hidden.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AutofitColumns {
            sheet,
            min_col,
            max_col,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("AutofitColumns".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_col".to_owned(), min_col.to_json());
            m.insert("max_col".to_owned(), max_col.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AutofitRows {
            sheet,
            min_row,
            max_row,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("AutofitRows".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_row".to_owned(), min_row.to_json());
            m.insert("max_row".to_owned(), max_row.to_json());
            JsonValue::Object(m)
        }
        EditorAction::InsertSheet { at_index, name } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("InsertSheet".to_owned()));
            m.insert("at_index".to_owned(), at_index.to_json());
            m.insert("name".to_owned(), name.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RenameSheet { sheet, new_name } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("RenameSheet".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("new_name".to_owned(), new_name.to_json());
            JsonValue::Object(m)
        }
        EditorAction::DeleteSheet { sheet } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("DeleteSheet".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            JsonValue::Object(m)
        }
        EditorAction::DuplicateSheet {
            source_sheet,
            new_name,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("DuplicateSheet".to_owned()),
            );
            m.insert("source_sheet".to_owned(), source_sheet.to_json());
            m.insert("new_name".to_owned(), new_name.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ReorderSheet {
            sheet,
            target_index,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("ReorderSheet".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("target_index".to_owned(), target_index.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetSheetVisibility { sheet, visibility } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetSheetVisibility".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("visibility".to_owned(), visibility.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetSheetTabColor { sheet, color } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetSheetTabColor".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("color".to_owned(), color.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetSheetZoom { sheet, zoom_pct } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetSheetZoom".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("zoom_pct".to_owned(), zoom_pct.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetShowGridLines { sheet, visible } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetShowGridLines".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("visible".to_owned(), visible.to_json());
            JsonValue::Object(m)
        }
        EditorAction::FreezeRowsAndCols {
            sheet,
            frozen_rows,
            frozen_cols,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("FreezeRowsAndCols".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("frozen_rows".to_owned(), frozen_rows.to_json());
            m.insert("frozen_cols".to_owned(), frozen_cols.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetActiveSelection {
            sheet,
            active_cell,
            selection_rect,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetActiveSelection".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("active_cell".to_owned(), active_cell.to_json());
            m.insert("selection_rect".to_owned(), selection_rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ApplyStyleToRange { sheet, rect, style } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ApplyStyleToRange".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("style".to_owned(), style.to_json());
            JsonValue::Object(m)
        }
        EditorAction::PatchRangeStyle { sheet, rect, patch } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("PatchRangeStyle".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("patch".to_owned(), patch.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetRowDefaultStyle { sheet, row, style } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetRowDefaultStyle".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("row".to_owned(), row.to_json());
            m.insert("style".to_owned(), style.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetColDefaultStyle { sheet, col, style } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetColDefaultStyle".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("col".to_owned(), col.to_json());
            m.insert("style".to_owned(), style.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ToggleBold { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("ToggleBold".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ToggleItalic { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("ToggleItalic".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AdjustDecimalPlaces { sheet, rect, delta } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("AdjustDecimalPlaces".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("delta".to_owned(), delta.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AdjustIndent { sheet, rect, delta } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("AdjustIndent".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("delta".to_owned(), delta.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RegisterNamedCellStyle { name, style } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("RegisterNamedCellStyle".to_owned()),
            );
            m.insert("name".to_owned(), name.to_json());
            m.insert("style".to_owned(), style.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ApplyNamedCellStyle {
            sheet,
            rect,
            style_name,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ApplyNamedCellStyle".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("style_name".to_owned(), style_name.to_json());
            JsonValue::Object(m)
        }
        EditorAction::CopyFormatBrushAndApply {
            source_sheet,
            source_rect,
            dest_sheet,
            dest_rect,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("CopyFormatBrushAndApply".to_owned()),
            );
            m.insert("source_sheet".to_owned(), source_sheet.to_json());
            m.insert("source_rect".to_owned(), source_rect.to_json());
            m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
            m.insert("dest_rect".to_owned(), dest_rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetRangeBorderPreset {
            sheet,
            rect,
            preset,
            color,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetRangeBorderPreset".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("preset".to_owned(), preset.to_json());
            m.insert("color".to_owned(), color.to_json());
            JsonValue::Object(m)
        }
        EditorAction::MergeAndStyleRange {
            sheet,
            rect,
            top_left_value,
            style,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("MergeAndStyleRange".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("top_left_value".to_owned(), top_left_value.to_json());
            m.insert("style".to_owned(), style.to_json());
            JsonValue::Object(m)
        }
        EditorAction::MergeAcrossRows { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("MergeAcrossRows".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::UnmergeRange { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("UnmergeRange".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::CopyPasteRange {
            source_sheet,
            source_rect,
            dest_sheet,
            dest_top_left,
            options,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("CopyPasteRange".to_owned()),
            );
            m.insert("source_sheet".to_owned(), source_sheet.to_json());
            m.insert("source_rect".to_owned(), source_rect.to_json());
            m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
            m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
            m.insert("options".to_owned(), options.to_json());
            JsonValue::Object(m)
        }
        EditorAction::CutPasteRange {
            source_sheet,
            source_rect,
            dest_sheet,
            dest_top_left,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("CutPasteRange".to_owned()),
            );
            m.insert("source_sheet".to_owned(), source_sheet.to_json());
            m.insert("source_rect".to_owned(), source_rect.to_json());
            m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
            m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ImportDelimitedText {
            sheet,
            top_left,
            text,
            delimiter,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ImportDelimitedText".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("top_left".to_owned(), top_left.to_json());
            m.insert("text".to_owned(), text.to_json());
            m.insert("delimiter".to_owned(), delimiter.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ImportMarkdownTable {
            sheet,
            top_left,
            markdown,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ImportMarkdownTable".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("top_left".to_owned(), top_left.to_json());
            m.insert("markdown".to_owned(), markdown.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ImportJsonRecords {
            sheet,
            top_left,
            json,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ImportJsonRecords".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("top_left".to_owned(), top_left.to_json());
            m.insert("json".to_owned(), json.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AutoFillRange {
            sheet,
            seed_rect,
            direction,
            step_count,
            mode,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("AutoFillRange".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("seed_rect".to_owned(), seed_rect.to_json());
            m.insert("direction".to_owned(), direction.to_json());
            m.insert("step_count".to_owned(), step_count.to_json());
            m.insert("mode".to_owned(), mode.to_json());
            JsonValue::Object(m)
        }
        EditorAction::FillDown { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("FillDown".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::FillRight { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("FillRight".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::UpsertDefinedName { record } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("UpsertDefinedName".to_owned()),
            );
            m.insert("record".to_owned(), record.to_json());
            JsonValue::Object(m)
        }
        EditorAction::DeleteDefinedName {
            name,
            local_sheet_id,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("DeleteDefinedName".to_owned()),
            );
            m.insert("name".to_owned(), name.to_json());
            m.insert("local_sheet_id".to_owned(), local_sheet_id.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RenameDefinedName { old_name, new_name } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("RenameDefinedName".to_owned()),
            );
            m.insert("old_name".to_owned(), old_name.to_json());
            m.insert("new_name".to_owned(), new_name.to_json());
            JsonValue::Object(m)
        }
        EditorAction::CreateTable {
            sheet,
            name,
            rect,
            has_headers,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("CreateTable".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("name".to_owned(), name.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("has_headers".to_owned(), has_headers.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RenameTable { old_name, new_name } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("RenameTable".to_owned()));
            m.insert("old_name".to_owned(), old_name.to_json());
            m.insert("new_name".to_owned(), new_name.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ResizeTable { name, new_rect } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("ResizeTable".to_owned()));
            m.insert("name".to_owned(), name.to_json());
            m.insert("new_rect".to_owned(), new_rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetTableTotalsRow {
            name,
            enabled,
            functions,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetTableTotalsRow".to_owned()),
            );
            m.insert("name".to_owned(), name.to_json());
            m.insert("enabled".to_owned(), enabled.to_json());
            m.insert("functions".to_owned(), functions.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetTableCalculatedColumn {
            name,
            col_name,
            formula,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetTableCalculatedColumn".to_owned()),
            );
            m.insert("name".to_owned(), name.to_json());
            m.insert("col_name".to_owned(), col_name.to_json());
            m.insert("formula".to_owned(), formula.to_json());
            JsonValue::Object(m)
        }
        EditorAction::DeleteTable {
            name,
            convert_to_range,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("DeleteTable".to_owned()));
            m.insert("name".to_owned(), name.to_json());
            m.insert("convert_to_range".to_owned(), convert_to_range.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetAutoFilter { sheet, spec } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetAutoFilter".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("spec".to_owned(), spec.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ApplyAutoFilter { sheet } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ApplyAutoFilter".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ClearAutoFilter { sheet } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ClearAutoFilter".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SortRange {
            sheet,
            sort_state,
            has_header,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SortRange".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("sort_state".to_owned(), sort_state.to_json());
            m.insert("has_header".to_owned(), has_header.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AddConditionalFormatting { sheet, block } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("AddConditionalFormatting".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("block".to_owned(), block.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ClearConditionalFormatting { sheet } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ClearConditionalFormatting".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetHyperlink { sheet, spec } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetHyperlink".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("spec".to_owned(), spec.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RemoveHyperlinksInRange { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("RemoveHyperlinksInRange".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AddDataValidation { sheet, rule } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("AddDataValidation".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rule".to_owned(), rule.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ClearDataValidationsInRange { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ClearDataValidationsInRange".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetCellNote { sheet, addr, note } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetCellNote".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("note".to_owned(), note.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ReplyToCellNote {
            sheet,
            addr,
            author,
            reply_text,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ReplyToCellNote".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("author".to_owned(), author.to_json());
            m.insert("reply_text".to_owned(), reply_text.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetCellNoteResolved {
            sheet,
            addr,
            resolved,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetCellNoteResolved".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            m.insert("resolved".to_owned(), resolved.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RemoveCellNote { sheet, addr } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("RemoveCellNote".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("addr".to_owned(), addr.to_json());
            JsonValue::Object(m)
        }
        EditorAction::GroupRows {
            sheet,
            min_row,
            max_row,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("GroupRows".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_row".to_owned(), min_row.to_json());
            m.insert("max_row".to_owned(), max_row.to_json());
            JsonValue::Object(m)
        }
        EditorAction::UngroupRows {
            sheet,
            min_row,
            max_row,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("UngroupRows".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_row".to_owned(), min_row.to_json());
            m.insert("max_row".to_owned(), max_row.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetRowGroupCollapsed {
            sheet,
            summary_row,
            collapsed,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetRowGroupCollapsed".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("summary_row".to_owned(), summary_row.to_json());
            m.insert("collapsed".to_owned(), collapsed.to_json());
            JsonValue::Object(m)
        }
        EditorAction::GroupCols {
            sheet,
            min_col,
            max_col,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("GroupCols".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_col".to_owned(), min_col.to_json());
            m.insert("max_col".to_owned(), max_col.to_json());
            JsonValue::Object(m)
        }
        EditorAction::UngroupCols {
            sheet,
            min_col,
            max_col,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("UngroupCols".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("min_col".to_owned(), min_col.to_json());
            m.insert("max_col".to_owned(), max_col.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetPrintArea { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetPrintArea".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::InsertManualPageBreak {
            sheet,
            row_after,
            col_after,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("InsertManualPageBreak".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("row_after".to_owned(), row_after.to_json());
            m.insert("col_after".to_owned(), col_after.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetPageMargins { sheet, margins } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetPageMargins".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("margins".to_owned(), margins.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetPageSetup { sheet, setup } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetPageSetup".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("setup".to_owned(), setup.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ProtectSheet {
            sheet,
            spec,
            password,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("ProtectSheet".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("spec".to_owned(), spec.to_json());
            m.insert("password".to_owned(), password.to_json());
            JsonValue::Object(m)
        }
        EditorAction::UnprotectSheet { sheet, password } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("UnprotectSheet".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("password".to_owned(), password.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetRangeProtectionFlags { sheet, rect, flags } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetRangeProtectionFlags".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("flags".to_owned(), flags.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ProtectWorkbookStructure {
            lock_structure,
            lock_windows,
            password,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ProtectWorkbookStructure".to_owned()),
            );
            m.insert("lock_structure".to_owned(), lock_structure.to_json());
            m.insert("lock_windows".to_owned(), lock_windows.to_json());
            m.insert("password".to_owned(), password.to_json());
            JsonValue::Object(m)
        }
        EditorAction::UnprotectWorkbookStructure { password } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("UnprotectWorkbookStructure".to_owned()),
            );
            m.insert("password".to_owned(), password.to_json());
            JsonValue::Object(m)
        }
        EditorAction::FindAll { query } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("FindAll".to_owned()));
            m.insert("query".to_owned(), query.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ReplaceAll {
            query,
            replacement,
            require_valid_formulas,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("ReplaceAll".to_owned()));
            m.insert("query".to_owned(), query.to_json());
            m.insert("replacement".to_owned(), replacement.to_json());
            m.insert(
                "require_valid_formulas".to_owned(),
                require_valid_formulas.to_json(),
            );
            JsonValue::Object(m)
        }
        EditorAction::GoToSpecial {
            sheet,
            scope_rect,
            kind,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("GoToSpecial".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("scope_rect".to_owned(), scope_rect.to_json());
            m.insert("kind".to_owned(), kind.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RemoveDuplicates {
            sheet,
            rect,
            has_header,
            key_cols,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("RemoveDuplicates".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("has_header".to_owned(), has_header.to_json());
            m.insert("key_cols".to_owned(), key_cols.to_json());
            JsonValue::Object(m)
        }
        EditorAction::TrimAndCleanRange { sheet, rect } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("TrimAndCleanRange".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ChangeTextCaseRange { sheet, rect, mode } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ChangeTextCaseRange".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("mode".to_owned(), mode.to_json());
            JsonValue::Object(m)
        }
        EditorAction::TextToColumns {
            sheet,
            source_col_rect,
            dest_top_left,
            spec,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("TextToColumns".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("source_col_rect".to_owned(), source_col_rect.to_json());
            m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
            m.insert("spec".to_owned(), spec.to_json());
            JsonValue::Object(m)
        }
        EditorAction::FlashFillColumn {
            sheet,
            source_col,
            target_col,
            min_row,
            max_row,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("FlashFillColumn".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("source_col".to_owned(), source_col.to_json());
            m.insert("target_col".to_owned(), target_col.to_json());
            m.insert("min_row".to_owned(), min_row.to_json());
            m.insert("max_row".to_owned(), max_row.to_json());
            JsonValue::Object(m)
        }
        EditorAction::GoalSeek {
            target_sheet,
            target_addr,
            desired_value,
            changing_sheet,
            changing_addr,
            options,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("GoalSeek".to_owned()));
            m.insert("target_sheet".to_owned(), target_sheet.to_json());
            m.insert("target_addr".to_owned(), target_addr.to_json());
            m.insert("desired_value".to_owned(), desired_value.to_json());
            m.insert("changing_sheet".to_owned(), changing_sheet.to_json());
            m.insert("changing_addr".to_owned(), changing_addr.to_json());
            m.insert("options".to_owned(), options.to_json());
            JsonValue::Object(m)
        }
        EditorAction::MaterializeDataTable2D {
            sheet,
            table_rect,
            row_header_input,
            col_side_input,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("MaterializeDataTable2D".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("table_rect".to_owned(), table_rect.to_json());
            m.insert("row_header_input".to_owned(), row_header_input.to_json());
            m.insert("col_side_input".to_owned(), col_side_input.to_json());
            JsonValue::Object(m)
        }
        EditorAction::UpsertScenario { spec } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("UpsertScenario".to_owned()),
            );
            m.insert("spec".to_owned(), spec.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ApplyScenario { name } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ApplyScenario".to_owned()),
            );
            m.insert("name".to_owned(), name.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SolveLinearModel { model } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SolveLinearModel".to_owned()),
            );
            m.insert("model".to_owned(), model.to_json());
            JsonValue::Object(m)
        }
        EditorAction::MaterializePivotTable { spec } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("MaterializePivotTable".to_owned()),
            );
            m.insert("spec".to_owned(), spec.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AddSparklineGroup { sheet, group } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("AddSparklineGroup".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("group".to_owned(), group.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ExecuteEtlPipeline {
            source_sheet,
            source_rect,
            steps,
            target_sheet,
            target_top_left,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ExecuteEtlPipeline".to_owned()),
            );
            m.insert("source_sheet".to_owned(), source_sheet.to_json());
            m.insert("source_rect".to_owned(), source_rect.to_json());
            m.insert("steps".to_owned(), steps.to_json());
            m.insert("target_sheet".to_owned(), target_sheet.to_json());
            m.insert("target_top_left".to_owned(), target_top_left.to_json());
            JsonValue::Object(m)
        }
        EditorAction::ConsolidateRanges {
            sources,
            dest_sheet,
            dest_top_left,
            options,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ConsolidateRanges".to_owned()),
            );
            m.insert("sources".to_owned(), sources.to_json());
            m.insert("dest_sheet".to_owned(), dest_sheet.to_json());
            m.insert("dest_top_left".to_owned(), dest_top_left.to_json());
            m.insert("options".to_owned(), options.to_json());
            JsonValue::Object(m)
        }
        EditorAction::InsertAutomaticSubtotals {
            sheet,
            rect,
            has_headers,
            spec,
        } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("InsertAutomaticSubtotals".to_owned()),
            );
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("has_headers".to_owned(), has_headers.to_json());
            m.insert("spec".to_owned(), spec.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SanitizeSensitiveData { policy } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SanitizeSensitiveData".to_owned()),
            );
            m.insert("policy".to_owned(), policy.to_json());
            JsonValue::Object(m)
        }
        EditorAction::QuickStats {
            sheet,
            rect,
            visible_only,
        } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("QuickStats".to_owned()));
            m.insert("sheet".to_owned(), sheet.to_json());
            m.insert("rect".to_owned(), rect.to_json());
            m.insert("visible_only".to_owned(), visible_only.to_json());
            JsonValue::Object(m)
        }
        EditorAction::AuditWorkbookHealth => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("AuditWorkbookHealth".to_owned()),
            );
            JsonValue::Object(m)
        }
        EditorAction::ApplyCollabOp { op } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("ApplyCollabOp".to_owned()),
            );
            m.insert("op".to_owned(), op.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetDateSystem { date_system } => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("SetDateSystem".to_owned()),
            );
            m.insert("date_system".to_owned(), date_system.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetLocale { locale } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetLocale".to_owned()));
            m.insert("locale".to_owned(), locale.to_json());
            JsonValue::Object(m)
        }
        EditorAction::SetCalcPr { calc_pr } => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("SetCalcPr".to_owned()));
            m.insert("calc_pr".to_owned(), calc_pr.to_json());
            JsonValue::Object(m)
        }
        EditorAction::RecalculateAll => {
            let mut m = BTreeMap::new();
            m.insert(
                "type".to_owned(),
                JsonValue::Str("RecalculateAll".to_owned()),
            );
            JsonValue::Object(m)
        }
        EditorAction::Undo => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("Undo".to_owned()));
            JsonValue::Object(m)
        }
        EditorAction::Redo => {
            let mut m = BTreeMap::new();
            m.insert("type".to_owned(), JsonValue::Str("Redo".to_owned()));
            JsonValue::Object(m)
        }
    }
}
