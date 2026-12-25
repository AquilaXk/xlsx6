#![forbid(unsafe_code)]

//! Render print pages to PNG, SVG, and deterministic PDF 1.7 without external binaries.
//!
//! Run with:
//! `cargo run -p xlsx6 --example render_png_svg_pdf`

use xlsx6::{
    EngineError, FontRegistry, Formula, HeadlessRenderConfig, RenderPageOptions, Style,
    WorkbookBuilder, WorkbookRenderExt,
};

fn main() -> Result<(), EngineError> {
    let header = Style::new().bold().fill("#1F4E79").color("#FFFFFF");
    let mut wb = WorkbookBuilder::new("Report")
        .header_row("A1", &["Metric", "Value"], Some(&header))?
        .cell("A2", "Gross Revenue")?
        .cell("B2", 240_000.0)?
        .cell("A3", "Operating Margin")?
        .cell("B3", Formula("=B2*0.28"))?
        .build();
    wb.recalculate_all();

    let mut fonts = FontRegistry::load_system_defaults();
    let pages = wb.render_workbook_pages(&mut fonts, &RenderPageOptions::default())?;
    assert_eq!(pages.len(), 1);
    let png = pages[0].to_png_bytes();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

    let svgs = wb.render_print_pages_to_svg_bundle("Report", HeadlessRenderConfig::default())?;
    assert_eq!(svgs.len(), 1);
    assert!(svgs[0].1.contains("<svg"));

    let pdf_a = wb.to_pdf_bytes()?;
    let pdf_b = wb.to_pdf_bytes()?;
    assert!(pdf_a.starts_with(b"%PDF-1.7"));
    assert_eq!(pdf_a, pdf_b, "PDF output must be byte-deterministic");

    println!(
        "Rendered 1 print page: PNG={}B, SVG={}B, deterministic PDF={}B",
        png.len(),
        svgs[0].1.len(),
        pdf_a.len()
    );
    Ok(())
}
