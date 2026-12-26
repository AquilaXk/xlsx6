//! Unified print-page Scene IR (`PageScene`) shared identically across PNG (`sheet_renderer`),
//! SVG (`svg_export`), and PDF 1.7 (`pdf_export`) backends.
//!
//! All coordinates are stored in typographic points (`1 in = 72 pt`) with a top-down origin
//! `(0.0, 0.0)` at the page's top-left corner so every backend consumes the exact same resolved
//! cell geometry, merged spans, table/CF cascades, sibling text overflow bounds, deduplicated
//! shared borders, sparklines, background pictures, programmatic/OOXML charts, DrawingML
//! anchored images/shapes/textboxes, and print headers/footers.

use std::collections::{HashMap, HashSet};

use xlsx6_edit::sparklines_charts::{ChartSpec, EvaluatedSparkline};
use xlsx6_edit::{EngineError, WorkbookEngine};
use xlsx6_grid::{
    apply_dxf_cascade, format_cell_value_with_width, resolve_table_cell_style, BorderKind,
    CellAddr, CellRect, CellValue, DxfSpec, FillSpec, HAlign, ResolvedCfIcon, ResolvedDataBar,
    Style, TableSpec, TableStyleElementKind, TableStyleElementSpec, TableStyleFlags, ThemePalette,
    VAlign,
};

use crate::chart_renderer::{
    extract_ooxml_charts_from_parts, resolve_ooxml_chart_from_workbook, ParsedOoxmlChart,
};
use crate::ooxml_drawing_io::{
    decode_embedded_media, extract_sheet_background_picture, extract_sheet_drawings_from_parts,
    DrawingAnchorKind, DrawingObjectKind, SheetBackgroundPicture, EMU_PER_PT,
};
use crate::pixel_rasterizer::{resolve_shared_border_winner, PixelBorderStyle};
use crate::sheet_renderer::{PageLayoutTile, RenderPageOptions};
use crate::ttf_engine::FontRegistry;

mod svg_export;
pub use svg_export::{render_sheet_pages_to_svg, render_workbook_pages_to_svg};

/// Resolved cell visual specification in page-space typographic points.
#[derive(Debug, Clone)]
pub struct PageSceneCell {
    pub addr: CellAddr,
    pub x_pt: f64,
    pub y_pt: f64,
    pub w_pt: f64,
    pub h_pt: f64,
    /// Horizontal clip bounds in page-space points (expanded across empty siblings for unwrapped text).
    pub clip_l_pt: f64,
    pub clip_r_pt: f64,
    pub bg_argb: Option<u32>,
    pub fg_argb: u32,
    pub font_family: String,
    pub font_pt: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub wrap_text: bool,
    pub indent: u8,
    pub display_text: String,
    pub is_numeric: bool,
    pub data_bar: Option<ResolvedDataBar>,
    pub icon: Option<ResolvedCfIcon>,
    /// Cell edge borders `[Top, Bottom, Left, Right]`.
    pub borders: [Option<(PixelBorderStyle, u32)>; 4],
    pub has_note: bool,
    pub has_filter_arrow: bool,
}

/// Deduplicated shared border segment in page-space typographic points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSceneBorder {
    pub style: PixelBorderStyle,
    pub color_argb: u32,
    pub x1_pt: f64,
    pub y1_pt: f64,
    pub x2_pt: f64,
    pub y2_pt: f64,
    pub is_horiz: bool,
}

/// Sparkline anchored inside a cell rect on the page.
#[derive(Debug, Clone)]
pub struct PageSceneSparkline {
    pub x_pt: f64,
    pub y_pt: f64,
    pub w_pt: f64,
    pub h_pt: f64,
    pub sparkline: EvaluatedSparkline,
}

/// Source chart payload carried in the unified scene IR.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum PageSceneChartKind {
    Programmatic(ChartSpec),
    Ooxml(ParsedOoxmlChart),
}

/// Positioned chart element intersecting the printable page area.
#[derive(Debug, Clone)]
pub struct PageSceneChart {
    pub x_pt: f64,
    pub y_pt: f64,
    pub w_pt: f64,
    pub h_pt: f64,
    pub kind: PageSceneChartKind,
}

/// Source DrawingML anchored object carried in the unified scene IR.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum PageSceneDrawingKind {
    Picture {
        name: String,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Shape {
        object: DrawingObjectKind,
    },
}

/// Positioned DrawingML image, shape, or textbox intersecting the printable page area.
#[derive(Debug, Clone)]
pub struct PageSceneDrawing {
    pub x_pt: f64,
    pub y_pt: f64,
    pub w_pt: f64,
    pub h_pt: f64,
    pub kind: PageSceneDrawingKind,
}

/// Unified print-page scene IR consumed identically by PNG, SVG, and PDF renderers.
#[derive(Debug, Clone)]
pub struct PageScene {
    pub tile: PageLayoutTile,
    pub show_gridlines: bool,
    pub print_headings: bool,
    pub head_col_w_pt: f64,
    pub head_row_h_pt: f64,
    pub grid_x0_pt: f64,
    pub grid_y0_pt: f64,
    pub grid_right_pt: f64,
    pub grid_bottom_pt: f64,
    /// Printable clip box `(x0_pt, y0_pt, w_pt, h_pt)` inside page margins.
    pub printable_rect_pt: (f64, f64, f64, f64),
    pub col_spans_pt: Vec<(u16, f64, f64)>,
    pub row_spans_pt: Vec<(u32, f64, f64)>,
    pub theme_palette: ThemePalette,
    pub background_picture: Option<SheetBackgroundPicture>,
    pub cells: Vec<PageSceneCell>,
    pub resolved_borders: Vec<PageSceneBorder>,
    pub sparklines: Vec<PageSceneSparkline>,
    pub charts: Vec<PageSceneChart>,
    pub drawings: Vec<PageSceneDrawing>,
    pub header_text: String,
    pub footer_text: String,
    /// Left, center, and right header sections (each possibly multi-line `\n`).
    pub header_sections: [String; 3],
    /// Left, center, and right footer sections (each possibly multi-line `\n`).
    pub footer_sections: [String; 3],
}

/// Resolves a planned [`PageLayoutTile`] into a backend-independent [`PageScene`].
pub fn build_page_scene(
    eng: &mut WorkbookEngine,
    tile: &PageLayoutTile,
    fonts: &FontRegistry,
    opts: &RenderPageOptions,
) -> Result<PageScene, EngineError> {
    let sid = tile.sheet_id;
    let scale = tile.scale;

    let (
        merges,
        show_gridlines,
        print_headings,
        horiz_centered,
        vert_centered,
        header_footer,
        tables,
        auto_filter_rect,
        hyperlink_rects,
    ) = {
        let sh = eng
            .sheet_ref(sid)
            .ok_or_else(|| EngineError::SheetNotFound(format!("SheetId({})", sid.0)))?;
        let (po_gl, po_hd, po_hc, po_vc) = sh.print_options_flags();
        (
            sh.merges.clone(),
            po_gl || opts.print_gridlines.unwrap_or(sh.show_grid_lines),
            opts.print_headings || po_hd,
            po_hc,
            po_vc,
            sh.header_footer.clone(),
            eng.tables_for_sheet(sid),
            sh.auto_filter.as_ref().map(|af| af.range),
            sh.hyperlinks.iter().map(|hl| hl.range).collect::<Vec<_>>(),
        )
    };

    let head_col_w_pt = if print_headings { 28.5 * scale } else { 0.0 };
    let head_row_h_pt = if print_headings { 12.75 * scale } else { 0.0 };

    let printable_rect_pt = (
        tile.margin_left_pt,
        tile.margin_top_pt,
        (tile.page_width_pt - tile.margin_left_pt - tile.margin_right_pt).max(1.0),
        (tile.page_height_pt - tile.margin_top_pt - tile.margin_bottom_pt).max(1.0),
    );
    let px0 = printable_rect_pt.0;
    let py0 = printable_rect_pt.1;
    let px1 = px0 + printable_rect_pt.2;
    let py1 = py0 + printable_rect_pt.3;

    let total_cols_w_pt: f64 = tile.cols.iter().map(|&(_, w)| w * scale).sum();
    let total_rows_h_pt: f64 = tile.rows.iter().map(|&(_, h)| h * scale).sum();
    let center_x_off = if horiz_centered {
        ((printable_rect_pt.2 - (head_col_w_pt + total_cols_w_pt)) * 0.5).max(0.0)
    } else {
        0.0
    };
    let center_y_off = if vert_centered {
        ((printable_rect_pt.3 - (head_row_h_pt + total_rows_h_pt)) * 0.5).max(0.0)
    } else {
        0.0
    };

    let grid_x0_pt = tile.margin_left_pt + center_x_off + head_col_w_pt;
    let grid_y0_pt = tile.margin_top_pt + center_y_off + head_row_h_pt;

    let mut col_x: HashMap<u16, (f64, f64)> = HashMap::with_capacity(tile.cols.len());
    let mut col_spans_pt: Vec<(u16, f64, f64)> = Vec::with_capacity(tile.cols.len());
    let mut cx = grid_x0_pt;
    for &(c, w_pt) in &tile.cols {
        let sw = w_pt * scale;
        col_x.insert(c, (cx, sw));
        col_spans_pt.push((c, cx, sw));
        cx += sw;
    }
    let grid_right_pt = cx;

    let mut row_y: HashMap<u32, (f64, f64)> = HashMap::with_capacity(tile.rows.len());
    let mut row_spans_pt: Vec<(u32, f64, f64)> = Vec::with_capacity(tile.rows.len());
    let mut cy = grid_y0_pt;
    for &(r, h_pt) in &tile.rows {
        let sh = h_pt * scale;
        row_y.insert(r, (cy, sh));
        row_spans_pt.push((r, cy, sh));
        cy += sh;
    }
    let grid_bottom_pt = cy;
    let table_style_infos = extract_table_style_infos(eng.preserved_parts());
    let theme_palette = eng.styles_registry().theme.clone();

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

    let mut occupied_cells: HashSet<(u32, u16)> = HashSet::new();
    for &(r, _) in &tile.rows {
        for &(c, _) in &tile.cols {
            let val = eng
                .get(sid, CellAddr { row: r, col: c })
                .unwrap_or(CellValue::Blank);
            if !val.is_blank() {
                occupied_cells.insert((r, c));
            }
        }
    }

    let mut cells: Vec<PageSceneCell> = Vec::with_capacity(tile.rows.len() * tile.cols.len());
    for &(r, _) in &tile.rows {
        let Some(&(ry, rh)) = row_y.get(&r) else {
            continue;
        };
        for &(c, _) in &tile.cols {
            if merge_interior.contains(&(r, c)) {
                continue;
            }
            let Some(&(rx, rw)) = col_x.get(&c) else {
                continue;
            };
            let (cell_w, cell_h) = if let Some(m) = merge_anchor_of.get(&(r, c)) {
                let mut sw = 0.0;
                for mc in m.min_col..=m.max_col {
                    if let Some(&(_, cw)) = col_x.get(&mc) {
                        sw += cw;
                    }
                }
                let mut sh_tot = 0.0;
                for mr in m.min_row..=m.max_row {
                    if let Some(&(_, rh2)) = row_y.get(&mr) {
                        sh_tot += rh2;
                    }
                }
                (sw.max(rw), sh_tot.max(rh))
            } else {
                (rw, rh)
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
                        let (style_name_opt, flags) = table_style_infos
                            .get(&tbl.name)
                            .or_else(|| table_style_infos.get(&tbl.display_name))
                            .cloned()
                            .unwrap_or_else(|| {
                                (
                                    Some("TableStyleMedium2".to_owned()),
                                    TableStyleFlags::default(),
                                )
                            });
                        if let Some(style_name) = style_name_opt {
                            let ts = if let Some(custom_elems) =
                                eng.styles_registry().custom_table_style(&style_name)
                            {
                                resolve_custom_table_cell_style(
                                    st,
                                    tbl,
                                    custom_elems,
                                    flags,
                                    addr,
                                    &eng.styles_registry().theme,
                                )
                            } else {
                                resolve_table_cell_style(
                                    st,
                                    tbl,
                                    &style_name,
                                    flags,
                                    addr,
                                    &eng.styles_registry().theme,
                                )
                            };
                            if let FillSpec::Solid(cs) = ts.fill {
                                bg_argb = eng.styles_registry().resolve_color_argb(cs);
                            }
                            if let Some(fg) =
                                eng.styles_registry().resolve_color_argb(ts.font.color)
                            {
                                fg_argb = fg;
                            }
                            if ts.font.bold {
                                bold = true;
                            }
                        }
                        break;
                    }
                }
            }

            let val = eng.get(sid, addr).unwrap_or(CellValue::Blank);
            let is_numeric = matches!(val, CellValue::Number(_));
            let raw_formula = eng
                .sheet_ref(sid)
                .and_then(|s| s.get(addr))
                .and_then(|sc| sc.raw_formula.clone());
            let (display_text, eff_align, fmt_color) = if opts.show_formulas {
                if let Some(f) = raw_formula {
                    (f, HAlign::Left, None)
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
                }
            } else if val.is_blank() || !ext.show_cell_value {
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

            let has_filter_arrow = auto_filter_rect
                .map(|af| r == af.min_row && c >= af.min_col && c <= af.max_col)
                .unwrap_or(false);

            let is_hyperlink = hyperlink_rects.iter().any(|hr| hr.contains(addr));
            let mut underline = st.font.underline;
            if is_hyperlink {
                underline = true;
                if fg_argb == 0xFF00_0000 {
                    fg_argb = 0xFF05_63C1;
                }
            }

            let font_pt = (st.font.size_half_pt as f64 * 0.5).clamp(5.0, 72.0);
            let pad_x_pt = (1.25 + (st.indent as f64) * 8.0) * scale;
            let (mut clip_l_pt, mut clip_r_pt) = (rx, rx + cell_w);
            if !display_text.is_empty() && !st.wrap_text && !is_numeric {
                let font_scaled_pt = (font_pt * scale).clamp(4.0, 96.0) as f32;
                let text_w_pt = fonts.measure_text_px(
                    &display_text,
                    &st.font.name,
                    font_scaled_pt,
                    bold,
                    st.font.italic,
                ) as f64;
                if text_w_pt + pad_x_pt * 2.0 > cell_w {
                    match eff_align {
                        HAlign::Left | HAlign::General => {
                            for &(nc, _) in &tile.cols {
                                if nc <= c {
                                    continue;
                                }
                                if occupied_cells.contains(&(r, nc)) {
                                    break;
                                }
                                if let Some(&(nx, nw)) = col_x.get(&nc) {
                                    clip_r_pt = nx + nw;
                                }
                            }
                        }
                        HAlign::Right => {
                            for &(nc, _) in tile.cols.iter().rev() {
                                if nc >= c {
                                    continue;
                                }
                                if occupied_cells.contains(&(r, nc)) {
                                    break;
                                }
                                if let Some(&(nx, _)) = col_x.get(&nc) {
                                    clip_l_pt = nx;
                                }
                            }
                        }
                        HAlign::Center => {
                            for &(nc, _) in &tile.cols {
                                if nc <= c {
                                    continue;
                                }
                                if occupied_cells.contains(&(r, nc)) {
                                    break;
                                }
                                if let Some(&(nx, nw)) = col_x.get(&nc) {
                                    clip_r_pt = nx + nw;
                                }
                            }
                            for &(nc, _) in tile.cols.iter().rev() {
                                if nc >= c {
                                    continue;
                                }
                                if occupied_cells.contains(&(r, nc)) {
                                    break;
                                }
                                if let Some(&(nx, _)) = col_x.get(&nc) {
                                    clip_l_pt = nx;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }

            cells.push(PageSceneCell {
                addr,
                x_pt: rx,
                y_pt: ry,
                w_pt: cell_w,
                h_pt: cell_h,
                clip_l_pt,
                clip_r_pt,
                bg_argb,
                fg_argb,
                font_family: st.font.name.clone(),
                font_pt,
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
                has_note: false,
                has_filter_arrow,
            });
        }
    }

    // Deduplicated shared borders with precedence conflict resolution
    type BorderSlots = [Option<(PixelBorderStyle, u32)>; 4];
    let mut cell_border_map: HashMap<(u32, u16), BorderSlots> = HashMap::with_capacity(cells.len());
    for cd in &cells {
        cell_border_map.insert((cd.addr.row, cd.addr.col), cd.borders);
    }
    let mut drawn_edges: HashSet<(bool, i32, i32, i32, i32)> =
        HashSet::with_capacity(cells.len() * 2);
    let mut resolved_borders: Vec<PageSceneBorder> = Vec::with_capacity(cells.len() * 2);
    for cd in &cells {
        let top_n = cell_border_map
            .get(&(cd.addr.row.saturating_sub(1), cd.addr.col))
            .and_then(|b| b[1]);
        let bot_n = cell_border_map
            .get(&(cd.addr.row + 1, cd.addr.col))
            .and_then(|b| b[0]);
        let left_n = cell_border_map
            .get(&(cd.addr.row, cd.addr.col.saturating_sub(1)))
            .and_then(|b| b[3]);
        let right_n = cell_border_map
            .get(&(cd.addr.row, cd.addr.col + 1))
            .and_then(|b| b[2]);

        let edges = [
            (
                resolve_shared_border_winner(cd.borders[0], top_n),
                cd.x_pt,
                cd.y_pt,
                cd.x_pt + cd.w_pt,
                cd.y_pt,
                true,
            ),
            (
                resolve_shared_border_winner(cd.borders[1], bot_n),
                cd.x_pt,
                cd.y_pt + cd.h_pt,
                cd.x_pt + cd.w_pt,
                cd.y_pt + cd.h_pt,
                true,
            ),
            (
                resolve_shared_border_winner(cd.borders[2], left_n),
                cd.x_pt,
                cd.y_pt,
                cd.x_pt,
                cd.y_pt + cd.h_pt,
                false,
            ),
            (
                resolve_shared_border_winner(cd.borders[3], right_n),
                cd.x_pt + cd.w_pt,
                cd.y_pt,
                cd.x_pt + cd.w_pt,
                cd.y_pt + cd.h_pt,
                false,
            ),
        ];

        for (winner, x1, y1, x2, y2, is_horiz) in edges {
            if let Some((style, color_argb)) = winner {
                let key = (
                    is_horiz,
                    (x1 * 4.0).round() as i32,
                    (y1 * 4.0).round() as i32,
                    (x2 * 4.0).round() as i32,
                    (y2 * 4.0).round() as i32,
                );
                if drawn_edges.insert(key) {
                    resolved_borders.push(PageSceneBorder {
                        style,
                        color_argb,
                        x1_pt: x1,
                        y1_pt: y1,
                        x2_pt: x2,
                        y2_pt: y2,
                        is_horiz,
                    });
                }
            }
        }
    }

    // Sparklines anchored in cells on this page
    let mut sparklines = Vec::new();
    if let Ok(sp_list) = eng.evaluate_sheet_sparklines(sid) {
        for sp in sp_list {
            if let (Some(&(sx, sw)), Some(&(sy, sh))) =
                (col_x.get(&sp.location.col), row_y.get(&sp.location.row))
            {
                sparklines.push(PageSceneSparkline {
                    x_pt: sx,
                    y_pt: sy,
                    w_pt: sw,
                    h_pt: sh,
                    sparkline: sp,
                });
            }
        }
    }

    let background_picture =
        extract_sheet_background_picture(eng.preserved_parts(), sid.0 as usize);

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

    // Programmatic charts + preserved OOXML charts intersecting this page.
    // Skip programmatic charts backed by an existing preserved `xl/charts/<id>.xml` part, which are
    // rendered with exact DrawingML anchors and styling by the preserved OOXML pass below.
    let mut charts: Vec<PageSceneChart> = Vec::new();
    for ch in eng.charts_for_sheet(sid) {
        let expected = format!("xl/charts/{}.xml", ch.id);
        if eng
            .preserved_parts()
            .keys()
            .any(|k| k.eq_ignore_ascii_case(&expected))
        {
            continue;
        }
        if let (Some(&(cx0_pt, _)), Some(&(cy0_pt, _))) = (
            col_x.get(&ch.anchor_rect.min_col),
            row_y.get(&ch.anchor_rect.min_row),
        ) {
            let cw_pt = ch.width_px * scale * 0.75;
            let ch_pt = ch.height_px * scale * 0.75;
            if cx0_pt + cw_pt > px0 && cx0_pt < px1 && cy0_pt + ch_pt > py0 && cy0_pt < py1 {
                charts.push(PageSceneChart {
                    x_pt: cx0_pt,
                    y_pt: cy0_pt,
                    w_pt: cw_pt,
                    h_pt: ch_pt,
                    kind: PageSceneChartKind::Programmatic(ch),
                });
            }
        }
    }

    for mut och in extract_ooxml_charts_from_parts(eng.preserved_parts()) {
        if och.sheet_index != sid.0 as usize {
            continue;
        }
        resolve_ooxml_chart_from_workbook(&mut och, eng, &tile.sheet_name);
        let from_c = och.anchor_from.1.max(1);
        let from_r = och.anchor_from.0.max(1);

        let sx0_pt = col_start_pt(from_c) + (och.anchor_from_off_emu.1 as f64) / EMU_PER_PT;
        let sy0_pt = row_start_pt(from_r) + (och.anchor_from_off_emu.0 as f64) / EMU_PER_PT;
        let (sx1_pt, sy1_pt) = if let Some((cx_emu, cy_emu)) = och.anchor_ext_emu {
            (
                sx0_pt + (cx_emu as f64) / EMU_PER_PT,
                sy0_pt + (cy_emu as f64) / EMU_PER_PT,
            )
        } else {
            let to_c = och.anchor_to.1.max(from_c);
            let to_r = och.anchor_to.0.max(from_r);
            (
                col_start_pt(to_c) + (och.anchor_to_off_emu.1 as f64) / EMU_PER_PT,
                row_start_pt(to_r) + (och.anchor_to_off_emu.0 as f64) / EMU_PER_PT,
            )
        };

        let cx0_pt = grid_x0_pt + (sx0_pt - tile.sheet_origin_x_pt) * scale;
        let cy0_pt = grid_y0_pt + (sy0_pt - tile.sheet_origin_y_pt) * scale;
        let cw_pt = ((sx1_pt - sx0_pt) * scale).max(30.0);
        let ch_pt = ((sy1_pt - sy0_pt) * scale).max(22.5);

        if cx0_pt + cw_pt > px0 && cx0_pt < px1 && cy0_pt + ch_pt > py0 && cy0_pt < py1 {
            charts.push(PageSceneChart {
                x_pt: cx0_pt,
                y_pt: cy0_pt,
                w_pt: cw_pt,
                h_pt: ch_pt,
                kind: PageSceneChartKind::Ooxml(och),
            });
        }
    }

    // Anchored DrawingML images, shapes & textboxes intersecting this page
    let mut drawings: Vec<PageSceneDrawing> = Vec::new();
    for item in extract_sheet_drawings_from_parts(eng.preserved_parts(), sid.0 as usize) {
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
        let dx0_pt = grid_x0_pt + (sx0_pt - tile.sheet_origin_x_pt) * scale;
        let dy0_pt = grid_y0_pt + (sy0_pt - tile.sheet_origin_y_pt) * scale;
        let dw_pt = sw_pt * scale;
        let dh_pt = sh_pt * scale;
        if dx0_pt + dw_pt <= px0 || dx0_pt >= px1 || dy0_pt + dh_pt <= py0 || dy0_pt >= py1 {
            continue;
        }
        match item.object {
            DrawingObjectKind::Picture { name, .. } => {
                if let Some(ref raw_media) = item.media_bytes {
                    let dec = decode_embedded_media(raw_media);
                    if let Some(rgba) = dec.rgba {
                        if dec.width > 0 && dec.height > 0 {
                            drawings.push(PageSceneDrawing {
                                x_pt: dx0_pt,
                                y_pt: dy0_pt,
                                w_pt: dw_pt,
                                h_pt: dh_pt,
                                kind: PageSceneDrawingKind::Picture {
                                    name,
                                    width: dec.width,
                                    height: dec.height,
                                    rgba,
                                },
                            });
                        }
                    }
                }
            }
            obj @ DrawingObjectKind::Shape { .. } => {
                drawings.push(PageSceneDrawing {
                    x_pt: dx0_pt,
                    y_pt: dy0_pt,
                    w_pt: dw_pt,
                    h_pt: dh_pt,
                    kind: PageSceneDrawingKind::Shape { object: obj },
                });
            }
            DrawingObjectKind::ChartFrame { .. } => {}
        }
    }

    let parse_hf_sections = |raw: &str| -> [String; 3] {
        let mut secs = [String::new(), String::new(), String::new()];
        let mut active = 1usize; // default center if no &L/&C/&R prefix
        let bytes = raw.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'&' && i + 1 < bytes.len() {
                let next = bytes[i + 1];
                match next {
                    b'L' => {
                        active = 0;
                        i += 2;
                        continue;
                    }
                    b'C' => {
                        active = 1;
                        i += 2;
                        continue;
                    }
                    b'R' => {
                        active = 2;
                        i += 2;
                        continue;
                    }
                    b'P' => {
                        secs[active].push_str(&(tile.page_index_in_sheet + 1).to_string());
                        i += 2;
                        continue;
                    }
                    b'N' => {
                        secs[active].push_str(&tile.total_pages_in_sheet.to_string());
                        i += 2;
                        continue;
                    }
                    b'A' => {
                        secs[active].push_str(&tile.sheet_name);
                        i += 2;
                        continue;
                    }
                    b'F' => {
                        secs[active].push_str("workbook.xlsx");
                        i += 2;
                        continue;
                    }
                    b'D' | b'T' => {
                        i += 2;
                        continue;
                    }
                    b'&' => {
                        secs[active].push('&');
                        i += 2;
                        continue;
                    }
                    b'"' => {
                        // Font specification &"Font,Style"
                        i += 2;
                        while i < bytes.len() && bytes[i] != b'"' {
                            i += 1;
                        }
                        if i < bytes.len() {
                            i += 1;
                        }
                        continue;
                    }
                    b'K' => {
                        // Color code &KRRGGBB (6 hex chars)
                        i = (i + 8).min(bytes.len());
                        continue;
                    }
                    b'0'..=b'9' => {
                        // Font size &10
                        i += 2;
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                        continue;
                    }
                    b'B' | b'I' | b'U' | b'S' | b'E' | b'X' | b'Y' => {
                        i += 2;
                        continue;
                    }
                    _ => {}
                }
            }
            if let Some(ch) = raw[i..].chars().next() {
                secs[active].push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        for s in &mut secs {
            *s = s.trim().to_owned();
        }
        secs
    };

    let (header_sections, footer_sections) = if let Some(ref hf) = header_footer {
        (
            hf.odd_header
                .as_deref()
                .map(parse_hf_sections)
                .unwrap_or_default(),
            hf.odd_footer
                .as_deref()
                .map(parse_hf_sections)
                .unwrap_or_default(),
        )
    } else if opts.calc_default_header_footer {
        (
            [String::new(), tile.sheet_name.clone(), String::new()],
            [
                String::new(),
                format!("Page {}", tile.page_index_in_sheet + 1),
                String::new(),
            ],
        )
    } else {
        (Default::default(), Default::default())
    };
    let join_hf = |secs: &[String; 3]| -> String {
        secs.iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let header_text = join_hf(&header_sections);
    let footer_text = join_hf(&footer_sections);

    Ok(PageScene {
        tile: tile.clone(),
        show_gridlines,
        print_headings,
        head_col_w_pt,
        head_row_h_pt,
        grid_x0_pt,
        grid_y0_pt,
        grid_right_pt,
        grid_bottom_pt,
        printable_rect_pt,
        col_spans_pt,
        row_spans_pt,
        theme_palette,
        background_picture,
        cells,
        resolved_borders,
        sparklines,
        charts,
        drawings,
        header_text,
        footer_text,
        header_sections,
        footer_sections,
    })
}

fn extract_table_style_infos(
    parts: &std::collections::BTreeMap<String, Vec<u8>>,
) -> HashMap<String, (Option<String>, TableStyleFlags)> {
    let mut out = HashMap::new();
    for (path, bytes) in parts {
        let lower = path.to_ascii_lowercase();
        if !lower.starts_with("xl/tables/") || !lower.ends_with(".xml") {
            continue;
        }
        let Ok(xml) = std::str::from_utf8(bytes) else {
            continue;
        };
        let Ok(mut reader) = xlsx6_ooxml::XmlTokenReader::new(xml) else {
            continue;
        };
        let mut tbl_name: Option<String> = None;
        let mut tbl_display: Option<String> = None;
        let mut style_info: Option<(Option<String>, TableStyleFlags)> = None;
        while let Ok(ev) = reader.next_event() {
            match ev {
                xlsx6_ooxml::XmlEvent::Eof => break,
                xlsx6_ooxml::XmlEvent::StartElement {
                    local_name,
                    attrs_raw,
                    ..
                } => match local_name {
                    "table" => {
                        tbl_name = xlsx6_ooxml::get_attr_local(attrs_raw, "name")
                            .map(xlsx6_ooxml::xml_unescape);
                        tbl_display = xlsx6_ooxml::get_attr_local(attrs_raw, "displayName")
                            .map(xlsx6_ooxml::xml_unescape);
                    }
                    "tableStyleInfo" => {
                        let sname = xlsx6_ooxml::get_attr_local(attrs_raw, "name")
                            .map(xlsx6_ooxml::xml_unescape)
                            .filter(|s| !s.trim().is_empty());
                        let flag = |a: &str| {
                            xlsx6_ooxml::get_attr_local(attrs_raw, a)
                                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                .unwrap_or(false)
                        };
                        style_info = Some((
                            sname,
                            TableStyleFlags {
                                show_first_column: flag("showFirstColumn"),
                                show_last_column: flag("showLastColumn"),
                                show_row_stripes: flag("showRowStripes"),
                                show_column_stripes: flag("showColumnStripes"),
                            },
                        ));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if let Some(info) = style_info {
            if let Some(n) = tbl_name {
                out.insert(n, info.clone());
            }
            if let Some(d) = tbl_display {
                out.entry(d).or_insert(info);
            }
        }
    }
    out
}

fn resolve_custom_table_cell_style(
    base_style: &Style,
    table: &TableSpec,
    elements: &[TableStyleElementSpec],
    flags: TableStyleFlags,
    addr: CellAddr,
    theme: &ThemePalette,
) -> Style {
    if !table.rect.contains(addr) {
        return base_style.clone();
    }
    let find_el = |k: TableStyleElementKind| elements.iter().find(|e| e.kind == k);
    let is_header = table.header_rows > 0 && addr.row < table.rect.min_row + table.header_rows;
    let is_total = table.totals_rows > 0 && addr.row > table.rect.max_row - table.totals_rows;
    let is_data = !is_header && !is_total;
    let is_first_col = addr.col == table.rect.min_col;
    let is_last_col = addr.col == table.rect.max_col;

    let mut ordered: Vec<&DxfSpec> = Vec::with_capacity(8);
    if let Some(el) = find_el(TableStyleElementKind::WholeTable) {
        ordered.push(&el.dxf);
    }
    if flags.show_column_stripes && is_data {
        let col_off = (addr.col - table.rect.min_col) as u32;
        let s1 = find_el(TableStyleElementKind::FirstColumnStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        let s2 = find_el(TableStyleElementKind::SecondColumnStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        if col_off % (s1 + s2) < s1 {
            if let Some(el) = find_el(TableStyleElementKind::FirstColumnStripe) {
                ordered.push(&el.dxf);
            }
        } else if let Some(el) = find_el(TableStyleElementKind::SecondColumnStripe) {
            ordered.push(&el.dxf);
        }
    }
    if flags.show_row_stripes && is_data {
        let data_start = table.rect.min_row + table.header_rows;
        let row_off = addr.row - data_start;
        let s1 = find_el(TableStyleElementKind::FirstRowStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        let s2 = find_el(TableStyleElementKind::SecondRowStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        if row_off % (s1 + s2) < s1 {
            if let Some(el) = find_el(TableStyleElementKind::FirstRowStripe) {
                ordered.push(&el.dxf);
            }
        } else if let Some(el) = find_el(TableStyleElementKind::SecondRowStripe) {
            ordered.push(&el.dxf);
        }
    }
    if flags.show_last_column && is_last_col && !is_header {
        if let Some(el) = find_el(TableStyleElementKind::LastColumn) {
            ordered.push(&el.dxf);
        }
    }
    if flags.show_first_column && is_first_col && !is_header {
        if let Some(el) = find_el(TableStyleElementKind::FirstColumn) {
            ordered.push(&el.dxf);
        }
    }
    if is_total {
        if let Some(el) = find_el(TableStyleElementKind::TotalRow) {
            ordered.push(&el.dxf);
        }
        if flags.show_first_column && is_first_col {
            if let Some(el) = find_el(TableStyleElementKind::FirstTotalCell) {
                ordered.push(&el.dxf);
            }
        }
        if flags.show_last_column && is_last_col {
            if let Some(el) = find_el(TableStyleElementKind::LastTotalCell) {
                ordered.push(&el.dxf);
            }
        }
    }
    if is_header {
        if let Some(el) = find_el(TableStyleElementKind::HeaderRow) {
            ordered.push(&el.dxf);
        }
        if flags.show_first_column && is_first_col {
            if let Some(el) = find_el(TableStyleElementKind::FirstHeaderCell) {
                ordered.push(&el.dxf);
            }
        }
        if flags.show_last_column && is_last_col {
            if let Some(el) = find_el(TableStyleElementKind::LastHeaderCell) {
                ordered.push(&el.dxf);
            }
        }
    }
    ordered.reverse();
    apply_dxf_cascade(base_style, &ordered, theme)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet_renderer::plan_sheet_pages;
    use std::collections::BTreeMap;
    use xlsx6_grid::{HeaderFooterSpec, SheetId, SparseSheet};
    use xlsx6_ooxml::encode_xlsx;

    #[test]
    fn page_scene_parses_aligned_multiline_header_and_footer_sections() {
        let mut sh = SparseSheet::new("Summary");
        sh.set_cell(
            CellAddr::new(1, 1).expect("A1"),
            xlsx6_grid::StoredCell {
                raw_formula: None,
                value: CellValue::Text("Revenue".to_owned()),
                style: xlsx6_grid::StyleId(0),
                is_spill_ghost: false,
            },
        );
        sh.header_footer = Some(HeaderFooterSpec {
            odd_header: Some(
                "&L&\"Calibri,Bold\"&12Left Line 1\nLeft Line 2&C&KFF0000&A &D &T&R&B&F\n&P / &N && Co"
                    .to_owned(),
            ),
            odd_footer: Some("&LFooter L&CPage &P of &N&RRight\nBottom".to_owned()),
            even_header: None,
            even_footer: None,
            different_odd_even: false,
            different_first: false,
            first_header: None,
            first_footer: None,
        });
        let raw = encode_xlsx(&[sh], &BTreeMap::new());
        let mut wb = WorkbookEngine::from_xlsx_bytes(&raw).expect("decode");

        let mut fonts = FontRegistry::load_system_defaults();
        let opts = RenderPageOptions::default();
        let tiles = plan_sheet_pages(&wb, SheetId(0), &opts).expect("plan");
        let scene = build_page_scene(&mut wb, &tiles[0], &fonts, &opts).expect("build scene");
        assert!(scene.header_sections[0].contains("Left Line 1"));
        assert!(scene.header_sections[0].contains("Left Line 2"));
        assert_eq!(scene.header_sections[1], "Summary");
        assert!(scene.header_sections[2].contains("workbook.xlsx"));
        assert!(scene.header_sections[2].contains("1 / 1 & Co"));
        assert_eq!(scene.footer_sections[0], "Footer L");
        assert_eq!(scene.footer_sections[1], "Page 1 of 1");
        assert!(scene.footer_sections[2].contains("Right\nBottom"));

        let fb = crate::sheet_renderer::render_page_scene_to_fb(&scene, &wb, &mut fonts, 96.0);
        assert!(fb.width > 100 && fb.height > 100);
        let svgs = render_sheet_pages_to_svg(&mut wb, SheetId(0), &fonts, &opts).expect("svg");
        assert!(svgs[0].1.contains("text-anchor=\"start\""));
        assert!(svgs[0].1.contains("text-anchor=\"end\""));
        let pdf = crate::pdf_export::export_sheet_pdf_with_options(
            &mut wb,
            SheetId(0),
            &mut fonts,
            &crate::pdf_export::PdfExportOptions::default(),
        )
        .expect("pdf");
        assert!(pdf.starts_with(b"%PDF-1.7"));
    }

    #[test]
    fn page_scene_honors_print_options_headings_gridlines_and_centering() {
        let mut sh = SparseSheet::new("Centered");
        sh.set_print_options_flags(true, true, true, true);
        sh.set_cell(
            CellAddr::new(1, 1).expect("A1"),
            xlsx6_grid::StoredCell {
                raw_formula: None,
                value: CellValue::Text("Centered Cell".to_owned()),
                style: xlsx6_grid::StyleId(0),
                is_spill_ghost: false,
            },
        );
        let raw = encode_xlsx(&[sh], &BTreeMap::new());
        let mut wb = WorkbookEngine::from_xlsx_bytes(&raw).expect("decode");
        let mut fonts = FontRegistry::load_system_defaults();
        let opts = RenderPageOptions::default();
        let tiles = plan_sheet_pages(&wb, SheetId(0), &opts).expect("plan");
        let scene = build_page_scene(&mut wb, &tiles[0], &fonts, &opts).expect("scene");

        assert!(
            scene.show_gridlines,
            "printOptions gridLines must enable gridlines"
        );
        assert!(
            scene.print_headings,
            "printOptions headings must enable headings"
        );
        assert!(
            scene.grid_x0_pt > tiles[0].margin_left_pt + scene.head_col_w_pt + 20.0,
            "horizontalCentered must shift grid_x0_pt right of left margin + heading width"
        );
        assert!(
            scene.grid_y0_pt > tiles[0].margin_top_pt + scene.head_row_h_pt + 20.0,
            "verticalCentered must shift grid_y0_pt below top margin + heading height"
        );
        let fb = crate::sheet_renderer::render_page_scene_to_fb(&scene, &wb, &mut fonts, 96.0);
        assert!(fb.width > 100 && fb.height > 100);
    }
}
