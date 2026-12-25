use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId};

use crate::{EngineError, PasteMode, PasteSpecialOptions};

use super::EditorAction;

fn wire_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\p"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

fn wire_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                '\\' => out.push('\\'),
                'p' => out.push('|'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn encode_cell_value_wire(v: &CellValue) -> String {
    match v {
        CellValue::Blank => "B:".to_owned(),
        CellValue::Number(n) => format!("N:{:016x}", n.to_bits()),
        CellValue::Text(s) => format!("T:{}", wire_escape(s)),
        CellValue::Bool(b) => format!("L:{}", if *b { 1 } else { 0 }),
        CellValue::Error(e) => format!("E:{}", e.as_excel_str()),
    }
}

fn decode_cell_value_wire(tok: &str) -> Result<CellValue, EngineError> {
    if tok == "B:" {
        return Ok(CellValue::Blank);
    }
    if let Some(hex) = tok.strip_prefix("N:") {
        let bits = u64::from_str_radix(hex, 16)
            .map_err(|_| EngineError::InvalidActionPayload("bad float hex in wire".to_owned()))?;
        return Ok(CellValue::Number(f64::from_bits(bits)));
    }
    if let Some(rest) = tok.strip_prefix("T:") {
        return Ok(CellValue::Text(wire_unescape(rest)));
    }
    if let Some(b) = tok.strip_prefix("L:") {
        return Ok(CellValue::Bool(b == "1"));
    }
    if let Some(es) = tok.strip_prefix("E:") {
        let err = xlsx6_grid::CalcError::from_excel_str(es)
            .ok_or_else(|| EngineError::InvalidActionPayload(format!("bad CalcError '{}'", es)))?;
        return Ok(CellValue::Error(err));
    }
    Err(EngineError::InvalidActionPayload(format!(
        "unrecognized wire CellValue '{}'",
        tok
    )))
}

/// Encodes a single `EditorAction` into the line-oriented text wire format.
pub fn encode_action_wire(action: &EditorAction) -> Result<String, EngineError> {
    let line = match action {
        EditorAction::SetUserInput {
            sheet,
            addr,
            raw_input,
        } => format!(
            "SET_INPUT|{}|{}|{}",
            sheet.0,
            addr.to_a1(),
            wire_escape(raw_input)
        ),
        EditorAction::SetCellValue { sheet, addr, value } => format!(
            "SET_VAL|{}|{}|{}",
            sheet.0,
            addr.to_a1(),
            encode_cell_value_wire(value)
        ),
        EditorAction::SetCellFormulaA1 {
            sheet,
            addr,
            formula,
        } => format!(
            "SET_FML|{}|{}|{}",
            sheet.0,
            addr.to_a1(),
            wire_escape(formula)
        ),
        EditorAction::SetCellFormulaR1C1 {
            sheet,
            addr,
            r1c1_formula,
        } => format!(
            "SET_R1C1|{}|{}|{}",
            sheet.0,
            addr.to_a1(),
            wire_escape(r1c1_formula)
        ),
        EditorAction::ClearCell { sheet, addr } => {
            format!("CLR_CELL|{}|{}", sheet.0, addr.to_a1())
        }
        EditorAction::ClearRangeContents { sheet, rect } => {
            format!("CLR_CONT|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::ClearRangeFormats { sheet, rect } => {
            format!("CLR_FMT|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::ClearRangeAll { sheet, rect } => {
            format!("CLR_ALL|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::InsertRows {
            sheet,
            at_row,
            count,
        } => format!("INS_ROWS|{}|{}|{}", sheet.0, at_row, count),
        EditorAction::DeleteRows {
            sheet,
            at_row,
            count,
        } => format!("DEL_ROWS|{}|{}|{}", sheet.0, at_row, count),
        EditorAction::MoveRows {
            sheet,
            src_row,
            count,
            dst_row,
        } => format!("MOV_ROWS|{}|{}|{}|{}", sheet.0, src_row, count, dst_row),
        EditorAction::InsertCols {
            sheet,
            at_col,
            count,
        } => format!("INS_COLS|{}|{}|{}", sheet.0, at_col, count),
        EditorAction::DeleteCols {
            sheet,
            at_col,
            count,
        } => format!("DEL_COLS|{}|{}|{}", sheet.0, at_col, count),
        EditorAction::MoveCols {
            sheet,
            src_col,
            count,
            dst_col,
        } => format!("MOV_COLS|{}|{}|{}|{}", sheet.0, src_col, count, dst_col),
        EditorAction::SetRowHeight {
            sheet,
            row,
            height_pt,
        } => format!("ROW_H|{}|{}|{:016x}", sheet.0, row, height_pt.to_bits()),
        EditorAction::SetColWidth {
            sheet,
            min_col,
            max_col,
            width_chars,
        } => format!(
            "COL_W|{}|{}|{}|{:016x}",
            sheet.0,
            min_col,
            max_col,
            width_chars.to_bits()
        ),
        EditorAction::SetRowsHidden {
            sheet,
            min_row,
            max_row,
            hidden,
        } => format!(
            "ROW_HID|{}|{}|{}|{}",
            sheet.0,
            min_row,
            max_row,
            u8::from(*hidden)
        ),
        EditorAction::SetColsHidden {
            sheet,
            min_col,
            max_col,
            hidden,
        } => format!(
            "COL_HID|{}|{}|{}|{}",
            sheet.0,
            min_col,
            max_col,
            u8::from(*hidden)
        ),
        EditorAction::InsertSheet { at_index, name } => {
            format!("INS_SH|{}|{}", at_index, wire_escape(name))
        }
        EditorAction::RenameSheet { sheet, new_name } => {
            format!("REN_SH|{}|{}", sheet.0, wire_escape(new_name))
        }
        EditorAction::DeleteSheet { sheet } => format!("DEL_SH|{}", sheet.0),
        EditorAction::DuplicateSheet {
            source_sheet,
            new_name,
        } => format!("DUP_SH|{}|{}", source_sheet.0, wire_escape(new_name)),
        EditorAction::ReorderSheet {
            sheet,
            target_index,
        } => format!("ORD_SH|{}|{}", sheet.0, target_index),
        EditorAction::FreezeRowsAndCols {
            sheet,
            frozen_rows,
            frozen_cols,
        } => format!("FREEZE|{}|{}|{}", sheet.0, frozen_rows, frozen_cols),
        EditorAction::ToggleBold { sheet, rect } => {
            format!("TOG_BOLD|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::ToggleItalic { sheet, rect } => {
            format!("TOG_ITAL|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::AdjustDecimalPlaces { sheet, rect, delta } => {
            format!("ADJ_DEC|{}|{}|{}", sheet.0, rect.to_a1_range(), delta)
        }
        EditorAction::AdjustIndent { sheet, rect, delta } => {
            format!("ADJ_IND|{}|{}|{}", sheet.0, rect.to_a1_range(), delta)
        }
        EditorAction::ApplyNamedCellStyle {
            sheet,
            rect,
            style_name,
        } => format!(
            "NAMED_ST|{}|{}|{}",
            sheet.0,
            rect.to_a1_range(),
            wire_escape(style_name)
        ),
        EditorAction::MergeAcrossRows { sheet, rect } => {
            format!("MRG_ACROSS|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::UnmergeRange { sheet, rect } => {
            format!("UNMERGE|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::CutPasteRange {
            source_sheet,
            source_rect,
            dest_sheet,
            dest_top_left,
        } => format!(
            "CUT_PASTE|{}|{}|{}|{}",
            source_sheet.0,
            source_rect.to_a1_range(),
            dest_sheet.0,
            dest_top_left.to_a1()
        ),
        EditorAction::CopyPasteRange {
            source_sheet,
            source_rect,
            dest_sheet,
            dest_top_left,
            options,
        } => {
            let mode_code = match options.mode {
                PasteMode::All => 0u8,
                PasteMode::ValuesOnly => 1,
                PasteMode::FormulasOnly => 2,
                PasteMode::FormatsOnly => 3,
                PasteMode::ValuesAndNumberFormats => 4,
                PasteMode::FormulasAndNumberFormats => 5,
                PasteMode::AllExceptBorders => 6,
                PasteMode::ColumnWidthsOnly => 7,
            };
            format!(
                "COPY_PASTE|{}|{}|{}|{}|{}|{}|{}",
                source_sheet.0,
                source_rect.to_a1_range(),
                dest_sheet.0,
                dest_top_left.to_a1(),
                mode_code,
                u8::from(options.skip_blanks),
                u8::from(options.transpose)
            )
        }
        EditorAction::FillDown { sheet, rect } => {
            format!("FILL_DN|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::FillRight { sheet, rect } => {
            format!("FILL_RT|{}|{}", sheet.0, rect.to_a1_range())
        }
        EditorAction::CreateTable {
            sheet,
            name,
            rect,
            has_headers,
        } => format!(
            "MK_TBL|{}|{}|{}|{}",
            sheet.0,
            wire_escape(name),
            rect.to_a1_range(),
            u8::from(*has_headers)
        ),
        EditorAction::RecalculateAll => "RECALC_ALL".to_owned(),
        EditorAction::Undo => "UNDO".to_owned(),
        EditorAction::Redo => "REDO".to_owned(),
        other => format!(
            "JSON|{}",
            crate::json_bridge::encode_editor_action_json(other)
        ),
    };
    Ok(line)
}

/// Decodes a single line-oriented wire-format command back into an `EditorAction`.
pub fn decode_action_wire(line: &str) -> Result<EditorAction, EngineError> {
    let trimmed = line.trim();
    if let Some(json_payload) = trimmed.strip_prefix("JSON|") {
        return crate::json_bridge::decode_editor_action_json(json_payload);
    }
    if trimmed.starts_with('{') {
        return crate::json_bridge::decode_editor_action_json(trimmed);
    }
    let parts: Vec<&str> = trimmed.split('|').collect();
    let op = *parts.first().unwrap_or(&"");

    let parse_sid = |idx: usize| -> Result<SheetId, EngineError> {
        let v: u16 = parts
            .get(idx)
            .ok_or_else(|| EngineError::InvalidActionPayload("missing sheet id".to_owned()))?
            .parse()
            .map_err(|_| EngineError::InvalidActionPayload("invalid sheet id".to_owned()))?;
        Ok(SheetId(v))
    };
    let parse_addr = |idx: usize| -> Result<CellAddr, EngineError> {
        let s = parts
            .get(idx)
            .ok_or_else(|| EngineError::InvalidActionPayload("missing CellAddr".to_owned()))?;
        Ok(CellAddr::from_a1(s)?)
    };
    let parse_rect = |idx: usize| -> Result<CellRect, EngineError> {
        let s = parts
            .get(idx)
            .ok_or_else(|| EngineError::InvalidActionPayload("missing CellRect".to_owned()))?;
        Ok(CellRect::from_a1_range(s)?)
    };
    let parse_u32 = |idx: usize| -> Result<u32, EngineError> {
        parts
            .get(idx)
            .ok_or_else(|| EngineError::InvalidActionPayload("missing u32".to_owned()))?
            .parse()
            .map_err(|_| EngineError::InvalidActionPayload("invalid u32".to_owned()))
    };
    let parse_u16 = |idx: usize| -> Result<u16, EngineError> {
        parts
            .get(idx)
            .ok_or_else(|| EngineError::InvalidActionPayload("missing u16".to_owned()))?
            .parse()
            .map_err(|_| EngineError::InvalidActionPayload("invalid u16".to_owned()))
    };

    match op {
        "SET_INPUT" => Ok(EditorAction::SetUserInput {
            sheet: parse_sid(1)?,
            addr: parse_addr(2)?,
            raw_input: wire_unescape(parts.get(3).copied().unwrap_or("")),
        }),
        "SET_VAL" => Ok(EditorAction::SetCellValue {
            sheet: parse_sid(1)?,
            addr: parse_addr(2)?,
            value: decode_cell_value_wire(parts.get(3).copied().unwrap_or(""))?,
        }),
        "SET_FML" => Ok(EditorAction::SetCellFormulaA1 {
            sheet: parse_sid(1)?,
            addr: parse_addr(2)?,
            formula: wire_unescape(parts.get(3).copied().unwrap_or("")),
        }),
        "SET_R1C1" => Ok(EditorAction::SetCellFormulaR1C1 {
            sheet: parse_sid(1)?,
            addr: parse_addr(2)?,
            r1c1_formula: wire_unescape(parts.get(3).copied().unwrap_or("")),
        }),
        "CLR_CELL" => Ok(EditorAction::ClearCell {
            sheet: parse_sid(1)?,
            addr: parse_addr(2)?,
        }),
        "CLR_CONT" => Ok(EditorAction::ClearRangeContents {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "CLR_FMT" => Ok(EditorAction::ClearRangeFormats {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "CLR_ALL" => Ok(EditorAction::ClearRangeAll {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "INS_ROWS" => Ok(EditorAction::InsertRows {
            sheet: parse_sid(1)?,
            at_row: parse_u32(2)?,
            count: parse_u32(3)?,
        }),
        "DEL_ROWS" => Ok(EditorAction::DeleteRows {
            sheet: parse_sid(1)?,
            at_row: parse_u32(2)?,
            count: parse_u32(3)?,
        }),
        "MOV_ROWS" => Ok(EditorAction::MoveRows {
            sheet: parse_sid(1)?,
            src_row: parse_u32(2)?,
            count: parse_u32(3)?,
            dst_row: parse_u32(4)?,
        }),
        "INS_COLS" => Ok(EditorAction::InsertCols {
            sheet: parse_sid(1)?,
            at_col: parse_u16(2)?,
            count: parse_u16(3)?,
        }),
        "DEL_COLS" => Ok(EditorAction::DeleteCols {
            sheet: parse_sid(1)?,
            at_col: parse_u16(2)?,
            count: parse_u16(3)?,
        }),
        "MOV_COLS" => Ok(EditorAction::MoveCols {
            sheet: parse_sid(1)?,
            src_col: parse_u16(2)?,
            count: parse_u16(3)?,
            dst_col: parse_u16(4)?,
        }),
        "ROW_H" => {
            let bits = u64::from_str_radix(parts.get(3).copied().unwrap_or("0"), 16)
                .map_err(|_| EngineError::InvalidActionPayload("bad float hex".to_owned()))?;
            Ok(EditorAction::SetRowHeight {
                sheet: parse_sid(1)?,
                row: parse_u32(2)?,
                height_pt: f64::from_bits(bits),
            })
        }
        "COL_W" => {
            let bits = u64::from_str_radix(parts.get(4).copied().unwrap_or("0"), 16)
                .map_err(|_| EngineError::InvalidActionPayload("bad float hex".to_owned()))?;
            Ok(EditorAction::SetColWidth {
                sheet: parse_sid(1)?,
                min_col: parse_u16(2)?,
                max_col: parse_u16(3)?,
                width_chars: f64::from_bits(bits),
            })
        }
        "ROW_HID" => Ok(EditorAction::SetRowsHidden {
            sheet: parse_sid(1)?,
            min_row: parse_u32(2)?,
            max_row: parse_u32(3)?,
            hidden: parts.get(4).copied() == Some("1"),
        }),
        "COL_HID" => Ok(EditorAction::SetColsHidden {
            sheet: parse_sid(1)?,
            min_col: parse_u16(2)?,
            max_col: parse_u16(3)?,
            hidden: parts.get(4).copied() == Some("1"),
        }),
        "INS_SH" => Ok(EditorAction::InsertSheet {
            at_index: parse_u32(1)? as usize,
            name: wire_unescape(parts.get(2).copied().unwrap_or("")),
        }),
        "REN_SH" => Ok(EditorAction::RenameSheet {
            sheet: parse_sid(1)?,
            new_name: wire_unescape(parts.get(2).copied().unwrap_or("")),
        }),
        "DEL_SH" => Ok(EditorAction::DeleteSheet {
            sheet: parse_sid(1)?,
        }),
        "DUP_SH" => Ok(EditorAction::DuplicateSheet {
            source_sheet: parse_sid(1)?,
            new_name: wire_unescape(parts.get(2).copied().unwrap_or("")),
        }),
        "ORD_SH" => Ok(EditorAction::ReorderSheet {
            sheet: parse_sid(1)?,
            target_index: parse_u32(2)? as usize,
        }),
        "FREEZE" => Ok(EditorAction::FreezeRowsAndCols {
            sheet: parse_sid(1)?,
            frozen_rows: parse_u32(2)?,
            frozen_cols: parse_u16(3)?,
        }),
        "TOG_BOLD" => Ok(EditorAction::ToggleBold {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "TOG_ITAL" => Ok(EditorAction::ToggleItalic {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "ADJ_DEC" => Ok(EditorAction::AdjustDecimalPlaces {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
            delta: parts.get(3).and_then(|s| s.parse::<i8>().ok()).unwrap_or(0),
        }),
        "ADJ_IND" => Ok(EditorAction::AdjustIndent {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
            delta: parts.get(3).and_then(|s| s.parse::<i8>().ok()).unwrap_or(0),
        }),
        "NAMED_ST" => Ok(EditorAction::ApplyNamedCellStyle {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
            style_name: wire_unescape(parts.get(3).copied().unwrap_or("")),
        }),
        "MRG_ACROSS" => Ok(EditorAction::MergeAcrossRows {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "UNMERGE" => Ok(EditorAction::UnmergeRange {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "CUT_PASTE" => Ok(EditorAction::CutPasteRange {
            source_sheet: parse_sid(1)?,
            source_rect: parse_rect(2)?,
            dest_sheet: parse_sid(3)?,
            dest_top_left: parse_addr(4)?,
        }),
        "COPY_PASTE" => {
            let mode = match parts.get(5).copied().unwrap_or("0") {
                "1" => PasteMode::ValuesOnly,
                "2" => PasteMode::FormulasOnly,
                "3" => PasteMode::FormatsOnly,
                "4" => PasteMode::ValuesAndNumberFormats,
                "5" => PasteMode::FormulasAndNumberFormats,
                "6" => PasteMode::AllExceptBorders,
                "7" => PasteMode::ColumnWidthsOnly,
                _ => PasteMode::All,
            };
            let opts = PasteSpecialOptions {
                mode,
                skip_blanks: parts.get(6).copied() == Some("1"),
                transpose: parts.get(7).copied() == Some("1"),
                ..PasteSpecialOptions::default()
            };
            Ok(EditorAction::CopyPasteRange {
                source_sheet: parse_sid(1)?,
                source_rect: parse_rect(2)?,
                dest_sheet: parse_sid(3)?,
                dest_top_left: parse_addr(4)?,
                options: opts,
            })
        }
        "FILL_DN" => Ok(EditorAction::FillDown {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "FILL_RT" => Ok(EditorAction::FillRight {
            sheet: parse_sid(1)?,
            rect: parse_rect(2)?,
        }),
        "MK_TBL" => Ok(EditorAction::CreateTable {
            sheet: parse_sid(1)?,
            name: wire_unescape(parts.get(2).copied().unwrap_or("")),
            rect: parse_rect(3)?,
            has_headers: parts.get(4).copied() == Some("1"),
        }),
        "RECALC_ALL" => Ok(EditorAction::RecalculateAll),
        "UNDO" => Ok(EditorAction::Undo),
        "REDO" => Ok(EditorAction::Redo),
        other => Err(EngineError::InvalidActionPayload(format!(
            "unknown wire opcode '{}'",
            other
        ))),
    }
}

/// Encodes a slice of `EditorAction` items into a newline-delimited wire payload.
pub fn encode_action_batch_wire(actions: &[EditorAction]) -> Result<String, EngineError> {
    let mut lines = Vec::with_capacity(actions.len());
    for act in actions {
        lines.push(encode_action_wire(act)?);
    }
    Ok(lines.join("\n"))
}

/// Decodes a newline-delimited wire payload into a `Vec<EditorAction>`.
pub fn decode_action_batch_wire(payload: &str) -> Result<Vec<EditorAction>, EngineError> {
    let mut out = Vec::new();
    for line in payload.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push(decode_action_wire(trimmed)?);
    }
    Ok(out)
}
