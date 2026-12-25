#![forbid(unsafe_code)]

//! Comprehensive integration tests for `xlsx6_render::ttf_engine::registry::FontRegistry`
//! (env-var font directory discovery, bundled OFL Carlito discovery, Windows `WINDIR\Fonts`
//! discovery, Aptos/Aptos Narrow/Calibri aliases, fallback & shaping/wrapping) and
//! fluent builder options across `HeadlessRenderConfig`, `PixelCanvasConfig`,
//! `RenderPageOptions`, and `PdfExportOptions`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use xlsx6_edit::{Formula, WorkbookEngine};
use xlsx6_grid::{CellAddr, CellRect, SheetId, Style};
use xlsx6_render::{
    build_pixel_canvas_scene, export_sheet_pdf_with_options, plan_sheet_pages,
    rasterize_pixel_canvas_scene, render_scene_to_svg, render_sheet_page_to_fb, render_sheet_scene,
    FontRegistry, HeadlessRenderConfig, PdfExportOptions, PixelCanvasConfig, RenderPageOptions,
    TrueTypeFont,
};

/// Serializes tests that mutate process environment variables (`XLSX6_FONT_DIR`, `WINDIR`).
static ENV_MUTEX: Mutex<()> = Mutex::new(());

struct EnvRestoreGuard {
    saved: Vec<(&'static str, Option<String>)>,
}

impl EnvRestoreGuard {
    fn capture(keys: &[&'static str]) -> Self {
        let saved = keys.iter().map(|&k| (k, std::env::var(k).ok())).collect();
        Self { saved }
    }
}

impl Drop for EnvRestoreGuard {
    fn drop(&mut self) {
        for (k, val) in &self.saved {
            match val {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
}

fn make_unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "xlsx6_font_reg_{tag}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn registry_register_font_bytes_indexes_carlito_calibri_aptos_and_aptos_narrow_aliases() {
    let fonts_dir = repo_root().join("assets/fonts");
    let mut reg = FontRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.font_count(), 0);
    assert!(reg.resolve_face("Aptos", false, false).is_none());
    assert!(reg
        .rasterize_cached(0, 1, 14.0, 0.0, false, false)
        .is_none());

    // Fallback width estimate on empty registry
    let empty_w = reg.measure_text_px("Hello", "Aptos", 12.0, false, false);
    assert!((empty_w - 5.0 * 12.0 * 0.56).abs() < 1e-4);

    let files = [
        ("Carlito-Regular.ttf", false, false),
        ("Carlito-Bold.ttf", true, false),
        ("Carlito-Italic.ttf", false, true),
        ("Carlito-BoldItalic.ttf", true, true),
    ];

    for (fname, bold, italic) in files {
        let bytes = fs::read(fonts_dir.join(fname)).expect("bundled Carlito font must exist");
        let id = reg
            .register_font_bytes(bytes, 0)
            .expect("bundled Carlito must parse cleanly");
        let face = reg.get(id).expect("registered font retrievable");
        assert_eq!(face.is_bold, bold);
        assert_eq!(face.is_italic, italic);
    }

    assert_eq!(reg.font_count(), 4);
    assert!(!reg.is_empty());

    // Every style variant must map Carlito, Calibri, Aptos, and Aptos Narrow to identical native IDs
    for &bold in &[false, true] {
        for &italic in &[false, true] {
            let (id_carlito, sb_c, si_c) = reg
                .resolve_face("Carlito", bold, italic)
                .expect("Carlito resolves");
            assert!(!sb_c && !si_c, "expected native Carlito face");

            for alias in ["Calibri", "Aptos", "Aptos Narrow", "  APTOS NARROW  "] {
                let (id_alias, sb, si) = reg
                    .resolve_face(alias, bold, italic)
                    .expect("alias resolves");
                assert_eq!(id_alias, id_carlito, "alias '{alias}' must map to Carlito");
                assert!(!sb && !si, "alias '{alias}' must resolve natively");
            }
        }
    }

    // Unknown family falls back cleanly to Carlito default face
    let (fb_id, fb_sb, fb_si) = reg
        .resolve_face("NonExistentSpreadsheetFont", true, false)
        .expect("unknown family falls back");
    assert!(!fb_sb && !fb_si);
    assert!(reg.get(fb_id).is_some());

    // Text measurement, wrapping (paragraphs, spaces, and long unbroken token), and glyph caching
    let measured = reg.measure_text_px(
        "Aptos Narrow Metrics 2026",
        "Aptos Narrow",
        14.0,
        false,
        false,
    );
    assert!(measured > 80.0 && measured < 280.0);

    let wrapped = reg.wrap_text_lines(
        "Alpha Beta Gamma\n\nSupercalifragilisticexpialidocious",
        "Aptos",
        14.0,
        false,
        false,
        75.0,
    );
    assert!(
        wrapped.len() >= 4,
        "expected multi-line wrap, got: {wrapped:?}"
    );
    assert!(wrapped.iter().any(|line| line.is_empty()));

    let (fid, gid, sb, si) = reg
        .resolve_glyph_for_char("Aptos Narrow", false, false, 'M')
        .expect("glyph 'M'");
    assert_ne!(gid, 0);
    let bmp_w = {
        let bmp = reg
            .rasterize_cached(fid, gid, 20.0, 0.25, sb, si)
            .expect("rasterize M");
        assert!(bmp.width > 0 && bmp.height > 0);
        bmp.width
    };
    let bmp_cached = reg
        .rasterize_cached(fid, gid, 20.0, 0.25, sb, si)
        .expect("cached M");
    assert_eq!(bmp_cached.width, bmp_w);
}

#[test]
fn registry_synthetic_bold_italic_when_only_regular_face_registered() {
    let bytes = fs::read(repo_root().join("assets/fonts/Carlito-Regular.ttf"))
        .expect("bundled Carlito-Regular.ttf");
    let mut reg = FontRegistry::new();
    let regular_id = reg
        .register_font_bytes(bytes, 0)
        .expect("register Carlito-Regular");

    let (id_b, sb, si) = reg
        .resolve_face("Aptos Narrow", true, false)
        .expect("synthetic bold");
    assert_eq!(id_b, regular_id);
    assert!(sb && !si);

    let (id_bi, sb2, si2) = reg
        .resolve_face("Aptos", true, true)
        .expect("synthetic bold italic");
    assert_eq!(id_bi, regular_id);
    assert!(sb2 && si2);
}

#[test]
fn registry_load_system_defaults_discovers_bundled_env_override_and_windir_fonts() {
    let _lock = ENV_MUTEX.lock().expect("env mutex");
    let _guard = EnvRestoreGuard::capture(&["XLSX6_FONT_DIR", "WINDIR"]);

    let bundled_dir = repo_root().join("assets/fonts");

    // 1. Unset both env vars -> exercises bundled OFL Carlito discovery & fallback WINDIR path
    std::env::remove_var("XLSX6_FONT_DIR");
    std::env::remove_var("WINDIR");
    let reg_bundled = FontRegistry::load_system_defaults();
    assert!(!reg_bundled.is_empty());
    let (aptos_id, sb, si) = reg_bundled
        .resolve_face("Aptos Narrow", false, false)
        .expect("bundled Carlito should satisfy Aptos Narrow");
    assert!(!sb && !si);
    assert!(reg_bundled.get(aptos_id).is_some());

    // 2. Whitespace-only XLSX6_FONT_DIR is ignored cleanly and falls through to bundled Carlito
    std::env::set_var("XLSX6_FONT_DIR", "   ");
    let reg_ws = FontRegistry::load_system_defaults();
    assert!(reg_ws.resolve_face("Aptos", true, false).is_some());

    // 3. Explicit XLSX6_FONT_DIR containing Carlito-Regular + Carlito-Bold + corrupt DejaVuSans
    let tmp_extra = make_unique_temp_dir("extra");
    fs::copy(
        bundled_dir.join("Carlito-Regular.ttf"),
        tmp_extra.join("Carlito-Regular.ttf"),
    )
    .expect("copy Carlito-Regular");
    fs::copy(
        bundled_dir.join("Carlito-Bold.ttf"),
        tmp_extra.join("Carlito-Bold.ttf"),
    )
    .expect("copy Carlito-Bold");
    fs::write(tmp_extra.join("DejaVuSans.ttf"), b"not-a-valid-ttf").expect("write bogus ttf");

    std::env::set_var("XLSX6_FONT_DIR", &tmp_extra);
    let reg_env = FontRegistry::load_system_defaults();
    let (_, env_sb, env_si) = reg_env
        .resolve_face("Aptos Narrow", true, false)
        .expect("env override Carlito-Bold");
    assert!(!env_sb && !env_si);

    // 4. Simulated Windows `%WINDIR%\Fonts` directory discovery
    let tmp_win = make_unique_temp_dir("windir");
    let win_fonts = tmp_win.join("Fonts");
    fs::create_dir_all(&win_fonts).expect("create Fonts subdir");
    fs::copy(
        bundled_dir.join("Carlito-Regular.ttf"),
        win_fonts.join("calibri.ttf"),
    )
    .expect("copy calibri.ttf");
    fs::copy(
        bundled_dir.join("Carlito-Bold.ttf"),
        win_fonts.join("calibrib.ttf"),
    )
    .expect("copy calibrib.ttf");

    std::env::remove_var("XLSX6_FONT_DIR");
    std::env::set_var("WINDIR", &tmp_win);
    let reg_win = FontRegistry::load_system_defaults();
    assert!(
        reg_win.font_count() >= 6,
        "expected bundled Carlito (4) + WINDIR/Fonts calibri.ttf + calibrib.ttf (2) to be loaded (got {})",
        reg_win.font_count()
    );
    let (_, cal_sb, cal_si) = reg_win
        .resolve_face("Calibri", true, false)
        .expect("resolve bold Calibri from WINDIR/Fonts");
    assert!(!cal_sb && !cal_si);

    // Clean up temporary directories
    let _ = fs::remove_dir_all(&tmp_extra);
    let _ = fs::remove_dir_all(&tmp_win);
}

#[test]
fn render_options_fluent_builders_drive_headless_pixel_pagination_and_pdf_pipelines() {
    let mut wb = WorkbookEngine::new("Metrics");
    let s = SheetId(0);
    let hdr = Style::new().bold().fill("#1F4E78").color("#FFFFFF");
    wb.set_styled(s, "A1", "Quarter", &hdr).expect("A1");
    wb.set_styled(s, "B1", "Amount", &hdr).expect("B1");
    wb.set(s, "A2", "Q1").expect("A2");
    wb.set(s, "B2", 1250.0).expect("B2");
    wb.set(s, "A3", "Total").expect("A3");
    wb.set(s, "B3", Formula("=B2*2")).expect("B3");
    wb.recalculate_all();

    let rect = CellRect::from_a1_range("A1:B3").expect("A1:B3");

    // 1. HeadlessRenderConfig fluent builders -> SVG scene
    let headless_cfg = HeadlessRenderConfig::new()
        .with_dpi_scale(1.25)
        .with_show_headers(true)
        .with_show_gridlines_override(Some(true))
        .with_show_formulas(true)
        .with_show_notes_indicators(true)
        .with_header_dimensions(42.0, 22.0)
        .with_default_table_style("TableStyleMedium2");
    let scene = render_sheet_scene(&mut wb, s, rect, headless_cfg).expect("headless scene");
    let svg = render_scene_to_svg(&scene);
    assert!(svg.contains("<svg"));
    assert!(
        svg.contains("=B2*2"),
        "show_formulas=true must emit formula text in SVG"
    );

    // 2. PixelCanvasConfig fluent builders -> RGBA framebuffer
    let pixel_cfg = PixelCanvasConfig::new()
        .with_dpi_scale(1)
        .with_show_headers(true)
        .with_show_gridlines_override(Some(true))
        .with_show_formulas(true)
        .with_show_notes_indicators(true)
        .with_active_selection(Some((
            CellAddr::from_a1("B3").expect("B3"),
            CellRect::from_a1_range("A1:B3").expect("sel"),
        )))
        .with_scroll_offset(0, 0)
        .with_header_dimensions(40, 22)
        .with_default_table_style("TableStyleLight1");
    let pixel_scene = build_pixel_canvas_scene(&mut wb, s, rect, pixel_cfg).expect("pixel scene");
    let fb = rasterize_pixel_canvas_scene(&pixel_scene);
    assert!(fb.width > 50 && fb.height > 30);

    // 3. RenderPageOptions fluent builders -> print pagination & raster page
    let page_opts = RenderPageOptions::new()
        .with_dpi(96.0)
        .with_print_gridlines(Some(true))
        .with_print_headings(true)
        .with_calc_default_header_footer(true)
        .with_show_formulas(false)
        .with_max_pages_per_sheet(2)
        .with_rect_override(Some(rect));
    let tiles = plan_sheet_pages(&wb, s, &page_opts).expect("plan pages");
    assert_eq!(tiles.len(), 1);

    let mut fonts = FontRegistry::new();
    let regular_font =
        TrueTypeFont::from_file(&repo_root().join("assets/fonts/Carlito-Regular.ttf"), 0)
            .expect("load Carlito-Regular");
    fonts.register_font(regular_font);

    let rendered =
        render_sheet_page_to_fb(&mut wb, &tiles[0], &mut fonts, &page_opts).expect("render page");
    assert!(rendered.width > 100 && rendered.height > 100);

    // 4. PdfExportOptions fluent builders -> uncompressed PDF 1.7 with custom title
    let pdf_opts = PdfExportOptions::new()
        .with_page(page_opts)
        .with_embed_truetype_subsets(false)
        .with_compress_streams(false)
        .with_document_title("Coverage Audit PDF");
    let pdf = export_sheet_pdf_with_options(&mut wb, s, &mut fonts, &pdf_opts).expect("export PDF");
    assert!(pdf.starts_with(b"%PDF-1.7"));
    let pdf_lossy = String::from_utf8_lossy(&pdf);
    assert!(pdf_lossy.contains("/Title (Coverage Audit PDF)"));
    assert!(pdf_lossy.contains("%%EOF"));
}
