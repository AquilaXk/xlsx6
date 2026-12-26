#![forbid(unsafe_code)]

//! Multi-page PDF 1.7 vector spreadsheet exporter with pure-Rust TrueType `/FontFile2`
//! subset embedding, Type0 `/Identity-H` CIDFontType2 Unicode support, `/ToUnicode` CMaps,
//! merged cells, shared border styles (double/dashed/dotted/thick), conditional formatting
//! DataBars & IconSets, and print headers/footers.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use xlsx6_grid::{CellAddr, CellRect, HAlign, IconSetKind, SheetId, VAlign};

use crate::chart_renderer::{rasterize_chart_to_fb, rasterize_parsed_ooxml_chart_to_fb};
use crate::ooxml_drawing_io::{
    blit_scaled_rgba_image, rasterize_drawing_shape, SheetBackgroundPicture,
};
use crate::page_scene::{build_page_scene, PageScene, PageSceneChartKind, PageSceneDrawingKind};
use crate::pdf_subset::{subset_truetype_for_pdf, zlib_compress_pdf, SubsetTrueTypePdf};
use crate::pixel_rasterizer::{ClipRect, PixelBorderStyle, RgbaFrameBuffer};
use crate::sheet_renderer::{plan_sheet_pages, PageLayoutTile, RenderPageOptions};
use crate::ttf_engine::FontRegistry;
use xlsx6_edit::sparklines_charts::SparklineKind;
use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};

fn pdf_escape_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            c if (' '..='~').contains(&c) => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

fn argb_to_pdf_rgb(argb: u32) -> (f64, f64, f64) {
    let r = ((argb >> 16) & 0xFF) as f64 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f64 / 255.0;
    let b = (argb & 0xFF) as f64 / 255.0;
    (r, g, b)
}

#[derive(Debug, Clone)]
struct PdfImageXObject {
    pdf_name: String,
    width: u32,
    height: u32,
    rgb_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
struct PdfImageDraw {
    pdf_name: String,
    x_pt: f64,
    y_bot_pt: f64,
    w_pt: f64,
    h_pt: f64,
}

#[derive(Debug, Clone)]
struct PdfPageSpec {
    width_pt: f64,
    height_pt: f64,
    content_stream: Vec<u8>,
    image_names: Vec<String>,
}

/// Options controlling PDF 1.7 export layout and font embedding.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PdfExportOptions {
    pub page: RenderPageOptions,
    pub embed_truetype_subsets: bool,
    pub compress_streams: bool,
    pub document_title: String,
}

impl PdfExportOptions {
    /// Returns default PDF 1.7 export options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the underlying [`RenderPageOptions`] layout configuration.
    pub fn with_page(mut self, page: RenderPageOptions) -> Self {
        self.page = page;
        self
    }

    /// Controls whether TrueType `/FontFile2` subsets are embedded into the PDF.
    pub fn with_embed_truetype_subsets(mut self, enabled: bool) -> Self {
        self.embed_truetype_subsets = enabled;
        self
    }

    /// Controls Flate/zlib compression on PDF content and font streams.
    pub fn with_compress_streams(mut self, enabled: bool) -> Self {
        self.compress_streams = enabled;
        self
    }

    /// Sets the PDF `/Info` document title metadata.
    pub fn with_document_title(mut self, title: impl Into<String>) -> Self {
        self.document_title = title.into();
        self
    }
}

impl Default for PdfExportOptions {
    fn default() -> Self {
        Self {
            page: RenderPageOptions::default(),
            embed_truetype_subsets: true,
            compress_streams: true,
            document_title: "xlsx6 Workbook".to_owned(),
        }
    }
}

/// Exports a worksheet rectangle (or populated extent) to a self-contained PDF 1.7 vector document
/// using embedded system TrueType font subsets when available (with Type1 Helvetica fallback).
pub fn export_sheet_vector_pdf(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    rect_opt: Option<CellRect>,
) -> Result<Vec<u8>, EngineError> {
    let mut opts = PdfExportOptions::default();
    opts.page.rect_override = rect_opt;
    opts.page.print_gridlines = None;
    let mut fonts = FontRegistry::load_system_defaults();
    export_sheet_pdf_with_options(eng, sheet, &mut fonts, &opts)
}

/// Exports a single worksheet to multi-page PDF 1.7 with explicit `FontRegistry` and `PdfExportOptions`.
pub fn export_sheet_pdf_with_options(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    fonts: &mut FontRegistry,
    opts: &PdfExportOptions,
) -> Result<Vec<u8>, EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let tiles = plan_sheet_pages(eng, sid, &opts.page)?;
    render_tiles_to_pdf(eng, &tiles, fonts, opts)
}

/// Exports all visible worksheets in the workbook to a single multi-page PDF 1.7 document.
pub fn export_workbook_pdf_with_options(
    eng: &mut WorkbookEngine,
    fonts: &mut FontRegistry,
    opts: &PdfExportOptions,
) -> Result<Vec<u8>, EngineError> {
    let mut tiles = Vec::new();
    for i in 0..eng.sheet_count() {
        let sid = SheetId(i as u16);
        if let Some(sh) = eng.sheet_ref(sid) {
            if sh.visibility != xlsx6_grid::SheetVisibility::Visible {
                continue;
            }
        }
        let stiles = plan_sheet_pages(eng, sid, &opts.page)?;
        tiles.extend(stiles);
    }
    if tiles.is_empty() {
        let mut fallback = opts.page.clone();
        fallback.rect_override = Some(CellRect::single(CellAddr { row: 1, col: 1 }));
        let stiles = plan_sheet_pages(eng, SheetId(0), &fallback)?;
        tiles.extend(stiles);
    }
    render_tiles_to_pdf(eng, &tiles, fonts, opts)
}

fn render_tiles_to_pdf(
    eng: &mut WorkbookEngine,
    tiles: &[PageLayoutTile],
    fonts: &mut FontRegistry,
    opts: &PdfExportOptions,
) -> Result<Vec<u8>, EngineError> {
    // 1. Collect all characters used per resolved `(font_id)` and rasterize embedded chart / background XObjects
    let mut used_chars_per_font: BTreeMap<usize, BTreeSet<char>> = BTreeMap::new();
    let mut prepared_pages: Vec<PreparedPdfPage> = Vec::with_capacity(tiles.len());
    let mut images: Vec<PdfImageXObject> = Vec::new();
    let mut bg_cache: HashMap<u16, Option<(String, SheetBackgroundPicture)>> = HashMap::new();

    for tile in tiles {
        let pp = prepare_pdf_page(
            eng,
            tile,
            fonts,
            &opts.page,
            &mut used_chars_per_font,
            &mut images,
            &mut bg_cache,
        )?;
        prepared_pages.push(pp);
    }

    // 2. Build TrueType `/FontFile2` subsets for each used TrueType font
    let mut subsets: BTreeMap<usize, SubsetTrueTypePdf> = BTreeMap::new();
    let mut font_id_to_pdf_name: HashMap<usize, String> = HashMap::new();
    if opts.embed_truetype_subsets && !fonts.is_empty() {
        for (slot_idx, (&fid, chars)) in used_chars_per_font.iter().enumerate() {
            if let Some(ttf) = fonts.get(fid) {
                if let Ok(sub) = subset_truetype_for_pdf(ttf, chars, slot_idx + 1) {
                    font_id_to_pdf_name.insert(fid, format!("/TT{}", slot_idx + 1));
                    subsets.insert(fid, sub);
                }
            }
        }
    }

    // 3. Emit PDF 1.7 content streams for every page
    let mut pdf_pages: Vec<PdfPageSpec> = Vec::with_capacity(prepared_pages.len());
    for pp in &prepared_pages {
        let stream = emit_pdf_page_stream(pp, fonts, &subsets, &font_id_to_pdf_name);
        pdf_pages.push(PdfPageSpec {
            width_pt: pp.scene.tile.page_width_pt,
            height_pt: pp.scene.tile.page_height_pt,
            content_stream: stream.into_bytes(),
            image_names: pp.image_names.clone(),
        });
    }

    Ok(assemble_multipage_pdf(
        &pdf_pages,
        &subsets,
        &font_id_to_pdf_name,
        &images,
        opts.compress_streams,
        &opts.document_title,
    ))
}

struct PreparedPdfPage {
    scene: PageScene,
    bg_tile: Option<(String, f64, f64)>, // (pdf_name, tile_w_pt, tile_h_pt)
    overlay_draws: Vec<PdfImageDraw>,
    image_names: Vec<String>,
}

fn col_to_letters_pdf(mut col: u16) -> String {
    let mut buf = Vec::new();
    while col > 0 {
        let rem = ((col - 1) % 26) as u8;
        buf.push((b'A' + rem) as char);
        col = (col - 1) / 26;
    }
    buf.reverse();
    buf.into_iter().collect()
}

fn rgba_to_rgb_white_bg(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
    for px in rgba.chunks_exact(4) {
        let a = px[3] as u16;
        let inv = 255 - a;
        rgb.push(((px[0] as u16 * a + 255 * inv + 127) / 255) as u8);
        rgb.push(((px[1] as u16 * a + 255 * inv + 127) / 255) as u8);
        rgb.push(((px[2] as u16 * a + 255 * inv + 127) / 255) as u8);
    }
    rgb
}

fn prepare_pdf_page(
    eng: &mut WorkbookEngine,
    tile: &PageLayoutTile,
    fonts: &mut FontRegistry,
    opts: &RenderPageOptions,
    used_chars: &mut BTreeMap<usize, BTreeSet<char>>,
    images: &mut Vec<PdfImageXObject>,
    bg_cache: &mut HashMap<u16, Option<(String, SheetBackgroundPicture)>>,
) -> Result<PreparedPdfPage, EngineError> {
    let scene = build_page_scene(eng, tile, fonts, opts)?;
    let sid = scene.tile.sheet_id;
    let scale = scene.tile.scale;

    let record_chars = |text: &str,
                        family: &str,
                        bold: bool,
                        italic: bool,
                        map: &mut BTreeMap<usize, BTreeSet<char>>| {
        if text.is_empty() || fonts.is_empty() {
            return;
        }
        if let Some((fid, _, _)) = fonts.resolve_face(family, bold, italic) {
            let set = map.entry(fid).or_default();
            for ch in text.chars() {
                set.insert(ch);
            }
        }
    };

    for cd in &scene.cells {
        if !cd.display_text.is_empty() {
            record_chars(
                &cd.display_text,
                &cd.font_family,
                cd.bold,
                cd.italic,
                used_chars,
            );
            if cd.is_numeric {
                record_chars("#", &cd.font_family, cd.bold, cd.italic, used_chars);
            }
        }
    }
    if scene.print_headings {
        record_chars(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
            "Liberation Sans",
            false,
            false,
            used_chars,
        );
    }
    record_chars(
        &scene.header_text,
        "Liberation Sans",
        false,
        false,
        used_chars,
    );
    record_chars(
        &scene.footer_text,
        "Liberation Sans",
        false,
        false,
        used_chars,
    );

    let mut image_names: Vec<String> = Vec::new();
    let bg_entry = bg_cache.entry(sid.0).or_insert_with(|| {
        scene.background_picture.as_ref().map(|pic| {
            let name = format!("/Im{}", images.len() + 1);
            images.push(PdfImageXObject {
                pdf_name: name.clone(),
                width: pic.width,
                height: pic.height,
                rgb_bytes: rgba_to_rgb_white_bg(&pic.rgba),
            });
            (name, pic.clone())
        })
    });
    let bg_tile = bg_entry.as_ref().map(|(name, pic)| {
        image_names.push(name.clone());
        (name.clone(), pic.tile_w_pt * scale, pic.tile_h_pt * scale)
    });
    let bg_pic_ref = bg_entry.as_ref().map(|(_, pic)| pic.clone());

    let mut overlay_draws: Vec<PdfImageDraw> = Vec::new();
    let (px0, py0, pw, ph) = scene.printable_rect_pt;
    let px1 = px0 + pw;
    let py1 = py0 + ph;
    let overlay_pt_to_px = 2.0_f64; // 144 DPI crisp supersampled chart / drawing XObject

    let prefill_bg = |fb: &mut RgbaFrameBuffer, ix0: f64, iy0: f64| {
        if let Some(ref bg_pic) = bg_pic_ref {
            let tw_pt = bg_pic.tile_w_pt * scale;
            let th_pt = bg_pic.tile_h_pt * scale;
            let tw_px = (tw_pt * overlay_pt_to_px).max(4.0);
            let th_px = (th_pt * overlay_pt_to_px).max(4.0);
            let sub_clip = ClipRect::full(fb.width, fb.height);
            let start_kx = ((ix0 - px0) / tw_pt).floor() as i64;
            let start_ky = ((iy0 - py0) / th_pt).floor() as i64;
            let mut ky = start_ky;
            loop {
                let ty_pt = py0 + (ky as f64) * th_pt;
                let dy_px = (ty_pt - iy0) * overlay_pt_to_px;
                if dy_px >= fb.height as f64 {
                    break;
                }
                let mut kx = start_kx;
                loop {
                    let tx_pt = px0 + (kx as f64) * tw_pt;
                    let dx_px = (tx_pt - ix0) * overlay_pt_to_px;
                    if dx_px >= fb.width as f64 {
                        break;
                    }
                    blit_scaled_rgba_image(
                        fb,
                        bg_pic.width,
                        bg_pic.height,
                        &bg_pic.rgba,
                        dx_px.round() as i32,
                        dy_px.round() as i32,
                        tw_px.ceil() as i32,
                        th_px.ceil() as i32,
                        sub_clip,
                    );
                    kx += 1;
                }
                ky += 1;
            }
        }
    };

    // Programmatic & preserved OOXML charts from unified `PageScene`
    for ch in &scene.charts {
        let ix0 = ch.x_pt.max(px0);
        let iy0 = ch.y_pt.max(py0);
        let ix1 = (ch.x_pt + ch.w_pt).min(px1);
        let iy1 = (ch.y_pt + ch.h_pt).min(py1);
        if ix1 <= ix0 + 0.5 || iy1 <= iy0 + 0.5 {
            continue;
        }
        let sub_w = ((ix1 - ix0) * overlay_pt_to_px).ceil().max(2.0) as u32;
        let sub_h = ((iy1 - iy0) * overlay_pt_to_px).ceil().max(2.0) as u32;
        let mut fb = RgbaFrameBuffer::new(sub_w, sub_h, 0xFFFF_FFFF);
        prefill_bg(&mut fb, ix0, iy0);
        match &ch.kind {
            PageSceneChartKind::Programmatic(spec) => {
                rasterize_chart_to_fb(
                    eng,
                    spec,
                    &mut fb,
                    fonts,
                    (ch.x_pt - ix0) * overlay_pt_to_px,
                    (ch.y_pt - iy0) * overlay_pt_to_px,
                    ch.w_pt * overlay_pt_to_px,
                    ch.h_pt * overlay_pt_to_px,
                    scale * overlay_pt_to_px,
                    ClipRect::full(sub_w, sub_h),
                );
            }
            PageSceneChartKind::Ooxml(och) => {
                rasterize_parsed_ooxml_chart_to_fb(
                    och,
                    &mut fb,
                    fonts,
                    (ch.x_pt - ix0) * overlay_pt_to_px,
                    (ch.y_pt - iy0) * overlay_pt_to_px,
                    ch.w_pt * overlay_pt_to_px,
                    ch.h_pt * overlay_pt_to_px,
                    scale * overlay_pt_to_px,
                    ClipRect::full(sub_w, sub_h),
                );
            }
        }
        let img_name = format!("/Im{}", images.len() + 1);
        images.push(PdfImageXObject {
            pdf_name: img_name.clone(),
            width: sub_w,
            height: sub_h,
            rgb_bytes: rgba_to_rgb_white_bg(&fb.pixels),
        });
        image_names.push(img_name.clone());
        overlay_draws.push(PdfImageDraw {
            pdf_name: img_name,
            x_pt: ix0,
            y_bot_pt: scene.tile.page_height_pt - iy1,
            w_pt: ix1 - ix0,
            h_pt: iy1 - iy0,
        });
    }

    // Anchored DrawingML pictures, shapes, and textboxes from unified `PageScene`
    for item in &scene.drawings {
        let ix0 = item.x_pt.max(px0);
        let iy0 = item.y_pt.max(py0);
        let ix1 = (item.x_pt + item.w_pt).min(px1);
        let iy1 = (item.y_pt + item.h_pt).min(py1);
        if ix1 <= ix0 + 0.5 || iy1 <= iy0 + 0.5 {
            continue;
        }
        let sub_w = ((ix1 - ix0) * overlay_pt_to_px).ceil().max(2.0) as u32;
        let sub_h = ((iy1 - iy0) * overlay_pt_to_px).ceil().max(2.0) as u32;
        let mut fb = RgbaFrameBuffer::new(sub_w, sub_h, 0xFFFF_FFFF);
        prefill_bg(&mut fb, ix0, iy0);
        match &item.kind {
            PageSceneDrawingKind::Picture {
                width,
                height,
                rgba,
                ..
            } => {
                blit_scaled_rgba_image(
                    &mut fb,
                    *width,
                    *height,
                    rgba,
                    ((item.x_pt - ix0) * overlay_pt_to_px).round() as i32,
                    ((item.y_pt - iy0) * overlay_pt_to_px).round() as i32,
                    (item.w_pt * overlay_pt_to_px).round().max(1.0) as i32,
                    (item.h_pt * overlay_pt_to_px).round().max(1.0) as i32,
                    ClipRect::full(sub_w, sub_h),
                );
            }
            PageSceneDrawingKind::Shape { object } => {
                rasterize_drawing_shape(
                    object,
                    &scene.theme_palette,
                    &mut fb,
                    fonts,
                    (item.x_pt - ix0) * overlay_pt_to_px,
                    (item.y_pt - iy0) * overlay_pt_to_px,
                    item.w_pt * overlay_pt_to_px,
                    item.h_pt * overlay_pt_to_px,
                    scale * overlay_pt_to_px,
                    ClipRect::full(sub_w, sub_h),
                );
            }
        }
        let img_name = format!("/Im{}", images.len() + 1);
        images.push(PdfImageXObject {
            pdf_name: img_name.clone(),
            width: sub_w,
            height: sub_h,
            rgb_bytes: rgba_to_rgb_white_bg(&fb.pixels),
        });
        image_names.push(img_name.clone());
        overlay_draws.push(PdfImageDraw {
            pdf_name: img_name,
            x_pt: ix0,
            y_bot_pt: scene.tile.page_height_pt - iy1,
            w_pt: ix1 - ix0,
            h_pt: iy1 - iy0,
        });
    }

    Ok(PreparedPdfPage {
        scene,
        bg_tile,
        overlay_draws,
        image_names,
    })
}

fn emit_pdf_page_stream(
    page: &PreparedPdfPage,
    fonts: &FontRegistry,
    subsets: &BTreeMap<usize, SubsetTrueTypePdf>,
    font_names: &HashMap<usize, String>,
) -> String {
    let scene = &page.scene;
    let mut s = String::with_capacity(scene.cells.len() * 140 + 512);
    let scale = scene.tile.scale;
    let page_h = scene.tile.page_height_pt;

    // 0. Worksheet background `<picture r:id="..."/>` tiled inside printable grid rect
    if let Some((ref bg_name, tw_pt, th_pt)) = page.bg_tile {
        let gx = scene.grid_x0_pt;
        let gw = (scene.grid_right_pt - scene.grid_x0_pt).max(0.0);
        let gh = (scene.grid_bottom_pt - scene.grid_y0_pt).max(0.0);
        let gy_bot = page_h - scene.grid_bottom_pt;
        if gw > 0.5 && gh > 0.5 && tw_pt > 1.0 && th_pt > 1.0 {
            let gy_top = gy_bot + gh;
            let _ = writeln!(s, "q {:.2} {:.2} {:.2} {:.2} re W n", gx, gy_bot, gw, gh);
            let mut ty_top = gy_top;
            while ty_top > gy_bot {
                let ty_bot = ty_top - th_pt;
                let mut tx = gx;
                while tx < gx + gw {
                    let _ = writeln!(
                        s,
                        "q {:.3} 0 0 {:.3} {:.3} {:.3} cm {} Do Q",
                        tw_pt, th_pt, tx, ty_bot, bg_name
                    );
                    tx += tw_pt;
                }
                ty_top -= th_pt;
            }
            let _ = writeln!(s, "Q");
        }
    }

    // 1. Background solid fills
    for c in &scene.cells {
        if let Some(bg) = c.bg_argb {
            let y_bot = page_h - (c.y_pt + c.h_pt);
            let (r, g, b) = argb_to_pdf_rgb(bg);
            let _ = writeln!(
                s,
                "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                r, g, b, c.x_pt, y_bot, c.w_pt, c.h_pt
            );
        }
    }

    // 2. Optional gridlines
    if scene.show_gridlines {
        let _ = writeln!(s, "q 0 0 0 RG {:.2} w", (0.5 * scale).max(0.4));
        for c in &scene.cells {
            if c.bg_argb.is_none() {
                let y_bot = page_h - (c.y_pt + c.h_pt);
                let _ = writeln!(
                    s,
                    "{:.2} {:.2} {:.2} {:.2} re S",
                    c.x_pt, y_bot, c.w_pt, c.h_pt
                );
            }
        }
        let _ = writeln!(s, "Q");
    }

    // Helper closure to emit a single text run using embedded TrueType CID font or Type1 fallback
    let emit_text = |s: &mut String,
                     text: &str,
                     family: &str,
                     font_pt: f64,
                     bold: bool,
                     italic: bool,
                     x: f64,
                     y: f64,
                     argb: u32| {
        let (tr, tg, tb) = argb_to_pdf_rgb(argb);
        if let Some((fid, _, _)) = fonts.resolve_face(family, bold, italic) {
            if let (Some(sub), Some(pdf_fname), Some(ttf)) =
                (subsets.get(&fid), font_names.get(&fid), fonts.get(fid))
            {
                let hex = sub.encode_hex_cids(ttf, text);
                let _ = writeln!(
                    s,
                    "BT {} {:.2} Tf {:.4} {:.4} {:.4} rg {:.2} {:.2} Td {} Tj ET",
                    pdf_fname, font_pt, tr, tg, tb, x, y, hex
                );
                return;
            }
        }
        let fallback = if bold { "/F2" } else { "/F1" };
        let _ = writeln!(
            s,
            "BT {} {:.2} Tf {:.4} {:.4} {:.4} rg {:.2} {:.2} Td ({}) Tj ET",
            fallback,
            font_pt,
            tr,
            tg,
            tb,
            x,
            y,
            pdf_escape_ascii(text)
        );
    };

    // 3. Optional row/col headings
    if scene.print_headings {
        let hdr_pt = (9.5 * scale).clamp(6.0, 22.0);
        let hdr_lw = (0.5 * scale).max(0.4);
        let hx = scene.grid_x0_pt - scene.head_col_w_pt;
        let head_top_pt = scene.grid_y0_pt - scene.head_row_h_pt;
        let hy_bot = page_h - (head_top_pt + scene.head_row_h_pt);
        let _ = writeln!(
            s,
            "q 0 0 0 RG {:.2} w {:.2} {:.2} {:.2} {:.2} re S Q",
            hdr_lw, hx, hy_bot, scene.head_col_w_pt, scene.head_row_h_pt
        );
        for &(c, cx_pt, cw_pt) in &scene.col_spans_pt {
            let _ = writeln!(
                s,
                "q 0 0 0 RG {:.2} w {:.2} {:.2} {:.2} {:.2} re S Q",
                hdr_lw, cx_pt, hy_bot, cw_pt, scene.head_row_h_pt
            );
            let lbl = col_to_letters_pdf(c);
            let tw =
                fonts.measure_text_px(&lbl, "Liberation Sans", hdr_pt as f32, false, false) as f64;
            let ty = page_h - (head_top_pt + scene.head_row_h_pt * 0.76);
            emit_text(
                &mut s,
                &lbl,
                "Liberation Sans",
                hdr_pt,
                false,
                false,
                cx_pt + (cw_pt - tw) * 0.5,
                ty,
                0xFF00_0000,
            );
        }
        for &(r, ry_pt, rh_pt) in &scene.row_spans_pt {
            let ry_bot = page_h - (ry_pt + rh_pt);
            let _ = writeln!(
                s,
                "q 0 0 0 RG {:.2} w {:.2} {:.2} {:.2} {:.2} re S Q",
                hdr_lw, hx, ry_bot, scene.head_col_w_pt, rh_pt
            );
            let lbl = format!("{}", r);
            let tw =
                fonts.measure_text_px(&lbl, "Liberation Sans", hdr_pt as f32, false, false) as f64;
            let ty = page_h - (ry_pt + rh_pt * 0.76);
            emit_text(
                &mut s,
                &lbl,
                "Liberation Sans",
                hdr_pt,
                false,
                false,
                hx + (scene.head_col_w_pt - tw) * 0.5,
                ty,
                0xFF00_0000,
            );
        }
    }

    // 4. Conditional Formatting DataBars & IconSets
    for c in &scene.cells {
        let y_bot = page_h - (c.y_pt + c.h_pt);
        if let Some(ref db) = c.data_bar {
            let pad = 2.0 * scale;
            let iw = (c.w_pt - 2.0 * pad).max(0.0);
            let ih = (c.h_pt - 2.0 * pad).max(0.0);
            let ax = db.axis_ratio.clamp(0.0, 1.0);
            let len = db.bar_length_ratio.clamp(0.0, 1.0);
            let (s_f, e_f) = if db.is_negative {
                ((ax - len).max(0.0), ax)
            } else {
                (ax, (ax + len).min(1.0))
            };
            let bx = c.x_pt + pad + s_f * iw;
            let bw = ((e_f - s_f) * iw).max(0.0);
            if bw > 0.2 {
                let (r, g, b) = argb_to_pdf_rgb(db.fill_argb);
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                    r,
                    g,
                    b,
                    bx,
                    y_bot + pad,
                    bw,
                    ih
                );
            }
        }
        if let Some(ref ic) = c.icon {
            let rad = (3.5 * scale).min(c.h_pt * 0.32).max(2.0);
            let cx = c.x_pt + 2.5 * scale + rad;
            let cy = y_bot + c.h_pt * 0.5;
            let (r, g, b) = argb_to_pdf_rgb(ic.accent_argb);
            if matches!(
                ic.icon_set,
                IconSetKind::Triangles3
                    | IconSetKind::Arrows3
                    | IconSetKind::Arrows4
                    | IconSetKind::Arrows5
            ) {
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} rg {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l f Q",
                    r,
                    g,
                    b,
                    cx,
                    cy + rad,
                    cx - rad,
                    cy - rad * 0.6,
                    cx + rad,
                    cy - rad * 0.6
                );
            } else {
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                    r,
                    g,
                    b,
                    cx - rad,
                    cy - rad,
                    rad * 2.0,
                    rad * 2.0
                );
            }
        }
    }

    // 5. Sparklines anchored in cells on this page
    for sp in &scene.sparklines {
        let pts = &sp.sparkline.points;
        if pts.is_empty() {
            continue;
        }
        let pad = 2.0 * scale;
        let ix = sp.x_pt + pad;
        let iw = (sp.w_pt - 2.0 * pad).max(2.0);
        let ih = (sp.h_pt - 2.0 * pad).max(2.0);
        let iy_bot = page_h - (sp.y_pt + sp.h_pt) + pad;
        let vmin = sp.sparkline.y_min.min(0.0);
        let vmax = sp.sparkline.y_max.max(0.0);
        let span = (vmax - vmin).abs().max(1e-9);
        match sp.sparkline.kind {
            SparklineKind::Line => {
                let first_col = pts.first().map(|p| p.color_argb).unwrap_or(0xFF37_6092);
                let (sr, sg, sb) = argb_to_pdf_rgb(first_col);
                let mut started = false;
                let _ = write!(
                    s,
                    "q {:.4} {:.4} {:.4} RG {:.2} w ",
                    sr,
                    sg,
                    sb,
                    (1.0 * scale).max(0.6)
                );
                for pt in pts {
                    if let Some(v) = pt.value {
                        let px = ix + pt.x_norm * iw;
                        let py = iy_bot + ((v - vmin) / span).clamp(0.0, 1.0) * ih;
                        if !started {
                            let _ = write!(s, "{:.2} {:.2} m ", px, py);
                            started = true;
                        } else {
                            let _ = write!(s, "{:.2} {:.2} l ", px, py);
                        }
                    } else {
                        started = false;
                    }
                }
                let _ = writeln!(s, "S Q");
            }
            SparklineKind::Column => {
                let slot = iw / (pts.len() as f64);
                let bw = (slot * 0.72).max(1.0);
                let zero_y = iy_bot + sp.sparkline.zero_y_norm.clamp(0.0, 1.0) * ih;
                for (i, pt) in pts.iter().enumerate() {
                    if let Some(v) = pt.value {
                        let bx = ix + (i as f64) * slot + (slot - bw) * 0.5;
                        let vy = iy_bot + ((v - vmin) / span).clamp(0.0, 1.0) * ih;
                        let by = zero_y.min(vy);
                        let bh = (vy - zero_y).abs().max(0.8);
                        let (r, g, b) = argb_to_pdf_rgb(pt.color_argb);
                        let _ = writeln!(
                            s,
                            "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                            r, g, b, bx, by, bw, bh
                        );
                    }
                }
            }
            SparklineKind::WinLoss => {
                let slot = iw / (pts.len() as f64);
                let bw = (slot * 0.72).max(1.0);
                let mid = iy_bot + ih * 0.5;
                let bh = (ih * 0.42).max(1.0);
                for (i, pt) in pts.iter().enumerate() {
                    if let Some(v) = pt.value {
                        if v == 0.0 {
                            continue;
                        }
                        let bx = ix + (i as f64) * slot + (slot - bw) * 0.5;
                        let by = if v > 0.0 { mid } else { mid - bh };
                        let (r, g, b) = argb_to_pdf_rgb(pt.color_argb);
                        let _ = writeln!(
                            s,
                            "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                            r, g, b, bx, by, bw, bh
                        );
                    }
                }
            }
        }
    }

    // 6. Deduplicated shared borders from unified `PageScene`
    for b in &scene.resolved_borders {
        let (r, g, bl) = argb_to_pdf_rgb(b.color_argb);
        let x1 = b.x1_pt;
        let y1 = page_h - b.y1_pt;
        let x2 = b.x2_pt;
        let y2 = page_h - b.y2_pt;
        match b.style {
            PixelBorderStyle::Double => {
                let lw = (0.55 * scale).max(0.45);
                let off = (0.85 * scale).max(0.75);
                if b.is_horiz {
                    let _ = writeln!(
                        s,
                        "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} m {:.2} {:.2} l S Q",
                        r, g, bl, lw, x1, y1 - off, x2, y2 - off, x1, y1 + off, x2, y2 + off
                    );
                } else {
                    let _ = writeln!(
                        s,
                        "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} m {:.2} {:.2} l S Q",
                        r, g, bl, lw, x1 - off, y1, x2 - off, y2, x1 + off, y1, x2 + off, y2
                    );
                }
            }
            PixelBorderStyle::Dashed => {
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} RG {:.2} w [3 2] 0 d {:.2} {:.2} m {:.2} {:.2} l S Q",
                    r,
                    g,
                    bl,
                    (0.75 * scale).max(0.5),
                    x1,
                    y1,
                    x2,
                    y2
                );
            }
            PixelBorderStyle::Dotted => {
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} RG {:.2} w [1 1.5] 0 d {:.2} {:.2} m {:.2} {:.2} l S Q",
                    r,
                    g,
                    bl,
                    (0.75 * scale).max(0.5),
                    x1,
                    y1,
                    x2,
                    y2
                );
            }
            other => {
                let lw = match other {
                    PixelBorderStyle::Thick => 2.0 * scale,
                    PixelBorderStyle::Medium => 1.3 * scale,
                    _ => 0.65 * scale,
                }
                .max(0.5);
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S Q",
                    r, g, bl, lw, x1, y1, x2, y2
                );
            }
        }
    }

    // 7. Cell Typography (with sibling overflow clipping, wrapping, alignment, underline, strike)
    for c in &scene.cells {
        if c.display_text.is_empty() {
            continue;
        }
        let y_bot = page_h - (c.y_pt + c.h_pt);
        let font_pt = (c.font_pt * scale).clamp(4.0, 72.0);
        let icon_inset = if c.icon.is_some() { 13.0 * scale } else { 0.0 };
        let pad_x = (1.25 + (c.indent as f64) * 8.0) * scale;
        let avail_w = (c.w_pt - pad_x * 2.0 - icon_inset).max(4.0);
        let lines = if c.wrap_text {
            fonts.wrap_text_lines(
                &c.display_text,
                &c.font_family,
                font_pt as f32,
                c.bold,
                c.italic,
                avail_w as f32,
            )
        } else if c.is_numeric {
            let tw = fonts.measure_text_px(
                &c.display_text,
                &c.font_family,
                font_pt as f32,
                c.bold,
                c.italic,
            ) as f64;
            if tw > c.w_pt - 2.0 * scale {
                let hw = fonts
                    .measure_text_px("#", &c.font_family, font_pt as f32, c.bold, c.italic)
                    .max(2.0) as f64;
                let n = ((c.w_pt - 3.0 * scale) / hw).floor().clamp(1.0, 32.0) as usize;
                vec!["#".repeat(n)]
            } else {
                vec![c.display_text.clone()]
            }
        } else {
            vec![c.display_text.clone()]
        };

        let line_h = font_pt * 1.18;
        let extra_lines_h = (lines.len().saturating_sub(1) as f64) * line_h;
        let ascent = font_pt * 0.78;
        let descent = font_pt * 0.22;
        let cap_h = font_pt * 0.68;
        let first_base_top_y = match c.v_align {
            VAlign::Top => c.y_pt + 1.5 * scale + ascent,
            VAlign::Center => c.y_pt + (c.h_pt - extra_lines_h + cap_h) * 0.5,
            VAlign::Bottom => c.y_pt + c.h_pt - 2.0 * scale - descent - extra_lines_h,
        };

        let clip_w = (c.clip_r_pt - c.clip_l_pt).max(c.w_pt);
        let _ = writeln!(
            s,
            "q {:.2} {:.2} {:.2} {:.2} re W n",
            c.clip_l_pt, y_bot, clip_w, c.h_pt
        );
        for (li, line) in lines.iter().enumerate() {
            let tw = fonts.measure_text_px(line, &c.font_family, font_pt as f32, c.bold, c.italic)
                as f64;
            let tx = match c.h_align {
                HAlign::Right => c.x_pt + c.w_pt - pad_x - tw,
                HAlign::Center => c.x_pt + icon_inset + (c.w_pt - icon_inset - tw) * 0.5,
                _ => c.x_pt + pad_x + icon_inset,
            };
            let ty = page_h - (first_base_top_y + (li as f64) * line_h);
            emit_text(
                &mut s,
                line,
                &c.font_family,
                font_pt,
                c.bold,
                c.italic,
                tx,
                ty,
                c.fg_argb,
            );
            if c.underline {
                let (r, g, b) = argb_to_pdf_rgb(c.fg_argb);
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S Q",
                    r,
                    g,
                    b,
                    (font_pt * 0.07).max(0.5),
                    tx,
                    ty - font_pt * 0.12,
                    tx + tw,
                    ty - font_pt * 0.12
                );
            }
            if c.strike {
                let (r, g, b) = argb_to_pdf_rgb(c.fg_argb);
                let _ = writeln!(
                    s,
                    "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S Q",
                    r,
                    g,
                    b,
                    (font_pt * 0.07).max(0.5),
                    tx,
                    ty + font_pt * 0.28,
                    tx + tw,
                    ty + font_pt * 0.28
                );
            }
        }
        let _ = writeln!(s, "Q");
    }

    // 8. Embedded chart & DrawingML XObjects from unified `PageScene`
    for od in &page.overlay_draws {
        let _ = writeln!(
            s,
            "q {:.2} 0 0 {:.2} {:.2} {:.2} cm {} Do Q",
            od.w_pt, od.h_pt, od.x_pt, od.y_bot_pt, od.pdf_name
        );
    }

    // 9. Print Header & Footer (Left / Center / Right sections, multi-line aware)
    let hf_pt = 10.0;
    let hf_line_h_pt = hf_pt * 1.25;
    let margin_l_pt = scene.tile.margin_left_pt;
    let margin_r_pt = scene.tile.page_width_pt - scene.tile.margin_right_pt;
    for (sec_idx, sec_text) in scene.header_sections.iter().enumerate() {
        if sec_text.is_empty() {
            continue;
        }
        let base_y = page_h - scene.tile.header_pt - hf_pt;
        for (line_idx, line) in sec_text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let tw = fonts.measure_text_px(trimmed, "Liberation Sans", hf_pt as f32, false, false)
                as f64;
            let tx = match sec_idx {
                0 => margin_l_pt,
                2 => (margin_r_pt - tw).max(margin_l_pt),
                _ => (scene.tile.page_width_pt - tw) * 0.5,
            };
            let ty = base_y - (line_idx as f64) * hf_line_h_pt;
            emit_text(
                &mut s,
                trimmed,
                "Liberation Sans",
                hf_pt,
                false,
                false,
                tx,
                ty,
                0xFF00_0000,
            );
        }
    }
    for (sec_idx, sec_text) in scene.footer_sections.iter().enumerate() {
        if sec_text.is_empty() {
            continue;
        }
        let lines: Vec<&str> = sec_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let n_lines = lines.len();
        let bottom_y = scene.tile.footer_pt;
        for (line_idx, line) in lines.iter().enumerate() {
            let tw =
                fonts.measure_text_px(line, "Liberation Sans", hf_pt as f32, false, false) as f64;
            let tx = match sec_idx {
                0 => margin_l_pt,
                2 => (margin_r_pt - tw).max(margin_l_pt),
                _ => (scene.tile.page_width_pt - tw) * 0.5,
            };
            let ty = bottom_y + ((n_lines.saturating_sub(1 + line_idx)) as f64) * hf_line_h_pt;
            emit_text(
                &mut s,
                line,
                "Liberation Sans",
                hf_pt,
                false,
                false,
                tx,
                ty,
                0xFF00_0000,
            );
        }
    }

    s
}

fn assemble_multipage_pdf(
    pages: &[PdfPageSpec],
    subsets: &BTreeMap<usize, SubsetTrueTypePdf>,
    font_names: &HashMap<usize, String>,
    images: &[PdfImageXObject],
    compress: bool,
    doc_title: &str,
) -> Vec<u8> {
    let mut pdf: Vec<u8> = Vec::with_capacity(pages.len() * 8192 + 4096);
    pdf.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = vec![0]; // obj 0 free entry
    let mut objects: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut next_id = 1usize;
    let mut alloc_id = || -> usize {
        let id = next_id;
        next_id += 1;
        id
    };

    let catalog_id = alloc_id();
    let pages_id = alloc_id();
    let info_id = alloc_id();
    let f1_id = alloc_id();
    let f2_id = alloc_id();

    // Allocate embedded TrueType Type0 font object graphs (5 objects per embedded subset face)
    let mut tt_font_dict_entries = String::new();
    let mut tt_objects: Vec<(usize, Vec<u8>)> = Vec::new();
    for (&fid, sub) in subsets {
        let Some(pdf_fname) = font_names.get(&fid) else {
            continue;
        };
        let type0_id = alloc_id();
        let cid_id = alloc_id();
        let desc_id = alloc_id();
        let ff2_id = alloc_id();
        let tounicode_id = alloc_id();

        let _ = write!(tt_font_dict_entries, " {} {} 0 R", pdf_fname, type0_id);

        let type0_body = format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
            sub.base_font_name, cid_id, tounicode_id
        );
        tt_objects.push((type0_id, type0_body.into_bytes()));

        let cid_body = format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} 0 R /CIDToGIDMap /Identity /W {} >>",
            sub.base_font_name,
            desc_id,
            sub.pdf_widths_array()
        );
        tt_objects.push((cid_id, cid_body.into_bytes()));

        let desc_body = format!(
            "<< /Type /FontDescriptor /FontName /{} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {} 0 R >>",
            sub.base_font_name,
            sub.bbox_1000[0],
            sub.bbox_1000[1],
            sub.bbox_1000[2],
            sub.bbox_1000[3],
            sub.ascent_1000,
            sub.descent_1000,
            sub.cap_height_1000,
            ff2_id
        );
        tt_objects.push((desc_id, desc_body.into_bytes()));

        let ff2_stream = if compress {
            let z = zlib_compress_pdf(&sub.sfnt_bytes);
            let mut b = format!(
                "<< /Length {} /Length1 {} /Filter /FlateDecode >>\nstream\n",
                z.len(),
                sub.sfnt_bytes.len()
            )
            .into_bytes();
            b.extend_from_slice(&z);
            b.extend_from_slice(b"\nendstream");
            b
        } else {
            let mut b = format!(
                "<< /Length {} /Length1 {} >>\nstream\n",
                sub.sfnt_bytes.len(),
                sub.sfnt_bytes.len()
            )
            .into_bytes();
            b.extend_from_slice(&sub.sfnt_bytes);
            b.extend_from_slice(b"\nendstream");
            b
        };
        tt_objects.push((ff2_id, ff2_stream));

        let cmap_raw = sub.to_unicode_cmap();
        let cmap_stream = if compress {
            let z = zlib_compress_pdf(&cmap_raw);
            let mut b =
                format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", z.len()).into_bytes();
            b.extend_from_slice(&z);
            b.extend_from_slice(b"\nendstream");
            b
        } else {
            let mut b = format!("<< /Length {} >>\nstream\n", cmap_raw.len()).into_bytes();
            b.extend_from_slice(&cmap_raw);
            b.extend_from_slice(b"\nendstream");
            b
        };
        tt_objects.push((tounicode_id, cmap_stream));
    }

    let mut image_obj_ids: HashMap<String, usize> = HashMap::with_capacity(images.len());
    let mut image_objects: Vec<(usize, Vec<u8>)> = Vec::with_capacity(images.len());
    for img in images {
        let iid = alloc_id();
        image_obj_ids.insert(img.pdf_name.clone(), iid);
        let body = if compress {
            let z = zlib_compress_pdf(&img.rgb_bytes);
            let mut b = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} /Filter /FlateDecode >>\nstream\n",
                img.width, img.height, z.len()
            )
            .into_bytes();
            b.extend_from_slice(&z);
            b.extend_from_slice(b"\nendstream");
            b
        } else {
            let mut b = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",
                img.width, img.height, img.rgb_bytes.len()
            )
            .into_bytes();
            b.extend_from_slice(&img.rgb_bytes);
            b.extend_from_slice(b"\nendstream");
            b
        };
        image_objects.push((iid, body));
    }

    let mut page_ids = Vec::with_capacity(pages.len());
    let mut page_objects: Vec<(usize, Vec<u8>)> = Vec::with_capacity(pages.len() * 2);
    for p in pages {
        let pid = alloc_id();
        let cid = alloc_id();
        page_ids.push(pid);

        let xobj_entry = if p.image_names.is_empty() {
            String::new()
        } else {
            let mut x = String::from(" /XObject <<");
            for name in &p.image_names {
                if let Some(&iid) = image_obj_ids.get(name) {
                    let _ = write!(x, " {} {} 0 R", name, iid);
                }
            }
            x.push_str(" >>");
            x
        };

        let page_dict = format!(
            "<< /Type /Page /Parent {} 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 {} 0 R /F2 {} 0 R{} >>{} >> /Contents {} 0 R >>",
            pages_id, p.width_pt, p.height_pt, f1_id, f2_id, tt_font_dict_entries, xobj_entry, cid
        );
        page_objects.push((pid, page_dict.into_bytes()));

        let c_body = if compress {
            let z = zlib_compress_pdf(&p.content_stream);
            let mut b =
                format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", z.len()).into_bytes();
            b.extend_from_slice(&z);
            b.extend_from_slice(b"\nendstream");
            b
        } else {
            let mut b = format!("<< /Length {} >>\nstream\n", p.content_stream.len()).into_bytes();
            b.extend_from_slice(&p.content_stream);
            b.extend_from_slice(b"\nendstream");
            b
        };
        page_objects.push((cid, c_body));
    }

    let kids_str: String = page_ids
        .iter()
        .map(|id| format!("{} 0 R", id))
        .collect::<Vec<_>>()
        .join(" ");

    objects.push((
        catalog_id,
        format!("<< /Type /Catalog /Pages {} 0 R >>", pages_id).into_bytes(),
    ));
    objects.push((
        pages_id,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids_str,
            page_ids.len()
        )
        .into_bytes(),
    ));
    objects.push((
        info_id,
        format!(
            "<< /Title ({}) /Producer (xlsx6 Pure-Rust PDF 1.7 Engine) >>",
            pdf_escape_ascii(doc_title)
        )
        .into_bytes(),
    ));
    objects.push((
        f1_id,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ));
    objects.push((
        f2_id,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_vec(),
    ));
    objects.extend(tt_objects);
    objects.extend(image_objects);
    objects.extend(page_objects);
    objects.sort_by_key(|(id, _)| *id);

    for (id, body) in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", id).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for &off in &offsets[1..] {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {} 0 R /Info {} 0 R >>\nstartxref\n{}\n%%EOF\n",
            offsets.len(),
            catalog_id,
            info_id,
            xref_offset
        )
        .as_bytes(),
    );
    pdf
}
