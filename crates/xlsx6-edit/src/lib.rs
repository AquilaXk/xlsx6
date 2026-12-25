#![forbid(unsafe_code)]

pub mod actions;
pub mod array_matrix_ops;
pub mod autofill;
pub mod biff8_formula_codec;
pub mod biff8_writer;
pub mod biff8_xls;
pub mod borders;
pub mod builder_sdk;
pub mod chart_renderer;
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
pub mod headless_renderer;
pub mod json_bridge;
pub mod links;
pub mod markdown_html_export;
pub mod named_styles;
pub mod ods_codec;
pub mod ods_extended;
pub mod ooxml_drawing_io;
pub mod ooxml_extended_io;
pub mod outline_print;
pub mod pdf_export;
pub mod pdf_subset;
pub mod pivot_engine;
pub mod pivot_olap;
pub mod pixel_rasterizer;
pub mod power_query_etl;
pub mod power_query_expr;
pub mod protection_audit;
pub mod rows_cols;
pub mod schema_validator_inspector;
pub mod sequence_detector;
pub mod sheet_renderer;
pub mod sheets;
pub mod solver_lp_simplex;
pub mod sparklines_charts;
pub mod styles_cascade;
pub mod tables_ops;
pub mod ttf_engine;
pub mod ttf_shaping;
pub mod validation_notes;
pub mod vector_canvas;
pub mod wasm_bridge;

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
pub use borders::BorderPreset;
pub use builder_sdk::{CellRef, RangeQuery, RenderOptions, WorkbookBuilder};
pub use chart_renderer::{
    extract_ooxml_charts_from_parts, parse_single_ooxml_chart_xml, rasterize_chart_to_fb,
    rasterize_sparkline_to_fb, ParsedOoxmlChart, ParsedOoxmlSeries, DEFAULT_CHART_PALETTE,
};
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
pub use headless_renderer::{
    render_scene_to_svg, HeadlessRenderConfig, RenderedBorderLine, RenderedCellBox,
    RenderedHeaderCell, RenderedSheetScene,
};
pub use json_bridge::{
    decode_action_batch_json, decode_editor_action_json, encode_action_batch_json,
    encode_editor_action_json, JsonCodec, JsonValue,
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
pub use ooxml_drawing_io::{
    blit_scaled_rgba_image, decode_embedded_media, parse_drawing_rels_map, parse_drawing_xml,
    rasterize_drawing_shape, write_drawing_xml, AnchorCellPoint, DecodedMediaImage,
    DrawingAnchorKind, DrawingAnchorObject, DrawingObjectKind, MediaImageFormat, PresetGeometry,
    EMU_PER_PT,
};
pub use ooxml_extended_io::{
    parse_data_validations_xml, parse_json_array_of_records, parse_legacy_comments_xml,
    parse_sheet_protection_xml, parse_workbook_protection_xml, serialize_data_validations_xml,
    serialize_legacy_comments_xml, serialize_sheet_protection_xml,
    serialize_workbook_protection_xml, JsonScalar,
};
pub use outline_print::{PaginatedPageTile, SheetOutlineSpec, SheetPrintLayoutSpec};
pub use pdf_export::PdfExportOptions;
pub use pdf_subset::{
    adler32, sfnt_checksum, subset_truetype_for_pdf, zlib_compress_pdf, SubsetTrueTypePdf,
};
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
pub use pixel_rasterizer::{
    argb_to_rgba_bytes, ascii_glyph_6x8, decode_png_to_rgba, draw_bitmap_text_line,
    draw_border_segment, draw_cf_icon_glyph, encode_rgba_to_png, glyph_advance_px,
    measure_bitmap_text_px, quantize_col_width_px, quantize_row_height_px,
    rasterize_pixel_canvas_scene, resolve_shared_border_winner, ClipRect, PixelAxisSlot,
    PixelBorderSegment, PixelBorderStyle, PixelCanvasConfig, PixelCanvasScene, PixelCellDraw,
    PixelDataBarDraw, PixelDiffSummary, PixelIconShape, PixelSelectionOverlay, RgbaFrameBuffer,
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
pub use sheet_renderer::{
    col_width_chars_to_pt, paper_size_pt, plan_sheet_pages, render_sheet_page_to_fb,
    snap_row_height_pt, PageLayoutTile, RenderPageOptions, RenderedSheetPage,
};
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
pub use ttf_engine::{
    FontMetrics, FontRegistry, GlyphHMetrics, GlyphOutline, OutlinePoint, RasterizedGlyph,
    TrueTypeFont,
};
pub use ttf_shaping::{
    expand_accounting_fill_text, is_cjk_breakable, is_kinsoku_no_end, is_kinsoku_no_start,
    is_rtl_char, solve_shrink_to_fit_px, split_bidi_runs, wrap_text_uax14_kinsoku,
    CellTextRotation, DirectionalRun, OpenTypeShapingTables, TextDirection,
};
pub use validation_notes::{
    CellNote, DataValidationKind, DataValidationRule, ThreadedReply, ValidationErrorStyle,
    ValidationVerdict,
};
pub use vector_canvas::{
    blend_pixel_cov, blit_alpha_mask_clipped, draw_truetype_text_clipped, fill_circle_aa,
    fill_polygon_aa, fill_rect_f64_aa, fill_rounded_rect_aa, fill_triangle_aa, fill_wedge_aa,
    stroke_circle_aa, stroke_dashed_line_aa, stroke_line_aa, stroke_polyline_aa,
};
pub use wasm_bridge::{locale_to_code, parse_locale_code, WasmBridgeReply, WasmDemoSession};
pub use xlsx6_formula::FillAxisDirection;

use std::collections::{BTreeMap, HashMap, HashSet};
use xlsx6_formula::{
    audit_expr, evaluate_cell_conditional_formatting, evaluate_cell_with_mode, parse_formula,
    parse_localized_formula, parse_or_preserve_raw_formula, parse_r1c1_formula,
    stringify_expr_ooxml_xlfn, stringify_formula_a1, stringify_formula_localized,
    stringify_formula_r1c1, DepGraph, EvalOutput, Expr, FormulaAuditReport, FormulaEvalMode,
    FormulaParseStatus, QueryPlanContext, QueryStats, WorkbookView,
};
use xlsx6_grid::{
    apply_auto_filter_to_sheet, current_now_serial_with_system, format_cell_value_with_width,
    parse_formatted_input, sort_sheet_rows_in_place, AutoFilterSpec, CalcError, CalcMode,
    CalcPrSpec, CellAddr, CellRect, CellValue, ConditionalFormattingBlock, DateSystem,
    DefinedNameRecord, DxfId, DxfSpec, ExtendedCellStyle, FormattedCell, FreezePane, GridLocaleId,
    HyperlinkSpec, PackedCoord, PageMargins, PageSetup, ParsedInputKind, SheetId, SheetVisibility,
    SortStateSpec, SparseSheet, StoredCell, Style, StyleId, StyleRegistry, TableSpec,
    WorkbookViewSpec,
};
use xlsx6_ooxml::{
    compare_xlsx_bytes, decode_xlsx, encode_xlsx_with_schema, DiffOptions, OoxmlError,
    OoxmlFormulaKind, WorkbookDiffReport,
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

    pub fn undo(&mut self) -> bool {
        let mut tx = match self.undo_stack.pop() {
            Some(t) => t,
            None => return false,
        };
        let mut dirty = Vec::new();
        for op in tx.ops.iter_mut().rev() {
            match op {
                AtomicUndo::Cell { coord, before, .. } => {
                    let cleared = self.apply_raw_cell_state(*coord, before.clone());
                    dirty.push(*coord);
                    dirty.extend(cleared);
                }
                AtomicUndo::MergeAdded { sheet, rect } => {
                    if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
                        sh.merges.retain(|m| m != rect);
                    }
                }
                AtomicUndo::FullState(snap) => {
                    let after_snap = Box::new(self.capture_checkpoint());
                    let prev = std::mem::replace(snap, after_snap);
                    self.restore_checkpoint(*prev);
                }
            }
        }
        if !dirty.is_empty() {
            self.recalc_from(&dirty);
        }
        self.redo_stack.push(tx);
        true
    }

    pub fn redo(&mut self) -> bool {
        let mut tx = match self.redo_stack.pop() {
            Some(t) => t,
            None => return false,
        };
        let mut dirty = Vec::new();
        for op in tx.ops.iter_mut() {
            match op {
                AtomicUndo::Cell { coord, after, .. } => {
                    let cleared = self.apply_raw_cell_state(*coord, after.clone());
                    dirty.push(*coord);
                    dirty.extend(cleared);
                }
                AtomicUndo::MergeAdded { sheet, rect } => {
                    if let Some(sh) = self.sheets.get_mut(sheet.0 as usize) {
                        sh.add_merge(*rect);
                    }
                }
                AtomicUndo::FullState(snap) => {
                    let before_snap = Box::new(self.capture_checkpoint());
                    let next = std::mem::replace(snap, before_snap);
                    self.restore_checkpoint(*next);
                }
            }
        }
        if !dirty.is_empty() {
            self.recalc_from(&dirty);
        }
        self.undo_stack.push(tx);
        true
    }

    fn clear_spill_ghosts_for(&mut self, anchor: PackedCoord) -> Vec<PackedCoord> {
        let mut cleared = Vec::new();
        let clean = anchor.without_anchors();
        if let Some(rect) = self.spill_rects.remove(&clean) {
            let sid = clean.sheet();
            let s_idx = sid.0 as usize;
            let anchor_addr = clean.addr();
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let pos = CellAddr { row: r, col: c };
                    if pos == anchor_addr {
                        continue;
                    }
                    if let Some(existing) = self.sheets[s_idx].get(pos).cloned() {
                        if existing.is_spill_ghost {
                            if existing.style.0 > 0 {
                                self.sheets[s_idx].set_cell(
                                    pos,
                                    StoredCell {
                                        raw_formula: None,
                                        value: CellValue::Blank,
                                        style: existing.style,
                                        is_spill_ghost: false,
                                    },
                                );
                            } else {
                                self.sheets[s_idx].clear_cell(pos);
                            }
                            cleared.push(pos.pack(sid));
                        }
                    }
                }
            }
        }
        cleared
    }

    fn apply_raw_cell_state(
        &mut self,
        coord: PackedCoord,
        state: Option<StoredCell>,
    ) -> Vec<PackedCoord> {
        let clean = coord.without_anchors();
        let s_idx = clean.sheet().0 as usize;
        let addr = clean.addr();
        let cleared_ghosts = self.clear_spill_ghosts_for(clean);
        self.dynamic_anchors.remove(&clean);
        self.dag.clear_target(clean);
        self.asts.remove(&clean);

        match state {
            None => {
                self.sheets[s_idx].clear_cell(addr);
            }
            Some(mut cell) => {
                let parsed_opt = cell.raw_formula.as_deref().map(parse_formula);
                if let Some(res) = parsed_opt {
                    match res {
                        Ok(ast) => {
                            let cur_sid = clean.sheet();
                            let sheets_ref = &self.sheets;
                            let defs_ref = &self.defined_ranges;
                            let tbls_ref = &self.tables;
                            let dag_mut = &mut self.dag;
                            let resolve_s = |name: &str| -> Option<SheetId> {
                                sheets_ref
                                    .iter()
                                    .position(|sn| sn.name.eq_ignore_ascii_case(name))
                                    .map(|i| SheetId(i as u16))
                            };
                            let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
                                let up = name.to_ascii_uppercase();
                                defs_ref
                                    .get(&(Some(cur_sid), up.clone()))
                                    .or_else(|| defs_ref.get(&(None, up)))
                                    .copied()
                            };
                            let resolve_t = |sh: SheetId,
                                             ca: CellAddr,
                                             tn: Option<&str>|
                             -> Option<TableSpec> {
                                match tn {
                                    Some(n) => tbls_ref
                                        .iter()
                                        .find(|t| {
                                            t.name.eq_ignore_ascii_case(n)
                                                || t.display_name.eq_ignore_ascii_case(n)
                                        })
                                        .cloned(),
                                    None => tbls_ref
                                        .iter()
                                        .find(|t| t.sheet_id == sh && t.rect.contains(ca))
                                        .cloned(),
                                }
                            };
                            dag_mut.bind_expr_with_tables(
                                clean, &ast, &resolve_s, &resolve_n, &resolve_t,
                            );
                            self.asts.insert(clean, ast);
                        }
                        Err(e) => {
                            cell.value = CellValue::Error(e);
                        }
                    }
                }
                self.sheets[s_idx].set_cell(addr, cell);
            }
        }
        cleared_ghosts
    }

    fn recalc_from(&mut self, roots: &[PackedCoord]) {
        self.recalc_from_internal(roots, false);
    }

    fn recalc_from_internal(&mut self, roots: &[PackedCoord], force: bool) {
        if !force && self.calc_pr.calc_mode == CalcMode::Manual {
            return;
        }
        let mut pending_roots = roots.to_vec();
        let mut plan = QueryPlanContext::new();

        for _hop in 0..8 {
            if pending_roots.is_empty() {
                break;
            }
            let touched_sheets: HashSet<SheetId> =
                pending_roots.iter().map(|r| r.sheet()).collect();
            let mut expanded_roots = std::mem::take(&mut pending_roots);
            for &anc in &self.dynamic_anchors {
                if touched_sheets.contains(&anc.sheet()) {
                    expanded_roots.push(anc);
                }
            }

            for sh in &mut self.sheets {
                sh.warm_zone_maps();
            }
            let schedule = self.dag.schedule_from(&expanded_roots);
            let scheduled_set: HashSet<PackedCoord> = schedule.ordered.iter().copied().collect();
            let mut spill_dirty: Vec<PackedCoord> = Vec::new();

            for target in schedule.ordered {
                if let Some(ast) = self.asts.get(&target).cloned() {
                    let old_cleared = self.clear_spill_ghosts_for(target);
                    for gc in old_cleared {
                        if !scheduled_set.contains(&gc.without_anchors()) {
                            spill_dirty.push(gc);
                        }
                    }
                    plan.stats.formulas_evaluated += 1;
                    let sid = target.sheet();
                    let s_idx = sid.0 as usize;
                    let addr = target.addr();
                    let mode = self
                        .formula_modes
                        .get(&target)
                        .copied()
                        .unwrap_or(FormulaEvalMode::DynamicArray);
                    let evaluated = evaluate_cell_with_mode(&ast, sid, addr, self, &mut plan, mode);

                    match evaluated {
                        EvalOutput::Scalar(val) => {
                            if mode == FormulaEvalMode::DynamicArray {
                                if let Ok(rect1) =
                                    CellRect::new(addr.row, addr.col, addr.row, addr.col)
                                {
                                    self.spill_rects.insert(target, rect1);
                                }
                            }
                            if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                self.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        value: val,
                                        is_spill_ghost: false,
                                        ..existing
                                    },
                                );
                            }
                        }
                        EvalOutput::Array(grid) => {
                            self.dynamic_anchors.insert(target);
                            if self.sheets[s_idx].has_spill_blocker(addr, grid.rows, grid.cols) {
                                if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                    self.sheets[s_idx].set_cell(
                                        addr,
                                        StoredCell {
                                            value: CellValue::Error(CalcError::Spill),
                                            is_spill_ghost: false,
                                            ..existing
                                        },
                                    );
                                }
                            } else {
                                if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                    self.sheets[s_idx].set_cell(
                                        addr,
                                        StoredCell {
                                            value: grid.get(0, 0).clone(),
                                            is_spill_ghost: false,
                                            ..existing
                                        },
                                    );
                                }
                                let end_r = addr.row + grid.rows - 1;
                                let end_c = addr.col + grid.cols - 1;
                                for r_off in 0..grid.rows {
                                    for c_off in 0..grid.cols {
                                        if r_off == 0 && c_off == 0 {
                                            continue;
                                        }
                                        let pos = CellAddr {
                                            row: addr.row + r_off,
                                            col: addr.col + c_off,
                                        };
                                        let new_v = grid.get(r_off, c_off).clone();
                                        let prev_v = self.sheets[s_idx].get_value(pos);
                                        let ghost_style = self.sheets[s_idx]
                                            .get(pos)
                                            .map(|c| c.style)
                                            .unwrap_or(StyleId(0));
                                        self.sheets[s_idx].set_cell(
                                            pos,
                                            StoredCell {
                                                raw_formula: None,
                                                value: new_v.clone(),
                                                style: ghost_style,
                                                is_spill_ghost: true,
                                            },
                                        );
                                        if prev_v != new_v {
                                            let gp = pos.pack(sid);
                                            if !scheduled_set.contains(&gp.without_anchors()) {
                                                spill_dirty.push(gp);
                                            }
                                        }
                                    }
                                }
                                if let Ok(rect) = CellRect::new(addr.row, addr.col, end_r, end_c) {
                                    self.spill_rects.insert(target, rect);
                                }
                            }
                            self.sheets[s_idx].warm_zone_maps();
                        }
                    }
                }
            }

            if !schedule.cyclic.is_empty() {
                if self.calc_pr.iterate {
                    let max_iters = self.calc_pr.iterate_count.clamp(1, 10_000);
                    let tol = self.calc_pr.iterate_delta.abs();
                    for &cyc in &schedule.cyclic {
                        let s_idx = cyc.sheet().0 as usize;
                        let addr = cyc.addr();
                        let _ = self.clear_spill_ghosts_for(cyc);
                        if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                            if matches!(
                                existing.value,
                                CellValue::Blank | CellValue::Error(CalcError::Cycle)
                            ) {
                                self.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        value: CellValue::Number(0.0),
                                        is_spill_ghost: false,
                                        ..existing
                                    },
                                );
                            }
                        }
                    }
                    for _iter in 0..max_iters {
                        plan.clear_cse_cache();
                        let mut max_change = 0.0f64;
                        let mut any_changed = false;
                        for &cyc in &schedule.cyclic {
                            if let Some(ast) = self.asts.get(&cyc).cloned() {
                                let s_idx = cyc.sheet().0 as usize;
                                let addr = cyc.addr();
                                let prev = self.sheets[s_idx].get_value(addr);
                                plan.stats.formulas_evaluated += 1;
                                let next_v = evaluate_cell_with_mode(
                                    &ast,
                                    cyc.sheet(),
                                    addr,
                                    self,
                                    &mut plan,
                                    FormulaEvalMode::LegacyScalar,
                                )
                                .into_scalar();
                                match (&prev, &next_v) {
                                    (CellValue::Number(a), CellValue::Number(b)) => {
                                        let diff = (*b - *a).abs();
                                        if diff > max_change {
                                            max_change = diff;
                                        }
                                        if diff > 0.0 {
                                            any_changed = true;
                                        }
                                    }
                                    _ if prev != next_v => {
                                        any_changed = true;
                                        max_change = f64::INFINITY;
                                    }
                                    _ => {}
                                }
                                if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                    self.sheets[s_idx].set_cell(
                                        addr,
                                        StoredCell {
                                            value: next_v,
                                            is_spill_ghost: false,
                                            ..existing
                                        },
                                    );
                                }
                            }
                        }
                        if !any_changed || max_change <= tol {
                            break;
                        }
                    }
                    // Evaluate any non-cyclic downstream dependents of converged cyclic cells
                    let cyc_roots: Vec<PackedCoord> = schedule.cyclic.iter().copied().collect();
                    let post_cyc = self.dag.schedule_from(&cyc_roots);
                    for dep in post_cyc.ordered {
                        if let Some(ast) = self.asts.get(&dep).cloned() {
                            let _ = self.clear_spill_ghosts_for(dep);
                            let s_idx = dep.sheet().0 as usize;
                            let addr = dep.addr();
                            let mode = self
                                .formula_modes
                                .get(&dep)
                                .copied()
                                .unwrap_or(FormulaEvalMode::DynamicArray);
                            let val = evaluate_cell_with_mode(
                                &ast,
                                dep.sheet(),
                                addr,
                                self,
                                &mut plan,
                                mode,
                            )
                            .into_scalar();
                            if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                                self.sheets[s_idx].set_cell(
                                    addr,
                                    StoredCell {
                                        value: val,
                                        is_spill_ghost: false,
                                        ..existing
                                    },
                                );
                            }
                        }
                    }
                } else {
                    for cyc in schedule.cyclic {
                        let s_idx = cyc.sheet().0 as usize;
                        let addr = cyc.addr();
                        let _ = self.clear_spill_ghosts_for(cyc);
                        if let Some(existing) = self.sheets[s_idx].get(addr).cloned() {
                            self.sheets[s_idx].set_cell(
                                addr,
                                StoredCell {
                                    value: CellValue::Error(CalcError::Cycle),
                                    is_spill_ghost: false,
                                    ..existing
                                },
                            );
                        }
                    }
                }
            }

            if spill_dirty.is_empty() {
                break;
            }
            plan.clear_cse_cache();
            pending_roots = spill_dirty;
        }
        self.last_stats = plan.stats;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn clear_undo_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub(crate) fn capture_checkpoint(&self) -> WorkbookCheckpoint {
        WorkbookCheckpoint {
            sheets: self.sheets.clone(),
            styles: self.styles.clone(),
            date_1904: self.date_1904,
            date_system: self.date_system,
            locale: self.locale,
            pinned_now_serial: self.pinned_now_serial,
            defined_ranges: self.defined_ranges.clone(),
            defined_formulas: self.defined_formulas.clone(),
            calc_pr: self.calc_pr,
            workbook_view: self.workbook_view,
            defined_name_records: self.defined_name_records.clone(),
            scoped_defined_names: self.scoped_defined_names.clone(),
            tables: self.tables.clone(),
            formula_modes: self.formula_modes.clone(),
            spill_rects: self.spill_rects.clone(),
            dynamic_anchors: self.dynamic_anchors.clone(),
            editor_meta: self.editor_meta.clone(),
        }
    }

    pub(crate) fn restore_checkpoint(&mut self, cp: WorkbookCheckpoint) {
        self.sheets = cp.sheets;
        self.styles = cp.styles;
        self.date_1904 = cp.date_1904;
        self.date_system = cp.date_system;
        self.locale = cp.locale;
        self.pinned_now_serial = cp.pinned_now_serial;
        self.defined_ranges = cp.defined_ranges;
        self.defined_formulas = cp.defined_formulas;
        self.calc_pr = cp.calc_pr;
        self.workbook_view = cp.workbook_view;
        self.defined_name_records = cp.defined_name_records;
        self.scoped_defined_names = cp.scoped_defined_names;
        self.tables = cp.tables;
        self.formula_modes = cp.formula_modes;
        self.spill_rects = cp.spill_rects;
        self.dynamic_anchors = cp.dynamic_anchors;
        self.editor_meta = cp.editor_meta;
        self.rebuild_dag_and_asts_without_recalc();
    }

    pub(crate) fn run_checkpointed_edit<T, F>(&mut self, op: F) -> Result<T, EngineError>
    where
        F: FnOnce(&mut Self) -> Result<T, EngineError>,
    {
        let before = Box::new(self.capture_checkpoint());
        match op(self) {
            Ok(out) => {
                self.undo_stack.push(EditTransaction {
                    ops: vec![AtomicUndo::FullState(before)],
                });
                self.redo_stack.clear();
                Ok(out)
            }
            Err(err) => {
                self.restore_checkpoint(*before);
                Err(err)
            }
        }
    }

    pub(crate) fn clear_all_sheet_spills(&mut self) {
        let anchors: Vec<PackedCoord> = self.spill_rects.keys().copied().collect();
        for anchor in anchors {
            self.clear_spill_ghosts_for(anchor);
        }
        self.dynamic_anchors.clear();
    }

    pub(crate) fn rebuild_dag_and_asts_without_recalc(&mut self) -> Vec<PackedCoord> {
        self.dag = DepGraph::new();
        self.asts.clear();

        let sheet_names: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
        let defs = self.defined_ranges.clone();
        let tbls = self.tables.clone();
        let resolve_s = |name: &str| -> Option<SheetId> {
            sheet_names
                .iter()
                .position(|sn| sn.eq_ignore_ascii_case(name))
                .map(|i| SheetId(i as u16))
        };
        let resolve_t = |sh: SheetId, ca: CellAddr, tn: Option<&str>| -> Option<TableSpec> {
            match tn {
                Some(n) => tbls
                    .iter()
                    .find(|t| {
                        t.name.eq_ignore_ascii_case(n) || t.display_name.eq_ignore_ascii_case(n)
                    })
                    .cloned(),
                None => tbls
                    .iter()
                    .find(|t| t.sheet_id == sh && t.rect.contains(ca))
                    .cloned(),
            }
        };

        let mut formula_roots = Vec::new();
        for idx in 0..self.sheets.len() {
            let sid = SheetId(idx as u16);
            let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
                let up = name.to_ascii_uppercase();
                defs.get(&(Some(sid), up.clone()))
                    .or_else(|| defs.get(&(None, up)))
                    .copied()
            };
            let formulas: Vec<(CellAddr, String)> = self.sheets[idx]
                .iter_all_rows()
                .into_iter()
                .flat_map(|(r, cells)| {
                    cells.into_iter().filter_map(move |(c, cell)| {
                        cell.raw_formula
                            .as_ref()
                            .map(|f| (CellAddr { row: r, col: c }, f.clone()))
                    })
                })
                .collect();

            for (addr, raw_f) in formulas {
                let packed = addr.pack(sid);
                if let Ok(ast) = parse_formula(&raw_f) {
                    self.dag
                        .bind_expr_with_tables(packed, &ast, &resolve_s, &resolve_n, &resolve_t);
                    self.asts.insert(packed, ast);
                    formula_roots.push(packed);
                }
            }
        }
        formula_roots
    }

    pub(crate) fn rebuild_all_formula_bindings_and_recalc(&mut self) {
        self.clear_all_sheet_spills();
        let roots = self.rebuild_dag_and_asts_without_recalc();
        for idx in 0..self.sheets.len() {
            let sid = SheetId(idx as u16);
            let bad_cells: Vec<(CellAddr, xlsx6_grid::CalcError)> = self.sheets[idx]
                .iter_all_rows()
                .into_iter()
                .flat_map(|(r, cells)| {
                    cells.into_iter().filter_map(move |(c, cell)| {
                        let addr = CellAddr { row: r, col: c };
                        match &cell.raw_formula {
                            Some(raw_f) => match parse_formula(raw_f) {
                                Ok(_) => None,
                                Err(e) => Some((addr, e)),
                            },
                            None => None,
                        }
                    })
                })
                .collect();
            for (addr, err) in bad_cells {
                if let Some(existing) = self.sheets[idx].get(addr).cloned() {
                    self.sheets[idx].set_cell(
                        addr,
                        StoredCell {
                            value: CellValue::Error(err),
                            ..existing
                        },
                    );
                }
            }
            let _ = sid;
        }
        if !roots.is_empty() {
            self.recalc_from(&roots);
        }
    }

    pub fn recalculate_all(&mut self) {
        let roots: Vec<PackedCoord> = self.asts.keys().copied().collect();
        if !roots.is_empty() {
            self.recalc_from_internal(&roots, true);
        }
    }

    pub fn auto_filter(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<Option<&AutoFilterSpec>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].auto_filter.as_ref())
    }

    pub fn set_auto_filter(
        &mut self,
        sheet: impl IntoSheetSelector,
        spec: AutoFilterSpec,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].auto_filter = Some(spec);
        self.apply_auto_filter(sid)
    }

    pub fn clear_auto_filter(&mut self, sheet: impl IntoSheetSelector) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].auto_filter = None;
        self.sheets[sid.0 as usize].active_filter_rects.clear();
        self.sheets[sid.0 as usize].clear_filter_hidden_rows();
        self.recalculate_visibility_sensitive_formulas(sid);
        Ok(())
    }

    pub fn apply_auto_filter(&mut self, sheet: impl IntoSheetSelector) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let today = self
            .pinned_now_serial
            .unwrap_or_else(|| current_now_serial_with_system(self.date_system))
            .floor() as i64;
        apply_auto_filter_to_sheet(
            &mut self.sheets[sid.0 as usize],
            &self.styles,
            self.date_system,
            today,
        );
        self.recalculate_visibility_sensitive_formulas(sid);
        Ok(())
    }

    pub fn sort_range_in_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        sort_state: &SortStateSpec,
    ) -> Result<Vec<(u32, u32)>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let mapping =
            sort_sheet_rows_in_place(&mut self.sheets[sid.0 as usize], sort_state, &self.styles);
        let mut dirty = Vec::new();
        for r in sort_state.range.min_row..=sort_state.range.max_row {
            for c in sort_state.range.min_col..=sort_state.range.max_col {
                let addr = CellAddr { row: r, col: c };
                let packed = addr.pack(sid);
                dirty.push(packed);
            }
        }
        self.rebind_sheet_formulas_after_row_permute(sid, sort_state.range);
        if !dirty.is_empty() {
            self.recalc_from(&dirty);
        }
        Ok(mapping)
    }

    fn rebind_sheet_formulas_after_row_permute(&mut self, sid: SheetId, rect: CellRect) {
        let sheet_names: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
        let defs = self.defined_ranges.clone();
        let resolve_s = |name: &str| -> Option<SheetId> {
            sheet_names
                .iter()
                .position(|sn| sn.eq_ignore_ascii_case(name))
                .map(|i| SheetId(i as u16))
        };
        let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
            let up = name.to_ascii_uppercase();
            defs.get(&(Some(sid), up.clone()))
                .or_else(|| defs.get(&(None, up)))
                .copied()
        };
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                let addr = CellAddr { row: r, col: c };
                let packed = addr.pack(sid);
                let rf_opt = self.sheets[sid.0 as usize]
                    .get(addr)
                    .and_then(|cell| cell.raw_formula.clone());
                match rf_opt {
                    Some(rf) => {
                        if let Ok(ast) = parse_formula(&rf) {
                            self.dag.bind_expr(packed, &ast, &resolve_s, &resolve_n);
                            self.asts.insert(packed, ast);
                        } else {
                            self.dag.clear_target(packed);
                            self.asts.remove(&packed);
                        }
                    }
                    None => {
                        self.dag.clear_target(packed);
                        self.asts.remove(&packed);
                    }
                }
            }
        }
    }

    pub fn set_row_hidden(
        &mut self,
        sheet: impl IntoSheetSelector,
        row: u32,
        hidden: bool,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].set_row_manual_hidden(row, hidden);
        self.recalculate_visibility_sensitive_formulas(sid);
        Ok(())
    }

    pub fn is_row_hidden(
        &self,
        sheet: impl IntoSheetSelector,
        row: u32,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].is_row_hidden(row))
    }

    pub fn is_row_filter_hidden(
        &self,
        sheet: impl IntoSheetSelector,
        row: u32,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].is_row_filter_hidden(row))
    }

    fn recalculate_visibility_sensitive_formulas(&mut self, sid: SheetId) {
        let max_r = self.sheets[sid.0 as usize]
            .extent()
            .map(|e| e.max_row)
            .unwrap_or(1);
        let probe = CellAddr {
            row: max_r.max(1),
            col: 1,
        }
        .pack(sid);
        let mut roots: Vec<PackedCoord> = self.asts.keys().copied().collect();
        roots.push(probe);
        self.recalc_from(&roots);
    }

    pub fn register_dxf(&mut self, dxf: DxfSpec) -> DxfId {
        self.styles.intern_dxf(dxf)
    }

    pub fn dxfs(&self) -> &[DxfSpec] {
        self.styles.dxfs()
    }

    pub fn add_conditional_formatting(
        &mut self,
        sheet: impl IntoSheetSelector,
        block: ConditionalFormattingBlock,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].conditional_formats.push(block);
        Ok(())
    }

    pub fn clear_conditional_formatting(
        &mut self,
        sheet: impl IntoSheetSelector,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].conditional_formats.clear();
        Ok(())
    }

    pub fn conditional_formats(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<&[ConditionalFormattingBlock], EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(&self.sheets[sid.0 as usize].conditional_formats)
    }

    pub fn get_extended_cell_style(
        &mut self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<ExtendedCellStyle, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let mut plan = QueryPlanContext::new();
        let ext = evaluate_cell_conditional_formatting(self, sid, addr, &self.styles, &mut plan);
        self.last_stats = plan.stats;
        Ok(ext)
    }

    pub fn calc_pr(&self) -> &CalcPrSpec {
        &self.calc_pr
    }

    pub fn set_calc_pr(&mut self, spec: CalcPrSpec) {
        self.calc_pr = spec;
    }

    pub fn workbook_view(&self) -> &WorkbookViewSpec {
        &self.workbook_view
    }

    pub fn set_workbook_view(&mut self, view: WorkbookViewSpec) {
        self.workbook_view = view;
    }

    pub fn defined_name_records(&self) -> &[DefinedNameRecord] {
        &self.defined_name_records
    }

    pub fn hyperlinks(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<&[HyperlinkSpec], EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(&self.sheets[sid.0 as usize].hyperlinks)
    }

    pub fn sheet_visibility(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<SheetVisibility, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.sheets[sid.0 as usize].visibility)
    }

    pub fn set_sheet_visibility(
        &mut self,
        sheet: impl IntoSheetSelector,
        vis: SheetVisibility,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.sheets[sid.0 as usize].visibility = vis;
        Ok(())
    }

    pub fn diff_against_xlsx_bytes(
        &self,
        other_xlsx: &[u8],
        opts: &DiffOptions,
    ) -> Result<WorkbookDiffReport, OoxmlError> {
        let my_bytes = self.to_xlsx_bytes();
        compare_xlsx_bytes(&my_bytes, other_xlsx, opts)
    }

    pub fn to_xlsx_bytes(&self) -> Vec<u8> {
        let records: Vec<DefinedNameRecord> = if !self.defined_name_records.is_empty() {
            self.defined_name_records.clone()
        } else {
            self.scoped_defined_names
                .iter()
                .map(|(n, sid, f)| DefinedNameRecord {
                    name: n.clone(),
                    local_sheet_id: *sid,
                    formula: f.clone(),
                    hidden: n == "_xlnm._FilterDatabase",
                    comment: None,
                })
                .collect()
        };
        let mut sheet_f_modes: Vec<Vec<(CellAddr, OoxmlFormulaKind)>> =
            vec![Vec::new(); self.sheets.len()];
        for (&packed, &mode) in &self.formula_modes {
            let s_idx = packed.sheet().0 as usize;
            if s_idx < sheet_f_modes.len() {
                let kind = match mode {
                    FormulaEvalMode::LegacyScalar => OoxmlFormulaKind::LegacyScalar,
                    FormulaEvalMode::DynamicArray => OoxmlFormulaKind::DynamicArray,
                    FormulaEvalMode::FixedCseArray(r) => OoxmlFormulaKind::FixedCseArray(r),
                };
                sheet_f_modes[s_idx].push((packed.addr(), kind));
            }
        }
        let has_dyn = !self.dynamic_anchors.is_empty()
            || sheet_f_modes.iter().any(|v| {
                v.iter()
                    .any(|(_, k)| matches!(k, OoxmlFormulaKind::DynamicArray))
            });
        let mut effective_preserved = self.preserved_parts.clone();
        if let Some(meta_json) =
            crate::json_bridge::encode_editor_metadata_json(&self.editor_meta, &self.styles)
        {
            effective_preserved.insert(
                crate::json_bridge::XLSX6_METADATA_PART_PATH.to_owned(),
                meta_json.into_bytes(),
            );
        } else {
            effective_preserved.remove(crate::json_bridge::XLSX6_METADATA_PART_PATH);
        }

        // Emit standard ECMA-376 xl/comments{N}.xml when cell_notes exist
        for s_idx in 0..self.sheets.len() {
            let sid = SheetId(s_idx as u16);
            let sheet_notes: Vec<(CellAddr, &CellNote)> = self
                .editor_meta
                .cell_notes
                .iter()
                .filter_map(|(&(s, addr), note)| if s == sid { Some((addr, note)) } else { None })
                .collect();
            let c_part = format!("xl/comments{}.xml", s_idx + 1);
            if !sheet_notes.is_empty() {
                let c_xml = crate::ooxml_extended_io::serialize_legacy_comments_xml(&sheet_notes);
                effective_preserved.insert(c_part, c_xml.into_bytes());
            }
        }

        let base_zip = encode_xlsx_with_schema(
            &self.sheets,
            &self.styles,
            self.date_1904,
            &self.calc_pr,
            &self.workbook_view,
            &records,
            &self.tables,
            &sheet_f_modes,
            has_dyn,
            &effective_preserved,
        );

        let need_xml_inject = self.editor_meta.workbook_protection.lock_structure
            || self.editor_meta.workbook_protection.lock_windows
            || self
                .editor_meta
                .workbook_protection
                .legacy_password_hash
                .is_some()
            || !self.editor_meta.sheet_protections.is_empty()
            || !self.editor_meta.data_validations.is_empty();
        if !need_xml_inject {
            return base_zip;
        }
        inject_ooxml_editor_metadata_tags(&base_zip, &self.editor_meta, self.sheets.len())
            .unwrap_or(base_zip)
    }

    pub fn from_xlsx_bytes_cached(bytes: &[u8]) -> Result<Self, OoxmlError> {
        let pkg = decode_xlsx(bytes)?;
        let sheets = if pkg.sheets.is_empty() {
            vec![SparseSheet::new("Sheet1")]
        } else {
            pkg.sheets
        };
        let mut defined_ranges = HashMap::new();
        let mut defined_formulas = HashMap::new();
        for (name, local_sid, target) in &pkg.scoped_defined_names {
            let scope = local_sid.map(SheetId);
            let upper = name.to_ascii_uppercase();
            let mut matched_range = false;
            if let Some(bang) = target.find('!') {
                let sh_part = target[..bang].trim().trim_matches('\'').replace("''", "'");
                let rg_part = target[bang + 1..].trim();
                if !rg_part.contains('(') && !rg_part.contains(',') {
                    if let Some(pos) = sheets
                        .iter()
                        .position(|s| s.name.eq_ignore_ascii_case(&sh_part))
                    {
                        if let Ok(rect) = CellRect::from_a1_range(rg_part) {
                            defined_ranges
                                .insert((scope, upper.clone()), (SheetId(pos as u16), rect));
                            matched_range = true;
                        }
                    }
                }
            }
            if !matched_range {
                let f_str = if target.starts_with('=') {
                    target.clone()
                } else {
                    format!("={}", target)
                };
                defined_formulas.insert((scope, upper), f_str);
            }
        }
        let mut formula_modes = HashMap::new();
        for (s_idx, modes) in pkg.sheet_formula_modes.into_iter().enumerate() {
            let sid = SheetId(s_idx as u16);
            for (addr, kind) in modes {
                let fm = match kind {
                    OoxmlFormulaKind::LegacyScalar => FormulaEvalMode::LegacyScalar,
                    OoxmlFormulaKind::DynamicArray => FormulaEvalMode::DynamicArray,
                    OoxmlFormulaKind::FixedCseArray(r) => FormulaEvalMode::FixedCseArray(r),
                };
                formula_modes.insert(addr.pack(sid).without_anchors(), fm);
            }
        }
        let mut engine = Self {
            sheets,
            styles: pkg.styles,
            date_1904: pkg.date_1904,
            date_system: pkg.date_system,
            locale: GridLocaleId::EnUs,
            pinned_now_serial: pkg.pinned_now_serial,
            calc_pr: pkg.calc_pr,
            workbook_view: pkg.workbook_view,
            defined_name_records: pkg.defined_name_records,
            defined_ranges,
            defined_formulas,
            scoped_defined_names: pkg.scoped_defined_names,
            tables: pkg.tables,
            dag: DepGraph::new(),
            asts: HashMap::new(),
            formula_modes,
            spill_rects: HashMap::new(),
            dynamic_anchors: HashSet::new(),
            preserved_parts: pkg.preserved_parts,
            editor_meta: EditorMetadata::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_stats: QueryStats::default(),
        };
        restore_editor_metadata_from_xlsx(&mut engine, bytes);
        Ok(engine)
    }

    pub fn from_xlsx_bytes(bytes: &[u8]) -> Result<Self, OoxmlError> {
        let pkg = decode_xlsx(bytes)?;
        let sheets = if pkg.sheets.is_empty() {
            vec![SparseSheet::new("Sheet1")]
        } else {
            pkg.sheets
        };

        let mut defined_ranges = HashMap::new();
        let mut defined_formulas = HashMap::new();
        for (name, local_sid, target) in &pkg.scoped_defined_names {
            let scope = local_sid.map(SheetId);
            let upper = name.to_ascii_uppercase();
            let mut matched_range = false;
            if let Some(bang) = target.find('!') {
                let sh_part = target[..bang].trim().trim_matches('\'').replace("''", "'");
                let rg_part = target[bang + 1..].trim();
                if !rg_part.contains('(') && !rg_part.contains(',') {
                    if let Some(pos) = sheets
                        .iter()
                        .position(|s| s.name.eq_ignore_ascii_case(&sh_part))
                    {
                        if let Ok(rect) = CellRect::from_a1_range(rg_part) {
                            defined_ranges
                                .insert((scope, upper.clone()), (SheetId(pos as u16), rect));
                            matched_range = true;
                        }
                    }
                }
            }
            if !matched_range {
                let f_str = if target.starts_with('=') {
                    target.clone()
                } else {
                    format!("={}", target)
                };
                defined_formulas.insert((scope, upper), f_str);
            }
        }

        let mut formula_modes = HashMap::new();
        for (s_idx, modes) in pkg.sheet_formula_modes.into_iter().enumerate() {
            let sid = SheetId(s_idx as u16);
            for (addr, kind) in modes {
                let fm = match kind {
                    OoxmlFormulaKind::LegacyScalar => FormulaEvalMode::LegacyScalar,
                    OoxmlFormulaKind::DynamicArray => FormulaEvalMode::DynamicArray,
                    OoxmlFormulaKind::FixedCseArray(r) => FormulaEvalMode::FixedCseArray(r),
                };
                formula_modes.insert(addr.pack(sid).without_anchors(), fm);
            }
        }

        let mut engine = Self {
            sheets,
            styles: pkg.styles,
            date_1904: pkg.date_1904,
            date_system: pkg.date_system,
            locale: GridLocaleId::EnUs,
            pinned_now_serial: pkg.pinned_now_serial,
            defined_ranges,
            defined_formulas,
            calc_pr: pkg.calc_pr,
            workbook_view: pkg.workbook_view,
            defined_name_records: pkg.defined_name_records,
            scoped_defined_names: pkg.scoped_defined_names,
            tables: pkg.tables,
            dag: DepGraph::new(),
            asts: HashMap::new(),
            formula_modes,
            spill_rects: HashMap::new(),
            dynamic_anchors: HashSet::new(),
            preserved_parts: pkg.preserved_parts,
            editor_meta: EditorMetadata::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_stats: QueryStats::default(),
        };

        let sheet_names: Vec<String> = engine.sheets.iter().map(|s| s.name.clone()).collect();
        let defs = engine.defined_ranges.clone();
        let resolve_s = |name: &str| -> Option<SheetId> {
            sheet_names
                .iter()
                .position(|sn| sn.eq_ignore_ascii_case(name))
                .map(|i| SheetId(i as u16))
        };

        let mut formula_roots = Vec::new();
        for idx in 0..engine.sheets.len() {
            let sid = SheetId(idx as u16);
            let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
                let up = name.to_ascii_uppercase();
                defs.get(&(Some(sid), up.clone()))
                    .or_else(|| defs.get(&(None, up)))
                    .copied()
            };
            let formulas: Vec<(CellAddr, String)> = engine.sheets[idx]
                .iter_all_rows()
                .into_iter()
                .flat_map(|(r, cells)| {
                    cells.into_iter().filter_map(move |(c, cell)| {
                        cell.raw_formula
                            .as_ref()
                            .map(|f| (CellAddr { row: r, col: c }, f.clone()))
                    })
                })
                .collect();

            for (addr, raw_f) in formulas {
                let packed = addr.pack(sid);
                match parse_formula(&raw_f) {
                    Ok(ast) => {
                        let tbls = engine.tables.clone();
                        let resolve_t =
                            |sh: SheetId, ca: CellAddr, tn: Option<&str>| -> Option<TableSpec> {
                                match tn {
                                    Some(n) => tbls
                                        .iter()
                                        .find(|t| {
                                            t.name.eq_ignore_ascii_case(n)
                                                || t.display_name.eq_ignore_ascii_case(n)
                                        })
                                        .cloned(),
                                    None => tbls
                                        .iter()
                                        .find(|t| t.sheet_id == sh && t.rect.contains(ca))
                                        .cloned(),
                                }
                            };
                        engine.dag.bind_expr_with_tables(
                            packed, &ast, &resolve_s, &resolve_n, &resolve_t,
                        );
                        engine.asts.insert(packed, ast);
                        formula_roots.push(packed);
                    }
                    Err(e) => {
                        if let Some(existing) = engine.sheets[idx].get(addr).cloned() {
                            engine.sheets[idx].set_cell(
                                addr,
                                StoredCell {
                                    value: CellValue::Error(e),
                                    ..existing
                                },
                            );
                        }
                    }
                }
            }
        }
        restore_editor_metadata_from_xlsx(&mut engine, bytes);
        if !formula_roots.is_empty() {
            let skip_manual_load_recalc = engine.calc_pr.calc_mode == CalcMode::Manual
                && !engine.calc_pr.full_calc_on_load
                && !engine.calc_pr.force_full_calc
                && formula_roots.iter().all(|pk| {
                    !engine.sheets[pk.sheet().0 as usize]
                        .get_value(pk.addr())
                        .is_blank()
                });
            if !skip_manual_load_recalc {
                engine.recalc_from_internal(&formula_roots, true);
            }
        }
        Ok(engine)
    }
}

fn inject_ooxml_editor_metadata_tags(
    zip_bytes: &[u8],
    meta: &EditorMetadata,
    sheet_count: usize,
) -> Option<Vec<u8>> {
    let mut parts = xlsx6_ooxml::read_opc_zip(zip_bytes).ok()?;
    let wb_prot_xml =
        crate::ooxml_extended_io::serialize_workbook_protection_xml(&meta.workbook_protection);
    if !wb_prot_xml.is_empty() {
        if let Some(wb_bytes) = parts.get_mut("xl/workbook.xml") {
            if let Ok(wb_str) = std::str::from_utf8(wb_bytes) {
                if !wb_str.contains("<workbookProtection") {
                    if let Some(pos) = wb_str.find("<sheets") {
                        let mut patched = String::with_capacity(wb_str.len() + wb_prot_xml.len());
                        patched.push_str(&wb_str[..pos]);
                        patched.push_str(&wb_prot_xml);
                        patched.push_str(&wb_str[pos..]);
                        *wb_bytes = patched.into_bytes();
                    }
                }
            }
        }
    }

    for s_idx in 0..sheet_count {
        let sid = SheetId(s_idx as u16);
        let sp_xml = meta
            .sheet_protections
            .get(&sid)
            .map(crate::ooxml_extended_io::serialize_sheet_protection_xml)
            .unwrap_or_default();
        let dv_xml = meta
            .data_validations
            .get(&sid)
            .map(|r| crate::ooxml_extended_io::serialize_data_validations_xml(r))
            .unwrap_or_default();
        if sp_xml.is_empty() && dv_xml.is_empty() {
            continue;
        }
        let sh_path = format!("xl/worksheets/sheet{}.xml", s_idx + 1);
        if let Some(sh_bytes) = parts.get_mut(&sh_path) {
            if let Ok(sh_str) = std::str::from_utf8(sh_bytes) {
                let mut patched = sh_str.to_owned();
                if !sp_xml.is_empty() && !patched.contains("<sheetProtection") {
                    if let Some(end_sd) = patched.find("</sheetData>") {
                        let ins = end_sd + "</sheetData>".len();
                        patched.insert_str(ins, &sp_xml);
                    }
                }
                if !dv_xml.is_empty() && !patched.contains("<dataValidations") {
                    let ins = patched
                        .find("<pageMargins")
                        .or_else(|| patched.find("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &dv_xml);
                }
                *sh_bytes = patched.into_bytes();
            }
        }
    }
    Some(xlsx6_ooxml::write_opc_zip(&parts))
}

fn restore_editor_metadata_from_xlsx(engine: &mut WorkbookEngine, raw_xlsx: &[u8]) {
    if let Some(json_bytes) = engine
        .preserved_parts
        .get(crate::json_bridge::XLSX6_METADATA_PART_PATH)
        .cloned()
    {
        if let Ok(json_str) = std::str::from_utf8(&json_bytes) {
            if let Ok(restored) =
                crate::json_bridge::decode_editor_metadata_json(json_str, &mut engine.styles)
            {
                engine.editor_meta = restored;
                return;
            }
        }
    }

    // Fallback: parse standard ECMA-376 OOXML tags from third-party workbooks!
    let parts = match xlsx6_ooxml::read_opc_zip(raw_xlsx) {
        Ok(p) => p,
        Err(_) => return,
    };
    if let Some(wb_bytes) = parts.get("xl/workbook.xml") {
        if let Ok(wb_xml) = std::str::from_utf8(wb_bytes) {
            if let Some(wp) = crate::ooxml_extended_io::parse_workbook_protection_xml(wb_xml) {
                engine.editor_meta.workbook_protection = wp;
            }
        }
    }
    for s_idx in 0..engine.sheets.len() {
        let sid = SheetId(s_idx as u16);
        let sh_path = format!("xl/worksheets/sheet{}.xml", s_idx + 1);
        if let Some(sh_bytes) = parts.get(&sh_path) {
            if let Ok(sh_xml) = std::str::from_utf8(sh_bytes) {
                let dvs = crate::ooxml_extended_io::parse_data_validations_xml(sh_xml);
                if !dvs.is_empty() {
                    engine.editor_meta.data_validations.insert(sid, dvs);
                }
                if let Some(sp) = crate::ooxml_extended_io::parse_sheet_protection_xml(sh_xml) {
                    engine.editor_meta.sheet_protections.insert(sid, sp);
                }
            }
        }
        let c_path = format!("xl/comments{}.xml", s_idx + 1);
        if let Some(c_bytes) = parts.get(&c_path) {
            if let Ok(c_xml) = std::str::from_utf8(c_bytes) {
                for (addr, note) in crate::ooxml_extended_io::parse_legacy_comments_xml(c_xml) {
                    engine.editor_meta.cell_notes.insert((sid, addr), note);
                }
            }
        }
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
