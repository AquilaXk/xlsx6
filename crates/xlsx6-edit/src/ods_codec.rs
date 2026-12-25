#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt::Write;

use xlsx6_grid::{
    CalcError, CellAddr, CellValue, SparseSheet, StoredCell, StyleId, EXCEL_MAX_COLS,
    EXCEL_MAX_ROWS,
};
use xlsx6_ooxml::{
    get_attr_local, read_opc_zip, reject_dtd_and_entities, write_opc_zip, xml_escape, OoxmlError,
    XmlEvent, XmlTokenReader,
};

use crate::WorkbookEngine;

const MAX_ODS_CELL_BUDGET: usize = 2_000_000;

fn ods_xml_unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            match ent {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    if let Ok(cp) = u32::from_str_radix(&ent[2..], 16) {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ if ent.starts_with('#') => {
                    if let Ok(cp) = ent[1..].parse::<u32>() {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(ent);
                    out.push(';');
                }
            }
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            out.push_str(after);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn openformula_to_excel(raw: &str) -> String {
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix("of:=")
        .or_else(|| trimmed.strip_prefix("oooc:="))
        .or_else(|| trimmed.strip_prefix('='))
        .unwrap_or(trimmed);

    let mut out = String::with_capacity(body.len() + 2);
    out.push('=');
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0usize;
    let mut in_str = false;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_str = !in_str;
            out.push(ch);
            i += 1;
            continue;
        }
        if !in_str && ch == ';' {
            out.push(',');
            i += 1;
            continue;
        }
        if !in_str && ch == '[' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let converted = convert_ods_bracket_ref(&inner);
                out.push_str(&converted);
                i += rel_end + 2;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn convert_ods_bracket_ref(inner: &str) -> String {
    if let Some((lhs, rhs)) = inner.split_once(':') {
        let l = convert_single_ods_endpoint(lhs);
        let r = convert_single_ods_endpoint(rhs);
        if let Some(bang) = r.find('!') {
            format!("{}:{}", l, &r[bang + 1..])
        } else {
            format!("{}:{}", l, r)
        }
    } else {
        convert_single_ods_endpoint(inner)
    }
}

fn convert_single_ods_endpoint(ep: &str) -> String {
    let t = ep.trim().trim_start_matches('$');
    if let Some(rest) = t.strip_prefix('.') {
        rest.to_owned()
    } else if let Some((sh, cell)) = t.split_once('.') {
        let clean_sh = sh.trim_matches('\'');
        if clean_sh.contains(' ') {
            format!("'{}'!{}", clean_sh.replace('\'', "''"), cell)
        } else {
            format!("{}!{}", clean_sh, cell)
        }
    } else {
        t.to_owned()
    }
}

fn excel_to_openformula(raw_f: &str) -> String {
    let body = raw_f.strip_prefix('=').unwrap_or(raw_f);
    format!("of:={}", body)
}

impl WorkbookEngine {
    pub fn to_ods_bytes(&self) -> Vec<u8> {
        let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        parts.insert(
            "mimetype".to_owned(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        );

        let manifest = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.2\">\
<manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.spreadsheet\"/>\
<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/>\
</manifest:manifest>";
        parts.insert(
            "META-INF/manifest.xml".to_owned(),
            manifest.as_bytes().to_vec(),
        );

        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<office:document-content \
xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
xmlns:of=\"urn:oasis:names:tc:opendocument:xmlns:of:1.2\" \
office:version=\"1.2\"><office:body><office:spreadsheet>",
        );

        for sh in &self.sheets {
            let _ = write!(xml, "<table:table table:name=\"{}\">", xml_escape(&sh.name));
            if let Some(ext) = sh.extent() {
                for r in 1..=ext.max_row {
                    xml.push_str("<table:table-row>");
                    for c in 1..=ext.max_col {
                        let addr = CellAddr { row: r, col: c };
                        let cell_opt = sh.get(addr).filter(|sc| !sc.is_spill_ghost);
                        let val = sh.get_value(addr);
                        let fml_attr = cell_opt
                            .and_then(|sc| sc.raw_formula.as_deref())
                            .map(|f| {
                                format!(
                                    " table:formula=\"{}\"",
                                    xml_escape(&excel_to_openformula(f))
                                )
                            })
                            .unwrap_or_default();

                        match val {
                            CellValue::Blank if fml_attr.is_empty() => {
                                xml.push_str("<table:table-cell/>");
                            }
                            CellValue::Blank => {
                                let _ = write!(xml, "<table:table-cell{}/>", fml_attr);
                            }
                            CellValue::Number(n) => {
                                let _ = write!(
                                    xml,
                                    "<table:table-cell{} office:value-type=\"float\" office:value=\"{}\"><text:p>{}</text:p></table:table-cell>",
                                    fml_attr, n, n
                                );
                            }
                            CellValue::Bool(b) => {
                                let bs = if b { "true" } else { "false" };
                                let disp = if b { "TRUE" } else { "FALSE" };
                                let _ = write!(
                                    xml,
                                    "<table:table-cell{} office:value-type=\"boolean\" office:boolean-value=\"{}\"><text:p>{}</text:p></table:table-cell>",
                                    fml_attr, bs, disp
                                );
                            }
                            CellValue::Text(s) => {
                                let esc = xml_escape(&s);
                                let _ = write!(
                                    xml,
                                    "<table:table-cell{} office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>",
                                    fml_attr, esc
                                );
                            }
                            CellValue::Error(e) => {
                                let esc = xml_escape(e.as_excel_str());
                                let _ = write!(
                                    xml,
                                    "<table:table-cell{} office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>",
                                    fml_attr, esc
                                );
                            }
                        }
                    }
                    xml.push_str("</table:table-row>");
                }
            }
            xml.push_str("</table:table>");
        }

        xml.push_str("</office:spreadsheet></office:body></office:document-content>");
        parts.insert("content.xml".to_owned(), xml.into_bytes());
        write_opc_zip(&parts)
    }

    pub fn from_ods_bytes(bytes: &[u8]) -> Result<Self, OoxmlError> {
        let parts = read_opc_zip(bytes)?;
        let content_bytes = parts
            .get("content.xml")
            .ok_or(OoxmlError::InvalidZipContainer("missing ODS content.xml"))?;
        let content_xml = std::str::from_utf8(content_bytes)
            .map_err(|_| OoxmlError::MalformedXml("content.xml invalid UTF-8"))?;
        reject_dtd_and_entities(content_xml)?;

        let mut reader = XmlTokenReader::with_max_depth(content_xml, 128)?;
        let mut sheets: Vec<SparseSheet> = Vec::new();
        let mut cur_sheet: Option<SparseSheet> = None;
        let mut cur_row: u32 = 0;
        let mut cur_row_repeat: u32 = 1;
        let mut cur_col: u16 = 0;
        let mut in_cell = false;
        let mut in_text_p = false;
        let mut cell_repeat: u16 = 1;
        let mut cell_vtype = String::new();
        let mut cell_num_attr: Option<f64> = None;
        let mut cell_bool_attr: Option<bool> = None;
        let mut cell_formula: Option<String> = None;
        let mut cell_text = String::new();
        let mut populated_budget = 0usize;

        loop {
            let ev = reader.next_event()?;
            match ev {
                XmlEvent::Eof => break,
                XmlEvent::StartElement {
                    local_name,
                    attrs_raw,
                    self_closing,
                    ..
                } => match local_name {
                    "table" => {
                        let name = get_attr_local(attrs_raw, "name")
                            .map(ods_xml_unescape)
                            .unwrap_or_else(|| format!("Sheet{}", sheets.len() + 1));
                        cur_sheet = Some(SparseSheet::new(name));
                        cur_row = 0;
                    }
                    "table-row" => {
                        cur_row = cur_row
                            .checked_add(1)
                            .ok_or(OoxmlError::MalformedXml("ODS row overflow"))?;
                        cur_row_repeat = get_attr_local(attrs_raw, "number-rows-repeated")
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(1)
                            .max(1);
                        cur_col = 0;
                        if self_closing {
                            cur_row = cur_row.saturating_add(cur_row_repeat.saturating_sub(1));
                        }
                    }
                    "table-cell" if cur_sheet.is_some() => {
                        cur_col = cur_col
                            .checked_add(1)
                            .ok_or(OoxmlError::MalformedXml("ODS column overflow"))?;
                        cell_repeat = get_attr_local(attrs_raw, "number-columns-repeated")
                            .and_then(|s| s.parse::<u16>().ok())
                            .unwrap_or(1)
                            .max(1);
                        cell_vtype = get_attr_local(attrs_raw, "value-type")
                            .map(ods_xml_unescape)
                            .unwrap_or_default();
                        cell_num_attr =
                            get_attr_local(attrs_raw, "value").and_then(|s| s.parse::<f64>().ok());
                        cell_bool_attr = get_attr_local(attrs_raw, "boolean-value")
                            .map(|s| s.eq_ignore_ascii_case("true") || s == "1");
                        cell_formula = get_attr_local(attrs_raw, "formula")
                            .map(|f| openformula_to_excel(&ods_xml_unescape(f)));
                        cell_text.clear();
                        in_cell = !self_closing;

                        if self_closing {
                            commit_ods_cell(
                                &mut cur_sheet,
                                cur_row,
                                cur_row_repeat,
                                cur_col,
                                cell_repeat,
                                &cell_vtype,
                                cell_num_attr,
                                cell_bool_attr,
                                &cell_formula,
                                &cell_text,
                                &mut populated_budget,
                            )?;
                            cur_col = cur_col.saturating_add(cell_repeat.saturating_sub(1));
                        }
                    }
                    "p" if in_cell && !self_closing => {
                        if !cell_text.is_empty() {
                            cell_text.push('\n');
                        }
                        in_text_p = true;
                    }
                    _ => {}
                },
                XmlEvent::Text(t) => {
                    if in_cell && in_text_p {
                        cell_text.push_str(&ods_xml_unescape(t));
                    }
                }
                XmlEvent::CData(t) => {
                    if in_cell && in_text_p {
                        cell_text.push_str(t);
                    }
                }
                XmlEvent::EndElement { local_name, .. } => match local_name {
                    "p" => {
                        in_text_p = false;
                    }
                    "table-cell" if in_cell => {
                        in_cell = false;
                        in_text_p = false;
                        commit_ods_cell(
                            &mut cur_sheet,
                            cur_row,
                            cur_row_repeat,
                            cur_col,
                            cell_repeat,
                            &cell_vtype,
                            cell_num_attr,
                            cell_bool_attr,
                            &cell_formula,
                            &cell_text,
                            &mut populated_budget,
                        )?;
                        cur_col = cur_col.saturating_add(cell_repeat.saturating_sub(1));
                    }
                    "table-row" => {
                        cur_row = cur_row.saturating_add(cur_row_repeat.saturating_sub(1));
                        cur_row_repeat = 1;
                    }
                    "table" => {
                        if let Some(sh) = cur_sheet.take() {
                            sheets.push(sh);
                        }
                    }
                    _ => {}
                },
            }
        }

        if sheets.is_empty() {
            sheets.push(SparseSheet::new("Sheet1"));
        }
        let mut wb = WorkbookEngine::new(sheets[0].name.as_str());
        wb.sheets = sheets;
        wb.rebuild_all_formula_bindings_and_recalc();
        wb.clear_undo_history();
        Ok(wb)
    }
}

#[allow(clippy::too_many_arguments)]
fn commit_ods_cell(
    cur_sheet: &mut Option<SparseSheet>,
    cur_row: u32,
    row_repeat: u32,
    cur_col: u16,
    col_repeat: u16,
    vtype: &str,
    num_attr: Option<f64>,
    bool_attr: Option<bool>,
    formula_opt: &Option<String>,
    text_body: &str,
    budget: &mut usize,
) -> Result<(), OoxmlError> {
    let sh = match cur_sheet.as_mut() {
        Some(s) => s,
        None => return Ok(()),
    };
    let val = match vtype {
        "float" | "percentage" | "currency" => CellValue::Number(
            num_attr
                .or_else(|| text_body.trim().parse::<f64>().ok())
                .unwrap_or(0.0),
        ),
        "boolean" => CellValue::Bool(bool_attr.unwrap_or_else(|| text_body.trim() == "TRUE")),
        "string" => {
            if let Some(err) = CalcError::from_excel_str(text_body.trim()) {
                CellValue::Error(err)
            } else {
                CellValue::Text(text_body.to_owned())
            }
        }
        _ => {
            if !text_body.is_empty() {
                if let Some(err) = CalcError::from_excel_str(text_body.trim()) {
                    CellValue::Error(err)
                } else {
                    CellValue::Text(text_body.to_owned())
                }
            } else {
                CellValue::Blank
            }
        }
    };

    if val.is_blank() && formula_opt.is_none() {
        return Ok(());
    }
    if cur_row > EXCEL_MAX_ROWS || cur_col > EXCEL_MAX_COLS {
        return Ok(());
    }
    let eff_r_rep = row_repeat.min(4_096);
    let eff_c_rep = col_repeat.min(1_024);
    let cells_added = (eff_r_rep as usize).saturating_mul(eff_c_rep as usize);
    *budget = budget.saturating_add(cells_added);
    if *budget > MAX_ODS_CELL_BUDGET {
        return Err(OoxmlError::SecurityLimitExceeded(
            "ODS repeated non-empty cell expansion exceeded safety budget",
        ));
    }
    for dr in 0..eff_r_rep {
        let r = cur_row + dr;
        if r > EXCEL_MAX_ROWS {
            break;
        }
        for dc in 0..eff_c_rep {
            let c = cur_col + dc;
            if c > EXCEL_MAX_COLS {
                break;
            }
            sh.set_cell(
                CellAddr { row: r, col: c },
                StoredCell {
                    raw_formula: formula_opt.clone(),
                    value: val.clone(),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
    }
    Ok(())
}
