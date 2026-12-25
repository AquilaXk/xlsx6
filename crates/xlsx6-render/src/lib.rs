#![forbid(unsafe_code)]

//! Pure-Rust TrueType SFNT rasterizer, vector canvas, OOXML chart renderer,
//! horizontal/vertical print paginator, and PDF 1.7 `/FontFile2` writer for `xlsx6`.
//!
//! # Quick start
//!
//! ```rust
//! use xlsx6_render::{decode_png_to_rgba, encode_rgba_to_png, RenderPageOptions, RgbaFrameBuffer};
//!
//! let opts = RenderPageOptions::new().with_dpi(96.0).with_print_headings(true);
//! assert_eq!(opts.dpi, 96.0);
//!
//! let fb = RgbaFrameBuffer::new(4, 4, 0xFF1F_4E78);
//! let png = encode_rgba_to_png(fb.width, fb.height, &fb.pixels);
//! let (w, h, rgba) = decode_png_to_rgba(&png).expect("valid PNG");
//! assert_eq!((w, h, rgba.len()), (4, 4, 64));
//! ```

#[doc(hidden)]
pub mod chart_renderer;
#[doc(hidden)]
pub mod headless_renderer;
#[doc(hidden)]
pub mod jpeg_decode;
#[doc(hidden)]
pub mod ooxml_drawing_io;
#[doc(hidden)]
pub mod page_scene;
pub(crate) mod pdf_export;
pub(crate) mod pdf_subset;
#[doc(hidden)]
pub mod pixel_rasterizer;
pub(crate) mod sheet_renderer;
#[doc(hidden)]
pub mod ttf_engine;
#[doc(hidden)]
pub mod ttf_shaping;
#[doc(hidden)]
pub mod vector_canvas;

use std::fmt;

use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};
use xlsx6_grid::{CellAddr, CellRect};

/// Typed error returned by TrueType SFNT font loading and parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontError {
    InvalidSfnt(String),
    Io(String),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSfnt(msg) => write!(f, "invalid TrueType/SFNT font: {msg}"),
            Self::Io(msg) => write!(f, "font I/O error: {msg}"),
        }
    }
}

impl std::error::Error for FontError {}

/// Typed error returned by PNG/RGBA rasterization and image decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RasterError {
    InvalidPng(String),
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPng(msg) => write!(f, "invalid PNG raster: {msg}"),
        }
    }
}

impl std::error::Error for RasterError {}

pub use chart_renderer::{
    extract_ooxml_charts_from_parts, parse_single_ooxml_chart_xml, rasterize_chart_to_fb,
    rasterize_parsed_ooxml_chart_to_fb, rasterize_sparkline_to_fb, ParsedOoxmlChart,
    ParsedOoxmlSeries, DEFAULT_CHART_PALETTE,
};
pub use headless_renderer::{
    compute_horizontal_text_overflow_span, render_print_pages_to_svg_bundle, render_scene_to_svg,
    render_sheet_scene, HeadlessRenderConfig, RenderedBorderLine, RenderedCellBox,
    RenderedHeaderCell, RenderedSheetScene,
};
pub use ooxml_drawing_io::{
    blit_scaled_rgba_image, decode_embedded_media, extract_sheet_background_picture,
    parse_drawing_rels_map, parse_drawing_xml, rasterize_drawing_shape, write_drawing_xml,
    AnchorCellPoint, DecodedMediaImage, DrawingAnchorKind, DrawingAnchorObject, DrawingObjectKind,
    MediaImageFormat, PresetGeometry, SheetBackgroundPicture, EMU_PER_PT,
};
pub use page_scene::{
    build_page_scene, render_page_scene_to_svg, render_sheet_pages_to_svg,
    render_workbook_pages_to_svg, PageScene, PageSceneBorder, PageSceneCell, PageSceneChart,
    PageSceneChartKind, PageSceneDrawing, PageSceneDrawingKind, PageSceneSparkline,
};
pub use pdf_export::{
    export_sheet_pdf_with_options, export_sheet_vector_pdf, export_workbook_pdf_with_options,
    PdfExportOptions,
};
pub use pdf_subset::{
    adler32, sfnt_checksum, subset_truetype_for_pdf, zlib_compress_pdf, SubsetTrueTypePdf,
};
pub use pixel_rasterizer::{
    argb_to_rgba_bytes, ascii_glyph_6x8, build_pixel_canvas_scene, decode_png_to_rgba,
    draw_bitmap_text_line, draw_border_segment, draw_cf_icon_glyph, encode_rgba_to_png,
    glyph_advance_px, measure_bitmap_text_px, quantize_col_width_px, quantize_row_height_px,
    rasterize_pixel_canvas_scene, render_viewport_to_rgba, resolve_shared_border_winner, ClipRect,
    PixelAxisSlot, PixelBorderSegment, PixelBorderStyle, PixelCanvasConfig, PixelCanvasScene,
    PixelCellDraw, PixelDataBarDraw, PixelDiffSummary, PixelIconShape, PixelSelectionOverlay,
    RgbaFrameBuffer,
};
pub use sheet_renderer::{
    col_width_chars_to_pt, paper_size_pt, plan_sheet_pages, render_page_scene_to_fb,
    render_sheet_page_to_fb, render_sheet_pages, render_workbook_pages, snap_row_height_pt,
    PageLayoutTile, RenderPageOptions, RenderedSheetPage,
};
pub use ttf_engine::{
    FontMetrics, FontRegistry, GlyphHMetrics, GlyphOutline, OutlinePoint, RasterizedGlyph,
    TrueTypeFont,
};
pub use ttf_shaping::{
    expand_accounting_fill_text, is_cjk_breakable, is_kinsoku_no_end, is_kinsoku_no_start,
    is_rtl_char, solve_shrink_to_fit_px, split_bidi_runs, wrap_text_uax14_kinsoku,
    CellTextRotation, DirectionalRun, OpenTypeShapingTables, TextDirection,
};
pub use vector_canvas::{
    blend_pixel_cov, blit_alpha_mask_clipped, draw_truetype_text_clipped, fill_circle_aa,
    fill_polygon_aa, fill_rect_f64_aa, fill_rounded_rect_aa, fill_triangle_aa, fill_wedge_aa,
    stroke_circle_aa, stroke_dashed_line_aa, stroke_line_aa, stroke_polyline_aa,
};

/// Extension trait attaching TrueType page rendering, PDF 1.7 export, headless SVG scene
/// generation, pixel viewport rasterization, and OOXML chart inspection onto [`WorkbookEngine`].
pub trait WorkbookRenderExt {
    fn render_sheet_pages(
        &mut self,
        sheet: impl IntoSheetSelector,
        fonts: &mut FontRegistry,
        opts: &RenderPageOptions,
    ) -> Result<Vec<RenderedSheetPage>, EngineError>;

    fn render_workbook_pages(
        &mut self,
        fonts: &mut FontRegistry,
        opts: &RenderPageOptions,
    ) -> Result<Vec<RenderedSheetPage>, EngineError>;

    fn export_sheet_vector_pdf(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect_opt: Option<CellRect>,
    ) -> Result<Vec<u8>, EngineError>;

    fn export_sheet_pdf_with_options(
        &mut self,
        sheet: impl IntoSheetSelector,
        fonts: &mut FontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, EngineError>;

    fn export_workbook_pdf_with_options(
        &mut self,
        fonts: &mut FontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, EngineError>;

    fn to_pdf_bytes(&mut self) -> Result<Vec<u8>, EngineError>;

    fn render_sheet_scene(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        cfg: HeadlessRenderConfig,
    ) -> Result<RenderedSheetScene, EngineError>;

    fn build_pixel_canvas_scene(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        cfg: PixelCanvasConfig,
    ) -> Result<PixelCanvasScene, EngineError>;

    fn render_viewport_to_rgba(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        cfg: PixelCanvasConfig,
    ) -> Result<RgbaFrameBuffer, EngineError>;

    fn preserved_ooxml_charts(&self) -> Vec<ParsedOoxmlChart>;

    fn compute_horizontal_text_overflow_span(
        &self,
        sheet: impl IntoSheetSelector,
        addr: CellAddr,
        max_col_bound: u16,
    ) -> Result<(u16, u16), EngineError>;

    fn render_print_pages_to_svg_bundle(
        &mut self,
        sheet: impl IntoSheetSelector,
        config: HeadlessRenderConfig,
    ) -> Result<Vec<(usize, String)>, EngineError>;
}

impl WorkbookRenderExt for WorkbookEngine {
    fn render_sheet_pages(
        &mut self,
        sheet: impl IntoSheetSelector,
        fonts: &mut FontRegistry,
        opts: &RenderPageOptions,
    ) -> Result<Vec<RenderedSheetPage>, EngineError> {
        render_sheet_pages(self, sheet, fonts, opts)
    }

    fn render_workbook_pages(
        &mut self,
        fonts: &mut FontRegistry,
        opts: &RenderPageOptions,
    ) -> Result<Vec<RenderedSheetPage>, EngineError> {
        render_workbook_pages(self, fonts, opts)
    }

    fn export_sheet_vector_pdf(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect_opt: Option<CellRect>,
    ) -> Result<Vec<u8>, EngineError> {
        export_sheet_vector_pdf(self, sheet, rect_opt)
    }

    fn export_sheet_pdf_with_options(
        &mut self,
        sheet: impl IntoSheetSelector,
        fonts: &mut FontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, EngineError> {
        export_sheet_pdf_with_options(self, sheet, fonts, opts)
    }

    fn export_workbook_pdf_with_options(
        &mut self,
        fonts: &mut FontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, EngineError> {
        export_workbook_pdf_with_options(self, fonts, opts)
    }

    fn to_pdf_bytes(&mut self) -> Result<Vec<u8>, EngineError> {
        let mut fonts = FontRegistry::load_system_defaults();
        export_workbook_pdf_with_options(self, &mut fonts, &PdfExportOptions::default())
    }

    fn render_sheet_scene(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        cfg: HeadlessRenderConfig,
    ) -> Result<RenderedSheetScene, EngineError> {
        render_sheet_scene(self, sheet, rect, cfg)
    }

    fn build_pixel_canvas_scene(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        cfg: PixelCanvasConfig,
    ) -> Result<PixelCanvasScene, EngineError> {
        build_pixel_canvas_scene(self, sheet, rect, cfg)
    }

    fn render_viewport_to_rgba(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        cfg: PixelCanvasConfig,
    ) -> Result<RgbaFrameBuffer, EngineError> {
        render_viewport_to_rgba(self, sheet, rect, cfg)
    }

    fn preserved_ooxml_charts(&self) -> Vec<ParsedOoxmlChart> {
        extract_ooxml_charts_from_parts(self.preserved_parts())
    }

    fn compute_horizontal_text_overflow_span(
        &self,
        sheet: impl IntoSheetSelector,
        addr: CellAddr,
        max_col_bound: u16,
    ) -> Result<(u16, u16), EngineError> {
        compute_horizontal_text_overflow_span(self, sheet, addr, max_col_bound)
    }

    fn render_print_pages_to_svg_bundle(
        &mut self,
        sheet: impl IntoSheetSelector,
        config: HeadlessRenderConfig,
    ) -> Result<Vec<(usize, String)>, EngineError> {
        render_print_pages_to_svg_bundle(self, sheet, config)
    }
}
