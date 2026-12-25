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

use crate::pdf_subset::{subset_truetype_for_pdf, zlib_compress_pdf, SubsetTrueTypePdf};
use crate::pixel_rasterizer::{resolve_shared_border_winner, PixelBorderStyle};
use crate::sheet_renderer::{plan_sheet_pages, PageLayoutTile, RenderPageOptions};
use crate::ttf_engine::FontRegistry;
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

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
struct PdfPageSpec {
    width_pt: f64,
    height_pt: f64,
    content_stream: Vec<u8>,
}

/// Options controlling PDF 1.7 export layout and font embedding.
#[derive(Debug, Clone)]
pub struct PdfExportOptions {
    pub page: RenderPageOptions,
    pub embed_truetype_subsets: bool,
    pub compress_streams: bool,
    pub document_title: String,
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

impl WorkbookEngine {
    /// Exports a worksheet rectangle (or populated extent) to a self-contained PDF 1.7 vector document
    /// using embedded system TrueType font subsets when available (with Type1 Helvetica fallback).
    pub fn export_sheet_vector_pdf(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect_opt: Option<CellRect>,
    ) -> Result<Vec<u8>, EngineError> {
        let mut opts = PdfExportOptions::default();
        opts.page.rect_override = rect_opt;
        opts.page.print_gridlines = None;
        let mut fonts = FontRegistry::load_system_defaults();
        self.export_sheet_pdf_with_options(sheet, &mut fonts, &opts)
    }

    /// Exports a single worksheet to multi-page PDF 1.7 with explicit `FontRegistry` and `PdfExportOptions`.
    pub fn export_sheet_pdf_with_options(
        &mut self,
        sheet: impl IntoSheetSelector,
        fonts: &mut FontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let tiles = plan_sheet_pages(self, sid, &opts.page)?;
        self.render_tiles_to_pdf(&tiles, fonts, opts)
    }

    /// Exports all visible worksheets in the workbook to a single multi-page PDF 1.7 document.
    pub fn export_workbook_pdf_with_options(
        &mut self,
        fonts: &mut FontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, EngineError> {
        let mut tiles = Vec::new();
        for i in 0..self.sheet_count() {
            let sid = SheetId(i as u16);
            if let Some(sh) = self.sheet_ref(sid) {
                if sh.visibility != xlsx6_grid::SheetVisibility::Visible {
                    continue;
                }
            }
            let stiles = plan_sheet_pages(self, sid, &opts.page)?;
            tiles.extend(stiles);
        }
        if tiles.is_empty() {
            let stiles = plan_sheet_pages(self, SheetId(0), &opts.page)?;
            tiles.extend(stiles);
        }
        self.render_tiles_to_pdf(&tiles, fonts, opts)
    }

    fn render_tiles_to_pdf(
        &mut self,
        tiles: &[PageLayoutTile],
        fonts: &mut FontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, EngineError> {
        // 1. Collect all characters used per resolved `(font_id)` so we can subset TrueType fonts cleanly
        let mut used_chars_per_font: BTreeMap<usize, BTreeSet<char>> = BTreeMap::new();
        let mut prepared_pages: Vec<PreparedPdfPage> = Vec::with_capacity(tiles.len());

        for tile in tiles {
            let pp = prepare_pdf_page(self, tile, fonts, &opts.page, &mut used_chars_per_font)?;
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
            });
        }

        Ok(assemble_multipage_pdf(
            &pdf_pages,
            &subsets,
            &font_id_to_pdf_name,
            opts.compress_streams,
            &opts.document_title,
        ))
    }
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
    cells: Vec<PdfCellDraw>,
    header_text: String,
    footer_text: String,
}

fn prepare_pdf_page(
    eng: &mut WorkbookEngine,
    tile: &PageLayoutTile,
    fonts: &FontRegistry,
    opts: &RenderPageOptions,
    used_chars: &mut BTreeMap<usize, BTreeSet<char>>,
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

    let mut row_y: HashMap<u32, (f64, f64)> = HashMap::with_capacity(tile.rows.len());
    let mut cur_top = tile.page_height_pt - tile.margin_top_pt;
    for &(r, h_pt) in &tile.rows {
        let sh = h_pt * scale;
        let y_bot = cur_top - sh;
        row_y.insert(r, (y_bot, sh));
        cur_top = y_bot;
    }

    let (merges, show_grid, header_footer, tables) = {
        let sh = eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?;
        (
            sh.merges.clone(),
            opts.print_gridlines.unwrap_or(sh.show_grid_lines),
            sh.header_footer.clone(),
            eng.tables_for_sheet(sid),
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
            let (display_text, eff_align, fmt_color) = if val.is_blank() {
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
                underline: st.font.underline,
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

    Ok(PreparedPdfPage {
        tile: tile.clone(),
        show_grid,
        cells,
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

    let mut page_ids = Vec::with_capacity(pages.len());
    let mut page_objects: Vec<(usize, Vec<u8>)> = Vec::with_capacity(pages.len() * 2);
    for p in pages {
        let pid = alloc_id();
        let cid = alloc_id();
        page_ids.push(pid);

        let page_dict = format!(
            "<< /Type /Page /Parent {} 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 {} 0 R /F2 {} 0 R{} >> >> /Contents {} 0 R >>",
            pages_id, p.width_pt, p.height_pt, f1_id, f2_id, tt_font_dict_entries, cid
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
