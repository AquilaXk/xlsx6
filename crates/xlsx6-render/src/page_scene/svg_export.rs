//! Unified SVG 1.1 backend consuming [`PageScene`].
//!
//! Renders the exact same print-page scene IR as PNG and PDF: cell fills, gridlines, headings,
//! CF DataBars & IconSets, sparklines, deduplicated shared borders, clipped & wrapped typography
//! with sibling overflow, background pictures, programmatic & preserved OOXML charts, anchored
//! DrawingML images, shapes, textboxes, and print headers/footers.

use std::f64::consts::PI;
use std::fmt::Write;

use xlsx6_edit::sparklines_charts::{
    ChartKind, ChartSpec, EvaluatedSparkline, LegendPlacement, SparklineKind,
};
use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};
use xlsx6_grid::{
    argb_to_rgb_hex, col_to_letters, CellAddr, CellRect, CellValue, HAlign, IconSetKind,
    ResolvedCfIcon, SheetId, VAlign,
};
use xlsx6_ooxml::base64_encode;

use super::{build_page_scene, PageScene, PageSceneChartKind, PageSceneDrawingKind};
use crate::chart_renderer::{ParsedOoxmlChart, DEFAULT_CHART_PALETTE};
use crate::ooxml_drawing_io::{DrawingObjectKind, PresetGeometry, EMU_PER_PT};
use crate::pixel_rasterizer::{encode_rgba_to_png, PixelBorderStyle};
use crate::sheet_renderer::{plan_sheet_pages, RenderPageOptions};
use crate::ttf_engine::FontRegistry;
use crate::ttf_shaping::{expand_accounting_fill_text, wrap_text_uax14_kinsoku};

fn escape_svg(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn png_data_uri(width: u32, height: u32, rgba: &[u8]) -> String {
    let png = encode_rgba_to_png(width, height, rgba);
    format!("data:image/png;base64,{}", base64_encode(&png))
}

/// Renders a unified [`PageScene`] into a standalone SVG 1.1 document (96-DPI pixel coordinate
/// space `pt * 96 / 72` matching `xlsx6 render --dpi 96` and PDF point layout).
pub fn render_page_scene_to_svg(
    scene: &PageScene,
    eng: &WorkbookEngine,
    fonts: &FontRegistry,
) -> String {
    let pt_to_px = 96.0 / 72.0;
    let w_px = scene.tile.page_width_pt * pt_to_px;
    let h_px = scene.tile.page_height_pt * pt_to_px;
    let scale_px = scene.tile.scale * pt_to_px;

    let mut svg = String::with_capacity(scene.cells.len() * 220 + 2048);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.2}\" height=\"{:.2}\" viewBox=\"0 0 {:.2} {:.2}\">",
        w_px, h_px, w_px, h_px
    );
    let _ = writeln!(
        svg,
        "  <rect x=\"0\" y=\"0\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#FFFFFF\"/>",
        w_px, h_px
    );

    // `<defs>`: printable clip, grid clip, background pattern, and per-cell text clip paths
    svg.push_str("  <defs>\n");
    let (px0, py0, pw, ph) = scene.printable_rect_pt;
    let _ = writeln!(
        svg,
        "    <clipPath id=\"printable_clip\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/></clipPath>",
        px0 * pt_to_px,
        py0 * pt_to_px,
        pw * pt_to_px,
        ph * pt_to_px
    );
    let _ = writeln!(
        svg,
        "    <clipPath id=\"grid_clip\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/></clipPath>",
        scene.grid_x0_pt * pt_to_px,
        scene.grid_y0_pt * pt_to_px,
        (scene.grid_right_pt - scene.grid_x0_pt).max(0.0) * pt_to_px,
        (scene.grid_bottom_pt - scene.grid_y0_pt).max(0.0) * pt_to_px
    );
    if let Some(ref bg) = scene.background_picture {
        let tw = (bg.tile_w_pt * scale_px).max(4.0);
        let th = (bg.tile_h_pt * scale_px).max(4.0);
        let uri = png_data_uri(bg.width, bg.height, &bg.rgba);
        let _ = writeln!(
            svg,
            "    <pattern id=\"sheet_bg_pat\" patternUnits=\"userSpaceOnUse\" x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"><image href=\"{}\" width=\"{:.2}\" height=\"{:.2}\" preserveAspectRatio=\"none\"/></pattern>",
            scene.grid_x0_pt * pt_to_px,
            scene.grid_y0_pt * pt_to_px,
            tw,
            th,
            uri,
            tw,
            th
        );
    }
    for (idx, cd) in scene.cells.iter().enumerate() {
        if !cd.display_text.is_empty() || cd.data_bar.is_some() || cd.icon.is_some() {
            let _ = writeln!(
                svg,
                "    <clipPath id=\"clip_{}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/></clipPath>",
                idx,
                cd.clip_l_pt * pt_to_px,
                cd.y_pt * pt_to_px,
                (cd.clip_r_pt - cd.clip_l_pt).max(1.0) * pt_to_px,
                cd.h_pt.max(1.0) * pt_to_px
            );
        }
    }
    svg.push_str("  </defs>\n");

    // Pass 0: Worksheet background picture tiled across printable grid
    if scene.background_picture.is_some() {
        let _ = writeln!(
            svg,
            "  <rect clip-path=\"url(#grid_clip)\" x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"url(#sheet_bg_pat)\"/>",
            scene.grid_x0_pt * pt_to_px,
            scene.grid_y0_pt * pt_to_px,
            (scene.grid_right_pt - scene.grid_x0_pt).max(0.0) * pt_to_px,
            (scene.grid_bottom_pt - scene.grid_y0_pt).max(0.0) * pt_to_px
        );
    }

    // Pass 1: Cell solid fills
    for cd in &scene.cells {
        if let Some(bg) = cd.bg_argb {
            let _ = writeln!(
                svg,
                "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                cd.x_pt * pt_to_px,
                cd.y_pt * pt_to_px,
                cd.w_pt * pt_to_px,
                cd.h_pt * pt_to_px,
                argb_to_rgb_hex(bg)
            );
        }
    }

    // Pass 2: Optional print gridlines (suppressed inside filled cells & merged spans)
    if scene.show_gridlines {
        let gl_w = (0.5 * scale_px).max(0.75);
        for cd in &scene.cells {
            if cd.bg_argb.is_none() {
                let _ = writeln!(
                    svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#000000\" stroke-width=\"{:.2}\"/>",
                    cd.x_pt * pt_to_px,
                    cd.y_pt * pt_to_px,
                    cd.w_pt * pt_to_px,
                    cd.h_pt * pt_to_px,
                    gl_w
                );
            }
        }
    }

    // Pass 3: Optional A/B/C and 1/2/3 row/column headings
    if scene.print_headings {
        let hdr_px = (9.5 * scale_px).clamp(7.0, 22.0);
        let hx = (scene.grid_x0_pt - scene.head_col_w_pt) * pt_to_px;
        let hy = (scene.grid_y0_pt - scene.head_row_h_pt) * pt_to_px;
        let hcw = scene.head_col_w_pt * pt_to_px;
        let hrh = scene.head_row_h_pt * pt_to_px;
        let _ = writeln!(
            svg,
            "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#000000\" stroke-width=\"0.75\"/>",
            hx, hy, hcw, hrh
        );
        for &(c, cx_pt, cw_pt) in &scene.col_spans_pt {
            let x = cx_pt * pt_to_px;
            let w = cw_pt * pt_to_px;
            let _ = writeln!(
                svg,
                "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#000000\" stroke-width=\"0.75\"/>",
                x, hy, w, hrh
            );
            let _ = writeln!(
                svg,
                "  <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#000000\" text-anchor=\"middle\">{}</text>",
                x + w * 0.5,
                hy + hrh * 0.76,
                hdr_px,
                escape_svg(&col_to_letters(c))
            );
        }
        for &(r, ry_pt, rh_pt) in &scene.row_spans_pt {
            let y = ry_pt * pt_to_px;
            let h = rh_pt * pt_to_px;
            let _ = writeln!(
                svg,
                "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#000000\" stroke-width=\"0.75\"/>",
                hx, y, hcw, h
            );
            let _ = writeln!(
                svg,
                "  <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#000000\" text-anchor=\"middle\">{}</text>",
                hx + hcw * 0.5,
                y + h * 0.76,
                hdr_px,
                r
            );
        }
    }

    // Pass 4: Conditional Formatting DataBars & IconSets
    for cd in &scene.cells {
        let x = cd.x_pt * pt_to_px;
        let y = cd.y_pt * pt_to_px;
        let w = cd.w_pt * pt_to_px;
        let h = cd.h_pt * pt_to_px;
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
            if bw > 0.5 && ih > 0.5 {
                let _ = writeln!(
                    svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                    bx,
                    y + pad,
                    bw,
                    ih,
                    argb_to_rgb_hex(db.fill_argb)
                );
            }
        }
        if let Some(ref ic) = cd.icon {
            emit_svg_cf_icon(&mut svg, ic, x, y, h, scale_px);
        }
    }

    // Pass 5: Sparklines
    for sp in &scene.sparklines {
        emit_svg_sparkline(
            &mut svg,
            &sp.sparkline,
            sp.x_pt * pt_to_px,
            sp.y_pt * pt_to_px,
            sp.w_pt * pt_to_px,
            sp.h_pt * pt_to_px,
            scale_px,
        );
    }

    // Pass 6: Deduplicated resolved shared borders
    for b in &scene.resolved_borders {
        let hex = argb_to_rgb_hex(b.color_argb);
        let x1 = b.x1_pt * pt_to_px;
        let y1 = b.y1_pt * pt_to_px;
        let x2 = b.x2_pt * pt_to_px;
        let y2 = b.y2_pt * pt_to_px;
        match b.style {
            PixelBorderStyle::Double => {
                let w = (0.75 * scale_px).max(0.9);
                let off = (1.1 * scale_px).max(1.0);
                if b.is_horiz {
                    let _ = writeln!(
                        svg,
                        "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"{:.2}\"/>",
                        x1, y1 - off, x2, y2 - off, hex, w
                    );
                    let _ = writeln!(
                        svg,
                        "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"{:.2}\"/>",
                        x1, y1 + off, x2, y2 + off, hex, w
                    );
                } else {
                    let _ = writeln!(
                        svg,
                        "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"{:.2}\"/>",
                        x1 - off, y1, x2 - off, y2, hex, w
                    );
                    let _ = writeln!(
                        svg,
                        "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"{:.2}\"/>",
                        x1 + off, y1, x2 + off, y2, hex, w
                    );
                }
            }
            other => {
                let (sw, dash) = match other {
                    PixelBorderStyle::Thin => ((0.75 * scale_px).max(1.0), ""),
                    PixelBorderStyle::Medium => ((1.5 * scale_px).max(1.5), ""),
                    PixelBorderStyle::Thick => ((2.25 * scale_px).max(2.0), ""),
                    PixelBorderStyle::Dashed => {
                        ((0.9 * scale_px).max(1.0), " stroke-dasharray=\"4,2.5\"")
                    }
                    PixelBorderStyle::Dotted => {
                        ((0.9 * scale_px).max(1.0), " stroke-dasharray=\"1.5,1.8\"")
                    }
                    PixelBorderStyle::Double => unreachable!(),
                };
                let _ = writeln!(
                    svg,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{}\" stroke-width=\"{:.2}\"{}/>",
                    x1, y1, x2, y2, hex, sw, dash
                );
            }
        }
    }

    // Pass 7: Cell typography, note triangles, and AutoFilter chevrons
    for (idx, cd) in scene.cells.iter().enumerate() {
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

            let (tx, anchor) = match cd.h_align {
                HAlign::Right => (x + w - pad_x, "end"),
                HAlign::Center => (x + icon_inset + (w - icon_inset) * 0.5, "middle"),
                _ => (x + pad_x + icon_inset, "start"),
            };

            let mut attrs = String::new();
            if cd.bold {
                attrs.push_str(" font-weight=\"bold\"");
            }
            if cd.italic {
                attrs.push_str(" font-style=\"italic\"");
            }
            if cd.underline && cd.strike {
                attrs.push_str(" text-decoration=\"underline line-through\"");
            } else if cd.underline {
                attrs.push_str(" text-decoration=\"underline\"");
            } else if cd.strike {
                attrs.push_str(" text-decoration=\"line-through\"");
            }

            let fg_hex = argb_to_rgb_hex(cd.fg_argb);
            for (li, line) in lines.iter().enumerate() {
                let ty = first_base_y + (li as f64) * line_h;
                let _ = writeln!(
                    svg,
                    "  <text clip-path=\"url(#clip_{})\" x=\"{:.2}\" y=\"{:.2}\" font-family=\"{},sans-serif\" font-size=\"{:.2}\" fill=\"#{}\" text-anchor=\"{}\"{}>{}</text>",
                    idx,
                    tx,
                    ty,
                    escape_svg(&cd.font_family),
                    font_px,
                    fg_hex,
                    anchor,
                    attrs,
                    escape_svg(line)
                );
            }
        }

        if cd.has_note {
            let tri = 4.5 * scale_px;
            let _ = writeln!(
                svg,
                "  <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#DC2626\"/>",
                x + w - tri,
                y,
                x + w,
                y,
                x + w,
                y + tri
            );
        }

        if cd.has_filter_arrow && w >= 14.0 * scale_px {
            let bs = (9.0 * scale_px).min(h - 2.0);
            let bx = x + w - bs - 1.5 * scale_px;
            let by = y + (h - bs) * 0.5;
            let _ = writeln!(
                svg,
                "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#E2E8F0\"/>",
                bx, by, bs, bs
            );
            let _ = writeln!(
                svg,
                "  <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#334155\"/>",
                bx + bs * 0.22,
                by + bs * 0.35,
                bx + bs * 0.78,
                by + bs * 0.35,
                bx + bs * 0.50,
                by + bs * 0.72
            );
        }
    }

    // Pass 8: Embedded Programmatic & Preserved OOXML Charts (native SVG vector primitives)
    if !scene.charts.is_empty() {
        svg.push_str("  <g class=\"xlsx6-charts\" clip-path=\"url(#printable_clip)\">\n");
        for ch in &scene.charts {
            let cx = ch.x_pt * pt_to_px;
            let cy = ch.y_pt * pt_to_px;
            let cw = ch.w_pt * pt_to_px;
            let ch_h = ch.h_pt * pt_to_px;
            match &ch.kind {
                PageSceneChartKind::Programmatic(spec) => {
                    emit_svg_programmatic_chart(&mut svg, eng, spec, cx, cy, cw, ch_h, scale_px);
                }
                PageSceneChartKind::Ooxml(och) => {
                    emit_svg_ooxml_chart(&mut svg, och, cx, cy, cw, ch_h, scale_px);
                }
            }
        }
        svg.push_str("  </g>\n");
    }

    // Pass 8b: Anchored DrawingML Images, Shapes & Textboxes
    if !scene.drawings.is_empty() {
        svg.push_str("  <g class=\"xlsx6-drawings\" clip-path=\"url(#printable_clip)\">\n");
        for dr in &scene.drawings {
            let dx = dr.x_pt * pt_to_px;
            let dy = dr.y_pt * pt_to_px;
            let dw = dr.w_pt * pt_to_px;
            let dh = dr.h_pt * pt_to_px;
            match &dr.kind {
                PageSceneDrawingKind::Picture {
                    name,
                    width,
                    height,
                    rgba,
                } => {
                    let uri = png_data_uri(*width, *height, rgba);
                    let _ = writeln!(
                        svg,
                        "    <image class=\"xlsx6-picture\" data-name=\"{}\" x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" href=\"{}\" preserveAspectRatio=\"none\"/>",
                        escape_svg(name),
                        dx,
                        dy,
                        dw.max(1.0),
                        dh.max(1.0),
                        uri
                    );
                }
                PageSceneDrawingKind::Shape { object } => {
                    emit_svg_drawing_shape(
                        &mut svg,
                        object,
                        &scene.theme_palette,
                        dx,
                        dy,
                        dw,
                        dh,
                        scale_px,
                    );
                }
            }
        }
        svg.push_str("  </g>\n");
    }

    // Pass 9: Print Header & Footer (Left / Center / Right sections, multi-line aware)
    let hf_px = (10.0 * pt_to_px).clamp(8.0, 24.0);
    let hf_line_h = hf_px * 1.25;
    let margin_l_px = scene.tile.margin_left_pt * pt_to_px;
    let margin_r_px = w_px - scene.tile.margin_right_pt * pt_to_px;
    for (sec_idx, sec_text) in scene.header_sections.iter().enumerate() {
        if sec_text.is_empty() {
            continue;
        }
        let (x_pos, anchor) = match sec_idx {
            0 => (margin_l_px, "start"),
            2 => (margin_r_px, "end"),
            _ => (w_px * 0.5, "middle"),
        };
        let base_y = scene.tile.header_pt * pt_to_px + hf_px * 0.9;
        for (line_idx, line) in sec_text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let _ = writeln!(
                svg,
                "  <text class=\"xlsx6-header\" x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#000000\" text-anchor=\"{}\">{}</text>",
                x_pos,
                base_y + (line_idx as f64) * hf_line_h,
                hf_px,
                anchor,
                escape_svg(trimmed)
            );
        }
    }
    for (sec_idx, sec_text) in scene.footer_sections.iter().enumerate() {
        if sec_text.is_empty() {
            continue;
        }
        let (x_pos, anchor) = match sec_idx {
            0 => (margin_l_px, "start"),
            2 => (margin_r_px, "end"),
            _ => (w_px * 0.5, "middle"),
        };
        let lines: Vec<&str> = sec_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let n_lines = lines.len();
        let bottom_y = h_px - scene.tile.footer_pt * pt_to_px;
        for (line_idx, line) in lines.iter().enumerate() {
            let _ = writeln!(
                svg,
                "  <text class=\"xlsx6-footer\" x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#000000\" text-anchor=\"{}\">{}</text>",
                x_pos,
                bottom_y - ((n_lines.saturating_sub(1 + line_idx)) as f64) * hf_line_h,
                hf_px,
                anchor,
                escape_svg(line)
            );
        }
    }

    svg.push_str("</svg>\n");
    svg
}

fn emit_svg_cf_icon(
    svg: &mut String,
    icon: &ResolvedCfIcon,
    cell_x: f64,
    cell_y: f64,
    cell_h: f64,
    scale_px: f64,
) {
    let r = (4.2 * scale_px).min(cell_h * 0.34).max(2.5);
    let cx = cell_x + 3.0 * scale_px + r;
    let cy = cell_y + cell_h * 0.5;
    let hex = argb_to_rgb_hex(icon.accent_argb);

    match icon.icon_set {
        IconSetKind::Arrows3
        | IconSetKind::Arrows3Gray
        | IconSetKind::Arrows4
        | IconSetKind::Arrows4Gray
        | IconSetKind::Arrows5
        | IconSetKind::Arrows5Gray => {
            if icon.icon_id == 0 {
                let _ = writeln!(
                    svg,
                    "  <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#{}\"/>",
                    cx,
                    cy + r,
                    cx - r,
                    cy - r * 0.4,
                    cx + r,
                    cy - r * 0.4,
                    hex
                );
            } else if icon.icon_id >= 2 {
                let _ = writeln!(
                    svg,
                    "  <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#{}\"/>",
                    cx,
                    cy - r,
                    cx - r,
                    cy + r * 0.4,
                    cx + r,
                    cy + r * 0.4,
                    hex
                );
            } else {
                let _ = writeln!(
                    svg,
                    "  <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#{}\"/>",
                    cx + r,
                    cy,
                    cx - r * 0.5,
                    cy - r * 0.8,
                    cx - r * 0.5,
                    cy + r * 0.8,
                    hex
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
                    hex.as_str()
                } else {
                    "CBD5E1"
                };
                let _ = writeln!(
                    svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                    cx - r + (b as f64) * bw,
                    cy + r - bh,
                    (bw - 0.5).max(1.0),
                    bh,
                    col
                );
            }
        }
        IconSetKind::Boxes5 => {
            let _ = writeln!(
                svg,
                "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                cx - r,
                cy - r,
                r * 2.0,
                r * 2.0,
                hex
            );
        }
        _ => {
            let _ = writeln!(
                svg,
                "  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"#{}\"/>",
                cx, cy, r, hex
            );
        }
    }
}

fn emit_svg_sparkline(
    svg: &mut String,
    sp: &EvaluatedSparkline,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale_px: f64,
) {
    if sp.points.is_empty() || w < 4.0 || h < 4.0 {
        return;
    }
    let pad = 2.0 * scale_px;
    let pw = (w - 2.0 * pad).max(2.0);
    let ph = (h - 2.0 * pad).max(2.0);
    let min_v = sp.y_min.min(0.0);
    let max_v = sp.y_max.max(0.0);
    let span = (max_v - min_v).abs().max(1e-9);
    let n = sp.points.len();
    match sp.kind {
        SparklineKind::Line => {
            let mut pts = String::new();
            let mut stroke_argb = 0xFF37_6092u32;
            for pt in &sp.points {
                if let Some(v) = pt.value {
                    stroke_argb = pt.color_argb;
                    let px = x + pad + pt.x_norm * pw;
                    let py = y + pad + ph - ((v - min_v) / span).clamp(0.0, 1.0) * ph;
                    let _ = write!(pts, "{:.2},{:.2} ", px, py);
                }
            }
            if !pts.is_empty() {
                let _ = writeln!(
                    svg,
                    "  <polyline class=\"xlsx6-sparkline\" fill=\"none\" stroke=\"#{}\" stroke-width=\"{:.2}\" points=\"{}\"/>",
                    argb_to_rgb_hex(stroke_argb),
                    (1.2 * scale_px).max(1.0),
                    pts.trim_end()
                );
            }
        }
        SparklineKind::Column | SparklineKind::WinLoss => {
            let bw = (pw / n as f64 * 0.72).max(1.5);
            let step = pw / n as f64;
            let zero_y = if sp.kind == SparklineKind::WinLoss {
                y + pad + ph * 0.5
            } else {
                y + pad + ph - sp.zero_y_norm.clamp(0.0, 1.0) * ph
            };
            for (i, pt) in sp.points.iter().enumerate() {
                if let Some(v) = pt.value {
                    let bx = x + pad + (i as f64) * step + (step - bw) * 0.5;
                    let col = argb_to_rgb_hex(pt.color_argb);
                    let (by, bh) = if sp.kind == SparklineKind::WinLoss {
                        if v >= 0.0 {
                            (y + pad, ph * 0.45)
                        } else {
                            (zero_y, ph * 0.45)
                        }
                    } else {
                        let vy = y + pad + ph - ((v - min_v) / span).clamp(0.0, 1.0) * ph;
                        let top = vy.min(zero_y);
                        let bot = vy.max(zero_y);
                        (top, (bot - top).max(1.0))
                    };
                    let _ = writeln!(
                        svg,
                        "  <rect class=\"xlsx6-sparkline\" x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                        bx, by, bw, bh, col
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_svg_drawing_shape(
    svg: &mut String,
    object: &DrawingObjectKind,
    theme: &xlsx6_grid::ThemePalette,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale_px: f64,
) {
    let DrawingObjectKind::Shape {
        name,
        prst_geom,
        fill_color,
        stroke_color,
        stroke_width_emu,
        text,
        text_color,
    } = object
    else {
        return;
    };
    let fill_attr = match fill_color.as_ref().map(|c| c.resolve_argb(theme)) {
        Some(argb) => format!("#{}", argb_to_rgb_hex(argb)),
        None => "none".to_owned(),
    };
    let stroke_attr = match stroke_color.as_ref().map(|c| c.resolve_argb(theme)) {
        Some(argb) => format!("#{}", argb_to_rgb_hex(argb)),
        None => "none".to_owned(),
    };
    let stroke_w = ((*stroke_width_emu as f64) / EMU_PER_PT * scale_px).max(1.0);
    let _ = writeln!(
        svg,
        "    <g class=\"xlsx6-shape\" data-name=\"{}\">",
        escape_svg(name)
    );
    match prst_geom {
        PresetGeometry::Rect => {
            let _ = writeln!(
                svg,
                "      <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                x, y, w, h, fill_attr, stroke_attr, stroke_w
            );
        }
        PresetGeometry::RoundRect => {
            let r = (w.min(h) * 0.14).clamp(2.0, 14.0 * scale_px);
            let _ = writeln!(
                svg,
                "      <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                x, y, w, h, r, r, fill_attr, stroke_attr, stroke_w
            );
        }
        PresetGeometry::Ellipse => {
            let _ = writeln!(
                svg,
                "      <ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                x + w * 0.5,
                y + h * 0.5,
                w * 0.5,
                h * 0.5,
                fill_attr,
                stroke_attr,
                stroke_w
            );
        }
        PresetGeometry::Triangle => {
            let _ = writeln!(
                svg,
                "      <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                x + w * 0.5,
                y,
                x + w,
                y + h,
                x,
                y + h,
                fill_attr,
                stroke_attr,
                stroke_w
            );
        }
        PresetGeometry::Diamond => {
            let _ = writeln!(
                svg,
                "      <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                x + w * 0.5,
                y,
                x + w,
                y + h * 0.5,
                x + w * 0.5,
                y + h,
                x,
                y + h * 0.5,
                fill_attr,
                stroke_attr,
                stroke_w
            );
        }
        PresetGeometry::RightArrow => {
            let _ = writeln!(
                svg,
                "      <polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                x,
                y + h * 0.25,
                x + w * 0.62,
                y + h * 0.25,
                x + w * 0.62,
                y,
                x + w,
                y + h * 0.5,
                x + w * 0.62,
                y + h,
                x + w * 0.62,
                y + h * 0.75,
                x,
                y + h * 0.75,
                fill_attr,
                stroke_attr,
                stroke_w
            );
        }
        PresetGeometry::Line => {
            let lc = if stroke_attr == "none" {
                "#334155"
            } else {
                stroke_attr.as_str()
            };
            let _ = writeln!(
                svg,
                "      <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                x, y, x + w, y + h, lc, stroke_w
            );
        }
    }
    if !text.trim().is_empty() {
        let fg_argb = text_color
            .as_ref()
            .map(|c| c.resolve_argb(theme))
            .unwrap_or(0xFF0F_172A);
        let font_px = (10.0 * scale_px).clamp(7.0, 22.0);
        let lines: Vec<&str> = text.lines().collect();
        let line_h = font_px * 1.2;
        let start_y =
            y + (h - (lines.len().saturating_sub(1) as f64) * line_h + font_px * 0.68) * 0.5;
        for (li, line) in lines.iter().enumerate() {
            let _ = writeln!(
                svg,
                "      <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#{}\" text-anchor=\"middle\">{}</text>",
                x + w * 0.5,
                start_y + (li as f64) * line_h,
                font_px,
                argb_to_rgb_hex(fg_argb),
                escape_svg(line)
            );
        }
    }
    svg.push_str("    </g>\n");
}

fn read_numeric_rect(eng: &WorkbookEngine, sid: SheetId, rect: CellRect) -> Vec<f64> {
    let mut vals = Vec::new();
    for r in rect.min_row..=rect.max_row {
        for c in rect.min_col..=rect.max_col {
            if let Ok(CellValue::Number(n)) = eng.get(sid, CellAddr { row: r, col: c }) {
                if n.is_finite() {
                    vals.push(n);
                }
            }
        }
    }
    vals
}

fn read_label_rect(eng: &WorkbookEngine, sid: SheetId, rect: CellRect) -> Vec<String> {
    let mut out = Vec::new();
    for r in rect.min_row..=rect.max_row {
        for c in rect.min_col..=rect.max_col {
            let s = match eng
                .get(sid, CellAddr { row: r, col: c })
                .unwrap_or(CellValue::Blank)
            {
                CellValue::Text(t) => t,
                CellValue::Number(n) => format!("{:.0}", n),
                CellValue::Bool(b) => if b { "TRUE" } else { "FALSE" }.to_owned(),
                _ => String::new(),
            };
            out.push(s);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_svg_chart_frame_and_series(
    svg: &mut String,
    id_attr: &str,
    title: Option<&str>,
    is_pie: bool,
    is_doughnut: bool,
    is_line: bool,
    is_area: bool,
    is_horiz_bar: bool,
    show_legend: bool,
    categories: &[String],
    series: &[(String, Vec<f64>, u32)],
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale_px: f64,
) {
    if w < 30.0 || h < 20.0 {
        return;
    }
    let _ = writeln!(
        svg,
        "    <g class=\"xlsx6-chart\" data-chart-id=\"{}\">",
        escape_svg(id_attr)
    );
    let _ = writeln!(
        svg,
        "      <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#FFFFFF\" stroke=\"#D9D9D9\" stroke-width=\"{:.2}\"/>",
        x,
        y,
        w,
        h,
        (1.0 * scale_px).max(1.0)
    );

    let title_px = (12.0 * scale_px).clamp(9.0, 24.0);
    let label_px = (9.0 * scale_px).clamp(7.0, 16.0);
    let mut top_pad = 12.0 * scale_px;
    if let Some(t) = title {
        if !t.is_empty() {
            let _ = writeln!(
                svg,
                "      <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" font-weight=\"bold\" fill=\"#262626\" text-anchor=\"middle\">{}</text>",
                x + w * 0.5,
                y + 6.0 * scale_px + title_px,
                title_px,
                escape_svg(t)
            );
            top_pad = 14.0 * scale_px + title_px * 1.35;
        }
    }
    let legend_h = if show_legend && !series.is_empty() {
        18.0 * scale_px
    } else {
        0.0
    };
    let left_pad = if is_pie || is_doughnut {
        14.0 * scale_px
    } else {
        42.0 * scale_px
    };
    let right_pad = 14.0 * scale_px;
    let bottom_pad = if is_pie || is_doughnut {
        10.0 * scale_px + legend_h
    } else {
        22.0 * scale_px + legend_h
    };
    let plot_x = x + left_pad;
    let plot_y = y + top_pad;
    let plot_w = (w - left_pad - right_pad).max(16.0);
    let plot_h = (h - top_pad - bottom_pad).max(16.0);

    if is_pie || is_doughnut {
        let cx = plot_x + plot_w * 0.5;
        let cy = plot_y + plot_h * 0.5;
        let outer_r = (plot_w.min(plot_h) * 0.44).max(8.0);
        let inner_r = if is_doughnut { outer_r * 0.52 } else { 0.0 };
        if let Some((_, vals, _)) = series.first() {
            let total: f64 = vals.iter().map(|v| v.max(0.0)).sum();
            if total > 0.0 {
                let mut angle = -PI * 0.5;
                for (idx, &v) in vals.iter().enumerate() {
                    let frac = v.max(0.0) / total;
                    if frac <= 1e-6 {
                        continue;
                    }
                    let sweep = (frac * 2.0 * PI).min(2.0 * PI - 1e-4);
                    let a1 = angle;
                    let a2 = angle + sweep;
                    let large = if sweep > PI { 1 } else { 0 };
                    let col = DEFAULT_CHART_PALETTE[idx % DEFAULT_CHART_PALETTE.len()];
                    let ox1 = cx + outer_r * a1.cos();
                    let oy1 = cy + outer_r * a1.sin();
                    let ox2 = cx + outer_r * a2.cos();
                    let oy2 = cy + outer_r * a2.sin();
                    let d = if inner_r > 0.5 {
                        let ix1 = cx + inner_r * a2.cos();
                        let iy1 = cy + inner_r * a2.sin();
                        let ix2 = cx + inner_r * a1.cos();
                        let iy2 = cy + inner_r * a1.sin();
                        format!(
                            "M {:.2} {:.2} A {:.2} {:.2} 0 {} 1 {:.2} {:.2} L {:.2} {:.2} A {:.2} {:.2} 0 {} 0 {:.2} {:.2} Z",
                            ox1, oy1, outer_r, outer_r, large, ox2, oy2, ix1, iy1, inner_r, inner_r, large, ix2, iy2
                        )
                    } else {
                        format!(
                            "M {:.2} {:.2} L {:.2} {:.2} A {:.2} {:.2} 0 {} 1 {:.2} {:.2} Z",
                            cx, cy, ox1, oy1, outer_r, outer_r, large, ox2, oy2
                        )
                    };
                    let _ = writeln!(
                        svg,
                        "      <path d=\"{}\" fill=\"#{}\" stroke=\"#FFFFFF\" stroke-width=\"1.0\"/>",
                        d,
                        argb_to_rgb_hex(col)
                    );
                    angle += sweep;
                }
            }
        }
    } else {
        let mut min_v = 0.0f64;
        let mut max_v = 1.0f64;
        for (_, vals, _) in series {
            for &v in vals {
                if v.is_finite() {
                    min_v = min_v.min(v);
                    max_v = max_v.max(v);
                }
            }
        }
        let span = (max_v - min_v).max(1e-9);
        let max_pts = series.iter().map(|s| s.1.len()).max().unwrap_or(0).max(1);

        // Plot gridlines
        for step in 0..=4 {
            let frac = step as f64 / 4.0;
            let gy = plot_y + plot_h * (1.0 - frac);
            let _ = writeln!(
                svg,
                "      <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#E5E7EB\" stroke-width=\"0.8\"/>",
                plot_x, gy, plot_x + plot_w, gy
            );
            let tick_val = min_v + span * frac;
            let _ = writeln!(
                svg,
                "      <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#64748B\" text-anchor=\"end\">{:.0}</text>",
                plot_x - 4.0 * scale_px,
                gy + label_px * 0.35,
                label_px,
                tick_val
            );
        }

        let n_ser = series.len().max(1);
        if is_line || is_area {
            for (_, vals, color) in series {
                let mut pts = String::new();
                for (i, &v) in vals.iter().enumerate() {
                    let px = plot_x + (i as f64 + 0.5) * (plot_w / max_pts as f64);
                    let py = plot_y + plot_h * (1.0 - (v - min_v) / span);
                    let _ = write!(pts, "{:.2},{:.2} ", px, py);
                }
                if !pts.is_empty() {
                    let hex = argb_to_rgb_hex(*color);
                    if is_area {
                        let first_x = plot_x + 0.5 * (plot_w / max_pts as f64);
                        let last_x = plot_x
                            + (vals.len().saturating_sub(1) as f64 + 0.5)
                                * (plot_w / max_pts as f64);
                        let base_y = plot_y + plot_h;
                        let _ = writeln!(
                            svg,
                            "      <polygon points=\"{:.2},{:.2} {}{:.2},{:.2}\" fill=\"#{}\" fill-opacity=\"0.30\"/>",
                            first_x, base_y, pts, last_x, base_y, hex
                        );
                    }
                    let _ = writeln!(
                        svg,
                        "      <polyline fill=\"none\" stroke=\"#{}\" stroke-width=\"{:.2}\" points=\"{}\"/>",
                        hex,
                        (1.8 * scale_px).max(1.2),
                        pts.trim_end()
                    );
                }
            }
        } else if is_horiz_bar {
            let grp_h = plot_h / max_pts as f64;
            let bar_h = (grp_h * 0.72 / n_ser as f64).max(2.0);
            for (si, (_, vals, color)) in series.iter().enumerate() {
                let hex = argb_to_rgb_hex(*color);
                for (pi, &v) in vals.iter().enumerate() {
                    let frac = ((v - min_v) / span).clamp(0.0, 1.0);
                    let bw = (frac * plot_w).max(1.0);
                    let by = plot_y + (pi as f64) * grp_h + grp_h * 0.14 + (si as f64) * bar_h;
                    let _ = writeln!(
                        svg,
                        "      <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                        plot_x, by, bw, bar_h * 0.9, hex
                    );
                }
            }
        } else {
            let grp_w = plot_w / max_pts as f64;
            let bar_w = (grp_w * 0.72 / n_ser as f64).max(2.0);
            let zero_y = plot_y + plot_h * (1.0 - (0.0 - min_v).clamp(0.0, span) / span);
            for (si, (_, vals, color)) in series.iter().enumerate() {
                let hex = argb_to_rgb_hex(*color);
                for (pi, &v) in vals.iter().enumerate() {
                    let vy = plot_y + plot_h * (1.0 - (v - min_v) / span);
                    let top = vy.min(zero_y);
                    let bh = (vy - zero_y).abs().max(1.0);
                    let bx = plot_x + (pi as f64) * grp_w + grp_w * 0.14 + (si as f64) * bar_w;
                    let _ = writeln!(
                        svg,
                        "      <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                        bx, top, bar_w * 0.9, bh, hex
                    );
                }
            }
        }

        // Category axis labels
        for (i, cat) in categories.iter().take(max_pts).enumerate() {
            if !cat.is_empty() {
                let lx = plot_x + (i as f64 + 0.5) * (plot_w / max_pts as f64);
                let _ = writeln!(
                    svg,
                    "      <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#475569\" text-anchor=\"middle\">{}</text>",
                    lx,
                    plot_y + plot_h + label_px + 3.0 * scale_px,
                    label_px,
                    escape_svg(cat)
                );
            }
        }
    }

    if show_legend && !series.is_empty() {
        let ly = y + h - 8.0 * scale_px;
        let step = (w - 24.0 * scale_px) / series.len() as f64;
        for (si, (name, _, color)) in series.iter().enumerate() {
            let lx = x + 12.0 * scale_px + (si as f64) * step;
            let _ = writeln!(
                svg,
                "      <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                lx,
                ly - label_px * 0.75,
                label_px * 0.75,
                label_px * 0.75,
                argb_to_rgb_hex(*color)
            );
            let _ = writeln!(
                svg,
                "      <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.2}\" fill=\"#334155\">{}</text>",
                lx + label_px + 3.0 * scale_px,
                ly,
                label_px,
                escape_svg(name)
            );
        }
    }

    svg.push_str("    </g>\n");
}

#[allow(clippy::too_many_arguments)]
fn emit_svg_programmatic_chart(
    svg: &mut String,
    eng: &WorkbookEngine,
    spec: &ChartSpec,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale_px: f64,
) {
    let mut series: Vec<(String, Vec<f64>, u32)> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
    for (si, ser) in spec.series.iter().enumerate() {
        let vals = read_numeric_rect(eng, ser.values_range.0, ser.values_range.1);
        if categories.is_empty() {
            if let Some((csid, crect)) = ser.categories_range {
                categories = read_label_rect(eng, csid, crect);
            }
        }
        let color = ser
            .color
            .and_then(|c| eng.styles_registry().resolve_color_argb(c))
            .unwrap_or(DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]);
        series.push((ser.name.clone(), vals, color));
    }
    let is_pie = matches!(spec.kind, ChartKind::Pie);
    let is_doughnut = matches!(spec.kind, ChartKind::Doughnut);
    let is_line = matches!(
        spec.kind,
        ChartKind::Line | ChartKind::LineMarkers | ChartKind::Scatter | ChartKind::Radar
    );
    let is_area = matches!(spec.kind, ChartKind::Area | ChartKind::AreaStacked);
    let is_horiz = matches!(
        spec.kind,
        ChartKind::BarClustered | ChartKind::BarStacked | ChartKind::BarPercentStacked
    );
    emit_svg_chart_frame_and_series(
        svg,
        &spec.id,
        spec.title.as_deref(),
        is_pie,
        is_doughnut,
        is_line,
        is_area,
        is_horiz,
        spec.legend != LegendPlacement::None,
        &categories,
        &series,
        x,
        y,
        w,
        h,
        scale_px,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_svg_ooxml_chart(
    svg: &mut String,
    och: &ParsedOoxmlChart,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale_px: f64,
) {
    let mut series: Vec<(String, Vec<f64>, u32)> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
    for (si, ser) in och.series.iter().enumerate() {
        if categories.is_empty() && !ser.categories.is_empty() {
            categories = ser.categories.clone();
        }
        let color = ser
            .fill_argb
            .unwrap_or_else(|| DEFAULT_CHART_PALETTE[si % DEFAULT_CHART_PALETTE.len()]);
        series.push((ser.name.clone(), ser.values.clone(), color));
    }
    let is_pie = matches!(och.kind, ChartKind::Pie);
    let is_doughnut = matches!(och.kind, ChartKind::Doughnut);
    let is_line = matches!(
        och.kind,
        ChartKind::Line | ChartKind::LineMarkers | ChartKind::Scatter | ChartKind::Radar
    );
    let is_area = matches!(och.kind, ChartKind::Area | ChartKind::AreaStacked);
    let is_horiz = matches!(
        och.kind,
        ChartKind::BarClustered | ChartKind::BarStacked | ChartKind::BarPercentStacked
    );
    emit_svg_chart_frame_and_series(
        svg,
        &och.part_path,
        och.title.as_deref(),
        is_pie,
        is_doughnut,
        is_line,
        is_area,
        is_horiz,
        true,
        &categories,
        &series,
        x,
        y,
        w,
        h,
        scale_px,
    );
}

/// Renders all print pages of a single worksheet to standalone SVG 1.1 documents using the
/// unified `PageScene` pipeline.
pub fn render_sheet_pages_to_svg(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    fonts: &FontRegistry,
    opts: &RenderPageOptions,
) -> Result<Vec<(usize, String)>, EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let tiles = plan_sheet_pages(eng, sid, opts)?;
    let mut out = Vec::with_capacity(tiles.len());
    for (idx, tile) in tiles.iter().enumerate() {
        let scene = build_page_scene(eng, tile, fonts, opts)?;
        let svg = render_page_scene_to_svg(&scene, eng, fonts);
        out.push((idx + 1, svg));
    }
    Ok(out)
}

/// Renders all visible worksheets in the workbook to standalone SVG 1.1 documents using the
/// unified `PageScene` pipeline.
pub fn render_workbook_pages_to_svg(
    eng: &mut WorkbookEngine,
    fonts: &FontRegistry,
    opts: &RenderPageOptions,
) -> Result<Vec<(String, usize, String)>, EngineError> {
    let count = eng.sheet_count();
    let mut all_svgs = Vec::new();
    for i in 0..count {
        let sid = SheetId(i as u16);
        let sname = match eng.sheet_ref(sid) {
            Some(sh) => {
                if sh.visibility != xlsx6_grid::SheetVisibility::Visible {
                    continue;
                }
                sh.name.clone()
            }
            None => continue,
        };
        let pages = render_sheet_pages_to_svg(eng, sid, fonts, opts)?;
        for (pno, svg) in pages {
            all_svgs.push((sname.clone(), pno, svg));
        }
    }
    if all_svgs.is_empty() && count > 0 {
        let sname = eng
            .sheet_ref(SheetId(0))
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Sheet1".to_owned());
        let mut fallback = opts.clone();
        fallback.rect_override = Some(CellRect::single(CellAddr { row: 1, col: 1 }));
        let pages = render_sheet_pages_to_svg(eng, SheetId(0), fonts, &fallback)?;
        for (pno, svg) in pages {
            all_svgs.push((sname.clone(), pno, svg));
        }
    }
    Ok(all_svgs)
}
