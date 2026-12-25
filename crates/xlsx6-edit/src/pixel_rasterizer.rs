use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use xlsx6_grid::{
    col_to_letters, format_cell_value_with_width, resolve_table_cell_style, BorderEdge, BorderKind,
    CellAddr, CellRect, CellValue, FillSpec, HAlign, IconSetKind, ResolvedCfIcon, ResolvedDataBar,
    SheetId, TableStyleFlags, VAlign,
};
use xlsx6_ooxml::{crc32_ieee, deflate_compress, deflate_decompress};

use crate::borders::CellSide;
use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl ClipRect {
    pub fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width: width as i32,
            height: height as i32,
        }
    }

    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.width).min(other.x + other.width);
        let y1 = (self.y + self.height).min(other.y + other.height);
        Self {
            x: x0,
            y: y0,
            width: (x1 - x0).max(0),
            height: (y1 - y0).max(0),
        }
    }

    #[inline]
    pub fn contains(self, px: i32, py: i32) -> bool {
        self.width > 0
            && self.height > 0
            && px >= self.x
            && px < self.x + self.width
            && py >= self.y
            && py < self.y + self.height
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelDiffSummary {
    pub width: u32,
    pub height: u32,
    pub total_pixels: u64,
    pub mismatched_pixels: u64,
    pub max_channel_delta: u8,
    pub first_mismatch: Option<(u32, u32, [u8; 4], [u8; 4])>,
}

impl PixelDiffSummary {
    pub fn is_pixel_exact(&self) -> bool {
        self.mismatched_pixels == 0 && self.max_channel_delta == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaFrameBuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaFrameBuffer {
    pub fn new(width: u32, height: u32, clear_argb: u32) -> Self {
        let total = (width as usize) * (height as usize);
        let rgba = argb_to_rgba_bytes(clear_argb);
        let mut pixels = Vec::with_capacity(total * 4);
        for _ in 0..total {
            pixels.extend_from_slice(&rgba);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    #[inline]
    pub fn get_rgba(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        [
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ]
    }

    #[inline]
    pub fn blend_pixel_clipped(&mut self, x: i32, y: i32, argb: u32, clip: ClipRect) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        if !clip.contains(x, y) {
            return;
        }
        let a = (argb >> 24) & 0xFF;
        if a == 0 {
            return;
        }
        let sr = (argb >> 16) & 0xFF;
        let sg = (argb >> 8) & 0xFF;
        let sb = argb & 0xFF;
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if a == 255 {
            self.pixels[idx] = sr as u8;
            self.pixels[idx + 1] = sg as u8;
            self.pixels[idx + 2] = sb as u8;
            self.pixels[idx + 3] = 255;
        } else {
            let inv = 255 - a;
            let dr = self.pixels[idx] as u32;
            let dg = self.pixels[idx + 1] as u32;
            let db = self.pixels[idx + 2] as u32;
            self.pixels[idx] = ((sr * a + dr * inv + 127) / 255) as u8;
            self.pixels[idx + 1] = ((sg * a + dg * inv + 127) / 255) as u8;
            self.pixels[idx + 2] = ((sb * a + db * inv + 127) / 255) as u8;
            self.pixels[idx + 3] = 255;
        }
    }

    pub fn fill_rect_clipped(&mut self, x: i32, y: i32, w: i32, h: i32, argb: u32, clip: ClipRect) {
        if w <= 0 || h <= 0 {
            return;
        }
        let eff = clip.intersect(ClipRect {
            x: 0,
            y: 0,
            width: self.width as i32,
            height: self.height as i32,
        });
        let x0 = x.max(eff.x);
        let y0 = y.max(eff.y);
        let x1 = (x + w).min(eff.x + eff.width);
        let y1 = (y + h).min(eff.y + eff.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_pixel_clipped(px, py, argb, eff);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_rect_inside_clipped(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        thickness: i32,
        argb: u32,
        clip: ClipRect,
    ) {
        if w <= 0 || h <= 0 || thickness <= 0 {
            return;
        }
        self.fill_rect_clipped(x, y, w, thickness, argb, clip);
        self.fill_rect_clipped(x, y + h - thickness, w, thickness, argb, clip);
        self.fill_rect_clipped(
            x,
            y + thickness,
            thickness,
            (h - 2 * thickness).max(0),
            argb,
            clip,
        );
        self.fill_rect_clipped(
            x + w - thickness,
            y + thickness,
            thickness,
            (h - 2 * thickness).max(0),
            argb,
            clip,
        );
    }

    pub fn compare_exact(&self, other: &Self) -> PixelDiffSummary {
        assert_eq!(
            (self.width, self.height),
            (other.width, other.height),
            "framebuffer dimensions must match for pixel diff"
        );
        let total = (self.width as u64) * (self.height as u64);
        let mut bad = 0u64;
        let mut max_d = 0u8;
        let mut first = None;

        for y in 0..self.height {
            for x in 0..self.width {
                let a = self.get_rgba(x, y);
                let b = other.get_rgba(x, y);
                if a != b {
                    bad += 1;
                    for ch in 0..4 {
                        let d = a[ch].abs_diff(b[ch]);
                        if d > max_d {
                            max_d = d;
                        }
                    }
                    if first.is_none() {
                        first = Some((x, y, a, b));
                    }
                }
            }
        }
        PixelDiffSummary {
            width: self.width,
            height: self.height,
            total_pixels: total,
            mismatched_pixels: bad,
            max_channel_delta: max_d,
            first_mismatch: first,
        }
    }

    pub fn to_png_bytes(&self) -> Vec<u8> {
        encode_rgba_to_png(self.width, self.height, &self.pixels)
    }

    pub fn from_png_bytes(png: &[u8]) -> Result<Self, String> {
        let (w, h, pixels) = decode_png_to_rgba(png)?;
        Ok(Self {
            width: w,
            height: h,
            pixels,
        })
    }
}

#[inline]
pub fn argb_to_rgba_bytes(argb: u32) -> [u8; 4] {
    [
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
        ((argb >> 24) & 0xFF) as u8,
    ]
}

fn adler32_checksum(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for chunk in data.chunks(5552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= MOD_ADLER;
        s2 %= MOD_ADLER;
    }
    (s2 << 16) | s1
}

fn zlib_wrap_deflate(raw: &[u8]) -> Vec<u8> {
    let deflated = deflate_compress(raw);
    let adler = adler32_checksum(raw);
    let mut out = Vec::with_capacity(deflated.len() + 6);
    out.push(0x78);
    out.push(0x9C);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn zlib_unwrap_inflate(zbytes: &[u8]) -> Result<Vec<u8>, String> {
    if zbytes.len() < 6 {
        return Err("zlib stream shorter than 6 bytes".to_owned());
    }
    let cmf = zbytes[0];
    let flg = zbytes[1];
    if (cmf & 0x0F) != 8 || (((cmf as u16) << 8 | (flg as u16)) % 31) != 0 {
        return Err("invalid RFC 1950 zlib header".to_owned());
    }
    let fdict = (flg & 0x20) != 0;
    let start = if fdict { 6 } else { 2 };
    if zbytes.len() < start + 4 {
        return Err("truncated zlib stream".to_owned());
    }
    let body = &zbytes[start..zbytes.len() - 4];
    let expected_adler = u32::from_be_bytes([
        zbytes[zbytes.len() - 4],
        zbytes[zbytes.len() - 3],
        zbytes[zbytes.len() - 2],
        zbytes[zbytes.len() - 1],
    ]);
    let raw = deflate_decompress(body).map_err(|e| format!("DEFLATE error: {}", e))?;
    let actual_adler = adler32_checksum(&raw);
    if actual_adler != expected_adler {
        return Err(format!(
            "zlib Adler32 mismatch: got {:08X}, expected {:08X}",
            actual_adler, expected_adler
        ));
    }
    Ok(raw)
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(payload);
    let crc = crc32_ieee(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

pub fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let stride = (width as usize) * 4;
    assert_eq!(rgba.len(), stride * (height as usize));

    let mut raw_scanlines = Vec::with_capacity((stride + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw_scanlines.push(0u8);
        raw_scanlines.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    let idat = zlib_wrap_deflate(&raw_scanlines);

    let mut png = Vec::with_capacity(idat.len() + 64);
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 6;
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &idat);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let p = (a as i32) + (b as i32) - (c as i32);
    let pa = (p - (a as i32)).abs();
    let pb = (p - (b as i32)).abs();
    let pc = (p - (c as i32)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

pub fn decode_png_to_rgba(png: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png.len() < 33 || png[..8] != SIG {
        return Err("invalid PNG signature".to_owned());
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut got_ihdr = false;
    let mut idat_stream = Vec::new();

    while pos + 12 <= png.len() {
        let len = u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
        if pos + 12 + len > png.len() {
            return Err("truncated PNG chunk".to_owned());
        }
        let ctype = &png[pos + 4..pos + 8];
        let cdata = &png[pos + 8..pos + 8 + len];
        let expected_crc = u32::from_be_bytes([
            png[pos + 8 + len],
            png[pos + 9 + len],
            png[pos + 10 + len],
            png[pos + 11 + len],
        ]);
        let actual_crc = crc32_ieee(&png[pos + 4..pos + 8 + len]);
        if actual_crc != expected_crc {
            return Err("PNG chunk CRC mismatch".to_owned());
        }
        match ctype {
            b"IHDR" => {
                if cdata.len() != 13 {
                    return Err("invalid IHDR length".to_owned());
                }
                width = u32::from_be_bytes([cdata[0], cdata[1], cdata[2], cdata[3]]);
                height = u32::from_be_bytes([cdata[4], cdata[5], cdata[6], cdata[7]]);
                let bit_depth = cdata[8];
                color_type = cdata[9];
                if bit_depth != 8 || (color_type != 6 && color_type != 2) || cdata[12] != 0 {
                    return Err("unsupported PNG bit depth, color type, or interlace".to_owned());
                }
                got_ihdr = true;
            }
            b"IDAT" => idat_stream.extend_from_slice(cdata),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }

    if !got_ihdr || width == 0 || height == 0 {
        return Err("missing PNG IHDR".to_owned());
    }
    let bpp = if color_type == 6 { 4usize } else { 3usize };
    let stride = (width as usize) * bpp;
    let raw = zlib_unwrap_inflate(&idat_stream)?;
    if raw.len() != (stride + 1) * (height as usize) {
        return Err("PNG decompressed scanline byte length mismatch".to_owned());
    }

    let mut unfiltered = vec![0u8; stride * (height as usize)];
    for y in 0..(height as usize) {
        let ftype = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let left = if x >= bpp {
                unfiltered[y * stride + x - bpp]
            } else {
                0
            };
            let up = if y > 0 {
                unfiltered[(y - 1) * stride + x]
            } else {
                0
            };
            let up_left = if y > 0 && x >= bpp {
                unfiltered[(y - 1) * stride + x - bpp]
            } else {
                0
            };
            let recon = match ftype {
                0 => src[x],
                1 => src[x].wrapping_add(left),
                2 => src[x].wrapping_add(up),
                3 => src[x].wrapping_add((((left as u16) + (up as u16)) / 2) as u8),
                4 => src[x].wrapping_add(paeth_predictor(left, up, up_left)),
                _ => return Err(format!("invalid PNG filter byte {}", ftype)),
            };
            unfiltered[y * stride + x] = recon;
        }
    }

    if bpp == 4 {
        Ok((width, height, unfiltered))
    } else {
        let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for px in unfiltered.chunks_exact(3) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        Ok((width, height, rgba))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelCanvasConfig {
    pub dpi_scale: u32,
    pub show_headers: bool,
    pub show_gridlines_override: Option<bool>,
    pub show_formulas: bool,
    pub show_notes_indicators: bool,
    pub active_selection: Option<(CellAddr, CellRect)>,
    pub scroll_row_offset: u32,
    pub scroll_col_offset: u16,
    pub header_width_base_px: u32,
    pub header_height_base_px: u32,
    pub default_table_style: &'static str,
}

impl Default for PixelCanvasConfig {
    fn default() -> Self {
        Self {
            dpi_scale: 1,
            show_headers: true,
            show_gridlines_override: None,
            show_formulas: false,
            show_notes_indicators: true,
            active_selection: None,
            scroll_row_offset: 0,
            scroll_col_offset: 0,
            header_width_base_px: 46,
            header_height_base_px: 24,
            default_table_style: "TableStyleMedium2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelAxisSlot {
    pub index: u32,
    pub start_px: i32,
    pub size_px: i32,
    pub hidden_before: bool,
    pub hidden_after: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelBorderStyle {
    Thin,
    Medium,
    Thick,
    Double,
    Dashed,
    Dotted,
}

impl PixelBorderStyle {
    pub fn as_code(self) -> &'static str {
        match self {
            PixelBorderStyle::Thin => "thin",
            PixelBorderStyle::Medium => "medium",
            PixelBorderStyle::Thick => "thick",
            PixelBorderStyle::Double => "double",
            PixelBorderStyle::Dashed => "dashed",
            PixelBorderStyle::Dotted => "dotted",
        }
    }

    pub fn precedence_rank(self) -> u8 {
        match self {
            PixelBorderStyle::Double => 6,
            PixelBorderStyle::Thick => 5,
            PixelBorderStyle::Medium => 4,
            PixelBorderStyle::Dashed => 3,
            PixelBorderStyle::Dotted => 2,
            PixelBorderStyle::Thin => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelBorderSegment {
    pub is_horizontal: bool,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub style: PixelBorderStyle,
    pub color_argb: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelIconShape {
    ArrowUp,
    ArrowRight,
    ArrowDown,
    Circle,
    Flag,
    TriangleUp,
    TriangleDown,
    Dash,
    Star,
    BoxFill(u8),
}

impl PixelIconShape {
    pub fn as_code(self) -> &'static str {
        match self {
            PixelIconShape::ArrowUp => "arrow_up",
            PixelIconShape::ArrowRight => "arrow_right",
            PixelIconShape::ArrowDown => "arrow_down",
            PixelIconShape::Circle => "circle",
            PixelIconShape::Flag => "flag",
            PixelIconShape::TriangleUp => "tri_up",
            PixelIconShape::TriangleDown => "tri_down",
            PixelIconShape::Dash => "dash",
            PixelIconShape::Star => "star",
            PixelIconShape::BoxFill(0) => "box_0",
            PixelIconShape::BoxFill(1) => "box_1",
            PixelIconShape::BoxFill(2) => "box_2",
            PixelIconShape::BoxFill(3) => "box_3",
            PixelIconShape::BoxFill(_) => "box_4",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelDataBarDraw {
    pub bar_x: i32,
    pub bar_y: i32,
    pub bar_w: i32,
    pub bar_h: i32,
    pub fill_argb: u32,
    pub border_argb: Option<u32>,
    pub axis_x: Option<i32>,
    pub axis_argb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelCellDraw {
    pub row: u32,
    pub col: u16,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub clip_x: i32,
    pub clip_width: i32,
    pub bg_argb: Option<u32>,
    pub fg_argb: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub wrap_text: bool,
    pub indent_px: i32,
    pub text_lines: Vec<String>,
    pub data_bar: Option<PixelDataBarDraw>,
    pub icon: Option<(PixelIconShape, u32)>,
    pub show_value: bool,
    pub has_note: bool,
    pub autofilter_button: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelSelectionOverlay {
    pub active_box: Option<(i32, i32, i32, i32)>,
    pub range_box: (i32, i32, i32, i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelCanvasScene {
    pub sheet_name: String,
    pub dpi_scale: u32,
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub show_headers: bool,
    pub show_gridlines: bool,
    pub freeze_x: Option<i32>,
    pub freeze_y: Option<i32>,
    pub cols: Vec<PixelAxisSlot>,
    pub rows: Vec<PixelAxisSlot>,
    pub selected_cols: Vec<u16>,
    pub selected_rows: Vec<u32>,
    pub gridlines: Vec<(i32, i32, i32, i32)>,
    pub cells: Vec<PixelCellDraw>,
    pub borders: Vec<PixelBorderSegment>,
    pub selection: Option<PixelSelectionOverlay>,
}

#[inline]
pub fn quantize_col_width_px(width_chars: f64, dpi_scale: u32) -> i32 {
    if width_chars <= 0.0 {
        return 0;
    }
    let base = crate::geometry::col_width_chars_to_px(width_chars, 7.0, 1.0) as i32;
    base.max(1) * (dpi_scale.max(1) as i32)
}

#[inline]
pub fn quantize_row_height_px(height_pt: f64, dpi_scale: u32) -> i32 {
    if height_pt <= 0.0 {
        return 0;
    }
    let base = (height_pt * 96.0 / 72.0).round() as i32;
    base.max(1) * (dpi_scale.max(1) as i32)
}

/// Deterministic 6x8 printable ASCII bitmap font (each byte encodes 6 horizontal MSB..LSB bits in bits 5..0).
pub fn ascii_glyph_6x8(ch: char) -> [u8; 8] {
    match ch {
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        '!' => [0x08, 0x08, 0x08, 0x08, 0x08, 0x00, 0x08, 0x00],
        '"' => [0x14, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        '#' => [0x14, 0x3E, 0x14, 0x14, 0x3E, 0x14, 0x00, 0x00],
        '$' => [0x08, 0x1E, 0x28, 0x1C, 0x0A, 0x3C, 0x08, 0x00],
        '%' => [0x32, 0x34, 0x08, 0x10, 0x26, 0x26, 0x00, 0x00],
        '&' => [0x18, 0x24, 0x18, 0x2A, 0x24, 0x1A, 0x00, 0x00],
        '\'' => [0x08, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x04, 0x08, 0x10, 0x10, 0x10, 0x08, 0x04, 0x00],
        ')' => [0x10, 0x08, 0x04, 0x04, 0x04, 0x08, 0x10, 0x00],
        '*' => [0x00, 0x14, 0x08, 0x3E, 0x08, 0x14, 0x00, 0x00],
        '+' => [0x00, 0x08, 0x08, 0x3E, 0x08, 0x08, 0x00, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x08, 0x10],
        '-' => [0x00, 0x00, 0x00, 0x3E, 0x00, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x02, 0x04, 0x08, 0x08, 0x10, 0x20, 0x00, 0x00],
        '0' => [0x1C, 0x22, 0x26, 0x2A, 0x32, 0x22, 0x1C, 0x00],
        '1' => [0x08, 0x18, 0x08, 0x08, 0x08, 0x08, 0x1C, 0x00],
        '2' => [0x1C, 0x22, 0x02, 0x0C, 0x10, 0x20, 0x3E, 0x00],
        '3' => [0x3E, 0x04, 0x08, 0x0C, 0x02, 0x22, 0x1C, 0x00],
        '4' => [0x04, 0x0C, 0x14, 0x24, 0x3E, 0x04, 0x04, 0x00],
        '5' => [0x3E, 0x20, 0x3C, 0x02, 0x02, 0x22, 0x1C, 0x00],
        '6' => [0x0C, 0x10, 0x20, 0x3C, 0x22, 0x22, 0x1C, 0x00],
        '7' => [0x3E, 0x02, 0x04, 0x08, 0x10, 0x10, 0x10, 0x00],
        '8' => [0x1C, 0x22, 0x22, 0x1C, 0x22, 0x22, 0x1C, 0x00],
        '9' => [0x1C, 0x22, 0x22, 0x1E, 0x02, 0x04, 0x18, 0x00],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00, 0x00],
        ';' => [0x00, 0x08, 0x00, 0x00, 0x08, 0x08, 0x10, 0x00],
        '<' => [0x04, 0x08, 0x10, 0x20, 0x10, 0x08, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x3E, 0x00, 0x3E, 0x00, 0x00, 0x00],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10, 0x00],
        '?' => [0x1C, 0x22, 0x04, 0x08, 0x08, 0x00, 0x08, 0x00],
        '@' => [0x1C, 0x22, 0x2E, 0x2A, 0x2E, 0x20, 0x1C, 0x00],
        'A' => [0x1C, 0x22, 0x22, 0x3E, 0x22, 0x22, 0x22, 0x00],
        'B' => [0x3C, 0x22, 0x22, 0x3C, 0x22, 0x22, 0x3C, 0x00],
        'C' => [0x1C, 0x22, 0x20, 0x20, 0x20, 0x22, 0x1C, 0x00],
        'D' => [0x38, 0x24, 0x22, 0x22, 0x22, 0x24, 0x38, 0x00],
        'E' => [0x3E, 0x20, 0x20, 0x3C, 0x20, 0x20, 0x3E, 0x00],
        'F' => [0x3E, 0x20, 0x20, 0x3C, 0x20, 0x20, 0x20, 0x00],
        'G' => [0x1C, 0x22, 0x20, 0x2E, 0x22, 0x22, 0x1C, 0x00],
        'H' => [0x22, 0x22, 0x22, 0x3E, 0x22, 0x22, 0x22, 0x00],
        'I' => [0x1C, 0x08, 0x08, 0x08, 0x08, 0x08, 0x1C, 0x00],
        'J' => [0x0E, 0x04, 0x04, 0x04, 0x24, 0x24, 0x18, 0x00],
        'K' => [0x22, 0x24, 0x28, 0x30, 0x28, 0x24, 0x22, 0x00],
        'L' => [0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x3E, 0x00],
        'M' => [0x22, 0x36, 0x2A, 0x2A, 0x22, 0x22, 0x22, 0x00],
        'N' => [0x22, 0x32, 0x2A, 0x26, 0x22, 0x22, 0x22, 0x00],
        'O' => [0x1C, 0x22, 0x22, 0x22, 0x22, 0x22, 0x1C, 0x00],
        'P' => [0x3C, 0x22, 0x22, 0x3C, 0x20, 0x20, 0x20, 0x00],
        'Q' => [0x1C, 0x22, 0x22, 0x22, 0x2A, 0x24, 0x1A, 0x00],
        'R' => [0x3C, 0x22, 0x22, 0x3C, 0x28, 0x24, 0x22, 0x00],
        'S' => [0x1C, 0x22, 0x20, 0x1C, 0x02, 0x22, 0x1C, 0x00],
        'T' => [0x3E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x00],
        'U' => [0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x1C, 0x00],
        'V' => [0x22, 0x22, 0x22, 0x22, 0x14, 0x14, 0x08, 0x00],
        'W' => [0x22, 0x22, 0x22, 0x2A, 0x2A, 0x36, 0x22, 0x00],
        'X' => [0x22, 0x22, 0x14, 0x08, 0x14, 0x22, 0x22, 0x00],
        'Y' => [0x22, 0x22, 0x14, 0x08, 0x08, 0x08, 0x08, 0x00],
        'Z' => [0x3E, 0x02, 0x04, 0x08, 0x10, 0x20, 0x3E, 0x00],
        '[' => [0x1C, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1C, 0x00],
        '\\' => [0x20, 0x10, 0x08, 0x08, 0x04, 0x02, 0x00, 0x00],
        ']' => [0x1C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x1C, 0x00],
        '^' => [0x08, 0x14, 0x22, 0x00, 0x00, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3E, 0x00],
        '`' => [0x10, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        'a' => [0x00, 0x00, 0x1C, 0x02, 0x1E, 0x22, 0x1E, 0x00],
        'b' => [0x20, 0x20, 0x3C, 0x22, 0x22, 0x22, 0x3C, 0x00],
        'c' => [0x00, 0x00, 0x1C, 0x20, 0x20, 0x20, 0x1C, 0x00],
        'd' => [0x02, 0x02, 0x1E, 0x22, 0x22, 0x22, 0x1E, 0x00],
        'e' => [0x00, 0x00, 0x1C, 0x22, 0x3E, 0x20, 0x1C, 0x00],
        'f' => [0x0C, 0x10, 0x3C, 0x10, 0x10, 0x10, 0x10, 0x00],
        'g' => [0x00, 0x00, 0x1E, 0x22, 0x22, 0x1E, 0x02, 0x1C],
        'h' => [0x20, 0x20, 0x3C, 0x22, 0x22, 0x22, 0x22, 0x00],
        'i' => [0x08, 0x00, 0x18, 0x08, 0x08, 0x08, 0x1C, 0x00],
        'j' => [0x04, 0x00, 0x0C, 0x04, 0x04, 0x24, 0x24, 0x18],
        'k' => [0x20, 0x20, 0x24, 0x28, 0x30, 0x28, 0x24, 0x00],
        'l' => [0x18, 0x08, 0x08, 0x08, 0x08, 0x08, 0x1C, 0x00],
        'm' => [0x00, 0x00, 0x34, 0x2A, 0x2A, 0x2A, 0x22, 0x00],
        'n' => [0x00, 0x00, 0x3C, 0x22, 0x22, 0x22, 0x22, 0x00],
        'o' => [0x00, 0x00, 0x1C, 0x22, 0x22, 0x22, 0x1C, 0x00],
        'p' => [0x00, 0x00, 0x3C, 0x22, 0x22, 0x3C, 0x20, 0x20],
        'q' => [0x00, 0x00, 0x1E, 0x22, 0x22, 0x1E, 0x02, 0x02],
        'r' => [0x00, 0x00, 0x2C, 0x32, 0x20, 0x20, 0x20, 0x00],
        's' => [0x00, 0x00, 0x1E, 0x20, 0x1C, 0x02, 0x3C, 0x00],
        't' => [0x10, 0x10, 0x3C, 0x10, 0x10, 0x12, 0x0C, 0x00],
        'u' => [0x00, 0x00, 0x22, 0x22, 0x22, 0x26, 0x1A, 0x00],
        'v' => [0x00, 0x00, 0x22, 0x22, 0x14, 0x14, 0x08, 0x00],
        'w' => [0x00, 0x00, 0x22, 0x2A, 0x2A, 0x2A, 0x14, 0x00],
        'x' => [0x00, 0x00, 0x22, 0x14, 0x08, 0x14, 0x22, 0x00],
        'y' => [0x00, 0x00, 0x22, 0x22, 0x22, 0x1E, 0x02, 0x1C],
        'z' => [0x00, 0x00, 0x3E, 0x04, 0x08, 0x10, 0x3E, 0x00],
        '{' => [0x06, 0x08, 0x08, 0x10, 0x08, 0x08, 0x06, 0x00],
        '|' => [0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x00],
        '}' => [0x30, 0x08, 0x08, 0x04, 0x08, 0x08, 0x30, 0x00],
        '~' => [0x00, 0x00, 0x12, 0x2C, 0x00, 0x00, 0x00, 0x00],
        _ => [0x3E, 0x22, 0x2A, 0x22, 0x2A, 0x22, 0x3E, 0x00],
    }
}

#[inline]
pub fn glyph_advance_px(dpi_scale: u32, bold: bool) -> i32 {
    let s = dpi_scale.max(1) as i32;
    if bold {
        7 * s
    } else {
        6 * s
    }
}

#[inline]
pub fn measure_bitmap_text_px(text: &str, dpi_scale: u32, bold: bool) -> i32 {
    (text.chars().count() as i32) * glyph_advance_px(dpi_scale, bold)
}

fn wrap_bitmap_text_lines(
    text: &str,
    max_width_px: i32,
    dpi_scale: u32,
    bold: bool,
) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let adv = glyph_advance_px(dpi_scale, bold).max(1);
    let max_chars = (max_width_px / adv).max(1) as usize;
    let mut out = Vec::new();

    for para in text.split('\n') {
        if para.chars().count() <= max_chars {
            out.push(para.to_owned());
            continue;
        }
        let mut cur = String::new();
        for word in para.split(' ') {
            let candidate_len = if cur.is_empty() {
                word.chars().count()
            } else {
                cur.chars().count() + 1 + word.chars().count()
            };
            if candidate_len <= max_chars {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(word);
            } else {
                if !cur.is_empty() {
                    out.push(cur);
                    cur = String::new();
                }
                let wchars: Vec<char> = word.chars().collect();
                if wchars.len() <= max_chars {
                    cur.push_str(word);
                } else {
                    for chunk in wchars.chunks(max_chars) {
                        out.push(chunk.iter().collect());
                    }
                }
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn draw_bitmap_text_line(
    fb: &mut RgbaFrameBuffer,
    text: &str,
    x: i32,
    y: i32,
    argb: u32,
    dpi_scale: u32,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    clip: ClipRect,
) {
    let s = dpi_scale.max(1) as i32;
    let adv = glyph_advance_px(dpi_scale, bold);
    let mut pen_x = x;
    for ch in text.chars() {
        let rows = ascii_glyph_6x8(ch);
        for (ry, &mask) in rows.iter().enumerate() {
            if mask == 0 {
                continue;
            }
            let shear = if italic && ry < 4 { s } else { 0 };
            for cx in 0..6 {
                if (mask & (1 << (5 - cx))) != 0 {
                    let px = pen_x + cx * s + shear;
                    let py = y + (ry as i32) * s;
                    let w = if bold { 2 * s } else { s };
                    fb.fill_rect_clipped(px, py, w, s, argb, clip);
                }
            }
        }
        pen_x += adv;
    }
    let total_w = pen_x - x;
    if total_w > 0 {
        if underline {
            fb.fill_rect_clipped(x, y + 7 * s, total_w, s, argb, clip);
        }
        if strike {
            fb.fill_rect_clipped(x, y + 3 * s, total_w, s, argb, clip);
        }
    }
}

pub fn draw_cf_icon_glyph(
    fb: &mut RgbaFrameBuffer,
    shape: PixelIconShape,
    x: i32,
    y: i32,
    dpi_scale: u32,
    argb: u32,
    clip: ClipRect,
) {
    let s = dpi_scale.max(1) as i32;
    let pat: [u16; 9] = match shape {
        PixelIconShape::ArrowUp => [
            0b000010000,
            0b000111000,
            0b001111100,
            0b011111110,
            0b000111000,
            0b000111000,
            0b000111000,
            0b000111000,
            0b000000000,
        ],
        PixelIconShape::ArrowDown => [
            0b000111000,
            0b000111000,
            0b000111000,
            0b000111000,
            0b011111110,
            0b001111100,
            0b000111000,
            0b000010000,
            0b000000000,
        ],
        PixelIconShape::ArrowRight => [
            0b000010000,
            0b000011000,
            0b011111100,
            0b011111110,
            0b011111111,
            0b011111110,
            0b011111100,
            0b000011000,
            0b000010000,
        ],
        PixelIconShape::Circle => [
            0b001111100,
            0b011111110,
            0b111111111,
            0b111111111,
            0b111111111,
            0b111111111,
            0b111111111,
            0b011111110,
            0b001111100,
        ],
        PixelIconShape::Flag => [
            0b011111110,
            0b011111100,
            0b011111000,
            0b011111100,
            0b011111110,
            0b010000000,
            0b010000000,
            0b010000000,
            0b111000000,
        ],
        PixelIconShape::TriangleUp => [
            0b000010000,
            0b000111000,
            0b000111000,
            0b001111100,
            0b001111100,
            0b011111110,
            0b011111110,
            0b111111111,
            0b000000000,
        ],
        PixelIconShape::TriangleDown => [
            0b111111111,
            0b011111110,
            0b011111110,
            0b001111100,
            0b001111100,
            0b000111000,
            0b000111000,
            0b000010000,
            0b000000000,
        ],
        PixelIconShape::Dash => [
            0b000000000,
            0b000000000,
            0b000000000,
            0b011111110,
            0b011111110,
            0b011111110,
            0b000000000,
            0b000000000,
            0b000000000,
        ],
        PixelIconShape::Star => [
            0b000010000,
            0b000111000,
            0b111111111,
            0b011111110,
            0b001111100,
            0b011101110,
            0b111000111,
            0b110000011,
            0b000000000,
        ],
        PixelIconShape::BoxFill(level) => {
            let mut rows = [0u16; 9];
            rows[0] = 0b111111111;
            rows[8] = 0b111111111;
            let fill_rows = (level.min(4) as usize) * 2;
            for (ri, slot) in rows.iter_mut().enumerate().take(8).skip(1) {
                let from_bottom = 8 - ri;
                *slot = if from_bottom <= fill_rows {
                    0b111111111
                } else {
                    0b100000001
                };
            }
            rows
        }
    };

    for (ry, &mask) in pat.iter().enumerate() {
        for cx in 0..9 {
            if (mask & (1 << (8 - cx))) != 0 {
                fb.fill_rect_clipped(x + cx * s, y + (ry as i32) * s, s, s, argb, clip);
            }
        }
    }
}

fn map_resolved_icon_to_shape(ic: &ResolvedCfIcon) -> PixelIconShape {
    match ic.icon_set {
        IconSetKind::Arrows3 | IconSetKind::Arrows3Gray => match ic.icon_id {
            0 => PixelIconShape::ArrowDown,
            1 => PixelIconShape::ArrowRight,
            _ => PixelIconShape::ArrowUp,
        },
        IconSetKind::Arrows4 | IconSetKind::Arrows4Gray => match ic.icon_id {
            0 => PixelIconShape::ArrowDown,
            1 | 2 => PixelIconShape::ArrowRight,
            _ => PixelIconShape::ArrowUp,
        },
        IconSetKind::Arrows5 | IconSetKind::Arrows5Gray => match ic.icon_id {
            0 | 1 => PixelIconShape::ArrowDown,
            2 => PixelIconShape::ArrowRight,
            _ => PixelIconShape::ArrowUp,
        },
        IconSetKind::Flags3 => PixelIconShape::Flag,
        IconSetKind::Stars3 => PixelIconShape::Star,
        IconSetKind::Triangles3 => match ic.icon_id {
            0 => PixelIconShape::TriangleDown,
            1 => PixelIconShape::Dash,
            _ => PixelIconShape::TriangleUp,
        },
        IconSetKind::Boxes5 | IconSetKind::Quarters5 | IconSetKind::Rating5 => {
            PixelIconShape::BoxFill(ic.icon_id.min(4))
        }
        IconSetKind::Rating4 => PixelIconShape::BoxFill((ic.icon_id + 1).min(4)),
        _ => PixelIconShape::Circle,
    }
}

fn map_border_edge(
    edge: &BorderEdge,
    theme: &xlsx6_grid::ThemePalette,
) -> Option<(PixelBorderStyle, u32)> {
    let kind = edge.kind?;
    let st = match kind {
        BorderKind::None => return None,
        BorderKind::Thin => PixelBorderStyle::Thin,
        BorderKind::Medium => PixelBorderStyle::Medium,
        BorderKind::Thick => PixelBorderStyle::Thick,
        BorderKind::Double => PixelBorderStyle::Double,
        BorderKind::Dashed => PixelBorderStyle::Dashed,
        BorderKind::Dotted => PixelBorderStyle::Dotted,
    };
    let argb = edge.color.resolve_argb(theme).unwrap_or(0xFF00_0000);
    Some((st, argb))
}

fn luminance_score(argb: u32) -> u32 {
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    299 * r + 587 * g + 114 * b
}

pub fn resolve_shared_border_winner(
    first: Option<(PixelBorderStyle, u32)>,
    second: Option<(PixelBorderStyle, u32)>,
) -> Option<(PixelBorderStyle, u32)> {
    match (first, second) {
        (None, None) => None,
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (Some(a), Some(b)) => {
            let ra = a.0.precedence_rank();
            let rb = b.0.precedence_rank();
            if ra > rb {
                Some(a)
            } else if rb > ra {
                Some(b)
            } else if luminance_score(a.1) <= luminance_score(b.1) {
                Some(a)
            } else {
                Some(b)
            }
        }
    }
}

pub fn draw_border_segment(
    fb: &mut RgbaFrameBuffer,
    seg: &PixelBorderSegment,
    dpi_scale: u32,
    clip: ClipRect,
) {
    let s = dpi_scale.max(1) as i32;
    if seg.is_horizontal {
        let len = seg.x2 - seg.x1;
        if len <= 0 {
            return;
        }
        let y = seg.y1;
        match seg.style {
            PixelBorderStyle::Thin => {
                fb.fill_rect_clipped(seg.x1, y, len, s, seg.color_argb, clip);
            }
            PixelBorderStyle::Medium => {
                fb.fill_rect_clipped(seg.x1, y - s / 2, len, 2 * s, seg.color_argb, clip);
            }
            PixelBorderStyle::Thick => {
                fb.fill_rect_clipped(seg.x1, y - s, len, 3 * s, seg.color_argb, clip);
            }
            PixelBorderStyle::Double => {
                fb.fill_rect_clipped(seg.x1, y - s, len, s, seg.color_argb, clip);
                fb.fill_rect_clipped(seg.x1, y + s, len, s, seg.color_argb, clip);
            }
            PixelBorderStyle::Dashed => {
                let on = 4 * s;
                let period = 6 * s;
                let mut px = seg.x1;
                while px < seg.x2 {
                    let w = on.min(seg.x2 - px);
                    fb.fill_rect_clipped(px, y, w, s, seg.color_argb, clip);
                    px += period;
                }
            }
            PixelBorderStyle::Dotted => {
                let step = 2 * s;
                let mut px = seg.x1;
                while px < seg.x2 {
                    let w = s.min(seg.x2 - px);
                    fb.fill_rect_clipped(px, y, w, s, seg.color_argb, clip);
                    px += step;
                }
            }
        }
    } else {
        let len = seg.y2 - seg.y1;
        if len <= 0 {
            return;
        }
        let x = seg.x1;
        match seg.style {
            PixelBorderStyle::Thin => {
                fb.fill_rect_clipped(x, seg.y1, s, len, seg.color_argb, clip);
            }
            PixelBorderStyle::Medium => {
                fb.fill_rect_clipped(x - s / 2, seg.y1, 2 * s, len, seg.color_argb, clip);
            }
            PixelBorderStyle::Thick => {
                fb.fill_rect_clipped(x - s, seg.y1, 3 * s, len, seg.color_argb, clip);
            }
            PixelBorderStyle::Double => {
                fb.fill_rect_clipped(x - s, seg.y1, s, len, seg.color_argb, clip);
                fb.fill_rect_clipped(x + s, seg.y1, s, len, seg.color_argb, clip);
            }
            PixelBorderStyle::Dashed => {
                let on = 4 * s;
                let period = 6 * s;
                let mut py = seg.y1;
                while py < seg.y2 {
                    let h = on.min(seg.y2 - py);
                    fb.fill_rect_clipped(x, py, s, h, seg.color_argb, clip);
                    py += period;
                }
            }
            PixelBorderStyle::Dotted => {
                let step = 2 * s;
                let mut py = seg.y1;
                while py < seg.y2 {
                    let h = s.min(seg.y2 - py);
                    fb.fill_rect_clipped(x, py, s, h, seg.color_argb, clip);
                    py += step;
                }
            }
        }
    }
}

pub fn rasterize_pixel_canvas_scene(scene: &PixelCanvasScene) -> RgbaFrameBuffer {
    const BG_WHITE: u32 = 0xFFFF_FFFF;
    const GRID_ARGB: u32 = 0xFFE2_E8F0;
    const HDR_BG: u32 = 0xFFF8_FAFC;
    const HDR_SEL_BG: u32 = 0xFFDB_EAFE;
    const HDR_BORDER: u32 = 0xFFCB_D5E1;
    const HDR_TEXT: u32 = 0xFF33_4155;
    const HDR_SEL_TEXT: u32 = 0xFF1D_4ED8;
    const HIDDEN_MARK: u32 = 0xFF0F_172A;
    const NOTE_RED: u32 = 0xFFDC_2626;
    const FREEZE_BAR: u32 = 0xFF64_748B;
    const SEL_RING: u32 = 0xFF25_63EB;
    const SEL_TINT: u32 = 0x1825_63EB;

    let s = scene.dpi_scale.max(1) as i32;
    let mut fb = RgbaFrameBuffer::new(scene.canvas_width, scene.canvas_height, BG_WHITE);
    let full_clip = ClipRect::full(scene.canvas_width, scene.canvas_height);
    let data_clip = ClipRect {
        x: scene.origin_x,
        y: scene.origin_y,
        width: (scene.canvas_width as i32 - scene.origin_x).max(0),
        height: (scene.canvas_height as i32 - scene.origin_y).max(0),
    };

    // Layer 1: Cell background fills
    for cell in &scene.cells {
        if let Some(bg) = cell.bg_argb {
            fb.fill_rect_clipped(cell.x, cell.y, cell.width, cell.height, bg, data_clip);
        }
    }

    // Layer 2: Conditional Formatting DataBars
    for cell in &scene.cells {
        if let Some(ref db) = cell.data_bar {
            let cell_clip = data_clip.intersect(ClipRect {
                x: cell.x,
                y: cell.y,
                width: cell.width,
                height: cell.height,
            });
            fb.fill_rect_clipped(
                db.bar_x,
                db.bar_y,
                db.bar_w,
                db.bar_h,
                db.fill_argb,
                cell_clip,
            );
            if let Some(bcol) = db.border_argb {
                fb.stroke_rect_inside_clipped(
                    db.bar_x, db.bar_y, db.bar_w, db.bar_h, s, bcol, cell_clip,
                );
            }
            if let (Some(ax), Some(acol)) = (db.axis_x, db.axis_argb) {
                fb.fill_rect_clipped(
                    ax,
                    cell.y + s,
                    s,
                    (cell.height - 2 * s).max(0),
                    acol,
                    cell_clip,
                );
            }
        }
    }

    // Layer 3: Gridlines (suppressed under filled/merged/bordered edges)
    if scene.show_gridlines {
        for &(x1, y1, x2, y2) in &scene.gridlines {
            if y1 == y2 {
                fb.fill_rect_clipped(x1, y1, (x2 - x1).max(0), s, GRID_ARGB, data_clip);
            } else {
                fb.fill_rect_clipped(x1, y1, s, (y2 - y1).max(0), GRID_ARGB, data_clip);
            }
        }
    }

    // Layer 4: Conditional Formatting Icons + Clipped Cell Text
    for cell in &scene.cells {
        let cell_clip = data_clip.intersect(ClipRect {
            x: cell.clip_x,
            y: cell.y,
            width: cell.clip_width,
            height: cell.height,
        });
        let mut icon_pad_left = 0i32;
        if let Some((shape, ic_argb)) = cell.icon {
            let iy = cell.y + (cell.height - 9 * s) / 2;
            let ix = cell.x + 3 * s;
            draw_cf_icon_glyph(&mut fb, shape, ix, iy, scene.dpi_scale, ic_argb, cell_clip);
            icon_pad_left = 12 * s;
        }
        if cell.show_value && !cell.text_lines.is_empty() {
            let line_h = 10 * s;
            let glyph_h = 8 * s;
            let block_h = (cell.text_lines.len() as i32) * line_h - (2 * s);
            let pad_x = 3 * s;
            let pad_y = 2 * s;
            let start_y = match cell.v_align {
                VAlign::Top => cell.y + pad_y,
                VAlign::Center => cell.y + (cell.height - block_h) / 2,
                VAlign::Bottom => cell.y + cell.height - pad_y - block_h,
            };
            let btn_pad_right = if cell.autofilter_button.is_some() {
                14 * s
            } else {
                0
            };
            for (li, line) in cell.text_lines.iter().enumerate() {
                let lw = measure_bitmap_text_px(line, scene.dpi_scale, cell.bold);
                let tx = match cell.h_align {
                    HAlign::Right => {
                        cell.x + cell.width - pad_x - btn_pad_right - cell.indent_px - lw
                    }
                    HAlign::Center => {
                        cell.x
                            + icon_pad_left
                            + (cell.width - icon_pad_left - btn_pad_right - lw) / 2
                    }
                    _ => cell.x + pad_x + icon_pad_left + cell.indent_px,
                };
                let ty = start_y + (li as i32) * line_h + (line_h - glyph_h) / 2;
                draw_bitmap_text_line(
                    &mut fb,
                    line,
                    tx,
                    ty,
                    cell.fg_argb,
                    scene.dpi_scale,
                    cell.bold,
                    cell.italic,
                    cell.underline,
                    cell.strike,
                    cell_clip,
                );
            }
        }
    }

    // Layer 5: Shared-edge ECMA-376 resolved borders
    for seg in &scene.borders {
        draw_border_segment(&mut fb, seg, scene.dpi_scale, data_clip);
    }

    // Layer 7: Frozen-pane split bars & active selection ring + autofill handle
    if let Some(fx) = scene.freeze_x {
        fb.fill_rect_clipped(
            fx - s,
            scene.origin_y,
            2 * s,
            scene.canvas_height as i32 - scene.origin_y,
            FREEZE_BAR,
            data_clip,
        );
    }
    if let Some(fy) = scene.freeze_y {
        fb.fill_rect_clipped(
            scene.origin_x,
            fy - s,
            scene.canvas_width as i32 - scene.origin_x,
            2 * s,
            FREEZE_BAR,
            data_clip,
        );
    }
    if let Some(ref sel) = scene.selection {
        let (rx, ry, rw, rh) = sel.range_box;
        if let Some((ax, ay, aw, ah)) = sel.active_box {
            // Tint range outside the active anchor cell
            fb.fill_rect_clipped(rx, ry, rw, (ay - ry).max(0), SEL_TINT, data_clip);
            fb.fill_rect_clipped(
                rx,
                ay + ah,
                rw,
                (ry + rh - (ay + ah)).max(0),
                SEL_TINT,
                data_clip,
            );
            fb.fill_rect_clipped(rx, ay, (ax - rx).max(0), ah, SEL_TINT, data_clip);
            fb.fill_rect_clipped(
                ax + aw,
                ay,
                (rx + rw - (ax + aw)).max(0),
                ah,
                SEL_TINT,
                data_clip,
            );
        } else {
            fb.fill_rect_clipped(rx, ry, rw, rh, SEL_TINT, data_clip);
        }
        let ring = 2 * s;
        fb.stroke_rect_inside_clipped(rx, ry, rw, rh, ring, SEL_RING, data_clip);
        let h_sz = 5 * s;
        let hx = rx + rw - 3 * s;
        let hy = ry + rh - 3 * s;
        fb.fill_rect_clipped(
            hx - s,
            hy - s,
            h_sz + 2 * s,
            h_sz + 2 * s,
            BG_WHITE,
            data_clip,
        );
        fb.fill_rect_clipped(hx, hy, h_sz, h_sz, SEL_RING, data_clip);
    }

    // Layer 6: Cell note triangles & AutoFilter dropdown buttons
    for cell in &scene.cells {
        let cell_clip = data_clip.intersect(ClipRect {
            x: cell.x,
            y: cell.y,
            width: cell.width,
            height: cell.height,
        });
        if cell.has_note {
            let tri = 5 * s;
            for dy in 0..tri {
                let span = tri - dy;
                fb.fill_rect_clipped(
                    cell.x + cell.width - span,
                    cell.y + dy,
                    span,
                    1,
                    NOTE_RED,
                    cell_clip,
                );
            }
        }
        if let Some(is_filtered) = cell.autofilter_button {
            let btn = 12 * s;
            let bx = cell.x + cell.width - btn - 2 * s;
            let by = cell.y + (cell.height - btn) / 2;
            fb.fill_rect_clipped(bx, by, btn, btn, 0xFFF1_F5F9, cell_clip);
            fb.stroke_rect_inside_clipped(bx, by, btn, btn, s, HDR_BORDER, cell_clip);
            for step in 0..3 {
                let cw = (5 - 2 * step) * s;
                let cx = bx + (btn - cw) / 2;
                let cy = by + (4 + step) * s;
                fb.fill_rect_clipped(cx, cy, cw, s, HDR_TEXT, cell_clip);
            }
            if is_filtered {
                fb.fill_rect_clipped(bx + 2 * s, by + 2 * s, 2 * s, 2 * s, SEL_RING, cell_clip);
            }
        }
    }

    // Layer 8: Column & Row Headers + Corner Select-All + Hidden Double-Line Markers
    if scene.show_headers {
        // Top-left corner box
        fb.fill_rect_clipped(0, 0, scene.origin_x, scene.origin_y, HDR_BG, full_clip);
        fb.fill_rect_clipped(
            scene.origin_x - s,
            0,
            s,
            scene.origin_y,
            HDR_BORDER,
            full_clip,
        );
        fb.fill_rect_clipped(
            0,
            scene.origin_y - s,
            scene.origin_x,
            s,
            HDR_BORDER,
            full_clip,
        );
        let tri = 6 * s;
        let tx0 = scene.origin_x - 4 * s - tri;
        let ty0 = scene.origin_y - 4 * s - tri;
        for dy in 0..tri {
            let w = dy + 1;
            fb.fill_rect_clipped(tx0 + tri - w, ty0 + dy, w, 1, 0xFF94_A3B8, full_clip);
        }

        for slot in &scene.cols {
            let is_sel = scene.selected_cols.contains(&(slot.index as u16));
            let bg = if is_sel { HDR_SEL_BG } else { HDR_BG };
            let fg = if is_sel { HDR_SEL_TEXT } else { HDR_TEXT };
            let hclip = ClipRect {
                x: slot.start_px,
                y: 0,
                width: slot.size_px,
                height: scene.origin_y,
            };
            fb.fill_rect_clipped(slot.start_px, 0, slot.size_px, scene.origin_y, bg, hclip);
            fb.fill_rect_clipped(
                slot.start_px + slot.size_px - s,
                0,
                s,
                scene.origin_y,
                HDR_BORDER,
                hclip,
            );
            fb.fill_rect_clipped(
                slot.start_px,
                scene.origin_y - s,
                slot.size_px,
                s,
                if is_sel { SEL_RING } else { HDR_BORDER },
                hclip,
            );
            let lbl = col_to_letters(slot.index as u16);
            let lw = measure_bitmap_text_px(&lbl, scene.dpi_scale, is_sel);
            let lx = slot.start_px + (slot.size_px - lw) / 2;
            let ly = (scene.origin_y - 8 * s) / 2;
            draw_bitmap_text_line(
                &mut fb,
                &lbl,
                lx,
                ly,
                fg,
                scene.dpi_scale,
                is_sel,
                false,
                false,
                false,
                hclip,
            );
            if slot.hidden_before {
                fb.fill_rect_clipped(
                    slot.start_px + s,
                    2 * s,
                    s,
                    scene.origin_y - 4 * s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
            if slot.hidden_after {
                fb.fill_rect_clipped(
                    slot.start_px + slot.size_px - 3 * s,
                    2 * s,
                    s,
                    scene.origin_y - 4 * s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
        }

        for slot in &scene.rows {
            let is_sel = scene.selected_rows.contains(&slot.index);
            let bg = if is_sel { HDR_SEL_BG } else { HDR_BG };
            let fg = if is_sel { HDR_SEL_TEXT } else { HDR_TEXT };
            let hclip = ClipRect {
                x: 0,
                y: slot.start_px,
                width: scene.origin_x,
                height: slot.size_px,
            };
            fb.fill_rect_clipped(0, slot.start_px, scene.origin_x, slot.size_px, bg, hclip);
            fb.fill_rect_clipped(
                0,
                slot.start_px + slot.size_px - s,
                scene.origin_x,
                s,
                HDR_BORDER,
                hclip,
            );
            fb.fill_rect_clipped(
                scene.origin_x - s,
                slot.start_px,
                s,
                slot.size_px,
                if is_sel { SEL_RING } else { HDR_BORDER },
                hclip,
            );
            let lbl = slot.index.to_string();
            let lw = measure_bitmap_text_px(&lbl, scene.dpi_scale, is_sel);
            let lx = (scene.origin_x - lw) / 2;
            let ly = slot.start_px + (slot.size_px - 8 * s) / 2;
            draw_bitmap_text_line(
                &mut fb,
                &lbl,
                lx,
                ly,
                fg,
                scene.dpi_scale,
                is_sel,
                false,
                false,
                false,
                hclip,
            );
            if slot.hidden_before {
                fb.fill_rect_clipped(
                    2 * s,
                    slot.start_px + s,
                    scene.origin_x - 4 * s,
                    s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
            if slot.hidden_after {
                fb.fill_rect_clipped(
                    2 * s,
                    slot.start_px + slot.size_px - 3 * s,
                    scene.origin_x - 4 * s,
                    s,
                    HIDDEN_MARK,
                    hclip,
                );
            }
        }
    }

    fb
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn h_align_code(h: HAlign) -> &'static str {
    match h {
        HAlign::Right => "right",
        HAlign::Center => "center",
        _ => "left",
    }
}

fn v_align_code(v: VAlign) -> &'static str {
    match v {
        VAlign::Top => "top",
        VAlign::Center => "center",
        VAlign::Bottom => "bottom",
    }
}

impl PixelCanvasScene {
    pub fn to_json(&self) -> String {
        let mut j = String::with_capacity(8192);
        let _ = write!(
            j,
            "{{\"sheet_name\":\"{}\",\"dpi_scale\":{},\"canvas_width\":{},\"canvas_height\":{},\"origin_x\":{},\"origin_y\":{},\"show_headers\":{},\"show_gridlines\":{},",
            json_escape(&self.sheet_name),
            self.dpi_scale,
            self.canvas_width,
            self.canvas_height,
            self.origin_x,
            self.origin_y,
            self.show_headers,
            self.show_gridlines
        );
        match self.freeze_x {
            Some(v) => {
                let _ = write!(j, "\"freeze_x\":{},", v);
            }
            None => j.push_str("\"freeze_x\":null,"),
        }
        match self.freeze_y {
            Some(v) => {
                let _ = write!(j, "\"freeze_y\":{},", v);
            }
            None => j.push_str("\"freeze_y\":null,"),
        }

        j.push_str("\"selected_cols\":[");
        for (i, c) in self.selected_cols.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(j, "{}", c);
        }
        j.push_str("],\"selected_rows\":[");
        for (i, r) in self.selected_rows.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(j, "{}", r);
        }
        j.push_str("],\"cols\":[");
        for (i, s) in self.cols.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"index\":{},\"start_px\":{},\"size_px\":{},\"label\":\"{}\",\"hidden_before\":{},\"hidden_after\":{}}}",
                s.index,
                s.start_px,
                s.size_px,
                col_to_letters(s.index as u16),
                s.hidden_before,
                s.hidden_after
            );
        }
        j.push_str("],\"rows\":[");
        for (i, s) in self.rows.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"index\":{},\"start_px\":{},\"size_px\":{},\"label\":\"{}\",\"hidden_before\":{},\"hidden_after\":{}}}",
                s.index, s.start_px, s.size_px, s.index, s.hidden_before, s.hidden_after
            );
        }
        j.push_str("],\"gridlines\":[");
        for (i, &(x1, y1, x2, y2)) in self.gridlines.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(j, "[{},{},{},{}]", x1, y1, x2, y2);
        }
        j.push_str("],\"cells\":[");
        for (i, c) in self.cells.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"row\":{},\"col\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{},\"clip_x\":{},\"clip_width\":{},",
                c.row, c.col, c.x, c.y, c.width, c.height, c.clip_x, c.clip_width
            );
            match c.bg_argb {
                Some(bg) => {
                    let _ = write!(j, "\"bg_argb\":{},", bg);
                }
                None => j.push_str("\"bg_argb\":null,"),
            }
            let _ = write!(
                j,
                "\"fg_argb\":{},\"bold\":{},\"italic\":{},\"underline\":{},\"strike\":{},\"h_align\":\"{}\",\"v_align\":\"{}\",\"wrap_text\":{},\"indent_px\":{},\"show_value\":{},\"has_note\":{},",
                c.fg_argb,
                c.bold,
                c.italic,
                c.underline,
                c.strike,
                h_align_code(c.h_align),
                v_align_code(c.v_align),
                c.wrap_text,
                c.indent_px,
                c.show_value,
                c.has_note
            );
            match c.autofilter_button {
                Some(flt) => {
                    let _ = write!(j, "\"autofilter_button\":{},", flt);
                }
                None => j.push_str("\"autofilter_button\":null,"),
            }
            match c.icon {
                Some((sh, argb)) => {
                    let _ = write!(j, "\"icon\":[\"{}\",{}],", sh.as_code(), argb);
                }
                None => j.push_str("\"icon\":null,"),
            }
            match c.data_bar {
                Some(ref db) => {
                    let _ = write!(
                        j,
                        "\"data_bar\":{{\"bar_x\":{},\"bar_y\":{},\"bar_w\":{},\"bar_h\":{},\"fill_argb\":{},",
                        db.bar_x, db.bar_y, db.bar_w, db.bar_h, db.fill_argb
                    );
                    match db.border_argb {
                        Some(bc) => {
                            let _ = write!(j, "\"border_argb\":{},", bc);
                        }
                        None => j.push_str("\"border_argb\":null,"),
                    }
                    match (db.axis_x, db.axis_argb) {
                        (Some(ax), Some(ac)) => {
                            let _ = write!(j, "\"axis_x\":{},\"axis_argb\":{}}},", ax, ac);
                        }
                        _ => j.push_str("\"axis_x\":null,\"axis_argb\":null},"),
                    }
                }
                None => j.push_str("\"data_bar\":null,"),
            }
            j.push_str("\"text_lines\":[");
            for (li, ln) in c.text_lines.iter().enumerate() {
                if li > 0 {
                    j.push(',');
                }
                let _ = write!(j, "\"{}\"", json_escape(ln));
            }
            j.push_str("]}");
        }
        j.push_str("],\"borders\":[");
        for (i, b) in self.borders.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(
                j,
                "{{\"is_horizontal\":{},\"x1\":{},\"y1\":{},\"x2\":{},\"y2\":{},\"style\":\"{}\",\"color_argb\":{}}}",
                b.is_horizontal,
                b.x1,
                b.y1,
                b.x2,
                b.y2,
                b.style.as_code(),
                b.color_argb
            );
        }
        j.push_str("],\"selection\":");
        match self.selection {
            Some(ref sel) => {
                let (rx, ry, rw, rh) = sel.range_box;
                j.push_str("{\"active_box\":");
                match sel.active_box {
                    Some((ax, ay, aw, ah)) => {
                        let _ = write!(j, "[{},{},{},{}],", ax, ay, aw, ah);
                    }
                    None => j.push_str("null,"),
                }
                let _ = write!(j, "\"range_box\":[{},{},{},{}]}}", rx, ry, rw, rh);
            }
            None => j.push_str("null"),
        }
        j.push('}');
        j
    }
}

fn effective_h_align(h: HAlign, val: &CellValue, show_formulas: bool, has_formula: bool) -> HAlign {
    if show_formulas && has_formula {
        return HAlign::Left;
    }
    match h {
        HAlign::General => match val {
            CellValue::Number(_) => HAlign::Right,
            CellValue::Bool(_) | CellValue::Error(_) => HAlign::Center,
            _ => HAlign::Left,
        },
        explicit => explicit,
    }
}

fn build_data_bar_draw(
    db: &ResolvedDataBar,
    cell_x: i32,
    cell_y: i32,
    cell_w: i32,
    cell_h: i32,
    dpi_scale: u32,
) -> PixelDataBarDraw {
    let s = dpi_scale.max(1) as i32;
    let pad = 2 * s;
    let inner_x = cell_x + pad;
    let inner_w = (cell_w - 2 * pad).max(1);
    let bar_y = cell_y + pad;
    let bar_h = (cell_h - 2 * pad).max(1);

    let axis_offset = ((db.axis_ratio.clamp(0.0, 1.0)) * (inner_w as f64)).round() as i32;
    let bar_span = ((db.bar_length_ratio.clamp(0.0, 1.0)) * (inner_w as f64)).round() as i32;

    let (bx, bw) = if db.is_negative {
        let end = inner_x + axis_offset;
        let start = (end - bar_span).max(inner_x);
        (start, (end - start).max(1))
    } else {
        let start = inner_x + axis_offset;
        let end = (start + bar_span).min(inner_x + inner_w);
        (start, (end - start).max(1))
    };

    let axis_x = if db.axis_ratio > 0.0 && db.axis_ratio < 1.0 && db.axis_argb.is_some() {
        Some(inner_x + axis_offset)
    } else {
        None
    };

    PixelDataBarDraw {
        bar_x: bx,
        bar_y,
        bar_w: bw,
        bar_h,
        fill_argb: db.fill_argb,
        border_argb: db.border_argb,
        axis_x,
        axis_argb: db.axis_argb,
    }
}

impl WorkbookEngine {
    pub fn build_pixel_canvas_scene(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        config: PixelCanvasConfig,
    ) -> Result<PixelCanvasScene, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let s_idx = sid.0 as usize;
        let scale = config.dpi_scale.max(1);
        let s_i32 = scale as i32;

        let origin_x = if config.show_headers {
            (config.header_width_base_px * scale) as i32
        } else {
            0
        };
        let origin_y = if config.show_headers {
            (config.header_height_base_px * scale) as i32
        } else {
            0
        };

        let freeze_pane = self.sheets[s_idx].freeze_pane;
        let freeze_cols = freeze_pane.map(|f| f.x_split).unwrap_or(0);
        let freeze_rows = freeze_pane.map(|f| f.y_split).unwrap_or(0);

        let mut visible_col_indices: Vec<u16> = Vec::new();
        for c in rect.min_col..=rect.max_col {
            if (freeze_cols > 0 && c < rect.min_col + freeze_cols)
                || c >= rect.min_col + freeze_cols + config.scroll_col_offset
            {
                visible_col_indices.push(c);
            }
        }

        let mut visible_row_indices: Vec<u32> = Vec::new();
        for r in rect.min_row..=rect.max_row {
            if (freeze_rows > 0 && r < rect.min_row + freeze_rows)
                || r >= rect.min_row + freeze_rows + config.scroll_row_offset
            {
                visible_row_indices.push(r);
            }
        }

        let is_col_hidden = |sh: &xlsx6_grid::SparseSheet, c: u16| -> (bool, f64) {
            for cw in &sh.col_widths {
                if c >= cw.min_col && c <= cw.max_col {
                    return (cw.hidden || cw.width <= 0.0, cw.width);
                }
            }
            (false, 8.43)
        };

        let mut cols = Vec::new();
        let mut col_geom: HashMap<u16, (i32, i32)> = HashMap::new();
        let mut cur_x = origin_x;
        let mut freeze_x = None;

        for &c in &visible_col_indices {
            let (hid, w_chars) = is_col_hidden(&self.sheets[s_idx], c);
            if hid {
                continue;
            }
            let w_px = quantize_col_width_px(w_chars, scale);
            let hid_before = c > rect.min_col && is_col_hidden(&self.sheets[s_idx], c - 1).0;
            let hid_after = c < rect.max_col && is_col_hidden(&self.sheets[s_idx], c + 1).0;
            cols.push(PixelAxisSlot {
                index: c as u32,
                start_px: cur_x,
                size_px: w_px,
                hidden_before: hid_before,
                hidden_after: hid_after,
            });
            col_geom.insert(c, (cur_x, w_px));
            cur_x += w_px;
            if freeze_cols > 0 && c == rect.min_col + freeze_cols - 1 {
                freeze_x = Some(cur_x);
            }
        }
        let canvas_width = (cur_x.max(origin_x + s_i32)) as u32;

        let mut rows = Vec::new();
        let mut row_geom: HashMap<u32, (i32, i32)> = HashMap::new();
        let mut cur_y = origin_y;
        let mut freeze_y = None;

        for &r in &visible_row_indices {
            if self.sheets[s_idx].is_row_hidden(r) {
                continue;
            }
            let h_pt = self.sheets[s_idx]
                .row_props
                .get(&r)
                .and_then(|rp| rp.height)
                .unwrap_or(self.sheets[s_idx].default_row_height);
            let h_px = quantize_row_height_px(h_pt, scale);
            let hid_before = r > rect.min_row && self.sheets[s_idx].is_row_hidden(r - 1);
            let hid_after = r < rect.max_row && self.sheets[s_idx].is_row_hidden(r + 1);
            rows.push(PixelAxisSlot {
                index: r,
                start_px: cur_y,
                size_px: h_px,
                hidden_before: hid_before,
                hidden_after: hid_after,
            });
            row_geom.insert(r, (cur_y, h_px));
            cur_y += h_px;
            if freeze_rows > 0 && r == rect.min_row + freeze_rows - 1 {
                freeze_y = Some(cur_y);
            }
        }
        let canvas_height = (cur_y.max(origin_y + s_i32)) as u32;

        let mut merge_anchors: HashMap<CellAddr, CellRect> = HashMap::new();
        let mut covered: HashSet<CellAddr> = HashSet::new();
        let mut internal_merge_h_edges: HashSet<(u32, u16)> = HashSet::new();
        let mut internal_merge_v_edges: HashSet<(u32, u16)> = HashSet::new();

        for m in &self.sheets[s_idx].merges {
            if !m.intersects(rect) {
                continue;
            }
            let anchor = CellAddr {
                row: m.min_row.max(rect.min_row),
                col: m.min_col.max(rect.min_col),
            };
            let clipped = CellRect {
                min_row: anchor.row,
                min_col: anchor.col,
                max_row: m.max_row.min(rect.max_row),
                max_col: m.max_col.min(rect.max_col),
            };
            merge_anchors.insert(anchor, clipped);
            for mr in clipped.min_row..=clipped.max_row {
                for mc in clipped.min_col..=clipped.max_col {
                    let pt = CellAddr { row: mr, col: mc };
                    if pt != anchor {
                        covered.insert(pt);
                    }
                    if mr < clipped.max_row {
                        internal_merge_h_edges.insert((mr, mc));
                    }
                    if mc < clipped.max_col {
                        internal_merge_v_edges.insert((mr, mc));
                    }
                }
            }
        }

        let sheet_tables: Vec<xlsx6_grid::TableSpec> = self
            .tables
            .iter()
            .filter(|t| t.sheet_id == sid)
            .cloned()
            .collect();

        let af_spec = self.sheets[s_idx].auto_filter.clone();

        let mut filled_cells: HashSet<CellAddr> = HashSet::new();
        let mut cell_top_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();
        let mut cell_bot_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();
        let mut cell_lft_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();
        let mut cell_rgt_b: HashMap<CellAddr, (PixelBorderStyle, u32)> = HashMap::new();

        for r_slot in &rows {
            let r = r_slot.index;
            for c_slot in &cols {
                let c = c_slot.index as u16;
                let addr = CellAddr { row: r, col: c };
                let mut st = self.resolve_cascaded_cell_style(sid, addr)?;
                for tbl in &sheet_tables {
                    if tbl.rect.contains(addr) {
                        st = resolve_table_cell_style(
                            &st,
                            tbl,
                            config.default_table_style,
                            TableStyleFlags::default(),
                            addr,
                            &self.styles.theme,
                        );
                        break;
                    }
                }
                let ext = self.get_extended_cell_style(sid, addr)?;
                if !ext.matched_rule_priorities.is_empty() {
                    st = ext.effective_style;
                }
                let bg = ext.color_scale_argb.or_else(|| {
                    if let FillSpec::Solid(fc) = st.fill {
                        fc.resolve_argb(&self.styles.theme)
                    } else {
                        None
                    }
                });
                if let Some(argb) = bg {
                    if (argb & 0x00FF_FFFF) != 0x00FF_FFFF {
                        filled_cells.insert(addr);
                    }
                }
                let te = self
                    .get_effective_cell_border(sid, addr, CellSide::Top)
                    .unwrap_or(st.border.top);
                let be = self
                    .get_effective_cell_border(sid, addr, CellSide::Bottom)
                    .unwrap_or(st.border.bottom);
                let le = self
                    .get_effective_cell_border(sid, addr, CellSide::Left)
                    .unwrap_or(st.border.left);
                let re = self
                    .get_effective_cell_border(sid, addr, CellSide::Right)
                    .unwrap_or(st.border.right);

                if let Some(b) = map_border_edge(&te, &self.styles.theme) {
                    cell_top_b.insert(addr, b);
                }
                if let Some(b) = map_border_edge(&be, &self.styles.theme) {
                    cell_bot_b.insert(addr, b);
                }
                if let Some(b) = map_border_edge(&le, &self.styles.theme) {
                    cell_lft_b.insert(addr, b);
                }
                if let Some(b) = map_border_edge(&re, &self.styles.theme) {
                    cell_rgt_b.insert(addr, b);
                }
            }
        }

        // Propagate merged master fill into covered cells for accurate gridline suppression
        for (&anchor, &mrect) in &merge_anchors {
            if filled_cells.contains(&anchor) {
                for mr in mrect.min_row..=mrect.max_row {
                    for mc in mrect.min_col..=mrect.max_col {
                        filled_cells.insert(CellAddr { row: mr, col: mc });
                    }
                }
            }
        }

        let mut cells = Vec::new();
        for r_slot in &rows {
            let r = r_slot.index;
            let ry = r_slot.start_px;
            let rh = r_slot.size_px;
            for (ci_pos, c_slot) in cols.iter().enumerate() {
                let c = c_slot.index as u16;
                let cx = c_slot.start_px;
                let cw = c_slot.size_px;
                let addr = CellAddr { row: r, col: c };
                if covered.contains(&addr) {
                    continue;
                }

                let (box_w, box_h, is_merged) = if let Some(&mrect) = merge_anchors.get(&addr) {
                    let mut mw = 0;
                    for mc in mrect.min_col..=mrect.max_col {
                        if let Some(&(_, w)) = col_geom.get(&mc) {
                            mw += w;
                        }
                    }
                    let mut mh = 0;
                    for mr in mrect.min_row..=mrect.max_row {
                        if let Some(&(_, h)) = row_geom.get(&mr) {
                            mh += h;
                        }
                    }
                    (mw, mh, true)
                } else {
                    (cw, rh, false)
                };

                let mut base_style = self.resolve_cascaded_cell_style(sid, addr)?;
                for tbl in &sheet_tables {
                    if tbl.rect.contains(addr) {
                        base_style = resolve_table_cell_style(
                            &base_style,
                            tbl,
                            config.default_table_style,
                            TableStyleFlags::default(),
                            addr,
                            &self.styles.theme,
                        );
                        break;
                    }
                }
                let ext = self.get_extended_cell_style(sid, addr)?;
                let eff_style = if !ext.matched_rule_priorities.is_empty() {
                    ext.effective_style
                } else {
                    base_style
                };

                let bg_argb = if let Some(cs) = ext.color_scale_argb {
                    Some(cs)
                } else if let FillSpec::Solid(fc) = eff_style.fill {
                    fc.resolve_argb(&self.styles.theme)
                } else {
                    None
                };

                let val = self.sheets[s_idx].get_value(addr);
                let raw_f = self.sheets[s_idx]
                    .get(addr)
                    .and_then(|sc| sc.raw_formula.clone());

                let icon_draw = ext.icon.as_ref().and_then(|ic| {
                    if ic.icon_set == IconSetKind::NoIcons {
                        None
                    } else {
                        Some((map_resolved_icon_to_shape(ic), ic.accent_argb))
                    }
                });
                let show_val = ext.data_bar.as_ref().map(|d| d.show_value).unwrap_or(true)
                    && ext.icon.as_ref().map(|i| i.show_value).unwrap_or(true);

                let icon_pad = if icon_draw.is_some() { 12 * s_i32 } else { 0 };
                let af_button = af_spec.as_ref().and_then(|af| {
                    if r == af.range.min_row && c >= af.range.min_col && c <= af.range.max_col {
                        let rel = c - af.range.min_col;
                        let active = af
                            .columns
                            .iter()
                            .any(|fc| fc.col_id == rel && !fc.hidden_button);
                        Some(active)
                    } else {
                        None
                    }
                });
                let btn_pad = if af_button.is_some() { 14 * s_i32 } else { 0 };
                let indent_px = (eff_style.indent as i32) * 8 * s_i32;

                let avail_content_px = (box_w - 6 * s_i32 - icon_pad - btn_pad - indent_px).max(1);
                let max_num_chars = (avail_content_px
                    / glyph_advance_px(scale, eff_style.font.bold).max(1))
                .max(1) as usize;

                let (raw_display, fmt_color) = if config.show_formulas {
                    if let Some(ref rf) = raw_f {
                        let txt = if rf.starts_with('=') {
                            rf.clone()
                        } else {
                            format!("={}", rf)
                        };
                        (txt, None)
                    } else {
                        let fc = format_cell_value_with_width(
                            &val,
                            eff_style.num_fmt.as_deref(),
                            self.locale,
                            self.date_system,
                            Some(max_num_chars),
                        );
                        (fc.text, fc.color)
                    }
                } else {
                    let width_cap = if matches!(val, CellValue::Number(_)) {
                        Some(max_num_chars)
                    } else {
                        None
                    };
                    let mut fc = format_cell_value_with_width(
                        &val,
                        eff_style.num_fmt.as_deref(),
                        self.locale,
                        self.date_system,
                        width_cap,
                    );
                    if matches!(val, CellValue::Number(_))
                        && fc.text.chars().count() > max_num_chars
                    {
                        fc.text = "#".repeat(max_num_chars);
                    }
                    (fc.text, fc.color)
                };

                let fg_argb = fmt_color
                    .or_else(|| eff_style.font.color.resolve_argb(&self.styles.theme))
                    .unwrap_or(0xFF00_0000);

                let resolved_h = effective_h_align(
                    eff_style.h_align,
                    &val,
                    config.show_formulas,
                    raw_f.is_some(),
                );

                // Compute sibling text overflow across visible contiguous empty unmerged cells
                let (clip_x, clip_w) = if !is_merged
                    && !eff_style.wrap_text
                    && !raw_display.is_empty()
                    && matches!(val, CellValue::Text(_))
                {
                    let needed = measure_bitmap_text_px(&raw_display, scale, eff_style.font.bold)
                        + 6 * s_i32
                        + icon_pad
                        + btn_pad
                        + indent_px;
                    if needed <= box_w {
                        (cx, box_w)
                    } else {
                        let is_empty_vis = |col_idx: u16| -> bool {
                            let na = CellAddr {
                                row: r,
                                col: col_idx,
                            };
                            self.sheets[s_idx].get_value(na).is_blank()
                                && self.sheets[s_idx]
                                    .get(na)
                                    .and_then(|sc| sc.raw_formula.as_ref())
                                    .is_none()
                                && !self.sheets[s_idx].merges.iter().any(|m| m.contains(na))
                        };
                        let mut l_pos = ci_pos;
                        let mut r_pos = ci_pos;
                        let mut span_w = box_w;
                        match resolved_h {
                            HAlign::Right => {
                                while span_w < needed && l_pos > 0 {
                                    let prev_c = cols[l_pos - 1].index as u16;
                                    if prev_c + 1 == (cols[l_pos].index as u16)
                                        && is_empty_vis(prev_c)
                                    {
                                        l_pos -= 1;
                                        span_w += cols[l_pos].size_px;
                                    } else {
                                        break;
                                    }
                                }
                            }
                            HAlign::Center => {
                                let half = (needed - box_w + 1) / 2;
                                let mut lw = 0;
                                while lw < half && l_pos > 0 {
                                    let prev_c = cols[l_pos - 1].index as u16;
                                    if prev_c + 1 == (cols[l_pos].index as u16)
                                        && is_empty_vis(prev_c)
                                    {
                                        l_pos -= 1;
                                        lw += cols[l_pos].size_px;
                                    } else {
                                        break;
                                    }
                                }
                                let mut rw = 0;
                                while rw < half && r_pos + 1 < cols.len() {
                                    let next_c = cols[r_pos + 1].index as u16;
                                    if (cols[r_pos].index as u16) + 1 == next_c
                                        && is_empty_vis(next_c)
                                    {
                                        r_pos += 1;
                                        rw += cols[r_pos].size_px;
                                    } else {
                                        break;
                                    }
                                }
                                span_w = box_w + lw + rw;
                            }
                            _ => {
                                while span_w < needed && r_pos + 1 < cols.len() {
                                    let next_c = cols[r_pos + 1].index as u16;
                                    if (cols[r_pos].index as u16) + 1 == next_c
                                        && is_empty_vis(next_c)
                                    {
                                        r_pos += 1;
                                        span_w += cols[r_pos].size_px;
                                    } else {
                                        break;
                                    }
                                }
                            }
                        }
                        (cols[l_pos].start_px, span_w)
                    }
                } else {
                    (cx, box_w)
                };

                let text_lines = if raw_display.is_empty() {
                    Vec::new()
                } else if eff_style.wrap_text {
                    wrap_bitmap_text_lines(
                        &raw_display,
                        avail_content_px,
                        scale,
                        eff_style.font.bold,
                    )
                } else {
                    vec![raw_display]
                };

                let db_draw = ext
                    .data_bar
                    .as_ref()
                    .map(|db| build_data_bar_draw(db, cx, ry, box_w, box_h, scale));

                let has_note = config.show_notes_indicators
                    && self.editor_meta.cell_notes.contains_key(&(sid, addr));

                cells.push(PixelCellDraw {
                    row: r,
                    col: c,
                    x: cx,
                    y: ry,
                    width: box_w,
                    height: box_h,
                    clip_x,
                    clip_width: clip_w,
                    bg_argb,
                    fg_argb,
                    bold: eff_style.font.bold,
                    italic: eff_style.font.italic,
                    underline: eff_style.font.underline,
                    strike: eff_style.font.strike,
                    h_align: resolved_h,
                    v_align: eff_style.v_align,
                    wrap_text: eff_style.wrap_text,
                    indent_px,
                    text_lines,
                    data_bar: db_draw,
                    icon: icon_draw,
                    show_value: show_val,
                    has_note,
                    autofilter_button: af_button,
                });
            }
        }

        // Resolve shared horizontal and vertical border winners + suppressed gridlines
        let show_gridlines = config
            .show_gridlines_override
            .unwrap_or(self.sheets[s_idx].show_grid_lines);
        let mut borders = Vec::new();
        let mut gridlines = Vec::new();

        // Horizontal boundaries: top of row 0, shared between rows[i] and rows[i+1], bottom of last row
        for (ri, r_slot) in rows.iter().enumerate() {
            let r = r_slot.index;
            if ri == 0 {
                for c_slot in &cols {
                    let c = c_slot.index as u16;
                    let addr = CellAddr { row: r, col: c };
                    if let Some((st, col_argb)) = cell_top_b.get(&addr).copied() {
                        borders.push(PixelBorderSegment {
                            is_horizontal: true,
                            x1: c_slot.start_px,
                            y1: r_slot.start_px,
                            x2: c_slot.start_px + c_slot.size_px,
                            y2: r_slot.start_px,
                            style: st,
                            color_argb: col_argb,
                        });
                    }
                }
            }
            let edge_y = r_slot.start_px + r_slot.size_px - s_i32;
            let next_r = rows.get(ri + 1).map(|s| s.index);
            for c_slot in &cols {
                let c = c_slot.index as u16;
                if internal_merge_h_edges.contains(&(r, c)) {
                    continue;
                }
                let addr_above = CellAddr { row: r, col: c };
                let b_above = cell_bot_b.get(&addr_above).copied();
                let b_below = next_r
                    .filter(|&nr| nr == r + 1)
                    .and_then(|nr| cell_top_b.get(&CellAddr { row: nr, col: c }).copied());

                if let Some((st, col_argb)) = resolve_shared_border_winner(b_above, b_below) {
                    borders.push(PixelBorderSegment {
                        is_horizontal: true,
                        x1: c_slot.start_px,
                        y1: edge_y,
                        x2: c_slot.start_px + c_slot.size_px,
                        y2: edge_y,
                        style: st,
                        color_argb: col_argb,
                    });
                } else if show_gridlines {
                    let below_filled = next_r
                        .map(|nr| filled_cells.contains(&CellAddr { row: nr, col: c }))
                        .unwrap_or(false);
                    if !filled_cells.contains(&addr_above) && !below_filled {
                        gridlines.push((
                            c_slot.start_px,
                            edge_y,
                            c_slot.start_px + c_slot.size_px,
                            edge_y,
                        ));
                    }
                }
            }
        }

        // Vertical boundaries: left of col 0, shared between cols[j] and cols[j+1], right of last col
        for (ci, c_slot) in cols.iter().enumerate() {
            let c = c_slot.index as u16;
            if ci == 0 {
                for r_slot in &rows {
                    let r = r_slot.index;
                    let addr = CellAddr { row: r, col: c };
                    if let Some((st, col_argb)) = cell_lft_b.get(&addr).copied() {
                        borders.push(PixelBorderSegment {
                            is_horizontal: false,
                            x1: c_slot.start_px,
                            y1: r_slot.start_px,
                            x2: c_slot.start_px,
                            y2: r_slot.start_px + r_slot.size_px,
                            style: st,
                            color_argb: col_argb,
                        });
                    }
                }
            }
            let edge_x = c_slot.start_px + c_slot.size_px - s_i32;
            let next_c = cols.get(ci + 1).map(|s| s.index as u16);
            for r_slot in &rows {
                let r = r_slot.index;
                if internal_merge_v_edges.contains(&(r, c)) {
                    continue;
                }
                let addr_left = CellAddr { row: r, col: c };
                let b_left = cell_rgt_b.get(&addr_left).copied();
                let b_right = next_c
                    .filter(|&nc| nc == c + 1)
                    .and_then(|nc| cell_lft_b.get(&CellAddr { row: r, col: nc }).copied());

                if let Some((st, col_argb)) = resolve_shared_border_winner(b_left, b_right) {
                    borders.push(PixelBorderSegment {
                        is_horizontal: false,
                        x1: edge_x,
                        y1: r_slot.start_px,
                        x2: edge_x,
                        y2: r_slot.start_px + r_slot.size_px,
                        style: st,
                        color_argb: col_argb,
                    });
                } else if show_gridlines {
                    let right_filled = next_c
                        .map(|nc| filled_cells.contains(&CellAddr { row: r, col: nc }))
                        .unwrap_or(false);
                    if !filled_cells.contains(&addr_left) && !right_filled {
                        gridlines.push((
                            edge_x,
                            r_slot.start_px,
                            edge_x,
                            r_slot.start_px + r_slot.size_px,
                        ));
                    }
                }
            }
        }

        // Active selection pixel bounding box
        let mut selected_cols = Vec::new();
        let mut selected_rows = Vec::new();
        let selection = config.active_selection.and_then(|(active_addr, sel_rect)| {
            for sc in sel_rect.min_col..=sel_rect.max_col {
                selected_cols.push(sc);
            }
            for sr in sel_rect.min_row..=sel_rect.max_row {
                selected_rows.push(sr);
            }
            let mut min_px = i32::MAX;
            let mut min_py = i32::MAX;
            let mut max_px = i32::MIN;
            let mut max_py = i32::MIN;
            for sr in sel_rect.min_row..=sel_rect.max_row {
                if let Some(&(ry, rh)) = row_geom.get(&sr) {
                    min_py = min_py.min(ry);
                    max_py = max_py.max(ry + rh);
                }
            }
            for sc in sel_rect.min_col..=sel_rect.max_col {
                if let Some(&(cx, cw)) = col_geom.get(&sc) {
                    min_px = min_px.min(cx);
                    max_px = max_px.max(cx + cw);
                }
            }
            if min_px >= max_px || min_py >= max_py {
                return None;
            }
            let active_rect = self.sheets[s_idx]
                .merges
                .iter()
                .find(|m| m.contains(active_addr))
                .copied()
                .unwrap_or(CellRect {
                    min_row: active_addr.row,
                    min_col: active_addr.col,
                    max_row: active_addr.row,
                    max_col: active_addr.col,
                });
            let mut ax0 = i32::MAX;
            let mut ay0 = i32::MAX;
            let mut ax1 = i32::MIN;
            let mut ay1 = i32::MIN;
            for ar in active_rect.min_row..=active_rect.max_row {
                if let Some(&(ry, rh)) = row_geom.get(&ar) {
                    ay0 = ay0.min(ry);
                    ay1 = ay1.max(ry + rh);
                }
            }
            for ac in active_rect.min_col..=active_rect.max_col {
                if let Some(&(cx, cw)) = col_geom.get(&ac) {
                    ax0 = ax0.min(cx);
                    ax1 = ax1.max(cx + cw);
                }
            }
            let active_box = if ax0 < ax1 && ay0 < ay1 {
                Some((ax0, ay0, ax1 - ax0, ay1 - ay0))
            } else {
                None
            };
            Some(PixelSelectionOverlay {
                active_box,
                range_box: (min_px, min_py, max_px - min_px, max_py - min_py),
            })
        });

        let _ = SheetId(0);
        Ok(PixelCanvasScene {
            sheet_name: self.sheets[s_idx].name.clone(),
            dpi_scale: scale,
            canvas_width,
            canvas_height,
            origin_x,
            origin_y,
            show_headers: config.show_headers,
            show_gridlines,
            freeze_x,
            freeze_y,
            cols,
            rows,
            selected_cols,
            selected_rows,
            gridlines,
            cells,
            borders,
            selection,
        })
    }

    pub fn render_viewport_to_rgba(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        config: PixelCanvasConfig,
    ) -> Result<RgbaFrameBuffer, EngineError> {
        let scene = self.build_pixel_canvas_scene(sheet, rect, config)?;
        Ok(rasterize_pixel_canvas_scene(&scene))
    }

    pub fn render_viewport_to_png_bytes(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        config: PixelCanvasConfig,
    ) -> Result<Vec<u8>, EngineError> {
        let fb = self.render_viewport_to_rgba(sheet, rect, config)?;
        Ok(fb.to_png_bytes())
    }
}
