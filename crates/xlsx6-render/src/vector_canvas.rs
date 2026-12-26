//! Pure-Rust anti-aliased 2D vector rasterization primitives layered on top of `RgbaFrameBuffer`.
//!
//! Provides exact Porter-Duff alpha mask blitting (for TrueType glyphs), analytic scanline
//! polygon fill, anti-aliased thick/dashed/dotted/double lines, circles, arcs, pie wedges,
//! and rounded rectangles — powering spreadsheet cells, borders, CF IconSets, sparklines,
//! and spreadsheet charts without any external graphics crates.

use std::f64::consts::PI;

use crate::pixel_rasterizer::{ClipRect, RgbaFrameBuffer};
use crate::ttf_engine::FontRegistry;

/// Blends a single pixel with extra coverage `cov` (`0..=255`) using Porter-Duff `SrcOver`.
#[inline]
pub fn blend_pixel_cov(
    fb: &mut RgbaFrameBuffer,
    x: i32,
    y: i32,
    argb: u32,
    cov: u8,
    clip: ClipRect,
) {
    if cov == 0 || x < 0 || y < 0 || x >= fb.width as i32 || y >= fb.height as i32 {
        return;
    }
    if !clip.contains(x, y) {
        return;
    }
    let src_a = (argb >> 24) & 0xFF;
    if src_a == 0 {
        return;
    }
    let eff_a = (src_a * (cov as u32) + 127) / 255;
    if eff_a == 0 {
        return;
    }
    let sr = (argb >> 16) & 0xFF;
    let sg = (argb >> 8) & 0xFF;
    let sb = argb & 0xFF;
    let idx = ((y as usize) * (fb.width as usize) + (x as usize)) * 4;
    if eff_a == 255 {
        fb.pixels[idx] = sr as u8;
        fb.pixels[idx + 1] = sg as u8;
        fb.pixels[idx + 2] = sb as u8;
        fb.pixels[idx + 3] = 255;
    } else {
        let inv = 255 - eff_a;
        let dr = fb.pixels[idx] as u32;
        let dg = fb.pixels[idx + 1] as u32;
        let db = fb.pixels[idx + 2] as u32;
        fb.pixels[idx] = ((sr * eff_a + dr * inv + 127) / 255) as u8;
        fb.pixels[idx + 1] = ((sg * eff_a + dg * inv + 127) / 255) as u8;
        fb.pixels[idx + 2] = ((sb * eff_a + db * inv + 127) / 255) as u8;
        fb.pixels[idx + 3] = 255;
    }
}

/// Renders a single line of TrueType anti-aliased text starting at `(origin_x, baseline_y)`.
/// Returns the final pen X position.
#[allow(clippy::too_many_arguments)]
pub fn draw_truetype_text_clipped(
    fb: &mut RgbaFrameBuffer,
    fonts: &mut FontRegistry,
    text: &str,
    family: &str,
    px_size: f32,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    origin_x: f32,
    baseline_y: f32,
    argb: u32,
    clip: ClipRect,
) -> f32 {
    if text.is_empty() || fonts.is_empty() {
        return origin_x;
    }
    let mut pen_x = origin_x;
    let mut prev: Option<(usize, u16)> = None;
    let base_y_i = baseline_y.round() as i32;

    let shaped = fonts.shape_text_runs(text, family, bold, italic);
    for item in shaped {
        let Some((fid, gid, sb, si)) = item else {
            pen_x += px_size * 0.56;
            prev = None;
            continue;
        };
        if let Some((pfid, pgid)) = prev {
            if pfid == fid {
                if let Some(f) = fonts.get(fid) {
                    let scale = px_size / (f.metrics.units_per_em.max(1) as f32);
                    pen_x += (fonts.pair_kern_units(fid, pgid, gid) as f32) * scale;
                }
            }
        }
        let sub_x = pen_x - pen_x.floor();
        let pen_xi = pen_x.floor() as i32;
        if let Some(bmp) = fonts.rasterize_cached(fid, gid, px_size, sub_x, sb, si) {
            let gx = pen_xi + bmp.bearing_x;
            let gy = base_y_i - bmp.bearing_y;
            let adv = bmp.advance_px;
            let mw = bmp.width;
            let mh = bmp.height;
            // Clone slice view via local ptr-free borrow split: read pixels from cached Vec
            if mw > 0 && mh > 0 {
                let eff = clip.intersect(ClipRect::full(fb.width, fb.height));
                if eff.width > 0 && eff.height > 0 {
                    let start_y = (eff.y - gy).max(0);
                    let end_y = (eff.y + eff.height - gy).min(mh as i32);
                    let start_x = (eff.x - gx).max(0);
                    let end_x = (eff.x + eff.width - gx).min(mw as i32);
                    for my in start_y..end_y {
                        let py = gy + my;
                        let row_off = (my as usize) * (mw as usize);
                        for mx in start_x..end_x {
                            let cov = bmp.alpha[row_off + (mx as usize)];
                            if cov > 0 {
                                blend_pixel_cov(fb, gx + mx, py, argb, cov, eff);
                            }
                        }
                    }
                }
            }
            pen_x += adv;
        } else {
            pen_x += px_size * 0.56;
        }
        prev = Some((fid, gid));
    }

    let line_w = (pen_x - origin_x).ceil() as i32;
    let thick = (px_size * 0.075).round().clamp(1.0, 4.0) as i32;
    if underline && line_w > 0 {
        let uy = base_y_i + (px_size * 0.14).round().max(1.0) as i32;
        fb.fill_rect_clipped(origin_x.round() as i32, uy, line_w, thick, argb, clip);
    }
    if strike && line_w > 0 {
        let sy = base_y_i - (px_size * 0.30).round().max(1.0) as i32;
        fb.fill_rect_clipped(origin_x.round() as i32, sy, line_w, thick, argb, clip);
    }

    pen_x
}

/// Fills an arbitrary 2D polygon using 4x vertical supersampled analytic scanline coverage.
pub fn fill_polygon_aa(fb: &mut RgbaFrameBuffer, pts: &[(f64, f64)], argb: u32, clip: ClipRect) {
    if pts.len() < 3 {
        return;
    }
    let eff = clip.intersect(ClipRect::full(fb.width, fb.height));
    if eff.width <= 0 || eff.height <= 0 {
        return;
    }
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(x, y) in pts {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let y0 = (min_y.floor() as i32).max(eff.y);
    let y1 = (max_y.ceil() as i32).min(eff.y + eff.height);
    let x0 = (min_x.floor() as i32).max(eff.x);
    let x1 = (max_x.ceil() as i32).min(eff.x + eff.width);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let n = pts.len();
    let span_w = (x1 - x0) as usize;
    let mut cov_row = vec![0.0f64; span_w];
    let mut x_ints: Vec<f64> = Vec::with_capacity(16);
    const SUB: usize = 4;
    const SUB_W: f64 = 1.0 / (SUB as f64);

    for py in y0..y1 {
        cov_row.fill(0.0);
        for sy in 0..SUB {
            let scan_y = (py as f64) + (sy as f64 + 0.5) * SUB_W;
            x_ints.clear();
            for i in 0..n {
                let (ax, ay) = pts[i];
                let (bx, by) = pts[(i + 1) % n];
                if (ay <= scan_y && by > scan_y) || (by <= scan_y && ay > scan_y) {
                    let t = (scan_y - ay) / (by - ay);
                    x_ints.push(ax + t * (bx - ax));
                }
            }
            x_ints.sort_by(|a, b| a.total_cmp(b));
            let mut k = 0usize;
            while k + 1 < x_ints.len() {
                let lx = x_ints[k].max(x0 as f64);
                let rx = x_ints[k + 1].min(x1 as f64);
                if rx > lx {
                    let first_px = lx.floor() as i32;
                    let last_px = (rx.ceil() as i32).min(x1);
                    for px in first_px..last_px {
                        let pl = (px as f64).max(lx);
                        let pr = ((px + 1) as f64).min(rx);
                        if pr > pl && px >= x0 && px < x1 {
                            cov_row[(px - x0) as usize] += (pr - pl) * SUB_W;
                        }
                    }
                }
                k += 2;
            }
        }
        for (i, &c) in cov_row.iter().enumerate() {
            if c > 1e-4 {
                let a = (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                blend_pixel_cov(fb, x0 + i as i32, py, argb, a, eff);
            }
        }
    }
}

/// Draws a smooth anti-aliased line segment of arbitrary floating-point `thickness` by rasterizing
/// its exact oriented bounding rectangle.
#[allow(clippy::too_many_arguments)]
pub fn stroke_line_aa(
    fb: &mut RgbaFrameBuffer,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    thickness: f64,
    argb: u32,
    clip: ClipRect,
) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-6 || thickness <= 0.0 {
        return;
    }
    let hw = thickness * 0.5;
    let nx = -dy / len * hw;
    let ny = dx / len * hw;
    let quad = [
        (x1 + nx, y1 + ny),
        (x2 + nx, y2 + ny),
        (x2 - nx, y2 - ny),
        (x1 - nx, y1 - ny),
    ];
    fill_polygon_aa(fb, &quad, argb, clip);
}

/// Draws a dashed anti-aliased line segment with explicit `(dash_px, gap_px)` pattern.
#[allow(clippy::too_many_arguments)]
pub fn stroke_dashed_line_aa(
    fb: &mut RgbaFrameBuffer,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    thickness: f64,
    dash_px: f64,
    gap_px: f64,
    argb: u32,
    clip: ClipRect,
) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-6 || dash_px <= 0.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let step = (dash_px + gap_px).max(1.0);
    let mut d = 0.0;
    while d < len {
        let seg_end = (d + dash_px).min(len);
        stroke_line_aa(
            fb,
            x1 + ux * d,
            y1 + uy * d,
            x1 + ux * seg_end,
            y1 + uy * seg_end,
            thickness,
            argb,
            clip,
        );
        d += step;
    }
}

/// Draws an anti-aliased filled circle using signed-distance analytic edge coverage.
pub fn fill_circle_aa(
    fb: &mut RgbaFrameBuffer,
    cx: f64,
    cy: f64,
    radius: f64,
    argb: u32,
    clip: ClipRect,
) {
    if radius <= 0.0 {
        return;
    }
    let eff = clip.intersect(ClipRect::full(fb.width, fb.height));
    let x0 = ((cx - radius - 1.0).floor() as i32).max(eff.x);
    let x1 = ((cx + radius + 1.0).ceil() as i32).min(eff.x + eff.width);
    let y0 = ((cy - radius - 1.0).floor() as i32).max(eff.y);
    let y1 = ((cy + radius + 1.0).ceil() as i32).min(eff.y + eff.height);
    for py in y0..y1 {
        let dy = (py as f64 + 0.5) - cy;
        for px in x0..x1 {
            let dx = (px as f64 + 0.5) - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (radius + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel_cov(fb, px, py, argb, (cov * 255.0 + 0.5) as u8, eff);
            }
        }
    }
}

/// Draws an anti-aliased circular ring (annulus) stroke.
pub fn stroke_circle_aa(
    fb: &mut RgbaFrameBuffer,
    cx: f64,
    cy: f64,
    radius: f64,
    thickness: f64,
    argb: u32,
    clip: ClipRect,
) {
    if radius <= 0.0 || thickness <= 0.0 {
        return;
    }
    let eff = clip.intersect(ClipRect::full(fb.width, fb.height));
    let hw = thickness * 0.5;
    let outer = radius + hw;
    let x0 = ((cx - outer - 1.0).floor() as i32).max(eff.x);
    let x1 = ((cx + outer + 1.0).ceil() as i32).min(eff.x + eff.width);
    let y0 = ((cy - outer - 1.0).floor() as i32).max(eff.y);
    let y1 = ((cy + outer + 1.0).ceil() as i32).min(eff.y + eff.height);
    for py in y0..y1 {
        let dy = (py as f64 + 0.5) - cy;
        for px in x0..x1 {
            let dx = (px as f64 + 0.5) - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let edge_dist = (dist - radius).abs();
            let cov = (hw + 0.5 - edge_dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel_cov(fb, px, py, argb, (cov * 255.0 + 0.5) as u8, eff);
            }
        }
    }
}

/// Fills an anti-aliased pie or doughnut wedge (`inner_r = 0.0` for pie chart, `> 0.0` for doughnut).
#[allow(clippy::too_many_arguments)]
pub fn fill_wedge_aa(
    fb: &mut RgbaFrameBuffer,
    cx: f64,
    cy: f64,
    outer_r: f64,
    inner_r: f64,
    start_rad: f64,
    end_rad: f64,
    argb: u32,
    clip: ClipRect,
) {
    let sweep = (end_rad - start_rad).abs();
    if sweep < 1e-6 || outer_r <= inner_r {
        return;
    }
    let steps = ((sweep / (2.0 * PI)) * 72.0).ceil().clamp(6.0, 128.0) as usize;
    let mut pts = Vec::with_capacity(steps * 2 + 4);
    for i in 0..=steps {
        let a = start_rad + (end_rad - start_rad) * (i as f64 / steps as f64);
        pts.push((cx + outer_r * a.cos(), cy + outer_r * a.sin()));
    }
    if inner_r > 0.5 {
        for i in (0..=steps).rev() {
            let a = start_rad + (end_rad - start_rad) * (i as f64 / steps as f64);
            pts.push((cx + inner_r * a.cos(), cy + inner_r * a.sin()));
        }
    } else {
        pts.push((cx, cy));
    }
    fill_polygon_aa(fb, &pts, argb, clip);
}

/// Fills a smooth anti-aliased rectangle with subpixel fractional bounds.
pub fn fill_rect_f64_aa(
    fb: &mut RgbaFrameBuffer,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    argb: u32,
    clip: ClipRect,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let quad = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    fill_polygon_aa(fb, &quad, argb, clip);
}

/// Draws a crisp anti-aliased rounded rectangle fill.
#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_rect_aa(
    fb: &mut RgbaFrameBuffer,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    argb: u32,
    clip: ClipRect,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    if r < 0.5 {
        fill_rect_f64_aa(fb, x, y, w, h, argb, clip);
        return;
    }
    let corners = [
        (x + w - r, y + r, -PI * 0.5, 0.0),
        (x + w - r, y + h - r, 0.0, PI * 0.5),
        (x + r, y + h - r, PI * 0.5, PI),
        (x + r, y + r, PI, PI * 1.5),
    ];
    let mut pts = Vec::with_capacity(32);
    for (cx, cy, a0, a1) in corners {
        for s in 0..=6 {
            let a = a0 + (a1 - a0) * (s as f64 / 6.0);
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    fill_polygon_aa(fb, &pts, argb, clip);
}

/// Draws a polyline (chart series / sparkline) with smooth anti-aliased strokes.
pub fn stroke_polyline_aa(
    fb: &mut RgbaFrameBuffer,
    pts: &[(f64, f64)],
    thickness: f64,
    argb: u32,
    clip: ClipRect,
) {
    for pair in pts.windows(2) {
        stroke_line_aa(
            fb, pair[0].0, pair[0].1, pair[1].0, pair[1].1, thickness, argb, clip,
        );
    }
}

/// Draws an anti-aliased triangle (used for CF directional arrows, AutoFilter dropdowns, and note flags).
pub fn fill_triangle_aa(
    fb: &mut RgbaFrameBuffer,
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    argb: u32,
    clip: ClipRect,
) {
    fill_polygon_aa(fb, &[p0, p1, p2], argb, clip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aa_vector_primitives_render_smooth_coverage_and_shapes() {
        let mut fb = RgbaFrameBuffer::new(120, 80, 0xFFFF_FFFF);
        let clip = ClipRect::full(120, 80);
        fill_circle_aa(&mut fb, 30.0, 40.0, 18.0, 0xFF25_63EB, clip);
        stroke_line_aa(&mut fb, 55.0, 10.0, 110.0, 70.0, 2.5, 0xFFDC_2626, clip);
        fill_wedge_aa(
            &mut fb,
            85.0,
            30.0,
            16.0,
            6.0,
            0.0,
            PI * 0.75,
            0xFF16_A34A,
            clip,
        );

        // Center of circle must be pure blue
        assert_eq!(fb.get_rgba(30, 40), [0x25, 0x63, 0xEB, 0xFF]);
        // At least some anti-aliased boundary pixels must be strictly intermediate
        let mut blended = 0usize;
        for y in 0..80 {
            for x in 0..120 {
                let p = fb.get_rgba(x, y);
                if p != [255, 255, 255, 255]
                    && p != [0x25, 0x63, 0xEB, 0xFF]
                    && p != [0xDC, 0x26, 0x26, 0xFF]
                    && p != [0x16, 0xA3, 0x4A, 0xFF]
                {
                    blended += 1;
                }
            }
        }
        assert!(
            blended > 40,
            "expected anti-aliased edge pixels, got {}",
            blended
        );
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

        let non_white = fb
            .pixels
            .chunks_exact(4)
            .filter(|px| px[0] != 255 || px[1] != 255 || px[2] != 255)
            .count();
        assert!(non_white > 400);
    }
}
