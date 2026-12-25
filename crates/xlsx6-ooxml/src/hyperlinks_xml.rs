use std::collections::BTreeMap;
use std::fmt::Write;

use xlsx6_grid::{CellRect, HyperlinkSpec, HyperlinkTarget};

use crate::styles_xml::extract_self_or_open_tags;
use crate::{extract_attr, extract_tag_bodies, xml_escape, xml_unescape};

pub fn parse_hyperlink_rels_map(rels_xml: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for tag in extract_self_or_open_tags(rels_xml, "<Relationship") {
        let ty = extract_attr(tag, "Type").unwrap_or("");
        if ty.ends_with("/hyperlink") {
            if let (Some(rid), Some(tgt)) = (extract_attr(tag, "Id"), extract_attr(tag, "Target")) {
                map.insert(xml_unescape(rid), xml_unescape(tgt));
            }
        }
    }
    map
}

pub fn parse_worksheet_hyperlinks(ws_xml: &str, rels_xml_opt: Option<&str>) -> Vec<HyperlinkSpec> {
    let rels_map = rels_xml_opt
        .map(parse_hyperlink_rels_map)
        .unwrap_or_default();
    let mut out = Vec::new();
    let hl_block = match extract_tag_bodies(ws_xml, "<hyperlinks", "</hyperlinks>")
        .into_iter()
        .next()
    {
        Some(b) => b,
        None => return out,
    };

    for tag in extract_self_or_open_tags(hl_block, "<hyperlink") {
        let range = match extract_attr(tag, "ref").and_then(|r| CellRect::from_a1_range(r).ok()) {
            Some(r) => r,
            None => continue,
        };
        let rid_opt = extract_attr(tag, "r:id").or_else(|| extract_attr(tag, "id"));
        let loc_opt = extract_attr(tag, "location").map(xml_unescape);
        let display = extract_attr(tag, "display").map(xml_unescape);
        let tooltip = extract_attr(tag, "tooltip").map(xml_unescape);
        let uid = extract_attr(tag, "xr:uid").map(xml_unescape);

        if let Some(rid) = rid_opt {
            if let Some(url) = rels_map.get(rid) {
                out.push(HyperlinkSpec {
                    range,
                    target: HyperlinkTarget::ExternalUrl(url.clone()),
                    location_fragment: loc_opt,
                    display,
                    tooltip,
                    uid,
                });
                continue;
            }
        }
        if let Some(loc) = loc_opt {
            out.push(HyperlinkSpec {
                range,
                target: HyperlinkTarget::InternalLocation(loc),
                location_fragment: None,
                display,
                tooltip,
                uid,
            });
        }
    }
    out
}

pub fn prepare_worksheet_hyperlink_rids(
    hyperlinks: &[HyperlinkSpec],
    existing_rels_xml: Option<&str>,
) -> (Vec<Option<String>>, Option<String>) {
    let has_external = hyperlinks
        .iter()
        .any(|h| matches!(h.target, HyperlinkTarget::ExternalUrl(_)));
    if !has_external {
        return (
            vec![None; hyperlinks.len()],
            existing_rels_xml.map(|s| s.to_owned()),
        );
    }

    let mut non_hyperlink_tags = Vec::new();
    if let Some(existing) = existing_rels_xml {
        for tag in extract_self_or_open_tags(existing, "<Relationship") {
            let ty = extract_attr(tag, "Type").unwrap_or("");
            if !ty.ends_with("/hyperlink") {
                let trimmed = tag
                    .trim_end()
                    .trim_end_matches('>')
                    .trim_end_matches('/')
                    .trim_end();
                non_hyperlink_tags.push(format!("{trimmed}/>"));
            }
        }
    }

    let mut rels_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for raw_tag in &non_hyperlink_tags {
        rels_xml.push_str(raw_tag);
    }

    let mut rids = Vec::with_capacity(hyperlinks.len());
    let mut seq = 1usize;
    for hl in hyperlinks {
        match &hl.target {
            HyperlinkTarget::ExternalUrl(url) => {
                let rid = format!("rIdHlink{}", seq);
                seq += 1;
                let _ = write!(rels_xml,
                    "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
                    rid,
                    xml_escape(url)
                );
                rids.push(Some(rid));
            }
            HyperlinkTarget::InternalLocation(_) => {
                rids.push(None);
            }
        }
    }
    rels_xml.push_str("</Relationships>");
    (rids, Some(rels_xml))
}

pub fn write_worksheet_hyperlinks_xml(
    xml: &mut String,
    hyperlinks: &[HyperlinkSpec],
    rids: &[Option<String>],
) {
    if hyperlinks.is_empty() {
        return;
    }
    xml.push_str("<hyperlinks>");
    for (idx, hl) in hyperlinks.iter().enumerate() {
        let ref_str =
            if hl.range.min_row == hl.range.max_row && hl.range.min_col == hl.range.max_col {
                xlsx6_grid::CellAddr {
                    row: hl.range.min_row,
                    col: hl.range.min_col,
                }
                .to_a1()
            } else {
                hl.range.to_a1_range()
            };
        let _ = write!(xml, "<hyperlink ref=\"{}\"", ref_str);
        match (&hl.target, rids.get(idx).and_then(|r| r.as_deref())) {
            (HyperlinkTarget::ExternalUrl(_), Some(rid)) => {
                let _ = write!(xml, " r:id=\"{}\"", xml_escape(rid));
                if let Some(ref frag) = hl.location_fragment {
                    let _ = write!(xml, " location=\"{}\"", xml_escape(frag));
                }
            }
            (HyperlinkTarget::InternalLocation(loc), _) => {
                let _ = write!(xml, " location=\"{}\"", xml_escape(loc));
            }
            _ => {}
        }
        if let Some(ref tt) = hl.tooltip {
            let _ = write!(xml, " tooltip=\"{}\"", xml_escape(tt));
        }
        if let Some(ref disp) = hl.display {
            let _ = write!(xml, " display=\"{}\"", xml_escape(disp));
        }
        xml.push_str("/>");
    }
    xml.push_str("</hyperlinks>");
}
