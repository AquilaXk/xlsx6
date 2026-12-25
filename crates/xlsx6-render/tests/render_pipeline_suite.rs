#![forbid(unsafe_code)]

//! Comprehensive integration tests for `xlsx6-render`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use xlsx6_edit::{
    CellInput, ChartAxisSpec, ChartKind, ChartSeriesSpec, ChartSpec, Formula, LegendPlacement,
    WorkbookEngine,
};
use xlsx6_grid::{
    BorderKind, CellAddr, CellRect, CellValue, ColorSpec, HAlign, PageOrientation, PageSetup,
    SheetId, Style, ThemePalette, VAlign,
};
use xlsx6_ooxml::DrawingColorSpec;
use xlsx6_render::jpeg_decode::decode_jpeg_to_rgba;
use xlsx6_render::ooxml_drawing_io::{
    AnchorCellPoint, DrawingAnchorKind, DrawingAnchorObject, DrawingObjectKind, MediaImageFormat,
    PresetGeometry,
};
use xlsx6_render::pixel_rasterizer::{PixelBorderSegment, PixelDiffSummary};
use xlsx6_render::ttf_shaping::{
    expand_accounting_fill_text, is_cjk_breakable, is_kinsoku_no_end, is_kinsoku_no_start,
    is_rtl_char, solve_shrink_to_fit_px, split_bidi_runs, wrap_text_uax14_kinsoku,
    CellTextRotation, TextDirection,
};
use xlsx6_render::vector_canvas::{
    blend_pixel_cov, blit_alpha_mask_clipped, fill_circle_aa, fill_polygon_aa, fill_rect_f64_aa,
    fill_rounded_rect_aa, fill_triangle_aa, fill_wedge_aa, stroke_circle_aa, stroke_dashed_line_aa,
    stroke_line_aa, stroke_polyline_aa,
};
use xlsx6_render::{
    adler32, argb_to_rgba_bytes, ascii_glyph_6x8, blit_scaled_rgba_image, col_width_chars_to_pt,
    decode_embedded_media, decode_png_to_rgba, draw_bitmap_text_line, draw_border_segment,
    draw_cf_icon_glyph, encode_rgba_to_png, extract_ooxml_charts_from_parts,
    extract_sheet_background_picture, glyph_advance_px, measure_bitmap_text_px, paper_size_pt,
    parse_drawing_rels_map, parse_drawing_xml, plan_sheet_pages, quantize_col_width_px,
    quantize_row_height_px, rasterize_chart_to_fb, rasterize_drawing_shape,
    rasterize_parsed_ooxml_chart_to_fb, rasterize_pixel_canvas_scene, render_scene_to_svg,
    render_sheet_page_to_fb, resolve_shared_border_winner, sfnt_checksum, snap_row_height_pt,
    subset_truetype_for_pdf, write_drawing_xml, zlib_compress_pdf, ClipRect, FontError,
    FontRegistry, HeadlessRenderConfig, PdfExportOptions, PixelBorderStyle, PixelCanvasConfig,
    PixelIconShape, RasterError, RenderPageOptions, RgbaFrameBuffer, TrueTypeFont,
    WorkbookRenderExt,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn load_book1() -> WorkbookEngine {
    let ext_dir = repo_root().join("tests/fixtures/external");
    let manifest = fs::read_to_string(ext_dir.join("MANIFEST.sha256.tsv"))
        .expect("MANIFEST.sha256.tsv must exist");
    let rel = manifest
        .lines()
        .skip(1)
        .filter_map(|l| l.split('\t').next())
        .find(|p| p.ends_with("/Book1.xlsx"))
        .expect("Book1.xlsx entry in manifest");
    let bytes = fs::read(ext_dir.join(rel)).expect("Book1.xlsx must exist");
    WorkbookEngine::from_xlsx_bytes_cached(&bytes).expect("decode Book1.xlsx")
}

fn load_phase4_dx() -> WorkbookEngine {
    let bytes =
        fs::read(repo_root().join("artifacts/phase4_dx.xlsx")).expect("phase4_dx.xlsx must exist");
    WorkbookEngine::from_xlsx_bytes_cached(&bytes).expect("decode phase4_dx.xlsx")
}

#[test]
fn jpeg_decoder_decodes_real_progressive_sof2_from_book1() {
    let wb = load_book1();
    let raw = wb
        .preserved_parts()
        .get("xl/media/image1.jpeg")
        .expect("Book1 xl/media/image1.jpeg present");
    let dec = decode_jpeg_to_rgba(raw).expect("SOF2 progressive JPEG must decode cleanly");
    assert_eq!(dec.width, 200);
    assert_eq!(dec.height, 200);
    assert_eq!(dec.rgba.len(), 200 * 200 * 4);
    assert!(dec.rgba.chunks_exact(4).all(|px| px[3] == 255));
    let min_luma = dec.rgba.chunks_exact(4).map(|px| px[0]).min().unwrap();
    let max_luma = dec.rgba.chunks_exact(4).map(|px| px[0]).max().unwrap();
    assert!(
        max_luma > min_luma + 15,
        "decoded Book1 JPEG pattern must have visible contrast ({min_luma}..{max_luma})"
    );
}

#[test]
fn jpeg_decoder_fail_closed_on_corrupt_and_oversized_headers() {
    assert!(decode_jpeg_to_rgba(&[]).is_none());
    assert!(decode_jpeg_to_rgba(&[0xFF, 0xD8]).is_none());
    let fake_huge = [
        0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x3E, 0x80, 0x3E, 0x80, 0x01, 0x01, 0x11, 0x00,
        0xFF, 0xD9,
    ];
    assert!(decode_jpeg_to_rgba(&fake_huge).is_none());
    let fake_12bit = [
        0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x0C, 0x00, 0x10, 0x00, 0x10, 0x01, 0x01, 0x11, 0x00,
        0xFF, 0xD9,
    ];
    assert!(decode_jpeg_to_rgba(&fake_12bit).is_none());
    let fake_zero = [
        0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x00, 0x00, 0x10, 0x01, 0x01, 0x11, 0x00,
        0xFF, 0xD9,
    ];
    assert!(decode_jpeg_to_rgba(&fake_zero).is_none());
}

#[test]
fn extract_sheet_background_picture_resolves_book1_tile_geometry() {
    let wb = load_book1();
    let bg = extract_sheet_background_picture(wb.preserved_parts(), 0)
        .expect("Book1 Sheet1 must resolve <picture r:id=rId4>");
    assert_eq!(bg.width, 200);
    assert_eq!(bg.height, 200);
    assert!((bg.tile_w_pt - 20.013).abs() < 0.05);
    assert!((bg.tile_h_pt - 20.013).abs() < 0.05);
    assert!(extract_sheet_background_picture(wb.preserved_parts(), 1).is_none());
}

#[test]
fn decode_embedded_media_handles_png_bmp_and_unknown() {
    let mut fb = RgbaFrameBuffer::new(8, 6, 0xFF11_2233);
    fb.blend_pixel_clipped(2, 3, 0xFFAA_BBCC, ClipRect::full(8, 6));
    let png = encode_rgba_to_png(fb.width, fb.height, &fb.pixels);
    let d_png = decode_embedded_media(&png);
    assert_eq!(d_png.format, MediaImageFormat::Png);
    assert_eq!((d_png.width, d_png.height), (8, 6));
    assert!(d_png.rgba.is_some());

    let mut bmp = vec![0u8; 54 + 16];
    bmp[0] = b'B';
    bmp[1] = b'M';
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&2i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&2i32.to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    let d_bmp = decode_embedded_media(&bmp);
    assert_eq!(d_bmp.format, MediaImageFormat::Bmp);
    assert_eq!((d_bmp.width, d_bmp.height), (2, 2));
    assert!(d_bmp.rgba.is_some());

    let d_unk = decode_embedded_media(b"random-unknown-bytes");
    assert_eq!(d_unk.format, MediaImageFormat::Unknown);
    assert!(d_unk.rgba.is_none());
}

#[test]
fn png_encode_decode_roundtrip_and_corrupt_rejection() {
    let mut fb = RgbaFrameBuffer::new(17, 13, 0xFFFE_DCBA);
    let clip = ClipRect::full(17, 13);
    for y in 0..13i32 {
        for x in 0..17i32 {
            let r = ((x * 15) & 0xFF) as u32;
            let g = ((y * 19) & 0xFF) as u32;
            fb.blend_pixel_clipped(x, y, 0xFF00_0000 | (r << 16) | (g << 8) | 0x5A, clip);
        }
    }
    let png = encode_rgba_to_png(fb.width, fb.height, &fb.pixels);
    let (w, h, rgba) = decode_png_to_rgba(&png).expect("decode PNG");
    assert_eq!((w, h), (17, 13));
    assert_eq!(rgba, fb.pixels);

    let fb2 = RgbaFrameBuffer::from_png_bytes(&png).expect("from_png_bytes");
    assert!(fb.compare_exact(&fb2).is_pixel_exact());

    let err = decode_png_to_rgba(b"not a png").unwrap_err();
    assert!(matches!(err, RasterError::InvalidPng(_)));
}

#[test]
fn book1_horizontal_print_tiling_produces_5_pages_in_png_and_pdf() {
    let mut wb = load_book1();
    let mut fonts = FontRegistry::load_system_defaults();
    let opts = RenderPageOptions::default();
    let png_pages = wb
        .render_workbook_pages(&mut fonts, &opts)
        .expect("render Book1 PNG pages");
    assert_eq!(png_pages.len(), 5, "Book1 must tile into 5 pages");

    let p2_blue_px = png_pages[1]
        .framebuffer
        .pixels
        .chunks_exact(4)
        .filter(|px| px[2] > 160 && px[0] < 130)
        .count();
    assert!(
        p2_blue_px > 500,
        "Book1 PNG page 2 must render Brand chart bars, found {p2_blue_px} blue px"
    );

    let pdf_opts = PdfExportOptions::default();
    let pdf_bytes = wb
        .export_workbook_pdf_with_options(&mut fonts, &pdf_opts)
        .expect("export Book1 PDF");
    assert!(pdf_bytes.starts_with(b"%PDF-1.7"));
    let pdf_text = String::from_utf8_lossy(&pdf_bytes);
    assert!(pdf_text.contains("/Count 5"), "PDF must have 5 pages");
    assert!(
        pdf_text.contains("/Subtype /Image"),
        "Book1 PDF must embed chart and sheet background Image XObjects"
    );
}

#[test]
fn phase4_dx_renders_3_pages_and_vector_pdf_with_font_subsets() {
    let mut wb = load_phase4_dx();
    let mut fonts = FontRegistry::load_system_defaults();
    let opts = RenderPageOptions::default();
    let pages = wb
        .render_workbook_pages(&mut fonts, &opts)
        .expect("render phase4_dx");
    assert_eq!(pages.len(), 3);
    for p in &pages {
        assert!(p.framebuffer.width > 500 && p.framebuffer.height > 500);
    }

    let pdf = wb
        .export_workbook_pdf_with_options(&mut fonts, &PdfExportOptions::default())
        .expect("export phase4_dx PDF");
    assert!(pdf.starts_with(b"%PDF-1.7"));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/Count 3"));
    assert!(text.contains("/CIDFontType2") || text.contains("/BaseFont /Helvetica"));
}

#[test]
fn print_pagination_paper_sizes_and_fit_to_one_page() {
    assert_eq!(paper_size_pt(1, PageOrientation::Portrait), (612.0, 792.0));
    assert_eq!(paper_size_pt(1, PageOrientation::Landscape), (792.0, 612.0));
    let (a4_w, a4_h) = paper_size_pt(9, PageOrientation::Portrait);
    assert!((a4_w - 595.28).abs() < 0.5 && (a4_h - 841.89).abs() < 0.5);
    assert_eq!(paper_size_pt(5, PageOrientation::Portrait), (612.0, 1008.0));

    let mut wb = WorkbookEngine::new("Wide");
    for r in 1..=60u32 {
        for c in 1..=14u16 {
            wb.set(
                SheetId(0),
                CellAddr { row: r, col: c },
                (r * c as u32) as f64,
            )
            .unwrap();
        }
    }
    let multi_tiles = plan_sheet_pages(&wb, SheetId(0), &RenderPageOptions::default()).unwrap();
    assert!(multi_tiles.len() >= 2, "60x14 sheet must paginate");

    if let Some(sh) = wb.sheet_mut_by_id(SheetId(0)) {
        sh.page_setup = Some(PageSetup {
            paper_size: 9,
            orientation: PageOrientation::Landscape,
            fit_to_width: 1,
            fit_to_height: 1,
            fit_to_page: true,
        });
    }
    let fit_tiles = plan_sheet_pages(&wb, SheetId(0), &RenderPageOptions::default()).unwrap();
    assert_eq!(fit_tiles.len(), 1);
    assert!(fit_tiles[0].scale < 1.0 && fit_tiles[0].scale > 0.1);
}

#[test]
fn geometry_quantizers_and_shared_border_precedence_matrix() {
    assert!(col_width_chars_to_pt(10.0) > 40.0);
    assert!(snap_row_height_pt(15.0) >= 15.0);
    assert!(quantize_col_width_px(10.0, 1) >= 60);
    assert!(quantize_row_height_px(15.0, 1) >= 18);

    let thin = Some((PixelBorderStyle::Thin, 0xFF11_1111));
    let dotted = Some((PixelBorderStyle::Dotted, 0xFF22_2222));
    let dashed = Some((PixelBorderStyle::Dashed, 0xFF33_3333));
    let medium = Some((PixelBorderStyle::Medium, 0xFF44_4444));
    let thick = Some((PixelBorderStyle::Thick, 0xFF55_5555));
    let dbl = Some((PixelBorderStyle::Double, 0xFF66_6666));

    assert_eq!(resolve_shared_border_winner(thin, dotted), dotted);
    assert_eq!(resolve_shared_border_winner(dotted, dashed), dashed);
    assert_eq!(resolve_shared_border_winner(dashed, medium), medium);
    assert_eq!(resolve_shared_border_winner(medium, thick), thick);
    assert_eq!(resolve_shared_border_winner(thick, dbl), dbl);
    assert_eq!(resolve_shared_border_winner(None, None), None);
}

#[test]
fn vector_canvas_aa_primitives_respect_clip_rect() {
    let mut fb = RgbaFrameBuffer::new(80, 80, 0xFFFF_FFFF);
    let clip = ClipRect {
        x: 10,
        y: 10,
        width: 60,
        height: 60,
    };
    fill_rect_f64_aa(&mut fb, 5.0, 5.0, 30.0, 30.0, 0xFF22_4466, clip);
    assert_eq!(fb.get_rgba(5, 5), [255, 255, 255, 255]);
    assert_eq!(fb.get_rgba(15, 15), [0x22, 0x44, 0x66, 0xFF]);

    fill_rounded_rect_aa(&mut fb, 12.0, 12.0, 24.0, 18.0, 4.0, 0xFFCC_3300, clip);
    fill_circle_aa(&mut fb, 45.0, 45.0, 12.0, 0xFF00_AA44, clip);
    stroke_circle_aa(&mut fb, 45.0, 45.0, 14.0, 1.5, 0xFF00_0000, clip);
    fill_triangle_aa(
        &mut fb,
        (20.0, 55.0),
        (35.0, 55.0),
        (28.0, 68.0),
        0xFF11_88EE,
        clip,
    );
    fill_polygon_aa(
        &mut fb,
        &[(50.0, 15.0), (65.0, 20.0), (60.0, 35.0), (48.0, 30.0)],
        0xFF88_22AA,
        clip,
    );
    fill_wedge_aa(
        &mut fb,
        45.0,
        45.0,
        5.0,
        10.0,
        0.0,
        std::f64::consts::FRAC_PI_2,
        0xFFEE_AA00,
        clip,
    );
    stroke_line_aa(&mut fb, 10.0, 60.0, 68.0, 60.0, 1.5, 0xFF00_0000, clip);
    stroke_dashed_line_aa(
        &mut fb,
        10.0,
        64.0,
        68.0,
        64.0,
        1.2,
        4.0,
        3.0,
        0xFF33_3333,
        clip,
    );
    stroke_polyline_aa(
        &mut fb,
        &[(15.0, 50.0), (25.0, 40.0), (35.0, 50.0)],
        1.2,
        0xFF44_4444,
        clip,
    );
    blend_pixel_cov(&mut fb, 12, 12, 0xFF00_0000, 128, clip);
    let mask = [255u8; 9];
    blit_alpha_mask_clipped(&mut fb, 12, 12, 3, 3, &mask, 0xFF00_00FF, clip);

    let non_white = fb
        .pixels
        .chunks_exact(4)
        .filter(|px| px[0] != 255 || px[1] != 255 || px[2] != 255)
        .count();
    assert!(non_white > 400);
}

#[test]
fn pixel_rasterizer_bitmap_text_borders_icons_and_compare_exact() {
    assert_eq!(argb_to_rgba_bytes(0x8012_3456), [0x12, 0x34, 0x56, 0x80]);
    assert!(ascii_glyph_6x8('A').iter().any(|&r| r != 0));
    assert!(glyph_advance_px(1, false) > 0);
    assert!(measure_bitmap_text_px("Hello", 1, true) > 20);

    let mut fb1 = RgbaFrameBuffer::new(140, 60, 0xFFFF_FFFF);
    let clip = ClipRect::full(140, 60);
    draw_bitmap_text_line(
        &mut fb1,
        "Test 123",
        4,
        8,
        0xFF00_0000,
        1,
        true,
        true,
        true,
        true,
        clip,
    );
    for (idx, style) in [
        PixelBorderStyle::Thin,
        PixelBorderStyle::Medium,
        PixelBorderStyle::Thick,
        PixelBorderStyle::Double,
        PixelBorderStyle::Dashed,
        PixelBorderStyle::Dotted,
    ]
    .iter()
    .enumerate()
    {
        let seg = PixelBorderSegment {
            x1: 4,
            y1: 22 + (idx as i32) * 3,
            x2: 120,
            y2: 22 + (idx as i32) * 3,
            is_horizontal: true,
            style: *style,
            color_argb: 0xFF33_3333,
        };
        draw_border_segment(&mut fb1, &seg, 1, clip);
    }
    for (idx, shape) in [
        PixelIconShape::ArrowUp,
        PixelIconShape::ArrowRight,
        PixelIconShape::ArrowDown,
        PixelIconShape::Circle,
        PixelIconShape::Flag,
        PixelIconShape::TriangleUp,
        PixelIconShape::TriangleDown,
        PixelIconShape::Dash,
        PixelIconShape::Star,
        PixelIconShape::BoxFill(3),
    ]
    .iter()
    .enumerate()
    {
        assert!(!shape.as_code().is_empty());
        draw_cf_icon_glyph(
            &mut fb1,
            *shape,
            4 + (idx as i32) * 12,
            44,
            1,
            0xFF16_A34A,
            clip,
        );
    }

    let fb2 = fb1.clone();
    let diff: PixelDiffSummary = fb1.compare_exact(&fb2);
    assert!(diff.is_pixel_exact());
    assert_eq!(diff.mismatched_pixels, 0);
}

#[test]
fn ttf_shaping_bidi_cjk_kinsoku_wrap_shrink_rotation_and_accounting_fill() {
    assert!(is_cjk_breakable('한'));
    assert!(is_cjk_breakable('漢'));
    assert!(!is_cjk_breakable('A'));
    assert!(is_kinsoku_no_start('。'));
    assert!(is_kinsoku_no_end('「'));
    assert!(is_rtl_char('ש'));
    assert!(!is_rtl_char('A'));

    let runs = split_bidi_runs("Hello שלום 123");
    assert!(runs.iter().any(|r| r.direction == TextDirection::Ltr));
    assert!(runs.iter().any(|r| r.direction == TextDirection::Rtl));

    let fonts = FontRegistry::load_system_defaults();
    let wrapped = wrap_text_uax14_kinsoku(
        &fonts,
        "Hello world 안녕하세요 테스트",
        "Liberation Sans",
        12.0,
        false,
        false,
        64.0,
    );
    assert!(wrapped.len() >= 2);

    let shrunk = solve_shrink_to_fit_px(
        &fonts,
        "Very long financial label 2026",
        "Liberation Sans",
        14.0,
        6.0,
        false,
        false,
        40.0,
    );
    assert!((6.0..14.0).contains(&shrunk));

    let filled = expand_accounting_fill_text(
        &fonts,
        "$",
        ' ',
        "120.00",
        "Liberation Sans",
        11.0,
        false,
        false,
        90.0,
    );
    assert!(filled.starts_with('$') && filled.ends_with("120.00") && filled.len() > 7);

    let rot = CellTextRotation::from_ooxml_code(90);
    let (rw, rh) = rot.rotated_bbox(40.0, 12.0);
    assert!((rw - 12.0).abs() < 0.5 && (rh - 40.0).abs() < 0.5);
}

#[test]
fn pdf_subset_utilities_adler32_sfnt_checksum_and_font_error_paths() {
    assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    assert_eq!(
        sfnt_checksum(&[0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03]),
        0x0001_0005
    );
    let z = zlib_compress_pdf(b"BT /F1 12 Tf (Hello PDF) Tj ET");
    assert!(z.len() > 6 && z[0] == 0x78);

    let err = TrueTypeFont::from_bytes(b"bad-font-bytes".to_vec(), 0).unwrap_err();
    assert!(matches!(err, FontError::InvalidSfnt(_)));

    let fonts = FontRegistry::load_system_defaults();
    if let Some(ttf) = fonts.get(0) {
        let chars: BTreeSet<char> = "Revenue 2026 $1,234.56".chars().collect();
        let sub = subset_truetype_for_pdf(ttf, &chars, 7).expect("subset valid TTF");
        assert!(sub.sfnt_bytes.len() > 100);
        let cmap = String::from_utf8(sub.to_unicode_cmap()).expect("UTF-8 CMap");
        assert!(cmap.contains("beginbfchar") && cmap.contains("endcmap"));
        assert!(sub.pdf_widths_array().starts_with('['));
    }
}

#[test]
fn headless_svg_pixel_scene_and_show_formulas_render_end_to_end() {
    let mut wb = WorkbookEngine::new("Dashboard");
    let hdr = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#FFFFFF")
        .fill("#1E3A8A")
        .align_h(HAlign::Center)
        .align_v(VAlign::Center)
        .border_all(BorderKind::Medium, "#0F172A");
    let cell_st = Style::new()
        .font("Liberation Sans", 10.0)
        .num_fmt("$#,##0")
        .border_all(BorderKind::Thin, "#CBD5E1");
    let ul = Style::new()
        .font("Liberation Sans", 10.0)
        .underline()
        .italic();

    wb.set_styled(SheetId(0), "A1", "Metric", &hdr).unwrap();
    wb.set_styled(SheetId(0), "B1", "Value", &hdr).unwrap();
    wb.set_styled(SheetId(0), "A2", "Revenue", &cell_st)
        .unwrap();
    wb.set_styled(SheetId(0), "B2", 125_000.0, &cell_st)
        .unwrap();
    wb.set_styled(SheetId(0), "A3", "Growth", &ul).unwrap();
    wb.set_styled(SheetId(0), "B3", Formula("=B2*1.2"), &cell_st)
        .unwrap();
    wb.set_styled(
        SheetId(0),
        "A4",
        "Overflow long label text across empty B4",
        &cell_st,
    )
    .unwrap();
    wb.merge_and_style_rect(
        SheetId(0),
        CellRect::from_a1_range("A5:B5").unwrap(),
        CellInput::Value(CellValue::Text("Merged Footer".to_owned())),
        &hdr,
    )
    .unwrap();

    let rect = CellRect::from_a1_range("A1:E6").unwrap();
    let scene = wb
        .render_sheet_scene(SheetId(0), rect, HeadlessRenderConfig::default())
        .expect("render scene");
    let svg = render_scene_to_svg(&scene);
    assert!(svg.starts_with("<svg") && svg.contains("Revenue") && svg.contains("Merged Footer"));

    let svgs = wb
        .render_print_pages_to_svg_bundle(SheetId(0), HeadlessRenderConfig::default())
        .expect("svg bundle");
    assert!(!svgs.is_empty());

    let px_scene = wb
        .build_pixel_canvas_scene(SheetId(0), rect, PixelCanvasConfig::default())
        .expect("pixel scene");
    let fb_px = rasterize_pixel_canvas_scene(&px_scene);
    assert!(fb_px.width > 100 && fb_px.height > 60);

    let mut fonts = FontRegistry::load_system_defaults();
    let show_f_opts = RenderPageOptions {
        show_formulas: true,
        print_headings: true,
        print_gridlines: Some(true),
        ..RenderPageOptions::default()
    };
    let tiles = plan_sheet_pages(&wb, SheetId(0), &show_f_opts).unwrap();
    let fb_page = render_sheet_page_to_fb(&mut wb, &tiles[0], &mut fonts, &show_f_opts).unwrap();
    assert!(fb_page.width > 400 && fb_page.height > 400);
}

#[test]
fn programmatic_chart_rasterization_and_sheet_pdf_embedding() {
    let mut wb = WorkbookEngine::new("Charts");
    wb.set(SheetId(0), "A1", "Quarter").unwrap();
    wb.set(SheetId(0), "B1", "Revenue").unwrap();
    wb.set(SheetId(0), "A2", "Q1").unwrap();
    wb.set(SheetId(0), "B2", 120.0).unwrap();
    wb.set(SheetId(0), "A3", "Q2").unwrap();
    wb.set(SheetId(0), "B3", 185.0).unwrap();

    let chart = ChartSpec {
        id: "c1".to_owned(),
        anchor_sheet: SheetId(0),
        title: Some("FY Revenue".to_owned()),
        kind: ChartKind::ColumnClustered,
        anchor_rect: CellRect::from_a1_range("D1:H10").unwrap(),
        width_px: 320.0,
        height_px: 200.0,
        legend: LegendPlacement::Bottom,
        x_axis: ChartAxisSpec::default(),
        y_axis: ChartAxisSpec::default(),
        series: vec![ChartSeriesSpec {
            name: "Actual".to_owned(),
            categories_range: Some((SheetId(0), CellRect::from_a1_range("A2:A3").unwrap())),
            values_range: (SheetId(0), CellRect::from_a1_range("B2:B3").unwrap()),
            x_values_range: None,
            color: ColorSpec::from_hex("#2563EB"),
            show_data_labels: true,
            trendline: None,
        }],
    };
    let _ = wb.upsert_chart(chart.clone());

    let mut fonts = FontRegistry::load_system_defaults();
    let mut chart_fb = RgbaFrameBuffer::new(320, 200, 0xFFFF_FFFF);
    rasterize_chart_to_fb(
        &wb,
        &chart,
        &mut chart_fb,
        &mut fonts,
        0.0,
        0.0,
        320.0,
        200.0,
        1.0,
        ClipRect::full(320, 200),
    );
    assert!(chart_fb
        .pixels
        .chunks_exact(4)
        .any(|px| px[2] > 180 && px[0] < 80));

    let pdf_bytes = wb
        .export_sheet_pdf_with_options(SheetId(0), &mut fonts, &PdfExportOptions::default())
        .expect("sheet PDF with chart");
    assert!(pdf_bytes.starts_with(b"%PDF-1.7"));
    assert!(String::from_utf8_lossy(&pdf_bytes).contains("/Subtype /Image"));
}

#[test]
fn ooxml_chart_extraction_and_rasterization_from_book1() {
    let wb = load_book1();
    let charts = extract_ooxml_charts_from_parts(wb.preserved_parts());
    assert_eq!(charts.len(), 2, "Book1 must expose 2 OOXML charts");
    let mut fonts = FontRegistry::load_system_defaults();
    for ch in &charts {
        let mut fb = RgbaFrameBuffer::new(300, 200, 0xFFFF_FFFF);
        rasterize_parsed_ooxml_chart_to_fb(
            ch,
            &mut fb,
            &mut fonts,
            0.0,
            0.0,
            300.0,
            200.0,
            1.0,
            ClipRect::full(300, 200),
        );
        let non_white = fb
            .pixels
            .chunks_exact(4)
            .filter(|px| px[0] < 245 || px[1] < 245 || px[2] < 245)
            .count();
        assert!(
            non_white > 1000,
            "chart '{:?}' must paint visible pixels",
            ch.title
        );
    }
}

#[test]
fn ooxml_drawing_xml_roundtrip_shape_rasterization_and_image_blit() {
    let obj = DrawingAnchorObject {
        anchor: DrawingAnchorKind::TwoCell {
            from: AnchorCellPoint {
                col: 1,
                col_off: 0,
                row: 1,
                row_off: 0,
            },
            to: AnchorCellPoint {
                col: 4,
                col_off: 0,
                row: 5,
                row_off: 0,
            },
        },
        object: DrawingObjectKind::Shape {
            name: "Banner".to_owned(),
            prst_geom: PresetGeometry::RoundRect,
            fill_color: Some(DrawingColorSpec::srgb(0x0025_63EB)),
            stroke_color: Some(DrawingColorSpec::srgb(0x001E_3A8A)),
            stroke_width_emu: 19_050,
            text: "Summary".to_owned(),
            text_color: Some(DrawingColorSpec::srgb(0x00FF_FFFF)),
        },
    };
    let xml = write_drawing_xml(std::slice::from_ref(&obj));
    let parsed = parse_drawing_xml(&xml).expect("parse roundtripped drawing XML");
    assert_eq!(parsed.len(), 1);
    assert!(matches!(
        &parsed[0].object,
        DrawingObjectKind::Shape { name, .. } if name == "Banner"
    ));

    let rels = parse_drawing_rels_map(
        r#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/pic.png"/></Relationships>"#,
    );
    assert_eq!(
        rels.get("rId1").map(String::as_str),
        Some("../media/pic.png")
    );

    let mut fonts = FontRegistry::load_system_defaults();
    let mut sfb = RgbaFrameBuffer::new(160, 80, 0xFFFF_FFFF);
    rasterize_drawing_shape(
        &obj.object,
        &ThemePalette::default(),
        &mut sfb,
        &mut fonts,
        10.0,
        10.0,
        140.0,
        60.0,
        1.0,
        ClipRect::full(160, 80),
    );
    assert!(sfb
        .pixels
        .chunks_exact(4)
        .any(|px| px[2] > 180 && px[0] < 80));

    let src = [
        0xFFu8, 0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00,
        0xFF,
    ];
    blit_scaled_rgba_image(&mut sfb, 2, 2, &src, 0, 0, 20, 20, ClipRect::full(160, 80));
    assert_eq!(sfb.get_rgba(1, 1), [0xFF, 0x00, 0x00, 0xFF]);
    let _ = ColorSpec::Auto;
}

#[test]
fn clip_rect_intersection_and_containment_invariants() {
    let a = ClipRect {
        x: 0,
        y: 0,
        width: 50,
        height: 50,
    };
    let b = ClipRect {
        x: 25,
        y: 25,
        width: 50,
        height: 50,
    };
    let inter = a.intersect(b);
    assert_eq!(
        (inter.x, inter.y, inter.width, inter.height),
        (25, 25, 25, 25)
    );
    assert!(inter.contains(30, 30));
    assert!(!inter.contains(24, 30));
    assert!(!inter.contains(50, 30));
}

#[test]
fn rgba_framebuffer_alpha_blend_and_stroke_inside() {
    let mut fb = RgbaFrameBuffer::new(32, 32, 0xFFFF_FFFF);
    let clip = ClipRect::full(32, 32);
    fb.blend_pixel_clipped(5, 5, 0x80FF_0000, clip);
    let px = fb.get_rgba(5, 5);
    assert!(px[0] > 200 && px[1] < 160 && px[2] < 160);
    fb.stroke_rect_inside_clipped(2, 2, 20, 20, 2, 0xFF00_00FF, clip);
    assert_eq!(fb.get_rgba(2, 2), [0, 0, 255, 255]);
    assert_eq!(fb.get_rgba(10, 10), [255, 255, 255, 255]);
}

#[test]
fn preset_geometry_ooxml_codes_roundtrip() {
    for geom in [
        PresetGeometry::Rect,
        PresetGeometry::RoundRect,
        PresetGeometry::Ellipse,
        PresetGeometry::Triangle,
        PresetGeometry::Diamond,
        PresetGeometry::RightArrow,
        PresetGeometry::Line,
    ] {
        let code = geom.as_ooxml();
        assert_eq!(PresetGeometry::from_ooxml(code), geom);
    }
}

#[test]
fn font_registry_alias_resolution_and_opentype_shaping_tables() {
    let fonts = FontRegistry::load_system_defaults();
    assert!(!fonts.is_empty(), "system fonts must load");
    let (id_a, _, _) = fonts.resolve_face("Arial", false, false).unwrap();
    let (id_c, _, _) = fonts.resolve_face("Calibri", false, false).unwrap();
    assert!(fonts.get(id_a).is_some() && fonts.get(id_c).is_some());
    if let Some(ttf) = fonts.get(id_a) {
        let tables = xlsx6_render::ttf_shaping::OpenTypeShapingTables::parse_from_font(ttf);
        let g = ttf.glyph_id('A');
        let sub = tables.substitute_glyphs(&[g]);
        assert!(!sub.is_empty());
    }
}

#[test]
fn pixel_border_style_codes_and_monotonic_precedence() {
    let styles = [
        PixelBorderStyle::Thin,
        PixelBorderStyle::Dotted,
        PixelBorderStyle::Dashed,
        PixelBorderStyle::Medium,
        PixelBorderStyle::Thick,
        PixelBorderStyle::Double,
    ];
    for w in styles.windows(2) {
        assert!(w[0].precedence_rank() <= w[1].precedence_rank());
        assert!(!w[1].as_code().is_empty());
    }
}

#[test]
fn chart_kinds_bar_line_pie_scatter_area_doughnut_all_rasterize() {
    let mut wb = WorkbookEngine::new("AllCharts");
    wb.set(SheetId(0), "A1", "X").unwrap();
    wb.set(SheetId(0), "B1", "Y").unwrap();
    for i in 1..=4u32 {
        wb.set(
            SheetId(0),
            CellAddr { row: i + 1, col: 1 },
            (i as f64) * 10.0,
        )
        .unwrap();
        wb.set(
            SheetId(0),
            CellAddr { row: i + 1, col: 2 },
            (i as f64) * 25.0,
        )
        .unwrap();
    }
    let mut fonts = FontRegistry::load_system_defaults();
    for kind in [
        ChartKind::BarClustered,
        ChartKind::Line,
        ChartKind::Pie,
        ChartKind::Scatter,
        ChartKind::Area,
        ChartKind::Doughnut,
    ] {
        let chart = ChartSpec {
            id: format!("{kind:?}"),
            anchor_sheet: SheetId(0),
            title: Some(format!("{kind:?}")),
            kind,
            anchor_rect: CellRect::from_a1_range("D1:H10").unwrap(),
            width_px: 260.0,
            height_px: 160.0,
            legend: LegendPlacement::Right,
            x_axis: ChartAxisSpec::default(),
            y_axis: ChartAxisSpec::default(),
            series: vec![ChartSeriesSpec {
                name: "S1".into(),
                categories_range: Some((SheetId(0), CellRect::from_a1_range("A2:A5").unwrap())),
                values_range: (SheetId(0), CellRect::from_a1_range("B2:B5").unwrap()),
                x_values_range: Some((SheetId(0), CellRect::from_a1_range("A2:A5").unwrap())),
                color: ColorSpec::from_hex("#DC2626"),
                show_data_labels: false,
                trendline: None,
            }],
        };
        let mut fb = RgbaFrameBuffer::new(260, 160, 0xFFFF_FFFF);
        rasterize_chart_to_fb(
            &wb,
            &chart,
            &mut fb,
            &mut fonts,
            0.0,
            0.0,
            260.0,
            160.0,
            1.0,
            ClipRect::full(260, 160),
        );
        let painted = fb
            .pixels
            .chunks_exact(4)
            .filter(|p| p[0] < 245 || p[1] < 245 || p[2] < 245)
            .count();
        assert!(
            painted > 200,
            "chart kind {kind:?} must render visible pixels"
        );
    }
}

#[test]
fn multi_sheet_workbook_png_and_pdf_page_counts_match() {
    let mut wb = WorkbookEngine::new("First");
    wb.set(SheetId(0), "A1", "Sheet One").unwrap();
    let s2 = wb.add_sheet("Second");
    wb.set(s2, "A1", "Sheet Two").unwrap();
    let mut fonts = FontRegistry::load_system_defaults();
    let pages = wb
        .render_workbook_pages(&mut fonts, &RenderPageOptions::default())
        .unwrap();
    assert_eq!(pages.len(), 2);
    let pdf = wb
        .export_workbook_pdf_with_options(&mut fonts, &PdfExportOptions::default())
        .unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("/Count 2"));
}

#[test]
fn gridlines_toggle_changes_rendered_framebuffer_pixels() {
    let mut wb = WorkbookEngine::new("Grid");
    wb.set(SheetId(0), "A1", "Cell").unwrap();
    let mut fonts = FontRegistry::load_system_defaults();
    let opt_on = RenderPageOptions {
        print_gridlines: Some(true),
        ..RenderPageOptions::default()
    };
    let opt_off = RenderPageOptions {
        print_gridlines: Some(false),
        ..RenderPageOptions::default()
    };
    let p_on = wb.render_workbook_pages(&mut fonts, &opt_on).unwrap();
    let p_off = wb.render_workbook_pages(&mut fonts, &opt_off).unwrap();
    let diff = p_on[0].framebuffer.compare_exact(&p_off[0].framebuffer);
    assert!(diff.mismatched_pixels > 100);
}

#[test]
fn hyperlink_cell_renders_blue_underlined_in_png_and_pdf() {
    let mut wb = WorkbookEngine::new("Links");
    wb.set(SheetId(0), "A1", "Visit Repo").unwrap();
    if let Some(sh) = wb.sheet_mut_by_id(SheetId(0)) {
        sh.hyperlinks.push(xlsx6_grid::HyperlinkSpec {
            range: CellRect::from_a1_range("A1").unwrap(),
            target: xlsx6_grid::HyperlinkTarget::ExternalUrl("https://example.org".into()),
            location_fragment: None,
            display: Some("Visit Repo".into()),
            tooltip: None,
            uid: None,
        });
    }
    let mut fonts = FontRegistry::load_system_defaults();
    let pages = wb
        .render_workbook_pages(&mut fonts, &RenderPageOptions::default())
        .unwrap();
    let blue_px = pages[0]
        .framebuffer
        .pixels
        .chunks_exact(4)
        .filter(|px| px[2] > 140 && px[0] < 90)
        .count();
    assert!(
        blue_px > 20,
        "hyperlink text/underline must render blue pixels"
    );
    let pdf = wb
        .export_workbook_pdf_with_options(&mut fonts, &PdfExportOptions::default())
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7"));
}

#[test]
fn landscape_pdf_export_sets_wider_mediabox() {
    let mut wb = WorkbookEngine::new("Land");
    wb.set(SheetId(0), "A1", "Landscape Page").unwrap();
    if let Some(sh) = wb.sheet_mut_by_id(SheetId(0)) {
        sh.page_setup = Some(PageSetup::landscape_fit_one_page());
    }
    let mut fonts = FontRegistry::load_system_defaults();
    let pdf = wb
        .export_workbook_pdf_with_options(&mut fonts, &PdfExportOptions::default())
        .unwrap();
    let s = String::from_utf8_lossy(&pdf);
    assert!(s.contains("/MediaBox [0 0 792") || s.contains("/MediaBox [0 0 792.00 612.00]"));
}
