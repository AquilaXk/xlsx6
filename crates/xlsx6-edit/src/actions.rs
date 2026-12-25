use xlsx6_formula::FillAxisDirection;
use xlsx6_grid::{
    AutoFilterSpec, BorderKind, CalcPrSpec, CellAddr, CellRect, CellValue, ColorSpec,
    ConditionalFormattingBlock, DateSystem, DefinedNameRecord, GridLocaleId, HyperlinkSpec,
    PageMargins, PageSetup, SheetId, SheetVisibility, SortStateSpec, Sqref, Style,
};

use crate::{
    BorderPreset, CellInput, CellNote, CellProtectionFlags, CollabOp, ConsolidateOptions,
    DataValidationRule, DeduplicateReport, EngineError, EtlStep, FillSeriesMode, FindMatch,
    FindQuery, GoToSpecialKind, GoalSeekOptions, GoalSeekReport, PasteMode, PasteSpecialOptions,
    PivotTableSpec, QueryDataFrame, ReplaceReport, SanitizationReport, ScenarioSpec,
    SelectionQuickStats, SheetProtectionSpec, SolverSolutionReport, SparklineGroupSpec,
    SpreadsheetSolverModel, StylePatch, SubtotalSpec, TableTotalsFn, TextCaseTransform,
    TextToColumnsSpec, ThreadedReply, WorkbookEngine, WorkbookHealthReport,
    WorkbookSanitizerPolicy,
};

#[derive(Debug, Clone, PartialEq)]
pub enum EditorAction {
    SetUserInput {
        sheet: SheetId,
        addr: CellAddr,
        raw_input: String,
    },
    SetCellValue {
        sheet: SheetId,
        addr: CellAddr,
        value: CellValue,
    },
    SetCellFormulaA1 {
        sheet: SheetId,
        addr: CellAddr,
        formula: String,
    },
    SetCellFormulaR1C1 {
        sheet: SheetId,
        addr: CellAddr,
        r1c1_formula: String,
    },
    SetCellFormulaLocalized {
        sheet: SheetId,
        addr: CellAddr,
        localized_formula: String,
    },
    ClearCell {
        sheet: SheetId,
        addr: CellAddr,
    },
    ClearRangeContents {
        sheet: SheetId,
        rect: CellRect,
    },
    ClearRangeFormats {
        sheet: SheetId,
        rect: CellRect,
    },
    ClearRangeAll {
        sheet: SheetId,
        rect: CellRect,
    },
    InsertRows {
        sheet: SheetId,
        at_row: u32,
        count: u32,
    },
    DeleteRows {
        sheet: SheetId,
        at_row: u32,
        count: u32,
    },
    MoveRows {
        sheet: SheetId,
        src_row: u32,
        count: u32,
        dst_row: u32,
    },
    InsertCols {
        sheet: SheetId,
        at_col: u16,
        count: u16,
    },
    DeleteCols {
        sheet: SheetId,
        at_col: u16,
        count: u16,
    },
    MoveCols {
        sheet: SheetId,
        src_col: u16,
        count: u16,
        dst_col: u16,
    },
    SetRowHeight {
        sheet: SheetId,
        row: u32,
        height_pt: f64,
    },
    SetDefaultRowHeight {
        sheet: SheetId,
        height_pt: f64,
    },
    SetColWidth {
        sheet: SheetId,
        min_col: u16,
        max_col: u16,
        width_chars: f64,
    },
    SetRowsHidden {
        sheet: SheetId,
        min_row: u32,
        max_row: u32,
        hidden: bool,
    },
    SetColsHidden {
        sheet: SheetId,
        min_col: u16,
        max_col: u16,
        hidden: bool,
    },
    AutofitColumns {
        sheet: SheetId,
        min_col: u16,
        max_col: u16,
    },
    AutofitRows {
        sheet: SheetId,
        min_row: u32,
        max_row: u32,
    },
    InsertSheet {
        at_index: usize,
        name: String,
    },
    RenameSheet {
        sheet: SheetId,
        new_name: String,
    },
    DeleteSheet {
        sheet: SheetId,
    },
    DuplicateSheet {
        source_sheet: SheetId,
        new_name: String,
    },
    ReorderSheet {
        sheet: SheetId,
        target_index: usize,
    },
    SetSheetVisibility {
        sheet: SheetId,
        visibility: SheetVisibility,
    },
    SetSheetTabColor {
        sheet: SheetId,
        color: Option<ColorSpec>,
    },
    SetSheetZoom {
        sheet: SheetId,
        zoom_pct: u16,
    },
    SetShowGridLines {
        sheet: SheetId,
        visible: bool,
    },
    FreezeRowsAndCols {
        sheet: SheetId,
        frozen_rows: u32,
        frozen_cols: u16,
    },
    SetActiveSelection {
        sheet: SheetId,
        active_cell: CellAddr,
        selection_rect: CellRect,
    },
    ApplyStyleToRange {
        sheet: SheetId,
        rect: CellRect,
        style: Style,
    },
    PatchRangeStyle {
        sheet: SheetId,
        rect: CellRect,
        patch: StylePatch,
    },
    SetRowDefaultStyle {
        sheet: SheetId,
        row: u32,
        style: Option<Style>,
    },
    SetColDefaultStyle {
        sheet: SheetId,
        col: u16,
        style: Option<Style>,
    },
    ToggleBold {
        sheet: SheetId,
        rect: CellRect,
    },
    ToggleItalic {
        sheet: SheetId,
        rect: CellRect,
    },
    AdjustDecimalPlaces {
        sheet: SheetId,
        rect: CellRect,
        delta: i8,
    },
    AdjustIndent {
        sheet: SheetId,
        rect: CellRect,
        delta: i8,
    },
    RegisterNamedCellStyle {
        name: String,
        style: Style,
    },
    ApplyNamedCellStyle {
        sheet: SheetId,
        rect: CellRect,
        style_name: String,
    },
    CopyFormatBrushAndApply {
        source_sheet: SheetId,
        source_rect: CellRect,
        dest_sheet: SheetId,
        dest_rect: CellRect,
    },
    SetRangeBorderPreset {
        sheet: SheetId,
        rect: CellRect,
        preset: BorderPreset,
        color: ColorSpec,
    },
    MergeAndStyleRange {
        sheet: SheetId,
        rect: CellRect,
        top_left_value: CellValue,
        style: Style,
    },
    MergeAcrossRows {
        sheet: SheetId,
        rect: CellRect,
    },
    UnmergeRange {
        sheet: SheetId,
        rect: CellRect,
    },
    CopyPasteRange {
        source_sheet: SheetId,
        source_rect: CellRect,
        dest_sheet: SheetId,
        dest_top_left: CellAddr,
        options: PasteSpecialOptions,
    },
    CutPasteRange {
        source_sheet: SheetId,
        source_rect: CellRect,
        dest_sheet: SheetId,
        dest_top_left: CellAddr,
    },
    ImportDelimitedText {
        sheet: SheetId,
        top_left: CellAddr,
        text: String,
        delimiter: char,
    },
    ImportMarkdownTable {
        sheet: SheetId,
        top_left: CellAddr,
        markdown: String,
    },
    ImportJsonRecords {
        sheet: SheetId,
        top_left: CellAddr,
        json: String,
    },
    AutoFillRange {
        sheet: SheetId,
        seed_rect: CellRect,
        direction: FillAxisDirection,
        step_count: u32,
        mode: FillSeriesMode,
    },
    FillDown {
        sheet: SheetId,
        rect: CellRect,
    },
    FillRight {
        sheet: SheetId,
        rect: CellRect,
    },
    UpsertDefinedName {
        record: DefinedNameRecord,
    },
    DeleteDefinedName {
        name: String,
        local_sheet_id: Option<u16>,
    },
    RenameDefinedName {
        old_name: String,
        new_name: String,
    },
    CreateTable {
        sheet: SheetId,
        name: String,
        rect: CellRect,
        has_headers: bool,
    },
    RenameTable {
        old_name: String,
        new_name: String,
    },
    ResizeTable {
        name: String,
        new_rect: CellRect,
    },
    SetTableTotalsRow {
        name: String,
        enabled: bool,
        functions: Vec<(u16, TableTotalsFn)>,
    },
    SetTableCalculatedColumn {
        name: String,
        col_name: String,
        formula: String,
    },
    DeleteTable {
        name: String,
        convert_to_range: bool,
    },
    SetAutoFilter {
        sheet: SheetId,
        spec: AutoFilterSpec,
    },
    ApplyAutoFilter {
        sheet: SheetId,
    },
    ClearAutoFilter {
        sheet: SheetId,
    },
    SortRange {
        sheet: SheetId,
        sort_state: SortStateSpec,
        has_header: bool,
    },
    AddConditionalFormatting {
        sheet: SheetId,
        block: ConditionalFormattingBlock,
    },
    ClearConditionalFormatting {
        sheet: SheetId,
    },
    SetHyperlink {
        sheet: SheetId,
        spec: HyperlinkSpec,
    },
    RemoveHyperlinksInRange {
        sheet: SheetId,
        rect: CellRect,
    },
    AddDataValidation {
        sheet: SheetId,
        rule: DataValidationRule,
    },
    ClearDataValidationsInRange {
        sheet: SheetId,
        rect: CellRect,
    },
    SetCellNote {
        sheet: SheetId,
        addr: CellAddr,
        note: CellNote,
    },
    ReplyToCellNote {
        sheet: SheetId,
        addr: CellAddr,
        author: String,
        reply_text: String,
    },
    SetCellNoteResolved {
        sheet: SheetId,
        addr: CellAddr,
        resolved: bool,
    },
    RemoveCellNote {
        sheet: SheetId,
        addr: CellAddr,
    },
    GroupRows {
        sheet: SheetId,
        min_row: u32,
        max_row: u32,
    },
    UngroupRows {
        sheet: SheetId,
        min_row: u32,
        max_row: u32,
    },
    SetRowGroupCollapsed {
        sheet: SheetId,
        summary_row: u32,
        collapsed: bool,
    },
    GroupCols {
        sheet: SheetId,
        min_col: u16,
        max_col: u16,
    },
    UngroupCols {
        sheet: SheetId,
        min_col: u16,
        max_col: u16,
    },
    SetPrintArea {
        sheet: SheetId,
        rect: Option<CellRect>,
    },
    InsertManualPageBreak {
        sheet: SheetId,
        row_after: Option<u32>,
        col_after: Option<u16>,
    },
    SetPageMargins {
        sheet: SheetId,
        margins: PageMargins,
    },
    SetPageSetup {
        sheet: SheetId,
        setup: PageSetup,
    },
    ProtectSheet {
        sheet: SheetId,
        spec: SheetProtectionSpec,
        password: Option<String>,
    },
    UnprotectSheet {
        sheet: SheetId,
        password: Option<String>,
    },
    SetRangeProtectionFlags {
        sheet: SheetId,
        rect: CellRect,
        flags: CellProtectionFlags,
    },
    ProtectWorkbookStructure {
        lock_structure: bool,
        lock_windows: bool,
        password: Option<String>,
    },
    UnprotectWorkbookStructure {
        password: Option<String>,
    },
    FindAll {
        query: FindQuery,
    },
    ReplaceAll {
        query: FindQuery,
        replacement: String,
        require_valid_formulas: bool,
    },
    GoToSpecial {
        sheet: SheetId,
        scope_rect: Option<CellRect>,
        kind: GoToSpecialKind,
    },
    RemoveDuplicates {
        sheet: SheetId,
        rect: CellRect,
        has_header: bool,
        key_cols: Vec<u16>,
    },
    TrimAndCleanRange {
        sheet: SheetId,
        rect: CellRect,
    },
    ChangeTextCaseRange {
        sheet: SheetId,
        rect: CellRect,
        mode: TextCaseTransform,
    },
    TextToColumns {
        sheet: SheetId,
        source_col_rect: CellRect,
        dest_top_left: Option<CellAddr>,
        spec: TextToColumnsSpec,
    },
    FlashFillColumn {
        sheet: SheetId,
        source_col: u16,
        target_col: u16,
        min_row: u32,
        max_row: u32,
    },
    GoalSeek {
        target_sheet: SheetId,
        target_addr: CellAddr,
        desired_value: f64,
        changing_sheet: SheetId,
        changing_addr: CellAddr,
        options: GoalSeekOptions,
    },
    MaterializeDataTable2D {
        sheet: SheetId,
        table_rect: CellRect,
        row_header_input: CellAddr,
        col_side_input: CellAddr,
    },
    UpsertScenario {
        spec: ScenarioSpec,
    },
    ApplyScenario {
        name: String,
    },
    SolveLinearModel {
        model: SpreadsheetSolverModel,
    },
    MaterializePivotTable {
        spec: PivotTableSpec,
    },
    AddSparklineGroup {
        sheet: SheetId,
        group: SparklineGroupSpec,
    },
    ExecuteEtlPipeline {
        source_sheet: SheetId,
        source_rect: CellRect,
        steps: Vec<EtlStep>,
        target_sheet: SheetId,
        target_top_left: CellAddr,
    },
    ConsolidateRanges {
        sources: Vec<(SheetId, CellRect)>,
        dest_sheet: SheetId,
        dest_top_left: CellAddr,
        options: ConsolidateOptions,
    },
    InsertAutomaticSubtotals {
        sheet: SheetId,
        rect: CellRect,
        has_headers: bool,
        spec: SubtotalSpec,
    },
    SanitizeSensitiveData {
        policy: WorkbookSanitizerPolicy,
    },
    QuickStats {
        sheet: SheetId,
        rect: CellRect,
        visible_only: bool,
    },
    AuditWorkbookHealth,
    ApplyCollabOp {
        op: CollabOp,
    },
    SetDateSystem {
        date_system: DateSystem,
    },
    SetLocale {
        locale: GridLocaleId,
    },
    SetCalcPr {
        calc_pr: CalcPrSpec,
    },
    RecalculateAll,
    Undo,
    Redo,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ActionDispatchOutput {
    Unit,
    Bool(bool),
    Count(usize),
    Sheet(SheetId),
    Rect(CellRect),
    TableId(u32),
    Coords(Vec<CellAddr>),
    FindMatches(Vec<FindMatch>),
    Replace(ReplaceReport),
    Deduplicate(DeduplicateReport),
    GoalSeek(GoalSeekReport),
    Solver(SolverSolutionReport),
    Sanitized(SanitizationReport),
    Stats(SelectionQuickStats),
    Health(WorkbookHealthReport),
    DataFrame(QueryDataFrame),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MacroRecording {
    pub name: String,
    pub anchor_origin: Option<(SheetId, CellAddr)>,
    pub actions: Vec<EditorAction>,
}

impl MacroRecording {
    pub fn new(name: impl Into<String>, anchor_origin: Option<(SheetId, CellAddr)>) -> Self {
        Self {
            name: name.into(),
            anchor_origin,
            actions: Vec::new(),
        }
    }

    pub fn push(&mut self, action: EditorAction) {
        self.actions.push(action);
    }
}

fn displace_addr_by_delta(addr: CellAddr, dr: i64, dc: i64) -> Result<CellAddr, EngineError> {
    let nr = (addr.row as i64) + dr;
    let nc = (addr.col as i64) + dc;
    if nr < 1 || nc < 1 {
        return Err(EngineError::InvalidActionPayload(
            "relative macro replay shifted address out of positive bounds".to_owned(),
        ));
    }
    Ok(CellAddr::new(nr as u32, nc as u16)?)
}

fn displace_rect_by_delta(rect: CellRect, dr: i64, dc: i64) -> Result<CellRect, EngineError> {
    let a0 = displace_addr_by_delta(
        CellAddr {
            row: rect.min_row,
            col: rect.min_col,
        },
        dr,
        dc,
    )?;
    let a1 = displace_addr_by_delta(
        CellAddr {
            row: rect.max_row,
            col: rect.max_col,
        },
        dr,
        dc,
    )?;
    Ok(CellRect::from_addrs(a0, a1))
}

fn relocate_action_for_macro(
    action: &EditorAction,
    target_sheet: Option<SheetId>,
    dr: i64,
    dc: i64,
) -> Result<EditorAction, EngineError> {
    let map_s = |s: SheetId| target_sheet.unwrap_or(s);
    match action {
        EditorAction::SetUserInput {
            sheet,
            addr,
            raw_input,
        } => Ok(EditorAction::SetUserInput {
            sheet: map_s(*sheet),
            addr: displace_addr_by_delta(*addr, dr, dc)?,
            raw_input: raw_input.clone(),
        }),
        EditorAction::SetCellValue { sheet, addr, value } => Ok(EditorAction::SetCellValue {
            sheet: map_s(*sheet),
            addr: displace_addr_by_delta(*addr, dr, dc)?,
            value: value.clone(),
        }),
        EditorAction::SetCellFormulaA1 {
            sheet,
            addr,
            formula,
        } => Ok(EditorAction::SetCellFormulaA1 {
            sheet: map_s(*sheet),
            addr: displace_addr_by_delta(*addr, dr, dc)?,
            formula: formula.clone(),
        }),
        EditorAction::SetCellFormulaR1C1 {
            sheet,
            addr,
            r1c1_formula,
        } => Ok(EditorAction::SetCellFormulaR1C1 {
            sheet: map_s(*sheet),
            addr: displace_addr_by_delta(*addr, dr, dc)?,
            r1c1_formula: r1c1_formula.clone(),
        }),
        EditorAction::SetCellFormulaLocalized {
            sheet,
            addr,
            localized_formula,
        } => Ok(EditorAction::SetCellFormulaLocalized {
            sheet: map_s(*sheet),
            addr: displace_addr_by_delta(*addr, dr, dc)?,
            localized_formula: localized_formula.clone(),
        }),
        EditorAction::ClearCell { sheet, addr } => Ok(EditorAction::ClearCell {
            sheet: map_s(*sheet),
            addr: displace_addr_by_delta(*addr, dr, dc)?,
        }),
        EditorAction::ClearRangeContents { sheet, rect } => Ok(EditorAction::ClearRangeContents {
            sheet: map_s(*sheet),
            rect: displace_rect_by_delta(*rect, dr, dc)?,
        }),
        EditorAction::ToggleBold { sheet, rect } => Ok(EditorAction::ToggleBold {
            sheet: map_s(*sheet),
            rect: displace_rect_by_delta(*rect, dr, dc)?,
        }),
        EditorAction::ToggleItalic { sheet, rect } => Ok(EditorAction::ToggleItalic {
            sheet: map_s(*sheet),
            rect: displace_rect_by_delta(*rect, dr, dc)?,
        }),
        EditorAction::PatchRangeStyle { sheet, rect, patch } => Ok(EditorAction::PatchRangeStyle {
            sheet: map_s(*sheet),
            rect: displace_rect_by_delta(*rect, dr, dc)?,
            patch: patch.clone(),
        }),
        EditorAction::FillDown { sheet, rect } => Ok(EditorAction::FillDown {
            sheet: map_s(*sheet),
            rect: displace_rect_by_delta(*rect, dr, dc)?,
        }),
        EditorAction::FillRight { sheet, rect } => Ok(EditorAction::FillRight {
            sheet: map_s(*sheet),
            rect: displace_rect_by_delta(*rect, dr, dc)?,
        }),
        other => Ok(other.clone()),
    }
}

impl WorkbookEngine {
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

pub fn encode_action_batch_wire(actions: &[EditorAction]) -> Result<String, EngineError> {
    let mut lines = Vec::with_capacity(actions.len());
    for act in actions {
        lines.push(encode_action_wire(act)?);
    }
    Ok(lines.join("\n"))
}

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
