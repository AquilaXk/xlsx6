#![forbid(unsafe_code)]

pub mod actions;
pub mod array_matrix_ops;
pub mod autofill;
pub mod biff8_formula_codec;
pub mod biff8_writer;
pub mod biff8_xls;
pub mod borders;
pub mod builder_sdk;
pub mod clipboard;
pub mod collab_diff;
pub mod csv_codec;
pub mod cut_paste;
pub mod defined_names;
pub mod diff_patch_merge;
pub mod dx;
pub mod editor_meta;
pub mod financial_model_builder;
pub mod find_replace;
pub mod forecast_simulation;
pub mod geometry;
pub mod goal_seek_stats;
pub mod json_bridge;
pub mod links;
pub mod markdown_html_export;
pub mod named_styles;
pub mod ods_codec;
pub mod ods_extended;
pub mod ooxml_extended_io;
pub mod outline_print;
pub mod pivot_engine;
pub mod pivot_olap;
pub mod power_query_etl;
pub mod power_query_expr;
pub mod protection_audit;
pub mod rows_cols;
pub mod schema_validator_inspector;
pub mod sequence_detector;
pub mod sheets;
pub mod solver_lp_simplex;
pub mod sparklines_charts;
pub mod styles_cascade;
pub mod tables_ops;
pub mod validation_notes;

mod engine_recalc;
mod engine_xlsx_io;

pub use actions::{
    decode_action_batch_wire, decode_action_wire, encode_action_batch_wire, encode_action_wire,
    ActionDispatchOutput, EditorAction, MacroRecording,
};
pub use array_matrix_ops::{
    cholesky_lower_decompose, householder_qr_decompose, jacobi_symmetric_eigen,
    lu_solve_linear_system, radix2_cooley_tukey_fft, Complex64, MissingCellInterpolationMode,
    QrDecompositionResult, SymmetricEigenResult,
};
pub use biff8_formula_codec::{
    biff8_error_byte_to_literal, calc_error_to_biff8_byte, compile_formula_to_biff8_rpn,
    decompile_biff8_rpn, decompile_biff8_tokens, encode_biff8_externsheet_payload,
    encode_biff8_formula_record_payload, lookup_biff8_function_by_index,
    lookup_biff8_function_by_name, parse_biff8_externsheet_payload, parse_biff8_ptg_stream,
    Biff8AreaRef, Biff8CellRef, Biff8ExternSheetEntry, Biff8FormulaContext, Biff8FormulaError,
    Biff8FunctionEntry, Biff8Ptg, Biff8SharedFormula, Biff8SharedFormulaTable, PtgClass,
    BIFF8_BUILTIN_FUNCTIONS,
};
pub use biff8_writer::{
    build_full_biff8_workbook_stream, export_workbook_to_xls_bytes, try_encode_biff8_rk,
    Ole2ContainerBuilder, Ole2NamedStream,
};
pub use biff8_xls::{
    inspect_ole2_offcrypto, parse_ole2_streams, OffcryptoEncryptionSummary, OffcryptoScheme,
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
pub use csv_codec::{decode_cp949, encode_cp949, parse_rfc4180_records, CsvEncoding};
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
pub use forecast_simulation::{
    acklam_normal_quantile, compute_ets_forecast, detect_acf_seasonality, EtsForecastOptions,
    EtsForecastReport, ForecastPoint, HistogramBucket, MonteCarloConfig, MonteCarloInputVar,
    MonteCarloOutputReport, Pcg64Rng, RandomDistribution, SamplingMethod, SeasonalModelKind,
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
pub use markdown_html_export::{
    export_sheet_to_html, export_sheet_to_latex, export_sheet_to_markdown, export_sheet_to_sql,
    html_escape, latex_escape, markdown_escape, HtmlExportOptions, LatexExportOptions,
    MarkdownExportOptions, SqlColumnType, SqlDialect, SqlExportOptions,
};
pub use named_styles::NamedCellStyleEntry;
pub use ods_extended::{
    excel_fn_to_openformula, excel_formula_to_openformula, export_ods_styled_bytes,
    import_ods_styled_bytes, ods_cell_style_to_grid_style, openformula_fn_to_excel,
    openformula_to_excel_full, parse_ods_styles_xml, OdsAxisStyleDef, OdsCellStyleDef,
};
pub use ooxml_extended_io::{
    parse_data_validations_xml, parse_json_array_of_records, parse_legacy_comments_xml,
    parse_sheet_protection_xml, parse_workbook_protection_xml, serialize_data_validations_xml,
    serialize_legacy_comments_xml, serialize_sheet_protection_xml,
    serialize_workbook_protection_xml, JsonScalar,
};
pub use outline_print::{PaginatedPageTile, SheetOutlineSpec, SheetPrintLayoutSpec};
pub use pivot_engine::{
    CalculatedPivotField, DateBucketKind, EvaluatedPivotCube, EvaluatedPivotRow, FieldBucketing,
    NumericBinSpec, PivotAxisField, PivotBaseItem, PivotFieldSortMode, PivotFilterField,
    PivotLayoutForm, PivotSlicerSpec, PivotSource, PivotSummaryFn, PivotTableSpec, PivotValueField,
    ShowValuesAs,
};
pub use pivot_olap::{
    evaluate_olap_cube, materialize_olap_cube_to_sheet, BitsetSlicer, OlapCubeConfig, OlapCubeGrid,
    OlapMeasureOp, OlapShowAs,
};
pub use power_query_etl::{
    ComputedColExpr, DataColumnType, EtlAggFn, EtlStep, FillNullDirection, JoinKind,
    QueryDataFrame, RowFilterPredicate, WindowFunctionKind,
};
pub use power_query_expr::{eval_m_expr, parse_m_expr, MBinOp, MExpr, PqTable};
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
pub use solver_lp_simplex::{
    minimize_lbfgs_box, solve_lp_relaxation, solve_milp, ConstraintSensitivity, LbfgsOptions,
    LbfgsSolution, LinearConstraint, LinearProgram, LinearVariable, LpSolutionReport,
    VariableSensitivity,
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
    PageMargins, PageSetup, ParsedInputKind, SheetId, SparseSheet, StoredCell, Style, StyleId,
    StyleRegistry, TableSpec, WorkbookViewSpec,
};

#[derive(Debug, Clone)]
pub(crate) struct WorkbookCheckpoint {
    sheets: Vec<SparseSheet>,
    styles: StyleRegistry,
    date_1904: bool,
    date_system: DateSystem,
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

/// Multi-sheet clean-room Excel engine combining bitboard sparse sheets, Dynamic Array `#SPILL!`
/// collision bitboards, Zone-Map + CSE Query Optimizer, region-indexed incremental DAG recalculation,
/// invertible Undo/Redo transactions, and DEFLATE OOXML I/O.
pub struct WorkbookEngine {
    sheets: Vec<SparseSheet>,
    styles: StyleRegistry,
    date_1904: bool,
    date_system: DateSystem,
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
    pub fn new(initial_sheet_name: impl Into<String>) -> Self {
        Self::with_default_font(initial_sheet_name, "Liberation Sans", 11.0)
    }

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

    #[inline]
    pub fn sheet_count(&self) -> usize {
        self.sheets.len()
    }

    #[inline]
    pub fn sheet_names(&self) -> Vec<&str> {
        self.sheets.iter().map(|s| s.name.as_str()).collect()
    }

    #[inline]
    pub fn is_date_1904(&self) -> bool {
        self.date_1904
    }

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

    pub fn date_system(&self) -> DateSystem {
        self.date_system
    }

    pub fn set_date_system(&mut self, sys: DateSystem) {
        if self.date_system != sys {
            self.date_system = sys;
            self.date_1904 = sys.is_1904();
            self.recalculate_all();
        }
    }

    pub fn set_clock_serial(&mut self, serial: Option<f64>) {
        if self.pinned_now_serial != serial {
            self.pinned_now_serial = serial;
            self.recalculate_all();
        }
    }

    #[inline]
    pub fn last_query_stats(&self) -> QueryStats {
        self.last_stats
    }

    #[inline]
    pub fn styles(&self) -> &StyleRegistry {
        &self.styles
    }

    pub fn sheet_id(&self, name: &str) -> Option<SheetId> {
        self.sheet_id_by_name(name)
    }

    pub fn add_sheet(&mut self, name: impl Into<String>) -> SheetId {
        let owned = name.into();
        if let Some(existing) = self.sheet_id(&owned) {
            return existing;
        }
        let id = SheetId(self.sheets.len() as u16);
        self.sheets.push(SparseSheet::new(owned));
        id
    }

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

    pub fn spill_rect<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<Option<CellRect>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self.spill_rect_of(sid, addr))
    }

    pub fn get_value(&self, sheet: SheetId, addr: CellAddr) -> CellValue {
        self.sheets
            .get(sheet.0 as usize)
            .map(|s| s.get_value(addr))
            .unwrap_or(CellValue::Error(CalcError::Ref))
    }

    pub fn get<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<CellValue, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self.get_value(sid, addr))
    }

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

    pub fn locale(&self) -> GridLocaleId {
        self.locale
    }

    pub fn set_locale(&mut self, locale: GridLocaleId) {
        self.locale = locale;
    }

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

    pub fn get_formatted_cell<S: IntoSheetSelector, C: IntoCellCoord>(
        &self,
        sheet: S,
        coord: C,
    ) -> Result<FormattedCell, EngineError> {
        self.get_formatted_cell_with_options(sheet, coord, self.locale, None)
    }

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

    pub fn set_show_grid_lines(&mut self, sheet: SheetId, visible: bool) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.show_grid_lines = visible;
        }
    }

    pub fn set_default_row_height(&mut self, sheet: SheetId, height_pt: f64) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.default_row_height = height_pt;
        }
    }

    pub fn set_row_height(&mut self, sheet: SheetId, row: u32, height_pt: f64) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.set_row_height(row, height_pt);
        }
    }

    pub fn set_col_width(&mut self, sheet: SheetId, min_col: u16, max_col: u16, width: f64) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.set_col_width(min_col, max_col, width);
        }
    }

    pub fn set_page_margins(&mut self, sheet: SheetId, margins: PageMargins) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.page_margins = margins;
        }
    }

    pub fn set_page_setup(&mut self, sheet: SheetId, setup: PageSetup) {
        if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
            sh.page_setup = Some(setup);
        }
    }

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
