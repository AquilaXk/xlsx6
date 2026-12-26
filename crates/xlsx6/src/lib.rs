#![forbid(unsafe_code)]

//! Pure-Rust spreadsheet engine facade (`xlsx6`).
//!
//! Re-exports the layered workspace crates through a single ergonomic entry point:
//! - [`grid`] (`xlsx6-grid`): sparse bitboard grid, flyweight styles, number formatters, locales, zone maps
//! - [`formula`] (`xlsx6-formula`): Pratt parser, 508 spreadsheet functions, dependency DAG, cost-based optimizer
//! - [`ooxml`] (`xlsx6-ooxml`): ZIP64/OPC, streaming SAX, ECMA-376 Agile crypto, structural diff
//! - [`edit`] (`xlsx6-edit`): `WorkbookEngine`, invertible undo/redo, pivot/filter/validation, collab/JSON bridge
//! - [`formats`] (`xlsx6-formats`): BIFF8 `.xls`, ODS/OpenFormula, CSV/CP949, Markdown/HTML/LaTeX/SQL, PowerQuery M, OLAP, LP/MILP solver, ETS/Monte Carlo, dense linear algebra
//! - [`render`] (`xlsx6-render`): TrueType SFNT rasterizer, chart renderer, print pagination & tiling, PDF 1.7 `/FontFile2`
//!
//! # Examples
//!
//! ## 1. Build a styled workbook and evaluate formulas
//!
//! ```rust
//! use xlsx6::{CellValue, Formula, Style, WorkbookBuilder};
//!
//! let header = Style::new().bold().fill("#1F4E78").color("#FFFFFF");
//! let mut wb = WorkbookBuilder::new("Summary")
//!     .header_row("A1", &["Item", "Qty", "Price", "Total"], Some(&header))?
//!     .cell("A2", "Widget")?
//!     .cell("B2", 4.0)?
//!     .cell("C2", 12.5)?
//!     .cell("D2", Formula("=B2*C2"))?
//!     .build();
//! wb.recalculate_all();
//! assert_eq!(wb.get("Summary", "D2")?, CellValue::Number(50.0));
//! # Ok::<(), xlsx6::EngineError>(())
//! ```
//!
//! ## 2. Serialize to OOXML `.xlsx` and verify zero-diff roundtrip
//!
//! ```rust
//! use xlsx6::{compare_xlsx_bytes, DiffOptions, Formula, WorkbookBuilder, WorkbookEngine};
//!
//! let mut wb = WorkbookBuilder::new("Ledger")
//!     .cell("A1", 100.0)?
//!     .cell("A2", 250.0)?
//!     .cell("A3", Formula("=SUM(A1:A2)"))?
//!     .build();
//! wb.recalculate_all();
//! let bytes_a = wb.to_xlsx_bytes();
//! let mut reloaded = WorkbookEngine::from_xlsx_bytes(&bytes_a)?;
//! reloaded.recalculate_all();
//! let bytes_b = reloaded.to_xlsx_bytes();
//! let report = compare_xlsx_bytes(&bytes_a, &bytes_b, &DiffOptions::default())
//!     .expect("compare serialized workbooks");
//! assert!(report.mismatches.is_empty());
//! # Ok::<(), xlsx6::EngineError>(())
//! ```
//!
//! ## 3. Render print pages to PNG, SVG, and PDF 1.7
//!
//! ```rust
//! use xlsx6::{
//!     FontRegistry, Formula, HeadlessRenderConfig, RenderPageOptions, WorkbookBuilder,
//!     WorkbookRenderExt,
//! };
//!
//! let mut wb = WorkbookBuilder::new("Report")
//!     .cell("A1", "Revenue")?
//!     .cell("B1", 1250.0)?
//!     .cell("A2", "Tax")?
//!     .cell("B2", Formula("=B1*0.1"))?
//!     .build();
//! wb.recalculate_all();
//!
//! let mut fonts = FontRegistry::load_system_defaults();
//! let pages = wb.render_workbook_pages(&mut fonts, &RenderPageOptions::default())?;
//! assert_eq!(pages.len(), 1);
//! assert!(pages[0].to_png_bytes().starts_with(b"\x89PNG\r\n\x1a\n"));
//!
//! let svg_pages = wb.render_print_pages_to_svg_bundle("Report", HeadlessRenderConfig::default())?;
//! assert!(!svg_pages.is_empty());
//! assert!(svg_pages[0].1.contains("<svg"));
//!
//! let pdf = wb.to_pdf_bytes()?;
//! assert!(pdf.starts_with(b"%PDF-1.7"));
//! # Ok::<(), xlsx6::EngineError>(())
//! ```

pub use xlsx6_edit as edit;
#[cfg(feature = "formats")]
pub use xlsx6_formats as formats;
pub use xlsx6_formula as formula;
pub use xlsx6_grid as grid;
pub use xlsx6_ooxml as ooxml;
#[cfg(feature = "render")]
pub use xlsx6_render as render;

pub use xlsx6_grid::{
    argb_to_rgb_hex, col_to_letters, letters_to_col, set_wasm_host_unix_ms, AutoFilterSpec,
    BorderKind, CalcError, CalcMode, CellAddr, CellRect, CellValue, CfRule, CfRuleKind, Cfvo,
    ColorSpec, ConditionalFormattingBlock, DataBarAxisPosition, DataBarSpec, DateSystem,
    DiscreteFilters, FillSpec, FilterColumnPredicate, FilterColumnSpec, GridError, GridLocaleId,
    HAlign, HierBitTree64, HierColZoneMap, IconSetKind, IconSetSpec, PageMargins, PageOrientation,
    PageSetup, SheetId, SheetKind, SheetVisibility, SparseColBitMatrix, SparseSheet, Sqref,
    StoredCell, StripeStats, Style, StyleId, StyleRegistry, TableSpec, VAlign, WorkbookContentKind,
};

pub use xlsx6_formula::{
    diagnose_formula_rich, parse_formula, CalcExecutionPlan, CalcQueryOptimizer, CostModel,
    FormulaDiagnostic, LookupKey, RobinHoodLookupIndex,
};

pub use xlsx6_ooxml::{
    compare_xlsx_bytes, decode_xlsx, decode_xlsx_with_limits, decrypt_agile_ooxml_bytes,
    encode_xlsx_with_schema, encrypt_agile_ooxml_bytes, read_opc_zip_with_limits,
    AgileCryptoLimits, AgileEncryptionProfile, AgileEntropy, CryptoError, DeflateError,
    DiffOptions, OoxmlError, OoxmlSecurityLimits, StreamingSaxLimits, StreamingSheetReader,
    StreamingSheetWriter, ZipSecurityLimits,
};

pub use xlsx6_edit::{
    decode_action_batch_json, decode_action_wire, decode_editor_action_json,
    encode_action_batch_json, encode_action_wire, encode_editor_action_json, sha256_digest,
    CellInput, CellNote, CellRef, DataTableFormulaSpec, EditorAction, EngineError, Formula,
    IgnoredErrorEntry, IntoCellCoord, IntoCellInput, IntoSheetSelector, JsonCodec, JsonError,
    JsonValue, RangeQuery, WatchWindowEntry, WorkbookBuilder, WorkbookEngine,
};

#[cfg(feature = "formats")]
pub use xlsx6_formats::{
    decode_cp949, encode_cp949, parse_ole2_streams, CsvEncoding, WorkbookFormatsExt,
};

#[cfg(feature = "render")]
pub use xlsx6_render::{
    col_width_chars_to_pt, decode_png_to_rgba, encode_rgba_to_png, extract_ooxml_charts_from_parts,
    fallback_char_width_em, is_east_asian_wide, paper_size_pt, plan_sheet_pages,
    quantize_col_width_px, quantize_row_height_px, rasterize_chart_to_fb,
    rasterize_pixel_canvas_scene, render_scene_to_svg, render_sheet_page_to_fb,
    render_sheet_pages_to_svg, render_workbook_pages_to_svg, resolve_shared_border_winner,
    snap_row_height_pt, subset_truetype_for_pdf, ClipRect, FontError, FontMetrics, FontRegistry,
    HeadlessRenderConfig, PageLayoutTile, ParsedOoxmlChart, PdfExportOptions, PixelBorderStyle,
    PixelCanvasConfig, PixelCanvasScene, RasterError, RenderPageOptions, RenderedSheetPage,
    RenderedSheetScene, RgbaFrameBuffer, SharedFontDb, SharedFontDbBuilder, TrueTypeFont,
    WorkbookRenderExt,
};

/// Alias for unified rendering options exposed cleanly in the DX API.
#[cfg(feature = "render")]
pub type RenderOptions = RenderPageOptions;
