#![forbid(unsafe_code)]

//! Pure-Rust multi-sheet spreadsheet editor engine (`xlsx6-edit`).
//!
//! Provides [`WorkbookEngine`], fluent [`WorkbookBuilder`], invertible Undo/Redo transactions,
//! JSON and wire action dispatch (`EditorAction`), PivotTables, AutoFilter, Data Validation,
//! GoalSeek, 3-way semantic diff/merge, and collaborative CRDT operations with incremental
//! formula recalculation and OOXML round-tripping.
//!
//! # Quick start
//!
//! ```rust
//! use xlsx6_edit::{Formula, WorkbookBuilder};
//! use xlsx6_grid::CellValue;
//!
//! let mut wb = WorkbookBuilder::new("Summary")
//!     .cell("A1", 15.0)
//!     .expect("valid cell")
//!     .cell("A2", 27.0)
//!     .expect("valid cell")
//!     .cell("A3", Formula("=SUM(A1:A2)"))
//!     .expect("valid formula")
//!     .build();
//! wb.recalculate_all();
//! assert_eq!(wb.get("Summary", "A3").expect("read A3"), CellValue::Number(42.0));
//! ```

#[doc(hidden)]
pub mod actions;
pub(crate) mod autofill;
#[doc(hidden)]
pub mod borders;
pub(crate) mod builder_sdk;
#[doc(hidden)]
pub mod clipboard;
#[doc(hidden)]
pub mod collab_diff;
pub(crate) mod cut_paste;
#[doc(hidden)]
pub mod defined_names;
pub(crate) mod diff_patch_merge;
pub(crate) mod dx;
pub(crate) mod editor_meta;
pub(crate) mod financial_model_builder;
#[doc(hidden)]
pub mod find_replace;
#[doc(hidden)]
pub mod geometry;
#[doc(hidden)]
pub mod goal_seek_stats;
pub(crate) mod json_bridge;
#[doc(hidden)]
pub mod links;
pub(crate) mod named_styles;
#[doc(hidden)]
pub mod ooxml_extended_io;
#[doc(hidden)]
pub mod ooxml_standard_parts;
pub(crate) mod outline_print;
pub(crate) mod pivot_engine;
pub(crate) mod power_query_etl;
#[doc(hidden)]
pub mod protection_audit;
pub(crate) mod rows_cols;
pub(crate) mod schema_validator_inspector;
#[doc(hidden)]
pub mod sequence_detector;
#[doc(hidden)]
pub mod sheet_inspection;
#[doc(hidden)]
pub mod sheets;
#[doc(hidden)]
pub mod sparklines_charts;
pub(crate) mod styles_cascade;
pub(crate) mod tables_ops;
pub(crate) mod validation_notes;

mod engine_recalc;
mod engine_xlsx_io;

pub use actions::{
    decode_action_batch_wire, decode_action_wire, encode_action_batch_wire, encode_action_wire,
    ActionDispatchOutput, EditorAction, MacroRecording,
};
pub use borders::{BorderPreset, CellSide};
pub use builder_sdk::{CellRef, RangeQuery, WorkbookBuilder};
pub use clipboard::{ClipboardCell, ClipboardPayload, PasteMathOp, PasteMode, PasteSpecialOptions};
pub use collab_diff::{
    apply_workbook_patch, diff_workbooks_to_patch, three_way_merge_workbooks, transform_op_against,
    transform_op_pair, CellDiffHunk, CollabEnvelope, CollabOp, CollabReplicaSession,
    ConflictResolutionPolicy, MergeConflictRecord, ReplicaId, ThreeWayMergeReport, VectorClock,
    WorkbookPatch,
};
pub use diff_patch_merge::{
    align_rows_lcs, compute_semantic_workbook_diff, merge_workbooks_semantic_3way, RowAlignmentOp,
    SemanticCellChangeKind, SemanticCellDiff, SemanticMergeConflict, SemanticMergeStrategy,
    SemanticSheetDiff, SemanticThreeWayMerge, SemanticWorkbookDiff,
};
pub use dx::{
    CellInput, EngineError, Formula, IntoCellCoord, IntoCellInput, IntoSheetSelector, SheetHandle,
};
pub use editor_meta::EditorMetadata;
pub use financial_model_builder::{
    ConsolidateFunction, ConsolidateOptions, DcfValuationParams, DepreciationScheduleParams,
    LoanAmortizationParams, SubtotalSpec,
};
pub use find_replace::{
    damerau_levenshtein_distance, CompiledPattern, FindMatch, FindQuery, FuzzyFindMatch,
    GoToSpecialKind, MatchMode, ReplaceReport, SearchDirection, SearchScope, SearchTarget,
    ValueTypeMask,
};
pub use geometry::{
    col_width_chars_to_px, px_to_col_width_chars, row_height_pt_to_px, HitTestRegion, PixelRect,
    SheetGeometry, ViewportConfig,
};
pub use goal_seek_stats::{
    compute_exponential_smoothing, compute_moving_average, AnovaSingleFactorReport,
    ConstraintRelation, DataTable1DResult, DataTable2DResult, DescriptiveStatsReport,
    GoalSeekOptions, GoalSeekReport, OlsRegressionReport, ScenarioCellEntry, ScenarioSpec,
    SelectionQuickStats, SolverConstraintSpec, SolverObjectiveKind, SolverSolutionReport,
    SolverStatus, SolverVariableSpec, SpreadsheetSolverModel, VariableDomain,
};
pub use json_bridge::{
    decode_action_batch_json, decode_editor_action_json, encode_action_batch_json,
    encode_editor_action_json, JsonCodec, JsonError, JsonValue,
};
pub use named_styles::NamedCellStyleEntry;
pub use ooxml_extended_io::{
    parse_data_validations_xml, parse_json_array_of_records, parse_legacy_comments_xml,
    parse_sheet_protection_xml, parse_workbook_protection_xml, serialize_data_validations_xml,
    serialize_legacy_comments_xml, serialize_sheet_protection_xml,
    serialize_workbook_protection_xml, JsonScalar,
};
pub use ooxml_standard_parts::{
    parse_ignored_errors_xml, parse_outline_from_worksheet_xml, parse_row_col_breaks_xml,
    parse_scenarios_xml, parse_slicers_xml, parse_sparkline_groups_ooxml,
    parse_watch_window_ext_xml, serialize_col_breaks_xml, serialize_ignored_errors_xml,
    serialize_row_breaks_xml, serialize_scenarios_xml, serialize_slicers_xml,
    serialize_watch_window_ext_xml, DataTableFormulaSpec, IgnoredErrorEntry, WatchWindowEntry,
};
pub use outline_print::{PaginatedPageTile, SheetOutlineSpec, SheetPrintLayoutSpec};
pub use pivot_engine::{
    CalculatedPivotField, DateBucketKind, EvaluatedPivotCube, EvaluatedPivotRow, FieldBucketing,
    NumericBinSpec, PivotAxisField, PivotBaseItem, PivotFieldSortMode, PivotFilterField,
    PivotLayoutForm, PivotSlicerSpec, PivotSource, PivotSummaryFn, PivotTableSpec, PivotValueField,
    ShowValuesAs,
};
pub use power_query_etl::{
    ComputedColExpr, DataColumnType, EtlAggFn, EtlStep, FillNullDirection, JoinKind,
    QueryDataFrame, RowFilterPredicate, WindowFunctionKind,
};
pub use protection_audit::{
    ecma376_agile_sha256_password_digest, ecma376_legacy_password_hash, sha256_digest,
    AuditCellRef, CellProtectionFlags, ColumnParseFormat, DeduplicateReport, FormulaStepEvalNode,
    ProtectedEditRange, SheetProtectionSpec, TextCaseTransform, TextSplitMode, TextToColumnsSpec,
    WorkbookAuditIssue, WorkbookAuditIssueKind, WorkbookHealthReport, WorkbookProtectionSpec,
};
pub use schema_validator_inspector::{
    ColumnDataProfile, ColumnSchemaRule, ForeignKeyRef, InferredColumnKind, OutlierMethod,
    RedactionStrategy, SanitizationReport, SchemaViolation, SchemaViolationKind,
    TableSchemaContract, WorkbookSanitizerPolicy,
};
pub use sequence_detector::{FillSeriesMode, SeedSample};
pub use sheet_inspection::{
    extract_omml_equations_from_parts, ErrorCheckRuleKind, EvaluatedWatchEntry, FormulaEvalStep,
    FormulaEvalTrace, OmmlEquationSpec, SheetErrorCheckFinding, MAX_ERROR_CHECK_FINDINGS,
    MAX_INSPECTED_CELLS, MAX_OMML_EQUATIONS, MAX_OMML_XML_BYTES, MAX_TRACE_DEPTH,
    MAX_TRACE_DRILL_DEPTH, MAX_TRACE_FORMULA_CHARS, MAX_TRACE_NODES, MAX_TRACE_STEPS,
};
pub use sparklines_charts::{
    compute_nice_axis_ticks, fit_series_trendline, render_chart_svg, render_sparkline_svg,
    serialize_sparkline_groups_ooxml, AxisScaleKind, ChartAxisSpec, ChartKind, ChartPrimitive,
    ChartSceneGraph, ChartSeriesSpec, ChartSpec, ComputedAxisTicks, EvaluatedSparkline,
    EvaluatedSparklinePoint, FittedTrendline, LegendPlacement, SparklineAxisMode,
    SparklineEmptyMode, SparklineGroupSpec, SparklineItemSpec, SparklineKind, SparklinePalette,
    TrendlineKind, TrendlineSpec,
};
pub use styles_cascade::{FormatBrush, StylePatch};
pub use tables_ops::TableTotalsFn;
pub use validation_notes::{
    CellNote, DataValidationKind, DataValidationRule, ThreadedReply, ValidationErrorStyle,
    ValidationVerdict,
};
pub use xlsx6_formula::FillAxisDirection;

use std::collections::{BTreeMap, HashMap, HashSet};
use xlsx6_formula::{
    audit_expr, parse_localized_formula, parse_or_preserve_raw_formula, parse_r1c1_formula,
    stringify_expr_ooxml_xlfn, stringify_formula_a1, stringify_formula_localized,
    stringify_formula_r1c1, DepGraph, Expr, FormulaAuditReport, FormulaEvalMode,
    FormulaParseStatus, QueryStats, WorkbookView,
};
use xlsx6_grid::{
    format_cell_value_with_width, parse_formatted_input, CalcError, CalcPrSpec, CellAddr, CellRect,
    CellValue, DateSystem, DefinedNameRecord, FormattedCell, FreezePane, GridLocaleId, PackedCoord,
    PageMargins, PageSetup, ParsedInputKind, SheetId, SheetKind, SparseSheet, StoredCell, Style,
    StyleId, StyleRegistry, TableSpec, WorkbookContentKind, WorkbookViewSpec,
};

/// Immutable full-workbook snapshot used by undo checkpoints and what-if simulations.
#[derive(Debug, Clone)]
pub struct WorkbookCheckpoint {
    sheets: Vec<SparseSheet>,
    styles: StyleRegistry,
    date_1904: bool,
    date_system: DateSystem,
    workbook_content_kind: WorkbookContentKind,
    locale: GridLocaleId,
    pinned_now_serial: Option<f64>,
    defined_ranges: HashMap<(Option<SheetId>, String), (SheetId, CellRect)>,
    defined_formulas: HashMap<(Option<SheetId>, String), String>,
    calc_pr: CalcPrSpec,
    workbook_view: WorkbookViewSpec,
    defined_name_records: Vec<DefinedNameRecord>,
    scoped_defined_names: Vec<(String, Option<u16>, String)>,
    tables: Vec<TableSpec>,
    formula_modes: HashMap<PackedCoord, FormulaEvalMode>,
    spill_rects: HashMap<PackedCoord, CellRect>,
    dynamic_anchors: HashSet<PackedCoord>,
    editor_meta: EditorMetadata,
}

#[derive(Debug, Clone)]
enum AtomicUndo {
    Cell {
        coord: PackedCoord,
        before: Option<StoredCell>,
        after: Option<StoredCell>,
    },
    MergeAdded {
        sheet: SheetId,
        rect: CellRect,
    },
    FullState(Box<WorkbookCheckpoint>),
}

#[derive(Debug, Clone)]
struct EditTransaction {
    ops: Vec<AtomicUndo>,
}

/// Multi-sheet pure-Rust spreadsheet engine combining bitboard sparse sheets, Dynamic Array `#SPILL!`
/// collision bitboards, Zone-Map + CSE Query Optimizer, region-indexed incremental DAG recalculation,
/// invertible Undo/Redo transactions, and DEFLATE OOXML I/O.
pub struct WorkbookEngine {
    sheets: Vec<SparseSheet>,
    styles: StyleRegistry,
    date_1904: bool,
    date_system: DateSystem,
    workbook_content_kind: WorkbookContentKind,
    locale: GridLocaleId,
    pinned_now_serial: Option<f64>,
    defined_ranges: HashMap<(Option<SheetId>, String), (SheetId, CellRect)>,
    defined_formulas: HashMap<(Option<SheetId>, String), String>,
    calc_pr: CalcPrSpec,
    workbook_view: WorkbookViewSpec,
    defined_name_records: Vec<DefinedNameRecord>,
    scoped_defined_names: Vec<(String, Option<u16>, String)>,
    tables: Vec<TableSpec>,
    dag: DepGraph,
    asts: HashMap<PackedCoord, Expr>,
    formula_modes: HashMap<PackedCoord, FormulaEvalMode>,
    spill_rects: HashMap<PackedCoord, CellRect>,
    dynamic_anchors: HashSet<PackedCoord>,
    preserved_parts: BTreeMap<String, Vec<u8>>,
    pub(crate) editor_meta: EditorMetadata,
    undo_stack: Vec<EditTransaction>,
    redo_stack: Vec<EditTransaction>,
    last_stats: QueryStats,
}

impl WorkbookView for WorkbookEngine {
    #[inline]
    fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
        self.sheets.get(id.0 as usize)
    }

    fn sheet_id_by_name(&self, name: &str) -> Option<SheetId> {
        self.sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
            .map(|idx| SheetId(idx as u16))
    }

    #[inline]
    fn sheet_count(&self) -> usize {
        self.sheets.len()
    }

    #[inline]
    fn date_1904(&self) -> bool {
        self.date_1904
    }

    #[inline]
    fn date_system(&self) -> DateSystem {
        self.date_system
    }

    #[inline]
    fn now_serial(&self) -> Option<f64> {
        self.pinned_now_serial
    }

    fn resolve_defined_name(&self, name: &str) -> Option<(SheetId, CellRect)> {
        let upper = name.to_ascii_uppercase();
        self.defined_ranges.get(&(None, upper)).copied()
    }

    fn resolve_defined_name_in_sheet(
        &self,
        sheet: SheetId,
        name: &str,
    ) -> Option<(SheetId, CellRect)> {
        let upper = name.to_ascii_uppercase();
        self.defined_ranges
            .get(&(Some(sheet), upper.clone()))
            .or_else(|| self.defined_ranges.get(&(None, upper)))
            .copied()
    }

    fn resolve_defined_formula(&self, name: &str) -> Option<&str> {
        let upper = name.to_ascii_uppercase();
        self.defined_formulas
            .get(&(None, upper))
            .map(|s| s.as_str())
    }

    fn resolve_defined_formula_in_sheet(&self, sheet: SheetId, name: &str) -> Option<&str> {
        let upper = name.to_ascii_uppercase();
        self.defined_formulas
            .get(&(Some(sheet), upper.clone()))
            .or_else(|| self.defined_formulas.get(&(None, upper)))
            .map(|s| s.as_str())
    }

    fn spill_rect_of(&self, sheet: SheetId, anchor: CellAddr) -> Option<CellRect> {
        self.spill_rects.get(&anchor.pack(sheet)).copied()
    }

    fn resolve_table(
        &self,
        sheet: SheetId,
        caller: CellAddr,
        table_name: Option<&str>,
    ) -> Option<&TableSpec> {
        match table_name {
            Some(name) => self.tables.iter().find(|t| {
                t.name.eq_ignore_ascii_case(name) || t.display_name.eq_ignore_ascii_case(name)
            }),
            None => self
                .tables
                .iter()
                .find(|t| t.sheet_id == sheet && t.rect.contains(caller)),
        }
    }
}

impl WorkbookEngine {
    /// Creates a new workbook with a single sheet using the default font (`Liberation Sans`, 11pt).
    pub fn new(initial_sheet_name: impl Into<String>) -> Self {
        Self::with_default_font(initial_sheet_name, "Liberation Sans", 11.0)
    }

    /// Creates a new workbook with a single sheet and a custom default font family and size.
    pub fn with_default_font(
        initial_sheet_name: impl Into<String>,
        font_name: &str,
        font_size_pt: f64,
    ) -> Self {
        Self {
            sheets: vec![SparseSheet::new(initial_sheet_name)],
            styles: StyleRegistry::with_default_font(font_name, font_size_pt),
            date_1904: false,
            date_system: DateSystem::Excel1900,
            workbook_content_kind: WorkbookContentKind::Workbook,
            locale: GridLocaleId::EnUs,
            pinned_now_serial: None,
            defined_ranges: HashMap::new(),
            defined_formulas: HashMap::new(),
            calc_pr: CalcPrSpec::default(),
            workbook_view: WorkbookViewSpec::default(),
            defined_name_records: Vec::new(),
            scoped_defined_names: Vec::new(),
            tables: Vec::new(),
            dag: DepGraph::new(),
            asts: HashMap::new(),
            formula_modes: HashMap::new(),
            spill_rects: HashMap::new(),
            dynamic_anchors: HashSet::new(),
            preserved_parts: BTreeMap::new(),
            editor_meta: EditorMetadata::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_stats: QueryStats::default(),
        }
    }

    /// Returns the total number of worksheets in the workbook.
    #[inline]
    pub fn sheet_count(&self) -> usize {
        self.sheets.len()
    }

    /// Returns the ordered list of worksheet names in the workbook.
    #[inline]
    pub fn sheet_names(&self) -> Vec<&str> {
        self.sheets.iter().map(|s| s.name.as_str()).collect()
    }

    /// Returns the OOXML workbook content kind (`.xlsx`, `.xlsm`, `.xltx`, or `.xltm`).
    #[inline]
    pub fn workbook_content_kind(&self) -> WorkbookContentKind {
        self.workbook_content_kind
    }

    /// Sets the OOXML workbook content kind emitted when saving to OOXML bytes.
    #[inline]
    pub fn set_workbook_content_kind(&mut self, kind: WorkbookContentKind) {
        self.workbook_content_kind = kind;
    }

    /// Returns the [`SheetKind`] (`Worksheet`, `Chartsheet`, `Macrosheet`, `Dialogsheet`) for `sheet`.
    pub fn sheet_kind(&self, sheet: impl IntoSheetSelector) -> Result<SheetKind, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].kind)
    }

    /// Returns `true` if the workbook uses the 1904 date serial system.
    #[inline]
    pub fn is_date_1904(&self) -> bool {
        self.date_1904
    }

    /// Switches the workbook between the 1904 and 1900 date serial systems and recalculates formulas if changed.
    pub fn set_date_1904(&mut self, enabled: bool) {
        let next_sys = if enabled {
            DateSystem::Excel1904
        } else {
            DateSystem::Excel1900
        };
        if self.date_1904 != enabled || self.date_system != next_sys {
            self.date_1904 = enabled;
            self.date_system = next_sys;
            self.recalculate_all();
        }
    }

    /// Returns the active `DateSystem` (`Excel1900` or `Excel1904`).
    pub fn date_system(&self) -> DateSystem {
        self.date_system
    }

    /// Sets the active `DateSystem` and recalculates dependent formulas if it changed.
    pub fn set_date_system(&mut self, sys: DateSystem) {
        if self.date_system != sys {
            self.date_system = sys;
            self.date_1904 = sys.is_1904();
            self.recalculate_all();
        }
    }

    /// Pins or clears the workbook clock serial number used by volatile date/time functions (`NOW`, `TODAY`).
    pub fn set_clock_serial(&mut self, serial: Option<f64>) {
        if self.pinned_now_serial != serial {
            self.pinned_now_serial = serial;
            self.recalculate_all();
        }
    }

    /// Returns execution statistics recorded by the most recent recalculation pass.
    #[inline]
    pub fn last_query_stats(&self) -> QueryStats {
        self.last_stats
    }

    /// Returns an immutable reference to the workbook's `StyleRegistry`.
    #[inline]
    pub fn styles(&self) -> &StyleRegistry {
        &self.styles
    }

    /// Returns mutable access to the workbook's [`StyleRegistry`] for codec importers.
    #[inline]
    pub fn styles_registry_mut(&mut self) -> &mut StyleRegistry {
        &mut self.styles
    }

    /// Returns a slice of all worksheets in workbook tab order.
    #[inline]
    pub fn sheets_slice(&self) -> &[SparseSheet] {
        &self.sheets
    }

    /// Returns mutable access to a worksheet by [`SheetId`].
    #[inline]
    pub fn sheet_mut_by_id(&mut self, id: SheetId) -> Option<&mut SparseSheet> {
        self.sheets.get_mut(id.0 as usize)
    }

    /// Constructs a [`WorkbookEngine`] directly from pre-parsed sparse sheets (used by BIFF8/ODS codecs).
    pub fn from_sparse_sheets(mut sheets: Vec<SparseSheet>, recalc_formulas: bool) -> Self {
        if sheets.is_empty() {
            sheets.push(SparseSheet::new("Sheet1"));
        }
        let mut wb = Self::new(sheets[0].name.as_str());
        wb.sheets = sheets;
        if recalc_formulas {
            wb.rebuild_all_formula_bindings_and_recalc();
        }
        wb.clear_undo_history();
        wb
    }

    /// Overwrites a single cell's stored value without creating an undo entry, clearing any formula AST/DAG binding.
    pub fn set_cell_value_raw(&mut self, sheet: SheetId, addr: CellAddr, value: CellValue) {
        let s_idx = sheet.0 as usize;
        if let Some(sh) = self.sheets.get_mut(s_idx) {
            let st = sh.get(addr).map(|c| c.style).unwrap_or_default();
            sh.set_cell(
                addr,
                StoredCell {
                    raw_formula: None,
                    value,
                    style: st,
                    is_spill_ghost: false,
                },
            );
            let pk = addr.pack(sheet);
            self.dag.clear_target(pk);
            self.asts.remove(&pk);
        }
    }

    /// Resolves a worksheet name (case-insensitively) to its `SheetId`.
    pub fn sheet_id(&self, name: &str) -> Option<SheetId> {
        self.sheet_id_by_name(name)
    }

    /// Appends a new empty worksheet with the given name and returns its `SheetId`.
    pub fn add_sheet(&mut self, name: impl Into<String>) -> SheetId {
        let owned = name.into();
        if let Some(existing) = self.sheet_id(&owned) {
            return existing;
        }
        let id = SheetId(self.sheets.len() as u16);
        self.sheets.push(SparseSheet::new(owned));
        id
    }

    /// Returns a fluent mutable `SheetHandle` for the worksheet identified by `selector`.
    pub fn sheet_mut<S: IntoSheetSelector>(
        &mut self,
        selector: S,
    ) -> Result<SheetHandle<'_>, EngineError> {
        let id = selector.resolve_sheet(self)?;
        Ok(SheetHandle {
            eng: self,
            sheet: id,
        })
    }

    /// Registers a workbook-scoped defined name pointing to an A1 range on `sheet`.
    pub fn define_name(
        &mut self,
        name: &str,
        sheet: SheetId,
        a1_range: &str,
    ) -> Result<(), EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        let sheet_name = self
            .sheets
            .get(sheet.0 as usize)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sheet.0)))?
            .name
            .clone();
        let quoted = if sheet_name.contains(' ') {
            format!("'{}'!{}", sheet_name, rect.to_a1_range())
        } else {
            format!("{}!{}", sheet_name, rect.to_a1_range())
        };
        let upper = name.to_ascii_uppercase();
        self.defined_ranges.insert((None, upper), (sheet, rect));
        self.scoped_defined_names
            .retain(|(k, sc, _)| !(sc.is_none() && k.eq_ignore_ascii_case(name)));
        self.scoped_defined_names
            .push((name.to_owned(), None, quoted));
        Ok(())
    }

    /// Defines a workbook-level formula or reusable `LAMBDA` expression (`wb.define_formula("TAX", "=LAMBDA(x, x*1.1)")`).
    pub fn define_formula(&mut self, name: &str, formula: &str) {
        let trimmed = formula.trim();
        let normalized = if trimmed.starts_with('=') {
            trimmed.to_owned()
        } else {
            format!("={}", trimmed)
        };
        let xml_body = normalized
            .strip_prefix('=')
            .unwrap_or(&normalized)
            .to_owned();
        let upper = name.to_ascii_uppercase();
        self.defined_formulas.insert((None, upper), normalized);
        self.scoped_defined_names
            .retain(|(k, sc, _)| !(sc.is_none() && k.eq_ignore_ascii_case(name)));
        self.scoped_defined_names
            .push((name.to_owned(), None, xml_body));
    }

    /// Registers an ECMA-376 structured table (`Table1[#This Row]`, `Table1[Col]`, `Table1[#Totals]`)
    /// for ergonomic structured-reference queries in formulas.
    pub fn define_table<S: IntoSheetSelector>(
        &mut self,
        sheet: S,
        name: &str,
        a1_range: &str,
        columns: &[&str],
        has_headers: bool,
        has_totals: bool,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let rect = CellRect::from_a1_range(a1_range)?;
        self.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
        let id = self.tables.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        self.tables.push(TableSpec {
            id,
            name: name.to_owned(),
            display_name: name.to_owned(),
            sheet_id: sid,
            rect,
            header_rows: if has_headers { 1 } else { 0 },
            totals_rows: if has_totals { 1 } else { 0 },
            columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        });
        self.recalculate_all();
        Ok(())
    }

    /// Returns the active dynamic-array spill rectangle anchored at `(sheet, coord)`, if any.
    pub fn spill_rect<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<CellRect>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self.spill_rect_of(sid, addr))
    }

    /// Returns the evaluated `CellValue` at `(sheet, addr)` or `CalcError::Ref` if the sheet is out of range.
    pub fn get_value(&self, sheet: SheetId, addr: CellAddr) -> CellValue {
        self.sheets
            .get(sheet.0 as usize)
            .map(|s| s.get_value(addr))
            .unwrap_or(CellValue::Error(CalcError::Ref))
    }

    /// Returns the evaluated `CellValue` at `(sheet, coord)`.
    pub fn get<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<CellValue, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self.get_value(sid, addr))
    }

    /// Writes a value or formula to `(sheet, coord)` and triggers incremental recalculation.
    pub fn set<S: IntoSheetSelector, C: IntoCellCoord, V: IntoCellInput>(
        &mut self,
        sheet: S,
        coord: C,
        val: V,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        self.put_cell(sid, addr, val.into_cell_input(), None);
        Ok(())
    }

    /// Writes a value or formula to `(sheet, coord)` with an explicit `Style` and triggers recalculation.
    pub fn set_styled<S: IntoSheetSelector, C: IntoCellCoord, V: IntoCellInput>(
        &mut self,
        sheet: S,
        coord: C,
        val: V,
        style: &Style,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        self.put_cell(sid, addr, val.into_cell_input(), Some(style));
        Ok(())
    }

    /// Returns the raw formula string stored in `(sheet, coord)`, if the cell holds a formula.
    pub fn raw_formula<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<String>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self
            .sheets
            .get(sid.0 as usize)
            .and_then(|s| s.get(addr))
            .and_then(|c| c.raw_formula.clone()))
    }

    /// Returns the canonical English A1 formula text for `(sheet, coord)`, if present.
    pub fn formula_text_canonical_a1<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<String>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let packed = addr.pack(sid).without_anchors();
        if let Some(ast) = self.asts.get(&packed) {
            return Ok(Some(stringify_formula_a1(ast)));
        }
        self.raw_formula(sid, addr)
    }

    /// Returns the R1C1-formatted formula text for `(sheet, coord)`, if present.
    pub fn formula_text_r1c1<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<String>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let packed = addr.pack(sid).without_anchors();
        if let Some(ast) = self.asts.get(&packed) {
            return Ok(Some(stringify_formula_r1c1(ast, addr)));
        }
        self.raw_formula(sid, addr)
    }

    /// Returns the formula text for `(sheet, coord)` localized to `locale`, if present.
    pub fn formula_text_localized<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
        locale: GridLocaleId,
    ) -> Result<Option<String>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let packed = addr.pack(sid).without_anchors();
        if let Some(ast) = self.asts.get(&packed) {
            return Ok(Some(stringify_formula_localized(ast, locale)));
        }
        self.raw_formula(sid, addr)
    }

    /// Returns the OOXML `_xlfn.`-prefixed formula text for `(sheet, coord)`, if present.
    pub fn formula_text_ooxml_xlfn<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<String>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let packed = addr.pack(sid).without_anchors();
        if let Some(ast) = self.asts.get(&packed) {
            return Ok(Some(stringify_expr_ooxml_xlfn(ast)));
        }
        Ok(self
            .raw_formula(sid, addr)?
            .map(|f| f.strip_prefix('=').unwrap_or(&f).to_owned()))
    }

    /// Parses a formula written in `locale`, converts it to canonical A1, and writes it to `(sheet, coord)`.
    pub fn set_localized_formula<S: IntoSheetSelector, C: IntoCellCoord>(
        &mut self,
        sheet: S,
        coord: C,
        raw_localized: &str,
        locale: GridLocaleId,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        match parse_localized_formula(raw_localized, locale) {
            Ok(ast) => {
                let canon = stringify_formula_a1(&ast);
                self.put_cell(sid, addr, CellInput::Formula(canon), None);
            }
            Err(_) => {
                let preserved = if raw_localized.trim_start().starts_with('=') {
                    raw_localized.to_owned()
                } else {
                    format!("={}", raw_localized)
                };
                self.put_cell(sid, addr, CellInput::Formula(preserved), None);
            }
        }
        Ok(())
    }

    /// Parses an R1C1 formula relative to `coord`, converts it to canonical A1, and writes it to `(sheet, coord)`.
    pub fn set_r1c1_formula<S: IntoSheetSelector, C: IntoCellCoord>(
        &mut self,
        sheet: S,
        coord: C,
        raw_r1c1: &str,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        match parse_r1c1_formula(raw_r1c1, addr) {
            Ok(ast) => {
                let canon = stringify_formula_a1(&ast);
                self.put_cell(sid, addr, CellInput::Formula(canon), None);
            }
            Err(_) => {
                let preserved = if raw_r1c1.trim_start().starts_with('=') {
                    raw_r1c1.to_owned()
                } else {
                    format!("={}", raw_r1c1)
                };
                self.put_cell(sid, addr, CellInput::Formula(preserved), None);
            }
        }
        Ok(())
    }

    /// Produces a formula audit report detailing precedents and AST structure for `(sheet, coord)`.
    pub fn audit_cell_formula<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<FormulaAuditReport>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let packed = addr.pack(sid).without_anchors();
        let ast = match self.asts.get(&packed) {
            Some(a) => a,
            None => return Ok(None),
        };
        let resolve_s = |name: &str| -> Option<SheetId> { self.sheet_id(name) };
        Ok(Some(audit_expr(ast, sid, &resolve_s)))
    }

    /// Returns the parse status of the raw formula stored in `(sheet, coord)`, if any.
    pub fn formula_parse_status<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<FormulaParseStatus>, EngineError> {
        let raw = match self.raw_formula(sheet, coord)? {
            Some(r) => r,
            None => return Ok(None),
        };
        Ok(Some(parse_or_preserve_raw_formula(&raw)))
    }

    /// Returns the active display and parsing locale for the workbook.
    pub fn locale(&self) -> GridLocaleId {
        self.locale
    }

    /// Sets the active display and parsing locale for the workbook.
    pub fn set_locale(&mut self, locale: GridLocaleId) {
        self.locale = locale;
    }

    /// Returns the resolved `Style` of the cell at `(sheet, coord)`.
    pub fn cell_style<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Style, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let st_id = self
            .sheets
            .get(sid.0 as usize)
            .and_then(|s| s.get(addr))
            .map(|c| c.style)
            .unwrap_or(StyleId(0));
        Ok(self.styles.resolve_style(st_id).unwrap_or_default())
    }

    /// Formats the cell at `(sheet, coord)` using the workbook's active locale and number format.
    pub fn get_formatted_cell<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<FormattedCell, EngineError> {
        self.get_formatted_cell_with_options(sheet, coord, self.locale, None)
    }

    /// Formats the cell at `(sheet, coord)` with explicit locale and optional target column width.
    pub fn get_formatted_cell_with_options<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
        locale: GridLocaleId,
        target_width: Option<usize>,
    ) -> Result<FormattedCell, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let val = self.get_value(sid, addr);
        let st = self.cell_style(sid, addr)?;
        Ok(format_cell_value_with_width(
            &val,
            st.num_fmt.as_deref(),
            locale,
            self.date_system,
            target_width,
        ))
    }

    /// String-parsing user entry method compatible with interactive spreadsheet formula bars.
    pub fn set_user_input(&mut self, sheet: SheetId, addr: CellAddr, input: &str) {
        let parsed = parse_formatted_input(input, self.locale, self.date_system);
        let cell_input = match parsed.kind {
            ParsedInputKind::Blank => CellInput::Clear,
            ParsedInputKind::Formula => {
                CellInput::Formula(format!("={}", parsed.raw_formula.unwrap_or_default()))
            }
            _ => CellInput::Value(parsed.value),
        };
        let mut style_override = None;
        if let Some(inferred_fmt) = parsed.inferred_num_fmt {
            let cur_style = self.cell_style(sheet, addr).unwrap_or_default();
            if cur_style.num_fmt.is_none() {
                let mut next_st = cur_style;
                next_st.num_fmt = Some(inferred_fmt);
                style_override = Some(next_st);
            }
        }
        self.put_cell(sheet, addr, cell_input, style_override.as_ref());
    }

    /// Writes a `CellInput` and optional `Style` into `(sheet, addr)` and updates formula dependencies.
    pub fn put_cell(
        &mut self,
        sheet: SheetId,
        addr: CellAddr,
        input: CellInput,
        style: Option<&Style>,
    ) {
        let idx = sheet.0 as usize;
        let raw_before = self.sheets[idx].get(addr).cloned();
        let before = match raw_before {
            Some(ref c) if c.is_spill_ghost => {
                if c.style.0 > 0 {
                    Some(StoredCell {
                        raw_formula: None,
                        value: CellValue::Blank,
                        style: c.style,
                        is_spill_ghost: false,
                    })
                } else {
                    None
                }
            }
            other => other,
        };
        let existing_style = before.as_ref().map(|c| c.style).unwrap_or(StyleId(0));
        let style_id = match style {
            Some(st) => self.styles.intern_style(st),
            None => existing_style,
        };

        let next_state = match input {
            CellInput::Clear => {
                if style_id.0 > 0 {
                    Some(StoredCell {
                        raw_formula: None,
                        value: CellValue::Blank,
                        style: style_id,
                        is_spill_ghost: false,
                    })
                } else {
                    None
                }
            }
            CellInput::Value(v) => Some(StoredCell {
                raw_formula: None,
                value: v,
                style: style_id,
                is_spill_ghost: false,
            }),
            CellInput::Formula(f) => Some(StoredCell {
                raw_formula: Some(f),
                value: CellValue::Blank,
                style: style_id,
                is_spill_ghost: false,
            }),
        };

        let packed = addr.pack(sheet);
        self.formula_modes
            .insert(packed.without_anchors(), FormulaEvalMode::DynamicArray);
        let mut dirty_roots = vec![packed];
        dirty_roots.extend(self.apply_raw_cell_state(packed, next_state));
        self.recalc_from(&dirty_roots);
        let after = match self.sheets[idx].get(addr).cloned() {
            Some(c) if c.is_spill_ghost => None,
            other => other,
        };

        self.undo_stack.push(EditTransaction {
            ops: vec![AtomicUndo::Cell {
                coord: packed,
                before,
                after,
            }],
        });
        self.redo_stack.clear();
    }

    /// Applies `style` to every cell inside `rect` on `sheet`.
    pub fn apply_style_rect(&mut self, sheet: SheetId, rect: CellRect, style: &Style) {
        let style_id = self.styles.intern_style(style);
        let idx = sheet.0 as usize;
        let mut ops = Vec::with_capacity(rect.cell_area() as usize);
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                let before = self.sheets[idx].get(addr).cloned();
                let mut updated = before.clone().unwrap_or_default();
                updated.style = style_id;
                self.sheets[idx].set_cell(addr, updated.clone());
                ops.push(AtomicUndo::Cell {
                    coord: addr.pack(sheet),
                    before,
                    after: Some(updated),
                });
            }
        }
        self.undo_stack.push(EditTransaction { ops });
        self.redo_stack.clear();
    }

    /// Merges `rect`, writes `top_left_input` to its anchor cell, and applies `style` across the merged region.
    pub fn merge_and_style_rect(
        &mut self,
        sheet: SheetId,
        rect: CellRect,
        top_left_input: CellInput,
        style: &Style,
    ) -> Result<(), EngineError> {
        let idx = sheet.0 as usize;
        if !self.sheets[idx].add_merge(rect) {
            return Err(EngineError::OverlappingMerge(rect));
        }
        let style_id = self.styles.intern_style(style);
        let mut ops = Vec::with_capacity((rect.cell_area() as usize) + 1);
        ops.push(AtomicUndo::MergeAdded { sheet, rect });

        let mut dirty_roots = Vec::new();
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                let packed = addr.pack(sheet);
                let before = self.sheets[idx].get(addr).cloned();
                let is_anchor = r == rect.min_row && c == rect.min_col;
                let cell = if is_anchor {
                    match &top_left_input {
                        CellInput::Clear => StoredCell {
                            raw_formula: None,
                            value: CellValue::Blank,
                            style: style_id,
                            is_spill_ghost: false,
                        },
                        CellInput::Value(v) => StoredCell {
                            raw_formula: None,
                            value: v.clone(),
                            style: style_id,
                            is_spill_ghost: false,
                        },
                        CellInput::Formula(f) => StoredCell {
                            raw_formula: Some(f.clone()),
                            value: CellValue::Blank,
                            style: style_id,
                            is_spill_ghost: false,
                        },
                    }
                } else {
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Blank,
                        style: style_id,
                        is_spill_ghost: false,
                    }
                };
                self.formula_modes
                    .insert(packed.without_anchors(), FormulaEvalMode::DynamicArray);
                self.apply_raw_cell_state(packed, Some(cell));
                dirty_roots.push(packed);
                let after = self.sheets[idx].get(addr).cloned();
                ops.push(AtomicUndo::Cell {
                    coord: packed,
                    before,
                    after,
                });
            }
        }
        self.recalc_from(&dirty_roots);
        if let Some(AtomicUndo::Cell { coord, after, .. }) = ops.get_mut(1) {
            *after = self.sheets[idx].get(coord.addr()).cloned();
        }
        self.undo_stack.push(EditTransaction { ops });
        self.redo_stack.clear();
        Ok(())
    }

    /// Sets gridline visibility on `sheet`.
    pub fn set_show_grid_lines(&mut self, sheet: SheetId, visible: bool) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.show_grid_lines = visible;
        }
    }

    /// Sets the default row height in points on `sheet`.
    pub fn set_default_row_height(&mut self, sheet: SheetId, height_pt: f64) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.default_row_height = height_pt;
        }
    }

    /// Sets the explicit height in points for a 1-based row on `sheet`.
    pub fn set_row_height(&mut self, sheet: SheetId, row: u32, height_pt: f64) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.set_row_height(row, height_pt);
        }
    }

    /// Sets the character width for columns `min_col..=max_col` on `sheet`.
    pub fn set_col_width(&mut self, sheet: SheetId, min_col: u16, max_col: u16, width: f64) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.set_col_width(min_col, max_col, width);
        }
    }

    /// Sets the print `PageMargins` on `sheet`.
    pub fn set_page_margins(&mut self, sheet: SheetId, margins: PageMargins) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.page_margins = margins;
        }
    }

    /// Sets the print `PageSetup` on `sheet`.
    pub fn set_page_setup(&mut self, sheet: SheetId, setup: PageSetup) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.page_setup = Some(setup);
        }
    }

    /// Sets frozen panes on `sheet` anchored at the top-left unfrozen cell `top_left_a1`.
    pub fn set_freeze_panes(
        &mut self,
        sheet: SheetId,
        top_left_a1: &str,
    ) -> Result<(), EngineError> {
        let addr = CellAddr::from_a1(top_left_a1)
            .map_err(|_| EngineError::InvalidFreezeTarget(top_left_a1.to_owned()))?;
        if addr.row == 1 && addr.col == 1 {
            if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
                sh.freeze_pane = None;
            }
            return Ok(());
        }
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.freeze_pane = Some(FreezePane {
                top_left_cell: addr,
                x_split: addr.col - 1,
                y_split: addr.row - 1,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xlsx6_grid::{BorderKind, HAlign, VAlign};

    #[test]
    fn dx_fluent_multisheet_undo_redo_and_deflate_roundtrip() {
        let mut wb = WorkbookEngine::new("Summary");
        wb.add_sheet("Segment Detail");

        let hdr = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .color("#FFFFFF")
            .fill("#1F497D")
            .align_center();
        let money = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("$#,##0")
            .align_h(HAlign::Right)
            .align_v(VAlign::Center)
            .border_all(BorderKind::Thin, "#D9D9D9");

        {
            let mut detail = wb.sheet_mut("Segment Detail").unwrap();
            detail
                .put("A1", "Operations")
                .unwrap()
                .put("B1", 50_000)
                .unwrap()
                .put("A2", "Engineering")
                .unwrap()
                .put("B2", 120_000)
                .unwrap()
                .put("A3", "Marketing")
                .unwrap()
                .put("B3", 35_000)
                .unwrap();
        }

        {
            let mut sum = wb.sheet_mut("Summary").unwrap();
            sum.col_widths(&[("A:B", 18.0)])
                .unwrap()
                .row_height(1, 26.0)
                .merge_and_style("A1:B1", "FY2026 Rollup", &hdr)
                .unwrap()
                .put("A2", "Total Budget")
                .unwrap()
                .put_styled("B2", "=SUM('Segment Detail'!B1:B3)", &money)
                .unwrap()
                .put("A3", "Engineering Lookup")
                .unwrap()
                .put_styled(
                    "B3",
                    "=VLOOKUP(\"Engineering\", 'Segment Detail'!A1:B3, 2, FALSE)",
                    &money,
                )
                .unwrap();
        }

        assert_eq!(
            wb.get("Summary", "B2").unwrap(),
            CellValue::Number(205_000.0)
        );
        assert_eq!(
            wb.get("Summary", "B3").unwrap(),
            CellValue::Number(120_000.0)
        );

        wb.set("Segment Detail", "B2", 130_000).unwrap();
        assert_eq!(
            wb.get("Summary", "B2").unwrap(),
            CellValue::Number(215_000.0)
        );
        assert_eq!(
            wb.get("Summary", "B3").unwrap(),
            CellValue::Number(130_000.0)
        );

        assert!(wb.undo());
        assert_eq!(
            wb.get("Summary", "B2").unwrap(),
            CellValue::Number(205_000.0)
        );
        assert!(wb.redo());
        assert_eq!(
            wb.get("Summary", "B2").unwrap(),
            CellValue::Number(215_000.0)
        );

        let bytes = wb.to_xlsx_bytes();
        let reloaded = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();
        assert_eq!(
            reloaded.get("Summary", "B2").unwrap(),
            CellValue::Number(215_000.0)
        );
        assert_eq!(
            reloaded.get("Summary", "B3").unwrap(),
            CellValue::Number(130_000.0)
        );
    }

    #[test]
    fn dynamic_array_spills_detects_bitboard_collision_and_recovers_on_undo() {
        let mut wb = WorkbookEngine::new("Dynamic");
        wb.set("Dynamic", "A1", "=SEQUENCE(4, 2, 10, 5)").unwrap();
        assert_eq!(wb.get("Dynamic", "A1").unwrap(), CellValue::Number(10.0));
        assert_eq!(wb.get("Dynamic", "B1").unwrap(), CellValue::Number(15.0));
        assert_eq!(wb.get("Dynamic", "B4").unwrap(), CellValue::Number(45.0));
        assert_eq!(
            wb.spill_rect("Dynamic", "A1").unwrap(),
            Some(CellRect::from_a1_range("A1:B4").unwrap())
        );

        wb.set("Dynamic", "D1", "=SUM(A1#)").unwrap();
        assert_eq!(wb.get("Dynamic", "D1").unwrap(), CellValue::Number(220.0));

        wb.set("Dynamic", "B3", "BLOCKER").unwrap();
        assert_eq!(
            wb.get("Dynamic", "A1").unwrap(),
            CellValue::Error(CalcError::Spill)
        );
        assert_eq!(wb.get("Dynamic", "B4").unwrap(), CellValue::Blank);
        assert_eq!(
            wb.get("Dynamic", "D1").unwrap(),
            CellValue::Error(CalcError::Spill)
        );

        assert!(wb.undo());
        assert_eq!(wb.get("Dynamic", "A1").unwrap(), CellValue::Number(10.0));
        assert_eq!(wb.get("Dynamic", "B4").unwrap(), CellValue::Number(45.0));
        assert_eq!(wb.get("Dynamic", "D1").unwrap(), CellValue::Number(220.0));
    }
}
