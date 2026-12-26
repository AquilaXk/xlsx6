use crate::*;
use std::collections::HashMap;
use std::fmt::Write;
use xlsx6_grid::{CellAddr, CellValue, PageOrientation, SparseSheet, StringPool, ThemePalette};
pub(crate) fn needs_ms_xlfn_prefix(upper_fn: &str) -> bool {
    matches!(
        upper_fn,
        "ACOT"
            | "ACOTH"
            | "AGGREGATE"
            | "ANCHORARRAY"
            | "ARABIC"
            | "ARRAYTOTEXT"
            | "BASE"
            | "BETA.DIST"
            | "BETA.INV"
            | "BINOM.DIST"
            | "BINOM.DIST.RANGE"
            | "BINOM.INV"
            | "BITAND"
            | "BITLSHIFT"
            | "BITOR"
            | "BITRSHIFT"
            | "BITXOR"
            | "BYCOL"
            | "BYROW"
            | "CEILING.MATH"
            | "CEILING.PRECISE"
            | "CHISQ.DIST"
            | "CHISQ.DIST.RT"
            | "CHISQ.INV"
            | "CHISQ.INV.RT"
            | "CHISQ.TEST"
            | "CHOOSECOLS"
            | "CHOOSEROWS"
            | "COMBINA"
            | "CONCAT"
            | "CONFIDENCE.NORM"
            | "CONFIDENCE.T"
            | "COT"
            | "COTH"
            | "CSC"
            | "CSCH"
            | "DAYS"
            | "DECIMAL"
            | "DROP"
            | "ENCODEURL"
            | "ERF.PRECISE"
            | "ERFC.PRECISE"
            | "EXPAND"
            | "EXPON.DIST"
            | "F.DIST"
            | "F.DIST.RT"
            | "F.INV"
            | "F.INV.RT"
            | "F.TEST"
            | "FILTER"
            | "FILTERXML"
            | "FLOOR.MATH"
            | "FLOOR.PRECISE"
            | "FORECAST.ETS"
            | "FORECAST.ETS.CONFINT"
            | "FORECAST.ETS.SEASONALITY"
            | "FORECAST.ETS.STAT"
            | "FORECAST.LINEAR"
            | "FORMULATEXT"
            | "GAMMA"
            | "GAMMA.DIST"
            | "GAMMA.INV"
            | "GAMMALN.PRECISE"
            | "GAUSS"
            | "GROUPBY"
            | "HSTACK"
            | "HYPGEOM.DIST"
            | "IFNA"
            | "IFS"
            | "IMCOSH"
            | "IMCOT"
            | "IMCSC"
            | "IMCSCH"
            | "IMSEC"
            | "IMSECH"
            | "IMSINH"
            | "IMTAN"
            | "ISOMITTED"
            | "ISOWEEKNUM"
            | "LAMBDA"
            | "LET"
            | "LOGNORM.DIST"
            | "LOGNORM.INV"
            | "MAKEARRAY"
            | "MAP"
            | "MAXIFS"
            | "MINIFS"
            | "MODE.MULT"
            | "MODE.SNGL"
            | "MUNIT"
            | "NEGBINOM.DIST"
            | "NORM.DIST"
            | "NORM.INV"
            | "NORM.S.DIST"
            | "NORM.S.INV"
            | "NUMBERVALUE"
            | "PDURATION"
            | "PERCENTILE.EXC"
            | "PERCENTILE.INC"
            | "PERCENTOF"
            | "PERCENTRANK.EXC"
            | "PERCENTRANK.INC"
            | "PERMUTATIONA"
            | "PHI"
            | "PIVOTBY"
            | "POISSON.DIST"
            | "QUARTILE.EXC"
            | "QUARTILE.INC"
            | "RANDARRAY"
            | "RANK.AVG"
            | "RANK.EQ"
            | "REDUCE"
            | "REGEXEXTRACT"
            | "REGEXREPLACE"
            | "REGEXTEST"
            | "RRI"
            | "SCAN"
            | "SEC"
            | "SECH"
            | "SEQUENCE"
            | "SINGLE"
            | "SKEW.P"
            | "SORT"
            | "STDEV.P"
            | "STDEV.S"
            | "SWITCH"
            | "T.DIST"
            | "T.DIST.2T"
            | "T.DIST.RT"
            | "T.INV"
            | "T.INV.2T"
            | "T.TEST"
            | "TAKE"
            | "TEXTJOIN"
            | "TEXTSPLIT"
            | "TOCOL"
            | "TOROW"
            | "TRIMRANGE"
            | "UNICHAR"
            | "UNICODE"
            | "UNIQUE"
            | "VALUETOTEXT"
            | "VAR.P"
            | "VAR.S"
            | "VSTACK"
            | "WEIBULL.DIST"
            | "WRAPCOLS"
            | "WRAPROWS"
            | "XLOOKUP"
            | "XMATCH"
            | "XOR"
            | "Z.TEST"
    )
}

pub fn qualify_ooxml_xlfn(formula_body: &str) -> String {
    let bytes = formula_body.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 16);
    let mut i = 0usize;
    while i < len {
        let b = bytes[i];
        if b == b'"' {
            let s = i;
            i += 1;
            while i < len {
                if bytes[i] == b'"' {
                    i += 1;
                    if i < len && bytes[i] == b'"' {
                        i += 1;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            out.push_str(&formula_body[s..i]);
            continue;
        }
        if b == b'\'' {
            let s = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\'' {
                    i += 1;
                    if i < len && bytes[i] == b'\'' {
                        i += 1;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            out.push_str(&formula_body[s..i]);
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let s = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            let tok = &formula_body[s..i];
            if i < len && bytes[i] == b'(' {
                let up = tok.to_ascii_uppercase();
                if !up.starts_with("_XLFN.") && needs_ms_xlfn_prefix(&up) {
                    if up == "FILTER" || up == "SORT" {
                        out.push_str("_xlfn._xlws.");
                    } else {
                        out.push_str("_xlfn.");
                    }
                }
            }
            out.push_str(tok);
            continue;
        }
        let ch = match formula_body[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_worksheet_xml(
    sheet: &SparseSheet,
    is_first_tab: bool,
    table_rids: &[String],
    hyperlink_rids: &[Option<String>],
    drawing_rids: &(Vec<String>, Vec<String>, Vec<String>),
    formula_modes: &[(CellAddr, OoxmlFormulaKind)],
    theme: &ThemePalette,
    sst: &mut StringPool,
    sst_phonetics: &mut HashMap<u32, String>,
    total_sst_refs: &mut usize,
) -> String {
    let data_table_map: HashMap<CellAddr, OoxmlFormulaKind> = formula_modes
        .iter()
        .filter(|(_, k)| matches!(k, OoxmlFormulaKind::DataTable { .. }))
        .copied()
        .collect();
    let dim = match sheet.extent() {
        Some(ext) => format!(
            "{}:{}",
            CellAddr {
                row: ext.min_row,
                col: ext.min_col
            }
            .to_a1(),
            CellAddr {
                row: ext.max_row,
                col: ext.max_col
            }
            .to_a1()
        ),
        None => "A1".to_owned(),
    };

    let mut xml = String::with_capacity(4096);
    let has_rel_attrs = !table_rids.is_empty()
        || hyperlink_rids.iter().any(|r| r.is_some())
        || !drawing_rids.0.is_empty()
        || !drawing_rids.1.is_empty()
        || !drawing_rids.2.is_empty();
    if !has_rel_attrs {
        xml.push_str(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
        );
    } else {
        xml.push_str(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
        );
    }

    let filter_mode_on = sheet
        .auto_filter
        .as_ref()
        .map(|a| a.filter_mode)
        .unwrap_or(false);
    let fit_to_page_on = sheet.page_setup.map(|ps| ps.fit_to_page).unwrap_or(false);
    views_xml::write_sheet_pr_xml(
        &mut xml,
        filter_mode_on,
        fit_to_page_on,
        sheet.tab_color,
        theme,
    );

    let _ = write!(xml, "<dimension ref=\"{}\"/>", dim);
    views_xml::write_sheet_view_xml(
        &mut xml,
        &sheet.sheet_view,
        sheet.show_grid_lines,
        sheet.freeze_pane,
        is_first_tab,
    );

    // the headless reference spreadsheet engine ignores ECMA-376 default baseColWidth=8 unless serialized explicitly.
    let _ = write!(
        xml,
        "<sheetFormatPr baseColWidth=\"{}\"",
        sheet.base_col_width
    );
    if let Some(dcw) = sheet.default_col_width {
        let _ = write!(xml, " defaultColWidth=\"{}\"", dcw);
    }
    let _ = write!(xml, " defaultRowHeight=\"{}\"/>", sheet.default_row_height);

    if !sheet.col_widths.is_empty() {
        xml.push_str("<cols>");
        for cw in &sheet.col_widths {
            let hidden = if cw.hidden { " hidden=\"1\"" } else { "" };
            let col_style = sheet
                .col_style_spans
                .iter()
                .rev()
                .find(|&&(mn, mx, _)| mn == cw.min_col && mx == cw.max_col)
                .map(|&(_, _, sid)| format!(" style=\"{}\"", sid.0))
                .unwrap_or_default();
            let _ = write!(
                xml,
                "<col min=\"{}\" max=\"{}\" width=\"{}\" customWidth=\"1\"{}{}/>",
                cw.min_col, cw.max_col, cw.width, col_style, hidden
            );
        }
        xml.push_str("</cols>");
    }

    xml.push_str("<sheetData>");
    for (row_num, cells) in sheet.iter_all_rows() {
        let _ = write!(xml, "<row r=\"{}\"", row_num);
        if let Some(rp) = sheet.row_props.get(&row_num) {
            if let Some(ht) = rp.height {
                let _ = write!(xml, " ht=\"{}\" customHeight=\"1\"", ht);
            }
            if rp.hidden {
                xml.push_str(" hidden=\"1\"");
            }
        }
        if let Some(&rs) = sheet.row_styles.get(&row_num) {
            if rs.0 > 0 {
                let _ = write!(xml, " s=\"{}\" customFormat=\"1\"", rs.0);
            }
        }
        if cells.is_empty() {
            xml.push_str("/>");
            continue;
        }
        xml.push('>');
        for (col_num, cell) in cells {
            let addr = CellAddr {
                row: row_num,
                col: col_num,
            };
            let coord = addr.to_a1();
            let style_attr = if cell.style.0 > 0 {
                format!(" s=\"{}\"", cell.style.0)
            } else {
                String::new()
            };
            let formula_xml = if let Some(OoxmlFormulaKind::DataTable {
                ref_range,
                dt2d,
                dtr,
                r1,
                r2,
            }) = data_table_map.get(&addr)
            {
                let mut f_out = format!("<f t=\"dataTable\" ref=\"{}\"", ref_range.to_a1_range());
                if *dt2d {
                    f_out.push_str(" dt2D=\"1\"");
                }
                if *dtr {
                    f_out.push_str(" dtr=\"1\"");
                }
                if let Some(a1) = r1 {
                    let _ = write!(f_out, " r1=\"{}\"", a1.to_a1());
                }
                if let Some(a2) = r2 {
                    let _ = write!(f_out, " r2=\"{}\"", a2.to_a1());
                }
                f_out.push_str("/>");
                f_out
            } else {
                match &cell.raw_formula {
                    Some(f) => format!(
                        "<f>{}</f>",
                        xml_escape(&qualify_ooxml_xlfn(f.strip_prefix('=').unwrap_or(f)))
                    ),
                    None => String::new(),
                }
            };

            match &cell.value {
                CellValue::Blank => {
                    if !formula_xml.is_empty() {
                        let _ = write!(xml, "<c r=\"{}\"{}>{}</c>", coord, style_attr, formula_xml);
                    } else if cell.style.0 > 0 {
                        let _ = write!(xml, "<c r=\"{}\"{}/>", coord, style_attr);
                    }
                }
                CellValue::Number(n) => {
                    let _ = write!(
                        xml,
                        "<c r=\"{}\"{}>{}<v>{}</v></c>",
                        coord, style_attr, formula_xml, n
                    );
                }
                CellValue::Bool(b) => {
                    let v = if *b { "1" } else { "0" };
                    let _ = write!(
                        xml,
                        "<c r=\"{}\"{} t=\"b\">{}<v>{}</v></c>",
                        coord, style_attr, formula_xml, v
                    );
                }
                CellValue::Error(e) => {
                    let _ = write!(
                        xml,
                        "<c r=\"{}\"{} t=\"e\">{}<v>{}</v></c>",
                        coord,
                        style_attr,
                        formula_xml,
                        xml_escape(e.as_excel_str())
                    );
                }
                CellValue::Text(s) => {
                    if formula_xml.is_empty() {
                        let id = sst.intern(s);
                        if let Some(ph) = sheet.phonetic_cells.get(&(row_num, col_num)) {
                            sst_phonetics.entry(id.0).or_insert_with(|| ph.clone());
                        }
                        *total_sst_refs += 1;
                        let _ = write!(
                            xml,
                            "<c r=\"{}\"{} t=\"s\"><v>{}</v></c>",
                            coord, style_attr, id.0
                        );
                    } else {
                        let _ = write!(
                            xml,
                            "<c r=\"{}\"{} t=\"str\">{}<v>{}</v></c>",
                            coord,
                            style_attr,
                            formula_xml,
                            xml_escape_xstring(s)
                        );
                    }
                }
            }
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData>");
    if let Some(ref af) = sheet.auto_filter {
        autofilter_xml::write_worksheet_auto_filter(&mut xml, af);
    }

    if !sheet.merges.is_empty() {
        let _ = write!(xml, "<mergeCells count=\"{}\">", sheet.merges.len());
        for m in &sheet.merges {
            let _ = write!(xml, "<mergeCell ref=\"{}\"/>", m.to_a1_range());
        }
        xml.push_str("</mergeCells>");
    }

    let default_theme = ThemePalette::default();
    if !sheet.conditional_formats.is_empty() {
        cf_xml::write_worksheet_conditional_formatting(
            &mut xml,
            &sheet.conditional_formats,
            &default_theme,
        );
    }

    hyperlinks_xml::write_worksheet_hyperlinks_xml(&mut xml, &sheet.hyperlinks, hyperlink_rids);

    let (po_gl, po_hd, po_hc, po_vc) = sheet.print_options_flags();
    if po_gl || po_hd || po_hc || po_vc {
        xml.push_str("<printOptions");
        if po_hc {
            xml.push_str(" horizontalCentered=\"1\"");
        }
        if po_vc {
            xml.push_str(" verticalCentered=\"1\"");
        }
        if po_hd {
            xml.push_str(" headings=\"1\"");
        }
        if po_gl {
            xml.push_str(" gridLines=\"1\"");
        }
        xml.push_str("/>");
    }

    let pm = sheet.page_margins;
    let _ = write!(xml,
        "<pageMargins left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"{}\" footer=\"{}\"/>",
        pm.left, pm.right, pm.top, pm.bottom, pm.header, pm.footer
    );

    if let Some(ps) = sheet.page_setup {
        let orient = match ps.orientation {
            PageOrientation::Portrait => "portrait",
            PageOrientation::Landscape => "landscape",
        };
        let paper_attr = format!(" paperSize=\"{}\"", ps.paper_size);
        let scale_attr = match sheet.page_scale_pct {
            Some(sc) => format!(" scale=\"{}\"", sc),
            None => String::new(),
        };
        let _ = write!(
            xml,
            "<pageSetup{} orientation=\"{}\"{} fitToWidth=\"{}\" fitToHeight=\"{}\"/>",
            paper_attr, orient, scale_attr, ps.fit_to_width, ps.fit_to_height
        );
    } else if let Some(sc) = sheet.page_scale_pct {
        let _ = write!(xml, "<pageSetup scale=\"{}\"/>", sc);
    }

    if let Some(ref hf) = sheet.header_footer {
        views_xml::write_header_footer_xml(&mut xml, hf);
    }

    for dr_rid in &drawing_rids.0 {
        let _ = write!(xml, "<drawing r:id=\"{}\"/>", xml_escape(dr_rid));
    }
    for vml_rid in &drawing_rids.1 {
        let _ = write!(xml, "<legacyDrawing r:id=\"{}\"/>", xml_escape(vml_rid));
    }
    for pic_rid in &drawing_rids.2 {
        let _ = write!(xml, "<picture r:id=\"{}\"/>", xml_escape(pic_rid));
    }

    if !table_rids.is_empty() {
        let _ = write!(xml, "<tableParts count=\"{}\">", table_rids.len());
        for rid in table_rids {
            let _ = write!(xml, "<tablePart r:id=\"{}\"/>", xml_escape(rid));
        }
        xml.push_str("</tableParts>");
    }

    if !sheet.conditional_formats.is_empty() {
        cf_xml::write_worksheet_cf_ext_lst(&mut xml, &sheet.conditional_formats, &default_theme);
    }

    xml.push_str("</worksheet>");
    xml
}
