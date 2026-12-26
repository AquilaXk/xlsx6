//! Pure-Rust print-page-accurate TrueType spreadsheet renderer (`SheetPageRenderer`).
//!
//! Renders real multi-sheet workbooks to anti-aliased RGBA framebuffers & PNGs by building the
//! unified [`PageScene`] IR (shared identically with SVG and PDF 1.7 backends) and rasterizing:
//! - Standard paper sizes (Letter / A4 / Legal / Landscape), `PageMargins`, `fitToPage` scaling
//! - Exact ECMA-376 / reference spreadsheet engine column-width & row-height geometry in points
//! - TrueType anti-aliased text via `FontRegistry` (Liberation Sans / Carlito / Arial / CJK)
//! - Word wrapping, horizontal/vertical alignment, sibling empty-cell overflow, `###` overflow
//! - Merged cell spanning with interior gridline suppression
//! - Deduplicated pixel-snapped shared borders (Double, Thick, Medium, Thin, Dashed, Dotted)
//! - Conditional formatting (ColorScale, DataBar, 20 anti-aliased vector IconSets)
//! - Sparklines, AutoFilter indicators, note flags, embedded charts, DrawingML images/shapes,
//!   and print headers/footers.

use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};
use xlsx6_grid::{
    col_to_letters, CellAddr, CellRect, HAlign, IconSetKind, ResolvedCfIcon, SheetId, VAlign,
};

use crate::chart_renderer::{
    rasterize_chart_to_fb, rasterize_parsed_ooxml_chart_to_fb, rasterize_sparkline_to_fb,
};
use crate::ooxml_drawing_io::{blit_scaled_rgba_image, rasterize_drawing_shape};
use crate::page_scene::{build_page_scene, PageScene, PageSceneChartKind, PageSceneDrawingKind};
use crate::pixel_rasterizer::{ClipRect, PixelBorderStyle, RgbaFrameBuffer};
use crate::ttf_engine::FontRegistry;
use crate::ttf_shaping::{expand_accounting_fill_text, wrap_text_uax14_kinsoku};
use crate::vector_canvas::{
    draw_truetype_text_clipped, fill_circle_aa, fill_polygon_aa, fill_rect_f64_aa,
    fill_triangle_aa, stroke_dashed_line_aa, stroke_line_aa,
};

mod pagination;
pub use pagination::{
    col_width_chars_to_pt, paper_size_pt, plan_sheet_pages, snap_row_height_pt, PageLayoutTile,
    RenderPageOptions, RenderedSheetPage,
};

/// Rasterizes a unified [`PageScene`] at `dpi` into a TrueType anti-aliased [`RgbaFrameBuffer`].
pub(crate) fn render_page_scene_to_fb(
    scene: &PageScene,
    eng: &WorkbookEngine,
    fonts: &mut FontRegistry,
    dpi: f64,
) -> RgbaFrameBuffer {
    let pt_to_px = dpi / 72.0;
    let w_px = (scene.tile.page_width_pt * pt_to_px).round().max(16.0) as u32;
    let h_px = (scene.tile.page_height_pt * pt_to_px).round().max(16.0) as u32;
    let mut fb = RgbaFrameBuffer::new(w_px, h_px, 0xFFFF_FFFF);
    let page_clip = ClipRect::full(w_px, h_px);
    let scale_px = scene.tile.scale * pt_to_px;

    let grid_x0 = scene.grid_x0_pt * pt_to_px;
    let grid_y0 = scene.grid_y0_pt * pt_to_px;
    let grid_right = scene.grid_right_pt * pt_to_px;
    let grid_bottom = scene.grid_bottom_pt * pt_to_px;

    // Pass 0: Worksheet background `<picture r:id="..."/>` tiled across the printable cell grid
    if let Some(ref bg_pic) = scene.background_picture {
        let tile_w_px = (bg_pic.tile_w_pt * scale_px).max(4.0);
        let tile_h_px = (bg_pic.tile_h_pt * scale_px).max(4.0);
        let grid_clip = page_clip.intersect(ClipRect {
            x: grid_x0.floor() as i32,
            y: grid_y0.floor() as i32,
            width: (grid_right - grid_x0).ceil().max(0.0) as i32,
            height: (grid_bottom - grid_y0).ceil().max(0.0) as i32,
        });
        if grid_clip.width > 0 && grid_clip.height > 0 {
            let mut ty = grid_y0;
            while ty < grid_bottom {
                let mut tx = grid_x0;
                while tx < grid_right {
                    blit_scaled_rgba_image(
                        &mut fb,
                        bg_pic.width,
                        bg_pic.height,
                        &bg_pic.rgba,
                        tx.round() as i32,
                        ty.round() as i32,
                        tile_w_px.ceil() as i32,
                        tile_h_px.ceil() as i32,
                        grid_clip,
                    );
                    tx += tile_w_px;
                }
                ty += tile_h_px;
            }
        }
    }

    // Pass 1: Cell solid fills
    for cd in &scene.cells {
        if let Some(bg) = cd.bg_argb {
            fill_rect_f64_aa(
                &mut fb,
                cd.x_pt * pt_to_px,
                cd.y_pt * pt_to_px,
                cd.w_pt * pt_to_px,
                cd.h_pt * pt_to_px,
                bg,
                page_clip,
            );
        }
    }

    // Pass 2: Optional print gridlines (suppressed inside merged spans and filled cells, pixel-snapped 1px hairline)
    if scene.show_gridlines {
        let gl_w = (0.75 * scale_px).max(1.0);
        for cd in &scene.cells {
            if cd.bg_argb.is_none() {
                let x0 = (cd.x_pt * pt_to_px).round() + 0.5;
                let y0 = (cd.y_pt * pt_to_px).round() + 0.5;
                let x1 = ((cd.x_pt + cd.w_pt) * pt_to_px).round() + 0.5;
                let y1 = ((cd.y_pt + cd.h_pt) * pt_to_px).round() + 0.5;
                stroke_line_aa(&mut fb, x0, y0, x1, y0, gl_w, 0xFF00_0000, page_clip);
                stroke_line_aa(&mut fb, x0, y1, x1, y1, gl_w, 0xFF00_0000, page_clip);
                stroke_line_aa(&mut fb, x0, y0, x0, y1, gl_w, 0xFF00_0000, page_clip);
                stroke_line_aa(&mut fb, x1, y0, x1, y1, gl_w, 0xFF00_0000, page_clip);
            }
        }
    }

    // Pass 3: Optional row/col headings (white print cells with pixel-snapped crisp black outlines & labels)
    if scene.print_headings {
        let hdr_px = (9.5 * scale_px).clamp(7.0, 22.0) as f32;
        let hdr_w = (0.75 * scale_px).max(1.0);
        let hx_raw = (scene.grid_x0_pt - scene.head_col_w_pt) * pt_to_px;
        let hy_raw = (scene.grid_y0_pt - scene.head_row_h_pt) * pt_to_px;
        let hcw = scene.head_col_w_pt * pt_to_px;
        let hrh = scene.head_row_h_pt * pt_to_px;
        let hx0 = hx_raw.round() + 0.5;
        let hx1 = (hx_raw + hcw).round() + 0.5;
        let hy0 = hy_raw.round() + 0.5;
        let hy1 = (hy_raw + hrh).round() + 0.5;
        stroke_line_aa(&mut fb, hx0, hy0, hx1, hy0, hdr_w, 0xFF00_0000, page_clip);
        stroke_line_aa(&mut fb, hx0, hy1, hx1, hy1, hdr_w, 0xFF00_0000, page_clip);
        stroke_line_aa(&mut fb, hx0, hy0, hx0, hy1, hdr_w, 0xFF00_0000, page_clip);
        stroke_line_aa(&mut fb, hx1, hy0, hx1, hy1, hdr_w, 0xFF00_0000, page_clip);
        for &(c, cx_pt, cw_pt) in &scene.col_spans_pt {
            let cx_l = cx_pt * pt_to_px;
            let cw_l = cw_pt * pt_to_px;
            let x0 = cx_l.round() + 0.5;
            let x1 = (cx_l + cw_l).round() + 0.5;
            stroke_line_aa(&mut fb, x0, hy0, x1, hy0, hdr_w, 0xFF00_0000, page_clip);
            stroke_line_aa(&mut fb, x0, hy1, x1, hy1, hdr_w, 0xFF00_0000, page_clip);
            stroke_line_aa(&mut fb, x0, hy0, x0, hy1, hdr_w, 0xFF00_0000, page_clip);
            stroke_line_aa(&mut fb, x1, hy0, x1, hy1, hdr_w, 0xFF00_0000, page_clip);
            let lbl = col_to_letters(c);
            let tw = fonts.measure_text_px(&lbl, "Liberation Sans", hdr_px, false, false) as f64;
            draw_truetype_text_clipped(
                &mut fb,
                fonts,
                &lbl,
                "Liberation Sans",
                hdr_px,
                false,
                false,
                false,
                false,
                (cx_l + (cw_l - tw) * 0.5) as f32,
                (hy_raw + hrh * 0.76) as f32,
                0xFF00_0000,
                page_clip,
            );
        }
        for &(r, ry_pt, rh_pt) in &scene.row_spans_pt {
            let ry_l = ry_pt * pt_to_px;
            let rh_l = rh_pt * pt_to_px;
            let y0 = ry_l.round() + 0.5;
            let y1 = (ry_l + rh_l).round() + 0.5;
            stroke_line_aa(&mut fb, hx0, y0, hx1, y0, hdr_w, 0xFF00_0000, page_clip);
            stroke_line_aa(&mut fb, hx0, y1, hx1, y1, hdr_w, 0xFF00_0000, page_clip);
            stroke_line_aa(&mut fb, hx0, y0, hx0, y1, hdr_w, 0xFF00_0000, page_clip);
            stroke_line_aa(&mut fb, hx1, y0, hx1, y1, hdr_w, 0xFF00_0000, page_clip);
            let lbl = format!("{}", r);
            let tw = fonts.measure_text_px(&lbl, "Liberation Sans", hdr_px, false, false) as f64;
            draw_truetype_text_clipped(
                &mut fb,
                fonts,
                &lbl,
                "Liberation Sans",
                hdr_px,
                false,
                false,
                false,
                false,
                (hx_raw + (hcw - tw) * 0.5) as f32,
                (ry_l + rh_l * 0.76) as f32,
                0xFF00_0000,
                page_clip,
            );
        }
    }

    // Pass 4: Conditional Formatting DataBars & AA IconSets
    for cd in &scene.cells {
        let x = cd.x_pt * pt_to_px;
        let y = cd.y_pt * pt_to_px;
        let w = cd.w_pt * pt_to_px;
        let h = cd.h_pt * pt_to_px;
        let cell_clip = page_clip.intersect(ClipRect {
            x: x.floor() as i32,
            y: y.floor() as i32,
            width: w.ceil() as i32,
            height: h.ceil() as i32,
        });
        if let Some(ref db) = cd.data_bar {
            let pad = 2.0 * scale_px;
            let iw = (w - 2.0 * pad).max(0.0);
            let ih = (h - 2.0 * pad).max(0.0);
            let ax = db.axis_ratio.clamp(0.0, 1.0);
            let len = db.bar_length_ratio.clamp(0.0, 1.0);
            let (s_f, e_f) = if db.is_negative {
                ((ax - len).max(0.0), ax)
            } else {
                (ax, (ax + len).min(1.0))
            };
            let bx = x + pad + s_f * iw;
            let bw = ((e_f - s_f) * iw).max(0.0);
            if bw > 0.5 {
                let fill_c = (db.fill_argb & 0x00FF_FFFF) | 0xFF00_0000;
                fill_rect_f64_aa(&mut fb, bx, y + pad, bw, ih, fill_c, cell_clip);
            }
        }
        if let Some(ref ic) = cd.icon {
            draw_cf_icon_aa(&mut fb, ic, x, y, h, scale_px, cell_clip);
        }
    }

    // Pass 5: Sparklines anchored in cells on this page
    for sp in &scene.sparklines {
        let sx = sp.x_pt * pt_to_px;
        let sy = sp.y_pt * pt_to_px;
        let sw = sp.w_pt * pt_to_px;
        let sh = sp.h_pt * pt_to_px;
        let sc = page_clip.intersect(ClipRect {
            x: sx.floor() as i32,
            y: sy.floor() as i32,
            width: sw.ceil() as i32,
            height: sh.ceil() as i32,
        });
        rasterize_sparkline_to_fb(&sp.sparkline, &mut fb, sx, sy, sw, sh, scale_px, sc);
    }

    // Pass 6: Deduplicated pixel-snapped shared borders
    for b in &scene.resolved_borders {
        draw_aa_border_edge(
            &mut fb,
            b.style,
            b.color_argb,
            b.x1_pt * pt_to_px,
            b.y1_pt * pt_to_px,
            b.x2_pt * pt_to_px,
            b.y2_pt * pt_to_px,
            b.is_horiz,
            scale_px,
            page_clip,
        );
    }

    // Pass 7: TrueType Anti-Aliased Cell Typography (with sibling overflow, wrap_text, ### overflow)
    for cd in &scene.cells {
        let x = cd.x_pt * pt_to_px;
        let y = cd.y_pt * pt_to_px;
        let w = cd.w_pt * pt_to_px;
        let h = cd.h_pt * pt_to_px;

        if !cd.display_text.is_empty() {
            let icon_inset = if cd.icon.is_some() {
                13.0 * scale_px
            } else {
                0.0
            };
            let pad_x = (1.25 + (cd.indent as f64) * 8.0) * scale_px;
            let font_px = (cd.font_pt * scale_px).clamp(5.0, 96.0) as f32;
            let clip_l = cd.clip_l_pt * pt_to_px;
            let clip_r = cd.clip_r_pt * pt_to_px;

            let text_clip = page_clip.intersect(ClipRect {
                x: clip_l.floor() as i32,
                y: y.floor() as i32,
                width: (clip_r - clip_l).ceil().max(1.0) as i32,
                height: h.ceil().max(1.0) as i32,
            });

            let avail_w = (w - pad_x * 2.0 - icon_inset).max(4.0);
            let lines: Vec<String> = if cd.wrap_text {
                wrap_text_uax14_kinsoku(
                    fonts,
                    &cd.display_text,
                    &cd.font_family,
                    font_px,
                    cd.bold,
                    cd.italic,
                    avail_w as f32,
                )
            } else if let Some((pref, suff)) = cd.display_text.split_once('\u{001F}') {
                let mut chars = suff.chars();
                let fill_ch = chars.next().unwrap_or(' ');
                let rest: String = chars.collect();
                vec![expand_accounting_fill_text(
                    fonts,
                    pref,
                    fill_ch,
                    &rest,
                    &cd.font_family,
                    font_px,
                    cd.bold,
                    cd.italic,
                    avail_w as f32,
                )]
            } else if cd.is_numeric {
                let tw = fonts.measure_text_px(
                    &cd.display_text,
                    &cd.font_family,
                    font_px,
                    cd.bold,
                    cd.italic,
                ) as f64;
                if tw > w - 2.0 * scale_px {
                    let hash_w = fonts
                        .measure_text_px("#", &cd.font_family, font_px, cd.bold, cd.italic)
                        .max(2.0) as f64;
                    let n = ((w - 3.0 * scale_px) / hash_w).floor().clamp(1.0, 32.0) as usize;
                    vec!["#".repeat(n)]
                } else {
                    vec![cd.display_text.clone()]
                }
            } else {
                vec![cd.display_text.clone()]
            };

            let line_h = (font_px as f64) * 1.18;
            let extra_lines_h = (lines.len().saturating_sub(1) as f64) * line_h;
            let ascent = (font_px as f64) * 0.78;
            let descent = (font_px as f64) * 0.22;
            let cap_h = (font_px as f64) * 0.68;
            let first_base_y = match cd.v_align {
                VAlign::Top => y + 1.5 * scale_px + ascent,
                VAlign::Center => y + (h - extra_lines_h + cap_h) * 0.5,
                VAlign::Bottom => y + h - 2.0 * scale_px - descent - extra_lines_h,
            };

            for (li, line) in lines.iter().enumerate() {
                let tw = fonts.measure_text_px(line, &cd.font_family, font_px, cd.bold, cd.italic)
                    as f64;
                let tx = match cd.h_align {
                    HAlign::Right => x + w - pad_x - tw,
                    HAlign::Center => x + icon_inset + (w - icon_inset - tw) * 0.5,
                    _ => x + pad_x + icon_inset,
                };
                let ty = first_base_y + (li as f64) * line_h;
                draw_truetype_text_clipped(
                    &mut fb,
                    fonts,
                    line,
                    &cd.font_family,
                    font_px,
                    cd.bold,
                    cd.italic,
                    cd.underline,
                    cd.strike,
                    tx as f32,
                    ty as f32,
                    cd.fg_argb,
                    text_clip,
                );
            }
        }

        if cd.has_note {
            let tri = 4.5 * scale_px;
            fill_triangle_aa(
                &mut fb,
                (x + w - tri, y),
                (x + w, y),
                (x + w, y + tri),
                0xFFDC_2626,
                page_clip,
            );
        }

        if cd.has_filter_arrow && w >= 14.0 * scale_px {
            let bs = (9.0 * scale_px).min(h - 2.0);
            let bx = x + w - bs - 1.5 * scale_px;
            let by = y + (h - bs) * 0.5;
            fill_rect_f64_aa(&mut fb, bx, by, bs, bs, 0xFFE2_E8F0, page_clip);
            fill_triangle_aa(
                &mut fb,
                (bx + bs * 0.22, by + bs * 0.35),
                (bx + bs * 0.78, by + bs * 0.35),
                (bx + bs * 0.50, by + bs * 0.72),
                0xFF33_4155,
                page_clip,
            );
        }
    }

    // Pass 8: Embedded Charts (programmatic ChartSpec + preserved OOXML charts)
    let (px0, py0, pw, ph) = scene.printable_rect_pt;
    let printable_clip = page_clip.intersect(ClipRect {
        x: (px0 * pt_to_px).floor() as i32,
        y: (py0 * pt_to_px).floor() as i32,
        width: (pw * pt_to_px).ceil().max(1.0) as i32,
        height: (ph * pt_to_px).ceil().max(1.0) as i32,
    });
    for ch in &scene.charts {
        let cx0 = ch.x_pt * pt_to_px;
        let cy0 = ch.y_pt * pt_to_px;
        let cw = ch.w_pt * pt_to_px;
        let ch_h = ch.h_pt * pt_to_px;
        match &ch.kind {
            PageSceneChartKind::Programmatic(spec) => {
                rasterize_chart_to_fb(
                    eng,
                    spec,
                    &mut fb,
                    fonts,
                    cx0,
                    cy0,
                    cw,
                    ch_h,
                    scale_px,
                    printable_clip,
                );
            }
            PageSceneChartKind::Ooxml(och) => {
                rasterize_parsed_ooxml_chart_to_fb(
                    och,
                    &mut fb,
                    fonts,
                    cx0,
                    cy0,
                    cw,
                    ch_h,
                    scale_px,
                    printable_clip,
                );
            }
        }
    }

    // Pass 8b: Anchored DrawingML Images, Shapes & Textboxes
    for item in &scene.drawings {
        let dx0 = item.x_pt * pt_to_px;
        let dy0 = item.y_pt * pt_to_px;
        let dw = item.w_pt * pt_to_px;
        let dh = item.h_pt * pt_to_px;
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
                    dx0.round() as i32,
                    dy0.round() as i32,
                    dw.round().max(1.0) as i32,
                    dh.round().max(1.0) as i32,
                    printable_clip,
                );
            }
            PageSceneDrawingKind::Shape { object } => {
                rasterize_drawing_shape(
                    object,
                    &scene.theme_palette,
                    &mut fb,
                    fonts,
                    dx0,
                    dy0,
                    dw,
                    dh,
                    scale_px,
                    printable_clip,
                );
            }
        }
    }

    // Pass 9: Print Header & Footer (Left / Center / Right sections, multi-line aware)
    let hf_px = (10.0 * pt_to_px).clamp(8.0, 24.0) as f32;
    let hf_line_h = (hf_px as f64) * 1.25;
    let margin_l_px = scene.tile.margin_left_pt * pt_to_px;
    let margin_r_px = (w_px as f64) - scene.tile.margin_right_pt * pt_to_px;
    for (sec_idx, sec_text) in scene.header_sections.iter().enumerate() {
        if sec_text.is_empty() {
            continue;
        }
        let base_y = scene.tile.header_pt * pt_to_px + (hf_px as f64) * 0.9;
        for (line_idx, line) in sec_text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let tw = fonts.measure_text_px(trimmed, "Liberation Sans", hf_px, false, false) as f64;
            let tx = match sec_idx {
                0 => margin_l_px,
                2 => (margin_r_px - tw).max(margin_l_px),
                _ => (w_px as f64 - tw) * 0.5,
            };
            let ty = base_y + (line_idx as f64) * hf_line_h;
            draw_truetype_text_clipped(
                &mut fb,
                fonts,
                trimmed,
                "Liberation Sans",
                hf_px,
                false,
                false,
                false,
                false,
                tx as f32,
                ty as f32,
                0xFF00_0000,
                page_clip,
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
        let bottom_y = (h_px as f64) - scene.tile.footer_pt * pt_to_px;
        for (line_idx, line) in lines.iter().enumerate() {
            let tw = fonts.measure_text_px(line, "Liberation Sans", hf_px, false, false) as f64;
            let tx = match sec_idx {
                0 => margin_l_px,
                2 => (margin_r_px - tw).max(margin_l_px),
                _ => (w_px as f64 - tw) * 0.5,
            };
            let ty = bottom_y - ((n_lines.saturating_sub(1 + line_idx)) as f64) * hf_line_h;
            draw_truetype_text_clipped(
                &mut fb,
                fonts,
                line,
                "Liberation Sans",
                hf_px,
                false,
                false,
                false,
                false,
                tx as f32,
                ty as f32,
                0xFF00_0000,
                page_clip,
            );
        }
    }

    fb
}

/// Renders a single planned worksheet page into a TrueType anti-aliased `RgbaFrameBuffer`.
pub fn render_sheet_page_to_fb(
    eng: &mut WorkbookEngine,
    tile: &PageLayoutTile,
    fonts: &mut FontRegistry,
    opts: &RenderPageOptions,
) -> Result<RgbaFrameBuffer, EngineError> {
    let scene = build_page_scene(eng, tile, fonts, opts)?;
    Ok(render_page_scene_to_fb(&scene, eng, fonts, opts.dpi))
}

#[allow(clippy::too_many_arguments)]
fn draw_aa_border_edge(
    fb: &mut RgbaFrameBuffer,
    style: PixelBorderStyle,
    color: u32,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    is_horiz: bool,
    scale_px: f64,
    clip: ClipRect,
) {
    let snap_solid = |fb: &mut RgbaFrameBuffer, thick_px: i32| {
        let t = thick_px.max(1);
        if is_horiz {
            let x0 = x1.min(x2).round() as i32;
            let x_end = x1.max(x2).round() as i32;
            let y0 = y1.round() as i32 - (t / 2);
            fb.fill_rect_clipped(x0, y0, (x_end - x0).max(1), t, color, clip);
        } else {
            let y0 = y1.min(y2).round() as i32;
            let y_end = y1.max(y2).round() as i32;
            let x0 = x1.round() as i32 - (t / 2);
            fb.fill_rect_clipped(x0, y0, t, (y_end - y0).max(1), color, clip);
        }
    };
    match style {
        PixelBorderStyle::Thin => {
            snap_solid(fb, (0.75 * scale_px).round().max(1.0) as i32);
        }
        PixelBorderStyle::Medium => {
            snap_solid(fb, (1.5 * scale_px).round().max(2.0) as i32);
        }
        PixelBorderStyle::Thick => {
            snap_solid(fb, (2.25 * scale_px).round().max(3.0) as i32);
        }
        PixelBorderStyle::Dashed => {
            stroke_dashed_line_aa(
                fb,
                x1,
                y1,
                x2,
                y2,
                (0.9 * scale_px).max(1.0),
                4.0 * scale_px,
                2.5 * scale_px,
                color,
                clip,
            );
        }
        PixelBorderStyle::Dotted => {
            stroke_dashed_line_aa(
                fb,
                x1,
                y1,
                x2,
                y2,
                (0.9 * scale_px).max(1.0),
                1.5 * scale_px,
                1.8 * scale_px,
                color,
                clip,
            );
        }
        PixelBorderStyle::Double => {
            let t = (0.75 * scale_px).round().max(1.0) as i32;
            let off = (1.1 * scale_px).round().max(1.0) as i32;
            if is_horiz {
                let x0 = x1.min(x2).round() as i32;
                let w = (x1.max(x2).round() as i32 - x0).max(1);
                let yc = y1.round() as i32;
                fb.fill_rect_clipped(x0, yc - off, w, t, color, clip);
                fb.fill_rect_clipped(x0, yc + off, w, t, color, clip);
            } else {
                let y0 = y1.min(y2).round() as i32;
                let h = (y1.max(y2).round() as i32 - y0).max(1);
                let xc = x1.round() as i32;
                fb.fill_rect_clipped(xc - off, y0, t, h, color, clip);
                fb.fill_rect_clipped(xc + off, y0, t, h, color, clip);
            }
        }
    }
}

fn draw_cf_icon_aa(
    fb: &mut RgbaFrameBuffer,
    icon: &ResolvedCfIcon,
    cell_x: f64,
    cell_y: f64,
    cell_h: f64,
    scale_px: f64,
    clip: ClipRect,
) {
    let r = (4.2 * scale_px).min(cell_h * 0.34).max(2.5);
    let cx = cell_x + 3.0 * scale_px + r;
    let cy = cell_y + cell_h * 0.5;
    let color = icon.accent_argb;

    match icon.icon_set {
        IconSetKind::Arrows3
        | IconSetKind::Arrows3Gray
        | IconSetKind::Arrows4
        | IconSetKind::Arrows4Gray
        | IconSetKind::Arrows5
        | IconSetKind::Arrows5Gray => {
            if icon.icon_id == 0 {
                fill_triangle_aa(
                    fb,
                    (cx, cy + r),
                    (cx - r, cy - r * 0.4),
                    (cx + r, cy - r * 0.4),
                    color,
                    clip,
                );
            } else if icon.icon_id >= 2 {
                fill_triangle_aa(
                    fb,
                    (cx, cy - r),
                    (cx - r, cy + r * 0.4),
                    (cx + r, cy + r * 0.4),
                    color,
                    clip,
                );
            } else {
                fill_triangle_aa(
                    fb,
                    (cx + r, cy),
                    (cx - r * 0.5, cy - r * 0.8),
                    (cx - r * 0.5, cy + r * 0.8),
                    color,
                    clip,
                );
            }
        }
        IconSetKind::Triangles3 => {
            if icon.icon_id == 0 {
                fill_triangle_aa(
                    fb,
                    (cx, cy + r),
                    (cx - r, cy - r * 0.6),
                    (cx + r, cy - r * 0.6),
                    color,
                    clip,
                );
            } else if icon.icon_id == 1 {
                fill_rect_f64_aa(fb, cx - r, cy - r * 0.35, r * 2.0, r * 0.7, color, clip);
            } else {
                fill_triangle_aa(
                    fb,
                    (cx, cy - r),
                    (cx - r, cy + r * 0.6),
                    (cx + r, cy + r * 0.6),
                    color,
                    clip,
                );
            }
        }
        IconSetKind::Rating4 | IconSetKind::Rating5 => {
            let bars = if icon.icon_set == IconSetKind::Rating4 {
                4
            } else {
                5
            };
            let bw = (r * 2.0 / bars as f64).max(1.2);
            for b in 0..bars {
                let bh = (r * 2.0) * ((b + 1) as f64 / bars as f64);
                let col = if b <= icon.icon_id as usize {
                    color
                } else {
                    0xFFCB_D5E1
                };
                fill_rect_f64_aa(
                    fb,
                    cx - r + (b as f64) * bw,
                    cy + r - bh,
                    (bw - 0.5).max(1.0),
                    bh,
                    col,
                    clip,
                );
            }
        }
        IconSetKind::Boxes5 => {
            let pts = [
                (cx - r, cy - r),
                (cx + r, cy - r),
                (cx + r, cy + r),
                (cx - r, cy + r),
            ];
            fill_polygon_aa(fb, &pts, color, clip);
        }
        _ => {
            fill_circle_aa(fb, cx, cy, r, color, clip);
        }
    }
}

/// Renders a worksheet to one or more print-paginated TrueType anti-aliased RGBA pages.
pub fn render_sheet_pages(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    fonts: &mut FontRegistry,
    opts: &RenderPageOptions,
) -> Result<Vec<RenderedSheetPage>, EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let tiles = plan_sheet_pages(eng, sid, opts)?;
    let mut pages = Vec::with_capacity(tiles.len());
    for tile in tiles {
        let framebuffer = render_sheet_page_to_fb(eng, &tile, fonts, opts)?;
        pages.push(RenderedSheetPage { tile, framebuffer });
    }
    Ok(pages)
}

/// Renders all visible worksheets in the workbook into a flat sequence of print pages.
pub fn render_workbook_pages(
    eng: &mut WorkbookEngine,
    fonts: &mut FontRegistry,
    opts: &RenderPageOptions,
) -> Result<Vec<RenderedSheetPage>, EngineError> {
    let count = eng.sheet_count();
    let mut all_pages = Vec::new();
    for i in 0..count {
        let sid = SheetId(i as u16);
        if let Some(sh) = eng.sheet_ref(sid) {
            if sh.visibility != xlsx6_grid::SheetVisibility::Visible {
                continue;
            }
        }
        let pages = render_sheet_pages(eng, sid, fonts, opts)?;
        all_pages.extend(pages);
    }
    if all_pages.is_empty() && count > 0 {
        let mut fallback = opts.clone();
        fallback.rect_override = Some(CellRect::single(CellAddr { row: 1, col: 1 }));
        let pages = render_sheet_pages(eng, SheetId(0), fonts, &fallback)?;
        all_pages.extend(pages);
    }
    Ok(all_pages)
}
