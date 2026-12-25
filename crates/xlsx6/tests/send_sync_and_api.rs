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
