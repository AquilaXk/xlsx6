#![forbid(unsafe_code)]

//! Multi-page PDF 1.7 vector spreadsheet exporter with pure-Rust TrueType `/FontFile2`
//! subset embedding, Type0 `/Identity-H` CIDFontType2 Unicode support, `/ToUnicode` CMaps,
//! merged cells, shared border styles (double/dashed/dotted/thick), conditional formatting
//! DataBars & IconSets, and print headers/footers.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use xlsx6_grid::{
    format_cell_value_with_width, resolve_table_cell_style, BorderKind, CellAddr, CellRect,
    CellValue, FillSpec, HAlign, IconSetKind, SheetId, TableStyleFlags, VAlign,
};

use crate::chart_renderer::{
    extract_ooxml_charts_from_parts, rasterize_chart_to_fb, rasterize_parsed_ooxml_chart_to_fb,
};
use crate::ooxml_drawing_io::{
    blit_scaled_rgba_image, decode_embedded_media, extract_sheet_background_picture,
    extract_sheet_drawings_from_parts, rasterize_drawing_shape, DrawingAnchorKind,
    DrawingObjectKind, SheetBackgroundPicture, EMU_PER_PT,
};
use crate::pdf_subset::{subset_truetype_for_pdf, zlib_compress_pdf, SubsetTrueTypePdf};
use crate::pixel_rasterizer::{
    resolve_shared_border_winner, ClipRect, PixelBorderStyle, RgbaFrameBuffer,
};
use crate::sheet_renderer::{plan_sheet_pages, PageLayoutTile, RenderPageOptions};
use crate::ttf_engine::FontRegistry;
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
            width_pt: pp.tile.page_width_pt,
            height_pt: pp.tile.page_height_pt,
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

struct PdfCellDraw {
    addr: CellAddr,
    x: f64,
    y_bot: f64,
    w: f64,
    h: f64,
    bg_argb: Option<u32>,
    fg_argb: u32,
    font_family: String,
    font_pt: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    h_align: HAlign,
    v_align: VAlign,
    wrap_text: bool,
    indent: u8,
    display_text: String,
    is_numeric: bool,
    data_bar: Option<xlsx6_grid::ResolvedDataBar>,
    icon: Option<xlsx6_grid::ResolvedCfIcon>,
    borders: [Option<(PixelBorderStyle, u32)>; 4],
}

struct PreparedPdfPage {
    tile: PageLayoutTile,
    show_grid: bool,
    grid_rect_pt: (f64, f64, f64, f64),  // (x_left, y_bot, w, h)
    bg_tile: Option<(String, f64, f64)>, // (pdf_name, tile_w_pt, tile_h_pt)
    cells: Vec<PdfCellDraw>,
    chart_draws: Vec<PdfImageDraw>,
    image_names: Vec<String>,
    header_text: String,
    footer_text: String,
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
    let sid = tile.sheet_id;
    let scale = tile.scale;

    let mut col_x: HashMap<u16, (f64, f64)> = HashMap::with_capacity(tile.cols.len());
    let mut cx = tile.margin_left_pt;
    for &(c, w_pt) in &tile.cols {
        let sw = w_pt * scale;
        col_x.insert(c, (cx, sw));
        cx += sw;
    }
    let grid_right_pt = cx;

    let mut row_y: HashMap<u32, (f64, f64)> = HashMap::with_capacity(tile.rows.len());
    let mut cur_top = tile.page_height_pt - tile.margin_top_pt;
    for &(r, h_pt) in &tile.rows {
        let sh = h_pt * scale;
        let y_bot = cur_top - sh;
        row_y.insert(r, (y_bot, sh));
        cur_top = y_bot;
    }
    let grid_bot_pt = cur_top;
    let grid_top_pt = tile.page_height_pt - tile.margin_top_pt;
    let grid_rect_pt = (
        tile.margin_left_pt,
        grid_bot_pt,
        (grid_right_pt - tile.margin_left_pt).max(0.0),
        (grid_top_pt - grid_bot_pt).max(0.0),
    );

    let (merges, show_grid, header_footer, tables, hyperlink_rects) = {
        let sh = eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?;
        (
            sh.merges.clone(),
            opts.print_gridlines.unwrap_or(sh.show_grid_lines),
            sh.header_footer.clone(),
            eng.tables_for_sheet(sid),
            sh.hyperlinks.iter().map(|hl| hl.range).collect::<Vec<_>>(),
        )
    };

    let mut merge_anchor_of: HashMap<(u32, u16), CellRect> = HashMap::new();
    let mut merge_interior: HashSet<(u32, u16)> = HashSet::new();
    for m in &merges {
        for r in m.min_row..=m.max_row {
            for c in m.min_col..=m.max_col {
                merge_anchor_of.insert((r, c), *m);
                if !(r == m.min_row && c == m.min_col) {
                    merge_interior.insert((r, c));
                }
            }
        }
    }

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

    let mut cells = Vec::with_capacity(tile.rows.len() * tile.cols.len());
    for &(r, _) in &tile.rows {
        let Some(&(ry_bot, rh)) = row_y.get(&r) else {
            continue;
        };
        for &(c, _) in &tile.cols {
            if merge_interior.contains(&(r, c)) {
                continue;
            }
            let Some(&(rx, rw)) = col_x.get(&c) else {
                continue;
            };
            let (cell_w, cell_h, cell_y_bot) = if let Some(m) = merge_anchor_of.get(&(r, c)) {
                let mut sw = 0.0;
                for mc in m.min_col..=m.max_col {
                    if let Some(&(_, cw)) = col_x.get(&mc) {
                        sw += cw;
                    }
                }
                let mut sh_tot = 0.0;
                let mut lowest_y = ry_bot;
                for mr in m.min_row..=m.max_row {
                    if let Some(&(yb, rh2)) = row_y.get(&mr) {
                        sh_tot += rh2;
                        lowest_y = lowest_y.min(yb);
                    }
                }
                (sw.max(rw), sh_tot.max(rh), lowest_y)
            } else {
                (rw, rh, ry_bot)
            };

            let addr = CellAddr { row: r, col: c };
            let ext = eng.get_extended_cell_style(sid, addr)?;
            let st = &ext.effective_style;
            let mut bg_argb = match &st.fill {
                FillSpec::Solid(cs) => eng.styles_registry().resolve_color_argb(*cs),
                FillSpec::Gray125 => Some(0xFFE0_E0E0),
                FillSpec::None => None,
            };
            let mut fg_argb = eng
                .styles_registry()
                .resolve_color_argb(st.font.color)
                .unwrap_or(0xFF00_0000);
            let mut bold = st.font.bold;

            if bg_argb.is_none() {
                for tbl in &tables {
                    if tbl.rect.contains(addr) {
                        let ts = resolve_table_cell_style(
                            st,
                            tbl,
                            "TableStyleMedium2",
                            TableStyleFlags::default(),
                            addr,
                            &eng.styles_registry().theme,
                        );
                        if let FillSpec::Solid(cs) = ts.fill {
                            bg_argb = eng.styles_registry().resolve_color_argb(cs);
                        }
                        if let Some(fg) = eng.styles_registry().resolve_color_argb(ts.font.color) {
                            fg_argb = fg;
                        }
                        if ts.font.bold {
                            bold = true;
                        }
                        break;
                    }
                }
            }

            let val = eng.get(sid, addr).unwrap_or(CellValue::Blank);
            let is_numeric = matches!(val, CellValue::Number(_));
            let (display_text, eff_align, fmt_color) = if val.is_blank() || !ext.show_cell_value {
                (String::new(), HAlign::Left, None)
            } else {
                let fc = format_cell_value_with_width(
                    &val,
                    st.num_fmt.as_deref(),
                    eng.locale(),
                    eng.date_system(),
                    None,
                );
                let al = match st.h_align {
                    HAlign::General => fc.align_hint,
                    other => other,
                };
                (fc.text, al, fc.color)
            };
            if let Some(fc_col) = fmt_color {
                fg_argb = fc_col;
            }

            record_chars(
                &display_text,
                &st.font.name,
                bold,
                st.font.italic,
                used_chars,
            );

            let map_edge = |kind: Option<BorderKind>,
                            cs: xlsx6_grid::ColorSpec|
             -> Option<(PixelBorderStyle, u32)> {
                let bk = kind?;
                let ps = match bk {
                    BorderKind::None => return None,
                    BorderKind::Thin => PixelBorderStyle::Thin,
                    BorderKind::Medium => PixelBorderStyle::Medium,
                    BorderKind::Thick => PixelBorderStyle::Thick,
                    BorderKind::Double => PixelBorderStyle::Double,
                    BorderKind::Dashed => PixelBorderStyle::Dashed,
                    BorderKind::Dotted => PixelBorderStyle::Dotted,
                };
                let col = eng
                    .styles_registry()
                    .resolve_color_argb(cs)
                    .unwrap_or(0xFF00_0000);
                Some((ps, col))
            };

            let borders = [
                map_edge(st.border.top.kind, st.border.top.color),
                map_edge(st.border.bottom.kind, st.border.bottom.color),
                map_edge(st.border.left.kind, st.border.left.color),
                map_edge(st.border.right.kind, st.border.right.color),
            ];

            let is_hyperlink = hyperlink_rects.iter().any(|hr| hr.contains(addr));
            let mut underline = st.font.underline;
            if is_hyperlink {
                underline = true;
                if fg_argb == 0xFF00_0000 {
                    fg_argb = 0xFF05_63C1;
                }
            }

            cells.push(PdfCellDraw {
                addr,
                x: rx,
                y_bot: cell_y_bot,
                w: cell_w,
                h: cell_h,
                bg_argb,
                fg_argb,
                font_family: st.font.name.clone(),
                font_pt: ((st.font.size_half_pt as f64 * 0.5) * scale).clamp(4.0, 72.0),
                bold,
                italic: st.font.italic,
                underline,
                strike: st.font.strike,
                h_align: eff_align,
                v_align: st.v_align,
                wrap_text: st.wrap_text,
                indent: st.indent,
                display_text,
                is_numeric,
                data_bar: ext.data_bar,
                icon: ext.icon,
                borders,
            });
        }
    }

    let expand_hf = |raw: &str| -> String {
        raw.replace("&P", &(tile.page_index_in_sheet + 1).to_string())
            .replace("&N", &tile.total_pages_in_sheet.to_string())
            .replace("&A", &tile.sheet_name)
            .replace("&F", "workbook.xlsx")
            .replace("&C", "")
            .replace("&L", "")
            .replace("&R", "")
            .trim()
            .to_owned()
    };

    let (header_text, footer_text) = if let Some(ref hf) = header_footer {
        (
            hf.odd_header.as_deref().map(expand_hf).unwrap_or_default(),
            hf.odd_footer.as_deref().map(expand_hf).unwrap_or_default(),
        )
    } else if opts.calc_default_header_footer {
        (
            tile.sheet_name.clone(),
            format!("Page {}", tile.page_index_in_sheet + 1),
        )
    } else {
        (String::new(), String::new())
    };
    record_chars(&header_text, "Liberation Sans", false, false, used_chars);
    record_chars(&footer_text, "Liberation Sans", false, false, used_chars);

    let mut image_names: Vec<String> = Vec::new();
    let bg_entry = bg_cache.entry(sid.0).or_insert_with(|| {
        extract_sheet_background_picture(eng.preserved_parts(), sid.0 as usize).map(|pic| {
            let name = format!("/Im{}", images.len() + 1);
            images.push(PdfImageXObject {
                pdf_name: name.clone(),
                width: pic.width,
                height: pic.height,
                rgb_bytes: rgba_to_rgb_white_bg(&pic.rgba),
            });
            (name, pic)
        })
    });
    let bg_tile = bg_entry.as_ref().map(|(name, pic)| {
        image_names.push(name.clone());
        (name.clone(), pic.tile_w_pt * scale, pic.tile_h_pt * scale)
    });
    let bg_pic_ref = bg_entry.as_ref().map(|(_, pic)| pic.clone());

    // Embedded charts with exact horizontal/vertical print tiling matching `sheet_renderer.rs`
    let mut chart_draws: Vec<PdfImageDraw> = Vec::new();
    let px0 = tile.margin_left_pt;
    let py0 = tile.margin_top_pt;
    let px1 = tile.page_width_pt - tile.margin_right_pt;
    let py1 = tile.page_height_pt - tile.margin_bottom_pt;
    let chart_pt_to_px = 2.0_f64; // 144 DPI crisp supersampled chart XObject

    let prefill_bg = |fb: &mut RgbaFrameBuffer, ix0: f64, iy0: f64| {
        if let Some(ref bg_pic) = bg_pic_ref {
            let tw_pt = bg_pic.tile_w_pt * scale;
            let th_pt = bg_pic.tile_h_pt * scale;
            let tw_px = (tw_pt * chart_pt_to_px).max(4.0);
            let th_px = (th_pt * chart_pt_to_px).max(4.0);
            let sub_clip = ClipRect::full(fb.width, fb.height);
            let start_kx = ((ix0 - px0) / tw_pt).floor() as i64;
            let start_ky = ((iy0 - py0) / th_pt).floor() as i64;
            let mut ky = start_ky;
            loop {
                let ty_pt = py0 + (ky as f64) * th_pt;
                let dy_px = (ty_pt - iy0) * chart_pt_to_px;
                if dy_px >= fb.height as f64 {
                    break;
                }
                let mut kx = start_kx;
                loop {
                    let tx_pt = px0 + (kx as f64) * tw_pt;
                    let dx_px = (tx_pt - ix0) * chart_pt_to_px;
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

    let charts = eng.charts_for_sheet(sid);
    for ch in &charts {
        if let (Some(&(cx0_pt, _)), Some(&(cy_bot_pt, ch_row_pt))) = (
            col_x.get(&ch.anchor_rect.min_col),
            row_y.get(&ch.anchor_rect.min_row),
        ) {
            let cy0_top_pt = tile.page_height_pt - (cy_bot_pt + ch_row_pt);
            let cw_pt = ch.width_px * scale * 0.75;
            let ch_pt = ch.height_px * scale * 0.75;
            let ix0 = cx0_pt.max(px0);
            let iy0 = cy0_top_pt.max(py0);
            let ix1 = (cx0_pt + cw_pt).min(px1);
            let iy1 = (cy0_top_pt + ch_pt).min(py1);
            if ix1 > ix0 + 0.5 && iy1 > iy0 + 0.5 {
                let sub_w = ((ix1 - ix0) * chart_pt_to_px).ceil().max(2.0) as u32;
                let sub_h = ((iy1 - iy0) * chart_pt_to_px).ceil().max(2.0) as u32;
                let mut fb = RgbaFrameBuffer::new(sub_w, sub_h, 0xFFFF_FFFF);
                prefill_bg(&mut fb, ix0, iy0);
                rasterize_chart_to_fb(
                    eng,
                    ch,
                    &mut fb,
                    fonts,
                    (cx0_pt - ix0) * chart_pt_to_px,
                    (cy0_top_pt - iy0) * chart_pt_to_px,
                    cw_pt * chart_pt_to_px,
                    ch_pt * chart_pt_to_px,
                    scale * chart_pt_to_px,
                    ClipRect::full(sub_w, sub_h),
                );
                let img_name = format!("/Im{}", images.len() + 1);
                images.push(PdfImageXObject {
                    pdf_name: img_name.clone(),
                    width: sub_w,
                    height: sub_h,
                    rgb_bytes: rgba_to_rgb_white_bg(&fb.pixels),
                });
                image_names.push(img_name.clone());
                chart_draws.push(PdfImageDraw {
                    pdf_name: img_name,
                    x_pt: ix0,
                    y_bot_pt: tile.page_height_pt - iy1,
                    w_pt: ix1 - ix0,
                    h_pt: iy1 - iy0,
                });
            }
        }
    }

    let col_start_pt = |col_1: u16| -> f64 {
        if let Some(&(_, sx, _)) = tile.all_col_spans_pt.iter().find(|&&(c, _, _)| c == col_1) {
            return sx;
        }
        if let Some(&(last_c, sx, sw)) = tile.all_col_spans_pt.last() {
            if col_1 > last_c {
                return sx + sw + ((col_1 - last_c - 1) as f64) * 51.4;
            }
        }
        ((col_1.saturating_sub(1)) as f64) * 51.4
    };
    let row_start_pt = |row_1: u32| -> f64 {
        if let Some(&(_, sy, _)) = tile.all_row_spans_pt.iter().find(|&&(r, _, _)| r == row_1) {
            return sy;
        }
        if let Some(&(last_r, sy, sh)) = tile.all_row_spans_pt.last() {
            if row_1 > last_r {
                return sy + sh + ((row_1 - last_r - 1) as f64) * 15.0;
            }
        }
        ((row_1.saturating_sub(1)) as f64) * 15.0
    };
    let ooxml_charts = extract_ooxml_charts_from_parts(eng.preserved_parts());
    for och in &ooxml_charts {
        if och.sheet_index != sid.0 as usize {
            continue;
        }
        let from_c = och.anchor_from.1.max(1);
        let from_r = och.anchor_from.0.max(1);
        let to_c = och.anchor_to.1.max(from_c);
        let to_r = och.anchor_to.0.max(from_r);

        let sx0_pt = col_start_pt(from_c) + (och.anchor_from_off_emu.1 as f64) / 12_700.0;
        let sy0_pt = row_start_pt(from_r) + (och.anchor_from_off_emu.0 as f64) / 12_700.0;
        let sx1_pt = col_start_pt(to_c) + (och.anchor_to_off_emu.1 as f64) / 12_700.0;
        let sy1_pt = row_start_pt(to_r) + (och.anchor_to_off_emu.0 as f64) / 12_700.0;

        let cx0_pt = px0 + (sx0_pt - tile.sheet_origin_x_pt) * scale;
        let cy0_top_pt = py0 + (sy0_pt - tile.sheet_origin_y_pt) * scale;
        let cw_pt = ((sx1_pt - sx0_pt) * scale).max(30.0);
        let ch_pt = ((sy1_pt - sy0_pt) * scale).max(22.5);

        let ix0 = cx0_pt.max(px0);
        let iy0 = cy0_top_pt.max(py0);
        let ix1 = (cx0_pt + cw_pt).min(px1);
        let iy1 = (cy0_top_pt + ch_pt).min(py1);
        if ix1 > ix0 + 0.5 && iy1 > iy0 + 0.5 {
            let sub_w = ((ix1 - ix0) * chart_pt_to_px).ceil().max(2.0) as u32;
            let sub_h = ((iy1 - iy0) * chart_pt_to_px).ceil().max(2.0) as u32;
            let mut fb = RgbaFrameBuffer::new(sub_w, sub_h, 0xFFFF_FFFF);
            prefill_bg(&mut fb, ix0, iy0);
            rasterize_parsed_ooxml_chart_to_fb(
                och,
                &mut fb,
                fonts,
                (cx0_pt - ix0) * chart_pt_to_px,
                (cy0_top_pt - iy0) * chart_pt_to_px,
                cw_pt * chart_pt_to_px,
                ch_pt * chart_pt_to_px,
                scale * chart_pt_to_px,
                ClipRect::full(sub_w, sub_h),
            );
            let img_name = format!("/Im{}", images.len() + 1);
            images.push(PdfImageXObject {
                pdf_name: img_name.clone(),
                width: sub_w,
                height: sub_h,
                rgb_bytes: rgba_to_rgb_white_bg(&fb.pixels),
            });
            image_names.push(img_name.clone());
            chart_draws.push(PdfImageDraw {
                pdf_name: img_name,
                x_pt: ix0,
                y_bot_pt: tile.page_height_pt - iy1,
                w_pt: ix1 - ix0,
                h_pt: iy1 - iy0,
            });
        }
    }

    // Also rasterize anchored DrawingML shapes, textboxes, and embedded pictures into PDF XObjects
    let sheet_drawings = extract_sheet_drawings_from_parts(eng.preserved_parts(), sid.0 as usize);
    let theme_palette = eng.styles_registry().theme.clone();
    for item in &sheet_drawings {
        let (sx0_pt, sy0_pt, sw_pt, sh_pt) = match &item.anchor {
            DrawingAnchorKind::TwoCell { from, to } => {
                let x0 =
                    col_start_pt(from.col.saturating_add(1)) + (from.col_off as f64) / EMU_PER_PT;
                let y0 =
                    row_start_pt(from.row.saturating_add(1)) + (from.row_off as f64) / EMU_PER_PT;
                let x1 = col_start_pt(to.col.saturating_add(1)) + (to.col_off as f64) / EMU_PER_PT;
                let y1 = row_start_pt(to.row.saturating_add(1)) + (to.row_off as f64) / EMU_PER_PT;
                (x0, y0, (x1 - x0).max(4.0), (y1 - y0).max(4.0))
            }
            DrawingAnchorKind::OneCell {
                from,
                ext_cx,
                ext_cy,
            } => {
                let x0 =
                    col_start_pt(from.col.saturating_add(1)) + (from.col_off as f64) / EMU_PER_PT;
                let y0 =
                    row_start_pt(from.row.saturating_add(1)) + (from.row_off as f64) / EMU_PER_PT;
                (
                    x0,
                    y0,
                    ((*ext_cx as f64) / EMU_PER_PT).max(4.0),
                    ((*ext_cy as f64) / EMU_PER_PT).max(4.0),
                )
            }
            DrawingAnchorKind::Absolute {
                pos_x,
                pos_y,
                ext_cx,
                ext_cy,
            } => (
                (*pos_x as f64) / EMU_PER_PT,
                (*pos_y as f64) / EMU_PER_PT,
                ((*ext_cx as f64) / EMU_PER_PT).max(4.0),
                ((*ext_cy as f64) / EMU_PER_PT).max(4.0),
            ),
        };
        let cx0_pt = px0 + (sx0_pt - tile.sheet_origin_x_pt) * scale;
        let cy0_top_pt = py0 + (sy0_pt - tile.sheet_origin_y_pt) * scale;
        let cw_pt = sw_pt * scale;
        let ch_pt = sh_pt * scale;

        let ix0 = cx0_pt.max(px0);
        let iy0 = cy0_top_pt.max(py0);
        let ix1 = (cx0_pt + cw_pt).min(px1);
        let iy1 = (cy0_top_pt + ch_pt).min(py1);
        if ix1 <= ix0 + 0.5 || iy1 <= iy0 + 0.5 {
            continue;
        }
        let sub_w = ((ix1 - ix0) * chart_pt_to_px).ceil().max(2.0) as u32;
        let sub_h = ((iy1 - iy0) * chart_pt_to_px).ceil().max(2.0) as u32;
        let mut fb = RgbaFrameBuffer::new(sub_w, sub_h, 0xFFFF_FFFF);
        prefill_bg(&mut fb, ix0, iy0);
        let mut drew = false;
        match &item.object {
            DrawingObjectKind::Picture { .. } => {
                if let Some(ref raw_media) = item.media_bytes {
                    let dec = decode_embedded_media(raw_media);
                    if let Some(ref rgba) = dec.rgba {
                        if dec.width > 0 && dec.height > 0 {
                            blit_scaled_rgba_image(
                                &mut fb,
                                dec.width,
                                dec.height,
                                rgba,
                                ((cx0_pt - ix0) * chart_pt_to_px).round() as i32,
                                ((cy0_top_pt - iy0) * chart_pt_to_px).round() as i32,
                                (cw_pt * chart_pt_to_px).round().max(1.0) as i32,
                                (ch_pt * chart_pt_to_px).round().max(1.0) as i32,
                                ClipRect::full(sub_w, sub_h),
                            );
                            drew = true;
                        }
                    }
                }
            }
            DrawingObjectKind::Shape { .. } => {
                rasterize_drawing_shape(
                    &item.object,
                    &theme_palette,
                    &mut fb,
                    fonts,
                    (cx0_pt - ix0) * chart_pt_to_px,
                    (cy0_top_pt - iy0) * chart_pt_to_px,
                    cw_pt * chart_pt_to_px,
                    ch_pt * chart_pt_to_px,
                    scale * chart_pt_to_px,
                    ClipRect::full(sub_w, sub_h),
                );
                drew = true;
            }
            DrawingObjectKind::ChartFrame { .. } => {}
        }
        if drew {
            let img_name = format!("/Im{}", images.len() + 1);
            images.push(PdfImageXObject {
                pdf_name: img_name.clone(),
                width: sub_w,
                height: sub_h,
                rgb_bytes: rgba_to_rgb_white_bg(&fb.pixels),
            });
            image_names.push(img_name.clone());
            chart_draws.push(PdfImageDraw {
                pdf_name: img_name,
                x_pt: ix0,
                y_bot_pt: tile.page_height_pt - iy1,
                w_pt: ix1 - ix0,
                h_pt: iy1 - iy0,
            });
        }
    }

    Ok(PreparedPdfPage {
        tile: tile.clone(),
        show_grid,
        grid_rect_pt,
        bg_tile,
        cells,
        chart_draws,
        image_names,
        header_text,
        footer_text,
    })
}

fn emit_pdf_page_stream(
    page: &PreparedPdfPage,
    fonts: &FontRegistry,
    subsets: &BTreeMap<usize, SubsetTrueTypePdf>,
    font_names: &HashMap<usize, String>,
) -> String {
    let mut s = String::with_capacity(page.cells.len() * 140 + 512);
    let scale = page.tile.scale;

    // 0. Worksheet background `<picture r:id="..."/>` tiled inside printable grid rect
    if let Some((ref bg_name, tw_pt, th_pt)) = page.bg_tile {
        let (gx, gy_bot, gw, gh) = page.grid_rect_pt;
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
    for c in &page.cells {
        if let Some(bg) = c.bg_argb {
            let (r, g, b) = argb_to_pdf_rgb(bg);
            let _ = writeln!(
                s,
                "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                r, g, b, c.x, c.y_bot, c.w, c.h
            );
        }
    }

    // 2. Optional gridlines
    if page.show_grid {
        let _ = writeln!(s, "q 0.85 0.85 0.85 RG {:.2} w", (0.5 * scale).max(0.4));
        for c in &page.cells {
            if c.bg_argb.is_none() {
                let _ = writeln!(s, "{:.2} {:.2} {:.2} {:.2} re S", c.x, c.y_bot, c.w, c.h);
            }
        }
        let _ = writeln!(s, "Q");
    }

    // 3. Conditional Formatting DataBars & IconSets
    for c in &page.cells {
        if let Some(ref db) = c.data_bar {
            let pad = 2.0 * scale;
            let iw = (c.w - 2.0 * pad).max(0.0);
            let ih = (c.h - 2.0 * pad).max(0.0);
            let ax = db.axis_ratio.clamp(0.0, 1.0);
            let len = db.bar_length_ratio.clamp(0.0, 1.0);
            let (s_f, e_f) = if db.is_negative {
                ((ax - len).max(0.0), ax)
            } else {
                (ax, (ax + len).min(1.0))
            };
            let bx = c.x + pad + s_f * iw;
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
                    c.y_bot + pad,
                    bw,
                    ih
                );
            }
        }
        if let Some(ref ic) = c.icon {
            let rad = (3.5 * scale).min(c.h * 0.32).max(2.0);
            let cx = c.x + 2.5 * scale + rad;
            let cy = c.y_bot + c.h * 0.5;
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

    type BorderSlots = [Option<(PixelBorderStyle, u32)>; 4];
    // 4. Shared borders with conflict resolution
    let mut bmap: HashMap<(u32, u16), BorderSlots> = HashMap::with_capacity(page.cells.len());
    for c in &page.cells {
        bmap.insert((c.addr.row, c.addr.col), c.borders);
    }
    for c in &page.cells {
        let top_n = bmap
            .get(&(c.addr.row.saturating_sub(1), c.addr.col))
            .and_then(|b| b[1]);
        let bot_n = bmap.get(&(c.addr.row + 1, c.addr.col)).and_then(|b| b[0]);
        let left_n = bmap
            .get(&(c.addr.row, c.addr.col.saturating_sub(1)))
            .and_then(|b| b[3]);
        let right_n = bmap.get(&(c.addr.row, c.addr.col + 1)).and_then(|b| b[2]);
        let y_top = c.y_bot + c.h;

        let edges = [
            (
                resolve_shared_border_winner(c.borders[0], top_n),
                c.x,
                y_top,
                c.x + c.w,
                y_top,
                true,
            ),
            (
                resolve_shared_border_winner(c.borders[1], bot_n),
                c.x,
                c.y_bot,
                c.x + c.w,
                c.y_bot,
                true,
            ),
            (
                resolve_shared_border_winner(c.borders[2], left_n),
                c.x,
                c.y_bot,
                c.x,
                y_top,
                false,
            ),
            (
                resolve_shared_border_winner(c.borders[3], right_n),
                c.x + c.w,
                c.y_bot,
                c.x + c.w,
                y_top,
                false,
            ),
        ];

        for (winner, x1, y1, x2, y2, is_h) in edges {
            let Some((style, argb)) = winner else {
                continue;
            };
            let (r, g, b) = argb_to_pdf_rgb(argb);
            match style {
                PixelBorderStyle::Double => {
                    let lw = (0.55 * scale).max(0.45);
                    let off = (0.85 * scale).max(0.75);
                    if is_h {
                        let _ = writeln!(
                            s,
                            "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} m {:.2} {:.2} l S Q",
                            r, g, b, lw, x1, y1 - off, x2, y2 - off, x1, y1 + off, x2, y2 + off
                        );
                    } else {
                        let _ = writeln!(
                            s,
                            "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} m {:.2} {:.2} l S Q",
                            r, g, b, lw, x1 - off, y1, x2 - off, y2, x1 + off, y1, x2 + off, y2
                        );
                    }
                }
                PixelBorderStyle::Dashed => {
                    let _ =
                        writeln!(
                        s,
                        "q {:.4} {:.4} {:.4} RG {:.2} w [3 2] 0 d {:.2} {:.2} m {:.2} {:.2} l S Q",
                        r, g, b, (0.75 * scale).max(0.5), x1, y1, x2, y2
                    );
                }
                PixelBorderStyle::Dotted => {
                    let _ = writeln!(
                        s,
                        "q {:.4} {:.4} {:.4} RG {:.2} w [1 1.5] 0 d {:.2} {:.2} m {:.2} {:.2} l S Q",
                        r, g, b, (0.75 * scale).max(0.5), x1, y1, x2, y2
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
                        r, g, b, lw, x1, y1, x2, y2
                    );
                }
            }
        }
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

    // 5. Cell Typography (with wrapping, alignment, underline, strike, clipping)
    for c in &page.cells {
        if c.display_text.is_empty() {
            continue;
        }
        let icon_inset = if c.icon.is_some() { 11.0 * scale } else { 0.0 };
        let pad_x = (2.5 + (c.indent as f64) * 7.0) * scale;
        let avail_w = (c.w - pad_x * 2.0 - icon_inset).max(4.0);
        let lines = if c.wrap_text {
            fonts.wrap_text_lines(
                &c.display_text,
                &c.font_family,
                c.font_pt as f32,
                c.bold,
                c.italic,
                avail_w as f32,
            )
        } else if c.is_numeric {
            let tw = fonts.measure_text_px(
                &c.display_text,
                &c.font_family,
                c.font_pt as f32,
                c.bold,
                c.italic,
            ) as f64;
            if tw > c.w - 1.5 * scale {
                let hw = fonts
                    .measure_text_px("#", &c.font_family, c.font_pt as f32, c.bold, c.italic)
                    .max(2.0) as f64;
                let n = ((c.w - 2.0 * scale) / hw).floor().clamp(1.0, 32.0) as usize;
                vec!["#".repeat(n)]
            } else {
                vec![c.display_text.clone()]
            }
        } else {
            vec![c.display_text.clone()]
        };

        let line_h = c.font_pt * 1.18;
        let total_h = line_h * (lines.len() as f64);
        let top_y = c.y_bot + c.h;
        let first_base_y = match c.v_align {
            VAlign::Top => top_y - 2.0 * scale - c.font_pt * 0.82,
            VAlign::Center => c.y_bot + (c.h + total_h) * 0.5 - c.font_pt * 0.85,
            VAlign::Bottom => {
                c.y_bot + 2.2 * scale + (lines.len().saturating_sub(1) as f64) * line_h
            }
        };

        let _ = writeln!(
            s,
            "q {:.2} {:.2} {:.2} {:.2} re W n",
            c.x, c.y_bot, c.w, c.h
        );
        for (li, line) in lines.iter().enumerate() {
            let tw = fonts.measure_text_px(line, &c.font_family, c.font_pt as f32, c.bold, c.italic)
                as f64;
            let tx = match c.h_align {
                HAlign::Right => (c.x + c.w - pad_x - tw).max(c.x + 1.5),
                HAlign::Center => c.x + icon_inset + (c.w - icon_inset - tw) * 0.5,
                _ => c.x + pad_x + icon_inset,
            };
            let ty = first_base_y - (li as f64) * line_h;
            emit_text(
                &mut s,
                line,
                &c.font_family,
                c.font_pt,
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
                    (c.font_pt * 0.07).max(0.5),
                    tx,
                    ty - c.font_pt * 0.12,
                    tx + tw,
                    ty - c.font_pt * 0.12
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
                    (c.font_pt * 0.07).max(0.5),
                    tx,
                    ty + c.font_pt * 0.28,
                    tx + tw,
                    ty + c.font_pt * 0.28
                );
            }
        }
        let _ = writeln!(s, "Q");
    }

    // 5b. Embedded chart XObjects (same horizontal/vertical print tiling as PNG renderer)
    for cd in &page.chart_draws {
        let _ = writeln!(
            s,
            "q {:.2} 0 0 {:.2} {:.2} {:.2} cm {} Do Q",
            cd.w_pt, cd.h_pt, cd.x_pt, cd.y_bot_pt, cd.pdf_name
        );
    }

    // 6. Print Header & Footer
    let hf_pt = 10.0;
    if !page.header_text.is_empty() {
        let tw = fonts.measure_text_px(
            &page.header_text,
            "Liberation Sans",
            hf_pt as f32,
            false,
            false,
        ) as f64;
        let tx = (page.tile.page_width_pt - tw) * 0.5;
        let ty = page.tile.page_height_pt - page.tile.header_pt - hf_pt;
        emit_text(
            &mut s,
            &page.header_text,
            "Liberation Sans",
            hf_pt,
            false,
            false,
            tx,
            ty,
            0xFF00_0000,
        );
    }
    if !page.footer_text.is_empty() {
        let tw = fonts.measure_text_px(
            &page.footer_text,
            "Liberation Sans",
            hf_pt as f32,
            false,
            false,
        ) as f64;
        let tx = (page.tile.page_width_pt - tw) * 0.5;
        let ty = page.tile.footer_pt;
        emit_text(
            &mut s,
            &page.footer_text,
            "Liberation Sans",
            hf_pt,
            false,
            false,
            tx,
            ty,
            0xFF00_0000,
        );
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
