use xlsx6_formula::FillAxisDirection;
use xlsx6_grid::{
    AutoFilterSpec, CalcPrSpec, CellAddr, CellRect, CellValue, ColorSpec,
    ConditionalFormattingBlock, DateSystem, DefinedNameRecord, GridLocaleId, HyperlinkSpec,
    PageMargins, PageSetup, SheetId, SheetVisibility, SortStateSpec, Style,
};

use crate::{
    BorderPreset, CellNote, CellProtectionFlags, CollabOp, ConsolidateOptions, DataValidationRule,
    DeduplicateReport, EngineError, EtlStep, FillSeriesMode, FindMatch, FindQuery, GoToSpecialKind,
    GoalSeekOptions, GoalSeekReport, PasteSpecialOptions, PivotTableSpec, QueryDataFrame,
    ReplaceReport, SanitizationReport, ScenarioSpec, SelectionQuickStats, SheetProtectionSpec,
    SolverSolutionReport, SparklineGroupSpec, SpreadsheetSolverModel, StylePatch, SubtotalSpec,
    TableTotalsFn, TextCaseTransform, TextToColumnsSpec, WorkbookHealthReport,
    WorkbookSanitizerPolicy,
};

mod dispatch;
mod wire;
pub use wire::{
    decode_action_batch_wire, decode_action_wire, encode_action_batch_wire, encode_action_wire,
};

/// Serializable command enum representing every high-level spreadsheet edit dispatched to `WorkbookEngine`.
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

/// Typed return payload produced by `WorkbookEngine::dispatch_action`.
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

/// Named sequence of recorded `EditorAction` commands with an optional anchor cell for relative replay.
#[derive(Debug, Clone, PartialEq)]
pub struct MacroRecording {
    pub name: String,
    pub anchor_origin: Option<(SheetId, CellAddr)>,
    pub actions: Vec<EditorAction>,
}

impl MacroRecording {
    /// Creates an empty `MacroRecording` with the given name and optional anchor origin.
    pub fn new(name: impl Into<String>, anchor_origin: Option<(SheetId, CellAddr)>) -> Self {
        Self {
            name: name.into(),
            anchor_origin,
            actions: Vec::new(),
        }
    }

    /// Appends an `EditorAction` to the end of this macro recording.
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
