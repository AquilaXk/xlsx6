#![forbid(unsafe_code)]

//! Clean-room pure-Rust spreadsheet engine facade (`xlsx6`).
//!
//! Re-exports the layered workspace crates through a single ergonomic entry point:
//! - [`grid`] (`xlsx6-grid`): sparse bitboard grid, flyweight styles, number formatters, locales, zone maps
//! - [`formula`] (`xlsx6-formula`): Pratt parser, 508 spreadsheet functions, dependency DAG, cost-based optimizer
//! - [`ooxml`] (`xlsx6-ooxml`): ZIP64/OPC, streaming SAX, ECMA-376 Agile crypto, structural diff
//! - [`edit`] (`xlsx6-edit`): `WorkbookEngine`, invertible undo/redo, pivot/filter/validation, collab/JSON bridge
//! - [`formats`] (`xlsx6-formats`): BIFF8 `.xls`, ODS/OpenFormula, CSV/CP949, Markdown/HTML/LaTeX/SQL, PowerQuery M, OLAP, LP/MILP solver, ETS/Monte Carlo, dense linear algebra
//! - [`render`] (`xlsx6-render`): TrueType SFNT rasterizer, chart renderer, print pagination & tiling, PDF 1.7 `/FontFile2`

pub use xlsx6_edit as edit;
pub use xlsx6_formats as formats;
pub use xlsx6_formula as formula;
pub use xlsx6_grid as grid;
pub use xlsx6_ooxml as ooxml;
pub use xlsx6_render as render;

pub use xlsx6_grid::{
    argb_to_rgb_hex, col_to_letters, letters_to_col, set_wasm_host_unix_ms, AutoFilterSpec,
    BorderKind, CalcError, CalcMode, CellAddr, CellRect, CellValue, CfRule, CfRuleKind, Cfvo,
    ColorSpec, ConditionalFormattingBlock, DataBarAxisPosition, DataBarSpec, DateSystem,
    DiscreteFilters, FillSpec, FilterColumnPredicate, FilterColumnSpec, GridError, GridLocaleId,
    HAlign, HierBitTree64, HierColZoneMap, IconSetKind, IconSetSpec, PageMargins, PageOrientation,
    PageSetup, SheetId, SheetVisibility, SparseColBitMatrix, SparseSheet, Sqref, StoredCell,
    StripeStats, Style, StyleId, StyleRegistry, TableSpec, VAlign,
};

pub use xlsx6_formula::{
    diagnose_formula_rich, parse_formula, CalcExecutionPlan, CalcQueryOptimizer, CostModel,
    FormulaDiagnostic, LookupKey, RobinHoodLookupIndex,
};

pub use xlsx6_ooxml::{
    compare_xlsx_bytes, decode_xlsx, encode_xlsx_with_schema, CryptoError, DeflateError,
    DiffOptions, OoxmlError, StreamingSaxLimits, StreamingSheetReader, StreamingSheetWriter,
};

pub use xlsx6_edit::{
    decode_action_batch_json, decode_action_wire, decode_editor_action_json,
    encode_action_batch_json, encode_action_wire, encode_editor_action_json, sha256_digest,
    CellInput, CellNote, CellRef, EditorAction, EngineError, Formula, IntoCellCoord, IntoCellInput,
    IntoSheetSelector, JsonCodec, JsonError, JsonValue, RangeQuery, WorkbookBuilder,
    WorkbookEngine,
};

pub use xlsx6_formats::{
    decode_cp949, encode_cp949, parse_ole2_streams, CsvEncoding, WorkbookFormatsExt,
};

pub use xlsx6_render::{
    col_width_chars_to_pt, decode_png_to_rgba, encode_rgba_to_png, extract_ooxml_charts_from_parts,
    paper_size_pt, plan_sheet_pages, quantize_col_width_px, quantize_row_height_px,
    rasterize_chart_to_fb, rasterize_pixel_canvas_scene, render_scene_to_svg,
    render_sheet_page_to_fb, resolve_shared_border_winner, snap_row_height_pt,
    subset_truetype_for_pdf, ClipRect, FontError, FontMetrics, FontRegistry, HeadlessRenderConfig,
    PageLayoutTile, ParsedOoxmlChart, PdfExportOptions, PixelBorderStyle, PixelCanvasConfig,
    PixelCanvasScene, RasterError, RenderPageOptions, RenderedSheetPage, RenderedSheetScene,
    RgbaFrameBuffer, TrueTypeFont, WorkbookRenderExt,
};

/// Alias for unified rendering options exposed cleanly in the DX API.
pub type RenderOptions = RenderPageOptions;
