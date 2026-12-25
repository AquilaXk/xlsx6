use xlsx6_grid::{
    col_to_letters, BorderEdge, BorderKind, CellAddr, CellRect, CellValue, HAlign, IconSetKind,
    ResolvedCfIcon, ResolvedDataBar, SheetId, VAlign,
};
use xlsx6_ooxml::{crc32_ieee, deflate_compress, deflate_decompress};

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

    pub fn from_png_bytes(png: &[u8]) -> Result<Self, crate::RasterError> {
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

pub fn decode_png_to_rgba(png: &[u8]) -> Result<(u32, u32, Vec<u8>), crate::RasterError> {
    decode_png_to_rgba_inner(png).map_err(crate::RasterError::InvalidPng)
}

fn decode_png_to_rgba_inner(png: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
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

/// Configuration for integer-snapped pixel viewport rasterization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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

impl PixelCanvasConfig {
    /// Returns default pixel viewport configuration (`dpi_scale = 1`, headers visible).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the integer DPI scale factor (`1` = 96 DPI, `2` = 192 DPI).
    pub fn with_dpi_scale(mut self, dpi_scale: u32) -> Self {
        self.dpi_scale = dpi_scale;
        self
    }

    /// Controls whether row/column headers are drawn.
    pub fn with_show_headers(mut self, show_headers: bool) -> Self {
        self.show_headers = show_headers;
        self
    }

    /// Overrides worksheet gridline visibility.
    pub fn with_show_gridlines_override(mut self, override_gridlines: Option<bool>) -> Self {
        self.show_gridlines_override = override_gridlines;
        self
    }

    /// Controls whether raw formulas are shown instead of evaluated values.
    pub fn with_show_formulas(mut self, show_formulas: bool) -> Self {
        self.show_formulas = show_formulas;
        self
    }

    /// Controls whether note indicators are drawn.
    pub fn with_show_notes_indicators(mut self, show_notes: bool) -> Self {
        self.show_notes_indicators = show_notes;
        self
    }

    /// Sets the active cell and selection highlight rectangle.
    pub fn with_active_selection(mut self, selection: Option<(CellAddr, CellRect)>) -> Self {
        self.active_selection = selection;
        self
    }

    /// Sets scroll offsets in rows and columns.
    pub fn with_scroll_offset(mut self, row_offset: u32, col_offset: u16) -> Self {
        self.scroll_row_offset = row_offset;
        self.scroll_col_offset = col_offset;
        self
    }

    /// Sets base header width and height in unscaled pixels.
    pub fn with_header_dimensions(mut self, width_base_px: u32, height_base_px: u32) -> Self {
        self.header_width_base_px = width_base_px;
        self.header_height_base_px = height_base_px;
        self
    }

    /// Sets the fallback built-in table style name.
    pub fn with_default_table_style(mut self, style_name: &'static str) -> Self {
        self.default_table_style = style_name;
        self
    }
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
    let base = xlsx6_edit::geometry::col_width_chars_to_px(width_chars, 7.0, 1.0) as i32;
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

pub(super) fn map_border_edge(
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

mod scene_builder;
mod scene_raster;
pub use scene_builder::{
    build_pixel_canvas_scene, render_viewport_to_png_bytes, render_viewport_to_rgba,
};
pub use scene_raster::rasterize_pixel_canvas_scene;
