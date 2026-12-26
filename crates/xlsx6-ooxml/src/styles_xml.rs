use crate::{extract_attr, extract_tag_bodies, xml_escape, xml_unescape};
use std::fmt::Write;
use xlsx6_grid::{
    BorderEdge, BorderKind, BorderSpec, ColorSpec, DxfAlignOverride, DxfBorderOverride,
    DxfEdgeOverride, DxfFillOverride, DxfFontOverride, DxfNumFmtOverride, DxfSpec, FillSpec,
    FontSpec, HAlign, PackedXf, StyleRegistry, ThemePalette, VAlign,
};

pub fn build_styles_xml(reg: &StyleRegistry) -> String {
    let mut xml = String::with_capacity(2048);
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );

    let num_fmts = reg.custom_num_fmts();
    if !num_fmts.is_empty() {
        let _ = write!(xml, "<numFmts count=\"{}\">", num_fmts.len());
        for (id, code) in num_fmts {
            let _ = write!(
                xml,
                "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>",
                id,
                xml_escape(code)
            );
        }
        xml.push_str("</numFmts>");
    }

    let fonts = reg.fonts();
    let _ = write!(xml, "<fonts count=\"{}\">", fonts.len());
    for f in fonts {
        xml.push_str("<font>");
        if f.bold {
            xml.push_str("<b/>");
        }
        if f.italic {
            xml.push_str("<i/>");
        }
        if f.strike {
            xml.push_str("<strike/>");
        }
        if f.underline {
            xml.push_str("<u/>");
        }
        let sz = (f.size_half_pt as f64) * 0.5;
        if sz.fract() == 0.0 {
            let _ = write!(xml, "<sz val=\"{}\"/>", sz as u16);
        } else {
            let _ = write!(xml, "<sz val=\"{}\"/>", sz);
        }
        write_color_tag(&mut xml, "color", f.color, &reg.theme);
        let _ = write!(xml, "<name val=\"{}\"/>", xml_escape(&f.name));
        xml.push_str("</font>");
    }
    xml.push_str("</fonts>");

    let fills = reg.fills();
    let _ = write!(xml, "<fills count=\"{}\">", fills.len());
    for fill in fills {
        match fill {
            FillSpec::None => {
                xml.push_str("<fill><patternFill patternType=\"none\"/></fill>");
            }
            FillSpec::Gray125 => {
                xml.push_str("<fill><patternFill patternType=\"gray125\"/></fill>");
            }
            FillSpec::Solid(c) => {
                xml.push_str("<fill><patternFill patternType=\"solid\">");
                write_color_tag(&mut xml, "fgColor", *c, &reg.theme);
                xml.push_str("<bgColor indexed=\"64\"/></patternFill></fill>");
            }
        }
    }
    xml.push_str("</fills>");

    let borders = reg.borders();
    let _ = write!(xml, "<borders count=\"{}\">", borders.len());
    for b in borders {
        xml.push_str("<border>");
        write_border_edge(&mut xml, "left", b.left, &reg.theme);
        write_border_edge(&mut xml, "right", b.right, &reg.theme);
        write_border_edge(&mut xml, "top", b.top, &reg.theme);
        write_border_edge(&mut xml, "bottom", b.bottom, &reg.theme);
        xml.push_str("<diagonal/></border>");
    }
    xml.push_str("</borders>");

    xml.push_str(
        "<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>",
    );

    let xfs = reg.xfs();
    let _ = write!(xml, "<cellXfs count=\"{}\">", xfs.len());
    for xf in xfs {
        let nf = xf.num_fmt_id();
        let fn_id = xf.font_id();
        let fl_id = xf.fill_id();
        let bd_id = xf.border_id();
        let _ = write!(
            xml,
            "<xf numFmtId=\"{}\" fontId=\"{}\" fillId=\"{}\" borderId=\"{}\" xfId=\"0\"",
            nf, fn_id, fl_id, bd_id
        );
        if nf != 0 {
            xml.push_str(" applyNumberFormat=\"1\"");
        }
        if fn_id != 0 {
            xml.push_str(" applyFont=\"1\"");
        }
        if fl_id != 0 {
            xml.push_str(" applyFill=\"1\"");
        }
        if bd_id != 0 {
            xml.push_str(" applyBorder=\"1\"");
        }
        if xf.has_align() {
            xml.push_str(" applyAlignment=\"1\"><alignment");
            if let Some(h) = xf.h_align().as_ooxml_str() {
                let _ = write!(xml, " horizontal=\"{}\"", h);
            }
            if let Some(v) = xf.v_align().as_ooxml_str() {
                let _ = write!(xml, " vertical=\"{}\"", v);
            }
            if xf.wrap_text() {
                xml.push_str(" wrapText=\"1\"");
            }
            if xf.indent() > 0 {
                let _ = write!(xml, " indent=\"{}\"", xf.indent());
            }
            xml.push_str("/></xf>");
        } else {
            xml.push_str("/>");
        }
    }
    xml.push_str("</cellXfs>");
    xml.push_str(
        "<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>",
    );
    let dxfs = reg.dxfs();
    if !dxfs.is_empty() {
        let _ = write!(xml, "<dxfs count=\"{}\">", dxfs.len());
        for dxf in dxfs {
            write_dxf_element(&mut xml, dxf, &reg.theme);
        }
        xml.push_str("</dxfs>");
    }
    if !reg.custom_indexed_colors.is_empty() {
        xml.push_str("<colors><indexedColors>");
        for &argb in &reg.custom_indexed_colors {
            let _ = write!(xml, "<rgbColor rgb=\"{:08X}\"/>", argb);
        }
        xml.push_str("</indexedColors></colors>");
    }
    xml.push_str("</styleSheet>");
    xml
}

fn write_color_tag(xml: &mut String, tag: &str, color: ColorSpec, _theme: &ThemePalette) {
    match color {
        ColorSpec::Auto => {}
        ColorSpec::Argb(v) => {
            let _ = write!(xml, "<{} rgb=\"{:08X}\"/>", tag, v);
        }
        ColorSpec::Indexed(idx) => {
            let _ = write!(xml, "<{} indexed=\"{}\"/>", tag, idx);
        }
        ColorSpec::Theme { index, tint_bp } => {
            if tint_bp == 0 {
                let _ = write!(xml, "<{} theme=\"{}\"/>", tag, index);
            } else {
                let tint = (tint_bp as f64) / 10_000.0;
                let _ = write!(xml, "<{} theme=\"{}\" tint=\"{}\"/>", tag, index, tint);
            }
        }
    }
}

fn write_border_edge(xml: &mut String, side: &str, edge: BorderEdge, theme: &ThemePalette) {
    match edge.kind {
        None | Some(BorderKind::None) => {
            let _ = write!(xml, "<{}/>", side);
        }
        Some(kind) => {
            let _ = write!(xml, "<{} style=\"{}\">", side, kind.as_ooxml_str());
            if edge.color == ColorSpec::Auto {
                xml.push_str("<color auto=\"1\"/>");
            } else {
                write_color_tag(xml, "color", edge.color, theme);
            }
            let _ = write!(xml, "</{}>", side);
        }
    }
}

pub fn parse_theme_xml(xml: &str) -> ThemePalette {
    let mut palette = ThemePalette::default();
    let slots = [
        ("a:lt1", 0usize),
        ("a:dk1", 1),
        ("a:lt2", 2),
        ("a:dk2", 3),
        ("a:accent1", 4),
        ("a:accent2", 5),
        ("a:accent3", 6),
        ("a:accent4", 7),
        ("a:accent5", 8),
        ("a:accent6", 9),
        ("a:hlink", 10),
        ("a:folHlink", 11),
    ];
    for (tag, idx) in slots {
        let open = format!("<{}", tag);
        let close = format!("</{}>", tag);
        if let Some(body) = extract_tag_bodies(xml, &open, &close).into_iter().next() {
            if let Some(pos) = body.find("val=\"") {
                let rest = &body[pos + 5..];
                if let Some(end) = rest.find('"') {
                    let val = &rest[..end];
                    if val.len() == 6 {
                        if let Ok(rgb) = u32::from_str_radix(val, 16) {
                            palette.colors_argb[idx] = 0xFF00_0000 | rgb;
                            continue;
                        }
                    }
                }
            }
            if let Some(pos) = body.find("lastClr=\"") {
                let rest = &body[pos + 9..];
                if let Some(end) = rest.find('"') {
                    let val = &rest[..end];
                    if val.len() == 6 {
                        if let Ok(rgb) = u32::from_str_radix(val, 16) {
                            palette.colors_argb[idx] = 0xFF00_0000 | rgb;
                        }
                    }
                }
            }
        }
    }
    palette
}

pub fn parse_styles_xml(xml: &str, theme: ThemePalette) -> StyleRegistry {
    let mut reg = StyleRegistry::empty_for_import();
    reg.theme = theme;

    if let Some(nf_block) = extract_tag_bodies(xml, "<numFmts", "</numFmts>")
        .into_iter()
        .next()
    {
        for tag in extract_self_or_open_tags(nf_block, "<numFmt") {
            let id = extract_attr(tag, "numFmtId").and_then(|s| s.parse::<u16>().ok());
            let code = extract_attr(tag, "formatCode").map(xml_unescape);
            if let (Some(i), Some(c)) = (id, code) {
                reg.register_explicit_num_fmt(i, c);
            }
        }
    }

    if let Some(fonts_block) = extract_tag_bodies(xml, "<fonts", "</fonts>")
        .into_iter()
        .next()
    {
        for f_body in extract_tag_bodies(fonts_block, "<font", "</font>") {
            let mut spec = FontSpec {
                bold: parse_tri_bool_tag(f_body, "b").unwrap_or(false),
                italic: parse_tri_bool_tag(f_body, "i").unwrap_or(false),
                underline: parse_tri_bool_tag(f_body, "u").unwrap_or(false),
                strike: parse_tri_bool_tag(f_body, "strike").unwrap_or(false),
                ..FontSpec::default()
            };
            if let Some(sz_tag) = extract_self_or_open_tags(f_body, "<sz").into_iter().next() {
                if let Some(sz) = extract_attr(sz_tag, "val").and_then(|v| v.parse::<f64>().ok()) {
                    spec.size_half_pt = (sz * 2.0).round() as u16;
                }
            }
            if let Some(nm_tag) = extract_self_or_open_tags(f_body, "<name")
                .into_iter()
                .next()
            {
                if let Some(nm) = extract_attr(nm_tag, "val") {
                    spec.name = xml_unescape(nm);
                }
            }
            if let Some(c_tag) = extract_self_or_open_tags(f_body, "<color")
                .into_iter()
                .next()
            {
                spec.color = parse_color_attrs(c_tag);
            }
            reg.push_font_preserve(spec);
        }
    }
    if reg.fonts().is_empty() {
        reg.push_font_preserve(FontSpec::default());
    }

    if let Some(fills_block) = extract_tag_bodies(xml, "<fills", "</fills>")
        .into_iter()
        .next()
    {
        for fl_body in extract_tag_bodies(fills_block, "<fill", "</fill>") {
            let ptype = extract_self_or_open_tags(fl_body, "<patternFill")
                .into_iter()
                .next()
                .and_then(|t| extract_attr(t, "patternType"))
                .unwrap_or("none");
            let fill = match ptype {
                "gray125" => FillSpec::Gray125,
                "solid" => {
                    let c = extract_self_or_open_tags(fl_body, "<fgColor")
                        .into_iter()
                        .next()
                        .map(parse_color_attrs)
                        .unwrap_or(ColorSpec::Auto);
                    FillSpec::Solid(c)
                }
                _ => FillSpec::None,
            };
            reg.push_fill_preserve(fill);
        }
    }
    if reg.fills().is_empty() {
        reg.push_fill_preserve(FillSpec::None);
        reg.push_fill_preserve(FillSpec::Gray125);
    }

    if let Some(borders_block) = extract_tag_bodies(xml, "<borders", "</borders>")
        .into_iter()
        .next()
    {
        for b_body in extract_tag_bodies(borders_block, "<border", "</border>") {
            let spec = BorderSpec {
                left: parse_edge(b_body, "left"),
                right: parse_edge(b_body, "right"),
                top: parse_edge(b_body, "top"),
                bottom: parse_edge(b_body, "bottom"),
            };
            reg.push_border_preserve(spec);
        }
    }
    if reg.borders().is_empty() {
        reg.push_border_preserve(BorderSpec::default());
    }

    let mut style_xfs: Vec<(u16, u16, u16, u16)> = Vec::new();
    if let Some(sxfs_block) = extract_tag_bodies(xml, "<cellStyleXfs", "</cellStyleXfs>")
        .into_iter()
        .next()
    {
        for tag in extract_self_or_open_tags(sxfs_block, "<xf") {
            let s_nf = extract_attr(tag, "numFmtId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            let s_fn = extract_attr(tag, "fontId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            let s_fl = extract_attr(tag, "fillId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            let s_bd = extract_attr(tag, "borderId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            style_xfs.push((s_nf, s_fn, s_fl, s_bd));
        }
    }

    if let Some(xfs_block) = extract_tag_bodies(xml, "<cellXfs", "</cellXfs>")
        .into_iter()
        .next()
    {
        let mut cursor = xfs_block;
        while let Some(pos) = cursor.find("<xf") {
            let rest = &cursor[pos..];
            let gt = match rest.find('>') {
                Some(g) => g,
                None => break,
            };
            let header = &rest[..gt];
            let self_closed = header.ends_with('/');
            let (align_body, next_cursor) = if self_closed {
                ("", &rest[gt + 1..])
            } else {
                let after = &rest[gt + 1..];
                match after.find("</xf>") {
                    Some(end) => (&after[..end], &after[end + 5..]),
                    None => ("", &rest[gt + 1..]),
                }
            };
            cursor = next_cursor;

            let mut nf = extract_attr(header, "numFmtId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            let mut fn_id = extract_attr(header, "fontId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            let mut fl_id = extract_attr(header, "fillId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            let mut bd_id = extract_attr(header, "borderId")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            let xf_id = extract_attr(header, "xfId")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            if xf_id > 0 {
                if let Some(&(s_nf, s_fn, s_fl, s_bd)) = style_xfs.get(xf_id) {
                    let inherit_slot = |attr: &str, own: u16, base: u16| -> u16 {
                        match extract_attr(header, attr) {
                            Some("0") | Some("false") => base,
                            Some("1") | Some("true") => own,
                            _ => {
                                if own == 0 && base > 0 {
                                    base
                                } else {
                                    own
                                }
                            }
                        }
                    };
                    nf = inherit_slot("applyNumberFormat", nf, s_nf);
                    fn_id = inherit_slot("applyFont", fn_id, s_fn);
                    fl_id = inherit_slot("applyFill", fl_id, s_fl);
                    bd_id = inherit_slot("applyBorder", bd_id, s_bd);
                }
            }

            let mut h_align = HAlign::General;
            let mut v_align = VAlign::Bottom;
            let mut wrap = false;
            let mut indent = 0u8;
            let mut has_align = false;

            if let Some(al_tag) = extract_self_or_open_tags(align_body, "<alignment")
                .into_iter()
                .next()
            {
                has_align = true;
                if let Some(h) = extract_attr(al_tag, "horizontal") {
                    h_align = HAlign::from_ooxml_str(h);
                }
                if let Some(v) = extract_attr(al_tag, "vertical") {
                    v_align = VAlign::from_ooxml_str(v);
                }
                if let Some(w) = extract_attr(al_tag, "wrapText") {
                    wrap = w == "1" || w.eq_ignore_ascii_case("true");
                }
                if let Some(ind) = extract_attr(al_tag, "indent").and_then(|s| s.parse::<u8>().ok())
                {
                    indent = ind;
                }
            }

            reg.push_xf_preserve(PackedXf::pack(
                nf, fn_id, fl_id, bd_id, h_align, v_align, wrap, indent, has_align,
            ));
        }
    }
    if reg.xfs().is_empty() {
        reg.push_xf_preserve(PackedXf::pack(
            0,
            0,
            0,
            0,
            HAlign::General,
            VAlign::Bottom,
            false,
            0,
            false,
        ));
    }

    parse_dxfs_into_registry(xml, &mut reg);
    parse_custom_table_styles_into_registry(xml, &mut reg);
    parse_indexed_colors_into_registry(xml, &mut reg);
    reg
}

fn parse_color_attrs(tag: &str) -> ColorSpec {
    if let Some(rgb) = extract_attr(tag, "rgb") {
        if let Some(c) = ColorSpec::from_hex(rgb) {
            return c;
        }
    }
    if let Some(th) = extract_attr(tag, "theme").and_then(|s| s.parse::<u8>().ok()) {
        let tint_bp = extract_attr(tag, "tint")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|t| (t * 10_000.0).round().clamp(-10_000.0, 10_000.0) as i16)
            .unwrap_or(0);
        return ColorSpec::Theme { index: th, tint_bp };
    }
    if let Some(idx) = extract_attr(tag, "indexed").and_then(|s| s.parse::<u8>().ok()) {
        return ColorSpec::Indexed(idx);
    }
    ColorSpec::Auto
}

fn parse_edge(border_body: &str, side: &str) -> BorderEdge {
    let open = format!("<{}", side);
    let close = format!("</{}>", side);
    if let Some(tag) = extract_self_or_open_tags(border_body, &open)
        .into_iter()
        .next()
    {
        let kind = extract_attr(tag, "style").map(BorderKind::from_ooxml_str);
        if kind.is_none() || kind == Some(BorderKind::None) {
            return BorderEdge::default();
        }
        let color = extract_tag_bodies(border_body, &open, &close)
            .into_iter()
            .next()
            .and_then(|inner| {
                extract_self_or_open_tags(inner, "<color")
                    .into_iter()
                    .next()
            })
            .map(parse_color_attrs)
            .unwrap_or(ColorSpec::Auto);
        return BorderEdge { kind, color };
    }
    BorderEdge::default()
}

pub(crate) fn extract_self_or_open_tags<'a>(xml: &'a str, open_prefix: &str) -> Vec<&'a str> {
    let target_local = crate::strip_xml_prefix(open_prefix.trim_start_matches('<'));
    let mut out = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rel = match xml[i..].find('<') {
            Some(p) => p,
            None => break,
        };
        let start = i + rel;
        let next_b = bytes.get(start + 1).copied().unwrap_or(0);
        if next_b == b'/' || next_b == b'!' || next_b == b'?' {
            i = start + 2;
            continue;
        }
        let mut gt_opt = None;
        let mut quote_ch: u8 = 0;
        let mut j = start + 1;
        while j < bytes.len() {
            let b = bytes[j];
            if quote_ch != 0 {
                if b == quote_ch {
                    quote_ch = 0;
                }
            } else if b == b'"' || b == b'\'' {
                quote_ch = b;
            } else if b == b'>' {
                gt_opt = Some(j);
                break;
            }
            j += 1;
        }
        let gt = match gt_opt {
            Some(g) => g,
            None => break,
        };
        let inside = &xml[start + 1..gt];
        let trimmed = inside.trim_end_matches('/').trim_end();
        let name_end = trimmed
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(trimmed.len());
        let raw_name = &trimmed[..name_end];
        if crate::strip_xml_prefix(raw_name) == target_local {
            out.push(&xml[start..=gt]);
        }
        i = gt + 1;
    }
    out
}

pub(crate) fn parse_color_attrs_pub(tag: &str) -> ColorSpec {
    parse_color_attrs(tag)
}

pub(crate) fn write_color_tag_ns(
    xml: &mut String,
    tag: &str,
    color: ColorSpec,
    _theme: &ThemePalette,
) {
    match color {
        ColorSpec::Auto => {}
        ColorSpec::Argb(v) => {
            let _ = write!(xml, "<{} rgb=\"{:08X}\"/>", tag, v);
        }
        ColorSpec::Indexed(idx) => {
            let _ = write!(xml, "<{} indexed=\"{}\"/>", tag, idx);
        }
        ColorSpec::Theme { index, tint_bp } => {
            if tint_bp == 0 {
                let _ = write!(xml, "<{} theme=\"{}\"/>", tag, index);
            } else {
                let tint = (tint_bp as f64) / 10_000.0;
                let _ = write!(xml, "<{} theme=\"{}\" tint=\"{}\"/>", tag, index, tint);
            }
        }
    }
}

fn parse_tri_bool_tag(font_body: &str, short_tag: &str) -> Option<bool> {
    let self_closed = format!("<{}/>", short_tag);
    if font_body.contains(&self_closed) {
        return Some(true);
    }
    let open = format!("<{}", short_tag);
    if let Some(t) = extract_self_or_open_tags(font_body, &open)
        .into_iter()
        .next()
    {
        if let Some(v) = extract_attr(t, "val") {
            if v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("none") {
                return Some(false);
            }
            return Some(true);
        }
        return Some(true);
    }
    None
}

fn parse_dxf_edge(border_body: &str, side: &str) -> Option<DxfEdgeOverride> {
    let open = format!("<{}", side);
    let close = format!("</{}>", side);
    let tag = extract_self_or_open_tags(border_body, &open)
        .into_iter()
        .next()?;
    let kind = extract_attr(tag, "style").map(BorderKind::from_ooxml_str);
    let color = extract_tag_bodies(border_body, &open, &close)
        .into_iter()
        .next()
        .and_then(|inner| {
            extract_self_or_open_tags(inner, "<color")
                .into_iter()
                .next()
        })
        .map(parse_color_attrs);
    if kind.is_none() && color.is_none() {
        None
    } else {
        Some(DxfEdgeOverride { kind, color })
    }
}

fn parse_dxfs_into_registry(xml: &str, reg: &mut StyleRegistry) {
    let dxfs_block = match extract_tag_bodies(xml, "<dxfs", "</dxfs>")
        .into_iter()
        .next()
    {
        Some(b) => b,
        None => return,
    };
    let mut cursor = dxfs_block;
    while let Some(pos) = cursor.find("<dxf") {
        let rest = &cursor[pos..];
        let next_ch = rest.as_bytes().get(4).copied();
        if !matches!(
            next_ch,
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            cursor = &rest[4..];
            continue;
        }
        let gt = match rest.find('>') {
            Some(g) => g,
            None => break,
        };
        let header = &rest[..gt];
        let self_closed = header.trim_end().ends_with('/');
        let (body, next_c) = if self_closed {
            ("", &rest[gt + 1..])
        } else {
            let after = &rest[gt + 1..];
            match after.find("</dxf>") {
                Some(end) => (&after[..end], &after[end + 6..]),
                None => ("", after),
            }
        };
        cursor = next_c;

        let mut dxf = DxfSpec::default();
        if !body.is_empty() {
            if let Some(fb) = extract_tag_bodies(body, "<font", "</font>")
                .into_iter()
                .next()
            {
                let mut fo = DxfFontOverride {
                    name: extract_self_or_open_tags(fb, "<name")
                        .into_iter()
                        .next()
                        .and_then(|t| extract_attr(t, "val"))
                        .map(xml_unescape),
                    size_half_pt: extract_self_or_open_tags(fb, "<sz")
                        .into_iter()
                        .next()
                        .and_then(|t| extract_attr(t, "val"))
                        .and_then(|s| s.parse::<f64>().ok())
                        .map(|sz| (sz * 2.0).round() as u16),
                    bold: parse_tri_bool_tag(fb, "b"),
                    italic: parse_tri_bool_tag(fb, "i"),
                    underline: parse_tri_bool_tag(fb, "u"),
                    strike: parse_tri_bool_tag(fb, "strike"),
                    color: extract_self_or_open_tags(fb, "<color")
                        .into_iter()
                        .next()
                        .map(parse_color_attrs),
                };
                if fo.color == Some(ColorSpec::Auto) {
                    fo.color = None;
                }
                if !fo.is_empty() {
                    dxf.font = Some(fo);
                }
            }

            if let Some(flb) = extract_tag_bodies(body, "<fill", "</fill>")
                .into_iter()
                .next()
            {
                let pattern_type = extract_self_or_open_tags(flb, "<patternFill")
                    .into_iter()
                    .next()
                    .and_then(|t| extract_attr(t, "patternType"))
                    .map(|s| s.to_owned());
                let fg_color = extract_self_or_open_tags(flb, "<fgColor")
                    .into_iter()
                    .next()
                    .map(parse_color_attrs);
                let bg_color = extract_self_or_open_tags(flb, "<bgColor")
                    .into_iter()
                    .next()
                    .map(parse_color_attrs);
                let fill_ov = DxfFillOverride {
                    pattern_type,
                    fg_color,
                    bg_color,
                };
                if !fill_ov.is_empty() {
                    dxf.fill = Some(fill_ov);
                }
            }

            if let Some(bdb) = extract_tag_bodies(body, "<border", "</border>")
                .into_iter()
                .next()
            {
                let bo = DxfBorderOverride {
                    left: parse_dxf_edge(bdb, "left"),
                    right: parse_dxf_edge(bdb, "right"),
                    top: parse_dxf_edge(bdb, "top"),
                    bottom: parse_dxf_edge(bdb, "bottom"),
                };
                if !bo.is_empty() {
                    dxf.border = Some(bo);
                }
            }

            if let Some(nft) = extract_self_or_open_tags(body, "<numFmt")
                .into_iter()
                .next()
            {
                let id = extract_attr(nft, "numFmtId")
                    .and_then(|s| s.parse::<u16>().ok())
                    .unwrap_or(164);
                if let Some(code) = extract_attr(nft, "formatCode").map(xml_unescape) {
                    dxf.num_fmt = Some(DxfNumFmtOverride {
                        num_fmt_id: id,
                        format_code: code,
                    });
                }
            }

            if let Some(alt) = extract_self_or_open_tags(body, "<alignment")
                .into_iter()
                .next()
            {
                let ao = DxfAlignOverride {
                    h_align: extract_attr(alt, "horizontal").map(HAlign::from_ooxml_str),
                    v_align: extract_attr(alt, "vertical").map(VAlign::from_ooxml_str),
                    wrap_text: extract_attr(alt, "wrapText")
                        .map(|w| w == "1" || w.eq_ignore_ascii_case("true")),
                    indent: extract_attr(alt, "indent").and_then(|s| s.parse::<u8>().ok()),
                };
                if !ao.is_empty() {
                    dxf.alignment = Some(ao);
                }
            }
        }
        reg.push_dxf_preserve(dxf);
    }
}

fn parse_custom_table_styles_into_registry(xml: &str, reg: &mut StyleRegistry) {
    let Some(block) = extract_tag_bodies(xml, "<tableStyles", "</tableStyles>")
        .into_iter()
        .next()
    else {
        return;
    };
    let Ok(mut reader) = crate::XmlTokenReader::new(block) else {
        return;
    };
    let mut current_name: Option<String> = None;
    let mut current_elems: Vec<xlsx6_grid::TableStyleElementSpec> = Vec::new();
    while let Ok(ev) = reader.next_event() {
        match ev {
            crate::XmlEvent::Eof => break,
            crate::XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "tableStyle" => {
                    if let Some(prev) = current_name.take() {
                        reg.insert_custom_table_style(prev, std::mem::take(&mut current_elems));
                    }
                    if !self_closing {
                        current_name = crate::get_attr_local(attrs_raw, "name")
                            .map(xml_unescape)
                            .filter(|s| !s.trim().is_empty());
                        current_elems.clear();
                    }
                }
                "tableStyleElement" if current_name.is_some() => {
                    let kind = crate::get_attr_local(attrs_raw, "type")
                        .and_then(xlsx6_grid::TableStyleElementKind::from_ooxml_type_name);
                    let dxf_id = crate::get_attr_local(attrs_raw, "dxfId")
                        .and_then(|s| s.parse::<usize>().ok());
                    let stripe_size = crate::get_attr_local(attrs_raw, "size")
                        .and_then(|s| s.parse::<u8>().ok())
                        .unwrap_or(1)
                        .max(1);
                    if let (Some(kind), Some(id)) = (kind, dxf_id) {
                        if let Some(dxf) = reg.dxfs().get(id) {
                            current_elems.push(xlsx6_grid::TableStyleElementSpec {
                                kind,
                                stripe_size,
                                dxf: dxf.clone(),
                            });
                        }
                    }
                }
                _ => {}
            },
            crate::XmlEvent::EndElement {
                local_name: "tableStyle",
                ..
            } => {
                if let Some(name) = current_name.take() {
                    reg.insert_custom_table_style(name, std::mem::take(&mut current_elems));
                }
            }
            _ => {}
        }
    }
    if let Some(name) = current_name.take() {
        reg.insert_custom_table_style(name, current_elems);
    }
}

fn write_dxf_element(xml: &mut String, dxf: &DxfSpec, theme: &ThemePalette) {
    if dxf.font.is_none()
        && dxf.fill.is_none()
        && dxf.border.is_none()
        && dxf.num_fmt.is_none()
        && dxf.alignment.is_none()
    {
        xml.push_str("<dxf/>");
        return;
    }
    xml.push_str("<dxf>");
    if let Some(ref f) = dxf.font {
        if !f.is_empty() {
            xml.push_str("<font>");
            if let Some(b) = f.bold {
                if b {
                    xml.push_str("<b/>");
                } else {
                    xml.push_str("<b val=\"0\"/>");
                }
            }
            if let Some(it) = f.italic {
                if it {
                    xml.push_str("<i/>");
                } else {
                    xml.push_str("<i val=\"0\"/>");
                }
            }
            if let Some(st) = f.strike {
                if st {
                    xml.push_str("<strike/>");
                } else {
                    xml.push_str("<strike val=\"0\"/>");
                }
            }
            if let Some(u) = f.underline {
                if u {
                    xml.push_str("<u/>");
                } else {
                    xml.push_str("<u val=\"none\"/>");
                }
            }
            if let Some(sz_hp) = f.size_half_pt {
                let sz = (sz_hp as f64) * 0.5;
                if sz.fract() == 0.0 {
                    let _ = write!(xml, "<sz val=\"{}\"/>", sz as u16);
                } else {
                    let _ = write!(xml, "<sz val=\"{}\"/>", sz);
                }
            }
            if let Some(col) = f.color {
                write_color_tag_ns(xml, "color", col, theme);
            }
            if let Some(ref nm) = f.name {
                let _ = write!(xml, "<name val=\"{}\"/>", xml_escape(nm));
            }
            xml.push_str("</font>");
        }
    }
    if let Some(ref nf) = dxf.num_fmt {
        let _ = write!(
            xml,
            "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>",
            nf.num_fmt_id,
            xml_escape(&nf.format_code)
        );
    }
    if let Some(ref fl) = dxf.fill {
        if !fl.is_empty() {
            xml.push_str("<fill><patternFill");
            if let Some(ref pt) = fl.pattern_type {
                let _ = write!(xml, " patternType=\"{}\"", xml_escape(pt));
            }
            if fl.fg_color.is_none() && fl.bg_color.is_none() {
                xml.push_str("/></fill>");
            } else {
                xml.push('>');
                if let Some(fg) = fl.fg_color {
                    if fg == ColorSpec::Auto {
                        xml.push_str("<fgColor auto=\"1\"/>");
                    } else {
                        write_color_tag_ns(xml, "fgColor", fg, theme);
                    }
                }
                if let Some(bg) = fl.bg_color {
                    if bg == ColorSpec::Auto {
                        xml.push_str("<bgColor auto=\"1\"/>");
                    } else {
                        write_color_tag_ns(xml, "bgColor", bg, theme);
                    }
                }
                xml.push_str("</patternFill></fill>");
            }
        }
    }
    if let Some(ref al) = dxf.alignment {
        if !al.is_empty() {
            xml.push_str("<alignment");
            if let Some(h) = al.h_align {
                let h_str = h.as_ooxml_str().unwrap_or("general");
                let _ = write!(xml, " horizontal=\"{}\"", h_str);
            }
            if let Some(v) = al.v_align {
                let v_str = v.as_ooxml_str().unwrap_or("bottom");
                let _ = write!(xml, " vertical=\"{}\"", v_str);
            }
            if let Some(w) = al.wrap_text {
                xml.push_str(if w {
                    " wrapText=\"1\""
                } else {
                    " wrapText=\"0\""
                });
            }
            if let Some(ind) = al.indent {
                let _ = write!(xml, " indent=\"{}\"", ind);
            }
            xml.push_str("/>");
        }
    }
    if let Some(ref bd) = dxf.border {
        if !bd.is_empty() {
            xml.push_str("<border>");
            for (side, edge_opt) in [
                ("left", bd.left),
                ("right", bd.right),
                ("top", bd.top),
                ("bottom", bd.bottom),
            ] {
                if let Some(edge) = edge_opt {
                    write_border_edge(xml, side, edge.to_border_edge(), theme);
                }
            }
            xml.push_str("</border>");
        }
    }
    xml.push_str("</dxf>");
}

fn parse_indexed_colors_into_registry(xml: &str, reg: &mut StyleRegistry) {
    if let Some(ic_body) = extract_tag_bodies(xml, "<indexedColors", "</indexedColors>")
        .into_iter()
        .next()
    {
        for tag in extract_self_or_open_tags(ic_body, "<rgbColor") {
            if let Some(rgb) = extract_attr(tag, "rgb") {
                if let Some(ColorSpec::Argb(argb)) = ColorSpec::from_hex(rgb) {
                    reg.custom_indexed_colors.push(argb);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xlsx6_grid::{StyleId, TableStyleElementKind};

    #[test]
    fn parse_styles_handles_explicit_false_font_flags_cell_style_xf_overrides_and_custom_table_styles(
    ) {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <fonts count="2">
    <font><sz val="11"/><name val="Calibri"/></font>
    <font><b val="0"/><i val="false"/><u val="none"/><strike val="0"/><sz val="11"/><name val="Calibri"/></font>
  </fonts>
  <fills count="3">
    <fill><patternFill patternType="none"/></fill>
    <fill><patternFill patternType="gray125"/></fill>
    <fill><patternFill patternType="solid"><fgColor rgb="FFFFEEAA"/></patternFill></fill>
  </fills>
  <borders count="2">
    <border><left/><right/><top/><bottom/><diagonal/></border>
    <border><left/><right/><top/><bottom style="thin"><color rgb="FF000000"/></bottom><diagonal/></border>
  </borders>
  <cellStyleXfs count="2">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
    <xf numFmtId="0" fontId="0" fillId="2" borderId="1"/>
  </cellStyleXfs>
  <cellXfs count="4">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
    <xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="1" applyFill="1" applyBorder="1"/>
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="1" applyFill="0" applyBorder="0"/>
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="1"/>
  </cellXfs>
  <dxfs count="1">
    <dxf><fill><patternFill patternType="solid"><bgColor rgb="FF112233"/></patternFill></fill></dxf>
  </dxfs>
  <tableStyles count="1" defaultTableStyle="TableStyleMedium2">
    <tableStyle name="CustomAccent" pivot="0" count="1">
      <tableStyleElement type="headerRow" dxfId="0"/>
    </tableStyle>
  </tableStyles>
</styleSheet>"#;

        let reg = parse_styles_xml(xml, ThemePalette::default());
        let st1 = reg.resolve_style(StyleId(1)).expect("xf 1");
        assert!(!st1.font.bold, "b val=\"0\" must not set bold");
        assert!(!st1.font.italic, "i val=\"false\" must not set italic");
        assert!(!st1.font.underline, "u val=\"none\" must not set underline");
        assert!(!st1.font.strike, "strike val=\"0\" must not set strike");
        assert_eq!(
            st1.fill,
            FillSpec::None,
            "applyFill=\"1\" with fillId=\"0\" must override cellStyleXfs fill"
        );
        assert!(
            st1.border.bottom.kind.is_none(),
            "applyBorder=\"1\" with borderId=\"0\" must override cellStyleXfs border"
        );

        let st2 = reg.resolve_style(StyleId(2)).expect("xf 2");
        assert!(
            matches!(st2.fill, FillSpec::Solid(_)),
            "applyFill=\"0\" must inherit cellStyleXfs fill"
        );
        assert_eq!(
            st2.border.bottom.kind,
            Some(BorderKind::Thin),
            "applyBorder=\"0\" must inherit cellStyleXfs border"
        );

        let st3 = reg.resolve_style(StyleId(3)).expect("xf 3");
        assert!(
            matches!(st3.fill, FillSpec::Solid(_)),
            "omitted applyFill with fillId=\"0\" must inherit cellStyleXfs fill"
        );
        assert_eq!(st3.border.bottom.kind, Some(BorderKind::Thin));

        let custom = reg
            .custom_table_style("CustomAccent")
            .expect("custom table style parsed");
        assert_eq!(custom.len(), 1);
        assert_eq!(custom[0].kind, TableStyleElementKind::HeaderRow);
    }
}
