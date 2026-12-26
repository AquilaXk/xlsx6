//! Full ECMA-376 DrawingML (`xl/drawings/drawing*.xml`) parser, serializer, and pure-Rust
//! embedded media decoder (PNG/BMP/JPEG header & raster decode) for shapes, text boxes,
//! connectors, images, and chart frames anchored on worksheets.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use std::collections::BTreeMap;
use std::fmt::Write;

use xlsx6_grid::ThemePalette;
use xlsx6_ooxml::{
    get_attr_local, parse_drawingml_color_xml, xml_escape, xml_unescape, DrawingColorSpec,
    OoxmlError, XmlEvent, XmlTokenReader,
};

use crate::pixel_rasterizer::{decode_png_to_rgba, ClipRect, RgbaFrameBuffer};
use crate::ttf_engine::FontRegistry;
use crate::vector_canvas::{
    blend_pixel_cov, draw_truetype_text_clipped, fill_polygon_aa, fill_rect_f64_aa,
    fill_rounded_rect_aa, stroke_line_aa,
};

/// EMU (English Metric Units) per typographic point (`1 pt = 12,700 EMU`).
pub const EMU_PER_PT: f64 = 12_700.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnchorCellPoint {
    pub col: u16,     // 0-based DrawingML column index
    pub col_off: i64, // EMU offset from column left
    pub row: u32,     // 0-based DrawingML row index
    pub row_off: i64, // EMU offset from row top
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DrawingAnchorKind {
    TwoCell {
        from: AnchorCellPoint,
        to: AnchorCellPoint,
    },
    OneCell {
        from: AnchorCellPoint,
        ext_cx: i64,
        ext_cy: i64,
    },
    Absolute {
        pos_x: i64,
        pos_y: i64,
        ext_cx: i64,
        ext_cy: i64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PresetGeometry {
    Rect,
    RoundRect,
    Ellipse,
    Triangle,
    RightArrow,
    Line,
    Diamond,
}

impl PresetGeometry {
    pub fn from_ooxml(s: &str) -> Self {
        match s {
            "roundRect" => Self::RoundRect,
            "ellipse" => Self::Ellipse,
            "triangle" => Self::Triangle,
            "rightArrow" => Self::RightArrow,
            "line" | "straightConnector1" => Self::Line,
            "diamond" => Self::Diamond,
            _ => Self::Rect,
        }
    }

    pub fn as_ooxml(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::RoundRect => "roundRect",
            Self::Ellipse => "ellipse",
            Self::Triangle => "triangle",
            Self::RightArrow => "rightArrow",
            Self::Line => "line",
            Self::Diamond => "diamond",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum DrawingObjectKind {
    Shape {
        name: String,
        prst_geom: PresetGeometry,
        fill_color: Option<DrawingColorSpec>,
        stroke_color: Option<DrawingColorSpec>,
        stroke_width_emu: i64,
        text: String,
        text_color: Option<DrawingColorSpec>,
    },
    Picture {
        name: String,
        rel_id: String,
    },
    ChartFrame {
        name: String,
        chart_rel_id: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrawingAnchorObject {
    pub anchor: DrawingAnchorKind,
    pub object: DrawingObjectKind,
}

/// Decoded embedded image metadata and optional RGBA pixels (PNG / uncompressed BMP).
#[derive(Debug, Clone)]
pub struct DecodedMediaImage {
    pub width: u32,
    pub height: u32,
    pub format: MediaImageFormat,
    pub rgba: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaImageFormat {
    Png,
    Bmp,
    Jpeg,
    Unknown,
}

/// Parses an ECMA-376 `xl/drawings/drawing*.xml` part into typed `DrawingAnchorObject` entries.
pub fn parse_drawing_xml(xml: &str) -> Result<Vec<DrawingAnchorObject>, OoxmlError> {
    let mut reader = XmlTokenReader::new(xml)?;
    let mut objects = Vec::new();

    let mut anchor_mode = "";
    let mut in_from = false;
    let mut in_to = false;
    let mut coord_tag = "";
    let mut from_pt = AnchorCellPoint {
        col: 0,
        col_off: 0,
        row: 0,
        row_off: 0,
    };
    let mut to_pt = from_pt;
    let mut abs_pos = (0i64, 0i64);
    let mut ext_sz = (1_800_000i64, 1_200_000i64);

    let mut cur_obj_type = "";
    let mut obj_name = String::new();
    let mut prst_geom = PresetGeometry::Rect;
    let mut rel_id = String::new();
    let mut fill_color: Option<DrawingColorSpec> = None;
    let mut stroke_color: Option<DrawingColorSpec> = None;
    let mut stroke_width_emu = 12_700i64;
    let mut text_parts: Vec<String> = Vec::new();
    let mut in_ln = false;
    let mut in_solid_fill = false;
    let mut in_text_t = false;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                ..
            } => match local_name {
                "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor" => {
                    anchor_mode = local_name;
                    from_pt = AnchorCellPoint {
                        col: 0,
                        col_off: 0,
                        row: 0,
                        row_off: 0,
                    };
                    to_pt = from_pt;
                    cur_obj_type = "";
                    obj_name.clear();
                    prst_geom = PresetGeometry::Rect;
                    rel_id.clear();
                    fill_color = None;
                    stroke_color = None;
                    stroke_width_emu = 12_700;
                    text_parts.clear();
                }
                "from" => in_from = true,
                "to" => in_to = true,
                "col" | "colOff" | "row" | "rowOff" if in_from || in_to => coord_tag = local_name,
                "pos" if anchor_mode == "absoluteAnchor" => {
                    abs_pos.0 = get_attr_local(attrs_raw, "x")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    abs_pos.1 = get_attr_local(attrs_raw, "y")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                }
                "ext" if anchor_mode == "oneCellAnchor" || anchor_mode == "absoluteAnchor" => {
                    ext_sz.0 = get_attr_local(attrs_raw, "cx")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(ext_sz.0);
                    ext_sz.1 = get_attr_local(attrs_raw, "cy")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(ext_sz.1);
                }
                "sp" | "cxnSp" => cur_obj_type = "shape",
                "pic" => cur_obj_type = "pic",
                "graphicFrame" => cur_obj_type = "chart",
                "cNvPr" => {
                    if let Some(n) = get_attr_local(attrs_raw, "name") {
                        obj_name = xml_unescape(n);
                    }
                }
                "prstGeom" => {
                    if let Some(p) = get_attr_local(attrs_raw, "prst") {
                        prst_geom = PresetGeometry::from_ooxml(p);
                    }
                }
                "ln" => {
                    in_ln = true;
                    if let Some(w) = get_attr_local(attrs_raw, "w").and_then(|s| s.parse().ok()) {
                        stroke_width_emu = w;
                    }
                }
                "solidFill" => in_solid_fill = true,
                "srgbClr" | "schemeClr" | "prstClr" if in_solid_fill => {
                    let frag = format!("<a:{} {}/>", local_name, attrs_raw);
                    if let Some(col) = parse_drawingml_color_xml(&frag) {
                        if in_ln {
                            stroke_color = Some(col);
                        } else if fill_color.is_none() {
                            fill_color = Some(col);
                        }
                    }
                }
                "blip" => {
                    if let Some(rid) = get_attr_local(attrs_raw, "embed") {
                        rel_id = rid.to_owned();
                    }
                }
                "chart" => {
                    if let Some(rid) = get_attr_local(attrs_raw, "id") {
                        rel_id = rid.to_owned();
                    }
                }
                "t" => in_text_t = true,
                _ => {}
            },
            XmlEvent::Text(txt) => {
                if !coord_tag.is_empty() {
                    let t = txt.trim();
                    let target = if in_from { &mut from_pt } else { &mut to_pt };
                    match coord_tag {
                        "col" => target.col = t.parse().unwrap_or(0),
                        "colOff" => target.col_off = t.parse().unwrap_or(0),
                        "row" => target.row = t.parse().unwrap_or(0),
                        "rowOff" => target.row_off = t.parse().unwrap_or(0),
                        _ => {}
                    }
                } else if in_text_t {
                    text_parts.push(xml_unescape(txt));
                }
            }
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "col" | "colOff" | "row" | "rowOff" => coord_tag = "",
                "from" => in_from = false,
                "to" => in_to = false,
                "ln" => in_ln = false,
                "solidFill" => in_solid_fill = false,
                "t" => in_text_t = false,
                "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor" => {
                    let anchor = match anchor_mode {
                        "twoCellAnchor" => DrawingAnchorKind::TwoCell {
                            from: from_pt,
                            to: to_pt,
                        },
                        "oneCellAnchor" => DrawingAnchorKind::OneCell {
                            from: from_pt,
                            ext_cx: ext_sz.0,
                            ext_cy: ext_sz.1,
                        },
                        _ => DrawingAnchorKind::Absolute {
                            pos_x: abs_pos.0,
                            pos_y: abs_pos.1,
                            ext_cx: ext_sz.0,
                            ext_cy: ext_sz.1,
                        },
                    };
                    let object = match cur_obj_type {
                        "pic" => DrawingObjectKind::Picture {
                            name: obj_name.clone(),
                            rel_id: rel_id.clone(),
                        },
                        "chart" => DrawingObjectKind::ChartFrame {
                            name: obj_name.clone(),
                            chart_rel_id: rel_id.clone(),
                        },
                        _ => DrawingObjectKind::Shape {
                            name: obj_name.clone(),
                            prst_geom,
                            fill_color: fill_color.clone(),
                            stroke_color: stroke_color.clone(),
                            stroke_width_emu,
                            text: text_parts.join(""),
                            text_color: None,
                        },
                    };
                    objects.push(DrawingAnchorObject { anchor, object });
                    anchor_mode = "";
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(objects)
}

/// Serializes `DrawingAnchorObject` entries back to ECMA-376 `xdr:wsDr` DrawingML XML.
pub fn write_drawing_xml(objects: &[DrawingAnchorObject]) -> String {
    let mut xml = String::with_capacity(objects.len() * 256 + 256);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    xml.push_str(
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
    );
    for (idx, obj) in objects.iter().enumerate() {
        match obj.anchor {
            DrawingAnchorKind::TwoCell { from, to } => {
                let _ = write!(
                    xml,
                    "<xdr:twoCellAnchor><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:from><xdr:to><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:to>",
                    from.col, from.col_off, from.row, from.row_off, to.col, to.col_off, to.row, to.row_off
                );
                write_drawing_object_xml(&mut xml, idx + 2, &obj.object);
                xml.push_str("<xdr:clientData/></xdr:twoCellAnchor>");
            }
            DrawingAnchorKind::OneCell {
                from,
                ext_cx,
                ext_cy,
            } => {
                let _ = write!(
                    xml,
                    "<xdr:oneCellAnchor><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:from><xdr:ext cx=\"{}\" cy=\"{}\"/>",
                    from.col, from.col_off, from.row, from.row_off, ext_cx, ext_cy
                );
                write_drawing_object_xml(&mut xml, idx + 2, &obj.object);
                xml.push_str("<xdr:clientData/></xdr:oneCellAnchor>");
            }
            DrawingAnchorKind::Absolute {
                pos_x,
                pos_y,
                ext_cx,
                ext_cy,
            } => {
                let _ = write!(
                    xml,
                    "<xdr:absoluteAnchor><xdr:pos x=\"{}\" y=\"{}\"/><xdr:ext cx=\"{}\" cy=\"{}\"/>",
                    pos_x, pos_y, ext_cx, ext_cy
                );
                write_drawing_object_xml(&mut xml, idx + 2, &obj.object);
                xml.push_str("<xdr:clientData/></xdr:absoluteAnchor>");
            }
        }
    }
    xml.push_str("</xdr:wsDr>");
    xml
}

fn write_drawing_object_xml(xml: &mut String, id: usize, obj: &DrawingObjectKind) {
    match obj {
        DrawingObjectKind::Shape {
            name,
            prst_geom,
            fill_color,
            stroke_color,
            stroke_width_emu,
            text,
            ..
        } => {
            let _ = write!(
                xml,
                "<xdr:sp><xdr:nvSpPr><xdr:cNvPr id=\"{}\" name=\"{}\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>",
                id,
                xml_escape(name),
                prst_geom.as_ooxml()
            );
            if let Some(ref fc) = fill_color {
                let _ = write!(xml, "<a:solidFill>{}</a:solidFill>", fc.to_drawingml_xml());
            }
            if let Some(ref sc) = stroke_color {
                let _ = write!(
                    xml,
                    "<a:ln w=\"{}\"><a:solidFill>{}</a:solidFill></a:ln>",
                    stroke_width_emu,
                    sc.to_drawingml_xml()
                );
            }
            xml.push_str("</xdr:spPr>");
            if !text.is_empty() {
                let _ = write!(
                    xml,
                    "<xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></xdr:txBody>",
                    xml_escape(text)
                );
            }
            xml.push_str("</xdr:sp>");
        }
        DrawingObjectKind::Picture { name, rel_id } => {
            let _ = write!(
                xml,
                "<xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"{}\" name=\"{}\"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed=\"{}\"/></xdr:blipFill><xdr:spPr/></xdr:pic>",
                id,
                xml_escape(name),
                xml_escape(rel_id)
            );
        }
        DrawingObjectKind::ChartFrame { name, chart_rel_id } => {
            let _ = write!(
                xml,
                "<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{}\" name=\"{}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{}\"/></a:graphicData></a:graphic></xdr:graphicFrame>",
                id,
                xml_escape(name),
                xml_escape(chart_rel_id)
            );
        }
    }
}

/// Pure-Rust decoder for embedded OOXML media bytes (`xl/media/*`: PNG, BMP, JPEG header).
pub fn decode_embedded_media(bytes: &[u8]) -> DecodedMediaImage {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        if let Ok((w, h, rgba)) = decode_png_to_rgba(bytes) {
            return DecodedMediaImage {
                width: w,
                height: h,
                format: MediaImageFormat::Png,
                rgba: Some(rgba),
            };
        }
    }
    if bytes.len() >= 54 && &bytes[..2] == b"BM" {
        let off = u32::from_le_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]) as usize;
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
        let h_raw = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
        let h = h_raw.unsigned_abs();
        let bpp = u16::from_le_bytes([bytes[28], bytes[29]]);
        let comp = u32::from_le_bytes([bytes[30], bytes[31], bytes[32], bytes[33]]);
        if comp == 0 && (bpp == 24 || bpp == 32) && w <= 4096 && h <= 4096 {
            let bytes_per_px = (bpp / 8) as usize;
            let row_stride = ((w as usize * bytes_per_px) + 3) & !3;
            if off.saturating_add(row_stride.saturating_mul(h as usize)) <= bytes.len() {
                let mut rgba = vec![255u8; (w as usize) * (h as usize) * 4];
                for y in 0..(h as usize) {
                    let src_y = if h_raw > 0 { (h as usize - 1) - y } else { y };
                    let srow = off + src_y * row_stride;
                    for x in 0..(w as usize) {
                        let si = srow + x * bytes_per_px;
                        let di = (y * (w as usize) + x) * 4;
                        rgba[di] = bytes[si + 2];
                        rgba[di + 1] = bytes[si + 1];
                        rgba[di + 2] = bytes[si];
                        rgba[di + 3] = if bytes_per_px == 4 {
                            bytes[si + 3]
                        } else {
                            255
                        };
                    }
                }
                return DecodedMediaImage {
                    width: w,
                    height: h,
                    format: MediaImageFormat::Bmp,
                    rgba: Some(rgba),
                };
            }
        }
        return DecodedMediaImage {
            width: w,
            height: h,
            format: MediaImageFormat::Bmp,
            rgba: None,
        };
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        if let Some(decoded) = crate::jpeg_decode::decode_jpeg_to_rgba(bytes) {
            return DecodedMediaImage {
                width: decoded.width,
                height: decoded.height,
                format: MediaImageFormat::Jpeg,
                rgba: Some(decoded.rgba),
            };
        }
        // Fallback: parse JPEG SOF0/SOF2 dimensions if scan decode was unsupported
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if marker == 0xC0 || marker == 0xC2 {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                return DecodedMediaImage {
                    width: w,
                    height: h,
                    format: MediaImageFormat::Jpeg,
                    rgba: None,
                };
            }
            let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if seg_len < 2 {
                break;
            }
            i += 2 + seg_len;
        }
    }
    DecodedMediaImage {
        width: 0,
        height: 0,
        format: MediaImageFormat::Unknown,
        rgba: None,
    }
}

/// Decoded worksheet background `<picture r:id="..."/>` tile image in RGBA8 with physical tile size in points.
#[derive(Debug, Clone)]
pub struct SheetBackgroundPicture {
    /// Decoded image width in pixels.
    pub width: u32,
    /// Decoded image height in pixels.
    pub height: u32,
    /// Row-major RGBA8 pixels (`width * height * 4`).
    pub rgba: Vec<u8>,
    /// Repeating tile width in typographic points.
    pub tile_w_pt: f64,
    /// Repeating tile height in typographic points.
    pub tile_h_pt: f64,
}

/// Resolves and decodes a worksheet's `<picture r:id="..."/>` tiled background image from preserved OOXML parts.
pub fn extract_sheet_background_picture(
    preserved_parts: &BTreeMap<String, Vec<u8>>,
    sheet_index: usize,
) -> Option<SheetBackgroundPicture> {
    let rels_key = format!("xl/worksheets/_rels/sheet{}.xml.rels", sheet_index + 1);
    let rels_raw = preserved_parts.get(&rels_key).or_else(|| {
        preserved_parts
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&rels_key))
            .map(|(_, v)| v)
    })?;
    let rels_xml = std::str::from_utf8(rels_raw).ok()?;

    let mut reader = XmlTokenReader::new(rels_xml).ok()?;
    let mut target_opt: Option<String> = None;
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "Relationship",
                attrs_raw,
                ..
            } => {
                let ty = get_attr_local(attrs_raw, "Type").unwrap_or("");
                if ty.ends_with("/image") {
                    if let Some(t) = get_attr_local(attrs_raw, "Target") {
                        target_opt = Some(xml_unescape(t));
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    let target = target_opt?;
    let cleaned = target.trim_start_matches('/');
    let media_key = if let Some(rest) = cleaned.strip_prefix("../") {
        format!("xl/{}", rest)
    } else if cleaned.starts_with("xl/") {
        cleaned.to_owned()
    } else {
        format!("xl/worksheets/{}", cleaned)
    };
    let raw_bytes = preserved_parts.get(&media_key)?;

    if raw_bytes.len() >= 4 && raw_bytes[0] == 0xFF && raw_bytes[1] == 0xD8 {
        let dec = crate::jpeg_decode::decode_jpeg_to_rgba(raw_bytes)?;
        let (tile_w_pt, tile_h_pt) = match dec.density_units {
            1 if dec.x_density > 1 && dec.y_density > 1 => (
                (dec.width as f64) * 72.0 / (dec.x_density as f64),
                (dec.height as f64) * 72.0 / (dec.y_density as f64),
            ),
            2 if dec.x_density > 1 && dec.y_density > 1 => (
                (dec.width as f64) * 72.0 / ((dec.x_density as f64) * 2.54),
                (dec.height as f64) * 72.0 / ((dec.y_density as f64) * 2.54),
            ),
            _ if dec.x_density <= 1 && dec.y_density <= 1 => (
                (dec.width as f64) * 0.100065,
                (dec.height as f64) * 0.100065,
            ),
            _ => ((dec.width as f64) * 0.75, (dec.height as f64) * 0.75),
        };
        return Some(SheetBackgroundPicture {
            width: dec.width,
            height: dec.height,
            rgba: dec.rgba,
            tile_w_pt: tile_w_pt.max(4.0),
            tile_h_pt: tile_h_pt.max(4.0),
        });
    }

    let decoded = decode_embedded_media(raw_bytes);
    let rgba = decoded.rgba?;
    if decoded.width == 0 || decoded.height == 0 {
        return None;
    }
    Some(SheetBackgroundPicture {
        width: decoded.width,
        height: decoded.height,
        rgba,
        tile_w_pt: ((decoded.width as f64) * 0.75).max(4.0),
        tile_h_pt: ((decoded.height as f64) * 0.75).max(4.0),
    })
}

/// Resolved DrawingML anchor object attached to a worksheet alongside any embedded media bytes.
#[derive(Debug, Clone)]
pub struct SheetDrawingItem {
    pub anchor: DrawingAnchorKind,
    pub object: DrawingObjectKind,
    pub media_bytes: Option<Vec<u8>>,
}

fn resolve_drawing_rel_target(base_part: &str, target: &str) -> String {
    let trimmed = target.trim_start_matches('/');
    if target.starts_with('/') {
        return trimmed.to_owned();
    }
    let mut stack: Vec<&str> = base_part.split('/').collect();
    if !stack.is_empty() {
        stack.pop();
    }
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.join("/")
}

/// Extracts and parses all DrawingML shapes, textboxes, and anchored pictures attached to
/// worksheet `sheet_index` (0-based) from `preserved_parts`.
pub fn extract_sheet_drawings_from_parts(
    preserved_parts: &BTreeMap<String, Vec<u8>>,
    sheet_index: usize,
) -> Vec<SheetDrawingItem> {
    let sheet_part = format!("xl/worksheets/sheet{}.xml", sheet_index + 1);
    let rels_key = format!("xl/worksheets/_rels/sheet{}.xml.rels", sheet_index + 1);
    let Some(rels_raw) = preserved_parts.get(&rels_key).or_else(|| {
        preserved_parts
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&rels_key))
            .map(|(_, v)| v)
    }) else {
        return Vec::new();
    };
    let Ok(rels_xml) = std::str::from_utf8(rels_raw) else {
        return Vec::new();
    };

    let mut drawing_parts = Vec::new();
    if let Ok(mut reader) = XmlTokenReader::new(rels_xml) {
        while let Ok(ev) = reader.next_event() {
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name: "Relationship",
                    attrs_raw,
                    ..
                } => {
                    let ty = get_attr_local(attrs_raw, "Type").unwrap_or("");
                    if ty.ends_with("/drawing") {
                        if let Some(target) = get_attr_local(attrs_raw, "Target") {
                            let resolved =
                                resolve_drawing_rel_target(&sheet_part, &xml_unescape(target));
                            if !drawing_parts.contains(&resolved) {
                                drawing_parts.push(resolved);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let mut items = Vec::new();
    for dpart in drawing_parts {
        let Some(dbytes) = preserved_parts.get(&dpart) else {
            continue;
        };
        let Ok(dxml) = std::str::from_utf8(dbytes) else {
            continue;
        };
        let Ok(objs) = parse_drawing_xml(dxml) else {
            continue;
        };
        let drels_key = dpart.replace("xl/drawings/", "xl/drawings/_rels/") + ".rels";
        let drels_map = preserved_parts
            .get(&drels_key)
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(parse_drawing_rels_map)
            .unwrap_or_default();

        for obj in objs {
            match &obj.object {
                DrawingObjectKind::ChartFrame { .. } => {
                    // Charts are rendered by the dedicated chart pipeline in Pass 8.
                    continue;
                }
                DrawingObjectKind::Picture { rel_id, .. } => {
                    let media_bytes = drels_map.get(rel_id).and_then(|tgt| {
                        let media_key = resolve_drawing_rel_target(&dpart, tgt);
                        preserved_parts.get(&media_key).cloned()
                    });
                    items.push(SheetDrawingItem {
                        anchor: obj.anchor,
                        object: obj.object,
                        media_bytes,
                    });
                }
                DrawingObjectKind::Shape { .. } => {
                    items.push(SheetDrawingItem {
                        anchor: obj.anchor,
                        object: obj.object,
                        media_bytes: None,
                    });
                }
            }
        }
    }
    items
}

/// Blits a decoded RGBA image onto `fb` using bilinear interpolation inside `(x, y, w, h)`.
#[allow(clippy::too_many_arguments)]
pub fn blit_scaled_rgba_image(
    fb: &mut RgbaFrameBuffer,
    src_w: u32,
    src_h: u32,
    src_rgba: &[u8],
    dst_x: i32,
    dst_y: i32,
    dst_w: i32,
    dst_h: i32,
    clip: ClipRect,
) {
    if src_w == 0 || src_h == 0 || dst_w <= 0 || dst_h <= 0 {
        return;
    }
    let eff = clip.intersect(ClipRect::full(fb.width, fb.height));
    let x0 = dst_x.max(eff.x);
    let y0 = dst_y.max(eff.y);
    let x1 = (dst_x + dst_w).min(eff.x + eff.width);
    let y1 = (dst_y + dst_h).min(eff.y + eff.height);

    let sw_i = src_w as usize;
    let sh_i = src_h as usize;
    let max_sx = (sw_i - 1) as f64;
    let max_sy = (sh_i - 1) as f64;
    let scale_x = (src_w as f64) / (dst_w as f64);
    let scale_y = (src_h as f64) / (dst_h as f64);

    for py in y0..y1 {
        let fy = (((py - dst_y) as f64 + 0.5) * scale_y - 0.5).clamp(0.0, max_sy);
        let y_lo = fy.floor() as usize;
        let y_hi = (y_lo + 1).min(sh_i - 1);
        let wy = fy - (y_lo as f64);
        let iwy = 1.0 - wy;

        for px in x0..x1 {
            let fx = (((px - dst_x) as f64 + 0.5) * scale_x - 0.5).clamp(0.0, max_sx);
            let x_lo = fx.floor() as usize;
            let x_hi = (x_lo + 1).min(sw_i - 1);
            let wx = fx - (x_lo as f64);
            let iwx = 1.0 - wx;

            let i00 = (y_lo * sw_i + x_lo) * 4;
            let i10 = (y_lo * sw_i + x_hi) * 4;
            let i01 = (y_hi * sw_i + x_lo) * 4;
            let i11 = (y_hi * sw_i + x_hi) * 4;
            if i11 + 3 >= src_rgba.len() {
                continue;
            }
            let w00 = iwx * iwy;
            let w10 = wx * iwy;
            let w01 = iwx * wy;
            let w11 = wx * wy;
            let r = (src_rgba[i00] as f64 * w00
                + src_rgba[i10] as f64 * w10
                + src_rgba[i01] as f64 * w01
                + src_rgba[i11] as f64 * w11)
                .round()
                .clamp(0.0, 255.0) as u32;
            let g = (src_rgba[i00 + 1] as f64 * w00
                + src_rgba[i10 + 1] as f64 * w10
                + src_rgba[i01 + 1] as f64 * w01
                + src_rgba[i11 + 1] as f64 * w11)
                .round()
                .clamp(0.0, 255.0) as u32;
            let b = (src_rgba[i00 + 2] as f64 * w00
                + src_rgba[i10 + 2] as f64 * w10
                + src_rgba[i01 + 2] as f64 * w01
                + src_rgba[i11 + 2] as f64 * w11)
                .round()
                .clamp(0.0, 255.0) as u32;
            let a = (src_rgba[i00 + 3] as f64 * w00
                + src_rgba[i10 + 3] as f64 * w10
                + src_rgba[i01 + 3] as f64 * w01
                + src_rgba[i11 + 3] as f64 * w11)
                .round()
                .clamp(0.0, 255.0) as u32;
            if a > 0 {
                let argb = (a << 24) | (r << 16) | (g << 8) | b;
                blend_pixel_cov(fb, px, py, argb, 255, eff);
            }
        }
    }
}

/// Rasterizes a parsed DrawingML `DrawingObjectKind::Shape` onto `fb` with anti-aliased geometry & TrueType text.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_drawing_shape(
    obj: &DrawingObjectKind,
    theme: &ThemePalette,
    fb: &mut RgbaFrameBuffer,
    fonts: &mut FontRegistry,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    dpi_scale: f64,
    clip: ClipRect,
) {
    let DrawingObjectKind::Shape {
        prst_geom,
        fill_color,
        stroke_color,
        stroke_width_emu,
        text,
        text_color,
        ..
    } = obj
    else {
        return;
    };
    let fill = fill_color.as_ref().map(|c| c.resolve_argb(theme));
    let stroke = stroke_color.as_ref().map(|c| c.resolve_argb(theme));
    let sw = ((*stroke_width_emu as f64 / EMU_PER_PT) * dpi_scale).clamp(0.75, 8.0);

    match prst_geom {
        PresetGeometry::Rect => {
            if let Some(fc) = fill {
                fill_rect_f64_aa(fb, x, y, w, h, fc, clip);
            }
            if let Some(sc) = stroke {
                stroke_line_aa(fb, x, y, x + w, y, sw, sc, clip);
                stroke_line_aa(fb, x, y + h, x + w, y + h, sw, sc, clip);
                stroke_line_aa(fb, x, y, x, y + h, sw, sc, clip);
                stroke_line_aa(fb, x + w, y, x + w, y + h, sw, sc, clip);
            }
        }
        PresetGeometry::RoundRect => {
            if let Some(fc) = fill {
                fill_rounded_rect_aa(fb, x, y, w, h, (w.min(h) * 0.14).max(3.0), fc, clip);
            }
        }
        PresetGeometry::Diamond => {
            let pts = [
                (x + w * 0.5, y),
                (x + w, y + h * 0.5),
                (x + w * 0.5, y + h),
                (x, y + h * 0.5),
            ];
            if let Some(fc) = fill {
                fill_polygon_aa(fb, &pts, fc, clip);
            }
        }
        PresetGeometry::Triangle => {
            let pts = [(x + w * 0.5, y), (x + w, y + h), (x, y + h)];
            if let Some(fc) = fill {
                fill_polygon_aa(fb, &pts, fc, clip);
            }
        }
        PresetGeometry::RightArrow => {
            let shaft_y0 = y + h * 0.28;
            let shaft_y1 = y + h * 0.72;
            let head_x = x + w * 0.62;
            let pts = [
                (x, shaft_y0),
                (head_x, shaft_y0),
                (head_x, y),
                (x + w, y + h * 0.5),
                (head_x, y + h),
                (head_x, shaft_y1),
                (x, shaft_y1),
            ];
            if let Some(fc) = fill {
                fill_polygon_aa(fb, &pts, fc, clip);
            }
        }
        PresetGeometry::Line => {
            if let Some(sc) = stroke.or(fill) {
                stroke_line_aa(fb, x, y, x + w, y + h, sw, sc, clip);
            }
        }
        PresetGeometry::Ellipse => {
            let cx = x + w * 0.5;
            let cy = y + h * 0.5;
            let rx = w * 0.5;
            let ry = h * 0.5;
            let mut pts = Vec::with_capacity(48);
            for i in 0..48 {
                let a = 2.0 * std::f64::consts::PI * (i as f64 / 48.0);
                pts.push((cx + rx * a.cos(), cy + ry * a.sin()));
            }
            if let Some(fc) = fill {
                fill_polygon_aa(fb, &pts, fc, clip);
            }
        }
    }

    if !text.is_empty() {
        let fg = text_color
            .as_ref()
            .map(|c| c.resolve_argb(theme))
            .unwrap_or(0xFF00_0000);
        let fpx = (10.0 * dpi_scale).clamp(7.0, 24.0) as f32;
        let tw = fonts.measure_text_px(text, "Liberation Sans", fpx, false, false) as f64;
        draw_truetype_text_clipped(
            fb,
            fonts,
            text,
            "Liberation Sans",
            fpx,
            false,
            false,
            false,
            false,
            (x + (w - tw) * 0.5) as f32,
            (y + (h + fpx as f64 * 0.7) * 0.5) as f32,
            fg,
            clip,
        );
    }
}

/// Resolves all `rId -> target` entries in a `.rels` XML part (`xl/drawings/_rels/drawing1.xml.rels`).
pub fn parse_drawing_rels_map(rels_xml: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(mut reader) = XmlTokenReader::new(rels_xml) else {
        return map;
    };
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "Relationship",
                attrs_raw,
                ..
            } => {
                if let (Some(id), Some(target)) = (
                    get_attr_local(attrs_raw, "Id"),
                    get_attr_local(attrs_raw, "Target"),
                ) {
                    map.insert(id.to_owned(), target.to_owned());
                }
            }
            _ => {}
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawingml_shape_and_picture_xml_roundtrip_and_rasterize() {
        let objs = vec![
            DrawingAnchorObject {
                anchor: DrawingAnchorKind::TwoCell {
                    from: AnchorCellPoint {
                        col: 1,
                        col_off: 0,
                        row: 1,
                        row_off: 0,
                    },
                    to: AnchorCellPoint {
                        col: 5,
                        col_off: 0,
                        row: 6,
                        row_off: 0,
                    },
                },
                object: DrawingObjectKind::Shape {
                    name: "CalloutBox".to_owned(),
                    prst_geom: PresetGeometry::RoundRect,
                    fill_color: Some(DrawingColorSpec::srgb(0x1F497D)),
                    stroke_color: Some(DrawingColorSpec::srgb(0x0F172A)),
                    stroke_width_emu: 19_050,
                    text: "Executive KPI".to_owned(),
                    text_color: Some(DrawingColorSpec::srgb(0xFFFFFF)),
                },
            },
            DrawingAnchorObject {
                anchor: DrawingAnchorKind::OneCell {
                    from: AnchorCellPoint {
                        col: 6,
                        col_off: 0,
                        row: 1,
                        row_off: 0,
                    },
                    ext_cx: 1_905_000,
                    ext_cy: 1_270_000,
                },
                object: DrawingObjectKind::Picture {
                    name: "Logo".to_owned(),
                    rel_id: "rId1".to_owned(),
                },
            },
        ];

        let xml = write_drawing_xml(&objs);
        let parsed = parse_drawing_xml(&xml).expect("parse drawing XML");
        assert_eq!(parsed.len(), 2);

        let mut fb = RgbaFrameBuffer::new(200, 120, 0xFFFF_FFFF);
        let mut fonts = FontRegistry::load_system_defaults();
        rasterize_drawing_shape(
            &objs[0].object,
            &ThemePalette::default(),
            &mut fb,
            &mut fonts,
            20.0,
            20.0,
            160.0,
            80.0,
            1.0,
            ClipRect::full(200, 120),
        );
        assert_eq!(fb.get_rgba(30, 30), [0x1F, 0x49, 0x7D, 0xFF]);
    }
}
