use std::fmt::Write;
use xlsx6_grid::DefinedNameRecord;

use crate::{extract_attr, xml_escape, xml_unescape};

pub fn parse_defined_name_records(wb_xml: &str) -> Vec<DefinedNameRecord> {
    let mut out = Vec::new();
    let mut cursor = wb_xml;
    while let Some(pos) = cursor.find("<definedName") {
        let next_ch = cursor.as_bytes().get(pos + 12).copied();
        if !matches!(
            next_ch,
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            cursor = &cursor[pos + 12..];
            continue;
        }
        let rest = &cursor[pos..];
        let gt = match rest.find('>') {
            Some(g) => g,
            None => break,
        };
        let header = &rest[..gt];
        if header.trim_end().ends_with('/') {
            cursor = &rest[gt + 1..];
            continue;
        }
        let after = &rest[gt + 1..];
        let end = match after.find("</definedName>") {
            Some(e) => e,
            None => break,
        };
        if let Some(name) = extract_attr(header, "name") {
            let local_sheet_id =
                extract_attr(header, "localSheetId").and_then(|s| s.parse::<u16>().ok());
            let hidden = extract_attr(header, "hidden")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            let comment = extract_attr(header, "comment").map(xml_unescape);
            out.push(DefinedNameRecord {
                name: xml_unescape(name),
                local_sheet_id,
                formula: xml_unescape(after[..end].trim()),
                hidden,
                comment,
            });
        }
        cursor = &after[end + 14..];
    }
    out
}

pub fn write_defined_name_records(xml: &mut String, records: &[DefinedNameRecord]) {
    if records.is_empty() {
        return;
    }
    xml.push_str("<definedNames>");
    for rec in records {
        let _ = write!(xml, "<definedName name=\"{}\"", xml_escape(&rec.name));
        if let Some(sid) = rec.local_sheet_id {
            let _ = write!(xml, " localSheetId=\"{}\"", sid);
        }
        if rec.hidden {
            xml.push_str(" hidden=\"1\"");
        }
        if let Some(ref cmt) = rec.comment {
            let _ = write!(xml, " comment=\"{}\"", xml_escape(cmt));
        }
        let _ = write!(xml, ">{}</definedName>", xml_escape(&rec.formula));
    }
    xml.push_str("</definedNames>");
}
