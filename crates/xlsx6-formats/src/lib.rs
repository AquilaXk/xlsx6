#![forbid(unsafe_code)]

//! Pure-Rust multi-format codecs and numerical analytics crate (`xlsx6-formats`).
//!
//! Houses legacy/interchange spreadsheet codecs (BIFF8 `.xls`, OpenDocument `.ods` +
//! OpenFormula, RFC 4180 / CP949 CSV, Markdown/HTML/LaTeX/SQL exporters) alongside
//! advanced analytical solvers (PowerQuery M-expression evaluator, OLAP cube engine,
//! Revised Simplex / MILP / L-BFGS optimization, ETS / Monte Carlo simulation, and
//! dense linear algebra / Cooley-Tukey FFT).
//!
//! # Quick start
//!
//! ```rust
//! use xlsx6_edit::WorkbookEngine;
//! use xlsx6_formats::{CsvEncoding, WorkbookFormatsExt};
//! use xlsx6_grid::CellValue;
//!
//! let wb = WorkbookEngine::from_csv_bytes("Data", b"Item,Qty\nBolt,12\n", ',', Some(CsvEncoding::Utf8))
//!     .expect("valid CSV");
//! assert_eq!(wb.get("Data", "A2").expect("A2"), CellValue::Text("Bolt".to_owned()));
//! assert_eq!(wb.get("Data", "B2").expect("B2"), CellValue::Number(12.0));
//! ```

/// Complete 19-tool Statistical Analysis ToolPak engine with Fail-Closed caps.
pub(crate) mod analysis_toolpak;
/// Dense linear algebra, matrix decompositions, FFT, and missing-cell interpolation.
#[doc(hidden)]
pub mod array_matrix_ops;
/// BIFF8 RPN formula bytecode parser, decompiler, and compiler.
pub(crate) mod biff8_formula_codec;
/// OLE2 Compound File Binary container builder and BIFF8 `.xls` writer.
pub(crate) mod biff8_writer;
/// Legacy BIFF8 `.xls` reader and OLE2 `MS-OFFCRYPTO` inspector.
pub(crate) mod biff8_xls;
/// RFC 4180 CSV and Korean CP949 codec for worksheet import and export.
pub(crate) mod csv_codec;
/// Holt-Winters ETS time-series forecasting and Monte Carlo simulation engine.
#[doc(hidden)]
pub mod forecast_simulation;
/// Markdown, HTML, LaTeX, and SQL worksheet exporters.
#[doc(hidden)]
pub mod markdown_html_export;
/// Core OpenDocument Spreadsheet (`.ods`) import and export codec.
pub(crate) mod ods_codec;
/// Extended OpenDocument style parsing and OpenFormula conversion utilities.
pub(crate) mod ods_extended;
/// Multi-dimensional OLAP pivot cube and `HierBitTree64` cross-slicer engine.
pub(crate) mod pivot_olap;
/// PowerQuery-lite M-expression parser, evaluator, and tabular transformations.
pub(crate) mod power_query_expr;
/// Revised Simplex LP, branch-and-bound MILP, and box-constrained L-BFGS solvers.
pub(crate) mod solver_lp_simplex;
/// GRG Nonlinear B&B, deterministic Evolutionary solver, and Answer/Sensitivity/Limits reports.
pub(crate) mod solver_nonlinear;

pub use analysis_toolpak::{
    materialize_analysis_table, run_analysis_tool, AnalysisCellValue, AnalysisToolKind,
    AnalysisToolRequest, AnalysisToolTable, SamplingMode, ToolPakRandomDist, MAX_ANALYSIS_BINS,
    MAX_ANALYSIS_CELLS, MAX_ANALYSIS_ROWS_OUT, MAX_ANALYSIS_VARS, MAX_FOURIER_POINTS,
    MAX_REGRESSION_PREDICTORS,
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
pub use csv_codec::{decode_cp949, encode_cp949, parse_rfc4180_records, CsvEncoding};
pub use forecast_simulation::{
    acklam_normal_quantile, compute_ets_forecast, detect_acf_seasonality, EtsForecastOptions,
    EtsForecastReport, ForecastPoint, HistogramBucket, MonteCarloConfig, MonteCarloInputVar,
    MonteCarloOutputReport, Pcg64Rng, RandomDistribution, SamplingMethod, SeasonalModelKind,
};
pub use markdown_html_export::{
    export_sheet_to_html, export_sheet_to_latex, export_sheet_to_markdown, export_sheet_to_sql,
    html_escape, latex_escape, markdown_escape, HtmlExportOptions, LatexExportOptions,
    MarkdownExportOptions, SqlColumnType, SqlDialect, SqlExportOptions,
};
pub use ods_extended::{
    apply_ods_page_setup_from_styles_xml, excel_fn_to_openformula, excel_formula_to_openformula,
    export_ods_styled_bytes, export_ods_with_extras, format_ods_multiple_operations,
    format_ods_range_address, import_ods_styled_bytes, import_ods_with_extras,
    ods_cell_style_to_grid_style, openformula_fn_to_excel, openformula_to_excel_full,
    parse_ods_cell_range_address, parse_ods_multiple_operations, parse_ods_parity_extensions,
    parse_ods_styles_xml, OdsAxisStyleDef, OdsCellStyleDef, OdsShapeSpec, OdsWorkbookExtras,
    MAX_ODS_CF_BLOCKS, MAX_ODS_DB_RANGES, MAX_ODS_NAMED_RANGES, MAX_ODS_SCENARIOS, MAX_ODS_SHAPES,
    MAX_ODS_SPARKLINE_GROUPS, MAX_ODS_XML_BYTES, MAX_ODS_XML_DEPTH,
};
pub use pivot_olap::{
    evaluate_olap_cube, materialize_olap_cube_to_sheet, BitsetSlicer, OlapCubeConfig, OlapCubeGrid,
    OlapMeasureOp, OlapShowAs,
};
pub use power_query_expr::{eval_m_expr, parse_m_expr, MBinOp, MExpr, PqTable};
pub use solver_lp_simplex::{
    minimize_lbfgs_box, solve_lp_relaxation, solve_milp, ConstraintSensitivity, LbfgsOptions,
    LbfgsSolution, LinearConstraint, LinearProgram, LinearVariable, LpSolutionReport,
    VariableSensitivity,
};
pub use solver_nonlinear::{
    build_solver_reports, solve_spreadsheet_evolutionary, solve_spreadsheet_grg_bnb,
    EvolutionarySolverOptions, GrgBnbOptions, NonlinearSolverResult, SolverConstraintReport,
    SolverFullReport, SolverVariableReport, MAX_GRG_BNB_NODES, MAX_LIMIT_VARS,
    MAX_SENSITIVITY_ROWS,
};

use xlsx6_edit::{EngineError, IntoSheetSelector, SpreadsheetSolverModel, WorkbookEngine};
use xlsx6_grid::{CellAddr, CellRect, SheetId};
use xlsx6_ooxml::OoxmlError;

/// Extension trait attaching BIFF8 `.xls`, OpenDocument `.ods`, CSV/CP949, LP/MILP solver,
/// ETS/Monte Carlo forecasting, and dense linear algebra operations onto [`WorkbookEngine`].
pub trait WorkbookFormatsExt: Sized {
    /// Decodes a legacy BIFF8 BIFF8 `.xls` workbook stream inside an OLE2 container.
    fn from_biff8_xls_bytes(bytes: &[u8]) -> Result<Self, EngineError>;
    /// Exports all sheets into a self-contained OLE2 + BIFF8 `.xls` binary container.
    fn to_biff8_xls_bytes(&self) -> Vec<u8>;
    /// Exports all sheets into an OpenDocument Spreadsheet (`.ods`) container.
    fn to_ods_bytes(&self) -> Vec<u8>;
    /// Decodes an OpenDocument Spreadsheet (`.ods`) container into a [`WorkbookEngine`].
    fn from_ods_bytes(bytes: &[u8]) -> Result<Self, OoxmlError>;
    /// Exports a worksheet to RFC 4180 delimited CSV bytes in UTF-8, UTF-8 BOM, or CP949.
    fn export_sheet_csv_bytes(
        &self,
        sheet: impl IntoSheetSelector,
        delimiter: char,
        encoding: CsvEncoding,
    ) -> Result<Vec<u8>, EngineError>;
    /// Imports delimited CSV bytes (UTF-8 or CP949) into a new single-sheet workbook.
    fn from_csv_bytes(
        sheet_name: &str,
        bytes: &[u8],
        delimiter: char,
        encoding: Option<CsvEncoding>,
    ) -> Result<Self, EngineError>;
    /// Solves a spreadsheet LP/MILP model via finite-difference Jacobian extraction and Simplex/B&B.
    fn solve_spreadsheet_simplex_milp(
        &mut self,
        model: &SpreadsheetSolverModel,
    ) -> Result<LpSolutionReport, EngineError>;
    /// Generates an ETS forecast worksheet from historical timeline and value ranges.
    fn build_forecast_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        timeline_rect: CellRect,
        values_rect: CellRect,
        forecast_sheet_name: &str,
        options: EtsForecastOptions,
    ) -> Result<(SheetId, EtsForecastReport), EngineError>;
    /// Executes a checkpointed Monte Carlo simulation over workbook inputs and output cells.
    fn run_monte_carlo_simulation(
        &mut self,
        config: &MonteCarloConfig,
    ) -> Result<MonteCarloOutputReport, EngineError>;
    /// Multiplies two dense numeric cell ranges and writes the result matrix to `dest_top_left`.
    fn matrix_multiply_ranges_to_sheet(
        &mut self,
        left_sheet: impl IntoSheetSelector,
        left_rect: CellRect,
        right_sheet: impl IntoSheetSelector,
        right_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<CellRect, EngineError>;
    /// Solves linear system `A X = B` via LU decomposition and writes `X` to `dest_top_left`.
    fn matrix_lu_solve_to_sheet(
        &mut self,
        a_sheet: impl IntoSheetSelector,
        a_rect: CellRect,
        b_sheet: impl IntoSheetSelector,
        b_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<CellRect, EngineError>;
    /// Computes Householder QR decomposition and writes `Q` and `R` to the destination sheet.
    fn matrix_qr_decompose_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        q_top_left: CellAddr,
        r_top_left: CellAddr,
    ) -> Result<(CellRect, CellRect), EngineError>;
    /// Computes lower-triangular Cholesky decomposition and writes `L` to `dest_top_left`.
    fn matrix_cholesky_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<CellRect, EngineError>;
    /// Computes symmetric Jacobi eigendecomposition and writes eigenvalues/eigenvectors to `dest_top_left`.
    fn matrix_symmetric_eigen_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<(CellRect, SymmetricEigenResult), EngineError>;
    /// Computes a radix-2 Cooley-Tukey FFT/IFFT over a numeric column and writes complex components.
    fn radix2_fft_column_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_col_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
        inverse: bool,
    ) -> Result<(CellRect, Vec<Complex64>), EngineError>;
    /// Interpolates missing numeric cells within `rect` using the selected 1D/2D strategy.
    fn interpolate_missing_cells_in_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        mode: MissingCellInterpolationMode,
    ) -> Result<usize, EngineError>;
}

impl WorkbookFormatsExt for WorkbookEngine {
    fn from_biff8_xls_bytes(bytes: &[u8]) -> Result<Self, EngineError> {
        biff8_xls::from_biff8_xls_bytes(bytes)
    }

    fn to_biff8_xls_bytes(&self) -> Vec<u8> {
        biff8_xls::to_biff8_xls_bytes(self)
    }

    fn to_ods_bytes(&self) -> Vec<u8> {
        ods_codec::to_ods_bytes(self)
    }

    fn from_ods_bytes(bytes: &[u8]) -> Result<Self, OoxmlError> {
        ods_codec::from_ods_bytes(bytes)
    }

    fn export_sheet_csv_bytes(
        &self,
        sheet: impl IntoSheetSelector,
        delimiter: char,
        encoding: CsvEncoding,
    ) -> Result<Vec<u8>, EngineError> {
        csv_codec::export_sheet_csv_bytes(self, sheet, delimiter, encoding)
    }

    fn from_csv_bytes(
        sheet_name: &str,
        bytes: &[u8],
        delimiter: char,
        encoding: Option<CsvEncoding>,
    ) -> Result<Self, EngineError> {
        csv_codec::from_csv_bytes(sheet_name, bytes, delimiter, encoding)
    }

    fn solve_spreadsheet_simplex_milp(
        &mut self,
        model: &SpreadsheetSolverModel,
    ) -> Result<LpSolutionReport, EngineError> {
        solver_lp_simplex::solve_spreadsheet_simplex_milp(self, model)
    }

    fn build_forecast_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        timeline_rect: CellRect,
        values_rect: CellRect,
        forecast_sheet_name: &str,
        options: EtsForecastOptions,
    ) -> Result<(SheetId, EtsForecastReport), EngineError> {
        forecast_simulation::build_forecast_sheet(
            self,
            source_sheet,
            timeline_rect,
            values_rect,
            forecast_sheet_name,
            options,
        )
    }

    fn run_monte_carlo_simulation(
        &mut self,
        config: &MonteCarloConfig,
    ) -> Result<MonteCarloOutputReport, EngineError> {
        forecast_simulation::run_monte_carlo_simulation(self, config)
    }

    fn matrix_multiply_ranges_to_sheet(
        &mut self,
        left_sheet: impl IntoSheetSelector,
        left_rect: CellRect,
        right_sheet: impl IntoSheetSelector,
        right_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<CellRect, EngineError> {
        array_matrix_ops::matrix_multiply_ranges_to_sheet(
            self,
            left_sheet,
            left_rect,
            right_sheet,
            right_rect,
            dest_sheet,
            dest_top_left,
        )
    }

    fn matrix_lu_solve_to_sheet(
        &mut self,
        a_sheet: impl IntoSheetSelector,
        a_rect: CellRect,
        b_sheet: impl IntoSheetSelector,
        b_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<CellRect, EngineError> {
        array_matrix_ops::matrix_lu_solve_to_sheet(
            self,
            a_sheet,
            a_rect,
            b_sheet,
            b_rect,
            dest_sheet,
            dest_top_left,
        )
    }

    fn matrix_qr_decompose_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        q_top_left: CellAddr,
        r_top_left: CellAddr,
    ) -> Result<(CellRect, CellRect), EngineError> {
        array_matrix_ops::matrix_qr_decompose_to_sheet(
            self,
            source_sheet,
            source_rect,
            dest_sheet,
            q_top_left,
            r_top_left,
        )
    }

    fn matrix_cholesky_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<CellRect, EngineError> {
        array_matrix_ops::matrix_cholesky_to_sheet(
            self,
            source_sheet,
            source_rect,
            dest_sheet,
            dest_top_left,
        )
    }

    fn matrix_symmetric_eigen_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
    ) -> Result<(CellRect, SymmetricEigenResult), EngineError> {
        array_matrix_ops::matrix_symmetric_eigen_to_sheet(
            self,
            source_sheet,
            source_rect,
            dest_sheet,
            dest_top_left,
        )
    }

    fn radix2_fft_column_to_sheet(
        &mut self,
        source_sheet: impl IntoSheetSelector,
        source_col_rect: CellRect,
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
        inverse: bool,
    ) -> Result<(CellRect, Vec<Complex64>), EngineError> {
        array_matrix_ops::radix2_fft_column_to_sheet(
            self,
            source_sheet,
            source_col_rect,
            dest_sheet,
            dest_top_left,
            inverse,
        )
    }

    fn interpolate_missing_cells_in_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        mode: MissingCellInterpolationMode,
    ) -> Result<usize, EngineError> {
        array_matrix_ops::interpolate_missing_cells_in_range(self, sheet, rect, mode)
    }
}
