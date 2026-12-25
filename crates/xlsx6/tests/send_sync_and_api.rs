#![forbid(unsafe_code)]

use std::error::Error;

use xlsx6::{
    CalcError, CellAddr, CellRect, CellValue, CryptoError, DeflateError, EngineError, FontError,
    FontRegistry, GridError, HierBitTree64, JsonError, OoxmlError, PageLayoutTile,
    PdfExportOptions, RasterError, RenderPageOptions, RenderedSheetPage, RgbaFrameBuffer,
    RobinHoodLookupIndex, SparseSheet, Style, TrueTypeFont, WorkbookEngine,
};

fn assert_send_sync<T: Send + Sync>() {}
fn assert_std_error<T: Error + Send + Sync + 'static>() {}

#[test]
fn public_core_types_are_send_and_sync() {
    assert_send_sync::<CellAddr>();
    assert_send_sync::<CellRect>();
    assert_send_sync::<CellValue>();
    assert_send_sync::<Style>();
    assert_send_sync::<SparseSheet>();
    assert_send_sync::<HierBitTree64>();
    assert_send_sync::<RobinHoodLookupIndex>();
    assert_send_sync::<WorkbookEngine>();
    assert_send_sync::<FontRegistry>();
    assert_send_sync::<TrueTypeFont>();
    assert_send_sync::<RgbaFrameBuffer>();
    assert_send_sync::<PageLayoutTile>();
    assert_send_sync::<RenderedSheetPage>();
    assert_send_sync::<RenderPageOptions>();
    assert_send_sync::<PdfExportOptions>();
}

#[test]
fn all_public_error_types_implement_std_error_display_send_sync() {
    assert_std_error::<GridError>();
    assert_std_error::<CalcError>();
    assert_std_error::<DeflateError>();
    assert_std_error::<OoxmlError>();
    assert_std_error::<CryptoError>();
    assert_std_error::<EngineError>();
    assert_std_error::<JsonError>();
    assert_std_error::<FontError>();
    assert_std_error::<RasterError>();
}

#[test]
fn wrapped_errors_expose_display_and_source_chain() {
    let grid_err = CellAddr::from_a1("XFE1").unwrap_err();
    let eng_grid = EngineError::from(grid_err.clone());
    assert!(eng_grid.source().is_some());
    assert!(eng_grid.to_string().contains("XFE1"));

    let ooxml_err = OoxmlError::Deflate(DeflateError::UnexpectedEof);
    assert!(ooxml_err.source().is_some());
    let eng_ooxml = EngineError::from(ooxml_err);
    assert!(eng_ooxml.source().is_some());
    let display = eng_ooxml.to_string();
    assert!(
        display.contains("DEFLATE decompression error"),
        "expected Display formatting of inner OoxmlError, got: {display}"
    );
    assert!(
        !display.contains("Deflate("),
        "EngineError::Ooxml Display must not use Debug formatting: {display}"
    );
}

#[test]
fn non_exhaustive_options_support_fluent_builders() {
    let page = xlsx6::RenderPageOptions::new()
        .with_dpi(96.0)
        .with_print_headings(true)
        .with_max_pages_per_sheet(4);
    assert_eq!(page.dpi, 96.0);
    assert!(page.print_headings);
    assert_eq!(page.max_pages_per_sheet, 4);

    let pdf = xlsx6::PdfExportOptions::new()
        .with_page(page)
        .with_document_title("Test Report");
    assert_eq!(pdf.document_title, "Test Report");

    let diff = xlsx6::DiffOptions::new()
        .with_compare_styles(false)
        .with_max_mismatches(16);
    assert!(!diff.compare_styles);
    assert_eq!(diff.max_mismatches, 16);
}
